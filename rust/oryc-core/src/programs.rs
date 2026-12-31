//! Finds and starts the programs that are installed beside each other.

pub use crate::platform::{BRIDGE_BINARY, detach, sibling};
use anyhow::{Context, Result, ensure};
use std::{
    path::PathBuf,
    process::{Child, Command, Stdio},
};

/// Tells the bridge to leave quietly when it has no host to connect to.
pub const IF_NEEDED: &str = "--if-needed";

pub fn bridge_exe() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("ORYC_BRIDGE_PATH") {
        let path = PathBuf::from(path);
        ensure!(
            path.is_file(),
            "ORYC_BRIDGE_PATH not found at {}",
            path.display()
        );
        return Ok(path);
    }
    let path = sibling(BRIDGE_BINARY)?;
    ensure!(
        path.is_file(),
        "Bridge executable not found at {}. Install Oryc or build oryc-bridge.",
        path.display()
    );
    Ok(path)
}

/// Starts the bridge in the background. A second one leaves by itself.
pub fn spawn_bridge(args: &[&str]) -> Result<Child> {
    let exe = bridge_exe()?;
    let mut command = Command::new(&exe);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    detach(&mut command);
    command
        .spawn()
        .with_context(|| format!("Could not launch {}", exe.display()))
}

/// Starts the bridge because Oryc is being used, if there is a host for it.
pub fn start_bridge_on_use() -> Result<()> {
    // A development build must not stand in for the installed bridge.
    if cfg!(debug_assertions) && std::env::var_os("ORYC_TEST_DATA_DIR").is_none() {
        return Ok(());
    }
    let directory = crate::bridge::directory(&crate::paths::runtime_dir()?);
    if crate::bridge::load_endpoint(&directory)?.is_some() {
        return Ok(());
    }
    let hosts = crate::bridge::load_hosts(&crate::paths::home_dir()?)?;
    if hosts.hosts.is_empty() && !hosts.include_herdr_machines {
        return Ok(());
    }
    // Waiting for the child keeps no zombie behind on Unix while the app runs.
    spawn_bridge(&[IF_NEEDED])?.wait()?;
    Ok(())
}
