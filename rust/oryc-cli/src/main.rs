use anyhow::{Context, Result, bail, ensure};
use oryc_core::{DocumentFormat, Target, control, launch::NEW_WINDOW};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if matches!(args.as_slice(), [flag] | [_, flag] if flag == "--help" || flag == "-h")
        && (args.len() == 1
            || matches!(
                args[0].as_str(),
                "open"
                    | "list"
                    | "ls"
                    | "annotate"
                    | "show"
                    | "focus"
                    | "close"
                    | "inspect"
                    | "wait"
            ))
    {
        println!(
            "Oryc — live previews of PDFs, images, and Markdown\n\n\
             Usage: oryc open [--new-window] [--id ID] (LOCAL_FILE | HOST_ALIAS:/absolute/path) [--root DIR]\n\
             \x20      oryc open [--new-window] [--id ID] --remote HOST_ALIAS /absolute/path [--root DIR]\n\
             \x20      oryc open --new-window\n\
             \x20      oryc list [--json]  (alias: ls)\n\
             \x20      oryc annotate --id ID (--rect X,Y,WIDTH,HEIGHT | --page N [--rect X,Y,WIDTH,HEIGHT] | --heading TEXT) [--message TEXT]\n\
             \x20      oryc annotate --id ID --clear\n\
             \x20      oryc show --id ID (--rect X,Y,WIDTH,HEIGHT | --page N [--rect X,Y,WIDTH,HEIGHT] | --heading TEXT)\n\
             \x20      oryc focus --id ID\n\
             \x20      oryc close --id ID\n\
             \x20      oryc inspect --id ID [--json]\n\
             \x20      oryc wait --id ID --ready [--timeout SECONDS] [--json]\n\
             \x20      oryc [LOCAL_FILE | HOST_ALIAS:/absolute/path] [--root DIR]\n\
             \x20      oryc --remote HOST_ALIAS /absolute/path [--root DIR]\n\n\
             --new-window starts an independent window on Windows. Otherwise Oryc reuses the main window when available.\n\
             --id names an open document. List open documents to see their IDs.\n\
             --rect uses image source pixels, or percentages of a PDF page with --page, measured from the top-left.\n\
             --root sets the Markdown asset root on the same host.\n\
             Quote paths containing spaces. SSH credentials are requested in the app."
        );
        return Ok(());
    }
    if args.as_slice() == ["--version"] {
        println!("oryc {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let mut args = args.as_slice();
    let mut new_window = false;
    let mut id = None;
    match args {
        [action, rest @ ..] if action == "list" || action == "ls" => return list(rest),
        [action, rest @ ..] if action == "inspect" || action == "wait" => {
            return inspect(rest, action == "wait");
        }
        [action, rest @ ..] if action == "annotate" || action == "show" => {
            return presentation(rest, action == "annotate");
        }
        [action, rest @ ..] if action == "focus" => {
            return window_action(rest, control::Action::Focus);
        }
        [action, rest @ ..] if action == "close" => {
            return window_action(rest, control::Action::Close);
        }
        [action, rest @ ..] if action == "open" => {
            args = rest;
            loop {
                match args {
                    [flag, rest @ ..] if flag == NEW_WINDOW && !new_window => {
                        ensure!(cfg!(windows), "--new-window is only supported on Windows");
                        new_window = true;
                        args = rest;
                    }
                    [flag, value, rest @ ..] if flag == "--id" && id.is_none() => {
                        control::validate_id(value)?;
                        id = Some(value.clone());
                        args = rest;
                    }
                    _ => break,
                }
            }
            ensure!(
                !args.is_empty() || (new_window && id.is_none()),
                "Expected a file path. Run oryc open --help for usage."
            );
        }
        _ => {}
    }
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
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if new_window {
        command.arg(NEW_WINDOW);
    }
    let pending = if let Some(id) = id {
        let target = target.context("--id requires a file path")?;
        let directory = control_dir()?;
        ensure!(
            !control::list(&directory)?.iter().any(|row| row.id == id),
            "Oryc ID '{id}' is already in use"
        );
        let pending = control::begin_open(&directory)?;
        let request = control::OpenRequest {
            id,
            target,
            root,
            reply: pending.name()?,
        };
        command
            .arg("--agent-open")
            .arg(serde_json::to_string(&request)?);
        Some(pending)
    } else {
        if let Some(target) = target {
            command
                .arg("--open-json")
                .arg(serde_json::to_string(&target)?);
            if let Some(root) = root {
                command.arg("--root").arg(root);
            }
        }
        None
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        detach_launcher_handles();
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let desktop = command
        .spawn()
        .context("Could not launch the Oryc desktop application")?;
    if let Some(pending) = pending {
        pending.wait_for_open(desktop)?;
    }
    Ok(())
}

#[cfg(windows)]
fn detach_launcher_handles() {
    use windows_sys::Win32::{
        Foundation::{HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation},
        System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
    };
    for stream in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // The desktop must not hold the caller's capture pipes open after the CLI exits.
        unsafe {
            let handle = GetStdHandle(stream);
            if !handle.is_null() && handle != INVALID_HANDLE_VALUE {
                SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
}

fn control_dir() -> Result<PathBuf> {
    ensure!(cfg!(windows), "Oryc agent commands require Windows");
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("ORYC_TEST_DATA_DIR") {
        return Ok(control::directory(Path::new(&path)));
    }
    let data = dirs::data_local_dir().context("Could not find the Oryc data directory")?;
    Ok(control::directory(&data.join("dev.sshpdf.desktop")))
}

fn list(args: &[String]) -> Result<()> {
    let json = match args {
        [] => false,
        [flag] if flag == "--json" => true,
        _ => bail!("Usage: oryc list [--json]"),
    };
    let documents = control::list(&control_dir()?)?;
    if json {
        println!("{}", serde_json::to_string(&documents)?);
    } else if documents.is_empty() {
        println!("No open documents.");
    } else {
        let width = documents
            .iter()
            .map(|row| row.id.len())
            .max()
            .unwrap_or(2)
            .max(2);
        println!("{:<width$}  SOURCE", "ID");
        for row in documents {
            println!("{:<width$}  {}", row.id, source(&row.target));
        }
    }
    Ok(())
}

fn source(target: &Target) -> String {
    match target {
        Target::Local { path } => path.clone(),
        Target::Remote { host, path, .. } => format!("{host}:{path}"),
    }
}

fn inspect(mut args: &[String], wait: bool) -> Result<()> {
    let mut id = None;
    let mut json = false;
    let mut ready = false;
    let mut timeout = None;
    while let [flag, rest @ ..] = args {
        match flag.as_str() {
            "--json" if !json => {
                json = true;
                args = rest;
            }
            "--ready" if wait && !ready => {
                ready = true;
                args = rest;
            }
            "--id" | "--timeout" => {
                let [value, rest @ ..] = rest else {
                    bail!("Expected a value after '{flag}'");
                };
                if flag == "--id" && id.is_none() {
                    control::validate_id(value)?;
                    id = Some(value.clone());
                } else if flag == "--timeout" && wait && timeout.is_none() {
                    let seconds = value
                        .parse::<u64>()
                        .context("Use a timeout of 1–300 seconds")?;
                    ensure!(
                        (1..=300).contains(&seconds),
                        "Use a timeout of 1–300 seconds"
                    );
                    timeout = Some(seconds);
                } else {
                    bail!("Unknown or repeated option '{flag}'");
                }
                args = rest;
            }
            _ => bail!("Unknown or repeated option '{flag}'"),
        }
    }
    if wait {
        ensure!(ready, "oryc wait requires --ready");
    }
    let action = if wait {
        control::Action::Wait {
            timeout_seconds: timeout.unwrap_or(30),
        }
    } else {
        control::Action::Inspect
    };
    let inspection = control::send(&control_dir()?, id.context("--id is required")?, action)?
        .context("Oryc did not return the document status")?;
    if json {
        println!("{}", serde_json::to_string(&inspection)?);
    } else {
        println!("{}  {}", inspection.id, source(&inspection.target));
        println!("Format: {:?}", inspection.format);
        println!("Status: {:?}", inspection.status);
        if let Some(revision) = inspection.rendered_revision {
            println!("Rendered revision: {revision}");
        }
        if !inspection.detail.is_empty() {
            println!("{}", inspection.detail);
        }
    }
    Ok(())
}

fn presentation(mut args: &[String], annotate: bool) -> Result<()> {
    let mut id = None;
    let mut rect = None;
    let mut page = None;
    let mut heading = None;
    let mut message = None;
    let mut clear = false;
    while let [flag, rest @ ..] = args {
        if flag == "--clear" && annotate && !clear {
            clear = true;
            args = rest;
            continue;
        }
        let [value, rest @ ..] = rest else {
            bail!("Expected a value after '{flag}'");
        };
        match flag.as_str() {
            "--id" if id.is_none() => id = Some(value.clone()),
            "--rect" if rect.is_none() => rect = Some(rectangle(value)?),
            "--page" if page.is_none() => {
                page = Some(value.parse::<u32>().context("Use a positive page number")?)
            }
            "--heading" if heading.is_none() => heading = Some(value.clone()),
            "--message" if annotate && message.is_none() => message = Some(value.clone()),
            _ => bail!("Unknown or repeated option '{flag}'"),
        }
        args = rest;
    }
    let id = id.context("--id is required")?;
    control::validate_id(&id)?;
    let action = if clear {
        ensure!(
            page.is_none() && heading.is_none() && rect.is_none() && message.is_none(),
            "--clear only accepts --id"
        );
        control::Action::ClearAnnotation
    } else {
        let anchor = anchor(page, heading, rect)?;
        if annotate {
            let annotation = control::Annotation { anchor, message };
            annotation.validate()?;
            control::Action::Annotate { annotation }
        } else {
            anchor.validate()?;
            control::Action::Show { anchor }
        }
    };
    control::send(&control_dir()?, id, action).map(|_| ())
}

fn anchor(
    page: Option<u32>,
    heading: Option<String>,
    rect: Option<control::Rectangle>,
) -> Result<control::Anchor> {
    match (page, heading, rect) {
        (Some(page), None, rect) => Ok(control::Anchor::Pdf { page, rect }),
        (None, Some(heading), None) => Ok(control::Anchor::Markdown { heading }),
        (None, None, Some(rect)) => Ok(control::Anchor::Image { rect }),
        _ => bail!("Specify --rect, --page with an optional --rect, or --heading"),
    }
}

fn rectangle(value: &str) -> Result<control::Rectangle> {
    let coordinates = value
        .split(',')
        .map(|part| part.trim().parse::<u32>())
        .collect::<std::result::Result<Vec<_>, _>>()
        .context("Use four non-negative integers for --rect X,Y,WIDTH,HEIGHT")?;
    let &[x, y, width, height] = coordinates.as_slice() else {
        bail!("Use --rect X,Y,WIDTH,HEIGHT");
    };
    Ok(control::Rectangle {
        x,
        y,
        width,
        height,
    })
}

fn window_action(args: &[String], action: control::Action) -> Result<()> {
    let [flag, id] = args else {
        bail!("Expected --id ID");
    };
    ensure!(flag == "--id", "Expected --id ID");
    control::validate_id(id)?;
    control::send(&control_dir()?, id.clone(), action).map(|_| ())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("oryc: {error:#}");
        std::process::exit(1);
    }
}
