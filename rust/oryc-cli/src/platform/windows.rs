use anyhow::{Context, Result, bail, ensure};
use oryc_core::{bridge, control};
use std::{
    io::Write,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use windows_sys::Win32::{
    Foundation::{HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation},
    System::{
        Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
        Threading::CREATE_NO_WINDOW,
    },
};

pub const DESKTOP_BINARY: &str = "oryc-desktop.exe";
pub const BRIDGE_BINARY: &str = "oryc-bridge.exe";
pub const BRIDGE_SUBCOMMANDS_USAGE: &str = "start | stop | status [--json] | reload | list | add HOST [--wsl [DISTRO]] | reconnect HOST [--wsl [DISTRO]] | remove HOST | herdr-sync on|off";

pub const RECONNECT_USAGE: &str = "Usage: oryc bridge reconnect HOST [--wsl [DISTRO]]";

pub fn configure_detached_command(command: &mut Command) {
    detach_launcher_handles();
    command.creation_flags(CREATE_NO_WINDOW);
}

fn detach_launcher_handles() {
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

pub fn resolve_sibling_exe(name: &str) -> Result<PathBuf> {
    Ok(std::env::current_exe()?
        .parent()
        .context("Cannot find install directory")?
        .join(name))
}

pub fn try_open_in_running_app(_control_dir: &Path, _action: control::AppAction) -> Result<bool> {
    Ok(false)
}

pub fn parse_bridge_host_args(args: &[String]) -> Result<(String, bridge::HostTransport, bool)> {
    let mut host: Option<String> = None;
    let mut use_wsl = false;
    let mut distro: Option<String> = None;
    let mut idx = 0;
    while idx < args.len() {
        let arg = &args[idx];
        if arg == "--openssh" {
            bail!("--openssh is only used on macOS; use --wsl on Windows");
        } else if arg == "--wsl" {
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

pub fn warn_after_add(transport: &bridge::HostTransport) {
    if let bridge::HostTransport::Wsl { distro } = transport
        && let Err(error) = bridge::ensure_wsl_ssh_ready(distro.as_deref())
    {
        eprintln!(
            "Warning: {error:#}. Host saved; check WSL and run `oryc bridge reload` once available."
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
    } else if let Some(configured) = config.wsl_distro(host) {
        Ok(Some(bridge::HostTransport::Wsl {
            distro: configured.map(str::to_owned),
        }))
    } else if config.entry(host).is_some() {
        Ok(None)
    } else {
        bail!(
            "Host '{host}' is not configured in Oryc bridge. Add it first with `oryc bridge add {host}` (or `oryc bridge add {host} --wsl`)."
        );
    }
}

pub fn authenticate_mux_host(host: &str, transport: &bridge::HostTransport) -> Result<()> {
    let bridge::HostTransport::Wsl { distro } = transport else {
        return Ok(());
    };
    let distro = distro.as_deref();
    let control = bridge::ensure_wsl_ssh_ready_for_host(distro, host)?;

    match bridge::check_wsl_control_master(distro, &control, host, true)? {
        bridge::ControlMasterState::Active => {
            println!("WSL session for '{host}' is already active.");
            return Ok(());
        }
        bridge::ControlMasterState::StaleSocketRemoved(path) => {
            println!("Removed stale WSL SSH control socket ({path}).");
        }
        bridge::ControlMasterState::Inactive => {}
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
            == bridge::ControlMasterState::Active,
        "SSH authenticated for '{host}', but no active WSL ControlMaster socket is listening (multiplexing may have been disabled)"
    );
    Ok(())
}

pub fn handle_bridge_extra(_args: &[String], _bridge_dir: &Path) -> Option<Result<()>> {
    None
}
