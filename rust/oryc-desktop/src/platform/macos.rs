use crate::{BLANK_WINDOW, ControlDirectory, NewWindowOptions, WindowRegistry};
use objc2::{
    DefinedClass, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool, ProtocolObject},
    sel,
};
use objc2_app_kit::{
    NSApplication, NSPrintInfo, NSPrintJobSavingURL, NSPrintOperation, NSPrintSaveJob,
    NSPrintingPaginationMode, NSWindow,
};
use objc2_foundation::{
    MainThreadMarker, NSCopying, NSNumber, NSObject, NSPoint, NSRect, NSString, NSURL,
};
use objc2_web_kit::WKWebView;
use oryc_core::{Target, control, launch};
use std::{
    cell::RefCell,
    ffi::c_void,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tauri::{
    ActivationPolicy, AppHandle, Emitter, Manager, WebviewWindow,
    menu::{Menu, MenuItem, PredefinedMenuItem, Submenu},
};

/// How long `oryc export` waits for the page to get ready to print.
pub const EXPORT_PREPARE_LIMIT: Duration = Duration::from_secs(15);
// Together with the preparation above, this ends before the CLI gives up.
const EXPORT_PRINT_LIMIT: Duration = Duration::from_secs(30);

struct AppHostHolder(Mutex<Option<Arc<control::AppHost>>>);
struct HeadlessStartup(AtomicBool);
struct KeepAliveAfterWindowClose(AtomicBool);

pub struct StartupGuard;

pub fn prepare_startup(_args: &[String]) -> Option<StartupGuard> {
    Some(StartupGuard)
}

pub fn configure_context(context: tauri::Context<tauri::Wry>) -> tauri::Context<tauri::Wry> {
    context
}

pub fn configure_builder(
    builder: tauri::Builder<tauri::Wry>,
    _startup: &StartupGuard,
) -> tauri::Builder<tauri::Wry> {
    builder
}

pub fn configure_webview_builder<'a>(
    builder: tauri::WebviewWindowBuilder<'a, tauri::Wry, AppHandle>,
    _runtime_dir: &Path,
) -> tauri::WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    builder
}

pub fn recolor_pages() -> bool {
    false
}

pub fn setup_window(_window: &tauri::WebviewWindow, _theme: Option<tauri::Theme>) {}

pub fn setup_menu(app: &AppHandle) -> tauri::Result<()> {
    let preferences = MenuItem::with_id(
        app,
        "preferences",
        "Preferences…",
        true,
        Some("CmdOrCtrl+,"),
    )?;
    let quit = MenuItem::with_id(app, "quit", "Quit Oryc", true, Some("CmdOrCtrl+Q"))?;
    let app_menu = Submenu::with_items(
        app,
        "Oryc",
        true,
        &[
            &PredefinedMenuItem::about(app, None, None)?,
            &PredefinedMenuItem::separator(app)?,
            &preferences,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::services(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::hide(app, None)?,
            &PredefinedMenuItem::hide_others(app, None)?,
            &PredefinedMenuItem::show_all(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;

    let new_window = MenuItem::with_id(app, "new-window", "New Window", true, Some("CmdOrCtrl+N"))?;
    let open_file = MenuItem::with_id(app, "open-file", "Open…", true, Some("CmdOrCtrl+O"))?;
    let open_remote = MenuItem::with_id(
        app,
        "open-remote",
        "Open from SSH…",
        true,
        Some("CmdOrCtrl+Shift+O"),
    )?;
    let close_doc = MenuItem::with_id(app, "close-document", "Close", true, Some("CmdOrCtrl+W"))?;
    let print = MenuItem::with_id(app, "print", "Print…", true, Some("CmdOrCtrl+P"))?;
    let export_pdf = MenuItem::with_id(
        app,
        "export-pdf",
        "Export PDF…",
        true,
        Some("CmdOrCtrl+Shift+P"),
    )?;
    let file_menu = Submenu::with_items(
        app,
        "File",
        true,
        &[
            &new_window,
            &open_file,
            &open_remote,
            &PredefinedMenuItem::separator(app)?,
            &close_doc,
            &PredefinedMenuItem::separator(app)?,
            &print,
            &export_pdf,
        ],
    )?;

    let edit_menu = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ],
    )?;

    let view_menu = Submenu::with_items(
        app,
        "View",
        true,
        &[&PredefinedMenuItem::fullscreen(app, None)?],
    )?;

    let window_menu = Submenu::with_items(
        app,
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(app, None)?,
            &PredefinedMenuItem::maximize(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::close_window(app, None)?,
        ],
    )?;

    let menu = Menu::with_items(
        app,
        &[&app_menu, &file_menu, &edit_menu, &view_menu, &window_menu],
    )?;
    app.set_menu(menu)?;

    app.on_menu_event(|app, event| {
        let id = event.id().as_ref();
        match id {
            "quit" => {
                app.exit(0);
            }
            "new-window" => {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Ok(session) = crate::create_document_window(
                        &handle,
                        NewWindowOptions {
                            label: crate::next_window_label(),
                            hidden: false,
                            e2e_child: false,
                        },
                    ) {
                        focus_window_by_label(&handle, &session.label);
                    }
                });
            }
            "open-file" | "open-remote" | "preferences" | "close-document" | "print"
            | "export-pdf" => {
                let target_label = focused_window_label(app);
                if let Some(label) = target_label {
                    let _ = app.emit_to(&label, "menu-action", id);
                } else if matches!(id, "open-file" | "open-remote" | "preferences") {
                    let handle = app.clone();
                    let action = id.to_owned();
                    tauri::async_runtime::spawn(async move {
                        if let Ok(session) = crate::create_document_window(
                            &handle,
                            NewWindowOptions {
                                label: crate::next_window_label(),
                                hidden: false,
                                e2e_child: false,
                            },
                        ) {
                            focus_window_by_label(&handle, &session.label);
                            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                            let _ = handle.emit_to(&session.label, "menu-action", action);
                        }
                    });
                }
            }
            _ => {}
        }
    });
    Ok(())
}

