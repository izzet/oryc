use anyhow::{Context, Result, bail, ensure};
use oryc_core::{DocumentFormat, Target, bridge, control, launch, paths};
use std::path::PathBuf;
#[cfg(windows)]
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn usage_text() -> &'static str {
    "Oryc — live previews of PDFs, images, and Markdown\n\n\
     Usage: oryc open [--id ID] (LOCAL_FILE | HOST_ALIAS:/absolute/path) [--root DIR]\n\
     \x20      oryc open [--id ID] --remote HOST_ALIAS /absolute/path [--root DIR]\n\
     \x20      oryc open\n\
     \x20      oryc list [--json]  (alias: ls)\n\
     \x20      oryc annotate --id ID (--rect X,Y,WIDTH,HEIGHT | --page N [--rect X,Y,WIDTH,HEIGHT] | --heading TEXT) [--message TEXT]\n\
     \x20      oryc annotate --id ID --clear\n\
     \x20      oryc show --id ID (--rect X,Y,WIDTH,HEIGHT | --page N [--rect X,Y,WIDTH,HEIGHT] | --heading TEXT)\n\
     \x20      oryc focus --id ID\n\
     \x20      oryc close --id ID\n\
     \x20      oryc inspect --id ID [--json]\n\
     \x20      oryc wait --id ID --ready [--timeout SECONDS] [--json]\n\
     \x20      oryc bridge (start | stop | status [--json] | reload | list | add HOST | remove HOST | herdr-sync on|off)\n\
     \x20      oryc [--id ID] [LOCAL_FILE | HOST_ALIAS:/absolute/path] [--root DIR]\n\
     \x20      oryc [--id ID] --remote HOST_ALIAS /absolute/path [--root DIR]\n\n\
     Every file opens in its own window identified by --id or a deterministic hash of its path.\n\
     Reopening with the same --id or path focuses and updates that window; bare `oryc open` opens Home.\n\
     --id names an open document. List open documents to see their IDs.\n\
     --rect uses image source pixels, or percentages of a PDF page with --page, measured from the top-left.\n\
     --root sets the Markdown asset root on the same host.\n\
     Quote paths containing spaces. SSH credentials are requested in the app."
}

fn is_help_request(args: &[String]) -> bool {
    matches!(args, [flag] | [_, flag] if flag == "--help" || flag == "-h")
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
                    | "bridge"
            ))
}

#[cfg(windows)]
fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let [action, rest @ ..] = args.as_slice()
        && action == "bridge"
        && !matches!(rest, [flag] if flag == "--help" || flag == "-h")
    {
        return run_bridge(rest);
    }
    let cwd = std::env::current_dir()?;
    let mut stdout = std::io::stdout();
    execute(&args, &cwd, &mut stdout)
}

#[cfg(not(windows))]
fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if is_help_request(&args) {
        println!("{}", usage_text());
        return Ok(());
    }
    if args.as_slice() == ["--version"] {
        println!("oryc {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if matches!(args.first().map(String::as_str), Some("bridge")) {
        bail!("oryc bridge must run on the Windows host displaying Oryc");
    }
    let config = load_bridge_config()?;
    let cwd = std::env::current_dir()
        .ok()
        .map(|path| path.to_string_lossy().into_owned());
    let response = bridge::send_request(
        &config,
        &bridge::BridgeRequest {
            token: config.token.clone(),
            args,
            cwd,
        },
    )?;
    if !response.stdout.is_empty() {
        print!("{}", response.stdout);
    }
    if !response.stderr.is_empty() {
        eprint!("{}", response.stderr);
    }
    if !response.ok {
        std::process::exit(if response.exit_code == 0 {
            1
        } else {
            response.exit_code
        });
    }
    Ok(())
}

