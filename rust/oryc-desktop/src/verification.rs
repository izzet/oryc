//! Local-only test hooks. Writes and process launches are compiled only with `e2e`.
use serde::Serialize;

#[cfg(feature = "e2e")]
fn launcher() -> Result<std::process::Command, String> {
    let desktop = std::env::current_exe().map_err(|e| e.to_string())?;
    let binary = if cfg!(windows) { "oryc.exe" } else { "oryc" };
    let mut command = std::process::Command::new(desktop.with_file_name(binary));
    command.env("ORYC_DESKTOP_PATH", &desktop);
    Ok(command)
}

#[cfg(feature = "e2e")]
fn cli(command: &mut std::process::Command) -> Result<String, String> {
    let output = command.output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().into());
    }
    String::from_utf8(output.stdout).map_err(|e| e.to_string())
}

/// The GUI test runner asks the app to quit by writing this file, because a killed
/// process loses its coverage data.
pub fn watch_for_quit(app: &tauri::AppHandle) {
    #[cfg(feature = "e2e")]
    if let Some(directory) = std::env::var_os("ORYC_TEST_DATA_DIR") {
        let request = std::path::PathBuf::from(directory).join("quit");
        let app = app.clone();
        std::thread::spawn(move || {
            while !request.exists() {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            app.exit(0);
        });
    }
    #[cfg(not(feature = "e2e"))]
    let _ = app;
}

#[derive(Serialize)]
pub struct Plan {
    pub directory: String,
    pub remote: bool,
    pub remote_host: Option<String>,
    pub remote_dir: Option<String>,
    pub child: bool,
    pub process_id: u32,
    pub window_label: String,
    pub single_process_windows: bool,
    pub fixture_port: Option<u16>,
    pub fingerprint: Option<String>,
}

#[cfg(feature = "e2e")]
fn is_child(window: &tauri::WebviewWindow) -> bool {
    std::env::var("ORYC_E2E_CHILD").as_deref() == Ok("1") || crate::is_e2e_child_window(window)
}

#[tauri::command]
pub fn test_plan(window: tauri::WebviewWindow) -> Option<Plan> {
    #[cfg(feature = "e2e")]
    {
        let child = is_child(&window);
        if ((std::env::args().len() <= 1 && window.label() == crate::MAIN_WINDOW) || child)
            && let Some(directory) = std::env::var_os("ORYC_TEST_DATA_DIR")
        {
            return Some(Plan {
                directory: directory.to_string_lossy().into(),
                remote: std::env::var("ORYC_E2E_REMOTE").as_deref() == Ok("1"),
                remote_host: std::env::var("ORYC_E2E_REMOTE_HOST")
                    .ok()
                    .filter(|s| !s.is_empty()),
                remote_dir: std::env::var("ORYC_E2E_REMOTE_DIR")
                    .ok()
                    .filter(|s| !s.is_empty()),
                child,
                process_id: std::process::id(),
                window_label: window.label().to_owned(),
                single_process_windows: cfg!(target_os = "macos"),
                fixture_port: std::env::var("ORYC_E2E_FIXTURE_PORT")
                    .ok()
                    .and_then(|s| s.parse().ok()),
                fingerprint: std::fs::read_to_string(
                    std::path::PathBuf::from(&directory).join("fingerprint.txt"),
                )
                .ok(),
            });
        }
    }
    #[cfg(not(feature = "e2e"))]
    let _ = window;
    None
}

/// The interface's counters from a build instrumented for the GUI tests.
#[tauri::command]
pub async fn test_save_coverage(window: tauri::WebviewWindow, data: String) -> Result<(), String> {
    #[cfg(feature = "e2e")]
    if let Some(directory) = std::env::var_os("ORYC_TEST_DATA_DIR") {
        let directory = std::path::PathBuf::from(directory).join("coverage");
        let file = directory.join(format!("{}-{}.json", std::process::id(), window.label()));
        // Replaced by renaming, so a window that closes mid-write keeps its last copy.
        let partial = file.with_extension("part");
        std::fs::create_dir_all(&directory)
            .and_then(|()| std::fs::write(&partial, data))
            .and_then(|()| std::fs::rename(&partial, &file))
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(feature = "e2e"))]
    let _ = (window, data);
    Ok(())
}