fn focused_window_label(app: &AppHandle) -> Option<String> {
    let windows = app.webview_windows();
    if let Some((label, _)) = windows
        .iter()
        .find(|(_, w)| w.is_focused().unwrap_or(false))
    {
        return Some(label.clone());
    }
    app.state::<WindowRegistry>()
        .all()
        .into_iter()
        .find(|session| !session.hidden)
        .map(|session| session.label.clone())
}

pub fn setup_app(
    app: &mut tauri::App,
    _runtime_dir: &Path,
    control_dir: &Path,
    hidden_startup: bool,
    _startup: &StartupGuard,
) -> anyhow::Result<bool> {
    app.manage(HeadlessStartup(AtomicBool::new(hidden_startup)));
    app.manage(KeepAliveAfterWindowClose(AtomicBool::new(false)));
    if hidden_startup {
        app.set_activation_policy(ActivationPolicy::Accessory);
    }

    // Only register the app-level single-instance host when this is not a
    // headless one-shot export process, so headless exports never block or
    // hijack interactive windows.
    let app_host = if hidden_startup {
        None
    } else {
        control::AppHost::register(control_dir)?
    };
    if let Some(host) = app_host {
        let host = Arc::new(host);
        app.manage(AppHostHolder(Mutex::new(Some(host.clone()))));
        let wake = Arc::new(tokio::sync::Notify::new());
        let watcher = {
            let wake = wake.clone();
            host.watch_requests(move || wake.notify_one()).ok()
        };
        let handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
            let _watcher = watcher;
            let mut interval = tokio::time::interval(std::time::Duration::from_millis(100));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = interval.tick() => {}
                    _ = wake.notified() => {}
                }
                let host = host.clone();
                let handle = handle.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    let _ = host.handle_requests(|action| handle_app_action(&handle, action));
                })
                .await;
            }
        });
    } else {
        app.manage(AppHostHolder(Mutex::new(None)));
    }
    Ok(true)
}