#[cfg(not(windows))]
fn load_bridge_config() -> Result<bridge::BridgeConfig> {
    if let Ok(path) = std::env::var("ORYC_BRIDGE_CONFIG")
        && !path.is_empty()
    {
        let raw = std::fs::read_to_string(&path)
            .with_context(|| format!("Could not read Oryc bridge config at {path}"))?;
        return Ok(serde_json::from_str(&raw)?);
    }
    if let (Ok(addr), Ok(token)) = (
        std::env::var("ORYC_BRIDGE_ADDR"),
        std::env::var("ORYC_BRIDGE_TOKEN"),
    ) && !addr.is_empty()
        && !token.is_empty()
    {
        return Ok(bridge::BridgeConfig { addr, token });
    }

    let mut candidates = Vec::new();
    if let Ok(home_dir) = paths::home_dir() {
        candidates.push(home_dir.join("bridge.json"));
    }
    if let Some(xdg_config_dir) = std::env::var_os("XDG_CONFIG_HOME") {
        candidates.push(
            PathBuf::from(xdg_config_dir)
                .join("oryc")
                .join("bridge.json"),
        );
    }
    if let Some(home_dir) = dirs::home_dir() {
        candidates.push(home_dir.join(".config").join("oryc").join("bridge.json"));
    }
    if let Some(config_dir) = dirs::config_dir() {
        candidates.push(config_dir.join("oryc").join("bridge.json"));
    }
    for path in &candidates {
        if path.is_file() {
            let raw = std::fs::read_to_string(path).with_context(|| {
                format!("Could not read Oryc bridge config at {}", path.display())
            })?;
            return Ok(serde_json::from_str(&raw)?);
        }
    }
    bail!(
        "No Oryc bridge configured. Start the Oryc Herdr bridge on Windows or set ORYC_BRIDGE_ADDR and ORYC_BRIDGE_TOKEN."
    );
}

#[cfg(windows)]
fn bridge_dir() -> Result<PathBuf> {
    Ok(bridge::directory(&paths::runtime_dir()?))
}

#[cfg(windows)]
fn resolve_bridge_exe() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("ORYC_BRIDGE_PATH") {
        let path = PathBuf::from(path);
        ensure!(
            path.is_file(),
            "ORYC_BRIDGE_PATH not found at {}",
            path.display()
        );
        return Ok(path);
    }
    let sibling = std::env::current_exe()?
        .parent()
        .context("Cannot find install directory")?
        .join("oryc-bridge.exe");
    ensure!(
        sibling.is_file(),
        "Bridge executable not found at {}. Install Oryc or build oryc-bridge.",
        sibling.display()
    );
    Ok(sibling)
}

