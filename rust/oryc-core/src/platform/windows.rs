use crate::bridge::{
    ControlMasterState, SshControlOptions, decode_wsl_output, parse_ssh_control_options,
    parse_stale_control_socket_path, wsl_exec_prefix,
};
use anyhow::{Context, Result, bail};
use std::{
    collections::HashMap,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation},
    System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const BRIDGE_BINARY: &str = "oryc-bridge.exe";

/// Lets a program outlive the one that starts it.
pub fn detach(command: &mut Command) {
    for stream in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // It must not hold the caller's capture pipes open afterwards.
        unsafe {
            let handle = GetStdHandle(stream);
            if !handle.is_null() && handle != INVALID_HANDLE_VALUE {
                SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
    command.creation_flags(CREATE_NO_WINDOW);
}

pub fn sibling(name: &str) -> Result<PathBuf> {
    Ok(std::env::current_exe()?
        .parent()
        .context("Cannot find install directory")?
        .join(name))
}

type WslReadyCacheKey = (Option<String>, Option<String>);
type WslReadyCacheMap = HashMap<WslReadyCacheKey, (Instant, SshControlOptions)>;

const WSL_READY_CACHE_TTL: Duration = Duration::from_secs(30);

fn wsl_ready_cache() -> &'static Mutex<WslReadyCacheMap> {
    static CACHE: OnceLock<Mutex<WslReadyCacheMap>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(feature = "backend")]
pub fn configure_hidden_tokio_command(command: &mut tokio::process::Command) {
    command.creation_flags(CREATE_NO_WINDOW);
}

/// Programs inside WSL print errors to stderr, but WSL prints its own to stdout.
fn failure_reason(stdout: &[u8], stderr: &[u8]) -> Option<String> {
    [stderr, stdout]
        .into_iter()
        .map(|output| {
            let text = decode_wsl_output(output);
            text.split_whitespace().collect::<Vec<_>>().join(" ")
        })
        .find(|text| !text.is_empty())
}

fn ensure_wsl_ssh_ready_internal(
    distro: Option<&str>,
    host: Option<&str>,
) -> Result<SshControlOptions> {
    let cache_key = (distro.map(str::to_owned), host.map(str::to_owned));
    if let Some((cached_at, options)) = wsl_ready_cache().lock().unwrap().get(&cache_key)
        && cached_at.elapsed() < WSL_READY_CACHE_TTL
    {
        return Ok(options.clone());
    }

    let mut command = Command::new("wsl.exe");
    command.env("WSL_UTF8", "1");
    command.args(wsl_exec_prefix(distro));
    command.args([
        "sh",
        "-c",
        "set -e; umask 077; mkdir -p ~/.oryc; if [ ! -d ~/.ssh ]; then mkdir -m 700 ~/.ssh; fi; if ! command -v ssh >/dev/null 2>&1; then echo 'OpenSSH client (ssh) is not installed inside WSL' >&2; exit 1; fi; if [ -n \"$1\" ]; then exec ssh -G \"$1\"; fi",
        "oryc",
        host.unwrap_or(""),
    ]);
    let output = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                anyhow::anyhow!("WSL (wsl.exe) is not installed or available on PATH")
            } else {
                anyhow::anyhow!("Failed to launch wsl.exe: {error}")
            }
        })?;
    if !output.status.success() {
        let Some(reason) = failure_reason(&output.stdout, &output.stderr) else {
            bail!(
                "WSL exited with status {} while preparing ~/.oryc",
                output.status.code().unwrap_or(1)
            );
        };
        bail!("{reason}");
    }
    let stdout = decode_wsl_output(&output.stdout);
    let options = parse_ssh_control_options(&stdout);
    let mut cache = wsl_ready_cache().lock().unwrap();
    if cache.len() >= 32 {
        cache.retain(|_, (cached_at, _)| cached_at.elapsed() < WSL_READY_CACHE_TTL);
        if cache.len() >= 32 {
            cache.clear();
        }
    }
    cache.insert(cache_key, (Instant::now(), options.clone()));
    Ok(options)
}

fn cleanup_wsl_stale_control_socket(distro: Option<&str>, socket_path: &str) -> Result<bool> {
    let status = Command::new("wsl.exe")
        .env("WSL_UTF8", "1")
        .args(wsl_exec_prefix(distro))
        .args([
            "sh",
            "-c",
            "if [ -S \"$1\" ]; then rm -f -- \"$1\"; exit 0; fi; exit 1",
            "oryc",
            socket_path,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .context("Failed to remove stale WSL SSH control socket")?;
    Ok(status.success())
}

pub fn check_wsl_control_master(
    distro: Option<&str>,
    control: &SshControlOptions,
    host: &str,
    cleanup_stale: bool,
) -> Result<ControlMasterState> {
    let output = Command::new("wsl.exe")
        .env("WSL_UTF8", "1")
        .args(wsl_exec_prefix(distro))
        .args(["env", "LC_ALL=C", "ssh", "-O", "check"])
        .args(control.check_args())
        .arg(host)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .context("Failed to check WSL SSH ControlMaster status")?;
    if output.status.success() {
        return Ok(ControlMasterState::Active);
    }
    if cleanup_stale {
        let stderr = decode_wsl_output(&output.stderr);
        if let Some(socket_path) = parse_stale_control_socket_path(&stderr)
            && cleanup_wsl_stale_control_socket(distro, &socket_path).unwrap_or(false)
        {
            return Ok(ControlMasterState::StaleSocketRemoved(socket_path));
        }
    }
    Ok(ControlMasterState::Inactive)
}

pub fn ensure_wsl_ssh_ready(distro: Option<&str>) -> Result<()> {
    ensure_wsl_ssh_ready_internal(distro, None).map(|_| ())
}

pub fn ensure_wsl_ssh_ready_for_host(
    distro: Option<&str>,
    host: &str,
) -> Result<SshControlOptions> {
    ensure_wsl_ssh_ready_internal(distro, Some(host))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::{SshFailureKind, classify_ssh_failure};

    #[test]
    fn says_why_wsl_did_not_start() {
        let missing = "There is no distribution with the supplied name.\r\n\
                       Error code: Wsl/Service/WSL_E_DISTRO_NOT_FOUND\r\n";
        let reason = failure_reason(missing.as_bytes(), b"").unwrap();
        assert_eq!(
            reason,
            "There is no distribution with the supplied name. \
             Error code: Wsl/Service/WSL_E_DISTRO_NOT_FOUND"
        );
        assert_eq!(classify_ssh_failure(&reason), SshFailureKind::Unavailable);

        let no_ssh = b"OpenSSH client (ssh) is not installed inside WSL\n";
        let reason = failure_reason(b"", no_ssh).unwrap();
        assert_eq!(reason, "OpenSSH client (ssh) is not installed inside WSL");
        assert_eq!(failure_reason(b"", b"\r\n"), None);
    }
}
