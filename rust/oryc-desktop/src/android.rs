use serde::Deserialize;
use tauri::{
    Manager, Runtime,
    plugin::{Builder, PluginHandle, TauriPlugin},
};

use crate::{Service, error};

struct DocumentPicker<R: Runtime>(PluginHandle<R>);

#[derive(Deserialize)]
struct ImportResult {
    path: Option<String>,
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("oryc-android")
        .setup(|app, api| {
            let picker = api.register_android_plugin("dev.sshpdf.desktop", "DocumentPicker")?;
            app.manage(DocumentPicker(picker));
            Ok(())
        })
        .build()
}

#[tauri::command]
pub async fn choose_local(
    app: tauri::AppHandle,
    service: tauri::State<'_, Service>,
) -> Result<Option<String>, String> {
    let max_bytes = service.state().settings.max_mb * 1024 * 1024;
    let picker = app.state::<DocumentPicker<tauri::Wry>>();
    let result = picker
        .0
        .run_mobile_plugin_async::<ImportResult>(
            "importDocument",
            serde_json::json!({ "maxBytes": max_bytes }),
        )
        .await
        .map_err(error)?;
    Ok(result.path)
}
