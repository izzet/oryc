#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use oryc_core::{App as Core, Browser, DocumentFormat, RemoteEntry, Settings, State, Target, View};
use oryc_core::{comments, control, paths};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tauri::{Emitter, Manager, Theme, window::Color};
use tauri_plugin_dialog::DialogExt;
mod colors;
#[cfg(windows)]
mod document_windows;
#[cfg(windows)]
mod jump_list;
mod verification;

#[cfg(windows)]
use colors::PRINT_BG;
use colors::{DARK_BG, LIGHT_BG};

type Service = Arc<Core>;
#[cfg(windows)]
pub(crate) const BLANK_WINDOW: &str = "--blank";
const OPEN_RECENT: &str = "--open-recent";
const AGENT_OPEN: &str = "--agent-open";
const REVEAL_FALLBACK_MS: u64 = 2_000;
struct WindowReveal(AtomicBool);
#[cfg(windows)]
#[derive(Default)]
struct ExportPrepWaiters(
    std::sync::Mutex<std::collections::HashMap<String, tokio::sync::oneshot::Sender<()>>>,
);
#[cfg(windows)]
struct ControlDirectory(std::path::PathBuf);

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

fn apply_window_appearance(window: &tauri::WebviewWindow, theme: &str) {
    let desired = configured_theme(theme);
    let _ = window.set_theme(desired);
    let resolved = desired.or_else(|| window.theme().ok());
    let _ = window.set_background_color(Some(background_for_theme(resolved)));
}