fn handle_app_action(app: &AppHandle, action: control::AppAction) -> anyhow::Result<()> {
    match action {
        control::AppAction::NewBlankWindow => {
            let session = crate::create_document_window(
                app,
                NewWindowOptions {
                    label: crate::next_window_label(),
                    hidden: false,
                    e2e_child: false,
                },
            )?;
            focus_window_by_label(app, &session.label);
            Ok(())
        }
        control::AppAction::OpenWindow {
            id,
            target,
            root,
            hidden,
            e2e_child,
        } => {
            let session = crate::create_document_window(
                app,
                NewWindowOptions {
                    label: crate::next_window_label(),
                    hidden,
                    e2e_child,
                },
            )?;
            let label = session.label.clone();
            if let Err(error) = session.service.open_named(target, root, id) {
                if let Some(window) = app.get_webview_window(&label) {
                    let _ = window.destroy();
                }
                return Err(error);
            }
            if !hidden {
                focus_window_by_label(app, &label);
            }
            Ok(())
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

pub fn activate_app(app: &AppHandle) {
    let _ = app.run_on_main_thread(|| {
        if let Some(mtm) = MainThreadMarker::new() {
            let ns_app = NSApplication::sharedApplication(mtm);
            #[allow(deprecated)]
            ns_app.activateIgnoringOtherApps(true);
        }
    });
}

pub fn focus_window_by_label(app: &AppHandle, label: &str) {
    crate::reveal_window_by_label(app, label);
    if let Some(window) = app.get_webview_window(label) {
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
    activate_app(app);
}

pub fn on_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    if matches!(event, tauri::WindowEvent::Destroyed) {
        let label = window.label();
        if let Some(session) = window.state::<WindowRegistry>().remove(label) {
            session.service.shutdown();
        }
        let app = window.app_handle();
        let headless = app
            .try_state::<HeadlessStartup>()
            .is_some_and(|flag| flag.0.load(Ordering::SeqCst));
        if app.state::<WindowRegistry>().is_empty() {
            if headless {
                app.exit(0);
            } else if let Some(keep_alive) = app.try_state::<KeepAliveAfterWindowClose>() {
                keep_alive.0.store(true, Ordering::SeqCst);
            }
        }
    }
}

fn open_local_file_url(app: &AppHandle, path: std::path::PathBuf) {
    let mut target = Target::Local {
        path: path.to_string_lossy().into_owned(),
    };
    launch::canonicalize_target(&mut target);
    let id = launch::target_id(&target);
    let control_dir = app.state::<ControlDirectory>().0.clone();
    if control::list(&control_dir)
        .map(|rows| rows.iter().any(|row| row.id == id))
        .unwrap_or(false)
    {
        let _ = control::send(&control_dir, id, control::Action::Focus);
        return;
    }

    let registry = app.state::<WindowRegistry>();
    if let Some(blank_label) = registry.find_blank_window()
        && let Ok(session) = registry.get(&blank_label)
    {
        if let Err(err) = session.service.open_at(target, None) {
            session.service.launch_error(err.to_string());
        }
        focus_window_by_label(app, &blank_label);
        return;
    }

    if let Ok(session) = crate::create_document_window(
        app,
        NewWindowOptions {
            label: crate::next_window_label(),
            hidden: false,
            e2e_child: false,
        },
    ) {
        if let Err(err) = session.service.open_at(target, None) {
            session.service.launch_error(err.to_string());
        }
        focus_window_by_label(app, &session.label);
    }
}

pub fn handle_run_event(app: &AppHandle, event: tauri::RunEvent) {
    match event {
        tauri::RunEvent::Opened { urls } => {
            for url in urls {
                if url.scheme() == "file"
                    && let Ok(path) = url.to_file_path()
                {
                    let handle = app.clone();
                    tauri::async_runtime::spawn(async move {
                        open_local_file_url(&handle, path);
                    });
                }
            }
        }
        tauri::RunEvent::Reopen {
            has_visible_windows: false,
            ..
        } => {
            let handle = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Ok(session) = crate::create_document_window(
                    &handle,
                    NewWindowOptions {
                        label: crate::next_window_label(),
                        hidden: false,
                        e2e_child: false,
                    },
                ) {
                    focus_window_by_label(&handle, &session.label);
                }
            });
        }
        tauri::RunEvent::ExitRequested { api, code, .. } => {
            let keep_alive = app
                .try_state::<KeepAliveAfterWindowClose>()
                .is_some_and(|flag| flag.0.swap(false, Ordering::SeqCst));
            // Keep macOS apps alive in the Dock after closing the last window,
            // while allowing explicit Cmd+Q, Dock Quit, and headless exports to exit.
            if code.is_none() && keep_alive {
                api.prevent_exit();
            }
        }
        tauri::RunEvent::Exit => {
            if let Some(holder) = app.try_state::<AppHostHolder>() {
                let _ = holder.0.lock().unwrap().take();
            }
            for session in app.state::<WindowRegistry>().all() {
                session.service.shutdown();
            }
        }
        _ => {}
    }
}

pub fn skip_startup_flag(arg: &str) -> bool {
    arg == BLANK_WINDOW
}

struct PrintDelegateIvars {
    destination: PathBuf,
    tx: RefCell<Option<tokio::sync::oneshot::Sender<Result<(), String>>>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = PrintDelegateIvars]
    struct PrintOperationDelegate;

    impl PrintOperationDelegate {
        #[unsafe(method(printOperationDidRun:success:contextInfo:))]
        fn print_operation_did_run(
            &self,
            _operation: &NSPrintOperation,
            success: Bool,
            context_info: *mut c_void,
        ) {
            let outcome = if success.as_bool() {
                if self.ivars().destination.is_file() {
                    Ok(())
                } else {
                    Err("WKWebView did not write the PDF file".into())
                }
            } else {
                Err("WKWebView did not produce a PDF file".into())
            };
            if let Some(tx) = self.ivars().tx.borrow_mut().take() {
                let _ = tx.send(outcome);
            }
            if !context_info.is_null() {
                // Reclaim the Retained handle transferred into contextInfo when starting the operation.
                let _ = unsafe { Retained::from_raw(context_info.cast::<Self>()) };
            }
        }
    }
);

