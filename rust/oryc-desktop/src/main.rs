#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use oryc_core::{App as Core, Browser, DocumentFormat, RemoteEntry, Settings, State, Target, View};
use oryc_core::{comments, control, paths};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use tauri::{AppHandle, Emitter, Manager, Theme, WebviewWindow, window::Color};
use tauri_plugin_dialog::DialogExt;

mod colors;
#[cfg(windows)]
mod document_windows;
#[cfg(windows)]
mod jump_list;
mod platform;
mod verification;

use colors::{DARK_BG, LIGHT_BG};

pub(crate) type Service = Arc<Core>;
pub(crate) const MAIN_WINDOW: &str = "main";
pub(crate) const BLANK_WINDOW: &str = "--blank";
pub(crate) const AGENT_OPEN: &str = "--agent-open";
const OPEN_RECENT: &str = "--open-recent";
const REVEAL_FALLBACK_MS: u64 = 2_000;

pub(crate) struct ControlDirectory(pub(crate) PathBuf);
struct RuntimeDirectory(PathBuf);
struct HomeDirectory(PathBuf);

pub(crate) struct NewWindowOptions {
    pub(crate) label: String,
    pub(crate) hidden: bool,
    pub(crate) e2e_child: bool,
}

pub(crate) struct WindowSession {
    pub(crate) label: String,
    pub(crate) service: Service,
    revealed: AtomicBool,
    export_waiters: Mutex<HashMap<String, tokio::sync::oneshot::Sender<()>>>,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) hidden: bool,
    #[cfg_attr(not(feature = "e2e"), allow(dead_code))]
    pub(crate) e2e_child: bool,
}

#[derive(Default)]
pub(crate) struct WindowRegistry(Mutex<HashMap<String, Arc<WindowSession>>>);

impl WindowRegistry {
    fn insert(&self, session: Arc<WindowSession>) {
        self.0
            .lock()
            .unwrap()
            .insert(session.label.clone(), session);
    }

    pub(crate) fn get(&self, label: &str) -> Result<Arc<WindowSession>, String> {
        self.0
            .lock()
            .unwrap()
            .get(label)
            .cloned()
            .ok_or_else(|| "This Oryc window is no longer available".to_owned())
    }

    #[cfg_attr(windows, allow(dead_code))]
    pub(crate) fn remove(&self, label: &str) -> Option<Arc<WindowSession>> {
        self.0.lock().unwrap().remove(label)
    }

