pub fn unsupported_main() -> ! {
    eprintln!("oryc-bridge is currently supported on Windows and macOS.");
    std::process::exit(1);
}
