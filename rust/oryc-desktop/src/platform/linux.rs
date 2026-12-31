use crate::{BLANK_WINDOW, WindowRegistry, colors::PRINT_BG};
use gtk::{
    glib::{object::ObjectExt, translate::ToGlibPtr},
    prelude::WidgetExt,
};
use std::{cell::RefCell, path::Path, rc::Rc, sync::Arc, time::Duration};
use tauri::{AppHandle, Manager, Theme, WebviewWindow, window::Color};
use webkit2gtk::{PrintOperationExt, WebViewExt};

/// How long `oryc export` waits for the page to get ready to print.
pub const EXPORT_PREPARE_LIMIT: Duration = Duration::from_secs(15);

const NO_DMABUF: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";

pub struct StartupGuard {
    separate_window: bool,
    integrate_desktop: bool,
}

pub fn prepare_startup(args: &[String]) -> Option<StartupGuard> {
    // On ChromeOS's virtual GPU, WebKitGTK's DMA-BUF renderer grows by gigabytes
    // while a PDF scrolls, until the kernel kills the page. Do without it there.
    if std::env::var_os("SOMMELIER_VM_IDENTIFIER").is_some()
        && std::env::var_os(NO_DMABUF).is_none()
    {
        // SAFETY: the first call in `main`, before any other thread exists.
        unsafe { std::env::set_var(NO_DMABUF, "1") };
    }
    Some(StartupGuard {
        separate_window: args.len() > 1,
        integrate_desktop: !cfg!(debug_assertions)
            || std::env::var_os("ORYC_TEST_DATA_DIR").is_none(),
    })
}

pub fn configure_context(
    #[allow(unused_mut)] mut context: tauri::Context<tauri::Wry>,
) -> tauri::Context<tauri::Wry> {
    #[cfg(all(feature = "e2e", debug_assertions))]
    {
        use std::hash::{DefaultHasher, Hash, Hasher};
        if let Some(directory) = std::env::var_os("ORYC_TEST_DATA_DIR") {
            let mut hasher = DefaultHasher::new();
            directory.hash(&mut hasher);
            // Exercise the real single-instance callback without contacting installed Oryc.
            context.config_mut().identifier = format!("app.oryc.e2e-{:x}", hasher.finish());
        }
    }
    context
}

pub fn configure_builder(
    builder: tauri::Builder<tauri::Wry>,
    startup: &StartupGuard,
) -> tauri::Builder<tauri::Wry> {
    if (startup.integrate_desktop || cfg!(feature = "e2e")) && !startup.separate_window {
        builder.plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            if args.get(1).is_none_or(|arg| arg != crate::AGENT_OPEN) {
                focus_window_by_label(app, crate::MAIN_WINDOW);
            }
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                crate::route_in_window(&app, crate::MAIN_WINDOW, args, &cwd, false);
            });
        }))
    } else {
        builder
    }
}

pub fn configure_webview_builder<'a>(
    builder: tauri::WebviewWindowBuilder<'a, tauri::Wry, AppHandle>,
    _runtime_dir: &Path,
) -> tauri::WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    // Without its DMA-BUF renderer, ours to turn off or the user's, WebKitGTK
    // filters on the CPU, too slowly for pages that scroll. Tell the interface.
    if std::env::var_os(NO_DMABUF).is_some_and(|value| value != "0") {
        builder.initialization_script("window.__ORYC_SOFTWARE_COMPOSITING__ = true;")
    } else {
        builder
    }
}

pub fn setup_menu(_app: &AppHandle) -> tauri::Result<()> {
    Ok(())
}

pub fn setup_app(
    _app: &mut tauri::App,
    _runtime_dir: &Path,
    _control_dir: &Path,
    _hidden_startup: bool,
    _startup: &StartupGuard,
) -> anyhow::Result<bool> {
    // The Wayland app_id and X11 WM_CLASS must match Oryc.desktop, or Linux
    // docks show a generic icon. Set both before any window exists:
    // GTK already took the class half of WM_CLASS from the binary's name.
    unsafe extern "C" {
        fn g_set_prgname(prgname: *const std::ffi::c_char);
    }
    unsafe { g_set_prgname(c"Oryc".as_ptr()) };
    gtk::gdk::set_program_class("Oryc");
    Ok(true)
}

pub fn setup_window(window: &WebviewWindow, theme: Option<Theme>) {
    // Opening a window resets GTK to the system's theme, over the one the builder
    // asked for. GTK draws the title bar, so set the app theme again.
    if theme.is_some() {
        let _ = window.set_theme(theme);
    }
    if std::env::var_os("SOMMELIER_VM_IDENTIFIER").is_some() {
        keep_app_id(window);
    }
}

/// ChromeOS finds a window's launcher entry by its app ID. GTK follows the ID
/// with a `gtk_shell1` message that carries no application ID, and ChromeOS's
/// Wayland proxy takes that as a new ID, `(null)`. Keep GTK from sending it.
fn keep_app_id(window: &WebviewWindow) {
    let Ok(window) = window.gtk_window() else {
        return;
    };
    // GTK fills these in as the window is realized, which may already be done.
    if window.is_realized() {
        clear_dbus_properties(&window);
    }
    window.connect_realize(clear_dbus_properties);
}