    pub(crate) fn all(&self) -> Vec<Arc<WindowSession>> {
        self.0.lock().unwrap().values().cloned().collect()
    }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn is_empty(&self) -> bool {
        self.0.lock().unwrap().is_empty()
    }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn find_blank_window(&self) -> Option<String> {
        self.0.lock().unwrap().values().find_map(|session| {
            (!session.hidden && session.service.current_document().is_none())
                .then(|| session.label.clone())
        })
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn next_window_label() -> String {
    format!("doc-{}", uuid::Uuid::new_v4().simple())
}

#[cfg(feature = "e2e")]
pub(crate) fn is_e2e_child_window(window: &WebviewWindow) -> bool {
    window
        .state::<WindowRegistry>()
        .get(window.label())
        .is_ok_and(|session| session.e2e_child)
}

fn session_for(window: &WebviewWindow) -> Result<Arc<WindowSession>, String> {
    window.state::<WindowRegistry>().get(window.label())
}

fn service_for(window: &WebviewWindow) -> Result<Service, String> {
    Ok(session_for(window)?.service.clone())
}

fn configured_theme(theme: &str) -> Option<Theme> {
    match theme {
        "dark" => Some(Theme::Dark),
        "light" => Some(Theme::Light),
        _ => None,
    }
}

fn background_for_theme(theme: Option<Theme>) -> Color {
    match theme {
        Some(Theme::Light) => LIGHT_BG,
        _ => DARK_BG,
    }
}

fn apply_window_appearance(window: &WebviewWindow, theme: &str) {
    let desired = configured_theme(theme);
    let _ = window.set_theme(desired);
    let resolved = desired.or_else(|| window.theme().ok());
    let _ = window.set_background_color(Some(background_for_theme(resolved)));
}

pub(crate) fn reveal_window_by_label(app: &AppHandle, label: &str) {
    let should_show = app
        .try_state::<WindowRegistry>()
        .and_then(|registry| registry.get(label).ok())
        .is_none_or(|session| !session.revealed.swap(true, Ordering::SeqCst));
    if !should_show {
        return;
    }
    if let Some(window) = app.get_webview_window(label) {
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub(crate) fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(error)
}

pub(crate) fn create_document_window(
    app: &AppHandle,
    options: NewWindowOptions,
) -> anyhow::Result<Arc<WindowSession>> {
    let home_dir = app.state::<HomeDirectory>().0.clone();
    let runtime_dir = app.state::<RuntimeDirectory>().0.clone();
    let control_dir = app.state::<ControlDirectory>().0.clone();
    let cache_dir = runtime_dir.join("cache");
    let label = options.label.clone();

    let control_wake = Arc::new(tokio::sync::Notify::new());
    let state_wake = control_wake.clone();
    let notify_handle = app.clone();
    let notify_label = label.clone();
    let notify = Arc::new(move || {
        let _ = notify_handle.emit_to(&notify_label, "state-changed", ());
        // Pending wait/annotate/show requests may be answerable after any state change.
        state_wake.notify_one();
    });
    let document_changed = platform::document_changed_hook(app, &label);
    let recents_changed = platform::recents_changed_hook(app);
    let service = Core::new(
        home_dir,
        cache_dir,
        notify,
        recents_changed,
        document_changed,
    )?;

    if let Ok(control_window) = control::Window::register(&control_dir) {
        let control_window = Arc::new(control_window);
        service.enable_control(control_window.clone());
        let weak_service = Arc::downgrade(&service);
        let handle = app.clone();
        let control_label = label.clone();
        #[cfg(any(windows, target_os = "macos"))]
        let watcher = {
            let wake = control_wake.clone();
            control_window
                .watch_requests(move || wake.notify_one())
                .ok()
        };
        #[cfg(not(any(windows, target_os = "macos")))]
        let watcher: Option<()> = None;
        tauri::async_runtime::spawn(async move {
            let _watcher = watcher;
            // The poll remains a fallback if a change notification is missed.
            let mut interval = tokio::time::interval(std::time::Duration::from_millis(100));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = interval.tick() => {}
                    _ = control_wake.notified() => {}
                }
                let Some(service) = weak_service.upgrade() else {
                    break;
                };
                let control_window = control_window.clone();
                let handle = handle.clone();
                let control_label = control_label.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    let _ = control_window.handle_requests(|request| {
                        control_request(&handle, &control_label, &service, request)
                    });
                })
                .await;
            }
        });
    }

    let initial_theme = service.state().settings.theme;
    let session = Arc::new(WindowSession {
        label: label.clone(),
        service,
        revealed: AtomicBool::new(options.hidden),
        export_waiters: Mutex::new(HashMap::new()),
        hidden: options.hidden,
        e2e_child: options.e2e_child,
    });
    app.state::<WindowRegistry>().insert(session.clone());

    if let Some(mut window_config) = app.config().app.windows.first().cloned() {
        window_config.label = label.clone();
        let desired_theme = configured_theme(&initial_theme);
        let webview_builder = tauri::WebviewWindowBuilder::from_config(app, &window_config)?
            .visible(false)
            .theme(desired_theme)
            .background_color(background_for_theme(desired_theme));
        let webview_builder = platform::configure_webview_builder(webview_builder, &runtime_dir);
        let window = webview_builder.build()?;
        platform::setup_window(&window, desired_theme);
        if desired_theme.is_none() {
            apply_window_appearance(&window, &initial_theme);
        }
        if !options.hidden {
            let fallback_handle = app.clone();
            let fallback_label = label.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(REVEAL_FALLBACK_MS)).await;
                reveal_window_by_label(&fallback_handle, &fallback_label);
            });
        }
    }

    Ok(session)
}

#[tauri::command]
fn app_version() -> String {
    oryc_core::build_version()
}

#[tauri::command]
fn reveal_window(app: AppHandle, window: WebviewWindow) {
    reveal_window_by_label(&app, window.label());
}

#[tauri::command]
fn release_snapshot(id: String, snapshot: String, window: WebviewWindow) -> Result<(), String> {
    service_for(&window)?.release(&id, &snapshot).map_err(error)
}

