use anyhow::{Context, Result, bail, ensure};
use oryc_core::{DocumentFormat, Target, bridge, comments, control, launch, paths};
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
     \x20      oryc inspect --id ID [--wait [--timeout SECONDS]] [--json]\n\
     \x20      oryc export (--id ID | LOCAL_FILE | HOST_ALIAS:/absolute/path) [-o FILE.pdf] [--root DIR] [--timeout SECONDS]\n\
     \x20      oryc export --remote HOST_ALIAS /absolute/path [-o FILE.pdf] [--root DIR] [--timeout SECONDS]\n\
     \x20      oryc comment (list | add | reply | resolve | reopen | delete) (--id ID | TARGET) ...\n\
     \x20      oryc bridge (start | stop | status [--json] | reload | list | add HOST [--wsl [DISTRO]] | reconnect HOST [--wsl [DISTRO]] | remove HOST | herdr-sync on|off)\n\
     \x20      oryc [--id ID] [LOCAL_FILE | HOST_ALIAS:/absolute/path] [--root DIR]\n\
     \x20      oryc [--id ID] --remote HOST_ALIAS /absolute/path [--root DIR]\n\
     \x20      oryc --version\n\n\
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
                    | "export"
                    | "comment"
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
    if matches!(args.as_slice(), [flag] if flag == "--version" || flag == "-V") {
        println!("oryc {}", oryc_core::build_version());
        return Ok(());
    }
    if matches!(args.first().map(String::as_str), Some("bridge")) {
        bail!("oryc bridge must run on the Windows host displaying Oryc");
    }
    if matches!(args.first().map(String::as_str), Some("export")) {
        bail!("oryc export must run on the Windows host displaying Oryc");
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
            let origin = if host.transport.is_empty() || host.transport == "ssh" {
                host.source.clone()
            } else {
                format!("{}, {}", host.source, host.transport)
            };
            let detail = if host.state == "auth_needed" {
                if host.detail.is_empty() {
                    format!(" — run `oryc bridge reconnect {}`", host.alias)
                } else {
                    format!(
                        " — {}; run `oryc bridge reconnect {}`",
                        host.detail, host.alias
                    )
                }
            } else if host.detail.is_empty() {
                String::new()
            } else {
                format!(" — {}", host.detail)
            };
            println!(
                "  {:<22} {:<15} [{}]{ports}{detail}",
                host.alias, host.state, origin
            );
        }
    }
    Ok(())
}

#[cfg(windows)]
fn parse_bridge_host_args(args: &[String]) -> Result<(String, bridge::HostTransport, bool)> {
    let mut host: Option<String> = None;
    let mut use_wsl = false;
    let mut distro: Option<String> = None;
    let mut idx = 0;
    while idx < args.len() {
        let arg = &args[idx];
        if arg == "--wsl" {
            use_wsl = true;
            if let Some(next) = args.get(idx + 1)
                && !next.starts_with('-')
                && host.is_some()
            {
                bridge::validate_wsl_distro(next)?;
                distro = Some(next.clone());
                idx += 2;
                continue;
            }
        } else if let Some(value) = arg.strip_prefix("--wsl=") {
            use_wsl = true;
            if !value.is_empty() {
                bridge::validate_wsl_distro(value)?;
                distro = Some(value.to_owned());
            }
        } else if arg.starts_with('-') {
            bail!("Unknown option '{arg}'");
        } else if host.is_none() {
            host = Some(arg.clone());
        } else if use_wsl && distro.is_none() {
            bridge::validate_wsl_distro(arg)?;
            distro = Some(arg.clone());
        } else {
            bail!("Unexpected argument '{arg}'");
        }
        idx += 1;
    }
    let host = host.context("Usage: oryc bridge add HOST [--wsl [DISTRO]]")?;
    oryc_core::launch::validate_host(&host)?;
    let transport = if use_wsl {
        bridge::HostTransport::Wsl { distro }
    } else {
        bridge::HostTransport::Ssh
    };
    Ok((host, transport, use_wsl))
}

