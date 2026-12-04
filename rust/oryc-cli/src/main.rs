use anyhow::{Context, Result, bail, ensure};
use oryc_core::{DocumentFormat, Target, launch::NEW_WINDOW};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.iter().any(|s| s == "--help" || s == "-h") {
        println!(
            "Oryc — live previews of PDFs, images, and Markdown\n\n\
             Usage: oryc open [--new-window] (LOCAL_FILE | HOST_ALIAS:/absolute/path) [--root DIR]\n\
             \x20      oryc open [--new-window] --remote HOST_ALIAS /absolute/path [--root DIR]\n\
             \x20      oryc open --new-window\n\
             \x20      oryc [LOCAL_FILE | HOST_ALIAS:/absolute/path] [--root DIR]\n\
             \x20      oryc --remote HOST_ALIAS /absolute/path [--root DIR]\n\n\
             --new-window starts an independent window on Windows. Otherwise Oryc reuses the main window when available.\n\
             --root sets the Markdown asset root on the same host.\n\
             Quote paths containing spaces. SSH credentials are requested in the app."
        );
        return Ok(());
    }
    if args.as_slice() == ["--version"] {
        println!("oryc {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let (args, new_window) = match args.as_slice() {
        [action, flag, rest @ ..] if action == "open" && flag == NEW_WINDOW => {
            ensure!(cfg!(windows), "--new-window is only supported on Windows");
            (rest, true)
        }
        [action, rest @ ..] if action == "open" => {
            ensure!(
                !rest.is_empty(),
                "Expected a file path. Run oryc open --help for usage."
            );
            (rest, false)
        }
        _ => (args.as_slice(), false),
    };
    let (args, root) = match args {
        [args @ .., flag, root] if flag == "--root" => (args, Some(root.as_str())),
        args => (args, None),
    };
    let cwd = std::env::current_dir()?;
    let target = match args {
        [] => None,
        [flag, host, path] if flag == "--remote" => {
            oryc_core::launch::validate_host(host)?;
            ensure!(path.starts_with('/'), "Remote path must be absolute");
            Some(Target::Remote {
                host: host.clone(),
                path: path.clone(),
                user: None,
                port: None,
            })
        }
        [value] if !value.starts_with('-') => Some(oryc_core::launch::parse(value, &cwd)?),
        _ => bail!("Expected a file path. Run oryc --help for usage."),
    };
    let root = if let Some(root) = root {
        let source = target.as_ref().context("--root requires a Markdown file")?;
        ensure!(
            DocumentFormat::from_name(source.path()) == DocumentFormat::Markdown,
            "--root requires a Markdown file"
        );
        match source {
            Target::Remote { .. } => {
                ensure!(
                    root.starts_with('/'),
                    "Use an absolute root on the SSH host"
                );
                Some(root.to_owned())
            }
            Target::Local { .. } => {
                let path = Path::new(root);
                Some(cwd.join(path).to_string_lossy().into_owned())
            }
        }
    } else {
        None
    };
    let sibling = std::env::current_exe()?
        .parent()
        .context("Cannot find install directory")?
        .join(if cfg!(windows) {
            "oryc-desktop.exe"
        } else {
            "oryc-desktop"
        });
    let desktop: PathBuf = std::env::var_os("ORYC_DESKTOP_PATH")
        .map(PathBuf::from)
        .unwrap_or(sibling);
    ensure!(
        desktop.is_file(),
        "Desktop application not found at {}. Install Oryc or build the desktop app.",
        desktop.display()
    );
    let mut command = Command::new(desktop);
    if new_window {
        command.arg(NEW_WINDOW);
    }
    if let Some(target) = target {
        command
            .arg("--open-json")
            .arg(serde_json::to_string(&target)?);
        if let Some(root) = root {
            command.arg("--root").arg(root);
        }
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