#[tauri::command]
async fn state(window: WebviewWindow) -> Result<State, String> {
    let service = service_for(&window)?;
    let mut state = blocking(move || service.state()).await?;
    state.recolor_pages = platform::recolor_pages();
    Ok(state)
}

async fn open_or_focus(app: &AppHandle, result: anyhow::Result<String>) -> Result<String, String> {
    match result {
        Ok(id) => Ok(id),
        Err(err) => {
            if let Some(in_use) = err.downcast_ref::<control::IdInUseError>()
                && let Some(control_dir) = app.try_state::<ControlDirectory>()
            {
                let id = in_use.0.clone();
                let directory = control_dir.0.clone();
                let _ = tauri::async_runtime::spawn_blocking(move || {
                    control::send(&directory, id, control::Action::Focus)
                })
                .await;
                return Ok(String::new());
            }
            Err(error(err))
        }
    }
}

#[tauri::command]
async fn open_document(
    target: Target,
    root: Option<String>,
    app: AppHandle,
    window: WebviewWindow,
) -> Result<String, String> {
    let service = service_for(&window)?;
    open_or_focus(&app, service.open_at(target, root)).await
}

#[tauri::command]
async fn open_recent(id: String, app: AppHandle, window: WebviewWindow) -> Result<String, String> {
    let service = service_for(&window)?;
    open_or_focus(&app, service.open_recent(&id)).await
}

#[tauri::command]
fn close_document(id: String, window: WebviewWindow) -> Result<(), String> {
    service_for(&window)?.close(&id).map_err(error)
}

#[tauri::command]
fn retry(id: String, window: WebviewWindow) -> Result<(), String> {
    service_for(&window)?.retry(&id).map_err(error)
}

#[tauri::command]
async fn snapshot(
    id: String,
    snapshot: String,
    window: WebviewWindow,
) -> Result<tauri::ipc::Response, String> {
    service_for(&window)?
        .snapshot(&id, &snapshot)
        .await
        .map(tauri::ipc::Response::new)
        .map_err(error)
}

#[tauri::command]
async fn markdown_image(
    id: String,
    relative: String,
    window: WebviewWindow,
) -> Result<tauri::ipc::Response, String> {
    service_for(&window)?
        .markdown_image(&id, &relative)
        .await
        .map(tauri::ipc::Response::new)
        .map_err(error)
}

#[tauri::command]
async fn open_markdown_link(
    id: String,
    relative: String,
    app: AppHandle,
    window: WebviewWindow,
) -> Result<String, String> {
    let service = service_for(&window)?;
    open_or_focus(&app, service.open_markdown_link(&id, &relative).await).await
}

#[tauri::command]
fn open_markdown_url(url: String) -> Result<(), String> {
    let url = tauri::Url::parse(&url).map_err(error)?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Only HTTP and HTTPS links can open in the browser".into());
    }
    tauri_plugin_opener::open_url(url.as_str(), None::<&str>).map_err(error)
}

#[tauri::command]
async fn acknowledge(
    id: String,
    generation: u64,
    snapshot: String,
    success: bool,
    rendered: Option<control::Rendered>,
    window: WebviewWindow,
) -> Result<(), String> {
    let service = service_for(&window)?;
    blocking(move || {
        service
            .acknowledge(&id, generation, &snapshot, success, rendered)
            .map_err(error)
    })
    .await?
}

#[tauri::command]
fn dismiss_annotation(id: String, token: String, window: WebviewWindow) -> Result<(), String> {
    service_for(&window)?
        .dismiss_annotation(&id, &token)
        .map_err(error)
}

#[tauri::command]
async fn add_comment(
    id: String,
    anchor: comments::CommentAnchor,
    body: String,
    window: WebviewWindow,
) -> Result<comments::Comment, String> {
    let service = service_for(&window)?;
    blocking(move || service.add_comment(&id, anchor, body).map_err(error)).await?
}

#[tauri::command]
async fn reply_comment(
    id: String,
    comment_id: String,
    body: String,
    window: WebviewWindow,
) -> Result<comments::Comment, String> {
    let service = service_for(&window)?;
    blocking(move || service.reply_comment(&id, &comment_id, body).map_err(error)).await?
}

