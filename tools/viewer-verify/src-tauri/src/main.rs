#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

struct Inputs {
    original: Option<PathBuf>,
    replacement: Option<PathBuf>,
    report: Option<PathBuf>,
}

#[tauri::command]
async fn snapshot(
    revision: u8,
    state: tauri::State<'_, Inputs>,
) -> Result<tauri::ipc::Response, String> {
    if revision == 2 {
        return Ok(tauri::ipc::Response::new(
            b"deliberately invalid PDF".to_vec(),
        ));
    }
    let path = if revision == 1 {
        &state.replacement
    } else {
        &state.original
    };
    let path = path
        .as_ref()
        .ok_or("Launch oryc-viewer-verify with a PDF path to preview it")?;
    let metadata = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if metadata.len() > 250 * 1024 * 1024 {
        return Err("PDF exceeds verification size cap".into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
fn self_test_enabled(state: tauri::State<'_, Inputs>) -> bool {
    state.report.is_some()
}

#[tauri::command]
fn record_report(report: String, state: tauri::State<'_, Inputs>) -> Result<(), String> {
    if let Some(path) = &state.report {
        std::fs::write(path, report).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let inputs = Inputs {
        original: args.next().map(PathBuf::from),
        replacement: args.next().map(PathBuf::from),
        report: args.next().map(PathBuf::from),
    };
    tauri::Builder::default()
        .manage(inputs)
        .invoke_handler(tauri::generate_handler![
            snapshot,
            self_test_enabled,
            record_report
        ])
        .run(tauri::generate_context!())
        .expect("Failed to launch Oryc verification");
}