#[cfg(windows)]
fn start_bridge_daemon(bridge_dir: &Path) -> Result<bridge::DaemonEndpoint> {
    use std::{
        os::windows::process::CommandExt,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

    if let Some(endpoint) = bridge::load_endpoint(bridge_dir)? {
        return Ok(endpoint);
    }
    let exe = resolve_bridge_exe()?;
    let mut command = Command::new(&exe);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    detach_launcher_handles();
    command.creation_flags(CREATE_NO_WINDOW);
    let mut child = command
        .spawn()
        .with_context(|| format!("Could not launch {}", exe.display()))?;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Some(endpoint) = bridge::load_endpoint(bridge_dir)? {
            return Ok(endpoint);
        }
        if let Some(status) = child.try_wait()? {
            bail!("Oryc bridge exited before starting ({status})");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    bail!("Timed out waiting for Oryc bridge daemon to start");
}

#[cfg(windows)]
fn print_bridge_status(status: &bridge::DaemonStatus, json: bool) -> Result<()> {
    if json {
        println!(
            "{}",
            serde_json::to_string(&serde_json::json!({
                "running": true,
                "pid": status.pid,
                "include_herdr_machines": status.include_herdr_machines,
                "hosts": status.hosts,
            }))?
        );
        return Ok(());
    }
    println!(
        "Oryc bridge running (pid {}, herdr sync: {})",
        status.pid,
        if status.include_herdr_machines {
            "on"
        } else {
            "off"
        }
    );
    if status.hosts.is_empty() {
        println!("No bridged hosts configured. Add one with `oryc bridge add HOST`.");
    } else {
        for host in &status.hosts {
            let ports = match (host.remote_port, host.local_port) {
                (Some(remote), Some(local)) => format!(" (remote :{remote} -> local :{local})"),
                (_, Some(local)) => format!(" (local :{local})"),
                _ => String::new(),
            };
            let detail = if host.detail.is_empty() {
                String::new()
            } else {
                format!(" — {}", host.detail)
            };
            println!(
                "  {:<22} {:<15} [{}]{ports}{detail}",
                host.alias, host.state, host.source
            );
        }
    }
    Ok(())
}

#[cfg(windows)]
fn run_bridge(args: &[String]) -> Result<()> {
    let bridge_dir = bridge_dir()?;
    let home_dir = paths::home_dir()?;
    match args {
        [sub] if sub == "start" => {
            let endpoint = start_bridge_daemon(&bridge_dir)?;
            let resp = bridge::send_control(&endpoint, bridge::ControlCommand::Status)?;
            if let Some(status) = resp.status {
                print_bridge_status(&status, false)?;
            } else {
                println!("Oryc bridge running (pid {}).", endpoint.pid);
            }
        }
        [sub] if sub == "stop" => {
            let Some(endpoint) = bridge::load_endpoint(&bridge_dir)? else {
                println!("Oryc bridge is not running.");
                return Ok(());
            };
            let resp = bridge::send_control(&endpoint, bridge::ControlCommand::Stop)?;
            ensure!(resp.ok, "{}", resp.error);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while std::time::Instant::now() < deadline {
                if bridge::load_endpoint(&bridge_dir)?.is_none() {
                    println!("Oryc bridge stopped.");
                    return Ok(());
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            bail!("Timed out waiting for Oryc bridge to stop");
        }
        [sub, rest @ ..] if sub == "status" => {
            let json = match rest {
                [] => false,
                [flag] if flag == "--json" => true,
                _ => bail!("Usage: oryc bridge status [--json]"),
            };
            let Some(endpoint) = bridge::load_endpoint(&bridge_dir)? else {
                if json {
                    println!(r#"{{"running":false,"hosts":[]}}"#);
                } else {
                    println!("Oryc bridge is not running.");
                }
                return Ok(());
            };
            let resp = bridge::send_control(&endpoint, bridge::ControlCommand::Status)?;
            ensure!(resp.ok, "{}", resp.error);
            if let Some(status) = resp.status {
                print_bridge_status(&status, json)?;
            }
        }
        [sub] if sub == "reload" => {
            let endpoint = start_bridge_daemon(&bridge_dir)?;
            let resp = bridge::send_control(&endpoint, bridge::ControlCommand::Reload)?;
            ensure!(resp.ok, "{}", resp.error);
            if let Some(status) = resp.status {
                print_bridge_status(&status, false)?;
            }
        }
        [sub] if sub == "list" => {
            let config = bridge::load_hosts(&home_dir)?;
            println!(
                "Herdr machine sync: {}",
                if config.include_herdr_machines {
                    "on"
                } else {
                    "off"
                }
            );
            if config.hosts.is_empty() {
                println!("Explicit hosts: (none)");
            } else {
                println!("Explicit hosts:");
                for host in config.hosts {
                    println!("  {host}");
                }
            }
        }
        [sub, host] if sub == "add" => {
            oryc_core::launch::validate_host(host)?;
            bridge::update_hosts(&home_dir, |config| {
                if !config.hosts.iter().any(|existing| existing == host) {
                    config.hosts.push(host.clone());
                }
                Ok(())
            })?;
            if let Some(endpoint) = bridge::load_endpoint(&bridge_dir)? {
                let _ = bridge::send_control(&endpoint, bridge::ControlCommand::Reload);
                println!("Added '{host}' and reloaded Oryc bridge.");
            } else {
                println!("Added '{host}'. Run `oryc bridge start` to connect.");
            }
        }
        [sub, host] if sub == "remove" => {
            oryc_core::launch::validate_host(host)?;
            let mut removed = false;
            bridge::update_hosts(&home_dir, |config| {
                let before = config.hosts.len();
                config.hosts.retain(|existing| existing != host);
                removed = config.hosts.len() < before;
                Ok(())
            })?;
            if let Some(endpoint) = bridge::load_endpoint(&bridge_dir)? {
                let _ = bridge::send_control(&endpoint, bridge::ControlCommand::Reload);
            }
            if removed {
                println!("Removed '{host}'.");
            } else {
                println!("Host '{host}' was not in the explicit list.");
            }
        }
        [sub, mode] if sub == "herdr-sync" && matches!(mode.as_str(), "on" | "off") => {
            let enabled = mode == "on";
            bridge::update_hosts(&home_dir, |config| {
                config.include_herdr_machines = enabled;
                Ok(())
            })?;
            if let Some(endpoint) = bridge::load_endpoint(&bridge_dir)? {
                let _ = bridge::send_control(&endpoint, bridge::ControlCommand::Reload);
            }
            println!("Herdr machine sync: {mode}.");
        }
        _ => bail!(
            "Usage: oryc bridge (start | stop | status [--json] | reload | list | add HOST | remove HOST | herdr-sync on|off)"
        ),
    }
    Ok(())
}

#[cfg(windows)]
#[derive(Debug, PartialEq, Eq)]
enum OpenPlan {
    Blank,
    Document {
        id: Option<String>,
        target: Target,
        root: Option<String>,
    },
}

#[cfg(windows)]
fn parse_open_plan(mut args: &[String], cwd: &Path) -> Result<OpenPlan> {
    if let [action, rest @ ..] = args
        && action == "open"
    {
        args = rest;
    }
    let mut id = None;
    while let [flag, value, rest @ ..] = args {
        if flag == "--id" && id.is_none() {
            control::validate_id(value)?;
            id = Some(value.clone());
            args = rest;
        } else {
            break;
        }
    }
    let (args, root) = match args {
        [args @ .., flag, root] if flag == "--root" => (args, Some(root.as_str())),
        args => (args, None),
    };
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
        [value] if !value.starts_with('-') => Some(oryc_core::launch::parse(value, cwd)?),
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
    match target {
        Some(target) => Ok(OpenPlan::Document { id, target, root }),
        None => {
            ensure!(id.is_none(), "--id requires a file path");
            Ok(OpenPlan::Blank)
        }
    }
}

#[cfg(windows)]
fn execute(args: &[String], cwd: &Path, out: &mut impl Write) -> Result<()> {
    if is_help_request(args) {
        writeln!(out, "{}", usage_text())?;
        return Ok(());
    }
    if args == ["--version"] {
        writeln!(out, "oryc {}", env!("CARGO_PKG_VERSION"))?;
        return Ok(());
    }
    match args {
        [action, rest @ ..] if action == "list" || action == "ls" => return list(rest, out),
        [action, rest @ ..] if action == "inspect" || action == "wait" => {
            return inspect(rest, action == "wait", out);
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
        _ => {}
    }
    let plan = parse_open_plan(args, cwd)?;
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
    let (mut command, pending) = match plan {
        OpenPlan::Document { id, target, root } => {
            let id = id.unwrap_or_else(|| launch::target_id(&target));
            let directory = control_dir()?;
            if control::list(&directory)?.iter().any(|row| row.id == id) {
                control::send(&directory, id, control::Action::Open { target, root })?;
                let _ = out;
                return Ok(());
            }
            ensure!(
                desktop.is_file(),
                "Desktop application not found at {}. Install Oryc or build the desktop app.",
                desktop.display()
            );
            let pending = control::begin_open(&directory)?;
            let request = control::OpenRequest {
                id,
                target,
                root,
                reply: pending.name()?,
            };
            let mut command = Command::new(desktop);
            command
                .arg("--agent-open")
                .arg(serde_json::to_string(&request)?);
            (command, Some(pending))
        }
        OpenPlan::Blank => {
            ensure!(
                desktop.is_file(),
                "Desktop application not found at {}. Install Oryc or build the desktop app.",
                desktop.display()
            );
            let mut command = Command::new(desktop);
            command.arg("--blank");
            (command, None)
        }
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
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
    let _ = out;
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

#[cfg(windows)]
fn control_dir() -> Result<PathBuf> {
    Ok(control::directory(&paths::runtime_dir()?))
}

#[cfg(windows)]
fn list(args: &[String], out: &mut impl Write) -> Result<()> {
    let json = match args {
        [] => false,
        [flag] if flag == "--json" => true,
        _ => bail!("Usage: oryc list [--json]"),
    };
    let documents = control::list(&control_dir()?)?;
    if json {
        writeln!(out, "{}", serde_json::to_string(&documents)?)?;
    } else if documents.is_empty() {
        writeln!(out, "No open documents.")?;
    } else {
        let width = documents
            .iter()
            .map(|row| row.id.len())
            .max()
            .unwrap_or(2)
            .max(2);
        writeln!(out, "{:<width$}  SOURCE", "ID")?;
        for row in documents {
            writeln!(out, "{:<width$}  {}", row.id, source(&row.target))?;
        }
    }
    Ok(())
}

#[cfg(windows)]
fn source(target: &Target) -> String {
    match target {
        Target::Local { path } => path.clone(),
        Target::Remote { host, path, .. } => format!("{host}:{path}"),
    }
}

#[cfg(windows)]
fn inspect(mut args: &[String], wait: bool, out: &mut impl Write) -> Result<()> {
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
        writeln!(out, "{}", serde_json::to_string(&inspection)?)?;
    } else {
        writeln!(out, "{}  {}", inspection.id, source(&inspection.target))?;
        writeln!(out, "Format: {:?}", inspection.format)?;
        writeln!(out, "Status: {:?}", inspection.status)?;
        if let Some(revision) = inspection.rendered_revision {
            writeln!(out, "Rendered revision: {revision}")?;
        }
        if !inspection.detail.is_empty() {
            writeln!(out, "{}", inspection.detail)?;
        }
    }
    Ok(())
}

#[cfg(windows)]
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

#[cfg(windows)]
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

#[cfg(windows)]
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

#[cfg(windows)]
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

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn owned(values: &[&str]) -> Vec<String> {
        values.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn parses_open_routes_and_rejects_legacy_new_window() {
        let cwd = Path::new("C:/work");
        assert_eq!(parse_open_plan(&[], cwd).unwrap(), OpenPlan::Blank);
        assert_eq!(
            parse_open_plan(&owned(&["open"]), cwd).unwrap(),
            OpenPlan::Blank
        );
        assert_eq!(
            parse_open_plan(&owned(&["--id", "fig", "chart.png"]), cwd).unwrap(),
            OpenPlan::Document {
                id: Some("fig".into()),
                target: Target::Local {
                    path: "C:/work\\chart.png".into(),
                },
                root: None,
            }
        );
        assert_eq!(
            parse_open_plan(
                &owned(&["open", "--id", "fig", "devbox:/out/chart.png"]),
                cwd
            )
            .unwrap(),
            OpenPlan::Document {
                id: Some("fig".into()),
                target: Target::Remote {
                    host: "devbox".into(),
                    path: "/out/chart.png".into(),
                    user: None,
                    port: None,
                },
                root: None,
            }
        );
        assert!(parse_open_plan(&owned(&["open", "--id", "fig"]), cwd).is_err());
        assert!(parse_open_plan(&owned(&["open", "--new-window", "chart.png"]), cwd).is_err());
    }
}
