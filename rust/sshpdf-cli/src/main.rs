use anyhow::{Context, Result, bail, ensure};
use std::{path::PathBuf, process::Command};

fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.iter().any(|s| s == "--help" || s == "-h") {
        println!(
            "Oryc — live PDF previews\n\nUsage: oryc [LOCAL_PDF | HOST_ALIAS:/absolute/path.pdf]\n       oryc --remote HOST_ALIAS /absolute/path.pdf\n\nUses the running Oryc window when available.\nQuote paths containing spaces. SSH credentials are requested in the app."
        );
        return Ok(());
    }
    if args.as_slice() == ["--version"] {
        println!("oryc {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let target = match args.as_slice() {
        [] => None,
        [flag, host, path] if flag == "--remote" => {
            sshpdf_core::launch::validate_host(host)?;
            ensure!(path.starts_with('/'), "Remote path must be absolute");
            Some(sshpdf_core::Target::Remote {
                host: host.clone(),
                path: path.clone(),
                user: None,
                port: None,
            })
        }
        [value] if !value.starts_with('-') => Some(sshpdf_core::launch::parse(
            value,
            &std::env::current_dir()?,
        )?),
        _ => bail!("Expected a PDF path. Run oryc --help for usage."),
    };
    let sibling = std::env::current_exe()?
        .parent()
        .context("Cannot find install directory")?
        .join(if cfg!(windows) {
            "sshpdf-desktop.exe"
        } else {
            "sshpdf-desktop"
        });
    let desktop: PathBuf = std::env::var_os("ORYC_DESKTOP_PATH")
        .or_else(|| std::env::var_os("SSHPDF_DESKTOP_PATH"))
        .map(PathBuf::from)
        .unwrap_or(sibling);
    ensure!(
        desktop.is_file(),
        "Desktop application not found at {}. Install Oryc or build the desktop app.",
        desktop.display()
    );
    let mut command = Command::new(desktop);
    if let Some(target) = target {
        command
            .arg("--open-json")
            .arg(serde_json::to_string(&target)?);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
        .spawn()
        .context("Could not launch the Oryc desktop application")?;
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("oryc: {error:#}");
        std::process::exit(1);
    }
}