fn reveal_main(app: &tauri::AppHandle) {
    let should_show = app
        .try_state::<WindowReveal>()
        .is_none_or(|state| !state.0.swap(true, Ordering::SeqCst));
    if !should_show {
        return;
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[tauri::command]
fn app_version() -> String {
    oryc_core::build_version()
}
#[tauri::command]
fn reveal_window(app: tauri::AppHandle) {
    reveal_main(&app);
}
#[tauri::command]
fn release_snapshot(
    id: String,
    snapshot: String,
    service: tauri::State<Service>,
) -> Result<(), String> {
    service.release(&id, &snapshot).map_err(error)
}
fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(error)
}

#[tauri::command]
async fn state(service: tauri::State<'_, Service>) -> Result<State, String> {
    let service = service.inner().clone();
    blocking(move || service.state()).await
}
async fn open_or_focus(
    app: &tauri::AppHandle,
    result: anyhow::Result<String>,
) -> Result<String, String> {
    match result {
        Ok(id) => Ok(id),
        Err(err) => {
            #[cfg(windows)]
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
    app: tauri::AppHandle,
    service: tauri::State<'_, Service>,
) -> Result<String, String> {
    open_or_focus(&app, service.open_at(target, root)).await
}
#[tauri::command]
async fn open_recent(
    id: String,
    app: tauri::AppHandle,
    service: tauri::State<'_, Service>,
) -> Result<String, String> {
    open_or_focus(&app, service.open_recent(&id)).await
}
#[tauri::command]
fn close_document(id: String, service: tauri::State<Service>) -> Result<(), String> {
    service.close(&id).map_err(error)
}
#[tauri::command]
fn retry(id: String, service: tauri::State<Service>) -> Result<(), String> {
    service.retry(&id).map_err(error)
}
#[tauri::command]
async fn snapshot(
    id: String,
    snapshot: String,
    service: tauri::State<'_, Service>,
) -> Result<tauri::ipc::Response, String> {
    service
        .snapshot(&id, &snapshot)
        .await
        .map(tauri::ipc::Response::new)
        .map_err(error)
}
#[tauri::command]
async fn markdown_image(
    id: String,
    relative: String,
    service: tauri::State<'_, Service>,
) -> Result<tauri::ipc::Response, String> {
    service
        .markdown_image(&id, &relative)
        .await
        .map(tauri::ipc::Response::new)
        .map_err(error)
}
#[tauri::command]
async fn open_markdown_link(
    id: String,
    relative: String,
    app: tauri::AppHandle,
    service: tauri::State<'_, Service>,
) -> Result<String, String> {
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
    service: tauri::State<'_, Service>,
) -> Result<(), String> {
    let service = service.inner().clone();
    blocking(move || {
        service
            .acknowledge(&id, generation, &snapshot, success, rendered)
            .map_err(error)
    })
    .await?
}
#[tauri::command]
fn dismiss_annotation(
    id: String,
    token: String,
    service: tauri::State<Service>,
) -> Result<(), String> {
    service.dismiss_annotation(&id, &token).map_err(error)
}
#[tauri::command]
async fn add_comment(
    id: String,
    anchor: comments::CommentAnchor,
    body: String,
    service: tauri::State<'_, Service>,
) -> Result<comments::Comment, String> {
    let service = service.inner().clone();
    blocking(move || service.add_comment(&id, anchor, body).map_err(error)).await?
}
#[tauri::command]
async fn reply_comment(
    id: String,
    comment_id: String,
    body: String,
    service: tauri::State<'_, Service>,
) -> Result<comments::Comment, String> {
    let service = service.inner().clone();
    blocking(move || service.reply_comment(&id, &comment_id, body).map_err(error)).await?
}
#[tauri::command]
async fn move_comment(
    id: String,
    comment_id: String,
    anchor: comments::CommentAnchor,
    service: tauri::State<'_, Service>,
) -> Result<comments::Comment, String> {
    let service = service.inner().clone();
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
    service: tauri::State<'_, Service>,
) -> Result<comments::Comment, String> {
    let service = service.inner().clone();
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
    service: tauri::State<'_, Service>,
) -> Result<(), String> {
    let service = service.inner().clone();
    blocking(move || service.delete_comment(&id, &comment_id).map_err(error)).await?
}
#[tauri::command]
fn focus_comment(
    id: String,
    comment_id: String,
    service: tauri::State<Service>,
) -> Result<(), String> {
    service.focus_comment(&id, &comment_id).map_err(error)
}
#[tauri::command]
async fn update_view(
    id: String,
    view: View,
    service: tauri::State<'_, Service>,
) -> Result<(), String> {
    let service = service.inner().clone();
    blocking(move || service.update_view(&id, view).map_err(error)).await?
}
#[tauri::command]
async fn remove_recent(
    id: Option<String>,
    service: tauri::State<'_, Service>,
) -> Result<(), String> {
    let service = service.inner().clone();
    blocking(move || service.remove_recent(id.as_deref())).await
}
#[tauri::command]
async fn update_settings(
    settings: Settings,
    app: tauri::AppHandle,
    service: tauri::State<'_, Service>,
) -> Result<(), String> {
    let theme = settings.theme.clone();
    let service = service.inner().clone();
    blocking(move || service.settings(settings).map_err(error)).await??;
    if let Some(window) = app.get_webview_window("main") {
        apply_window_appearance(&window, &theme);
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
    service: tauri::State<Service>,
) -> Result<(), String> {
    service.broker.respond(&id, values).map_err(error)
}
#[tauri::command]
async fn connect_browser(
    id: String,
    target: Target,
    service: tauri::State<'_, Service>,
) -> Result<Browser, String> {
    service.connect_browser(id, target).await.map_err(error)
}
#[tauri::command]
async fn list_directory(
    id: String,
    path: String,
    service: tauri::State<'_, Service>,
) -> Result<Vec<RemoteEntry>, String> {
    service.list_directory(&id, &path).await.map_err(error)
}
#[tauri::command]
async fn open_browsed(
    id: String,
    path: String,
    app: tauri::AppHandle,
    service: tauri::State<'_, Service>,
) -> Result<String, String> {
    open_or_focus(&app, service.open_browsed(&id, &path).await).await
}
#[tauri::command]
async fn cancel_operation(id: String, service: tauri::State<'_, Service>) -> Result<(), String> {
    service.cancel_operation(&id).await;
    Ok(())
}
#[tauri::command]
async fn choose_local(app: tauri::AppHandle) -> Result<Option<String>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("Open file")
        .add_filter(
            "Supported files",
            &["pdf", "png", "jpg", "jpeg", "webp", "md", "markdown"],
        )
        .add_filter("All files", &["*"])
        .pick_file(move |path| {
            let _ = tx.send(path.map(|p| p.to_string()));
        });
    rx.await.map_err(error)
}

#[tauri::command]
async fn save_to_local(
    app: tauri::AppHandle,
    service: tauri::State<'_, Service>,
    id: String,
    snapshot: String,
    name: String,
) -> Result<(), String> {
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

#[cfg(windows)]
pub(crate) async fn print_webview_to_pdf(
    window: &tauri::WebviewWindow,
    destination: &std::path::Path,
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
                    let core_webview = controller.CoreWebView2().map_err(error)?;
                    let webview7: ICoreWebView2_7 = core_webview.cast().map_err(error)?;
                    let env6: ICoreWebView2Environment6 =
                        platform.environment().cast().map_err(error)?;
                    let settings = env6.CreatePrintSettings().map_err(error)?;
                    const PDF_MARGIN_INCHES: f64 = 0.75;
                    settings.SetMarginTop(PDF_MARGIN_INCHES).map_err(error)?;
                    settings.SetMarginBottom(PDF_MARGIN_INCHES).map_err(error)?;
                    settings.SetMarginLeft(PDF_MARGIN_INCHES).map_err(error)?;
                    settings.SetMarginRight(PDF_MARGIN_INCHES).map_err(error)?;
                    settings.SetShouldPrintBackgrounds(true).map_err(error)?;
                    settings
                        .SetShouldPrintHeaderAndFooter(false)
                        .map_err(error)?;
                    settings.SetShouldPrintSelectionOnly(false).map_err(error)?;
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
                        .map_err(error)?;
                }
                Ok(())
            })();
            if let Err(err) = start
                && let Some(tx) = error_sender.lock().unwrap().take()
            {
                let _ = tx.send(Err(err));
            }
        })
        .map_err(error)?;

    let outcome = rx.await.map_err(error)?;
    if let Some(color) = previous_bg.lock().unwrap().take() {
        let _ = window.with_webview(move |platform| unsafe {
            if let Ok(controller2) = platform.controller().cast::<ICoreWebView2Controller2>() {
                let _ = controller2.SetDefaultBackgroundColor(color);
            }
        });
    }
    outcome
}