#[tauri::command]
pub async fn test_step(
    window: tauri::WebviewWindow,
    action: String,
    report: Option<String>,
) -> Result<(), String> {
    #[cfg(feature = "e2e")]
    {
        let child = is_child(&window);
        let window_label = window.label().to_owned();
        tauri::async_runtime::spawn_blocking(move || {
            use std::{io::Write, path::PathBuf};
            let directory =
                PathBuf::from(std::env::var_os("ORYC_TEST_DATA_DIR").ok_or("No test directory")?);
            match action.as_str() {
                "missing" => {
                    std::fs::remove_file(directory.join("live.pdf")).map_err(|e| e.to_string())?
                }
                "replace" => std::fs::write(
                    directory.join("live.pdf"),
                    std::fs::read(directory.join("revision-2.pdf")).map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?,
                "invalid" => std::fs::write(directory.join("live.pdf"), b"incomplete invalid PDF")
                    .map_err(|e| e.to_string())?,
                "restore" => std::fs::write(
                    directory.join("live.pdf"),
                    std::fs::read(directory.join("revision-1.pdf")).map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?,
                "image_invalid" => std::fs::write(directory.join("live.png"), b"incomplete PNG")
                    .map_err(|e| e.to_string())?,
                "image_restore" => {
                    std::fs::copy(
                        directory.join("launch screenshot.png"),
                        directory.join("live.png"),
                    )
                    .map_err(|e| e.to_string())?;
                }
                "image_replace" => {
                    std::fs::copy(directory.join("revision-2.png"), directory.join("live.png"))
                        .map_err(|e| e.to_string())?;
                }
                "diagram_broken" => std::fs::write(
                    directory.join("diagram.mmd"),
                    "flowchart LR\n  Source --> Preview\n  Preview -> Comment\n",
                )
                .map_err(|e| e.to_string())?,
                "diagram_restore" => {
                    std::fs::copy(
                        directory.join("revision-1.mmd"),
                        directory.join("diagram.mmd"),
                    )
                    .map_err(|e| e.to_string())?;
                }
                "svg_partial" => {
                    let drawing = std::fs::read(directory.join("revision-2.svg"))
                        .map_err(|e| e.to_string())?;
                    std::fs::write(directory.join("drawing.svg"), &drawing[..drawing.len() / 2])
                        .map_err(|e| e.to_string())?;
                }
                "svg_replace" => {
                    std::fs::copy(
                        directory.join("revision-2.svg"),
                        directory.join("drawing.svg"),
                    )
                    .map_err(|e| e.to_string())?;
                }
                "markdown_replace" => std::fs::write(
                    directory.join("docs/report.md"),
                    "# Updated report\n\n[Next report](./next.md)\n",
                )
                .map_err(|e| e.to_string())?,
                "cli_annotate" | "cli_show" | "cli_comment" => {
                    let args: Vec<String> =
                        serde_json::from_str(report.as_deref().ok_or("Missing CLI arguments")?)
                            .map_err(|e| e.to_string())?;
                    let command = action.strip_prefix("cli_").unwrap();
                    cli(launcher()?.arg(command).args(args))?;
                }
                "launch" => {
                    cli(launcher()?
                        .env("ORYC_E2E_CHILD", "1")
                        .args(["open", "--id", "screenshot"])
                        .arg(directory.join("launch screenshot.png")))?;
                    cli(launcher()?.args([
                        "annotate",
                        "--id",
                        "screenshot",
                        "--rect",
                        "1,2,10,8",
                        "--message",
                        "Generated from the Oryc CLI",
                    ]))?;
                    let documents: Vec<oryc_core::control::OpenDocument> =
                        serde_json::from_str(&cli(launcher()?.args(["list", "--json"]))?)
                            .map_err(|e| e.to_string())?;
                    if documents.len() != 2 || !documents.iter().any(|row| row.id == "screenshot") {
                        return Err(format!(
                            "Expected both windows in the CLI list: {documents:?}"
                        ));
                    }
                    let outside = cli(launcher()?.args([
                        "annotate",
                        "--id",
                        "screenshot",
                        "--rect",
                        "100000,0,10,8",
                    ]));
                    if !outside.is_err_and(|error| error.contains("outside the image")) {
                        return Err("Expected the CLI to reject an out-of-bounds rectangle".into());
                    }
                }
                "open_second" => {
                    let second = directory.join("second.pdf");
                    cli(launcher()?.arg("open").arg(&second))?;
                    let id = oryc_core::launch::target_id(&oryc_core::Target::Local {
                        path: second.to_string_lossy().into_owned(),
                    });
                    let documents: Vec<oryc_core::control::OpenDocument> =
                        serde_json::from_str(&cli(launcher()?.args(["list", "--json"]))?)
                            .map_err(|e| e.to_string())?;
                    if !documents.iter().any(|row| row.id == id) {
                        return Err(format!(
                            "Expected unnamed CLI open to register ID '{id}': {documents:?}"
                        ));
                    }
                }
                "close_second" => {
                    let second = directory.join("second.pdf");
                    let id = oryc_core::launch::target_id(&oryc_core::Target::Local {
                        path: second.to_string_lossy().into_owned(),
                    });
                    cli(launcher()?.args(["close", "--id", &id]))?;
                }
                "report" => {
                    let mut value: serde_json::Value =
                        serde_json::from_str(report.as_deref().ok_or("Missing report")?)
                            .map_err(|e| e.to_string())?;
                    value["process_id"] = std::process::id().into();
                    value["window_label"] = window_label.into();
                    let name = if child {
                        "child-report.json"
                    } else {
                        "report.json"
                    };
                    std::fs::write(
                        directory.join(name),
                        serde_json::to_vec_pretty(&value).map_err(|e| e.to_string())?,
                    )
                    .map_err(|e| e.to_string())?;
                }
                "progress" => {
                    let mut file = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(directory.join("progress.log"))
                        .map_err(|e| e.to_string())?;
                    writeln!(file, "{}", report.unwrap_or_default()).map_err(|e| e.to_string())?;
                }
                _ => return Err("Unknown verification action".into()),
            }
            Ok(())
        })
        .await
        .map_err(|error| error.to_string())?
    }
    #[cfg(not(feature = "e2e"))]
    {
        let _ = (window, action, report);
        Err("Verification hooks are disabled".into())
    }
}

#[tauri::command]
pub fn test_child_report() -> Option<serde_json::Value> {
    #[cfg(feature = "e2e")]
    {
        let directory = std::path::PathBuf::from(std::env::var_os("ORYC_TEST_DATA_DIR")?);
        serde_json::from_slice(&std::fs::read(directory.join("child-report.json")).ok()?).ok()
    }
    #[cfg(not(feature = "e2e"))]
    {
        None
    }
}

#[tauri::command]
pub async fn test_export_pdf(window: tauri::WebviewWindow, file: String) -> Result<u64, String> {
    #[cfg(feature = "e2e")]
    {
        let directory = std::path::PathBuf::from(
            std::env::var_os("ORYC_TEST_DATA_DIR").ok_or("No test directory")?,
        );
        if file.is_empty()
            || file.contains(['/', '\\'])
            || file == "."
            || file == ".."
            || !file.ends_with(".pdf")
        {
            return Err("Invalid PDF test filename".into());
        }
        let destination = directory.join(file);
        crate::print_webview_to_pdf(&window, &destination).await?;
        let bytes = std::fs::read(&destination).map_err(|e| e.to_string())?;
        if !bytes.starts_with(b"%PDF-") {
            return Err("Exported file does not start with %PDF-".into());
        }
        Ok(bytes.len() as u64)
    }
    #[cfg(not(feature = "e2e"))]
    {
        let _ = (window, file);
        Err("Verification PDF export hook is disabled".into())
    }
}
