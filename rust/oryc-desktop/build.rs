fn main() {
    println!("cargo::rustc-check-cfg=cfg(coverage)");
    println!("cargo:rerun-if-changed=icons/icon.ico");
    println!("cargo:rerun-if-changed=icons/icon.icns");
    println!("cargo:rerun-if-changed=icons/pdf.ico");
    println!("cargo:rerun-if-changed=icons/markdown.ico");
    println!("cargo:rerun-if-changed=icons/image.ico");
    println!("cargo:rerun-if-changed=Info.plist");
    // Keep Jump List icon indices 1 through 3 after Tauri's primary app icon (32512).
    let windows = tauri_build::WindowsAttributes::new()
        .append_rc_content(r#"32513 ICON "icons/pdf.ico""#)
        .append_rc_content(r#"32514 ICON "icons/markdown.ico""#)
        .append_rc_content(r#"32515 ICON "icons/image.ico""#);
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .expect("Could not build Oryc's desktop resources");
}
