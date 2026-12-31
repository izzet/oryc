use crate::{BLANK_WINDOW, WindowRegistry, document_windows, jump_list};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Manager, WebviewWindow, window::Color};

use crate::colors::PRINT_BG;

/// How long `oryc export` waits for the page to get ready to print.
pub const EXPORT_PREPARE_LIMIT: Duration = Duration::from_secs(60);

pub struct StartupGuard {
    pub separate_window: bool,
    pub integrate_taskbar: bool,
    pub explorer_lock: Option<document_windows::LaunchLock>,
}

pub fn prepare_startup(args: &[String]) -> Option<StartupGuard> {
    let flag = args.get(1).map(String::as_str);
    let key = if flag == Some(document_windows::EXPLORER_OPEN) {
        args.get(2).and_then(|path| {
            let cwd = std::env::current_dir().ok()?;
            document_windows::explorer_key(path, &cwd)
        })
    } else {
        None
    };
    let explorer_lock = key.as_ref().and_then(document_windows::LaunchLock::acquire);
    if key.as_ref().is_some_and(document_windows::focus) {
        return None;
    }
    let integrate_taskbar =
        !cfg!(debug_assertions) || std::env::var_os("ORYC_TEST_DATA_DIR").is_none();
    Some(StartupGuard {
        separate_window: args.len() > 1,
        integrate_taskbar,
        explorer_lock,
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
    if (startup.integrate_taskbar || cfg!(feature = "e2e")) && !startup.separate_window {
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
    runtime_dir: &Path,
) -> tauri::WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    builder.data_directory(runtime_dir.to_path_buf())
}

pub fn recolor_pages() -> bool {
    false
}

pub fn setup_window(_window: &tauri::WebviewWindow, _theme: Option<tauri::Theme>) {}

pub fn setup_menu(_app: &AppHandle) -> tauri::Result<()> {
    Ok(())
}

pub fn setup_app(
    app: &mut tauri::App,
    runtime_dir: &Path,
    _control_dir: &Path,
    hidden_startup: bool,
    startup: &StartupGuard,
) -> anyhow::Result<bool> {
    app.manage(document_windows::Registration::default());
    if startup.integrate_taskbar && !hidden_startup {
        let jump_list_lock = runtime_dir.join("jump-list.lock");
        app.manage(jump_list::State::new(jump_list_lock));
    }
    Ok(true)
}

pub fn finish_startup_route(
    app: &AppHandle,
    label: &str,
    args: Vec<String>,
    cwd: &Path,
    startup: StartupGuard,
) {
    if app.try_state::<jump_list::State>().is_some() {
        jump_list::schedule(app);
    }
    let handle = app.clone();
    let label = label.to_owned();
    let cwd = cwd.to_string_lossy().into_owned();
    if let Some(lock) = startup.explorer_lock {
        tauri::async_runtime::block_on(async {
            crate::route_in_window(&handle, &label, args, &cwd, true);
        });
        document_windows::refresh(&handle);
        drop(lock);
        return;
    }
    tauri::async_runtime::spawn(async move {
        crate::route_in_window(&handle, &label, args, &cwd, true);
    });
}

pub fn document_changed_hook(app: &AppHandle, _label: &str) -> Option<Arc<dyn Fn() + Send + Sync>> {
    let handle = app.clone();
    Some(Arc::new(move || document_windows::schedule(&handle)))
}

pub fn recents_changed_hook(app: &AppHandle) -> Option<Arc<dyn Fn() + Send + Sync>> {
    app.try_state::<jump_list::State>().map(|_| {
        let handle = app.clone();
        Arc::new(move || jump_list::schedule(&handle)) as Arc<dyn Fn() + Send + Sync>
    })
}

pub fn focus_window_by_label(app: &AppHandle, label: &str) {
    crate::reveal_window_by_label(app, label);
    if let Some(window) = app.get_webview_window(label) {
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

pub fn on_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    if matches!(
        event,
        tauri::WindowEvent::CloseRequested { .. } | tauri::WindowEvent::Destroyed
    ) {
        document_windows::clear(window);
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
    matches!(arg, BLANK_WINDOW | document_windows::EXPLORER_OPEN)
}

pub async fn print_webview_to_pdf(
    window: &WebviewWindow,
    destination: &Path,
) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use std::sync::{Arc, Mutex};
    use webview2_com::{
        Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_COLOR, ICoreWebView2_7, ICoreWebView2Controller2,
            ICoreWebView2Environment6,
        },
        PrintToPdfCompletedHandler,
    };
    use windows::core::{Interface, PCWSTR};

    let (tx, rx) = tokio::sync::oneshot::channel::<Result<(), String>>();
    let sender = Arc::new(Mutex::new(Some(tx)));
    let error_sender = Arc::clone(&sender);
    let previous_bg = Arc::new(Mutex::new(None::<COREWEBVIEW2_COLOR>));
    let saved_bg = Arc::clone(&previous_bg);
    let destination = destination.to_path_buf();

    window
        .with_webview(move |platform| {
            let start = (|| -> Result<(), String> {
                unsafe {
                    let controller = platform.controller();
                    if let Ok(controller2) = controller.cast::<ICoreWebView2Controller2>() {
                        let mut color = COREWEBVIEW2_COLOR::default();
                        if controller2.DefaultBackgroundColor(&mut color).is_ok() {
                            *saved_bg.lock().unwrap() = Some(color);
                            let Color(r, g, b, a) = PRINT_BG;
                            let _ = controller2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                                A: a,
                                R: r,
                                G: g,
                                B: b,
                            });
                        }
                    }
                    let core_webview = controller.CoreWebView2().map_err(crate::error)?;
                    let webview7: ICoreWebView2_7 = core_webview.cast().map_err(crate::error)?;
                    let env6: ICoreWebView2Environment6 =
                        platform.environment().cast().map_err(crate::error)?;
                    let settings = env6.CreatePrintSettings().map_err(crate::error)?;
                    const PDF_MARGIN_INCHES: f64 = 0.75;
                    settings
                        .SetMarginTop(PDF_MARGIN_INCHES)
                        .map_err(crate::error)?;
                    settings
                        .SetMarginBottom(PDF_MARGIN_INCHES)
                        .map_err(crate::error)?;
                    settings
                        .SetMarginLeft(PDF_MARGIN_INCHES)
                        .map_err(crate::error)?;
                    settings
                        .SetMarginRight(PDF_MARGIN_INCHES)
                        .map_err(crate::error)?;
                    settings
                        .SetShouldPrintBackgrounds(true)
                        .map_err(crate::error)?;
                    settings
                        .SetShouldPrintHeaderAndFooter(false)
                        .map_err(crate::error)?;
                    settings
                        .SetShouldPrintSelectionOnly(false)
                        .map_err(crate::error)?;
                    let wide_path: Vec<u16> = destination
                        .as_os_str()
                        .encode_wide()
                        .chain(std::iter::once(0))
                        .collect();
                    let done_sender = Arc::clone(&sender);
                    let handler =
                        PrintToPdfCompletedHandler::create(Box::new(move |status, ok| {
                            let outcome = match status {
                                Ok(()) if ok => Ok(()),
                                Ok(()) => Err("WebView2 did not produce a PDF file".into()),
                                Err(err) => Err(format!("Could not export PDF: {err}")),
                            };
                            if let Some(tx) = done_sender.lock().unwrap().take() {
                                let _ = tx.send(outcome);
                            }
                            Ok(())
                        }));
                    webview7
                        .PrintToPdf(PCWSTR(wide_path.as_ptr()), &settings, &handler)
                        .map_err(crate::error)?;
                }
                Ok(())
            })();
            if let Err(err) = start
                && let Some(tx) = error_sender.lock().unwrap().take()
            {
                let _ = tx.send(Err(err));
            }
        })
        .map_err(crate::error)?;

    let outcome = rx.await.map_err(crate::error)?;
    if let Some(color) = previous_bg.lock().unwrap().take() {
        let _ = window.with_webview(move |platform| unsafe {
            if let Ok(controller2) = platform.controller().cast::<ICoreWebView2Controller2>() {
                let _ = controller2.SetDefaultBackgroundColor(color);
            }
        });
    }
    outcome
}
