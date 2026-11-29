fn main() {
    println!("cargo:rerun-if-changed=icons/icon.ico");
    println!("cargo:rerun-if-changed=icons/document.ico");
    // Keep the document icon after Tauri's primary app icon (resource 32512).
    let windows = tauri_build::WindowsAttributes::new()
        .append_rc_content(r#"32513 ICON "icons/document.ico""#);
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .expect("Could not build Oryc's desktop resources");
}