#[cfg(windows)]
fn authenticate_wsl_host(host: &str, distro: Option<&str>) -> Result<()> {
    let control = bridge::ensure_wsl_ssh_ready_for_host(distro, host)?;

    match bridge::check_wsl_control_master(distro, &control, host, true)? {
        bridge::WslControlMasterState::Active => {
            println!("WSL session for '{host}' is already active.");
            return Ok(());
        }
        bridge::WslControlMasterState::StaleSocketRemoved(path) => {
            println!("Removed stale WSL SSH control socket ({path}).");
        }
        bridge::WslControlMasterState::Inactive => {}
    }

    println!("Authenticating '{host}' via WSL (enter password/OTP below if prompted)...");
    let _ = std::io::stdout().flush();

    let mut command = Command::new("wsl.exe");
    command.env("WSL_UTF8", "1");
    command.args(bridge::wsl_exec_prefix(distro));
    command.arg("ssh");
    command.args(["-M", "-N", "-f", "-o", "ConnectTimeout=10"]);
    command.args(control.ssh_mux_args(true));
    command.arg(host);
    let status = command
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .context("Failed to launch WSL interactive SSH authentication")?;
    ensure!(
        status.success(),
        "SSH authentication for '{host}' failed inside WSL (exit {})",
        status.code().unwrap_or(1)
    );
    ensure!(
        bridge::check_wsl_control_master(distro, &control, host, false)?
            == bridge::WslControlMasterState::Active,
        "SSH authenticated for '{host}', but no active WSL ControlMaster socket is listening (multiplexing may have been disabled)"
    );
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
                for entry in config.hosts {
                    if entry.transport().is_wsl() {
                        println!("  {} [{}]", entry.host(), entry.transport().label());
                    } else {
                        println!("  {}", entry.host());
                    }
                }
            }
        }
        [sub, rest @ ..] if sub == "add" => {
            let (host, transport, _) = parse_bridge_host_args(rest)?;
            let label = transport.label();
            bridge::update_hosts(&home_dir, |config| {
                config.upsert_host(host.clone(), transport.clone());
                Ok(())
            })?;
            if let Some(endpoint) = bridge::load_endpoint(&bridge_dir)? {
                let _ = bridge::send_control(&endpoint, bridge::ControlCommand::Reload);
                println!("Added '{host}' ({label}) and reloaded Oryc bridge.");
            } else {
                println!("Added '{host}' ({label}). Run `oryc bridge start` to connect.");
            }
            if let bridge::HostTransport::Wsl { distro } = &transport
                && let Err(error) = bridge::ensure_wsl_ssh_ready(distro.as_deref())
            {
                eprintln!(
                    "Warning: {error:#}. Host saved; check WSL and run `oryc bridge reload` once available."
                );
            }
        }
        [sub, rest @ ..] if sub == "reconnect" => {
            let (host, parsed_transport, wsl_explicit) =
                parse_bridge_host_args(rest).map_err(|_| {
                    anyhow::anyhow!("Usage: oryc bridge reconnect HOST [--wsl [DISTRO]]")
                })?;
            let config = bridge::load_hosts(&home_dir)?;
            let wsl_distro = if wsl_explicit {
                Some(parsed_transport.distro().map(str::to_owned))
            } else if let Some(configured) = config.wsl_distro(&host) {
                Some(configured.map(str::to_owned))
            } else if config.entry(&host).is_some() {
                None
            } else {
                bail!(
                    "Host '{host}' is not configured in Oryc bridge. Add it first with `oryc bridge add {host}` (or `oryc bridge add {host} --wsl`)."
                );
            };
            if let Some(distro) = wsl_distro {
                authenticate_wsl_host(&host, distro.as_deref())?;
            }
            let endpoint = start_bridge_daemon(&bridge_dir)?;
            let resp = bridge::send_control(&endpoint, bridge::ControlCommand::Reload)?;
            ensure!(resp.ok, "{}", resp.error);
            let mut latest = resp.status;
            let settle_deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while std::time::Instant::now() < settle_deadline {
                let pending = latest.as_ref().is_some_and(|status| {
                    status.hosts.iter().any(|entry| {
                        entry.alias == host
                            && matches!(
                                entry.state.as_str(),
                                "connecting" | "auth_needed" | "reconnecting"
                            )
                    })
                });
                if !pending {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
                if let Ok(polled) = bridge::send_control(&endpoint, bridge::ControlCommand::Status)
                    && polled.ok
                    && polled.status.is_some()
                {
                    latest = polled.status;
                }
            }
            if let Some(status) = latest {
                print_bridge_status(&status, false)?;
            }
        }
        [sub, host] if sub == "remove" => {
            oryc_core::launch::validate_host(host)?;
            let mut removed = false;
            bridge::update_hosts(&home_dir, |config| {
                removed = config.remove_host(host);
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
            "Usage: oryc bridge (start | stop | status [--json] | reload | list | add HOST [--wsl [DISTRO]] | reconnect HOST [--wsl [DISTRO]] | remove HOST | herdr-sync on|off)"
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
fn parse_optional_target(args: &[String], cwd: &Path) -> Result<Option<Target>> {
    match args {
        [] => Ok(None),
        [flag, host, path] if flag == "--remote" => {
            oryc_core::launch::validate_host(host)?;
            ensure!(path.starts_with('/'), "Remote path must be absolute");
            Ok(Some(Target::Remote {
                host: host.clone(),
                path: path.clone(),
                user: None,
                port: None,
            }))
        }
        [value] if !value.starts_with('-') => Ok(Some(oryc_core::launch::parse(value, cwd)?)),
        _ => bail!("Expected a file path. Run oryc --help for usage."),
    }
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
    let target = parse_optional_target(args, cwd)?;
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
    if matches!(args, [flag] if flag == "--version" || flag == "-V") {
        writeln!(out, "oryc {}", oryc_core::build_version())?;
        return Ok(());
    }
    match args {
        [action, rest @ ..] if action == "list" || action == "ls" => return list(rest, out),
        [action, rest @ ..] if action == "inspect" => return inspect(rest, out),
        [action, rest @ ..] if action == "annotate" || action == "show" => {
            return presentation(rest, action == "annotate");
        }
        [action, rest @ ..] if action == "focus" => {
            return window_action(rest, control::Action::Focus);
        }
        [action, rest @ ..] if action == "close" => {
            return window_action(rest, control::Action::Close);
        }
        [action, rest @ ..] if action == "export" => {
            return run_export(rest, cwd, out);
        }
        [action, rest @ ..] if action == "comment" => {
            return run_comment(rest, cwd, out);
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
                hidden: false,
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
#[derive(Debug, PartialEq, Eq)]
enum ExportSource {
    Id(String),
    Target {
        target: Target,
        root: Option<String>,
    },
}

#[cfg(windows)]
#[derive(Debug, PartialEq, Eq)]
struct ExportPlan {
    source: ExportSource,
    output: PathBuf,
    timeout_seconds: u64,
}

#[cfg(windows)]
fn default_export_pdf_name(path: &str) -> String {
    let file_name = path
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or("document");
    let lower = file_name.to_ascii_lowercase();
    if lower.ends_with(".pdf") {
        file_name.to_owned()
    } else if lower.ends_with(".markdown") && file_name.len() > 9 {
        format!("{}.pdf", &file_name[..file_name.len() - 9])
    } else if lower.ends_with(".md") && file_name.len() > 3 {
        format!("{}.pdf", &file_name[..file_name.len() - 3])
    } else {
        format!("{file_name}.pdf")
    }
}

#[cfg(windows)]
fn parse_export_plan(mut args: &[String], cwd: &Path) -> Result<ExportPlan> {
    let mut id: Option<String> = None;
    let mut output: Option<String> = None;
    let mut root: Option<String> = None;
    let mut timeout: Option<u64> = None;
    let mut remote: Option<(String, String)> = None;
    let mut positional: Option<String> = None;

    while let [token, rest @ ..] = args {
        match token.as_str() {
            "--id" => {
                let [value, rest @ ..] = rest else {
                    bail!("Expected a value after '--id'");
                };
                ensure!(id.is_none(), "Repeated option '--id'");
                control::validate_id(value)?;
                id = Some(value.clone());
                args = rest;
            }
            "-o" | "--output" => {
                let [value, rest @ ..] = rest else {
                    bail!("Expected a file path after '{token}'");
                };
                ensure!(output.is_none(), "Repeated option '--output'");
                output = Some(value.clone());
                args = rest;
            }
            value if value.starts_with("--output=") => {
                ensure!(output.is_none(), "Repeated option '--output'");
                output = Some(value.trim_start_matches("--output=").to_owned());
                args = rest;
            }
            "--root" => {
                let [value, rest @ ..] = rest else {
                    bail!("Expected a directory after '--root'");
                };
                ensure!(root.is_none(), "Repeated option '--root'");
                root = Some(value.clone());
                args = rest;
            }
            "--timeout" => {
                let [value, rest @ ..] = rest else {
                    bail!("Expected a value after '--timeout'");
                };
                ensure!(timeout.is_none(), "Repeated option '--timeout'");
                let seconds = value
                    .parse::<u64>()
                    .context("Use a timeout of 1–300 seconds")?;
                ensure!(
                    (1..=300).contains(&seconds),
                    "Use a timeout of 1–300 seconds"
                );
                timeout = Some(seconds);
                args = rest;
            }
            "--remote" => {
                let [host, path, rest @ ..] = rest else {
                    bail!("Expected HOST_ALIAS and /absolute/path after '--remote'");
                };
                ensure!(
                    remote.is_none() && positional.is_none(),
                    "Provide only one document to export"
                );
                oryc_core::launch::validate_host(host)?;
                ensure!(path.starts_with('/'), "Remote path must be absolute");
                remote = Some((host.clone(), path.clone()));
                args = rest;
            }
            flag if flag.starts_with('-') => bail!("Unknown option '{flag}'"),
            value => {
                ensure!(
                    positional.is_none() && remote.is_none(),
                    "Provide only one document to export"
                );
                positional = Some(value.to_owned());
                args = rest;
            }
        }
    }

    let source = if let Some(id) = id {
        ensure!(
            positional.is_none() && remote.is_none(),
            "Use either --id or a file path, not both"
        );
        ensure!(root.is_none(), "--root cannot be used with --id");
        ensure!(
            output.is_some(),
            "--output (-o) is required when exporting by --id"
        );
        ExportSource::Id(id)
    } else {
        let target = if let Some((host, path)) = remote {
            Target::Remote {
                host,
                path,
                user: None,
                port: None,
            }
        } else if let Some(value) = positional {
            oryc_core::launch::parse(&value, cwd)?
        } else {
            bail!("Provide --id ID or a Markdown file to export. Run oryc --help for usage.");
        };
        ensure!(
            DocumentFormat::from_name(target.path()) == DocumentFormat::Markdown,
            "oryc export currently supports Markdown files"
        );
        let root = if let Some(root) = root {
            match &target {
                Target::Remote { .. } => {
                    ensure!(
                        root.starts_with('/'),
                        "Use an absolute root on the SSH host"
                    );
                    Some(root)
                }
                Target::Local { .. } => {
                    let path = Path::new(&root);
                    Some(
                        if path.is_absolute() {
                            path.to_path_buf()
                        } else {
                            cwd.join(path)
                        }
                        .to_string_lossy()
                        .into_owned(),
                    )
                }
            }
        } else {
            None
        };
        ExportSource::Target { target, root }
    };

    let output = match output {
        Some(raw) => {
            ensure!(
                !raw.trim().is_empty() && !raw.ends_with(['/', '\\']),
                "Output path must be a PDF file path, not a directory"
            );
            let path = PathBuf::from(&raw);
            if path.is_absolute() {
                path
            } else {
                cwd.join(path)
            }
        }
        None => match &source {
            ExportSource::Target { target, .. } => cwd.join(default_export_pdf_name(target.path())),
            ExportSource::Id(_) => unreachable!(),
        },
    };

    Ok(ExportPlan {
        source,
        output,
        timeout_seconds: timeout.unwrap_or(60),
    })
}

#[cfg(windows)]
fn resolve_desktop_exe() -> Result<PathBuf> {
    let sibling = std::env::current_exe()?
        .parent()
        .context("Cannot find install directory")?
        .join("oryc-desktop.exe");
    Ok(std::env::var_os("ORYC_DESKTOP_PATH")
        .map(PathBuf::from)
        .unwrap_or(sibling))
}

#[cfg(windows)]
struct CloseWindowOnDrop {
    directory: PathBuf,
    id: String,
}

#[cfg(windows)]
impl Drop for CloseWindowOnDrop {
    fn drop(&mut self) {
        let _ = control::send(&self.directory, self.id.clone(), control::Action::Close);
    }
}

#[cfg(windows)]
fn run_export(args: &[String], cwd: &Path, out: &mut impl Write) -> Result<()> {
    let plan = parse_export_plan(args, cwd)?;
    ensure!(
        !plan.output.is_dir(),
        "Output path '{}' is a directory",
        plan.output.display()
    );
    if let Some(parent) = plan.output.parent()
        && !parent.as_os_str().is_empty()
    {
        ensure!(
            parent.is_dir(),
            "Output directory '{}' does not exist",
            parent.display()
        );
    }
    let destination = plan.output.to_string_lossy().into_owned();
    let directory = control_dir()?;
    match plan.source {
        ExportSource::Id(id) => {
            control::send(
                &directory,
                id,
                control::Action::ExportPdf {
                    destination: destination.clone(),
                    timeout_seconds: plan.timeout_seconds,
                },
            )?;
        }
        ExportSource::Target { target, root } => {
            let desktop = resolve_desktop_exe()?;
            ensure!(
                desktop.is_file(),
                "Desktop application not found at {}. Install Oryc or build the desktop app.",
                desktop.display()
            );
            let id = control::ephemeral_id("export");
            let pending = control::begin_open(&directory)?;
            let request = control::OpenRequest {
                id: id.clone(),
                target,
                root,
                reply: pending.name()?,
                hidden: true,
            };
            let mut command = Command::new(desktop);
            command
                .arg("--agent-open")
                .arg(serde_json::to_string(&request)?)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            {
                use std::os::windows::process::CommandExt;
                use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
                detach_launcher_handles();
                command.creation_flags(CREATE_NO_WINDOW);
            }
            let child = command
                .spawn()
                .context("Could not launch the Oryc desktop application")?;
            pending.wait_for_open(child)?;
            let _cleanup = CloseWindowOnDrop {
                directory: directory.clone(),
                id: id.clone(),
            };
            control::send(
                &directory,
                id,
                control::Action::ExportPdf {
                    destination: destination.clone(),
                    timeout_seconds: plan.timeout_seconds,
                },
            )?;
        }
    }
    writeln!(out, "{destination}")?;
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
fn inspect(mut args: &[String], out: &mut impl Write) -> Result<()> {
    let mut id = None;
    let mut json = false;
    let mut wait = false;
    let mut timeout = None;
    while let [flag, rest @ ..] = args {
        match flag.as_str() {
            "--json" if !json => {
                json = true;
                args = rest;
            }
            "--wait" if !wait => {
                wait = true;
                args = rest;
            }
            "--id" | "--timeout" => {
                let [value, rest @ ..] = rest else {
                    bail!("Expected a value after '{flag}'");
                };
                if flag == "--id" && id.is_none() {
                    control::validate_id(value)?;
                    id = Some(value.clone());
                } else if flag == "--timeout" && timeout.is_none() {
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
    ensure!(wait || timeout.is_none(), "--timeout requires --wait");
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
        if inspection.open_comments > 0 {
            writeln!(out, "Open comments: {}", inspection.open_comments)?;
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
fn percent_rectangle(value: &str) -> Result<comments::PercentRect> {
    let coordinates = value
        .split(',')
        .map(|part| part.trim().parse::<f64>())
        .collect::<std::result::Result<Vec<_>, _>>()
        .context("Use four numbers for PDF --rect X,Y,WIDTH,HEIGHT (0-100 percent)")?;
    let &[x, y, width, height] = coordinates.as_slice() else {
        bail!("Use --rect X,Y,WIDTH,HEIGHT");
    };
    let rect = comments::PercentRect {
        x,
        y,
        width,
        height,
    };
    rect.validate()?;
    Ok(rect)
}

#[cfg(windows)]
#[derive(Debug, PartialEq)]
enum CommentSource {
    Id(String),
    Target(Target),
}

/// The anchor options given to `comment move`, read once the comment's kind
/// is known.
#[cfg(windows)]
#[derive(Debug, Default, PartialEq)]
struct Place {
    rect: Option<String>,
    page: Option<u32>,
    heading: Option<String>,
    quote: Option<String>,
    occurrence: Option<u32>,
}

#[cfg(windows)]
#[derive(Debug, PartialEq)]
enum CommentAction {
    List {
        source: CommentSource,
        status: Option<comments::CommentStatus>,
        json: bool,
    },
    Wait {
        source: CommentSource,
        timeout_seconds: u64,
        json: bool,
    },
    Add {
        source: CommentSource,
        author: comments::CommentAuthor,
        anchor: comments::CommentAnchor,
        message: String,
        json: bool,
    },
    Reply {
        source: CommentSource,
        comment_id: String,
        author: comments::CommentAuthor,
        message: String,
        json: bool,
    },
    Move {
        source: CommentSource,
        comment_id: String,
        author: comments::CommentAuthor,
        place: Place,
        json: bool,
    },
    SetStatus {
        source: CommentSource,
        comment_id: String,
        status: comments::CommentStatus,
        json: bool,
    },
    Delete {
        source: CommentSource,
        comment_id: String,
        json: bool,
    },
}

#[cfg(windows)]
fn comment_usage() -> &'static str {
    "Usage: oryc comment list (--id ID | TARGET) [--status open|resolved|all] [--wait [--timeout SECONDS]] [--json]\n\
     \x20      oryc comment add (--id ID | TARGET) (--rect X,Y,W,H | --page N [--rect X,Y,W,H] [--quote TEXT] | --heading TEXT [--quote TEXT] [--occurrence N] | --quote TEXT [--occurrence N]) --message TEXT [--author agent|user] [--json]\n\
     \x20      oryc comment reply (--id ID | TARGET) --comment COMMENT_ID --message TEXT [--author agent|user] [--json]\n\
     \x20      oryc comment move (--id ID | TARGET) --comment COMMENT_ID (--rect X,Y,W,H | [--page N] [--rect X,Y,W,H] [--quote TEXT] | [--heading TEXT] [--quote TEXT] [--occurrence N]) [--author agent|user] [--json]\n\
     \x20      oryc comment (resolve | reopen | delete) (--id ID | TARGET) --comment COMMENT_ID [--json]"
}

#[cfg(windows)]
fn parse_comment_author(value: &str) -> Result<comments::CommentAuthor> {
    match value {
        "agent" => Ok(comments::CommentAuthor::Agent),
        "user" => Ok(comments::CommentAuthor::User),
        _ => bail!("Use --author agent or --author user"),
    }
}

#[cfg(windows)]
fn parse_comment_status_filter(value: &str) -> Result<Option<comments::CommentStatus>> {
    match value {
        "open" => Ok(Some(comments::CommentStatus::Open)),
        "resolved" => Ok(Some(comments::CommentStatus::Resolved)),
        "all" => Ok(None),
        _ => bail!("Use --status open, resolved, or all"),
    }
}

#[cfg(windows)]
fn parse_comment_action(args: &[String], cwd: &Path) -> Result<CommentAction> {
    let Some((sub, mut rest)) = args.split_first() else {
        bail!("{}", comment_usage());
    };
    let mut id = None;
    let mut status_filter: Option<Option<comments::CommentStatus>> = None;
    let mut comment_id = None;
    let mut rect_raw = None;
    let mut page = None;
    let mut heading = None;
    let mut quote = None;
    let mut occurrence = None;
    let mut message = None;
    let mut author = None;
    let mut wait = false;
    let mut timeout = None;
    let mut json = false;
    let mut positional: Vec<String> = Vec::new();

    while let Some((token, tail)) = rest.split_first() {
        match token.as_str() {
            "--json" if !json => {
                json = true;
                rest = tail;
            }
            "--wait" if sub == "list" && !wait => {
                wait = true;
                rest = tail;
            }
            "--id" | "--status" | "--comment" | "--rect" | "--page" | "--heading" | "--quote"
            | "--occurrence" | "--message" | "--author" | "--timeout" => {
                let Some((value, next)) = tail.split_first() else {
                    bail!("Expected a value after '{token}'");
                };
                match token.as_str() {
                    "--id" if id.is_none() => {
                        control::validate_id(value)?;
                        id = Some(value.clone());
                    }
                    "--status" if sub == "list" && status_filter.is_none() => {
                        status_filter = Some(parse_comment_status_filter(value)?);
                    }
                    "--comment"
                        if matches!(
                            sub.as_str(),
                            "reply" | "move" | "resolve" | "reopen" | "delete"
                        ) && comment_id.is_none() =>
                    {
                        comment_id = Some(value.clone());
                    }
                    "--rect" if matches!(sub.as_str(), "add" | "move") && rect_raw.is_none() => {
                        rect_raw = Some(value.clone());
                    }
                    "--page" if matches!(sub.as_str(), "add" | "move") && page.is_none() => {
                        page = Some(value.parse::<u32>().context("Use a positive page number")?);
                    }
                    "--heading" if matches!(sub.as_str(), "add" | "move") && heading.is_none() => {
                        heading = Some(value.clone());
                    }
                    "--quote" if matches!(sub.as_str(), "add" | "move") && quote.is_none() => {
                        quote = Some(value.clone());
                    }
                    "--occurrence"
                        if matches!(sub.as_str(), "add" | "move") && occurrence.is_none() =>
                    {
                        occurrence = Some(
                            value
                                .parse::<u32>()
                                .context("Use a positive occurrence number")?,
                        );
                    }
                    "--message" if matches!(sub.as_str(), "add" | "reply") && message.is_none() => {
                        message = Some(value.clone());
                    }
                    "--author"
                        if matches!(sub.as_str(), "add" | "reply" | "move") && author.is_none() =>
                    {
                        author = Some(parse_comment_author(value)?);
                    }
                    "--timeout" if sub == "list" && timeout.is_none() => {
                        let seconds = value
                            .parse::<u64>()
                            .context("Use a timeout of 1–300 seconds")?;
                        ensure!(
                            (1..=300).contains(&seconds),
                            "Use a timeout of 1–300 seconds"
                        );
                        timeout = Some(seconds);
                    }
                    _ => bail!("Unknown or repeated option '{token}'"),
                }
                rest = next;
            }
            "--remote" => {
                ensure!(
                    tail.len() >= 2,
                    "Expected HOST and absolute path after '--remote'"
                );
                positional.push(token.clone());
                positional.push(tail[0].clone());
                positional.push(tail[1].clone());
                rest = &tail[2..];
            }
            other if other.starts_with('-') => bail!("Unknown option '{other}'"),
            value => {
                positional.push(value.to_owned());
                rest = tail;
            }
        }
    }

    let source = match (id, parse_optional_target(&positional, cwd)?) {
        (Some(id), None) => CommentSource::Id(id),
        (None, Some(target)) => CommentSource::Target(target),
        (Some(_), Some(_)) => bail!("Pass either --id ID or a file target, not both"),
        (None, None) => bail!("Specify --id ID or a document target"),
    };

    ensure!(wait || timeout.is_none(), "--timeout requires --wait");
    match sub.as_str() {
        "list" if wait => {
            ensure!(
                matches!(
                    status_filter,
                    None | Some(Some(comments::CommentStatus::Open))
                ),
                "--wait returns open comments only"
            );
            Ok(CommentAction::Wait {
                source,
                timeout_seconds: timeout.unwrap_or(300),
                json,
            })
        }
        "list" => Ok(CommentAction::List {
            source,
            status: status_filter.flatten(),
            json,
        }),
        "add" => {
            let anchor = if let Some(page) = page {
                ensure!(
                    heading.is_none(),
                    "--heading cannot be combined with --page"
                );
                ensure!(
                    occurrence.is_none(),
                    "--occurrence is only supported for Markdown quotes"
                );
                let rect = rect_raw.as_deref().map(percent_rectangle).transpose()?;
                comments::CommentAnchor::Pdf {
                    page,
                    rect,
                    rects: Vec::new(),
                    quote,
                    prefix: None,
                    suffix: None,
                }
            } else if heading.is_some() || quote.is_some() {
                ensure!(
                    rect_raw.is_none(),
                    "--rect requires --page for PDFs, or omit --heading/--quote for images"
                );
                comments::CommentAnchor::Markdown {
                    heading,
                    quote,
                    occurrence,
                }
            } else if let Some(rect) = rect_raw {
                ensure!(
                    occurrence.is_none(),
                    "--occurrence is only supported for Markdown quotes"
                );
                comments::CommentAnchor::Image {
                    rect: rectangle(&rect)?,
                }
            } else {
                bail!("Specify --rect, --page, --heading, or --quote");
            };
            anchor.validate()?;
            Ok(CommentAction::Add {
                source,
                author: author.unwrap_or(comments::CommentAuthor::Agent),
                anchor,
                message: message.context("--message is required")?,
                json,
            })
        }
        "reply" => Ok(CommentAction::Reply {
            source,
            comment_id: comment_id.context("--comment is required")?,
            author: author.unwrap_or(comments::CommentAuthor::Agent),
            message: message.context("--message is required")?,
            json,
        }),
        "move" => Ok(CommentAction::Move {
            source,
            comment_id: comment_id.context("--comment is required")?,
            author: author.unwrap_or(comments::CommentAuthor::Agent),
            place: Place {
                rect: rect_raw,
                page,
                heading,
                quote,
                occurrence,
            },
            json,
        }),
        "resolve" => Ok(CommentAction::SetStatus {
            source,
            comment_id: comment_id.context("--comment is required")?,
            status: comments::CommentStatus::Resolved,
            json,
        }),
        "reopen" => Ok(CommentAction::SetStatus {
            source,
            comment_id: comment_id.context("--comment is required")?,
            status: comments::CommentStatus::Open,
            json,
        }),
        "delete" => Ok(CommentAction::Delete {
            source,
            comment_id: comment_id.context("--comment is required")?,
            json,
        }),
        _ => bail!("{}", comment_usage()),
    }
}

/// Builds the anchor to move a comment to, of the same kind as the one it has.
#[cfg(windows)]
fn moved_anchor(
    current: &comments::CommentAnchor,
    place: Place,
) -> Result<comments::CommentAnchor> {
    let Place {
        rect,
        page,
        heading,
        quote,
        occurrence,
    } = place;
    match current {
        comments::CommentAnchor::Image { .. } => {
            ensure!(
                page.is_none() && heading.is_none() && quote.is_none() && occurrence.is_none(),
                "An image comment moves with --rect alone"
            );
            Ok(comments::CommentAnchor::Image {
                rect: rectangle(&rect.context("Specify --rect for an image comment")?)?,
            })
        }
        comments::CommentAnchor::Pdf { page: before, .. } => {
            ensure!(
                heading.is_none() && occurrence.is_none(),
                "A PDF comment moves with --quote, or --page with --rect"
            );
            ensure!(
                quote.is_some() || rect.is_some(),
                "Specify --quote, or --page with --rect, for a PDF comment"
            );
            ensure!(rect.is_none() || page.is_some(), "--rect requires --page");
            Ok(comments::CommentAnchor::Pdf {
                // Without a page, the old one settles between repeats.
                page: page.unwrap_or(*before),
                rect: rect.as_deref().map(percent_rectangle).transpose()?,
                rects: Vec::new(),
                quote,
                prefix: None,
                suffix: None,
            })
        }
        comments::CommentAnchor::Markdown { .. } => {
            ensure!(
                page.is_none() && rect.is_none(),
                "A Markdown comment moves with --quote or --heading"
            );
            Ok(comments::CommentAnchor::Markdown {
                heading,
                quote,
                occurrence,
            })
        }
    }
}

#[cfg(windows)]
fn resolve_comment_target(source: CommentSource) -> Result<Target> {
    match source {
        CommentSource::Target(mut target) => {
            launch::canonicalize_target(&mut target);
            Ok(target)
        }
        CommentSource::Id(id) => {
            let directory = control_dir()?;
            let row = control::list(&directory)?
                .into_iter()
                .find(|entry| entry.id == id)
                .with_context(|| format!("No open document has Oryc ID '{id}'"))?;
            Ok(row.target)
        }
    }
}

#[cfg(windows)]
fn notify_comments_changed(target: &Target) {
    let Ok(directory) = control_dir() else {
        return;
    };
    let Ok(rows) = control::list(&directory) else {
        return;
    };
    let digest = launch::target_digest(target);
    for row in rows {
        if launch::target_digest(&row.target) == digest {
            let _ = control::send(&directory, row.id, control::Action::RefreshComments);
        }
    }
}

#[cfg(windows)]
fn format_anchor(anchor: &comments::CommentAnchor) -> String {
    match anchor {
        comments::CommentAnchor::Image { rect } => {
            format!(
                "image ({}, {} {}x{})",
                rect.x, rect.y, rect.width, rect.height
            )
        }
        comments::CommentAnchor::Pdf { page, quote, .. } => match quote {
            Some(text) => format!("page {page} \"{text}\""),
            None => format!("page {page}"),
        },
        comments::CommentAnchor::Markdown { heading, quote, .. } => match (heading, quote) {
            (Some(h), Some(q)) => format!("heading '{h}' \"{q}\""),
            (Some(h), None) => format!("heading '{h}'"),
            (None, Some(q)) => format!("\"{q}\""),
            (None, None) => "markdown".into(),
        },
    }
}

#[cfg(windows)]
fn print_comment_summary(comment: &comments::Comment, out: &mut impl Write) -> Result<()> {
    let status = match comment.status {
        comments::CommentStatus::Open => "open",
        comments::CommentStatus::Resolved => "resolved",
    };
    let author = match comment.author {
        comments::CommentAuthor::User => "user",
        comments::CommentAuthor::Agent => "agent",
    };
    writeln!(
        out,
        "{}  [{} · {}]  {}  {}",
        comment.id,
        status,
        author,
        format_anchor(&comment.anchor),
        comment.body
    )?;
    if let Some(moved) = &comment.moved {
        let mover = match moved.by {
            comments::CommentAuthor::User => "user",
            comments::CommentAuthor::Agent => "agent",
        };
        writeln!(
            out,
            "  └─ moved by {mover} from {}",
            format_anchor(&moved.from)
        )?;
    }
    for reply in &comment.replies {
        let reply_author = match reply.author {
            comments::CommentAuthor::User => "user",
            comments::CommentAuthor::Agent => "agent",
        };
        writeln!(out, "  └─ {}: {} ({})", reply.id, reply.body, reply_author)?;
    }
    Ok(())
}

#[cfg(windows)]
fn print_comments(rows: &[comments::Comment], json: bool, out: &mut impl Write) -> Result<()> {
    if json {
        writeln!(out, "{}", serde_json::to_string(&rows)?)?;
    } else if rows.is_empty() {
        writeln!(out, "No comments.")?;
    } else {
        for row in rows {
            print_comment_summary(row, out)?;
        }
    }
    Ok(())
}

#[cfg(windows)]
fn run_comment(args: &[String], cwd: &Path, out: &mut impl Write) -> Result<()> {
    if args.is_empty()
        || matches!(args, [flag] if flag == "--help" || flag == "-h")
        || matches!(args, [_, flag] if flag == "--help" || flag == "-h")
    {
        writeln!(out, "{}", comment_usage())?;
        return Ok(());
    }
    let comments_dir = comments::directory(&paths::home_dir()?);
    match parse_comment_action(args, cwd)? {
        CommentAction::List {
            source,
            status,
            json,
        } => {
            let target = resolve_comment_target(source)?;
            let mut rows = comments::load(&comments_dir, &target)?;
            if let Some(status) = status {
                rows.retain(|row| row.status == status);
            }
            print_comments(&rows, json, out)?;
        }
        CommentAction::Wait {
            source,
            timeout_seconds,
            json,
        } => {
            let target = resolve_comment_target(source)?;
            let timeout = std::time::Duration::from_secs(timeout_seconds);
            let rows = comments::wait_for_user(&comments_dir, &target, timeout)?;
            print_comments(&rows, json, out)?;
        }
        CommentAction::Add {
            source,
            author,
            anchor,
            message,
            json,
        } => {
            let target = resolve_comment_target(source)?;
            let (comment, _) = comments::add(&comments_dir, &target, author, anchor, message)?;
            notify_comments_changed(&target);
            if json {
                writeln!(out, "{}", serde_json::to_string(&comment)?)?;
            } else {
                print_comment_summary(&comment, out)?;
            }
        }
        CommentAction::Reply {
            source,
            comment_id,
            author,
            message,
            json,
        } => {
            let target = resolve_comment_target(source)?;
            let (comment, _) =
                comments::reply(&comments_dir, &target, &comment_id, author, message)?;
            notify_comments_changed(&target);
            if json {
                writeln!(out, "{}", serde_json::to_string(&comment)?)?;
            } else {
                print_comment_summary(&comment, out)?;
            }
        }
        CommentAction::Move {
            source,
            comment_id,
            author,
            place,
            json,
        } => {
            let target = resolve_comment_target(source)?;
            let current = comments::load(&comments_dir, &target)?
                .into_iter()
                .find(|row| row.id == comment_id)
                .with_context(|| format!("No comment with ID '{comment_id}'"))?;
            let anchor = moved_anchor(&current.anchor, place)?;
            let (comment, _) =
                comments::relocate(&comments_dir, &target, &comment_id, author, anchor)?;
            notify_comments_changed(&target);
            if json {
                writeln!(out, "{}", serde_json::to_string(&comment)?)?;
            } else {
                print_comment_summary(&comment, out)?;
            }
        }
        CommentAction::SetStatus {
            source,
            comment_id,
            status,
            json,
        } => {
            let target = resolve_comment_target(source)?;
            let (comment, _) = comments::set_status(&comments_dir, &target, &comment_id, status)?;
            notify_comments_changed(&target);
            if json {
                writeln!(out, "{}", serde_json::to_string(&comment)?)?;
            } else {
                print_comment_summary(&comment, out)?;
            }
        }
        CommentAction::Delete {
            source,
            comment_id,
            json,
        } => {
            let target = resolve_comment_target(source)?;
            comments::delete(&comments_dir, &target, &comment_id)?;
            notify_comments_changed(&target);
            if json {
                writeln!(
                    out,
                    "{}",
                    serde_json::to_string(&serde_json::json!({ "deleted": comment_id }))?
                )?;
            } else {
                writeln!(out, "Deleted comment {comment_id}.")?;
            }
        }
    }
    Ok(())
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

    #[test]
    fn moves_a_comment_within_its_own_kind() {
        let cwd = Path::new("C:/work");
        let CommentAction::Move { place, author, .. } = parse_comment_action(
            &owned(&[
                "move",
                "--id",
                "a",
                "--comment",
                "c1",
                "--quote",
                "new words",
            ]),
            cwd,
        )
        .unwrap() else {
            panic!("expected a move");
        };
        assert_eq!(author, comments::CommentAuthor::Agent);

        let old = comments::CommentAnchor::Pdf {
            page: 3,
            rect: None,
            rects: Vec::new(),
            quote: Some("old words".into()),
            prefix: Some("before".into()),
            suffix: None,
        };
        assert_eq!(
            moved_anchor(&old, place).unwrap(),
            comments::CommentAnchor::Pdf {
                page: 3,
                rect: None,
                rects: Vec::new(),
                quote: Some("new words".into()),
                prefix: None,
                suffix: None,
            }
        );
        for invalid in [
            Place::default(),
            Place {
                rect: Some("1,2,3,4".into()),
                ..Place::default()
            },
            Place {
                heading: Some("Setup".into()),
                ..Place::default()
            },
        ] {
            assert!(moved_anchor(&old, invalid).is_err());
        }
    }

    #[test]
    fn parses_comment_cli_actions() {
        let cwd = Path::new("C:/work");
        assert_eq!(
            parse_comment_action(
                &owned(&["list", "devbox:/out/plot.png", "--status", "open", "--json"]),
                cwd
            )
            .unwrap(),
            CommentAction::List {
                source: CommentSource::Target(Target::Remote {
                    host: "devbox".into(),
                    path: "/out/plot.png".into(),
                    user: None,
                    port: None,
                }),
                status: Some(comments::CommentStatus::Open),
                json: true,
            }
        );
        assert_eq!(
            parse_comment_action(
                &owned(&[
                    "add",
                    "--id",
                    "paper",
                    "--page",
                    "2",
                    "--rect",
                    "10.5,20,30.25,15",
                    "--quote",
                    "loss drops sharply",
                    "--message",
                    "Explain this dip",
                ]),
                cwd,
            )
            .unwrap(),
            CommentAction::Add {
                source: CommentSource::Id("paper".into()),
                author: comments::CommentAuthor::Agent,
                anchor: comments::CommentAnchor::Pdf {
                    page: 2,
                    rect: Some(comments::PercentRect {
                        x: 10.5,
                        y: 20.0,
                        width: 30.25,
                        height: 15.0,
                    }),
                    rects: Vec::new(),
                    quote: Some("loss drops sharply".into()),
                    prefix: None,
                    suffix: None,
                },
                message: "Explain this dip".into(),
                json: false,
            }
        );
        assert!(parse_comment_action(&owned(&["resolve", "--id", "a", "file.png"]), cwd).is_err());

        assert_eq!(
            parse_comment_action(&owned(&["list", "--id", "a", "--wait"]), cwd).unwrap(),
            CommentAction::Wait {
                source: CommentSource::Id("a".into()),
                timeout_seconds: 300,
                json: false,
            }
        );
        for invalid in [
            &["list", "--id", "a", "--wait", "--timeout", "0"][..],
            &["list", "--id", "a", "--wait", "--timeout", "301"],
            &["list", "--id", "a", "--timeout", "30"],
            &["list", "--id", "a", "--wait", "--status", "resolved"],
            &["reply", "--id", "a", "--wait"],
        ] {
            assert!(parse_comment_action(&owned(invalid), cwd).is_err());
        }
    }

    #[cfg(windows)]
    #[test]
    fn parses_bridge_host_and_wsl_flags() {
        assert_eq!(
            parse_bridge_host_args(&owned(&["devbox"])).unwrap(),
            ("devbox".into(), bridge::HostTransport::Ssh, false)
        );
        assert_eq!(
            parse_bridge_host_args(&owned(&["cluster", "--wsl"])).unwrap(),
            (
                "cluster".into(),
                bridge::HostTransport::Wsl { distro: None },
                true
            )
        );
        assert_eq!(
            parse_bridge_host_args(&owned(&["cluster", "--wsl", "Ubuntu-24.04"])).unwrap(),
            (
                "cluster".into(),
                bridge::HostTransport::Wsl {
                    distro: Some("Ubuntu-24.04".into())
                },
                true
            )
        );
        assert_eq!(
            parse_bridge_host_args(&owned(&["--wsl=Ubuntu", "cluster"])).unwrap(),
            (
                "cluster".into(),
                bridge::HostTransport::Wsl {
                    distro: Some("Ubuntu".into())
                },
                true
            )
        );
        assert!(parse_bridge_host_args(&owned(&["cluster", "--wsl", "-bad"])).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn parses_export_plans() {
        let cwd = Path::new(r"C:\work\docs");
        assert_eq!(
            parse_export_plan(&owned(&["notes.md"]), cwd).unwrap(),
            ExportPlan {
                source: ExportSource::Target {
                    target: Target::Local {
                        path: r"C:\work\docs\notes.md".into(),
                    },
                    root: None,
                },
                output: PathBuf::from(r"C:\work\docs\notes.pdf"),
                timeout_seconds: 60,
            }
        );
        assert_eq!(
            parse_export_plan(
                &owned(&["--id", "doc-1", "-o", "out.pdf", "--timeout", "90"]),
                cwd,
            )
            .unwrap(),
            ExportPlan {
                source: ExportSource::Id("doc-1".into()),
                output: PathBuf::from(r"C:\work\docs\out.pdf"),
                timeout_seconds: 90,
            }
        );
        assert_eq!(
            parse_export_plan(
                &owned(&[
                    "--remote",
                    "lab",
                    "/tmp/readme.markdown",
                    "--root",
                    "/tmp",
                    "--output=readme-out.pdf",
                ]),
                cwd,
            )
            .unwrap(),
            ExportPlan {
                source: ExportSource::Target {
                    target: Target::Remote {
                        host: "lab".into(),
                        path: "/tmp/readme.markdown".into(),
                        user: None,
                        port: None,
                    },
                    root: Some("/tmp".into()),
                },
                output: PathBuf::from(r"C:\work\docs\readme-out.pdf"),
                timeout_seconds: 60,
            }
        );
        assert!(parse_export_plan(&owned(&["--id", "doc-1"]), cwd).is_err());
        assert!(parse_export_plan(&owned(&["paper.pdf", "-o", "out.pdf"]), cwd).is_err());
        assert!(
            parse_export_plan(&owned(&["--id", "doc-1", "notes.md", "-o", "a.pdf"]), cwd).is_err()
        );
    }
}
