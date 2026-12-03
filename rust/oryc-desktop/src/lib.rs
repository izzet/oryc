use oryc_core::{App as Core, Browser, DocumentFormat, RemoteEntry, Settings, State, Target, View};
#[cfg(desktop)]
use std::path::Path;
use std::sync::Arc;
use tauri::{Emitter, Manager};
use tauri_plugin_dialog::DialogExt;
#[cfg(target_os = "android")]
mod android;
#[cfg(windows)]
mod document_windows;
#[cfg(windows)]
mod jump_list;
mod verification;

type Service = Arc<Core>;
#[cfg(desktop)]
const OPEN_RECENT: &str = "--open-recent";
#[cfg(windows)]
const NEW_WINDOW: &str = "--new-window";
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

#[tauri::command]
fn state(service: tauri::State<Service>) -> State {
    service.state()
}
#[tauri::command]
async fn open_document(
    target: Target,
    root: Option<String>,
    service: tauri::State<'_, Service>,
) -> Result<String, String> {
    service.open_at(target, root).map_err(error)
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
    service: tauri::State<'_, Service>,
) -> Result<String, String> {
    service
        .open_markdown_link(&id, &relative)
        .await
        .map_err(error)
}
#[tauri::command]
fn open_markdown_url(url: String, app: tauri::AppHandle) -> Result<(), String> {
    let url = tauri::Url::parse(&url).map_err(error)?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Only HTTP and HTTPS links can open in the browser".into());
    }
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_url(url.to_string(), None::<&str>)
        .map_err(error)
}
#[tauri::command]
fn acknowledge(
    id: String,
    generation: u64,
    snapshot: String,
    success: bool,
    service: tauri::State<Service>,
) -> Result<(), String> {
    service
        .acknowledge(&id, generation, &snapshot, success)
        .map_err(error)
}
#[tauri::command]
fn update_view(id: String, view: View, service: tauri::State<Service>) -> Result<(), String> {
    service.update_view(&id, view).map_err(error)
}
#[tauri::command]
fn remove_recent(id: Option<String>, service: tauri::State<Service>) {
    service.remove_recent(id.as_deref());
}
#[tauri::command]
fn update_settings(settings: Settings, service: tauri::State<Service>) -> Result<(), String> {
    service.settings(settings).map_err(error)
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
    service: tauri::State<'_, Service>,
) -> Result<String, String> {
    service.open_browsed(&id, &path).await.map_err(error)
}
#[tauri::command]
async fn cancel_operation(id: String, service: tauri::State<'_, Service>) -> Result<(), String> {
    service.cancel_operation(&id).await;
    Ok(())
}
#[cfg(not(target_os = "android"))]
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
    // Capture the displayed revision before opening the dialog, even if it updates meanwhile.
    let bytes = service.snapshot(&id, &snapshot).await.map_err(error)?;
    let _ = service.release(&id, &snapshot);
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
        #[cfg(not(target_os = "android"))]
        std::fs::write(path.into_path().map_err(error)?, bytes).map_err(error)?;
        #[cfg(target_os = "android")]
        {
            use std::io::Write;
            use tauri_plugin_fs::{FsExt, OpenOptions};

            let mut options = OpenOptions::new();
            options.write(true).truncate(true);
            let mut output = app.fs().open(path, options).map_err(error)?;
            output.write_all(&bytes).map_err(error)?;
        }
    }
    Ok(())
}

