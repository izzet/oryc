use anyhow::{Context, Result, bail, ensure};
use oryc_core::{bridge, control};
use std::{
    fs,
    io::Write,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub const DESKTOP_BINARY: &str = "oryc-desktop";
pub const BRIDGE_BINARY: &str = "oryc-bridge";
pub const BRIDGE_SUBCOMMANDS_USAGE: &str = "start | stop | status [--json] | reload | list | add HOST [--openssh] | reconnect HOST [--openssh] | remove HOST | herdr-sync on|off | autostart on|off|status";

pub const RECONNECT_USAGE: &str = "Usage: oryc bridge reconnect HOST [--openssh]";

const LAUNCH_AGENT_LABEL: &str = "app.oryc.bridge";

pub fn configure_detached_command(command: &mut Command) {
    command.process_group(0);
}

pub fn resolve_sibling_exe(name: &str) -> Result<PathBuf> {
    let current = std::env::current_exe()?;
    let resolved = fs::canonicalize(&current).unwrap_or(current);
    Ok(resolved
        .parent()
        .context("Cannot find install directory")?
        .join(name))
}

pub fn try_open_in_running_app(control_dir: &Path, action: control::AppAction) -> Result<bool> {
    control::send_app(control_dir, action)
}

pub fn parse_bridge_host_args(args: &[String]) -> Result<(String, bridge::HostTransport, bool)> {
    let mut host: Option<String> = None;
    let mut use_openssh = false;
    for arg in args {
        if arg == "--wsl" || arg.starts_with("--wsl=") {
            bail!("--wsl is Windows-only; use --openssh on macOS");
        } else if arg == "--openssh" {
            use_openssh = true;
        } else if arg.starts_with('-') {
            bail!("Unknown option '{arg}'");
        } else if host.is_none() {
            host = Some(arg.clone());
        } else {
            bail!("Unexpected argument '{arg}'");
        }
    }
    let host = host.context("Usage: oryc bridge add HOST [--openssh]")?;
    oryc_core::launch::validate_host(&host)?;
    let transport = if use_openssh {
        bridge::HostTransport::OpenSsh
    } else {
        bridge::HostTransport::Ssh
    };
    Ok((host, transport, use_openssh))
}

pub fn warn_after_add(transport: &bridge::HostTransport) {
    if transport.is_openssh()
        && let Err(error) = bridge::ensure_openssh_ready()
    {
        eprintln!(
            "Warning: {error:#}. Host saved; check OpenSSH and run `oryc bridge reload` once available."
        );
    }
}

pub fn resolve_reconnect_transport(
    config: &bridge::HostConfig,
    host: &str,
    parsed_transport: &bridge::HostTransport,
    explicit_mux: bool,
) -> Result<Option<bridge::HostTransport>> {
    if explicit_mux {
        Ok(Some(parsed_transport.clone()))
    } else if config.uses_openssh(host) {
        Ok(Some(bridge::HostTransport::OpenSsh))
    } else if config.entry(host).is_some() {
        Ok(None)
    } else {
        bail!(
            "Host '{host}' is not configured in Oryc bridge. Add it first with `oryc bridge add {host}` (or `oryc bridge add {host} --openssh`)."
        );
    }
}

pub fn authenticate_mux_host(host: &str, transport: &bridge::HostTransport) -> Result<()> {
    if !transport.is_openssh() {
        return Ok(());
    }
    let control = bridge::ensure_openssh_ready_for_host(host)?;

    match bridge::check_openssh_control_master(&control, host, true)? {
        bridge::ControlMasterState::Active => {
            println!("OpenSSH session for '{host}' is already active.");
            return Ok(());
        }
        bridge::ControlMasterState::StaleSocketRemoved(path) => {
            println!("Removed stale OpenSSH control socket ({path}).");
        }
        bridge::ControlMasterState::Inactive => {}
    }

    println!("Authenticating '{host}' via OpenSSH (enter password/OTP below if prompted)...");
    let _ = std::io::stdout().flush();

    let mut command = Command::new("ssh");
    command.args(["-M", "-N", "-f", "-o", "ConnectTimeout=10"]);
    command.args(control.ssh_mux_args(true));
    command.arg(host);
    let status = command
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .context("Failed to launch OpenSSH interactive authentication")?;
    ensure!(
        status.success(),
        "SSH authentication for '{host}' failed (exit {})",
        status.code().unwrap_or(1)
    );
    ensure!(
        bridge::check_openssh_control_master(&control, host, false)?
            == bridge::ControlMasterState::Active,
        "SSH authenticated for '{host}', but no active OpenSSH ControlMaster socket is listening (multiplexing may have been disabled)"
    );
    Ok(())
}

fn launch_agent_plist_path() -> Result<PathBuf> {
    let home = dirs::home_dir().context("Could not find user home directory")?;
    Ok(home
        .join("Library")
        .join("LaunchAgents")
        .join(format!("{LAUNCH_AGENT_LABEL}.plist")))
}

fn current_uid() -> Result<String> {
    let output = Command::new("id")
        .arg("-u")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .context("Could not determine current user ID")?;
    ensure!(output.status.success(), "id -u failed");
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn render_launch_agent_plist(bridge_exe: &Path) -> String {
    let exe = xml_escape(&bridge_exe.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{LAUNCH_AGENT_LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{exe}</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <dict>
    <key>SuccessfulExit</key>
    <false/>
  </dict>
</dict>
</plist>
"#
    )
}

fn launchctl_bootout(uid: &str, plist: &Path) {
    let domain = format!("gui/{uid}");
    let _ = Command::new("launchctl")
        .args(["bootout", &domain])
        .arg(plist)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

pub fn handle_bridge_extra(args: &[String], bridge_dir: &Path) -> Option<Result<()>> {
    let [sub, rest @ ..] = args else {
        return None;
    };
    if sub != "autostart" {
        return None;
    }
    Some(run_autostart(rest, bridge_dir))
}

fn run_autostart(args: &[String], bridge_dir: &Path) -> Result<()> {
    let plist = launch_agent_plist_path()?;
    match args {
        [mode] if mode == "on" => {
            let bridge_exe = if let Some(path) = std::env::var_os("ORYC_BRIDGE_PATH") {
                PathBuf::from(path)
            } else {
                resolve_sibling_exe(BRIDGE_BINARY)?
            };
            ensure!(
                bridge_exe.is_file(),
                "Bridge executable not found at {}. Install Oryc or build oryc-bridge.",
                bridge_exe.display()
            );
            if let Some(parent) = plist.parent() {
                fs::create_dir_all(parent)?;
            }
            let uid = current_uid()?;
            launchctl_bootout(&uid, &plist);
            fs::write(&plist, render_launch_agent_plist(&bridge_exe))?;
            let domain = format!("gui/{uid}");
            let output = Command::new("launchctl")
                .args(["bootstrap", &domain])
                .arg(&plist)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()
                .context("Failed to run launchctl bootstrap")?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                bail!(
                    "Could not load LaunchAgent {}: {}",
                    plist.display(),
                    if stderr.is_empty() {
                        format!("exit {}", output.status)
                    } else {
                        stderr
                    }
                );
            }
            println!("Oryc bridge autostart enabled ({}).", plist.display());
            Ok(())
        }
        [mode] if mode == "off" => {
            let uid = current_uid()?;
            launchctl_bootout(&uid, &plist);
            if plist.exists() {
                fs::remove_file(&plist)?;
            }
            if let Some(endpoint) = bridge::load_endpoint(bridge_dir)? {
                let _ = bridge::send_control(&endpoint, bridge::ControlCommand::Stop);
            }
            println!("Oryc bridge autostart disabled.");
            Ok(())
        }
        [mode] if mode == "status" => {
            if plist.is_file() {
                println!("Oryc bridge autostart: on ({})", plist.display());
            } else {
                println!("Oryc bridge autostart: off");
            }
            Ok(())
        }
        _ => bail!("Usage: oryc bridge autostart (on | off | status)"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_valid_launch_agent_plist() {
        let plist = render_launch_agent_plist(Path::new(
            "/Applications/Oryc.app/Contents/MacOS/oryc-bridge",
        ));
        assert!(plist.contains("<string>app.oryc.bridge</string>"));
        assert!(
            plist.contains("<string>/Applications/Oryc.app/Contents/MacOS/oryc-bridge</string>")
        );
        assert!(plist.contains("<key>RunAtLoad</key>"));
    }
}