impl PrintOperationDelegate {
    fn new(
        mtm: MainThreadMarker,
        destination: PathBuf,
        tx: tokio::sync::oneshot::Sender<Result<(), String>>,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(PrintDelegateIvars {
            destination,
            tx: RefCell::new(Some(tx)),
        });
        unsafe { msg_send![super(this), init] }
    }
}

pub async fn print_webview_to_pdf(
    window: &WebviewWindow,
    destination: &Path,
) -> Result<(), String> {
    let (tx, rx) = tokio::sync::oneshot::channel::<Result<(), String>>();
    let destination = destination.to_path_buf();
    window
        .with_webview(move |platform| {
            let mut tx = Some(tx);
            let start = (|| -> Result<(), String> {
                let mtm = MainThreadMarker::new()
                    .ok_or_else(|| "PDF export must run on the main thread".to_owned())?;
                let webview_ptr = platform.inner().cast::<WKWebView>();
                if webview_ptr.is_null() {
                    return Err("WKWebView handle is unavailable".into());
                }
                let webview: &WKWebView = unsafe { &*webview_ptr };
                let ns_window: Retained<NSWindow> = webview
                    .window()
                    .ok_or_else(|| "WKWebView window handle is unavailable".to_owned())?;
                let shared = NSPrintInfo::sharedPrintInfo();
                let print_info: Retained<NSPrintInfo> = shared.copy();
                let dest_str = NSString::from_str(&destination.to_string_lossy());
                let url = NSURL::fileURLWithPath(&dest_str);
                unsafe {
                    print_info.setJobDisposition(NSPrintSaveJob);
                    let dict = print_info.dictionary();
                    dict.setObject_forKey(&*url, ProtocolObject::from_ref(NSPrintJobSavingURL));
                    // 0.75 inches = 54 pt, matching Windows WebView2 print margins.
                    const MARGIN_PT: f64 = 54.0;
                    print_info.setTopMargin(MARGIN_PT);
                    print_info.setBottomMargin(MARGIN_PT);
                    print_info.setLeftMargin(MARGIN_PT);
                    print_info.setRightMargin(MARGIN_PT);
                    print_info.setHorizontalPagination(NSPrintingPaginationMode::Fit);
                    print_info.setVerticalPagination(NSPrintingPaginationMode::Automatic);
                    print_info.setHorizontallyCentered(false);
                    print_info.setVerticallyCentered(false);
                    let header_key = NSString::from_str("NSPrintHeaderAndFooter");
                    let no = NSNumber::new_bool(false);
                    dict.setObject_forKey(&*no, ProtocolObject::from_ref(&*header_key));
                }
                let operation: Retained<NSPrintOperation> =
                    unsafe { webview.printOperationWithPrintInfo(&print_info) };
                if let Some(print_view) = operation.view() {
                    let bounds = webview.bounds();
                    let frame = if bounds.size.width > 0.0 && bounds.size.height > 0.0 {
                        bounds
                    } else {
                        NSRect::new(NSPoint::new(0.0, 0.0), print_info.paperSize())
                    };
                    print_view.setFrame(frame);
                }
                operation.setShowsPrintPanel(false);
                operation.setShowsProgressPanel(false);
                let delegate =
                    PrintOperationDelegate::new(mtm, destination, tx.take().expect("oneshot tx"));
                let delegate_ptr = Retained::into_raw(delegate);
                eprintln!(
                    "PDF export: printing from a {} window",
                    if ns_window.isVisible() {
                        "visible"
                    } else {
                        "hidden"
                    }
                );
                unsafe {
                    let delegate_ref: &AnyObject = &*delegate_ptr.cast::<AnyObject>();
                    operation.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
                        &ns_window,
                        Some(delegate_ref),
                        Some(sel!(printOperationDidRun:success:contextInfo:)),
                        delegate_ptr.cast::<c_void>(),
                    );
                }
                Ok(())
            })();
            if let Err(error) = start
                && let Some(tx) = tx.take()
            {
                let _ = tx.send(Err(error));
            }
        })
        .map_err(crate::error)?;
    // AppKit reports back through the delegate, and has been seen not to.
    let outcome = tokio::time::timeout(EXPORT_PRINT_LIMIT, rx)
        .await
        .map_err(|_| {
            format!(
                "macOS did not finish printing the PDF within {} seconds",
                EXPORT_PRINT_LIMIT.as_secs()
            )
        })
        .and_then(|reply| reply.map_err(crate::error)?);
    match &outcome {
        Ok(()) => eprintln!("PDF export: printed"),
        Err(error) => eprintln!("PDF export: {error}"),
    }
    outcome
}