#[cfg(desktop)]
fn anyhow_error(message: &str) -> String {
    message.into()
}
#[cfg(desktop)]
fn route(app: &tauri::AppHandle, args: Vec<String>, cwd: &str) {
    let Some(service) = app.try_state::<Service>() else {
        return;
    };
    let mut args = args.into_iter().skip(1);
    #[cfg(windows)]
    let mut args = args.peekable();
    #[cfg(windows)]
    if args
        .peek()
        .is_some_and(|arg| matches!(arg.as_str(), NEW_WINDOW | document_windows::EXPLORER_OPEN))
    {
        args.next();
    }
    let Some(first) = args.next() else {
        return;
    };
    let target = if first == OPEN_RECENT {
        args.next()
            .and_then(|id| service.recents().into_iter().find(|recent| recent.id == id))
            .map(|recent| recent.target)
            .ok_or_else(|| anyhow_error("This file is no longer in Recent files."))
    } else if first == "--open-json" {
        args.next()
            .ok_or_else(|| anyhow_error("Missing launch request"))
            .and_then(|value| serde_json::from_str::<Target>(&value).map_err(|e| e.to_string()))
    } else {
        oryc_core::launch::parse(&first, Path::new(cwd)).map_err(|e| e.to_string())
    };
    let root = match args.next().as_deref() {
        Some("--root") => args.next(),
        _ => None,
    };
    if let Err(error) =
        target.and_then(|target| service.open_at(target, root).map_err(|e| e.to_string()))
    {
        service.launch_error(error);
    }
}
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(desktop)]
    let args: Vec<_> = std::env::args().collect();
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
        (
            matches!(flag, Some(NEW_WINDOW | document_windows::EXPLORER_OPEN)),
            lock,
        )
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
            context.config_mut().identifier = format!("dev.oryc.e2e-{:x}", hasher.finish());
        }
        context
    };
    #[cfg(windows)]
    let builder = if (integrate_taskbar || cfg!(feature = "e2e")) && !separate_window {
        builder.plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                route(&app, args, &cwd);
            });
        }))
    } else {
        builder
    };
    #[cfg(target_os = "android")]
    let builder = builder
        .plugin(android::init())
        .plugin(tauri_plugin_fs::init());

    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .setup(move |app| {
            let handle = app.handle().clone();
            let notify = Arc::new(move || {
                let _ = handle.emit("state-changed", ());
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
            let mut config = app.path().app_config_dir()?;
            let mut cache = app.path().app_cache_dir()?;
            #[cfg(debug_assertions)]
            if let Some(path) = std::env::var_os("ORYC_TEST_DATA_DIR") {
                config = std::path::PathBuf::from(path);
                cache = config.join("cache");
            }
            #[cfg(windows)]
            let jump_list_lock = config.join("jump-list.lock");
            let service = Core::new(config, cache, notify, recents_changed, document_changed)?;
            app.manage(service);
            #[cfg(windows)]
            app.manage(document_windows::Registration::default());
            #[cfg(windows)]
            if integrate_taskbar {
                app.manage(jump_list::State::new(jump_list_lock));
                jump_list::schedule(app.handle());
            }
            #[cfg(desktop)]
            {
                let cwd = std::env::current_dir()?;
                // Core tasks run on Tauri's async runtime, including startup launches.
                let handle = app.handle().clone();
                #[cfg(windows)]
                if let Some(lock) = explorer_lock {
                    tauri::async_runtime::block_on(async {
                        route(&handle, args, &cwd.to_string_lossy());
                    });
                    document_windows::refresh(&handle);
                    drop(lock);
                    return Ok(());
                }
                tauri::async_runtime::spawn(async move {
                    route(&handle, args, &cwd.to_string_lossy());
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            #[cfg(windows)]
            if matches!(event, tauri::WindowEvent::CloseRequested { .. }) {
                document_windows::clear(window);
            }
            #[cfg(not(windows))]
            let _ = (window, event);
        })
        .invoke_handler(tauri::generate_handler![
            state,
            open_document,
            close_document,
            retry,
            snapshot,
            markdown_image,
            open_markdown_link,
            open_markdown_url,
            release_snapshot,
            acknowledge,
            update_view,
            remove_recent,
            update_settings,
            list_hosts,
            respond_auth,
            connect_browser,
            list_directory,
            open_browsed,
            cancel_operation,
            #[cfg(not(target_os = "android"))]
            choose_local,
            #[cfg(target_os = "android")]
            android::choose_local,
            save_to_local,
            verification::test_plan,
            verification::test_step,
            verification::test_child_report
        ])
        .build(context)
        .expect("Could not start Oryc")
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                app.state::<Service>().shutdown();
            }
        });
}
