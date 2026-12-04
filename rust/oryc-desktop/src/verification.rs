//! Local-only test hooks. Writes and process launches are compiled only with `e2e`.
use serde::Serialize;
#[derive(Serialize)]
pub struct Plan {
    pub directory: String,
    pub remote: bool,
    pub child: bool,
    pub process_id: u32,
    pub fixture_port: Option<u16>,
    pub fingerprint: Option<String>,
}

#[cfg(feature = "e2e")]
fn is_child() -> bool {
    #[cfg(windows)]
    return std::env::args().nth(1).as_deref() == Some(crate::NEW_WINDOW);
    #[cfg(not(windows))]
    false
}

#[tauri::command]
pub fn test_plan() -> Option<Plan> {
    #[cfg(feature = "e2e")]
    if let Some(directory) = std::env::var_os("ORYC_TEST_DATA_DIR") {
        return Some(Plan {
            directory: directory.to_string_lossy().into(),
            remote: std::env::var("ORYC_E2E_REMOTE").as_deref() == Ok("1"),
            child: is_child(),
            process_id: std::process::id(),
            fixture_port: std::env::var("ORYC_E2E_FIXTURE_PORT")
                .ok()
                .and_then(|s| s.parse().ok()),
            fingerprint: std::fs::read_to_string(
                std::path::PathBuf::from(&directory).join("fingerprint.txt"),
            )
            .ok(),
        });
    }
    None
}

#[tauri::command]
pub fn test_step(action: String, report: Option<String>) -> Result<(), String> {
    #[cfg(feature = "e2e")]
    {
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
            "image_replace" => {
                std::fs::copy(directory.join("revision-2.png"), directory.join("live.png"))
                    .map_err(|e| e.to_string())?;
            }
            "markdown_replace" => std::fs::write(
                directory.join("docs/report.md"),
                "# Updated report\n\n[Next report](./next.md)\n",
            )
            .map_err(|e| e.to_string())?,
            #[cfg(windows)]
            "launch" => {
                let desktop = std::env::current_exe().map_err(|e| e.to_string())?;
                let status = std::process::Command::new(desktop.with_file_name("oryc.exe"))
                    .env("ORYC_DESKTOP_PATH", &desktop)
                    .arg("open")
                    .arg(crate::NEW_WINDOW)
                    .arg(directory.join("launch screenshot.png"))
                    .status()
                    .map_err(|e| e.to_string())?;
                if !status.success() {
                    return Err(format!("Oryc launcher failed: {status}"));
                }
            }
            "report" => {
                let mut value: serde_json::Value =
                    serde_json::from_str(report.as_deref().ok_or("Missing report")?)
                        .map_err(|e| e.to_string())?;
                value["process_id"] = std::process::id().into();
                let name = if is_child() {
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
    }
    #[cfg(not(feature = "e2e"))]
    {
        let _ = (action, report);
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