fn clear_dbus_properties(window: &gtk::ApplicationWindow) {
    unsafe extern "C" {
        // GTK sets these through this call; there is no public one to unset them.
        fn gdk_wayland_window_set_dbus_properties_libgtk_only(
            window: *mut std::ffi::c_void,
            application_id: *const std::ffi::c_char,
            app_menu_path: *const std::ffi::c_char,
            menubar_path: *const std::ffi::c_char,
            window_object_path: *const std::ffi::c_char,
            application_object_path: *const std::ffi::c_char,
            unique_bus_name: *const std::ffi::c_char,
        );
    }
    let Some(surface) = window.window() else {
        return;
    };
    if surface.type_().name() == "GdkWaylandWindow" {
        let none = std::ptr::null();
        let surface: *mut gtk::gdk::ffi::GdkWindow = surface.to_glib_none().0;
        // SAFETY: a live Wayland window, and every string may be null.
        unsafe {
            gdk_wayland_window_set_dbus_properties_libgtk_only(
                surface.cast(),
                none,
                none,
                none,
                none,
                none,
                none,
            );
        }
    }
}

pub fn finish_startup_route(
    app: &AppHandle,
    label: &str,
    args: Vec<String>,
    cwd: &Path,
    _startup: StartupGuard,
) {
    let handle = app.clone();
    let label = label.to_owned();
    let cwd = cwd.to_string_lossy().into_owned();
    tauri::async_runtime::spawn(async move {
        crate::route_in_window(&handle, &label, args, &cwd, true);
    });
}

pub fn document_changed_hook(
    _app: &AppHandle,
    _label: &str,
) -> Option<Arc<dyn Fn() + Send + Sync>> {
    None
}

pub fn recents_changed_hook(_app: &AppHandle) -> Option<Arc<dyn Fn() + Send + Sync>> {
    None
}

pub fn focus_window_by_label(app: &AppHandle, label: &str) {
    crate::reveal_window_by_label(app, label);
    if let Some(window) = app.get_webview_window(label) {
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

pub fn on_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    if matches!(event, tauri::WindowEvent::Destroyed)
        && let Some(session) = window.state::<WindowRegistry>().remove(window.label())
    {
        session.service.shutdown();
    }
}

pub fn handle_run_event(app: &AppHandle, event: tauri::RunEvent) {
    if matches!(event, tauri::RunEvent::Exit) {
        for session in app.state::<WindowRegistry>().all() {
            session.service.shutdown();
        }
    }
}

pub fn skip_startup_flag(arg: &str) -> bool {
    arg == BLANK_WINDOW
}

pub async fn print_webview_to_pdf(
    window: &WebviewWindow,
    destination: &Path,
) -> Result<(), String> {
    let uri = tauri::Url::from_file_path(destination)
        .map_err(|()| "PDF export needs an absolute destination path".to_owned())?
        .to_string();
    let (tx, rx) = tokio::sync::oneshot::channel::<Result<(), String>>();
    window
        .with_webview(move |platform| print_to_file(&platform.inner(), &uri, tx))
        .map_err(crate::error)?;
    rx.await.map_err(crate::error)?
}

fn print_to_file(
    webview: &webkit2gtk::WebView,
    uri: &str,
    reply: tokio::sync::oneshot::Sender<Result<(), String>>,
) {
    let settings = gtk::PrintSettings::new();
    // GTK selects its file backend by the printer's translated name.
    settings.set_printer(&gtk::glib::dgettext(Some("gtk30"), "Print to File"));
    settings.set("output-uri", Some(uri));
    settings.set("output-file-format", Some("pdf"));

    // 0.75 inches, matching the Windows and macOS export margins.
    const MARGIN_INCHES: f64 = 0.75;
    let page = gtk::PageSetup::new();
    page.set_top_margin(MARGIN_INCHES, gtk::Unit::Inch);
    page.set_bottom_margin(MARGIN_INCHES, gtk::Unit::Inch);
    page.set_left_margin(MARGIN_INCHES, gtk::Unit::Inch);
    page.set_right_margin(MARGIN_INCHES, gtk::Unit::Inch);

    // Keep the page margins white when the app is in dark mode.
    let previous_background = webview.background_color();
    let Color(r, g, b, a) = PRINT_BG;
    let channel = |value: u8| f64::from(value) / 255.0;
    webview.set_background_color(&gtk::gdk::RGBA::new(
        channel(r),
        channel(g),
        channel(b),
        channel(a),
    ));

    let operation = webkit2gtk::PrintOperation::new(webview);
    operation.set_print_settings(&settings);
    operation.set_page_setup(&page);

    let reply = Rc::new(RefCell::new(Some(reply)));
    let failure = Rc::clone(&reply);
    operation.connect_failed(move |_, error| {
        if let Some(reply) = failure.borrow_mut().take() {
            let _ = reply.send(Err(format!("PDF export failed: {error}")));
        }
    });
    // "finished" also follows "failed", and must restore the background either way.
    let webview = webview.clone();
    operation.connect_finished(move |_| {
        webview.set_background_color(&previous_background);
        if let Some(reply) = reply.borrow_mut().take() {
            let _ = reply.send(Ok(()));
        }
    });
    operation.print();
}
