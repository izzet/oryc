use crate::{BLANK_WINDOW, WindowRegistry};
use std::{path::Path, sync::Arc, time::Duration};
use tauri::{AppHandle, Manager, WebviewWindow};

/// How long `oryc export` waits for the page to get ready to print.
pub const EXPORT_PREPARE_LIMIT: Duration = Duration::from_secs(15);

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
    Ok(true)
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
    _window: &WebviewWindow,
    _destination: &Path,
) -> Result<(), String> {
    Err("PDF export is currently supported on Windows and macOS".into())
}