#[tauri::command]
async fn move_comment(
    id: String,
    comment_id: String,
    anchor: comments::CommentAnchor,
    window: WebviewWindow,
) -> Result<comments::Comment, String> {
    let service = service_for(&window)?;
    blocking(move || {
        service
            .move_comment(&id, &comment_id, anchor)
            .map_err(error)
    })
    .await?
}
#[tauri::command]
async fn set_comment_status(
    id: String,
    comment_id: String,
    status: comments::CommentStatus,
    window: WebviewWindow,
) -> Result<comments::Comment, String> {
    let service = service_for(&window)?;
    blocking(move || {
        service
            .set_comment_status(&id, &comment_id, status)
            .map_err(error)
    })
    .await?
}

#[tauri::command]
async fn delete_comment(
    id: String,
    comment_id: String,
    window: WebviewWindow,
) -> Result<(), String> {
    let service = service_for(&window)?;
    blocking(move || service.delete_comment(&id, &comment_id).map_err(error)).await?
}

#[tauri::command]
fn focus_comment(id: String, comment_id: String, window: WebviewWindow) -> Result<(), String> {
    service_for(&window)?
        .focus_comment(&id, &comment_id)
        .map_err(error)
}

#[tauri::command]
async fn update_view(id: String, view: View, window: WebviewWindow) -> Result<(), String> {
    let service = service_for(&window)?;
    blocking(move || service.update_view(&id, view).map_err(error)).await?
}

#[tauri::command]
async fn remove_recent(id: Option<String>, window: WebviewWindow) -> Result<(), String> {
    let service = service_for(&window)?;
    blocking(move || service.remove_recent(id.as_deref())).await
}

#[tauri::command]
async fn update_settings(
    settings: Settings,
    app: AppHandle,
    window: WebviewWindow,
) -> Result<(), String> {
    let theme = settings.theme.clone();
    let service = service_for(&window)?;
    blocking(move || service.settings(settings).map_err(error)).await??;
    for (_, open_window) in app.webview_windows() {
        apply_window_appearance(&open_window, &theme);
        let _ = app.emit_to(open_window.label(), "state-changed", ());
    }
    Ok(())
}

#[tauri::command]
async fn set_page_colors(
    page_colors: String,
    app: AppHandle,
    window: WebviewWindow,
) -> Result<(), String> {
    let service = service_for(&window)?;
    blocking(move || service.set_page_colors(page_colors).map_err(error)).await??;
    for (_, open_window) in app.webview_windows() {
        let _ = app.emit_to(open_window.label(), "state-changed", ());
    }
    Ok(())
}

#[tauri::command]
fn list_hosts() -> Vec<String> {
    oryc_core::ssh::aliases()
}

#[tauri::command]
fn respond_auth(
    id: String,
    values: Option<Vec<String>>,
    window: WebviewWindow,
) -> Result<(), String> {
    service_for(&window)?
        .broker
        .respond(&id, values)
        .map_err(error)
}

#[tauri::command]
async fn connect_browser(
    id: String,
    target: Target,
    window: WebviewWindow,
) -> Result<Browser, String> {
    service_for(&window)?
        .connect_browser(id, target)
        .await
        .map_err(error)
}

#[tauri::command]
async fn list_directory(
    id: String,
    path: String,
    window: WebviewWindow,
) -> Result<Vec<RemoteEntry>, String> {
    service_for(&window)?
        .list_directory(&id, &path)
        .await
        .map_err(error)
}

#[tauri::command]
async fn open_browsed(
    id: String,
    path: String,
    app: AppHandle,
    window: WebviewWindow,
) -> Result<String, String> {
    let service = service_for(&window)?;
    open_or_focus(&app, service.open_browsed(&id, &path).await).await
}

#[tauri::command]
async fn cancel_operation(id: String, window: WebviewWindow) -> Result<(), String> {
    service_for(&window)?.cancel_operation(&id).await;
    Ok(())
}

#[tauri::command]
async fn choose_local(app: AppHandle) -> Result<Option<String>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("Open file")
        .add_filter(
            "Supported files",
            &[
                "pdf", "png", "jpg", "jpeg", "webp", "svg", "mmd", "mermaid", "md", "markdown",
            ],
        )
        .add_filter("All files", &["*"])
        .pick_file(move |path| {
            let _ = tx.send(path.map(|p| p.to_string()));
        });
    rx.await.map_err(error)
}

