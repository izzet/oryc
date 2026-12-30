use anyhow::{Context, Result, bail, ensure};
use oryc_core::bridge::{self, ControlMasterState, HostTransport, SshControlOptions};
use std::{
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub const ORYC_BINARY: &str = "oryc";
pub const SSH_BINARY: &str = "ssh";

const SIGINT: i32 = 2;
const SIGTERM: i32 = 15;

static SIGNAL_STOP: AtomicBool = AtomicBool::new(false);

unsafe extern "C" {
    fn signal(sig: i32, handler: extern "C" fn(i32)) -> usize;
}

extern "C" fn handle_termination_signal(_sig: i32) {
    SIGNAL_STOP.store(true, Ordering::SeqCst);
}

pub struct ProcessGuard;

pub fn install_process_guard(_stop: Arc<AtomicBool>) -> Option<ProcessGuard> {
    SIGNAL_STOP.store(false, Ordering::SeqCst);
    unsafe {
        signal(SIGTERM, handle_termination_signal);
        signal(SIGINT, handle_termination_signal);
    }
    Some(ProcessGuard)
}

pub fn poll_signal_stop() -> bool {
    SIGNAL_STOP.load(Ordering::SeqCst)
}

pub fn configure_command(_command: &mut Command) {}

pub fn resolve_sibling_oryc() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("ORYC_CLI_PATH") {
        let path = PathBuf::from(path);
        ensure!(
            path.is_file(),
            "ORYC_CLI_PATH not found at {}",
            path.display()
        );
        return Ok(path);
    }
    let current = std::env::current_exe()?;
    let resolved = std::fs::canonicalize(&current).unwrap_or(current);
    let sibling = resolved
        .parent()
        .context("Missing install directory")?
        .join(ORYC_BINARY);
    ensure!(
        sibling.is_file(),
        "Sibling {ORYC_BINARY} not found at {}",
        sibling.display()
    );
    Ok(sibling)
}

pub fn herdr_binary() -> PathBuf {
    if let Some(path) = std::env::var_os("HERDR_BIN_PATH") {
        return PathBuf::from(path);
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("herdr");
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    // launchd agents inherit a minimal PATH (/usr/bin:/bin:/usr/sbin:/sbin),
    // so also probe common Homebrew and user bin directories on macOS.
    let mut candidates = vec![
        PathBuf::from("/opt/homebrew/bin/herdr"),
        PathBuf::from("/usr/local/bin/herdr"),
    ];
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        candidates.push(home.join(".local/bin/herdr"));
        candidates.push(home.join(".cargo/bin/herdr"));
    }
    for candidate in candidates {
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from("herdr")
}

pub fn mux_ready_for_host(transport: &HostTransport, host: &str) -> Result<SshControlOptions> {
    match transport {
        HostTransport::OpenSsh => bridge::ensure_openssh_ready_for_host(host),
        HostTransport::Wsl { .. } => {
            bail!("WSL transport is Windows-only; re-add '{host}' with `--openssh` on macOS")
        }
        HostTransport::Ssh => bail!("Direct SSH transport does not use ControlMaster"),
    }
}

pub fn check_mux_master(
    transport: &HostTransport,
    control: &SshControlOptions,
    host: &str,
    cleanup_stale: bool,
) -> Result<ControlMasterState> {
    match transport {
        HostTransport::OpenSsh => {
            bridge::check_openssh_control_master(control, host, cleanup_stale)
        }
        _ => bail!("Unsupported mux transport on macOS: {}", transport.label()),
    }
}

pub fn build_mux_ssh_command(
    transport: &HostTransport,
    control: Option<&SshControlOptions>,
) -> Command {
    let mut command = Command::new(SSH_BINARY);
    command.stdin(Stdio::null());
    if transport.is_openssh()
        && let Some(control) = control
    {
        command.args(control.ssh_mux_args(false));
    }
    command
}

pub fn decode_mux_output(_transport: &HostTransport, bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .trim_matches(['\0', '\r', '\n', ' '])
        .to_owned()
}

pub fn unavailable_state_name(_transport: &HostTransport) -> &'static str {
    "ssh_unavailable"
}
