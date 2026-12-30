use anyhow::{Context, Result, bail, ensure};
use oryc_core::bridge::{self, ControlMasterState, HostTransport, SshControlOptions};
use std::{
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{Arc, atomic::AtomicBool},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::{
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        },
        Threading::{CREATE_NO_WINDOW, GetCurrentProcess},
    },
};

pub const ORYC_BINARY: &str = "oryc.exe";
pub const SSH_BINARY: &str = "ssh.exe";

pub struct ProcessGuard(HANDLE);

impl Drop for ProcessGuard {
    fn drop(&mut self) {
        unsafe {
            if !self.0.is_null() {
                CloseHandle(self.0);
            }
        }
    }
}

pub fn install_process_guard(_stop: Arc<AtomicBool>) -> Option<ProcessGuard> {
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return None;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const info).cast(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        if ok == 0 {
            CloseHandle(job);
            return None;
        }
        if AssignProcessToJobObject(job, GetCurrentProcess()) == 0 {
            CloseHandle(job);
            return None;
        }
        Some(ProcessGuard(job))
    }
}

pub fn poll_signal_stop() -> bool {
    false
}

pub fn configure_command(command: &mut Command) {
    command.creation_flags(CREATE_NO_WINDOW);
}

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
    let sibling = std::env::current_exe()?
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
    std::env::var_os("HERDR_BIN_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("herdr.exe"))
}

pub fn mux_ready_for_host(transport: &HostTransport, host: &str) -> Result<SshControlOptions> {
    match transport {
        HostTransport::Wsl { distro } => {
            bridge::ensure_wsl_ssh_ready_for_host(distro.as_deref(), host)
        }
        HostTransport::OpenSsh => {
            bail!(
                "OpenSSH ControlMaster transport is only supported on macOS; use --wsl on Windows"
            )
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
        HostTransport::Wsl { distro } => {
            bridge::check_wsl_control_master(distro.as_deref(), control, host, cleanup_stale)
        }
        _ => bail!(
            "Unsupported mux transport on Windows: {}",
            transport.label()
        ),
    }
}

pub fn build_mux_ssh_command(
    transport: &HostTransport,
    control: Option<&SshControlOptions>,
) -> Command {
    match transport {
        HostTransport::Wsl { distro } => {
            let mut command = Command::new("wsl.exe");
            command
                .env("WSL_UTF8", "1")
                .args(bridge::wsl_exec_prefix(distro.as_deref()))
                .arg("ssh")
                .stdin(Stdio::null());
            if let Some(control) = control {
                command.args(control.ssh_mux_args(false));
            }
            configure_command(&mut command);
            command
        }
        _ => {
            let mut command = Command::new(SSH_BINARY);
            configure_command(&mut command);
            command
        }
    }
}

pub fn decode_mux_output(transport: &HostTransport, bytes: &[u8]) -> String {
    if transport.is_wsl() {
        bridge::decode_wsl_output(bytes)
    } else {
        String::from_utf8_lossy(bytes).trim().to_owned()
    }
}

pub fn unavailable_state_name(transport: &HostTransport) -> &'static str {
    if transport.is_wsl() {
        "wsl_unavailable"
    } else {
        "ssh_unavailable"
    }
}