#[tauri::command]
async fn save_to_local(
    app: AppHandle,
    window: WebviewWindow,
    id: String,
    snapshot: String,
    name: String,
) -> Result<(), String> {
    let service = service_for(&window)?;
    // Lease the displayed cache file before opening the dialog so updates cannot retire it
    // and we avoid holding up to 250 MiB in RAM while the dialog is open.
    let source = service.snapshot_path(&id, &snapshot).map_err(error)?;
    let result = async {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let (description, extensions): (_, &[_]) = match DocumentFormat::from_name(&name) {
            DocumentFormat::Pdf => ("PDF documents", &["pdf"]),
            DocumentFormat::Png => ("PNG images", &["png"]),
            DocumentFormat::Jpeg => ("JPEG images", &["jpg", "jpeg"]),
            DocumentFormat::Webp => ("WebP images", &["webp"]),
            DocumentFormat::Svg => ("SVG images", &["svg"]),
            DocumentFormat::Mermaid => ("Mermaid diagrams", &["mmd", "mermaid"]),
            DocumentFormat::Markdown => ("Markdown files", &["md", "markdown"]),
        };
        app.dialog()
            .file()
            .set_title("Save a copy")
            .set_file_name(&name)
            .add_filter(description, extensions)
            .save_file(move |path| {
                let _ = tx.send(path);
            });
        if let Some(path) = rx.await.map_err(error)? {
            let destination = path.into_path().map_err(error)?;
            tokio::fs::copy(&source, &destination)
                .await
                .map_err(error)?;
        }
        Ok(())
    }
    .await;
    let _ = service.release(&id, &snapshot);
    result
}

fn default_pdf_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".pdf") {
        name.to_owned()
    } else if let Some(stem) = name
        .strip_suffix(".md")
        .or_else(|| name.strip_suffix(".MD"))
        .or_else(|| name.strip_suffix(".markdown"))
        .or_else(|| name.strip_suffix(".MARKDOWN"))
        .or_else(|| {
            lower
                .ends_with(".md")
                .then(|| &name[..name.len() - 3])
                .or_else(|| {
                    lower
                        .ends_with(".markdown")
                        .then(|| &name[..name.len() - 9])
                })
        })
        && !stem.is_empty()
    {
        format!("{stem}.pdf")
    } else if name.is_empty() {
        "document.pdf".into()
    } else {
        format!("{name}.pdf")
    }
}

pub(crate) async fn print_webview_to_pdf(
    window: &WebviewWindow,
    destination: &Path,
) -> Result<(), String> {
    platform::print_webview_to_pdf(window, destination).await
}

#[tauri::command]
fn finish_prepare_export(token: String, window: WebviewWindow) {
    if let Ok(session) = session_for(&window)
        && let Some(tx) = session.export_waiters.lock().unwrap().remove(&token)
    {
        let _ = tx.send(());
    }
}

#[tauri::command]
async fn export_pdf(app: AppHandle, window: WebviewWindow, name: String) -> Result<bool, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let default_name = default_pdf_name(&name);
    app.dialog()
        .file()
        .set_title("Export PDF")
        .set_file_name(&default_name)
        .add_filter("PDF documents", &["pdf"])
        .save_file(move |path| {
            let _ = tx.send(path);
        });
    let Some(path) = rx.await.map_err(error)? else {
        return Ok(false);
    };
    let destination = path.into_path().map_err(error)?;
    print_webview_to_pdf(&window, &destination).await?;
    Ok(true)
}