#[cfg(not(windows))]
pub(crate) async fn print_webview_to_pdf(
    _window: &tauri::WebviewWindow,
    _destination: &std::path::Path,
) -> Result<(), String> {
    Err("PDF export is only supported on Windows".into())
}

#[tauri::command]
fn finish_prepare_export(
    token: String,
    #[cfg(windows)] waiters: tauri::State<'_, ExportPrepWaiters>,
) {
    #[cfg(windows)]
    if let Some(tx) = waiters.0.lock().unwrap().remove(&token) {
        let _ = tx.send(());
    }
    #[cfg(not(windows))]
    let _ = token;
}

#[tauri::command]
async fn export_pdf(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    name: String,
) -> Result<bool, String> {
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

#[cfg(windows)]
fn focus_main(app: &tauri::AppHandle) {
    reveal_main(app);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}
#[cfg(windows)]
fn control_request(
    app: &tauri::AppHandle,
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
            focus_main(app);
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
                .get_webview_window("main")
                .context("The Oryc window was closed")?;
            let token = control::ephemeral_id("export");
            let (tx, rx) = tokio::sync::oneshot::channel();
            app.state::<ExportPrepWaiters>()
                .0
                .lock()
                .unwrap()
                .insert(token.clone(), tx);
            let _ = app.emit("prepare-export-pdf", &token);
            let wait_limit = std::time::Duration::from_secs(timeout_seconds.clamp(5, 60));
            let exported = tauri::async_runtime::block_on(async {
                let _ = tokio::time::timeout(wait_limit, rx).await;
                print_webview_to_pdf(&window, Path::new(&destination)).await
            });
            app.state::<ExportPrepWaiters>()
                .0
                .lock()
                .unwrap()
                .remove(&token);
            exported.map_err(anyhow::Error::msg)?;
            Ok(Delivery::Done)
        }
        Action::Focus | Action::Close => {
            use anyhow::Context;
            let window = app
                .get_webview_window("main")
                .context("The Oryc window was closed")?;
            if matches!(action, Action::Focus) {
                service.with_open_document(&id, &document_id, || {
                    reveal_main(app);
                    window.unminimize()?;
                    window.set_focus()
                })??;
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
fn route(app: &tauri::AppHandle, args: Vec<String>, cwd: &str, startup: bool) {
    let Some(service) = app.try_state::<Service>() else {
        return;
    };
    let mut args = args.into_iter().skip(1).peekable();
    #[cfg(windows)]
    if args
        .peek()
        .is_some_and(|arg| matches!(arg.as_str(), BLANK_WINDOW | document_windows::EXPLORER_OPEN))
    {
        args.next();
    }
    let Some(first) = args.next() else {
        return;
    };
    if first == AGENT_OPEN {
        #[cfg(windows)]
        {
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
                focus_main(app);
            } else if !opened && startup {
                app.exit(1);
            }
        }
        #[cfg(not(windows))]
        let _ = startup;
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
        #[cfg(windows)]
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
    #[cfg(windows)]
    let (separate_window, explorer_lock) = {
        let flag = args.get(1).map(String::as_str);
        let key = if flag == Some(document_windows::EXPLORER_OPEN) {
            args.get(2).and_then(|path| {
                let cwd = std::env::current_dir().ok()?;
                document_windows::explorer_key(path, &cwd)
            })
        } else {
            None
        };
        let lock = key.as_ref().and_then(document_windows::LaunchLock::acquire);
        if key.as_ref().is_some_and(document_windows::focus) {
            return;
        }
        (args.len() > 1, lock)
    };
    let builder = tauri::Builder::default();
    let context = tauri::generate_context!();
    #[cfg(windows)]
    let integrate_taskbar =
        !cfg!(debug_assertions) || std::env::var_os("ORYC_TEST_DATA_DIR").is_none();
    #[cfg(all(windows, feature = "e2e", debug_assertions))]
    let context = {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut context = context;
        if let Some(directory) = std::env::var_os("ORYC_TEST_DATA_DIR") {
            let mut hasher = DefaultHasher::new();
            directory.hash(&mut hasher);
            // Exercise the real single-instance callback without contacting installed Oryc.
            context.config_mut().identifier = format!("app.oryc.e2e-{:x}", hasher.finish());
        }
        context
    };
    #[cfg(windows)]
    let builder = if (integrate_taskbar || cfg!(feature = "e2e")) && !separate_window {
        builder.plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            if args.get(1).is_none_or(|arg| arg != AGENT_OPEN) {
                focus_main(app);
            }
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                route(&app, args, &cwd, false);
            });
        }))
    } else {
        builder
    };
    builder
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            let handle = app.handle().clone();
            #[cfg(windows)]
            let control_wake = Arc::new(tokio::sync::Notify::new());
            #[cfg(windows)]
            let state_wake = control_wake.clone();
            let notify = Arc::new(move || {
                let _ = handle.emit("state-changed", ());
                // Pending wait/annotate/show requests may be answerable after any state change.
                #[cfg(windows)]
                state_wake.notify_one();
            });
            #[cfg(windows)]
            let document_changed = {
                let handle = app.handle().clone();
                Some(Arc::new(move || document_windows::schedule(&handle))
                    as Arc<dyn Fn() + Send + Sync>)
            };
            #[cfg(not(windows))]
            let document_changed = None;
            #[cfg(windows)]
            let recents_changed = integrate_taskbar.then(|| {
                let handle = app.handle().clone();
                Arc::new(move || jump_list::schedule(&handle)) as Arc<dyn Fn() + Send + Sync>
            });
            #[cfg(not(windows))]
            let recents_changed = None;
            let home_dir = paths::home_dir()?;
            let runtime_dir = paths::runtime_dir()?;
            let cache_dir = runtime_dir.join("cache");
            #[cfg(windows)]
            let jump_list_lock = runtime_dir.join("jump-list.lock");
            #[cfg(windows)]
            let control_dir = control::directory(&runtime_dir);
            let service = Core::new(
                home_dir,
                cache_dir,
                notify,
                recents_changed,
                document_changed,
            )?;
            #[cfg(windows)]
            {
                if let Ok(window) = control::Window::register(&control_dir) {
                    let window = Arc::new(window);
                    service.enable_control(window.clone());
                    let service = Arc::downgrade(&service);
                    let handle = app.handle().clone();
                    let watcher = {
                        let wake = control_wake.clone();
                        window.watch_requests(move || wake.notify_one()).ok()
                    };
                    tauri::async_runtime::spawn(async move {
                        let _watcher = watcher;
                        // The poll remains a fallback if a change notification is missed.
                        let mut interval =
                            tokio::time::interval(std::time::Duration::from_millis(100));
                        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                        loop {
                            tokio::select! {
                                _ = interval.tick() => {}
                                _ = control_wake.notified() => {}
                            }
                            let Some(service) = service.upgrade() else {
                                break;
                            };
                            let window = window.clone();
                            let handle = handle.clone();
                            let _ = tokio::task::spawn_blocking(move || {
                                let _ = window.handle_requests(|request| {
                                    control_request(&handle, &service, request)
                                });
                            })
                            .await;
                        }
                    });
                }
                app.manage(ControlDirectory(control_dir));
            }
            let initial_theme = service.state().settings.theme;
            app.manage(WindowReveal(AtomicBool::new(hidden_window)));
            #[cfg(windows)]
            app.manage(ExportPrepWaiters::default());
            app.manage(service);
            #[cfg(windows)]
            app.manage(document_windows::Registration::default());
            #[cfg(windows)]
            if integrate_taskbar && !hidden_window {
                app.manage(jump_list::State::new(jump_list_lock));
                jump_list::schedule(app.handle());
            }
            if let Some(window_config) = app.config().app.windows.first().cloned() {
                let desired_theme = configured_theme(&initial_theme);
                let webview_builder =
                    tauri::WebviewWindowBuilder::from_config(app.handle(), &window_config)?
                        .visible(false)
                        .theme(desired_theme)
                        .background_color(background_for_theme(desired_theme));
                #[cfg(windows)]
                let webview_builder = webview_builder.data_directory(runtime_dir);
                let window = webview_builder.build()?;
                if desired_theme.is_none() {
                    apply_window_appearance(&window, &initial_theme);
                }
                let fallback_handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(REVEAL_FALLBACK_MS)).await;
                    reveal_main(&fallback_handle);
                });
            }
            let cwd = std::env::current_dir()?;
            // Core tasks run on Tauri's async runtime, including startup launches.
            let handle = app.handle().clone();
            #[cfg(windows)]
            if let Some(lock) = explorer_lock {
                tauri::async_runtime::block_on(async {
                    route(&handle, args, &cwd.to_string_lossy(), true);
                });
                document_windows::refresh(&handle);
                drop(lock);
                return Ok(());
            }
            tauri::async_runtime::spawn(async move {
                route(&handle, args, &cwd.to_string_lossy(), true);
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            #[cfg(windows)]
            if matches!(
                event,
                tauri::WindowEvent::CloseRequested { .. } | tauri::WindowEvent::Destroyed
            ) {
                document_windows::clear(window);
            }
            #[cfg(not(windows))]
            let _ = (window, event);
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
            verification::test_export_pdf
        ])
        .build(context)
        .expect("Could not start Oryc")
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                app.state::<Service>().shutdown();
            }
        });
}