fn control_request(
    app: &AppHandle,
    label: &str,
    service: &Service,
    request: control::Request,
) -> anyhow::Result<control::Delivery> {
    use control::{Action, Delivery};
    let control::Request {
        id,
        document_id,
        action,
    } = request;
    match action {
        Action::Open { target, root } => {
            service.with_open_document(&id, &document_id, || ())?;
            service.open_named(target, root, id)?;
            platform::focus_window_by_label(app, label);
            Ok(Delivery::Done)
        }
        Action::Annotate { annotation } => {
            Ok(if service.annotate(&id, &document_id, annotation)? {
                Delivery::Done
            } else {
                Delivery::Pending
            })
        }
        Action::ClearAnnotation => {
            service.clear_annotation(&id, &document_id)?;
            Ok(Delivery::Done)
        }
        Action::Show { anchor } => Ok(if service.show(&id, &document_id, anchor)? {
            Delivery::Done
        } else {
            Delivery::Pending
        }),
        Action::Inspect | Action::Wait { .. } => {
            let inspection = service.inspect(&id, &document_id)?;
            if matches!(action, Action::Wait { .. }) && !inspection.ready {
                return Ok(Delivery::Pending);
            }
            Ok(Delivery::Inspection(inspection))
        }
        Action::RefreshComments => {
            service.refresh_comments(&id, &document_id)?;
            Ok(Delivery::Done)
        }
        Action::ExportPdf {
            destination,
            timeout_seconds,
        } => {
            use anyhow::Context;
            let inspection = service.inspect(&id, &document_id)?;
            anyhow::ensure!(
                inspection.format == DocumentFormat::Markdown,
                "PDF export is currently supported for Markdown documents"
            );
            if !inspection.ready {
                if matches!(
                    inspection.status,
                    oryc_core::DocumentStatus::Disconnected
                        | oryc_core::DocumentStatus::Unavailable
                        | oryc_core::DocumentStatus::Invalid
                ) {
                    anyhow::bail!(
                        "{}",
                        if inspection.detail.is_empty() {
                            "Could not load Markdown document for PDF export"
                        } else {
                            inspection.detail.as_str()
                        }
                    );
                }
                return Ok(Delivery::Pending);
            }
            let window = app
                .get_webview_window(label)
                .context("The Oryc window was closed")?;
            let session = app
                .state::<WindowRegistry>()
                .get(label)
                .map_err(anyhow::Error::msg)?;
            let token = control::ephemeral_id("export");
            let (tx, rx) = tokio::sync::oneshot::channel();
            session
                .export_waiters
                .lock()
                .unwrap()
                .insert(token.clone(), tx);
            let _ = app.emit_to(label, "prepare-export-pdf", &token);
            let wait_limit = std::time::Duration::from_secs(timeout_seconds.clamp(5, 60));
            let prepare_limit = wait_limit.min(platform::EXPORT_PREPARE_LIMIT);
            let exported = tauri::async_runtime::block_on(async {
                let mut rx = rx;
                let deadline = tokio::time::Instant::now() + prepare_limit;
                let mut retry = tokio::time::interval(std::time::Duration::from_millis(250));
                retry.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                retry.tick().await;
                eprintln!("PDF export: waiting for the page to prepare");
                loop {
                    tokio::select! {
                        _ = &mut rx => break,
                        _ = tokio::time::sleep_until(deadline) => {
                            eprintln!("PDF export: the page did not prepare in time");
                            break;
                        }
                        _ = retry.tick() => {
                            let _ = app.emit_to(label, "prepare-export-pdf", &token);
                        }
                    }
                }
                print_webview_to_pdf(&window, Path::new(&destination)).await
            });
            session.export_waiters.lock().unwrap().remove(&token);
            exported.map_err(anyhow::Error::msg)?;
            Ok(Delivery::Done)
        }
        Action::Focus | Action::Close => {
            use anyhow::Context;
            let window = app
                .get_webview_window(label)
                .context("The Oryc window was closed")?;
            if matches!(action, Action::Focus) {
                service.with_open_document(&id, &document_id, || {
                    platform::focus_window_by_label(app, label);
                })?;
                return Ok(Delivery::Done);
            }
            service.with_open_document(&id, &document_id, || ())?;
            let service = service.clone();
            Ok(Delivery::AfterReply(Box::new(move || {
                let _ = service.with_open_document(&id, &document_id, || window.close());
            })))
        }
    }
}

pub(crate) fn route_in_window(
    app: &AppHandle,
    label: &str,
    args: Vec<String>,
    cwd: &str,
    startup: bool,
) {
    let Ok(session) = app.state::<WindowRegistry>().get(label) else {
        return;
    };
    let service = session.service.clone();
    let mut args = args.into_iter().skip(1).peekable();
    if args
        .peek()
        .is_some_and(|arg| platform::skip_startup_flag(arg))
    {
        args.next();
    }
    let Some(first) = args.next() else {
        return;
    };
    if first == AGENT_OPEN {
        let opened = (|| -> Option<bool> {
            let request: control::OpenRequest = serde_json::from_str(&args.next()?).ok()?;
            let directory = app.try_state::<ControlDirectory>()?;
            control::respond_to_open(&directory.0, &request.reply, || {
                service
                    .open_named(request.target, request.root, request.id)
                    .map(|_| ())
            })
            .ok()
        })()
        .unwrap_or(false);
        if opened && !startup {
            platform::focus_window_by_label(app, label);
        } else if !opened && startup {
            app.exit(1);
        }
        return;
    }
    let opened = if first == OPEN_RECENT {
        match args.next() {
            Some(id) => service.open_recent(&id),
            None => Err(anyhow::anyhow!("This file is no longer in Recent files.")),
        }
    } else {
        let target = if first == "--open-json" {
            args.next()
                .ok_or_else(|| anyhow::anyhow!("Missing launch request"))
                .and_then(|value| {
                    serde_json::from_str::<Target>(&value).map_err(anyhow::Error::from)
                })
        } else {
            oryc_core::launch::parse(&first, Path::new(cwd))
        };
        let root = match args.next().as_deref() {
            Some("--root") => args.next(),
            _ => None,
        };
        target.and_then(|target| service.open_at(target, root))
    };
    if let Err(err) = opened {
        if let Some(in_use) = err.downcast_ref::<control::IdInUseError>()
            && let Some(control_dir) = app.try_state::<ControlDirectory>()
        {
            let _ = control::send(&control_dir.0, in_use.0.clone(), control::Action::Focus);
            if startup {
                app.exit(0);
            }
            return;
        }
        service.launch_error(err.to_string());
    }
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let hidden_window = args.get(1).is_some_and(|arg| arg == AGENT_OPEN)
        && args
            .get(2)
            .and_then(|raw| serde_json::from_str::<control::OpenRequest>(raw).ok())
            .is_some_and(|request| request.hidden);
    let Some(startup) = platform::prepare_startup(&args) else {
        return;
    };

    let context = platform::configure_context(tauri::generate_context!());
    let builder = platform::configure_builder(tauri::Builder::default(), &startup);

    builder
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            let home_dir = paths::home_dir()?;
            let runtime_dir = paths::runtime_dir()?;
            let control_dir = control::directory(&runtime_dir);
            app.manage(HomeDirectory(home_dir));
            app.manage(RuntimeDirectory(runtime_dir.clone()));
            app.manage(ControlDirectory(control_dir.clone()));
            app.manage(WindowRegistry::default());
            verification::watch_for_quit(app.handle());

            platform::setup_menu(app.handle())?;
            if !platform::setup_app(app, &runtime_dir, &control_dir, hidden_window, &startup)? {
                app.handle().exit(0);
                return Ok(());
            }

            create_document_window(
                app.handle(),
                NewWindowOptions {
                    label: MAIN_WINDOW.to_owned(),
                    hidden: hidden_window,
                    e2e_child: false,
                },
            )?;

            std::thread::spawn(|| {
                if let Err(error) = oryc_core::programs::start_bridge_on_use() {
                    eprintln!("Could not start the Oryc bridge: {error:#}");
                }
            });

            let cwd = std::env::current_dir()?;
            platform::finish_startup_route(app.handle(), MAIN_WINDOW, args, &cwd, startup);
            Ok(())
        })
        .on_window_event(|window, event| {
            platform::on_window_event(window, event);
        })
        .invoke_handler(tauri::generate_handler![
            state,
            app_version,
            reveal_window,
            open_document,
            open_recent,
            close_document,
            retry,
            snapshot,
            markdown_image,
            open_markdown_link,
            open_markdown_url,
            release_snapshot,
            acknowledge,
            dismiss_annotation,
            add_comment,
            reply_comment,
            move_comment,
            set_comment_status,
            delete_comment,
            focus_comment,
            update_view,
            remove_recent,
            update_settings,
            set_page_colors,
            list_hosts,
            respond_auth,
            connect_browser,
            list_directory,
            open_browsed,
            cancel_operation,
            choose_local,
            save_to_local,
            export_pdf,
            finish_prepare_export,
            verification::test_plan,
            verification::test_step,
            verification::test_child_report,
            verification::test_save_coverage,
            verification::test_export_pdf
        ])
        .build(context)
        .expect("Could not start Oryc")
        .run(|app, event| {
            let exiting = matches!(event, tauri::RunEvent::Exit);
            platform::handle_run_event(app, event);
            if exiting {
                oryc_core::coverage::save();
            }
        });
}
