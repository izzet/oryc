use crate::bridge::{
    ControlMasterState, SshControlOptions, parse_ssh_control_options,
    parse_stale_control_socket_path,
};
use anyhow::{Context, Result, bail};
use std::{
    collections::HashMap,
    fs,
    os::unix::{
        fs::{FileTypeExt, PermissionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

pub const BRIDGE_BINARY: &str = "oryc-bridge";

/// Lets a program outlive the one that starts it.
pub fn detach(command: &mut Command) {
    command.process_group(0);
}

pub fn sibling(name: &str) -> Result<PathBuf> {
    let current = std::env::current_exe()?;
    let resolved = fs::canonicalize(&current).unwrap_or(current);
    Ok(resolved
        .parent()
        .context("Cannot find install directory")?
        .join(name))
}

type ReadyCacheMap = HashMap<Option<String>, (Instant, SshControlOptions)>;

const READY_CACHE_TTL: Duration = Duration::from_secs(30);

fn ready_cache() -> &'static Mutex<ReadyCacheMap> {
    static CACHE: OnceLock<Mutex<ReadyCacheMap>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(feature = "backend")]
pub fn configure_hidden_tokio_command(_command: &mut tokio::process::Command) {}

fn ensure_private_dir(path: &Path) -> Result<()> {
    if !path.exists() {
        fs::create_dir_all(path)?;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

fn ensure_openssh_ready_internal(host: Option<&str>) -> Result<SshControlOptions> {
    let cache_key = host.map(str::to_owned);
    if let Some((cached_at, options)) = ready_cache().lock().unwrap().get(&cache_key)
        && cached_at.elapsed() < READY_CACHE_TTL
    {
        return Ok(options.clone());
    }

    if let Ok(home_dir) = crate::paths::home_dir() {
        ensure_private_dir(&home_dir)?;
    }
    if let Some(user_home) = dirs::home_dir() {
        ensure_private_dir(&user_home.join(".ssh"))?;
    }

    let options = if let Some(host) = host {
        let output = Command::new("ssh")
            .args(["-G", host])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    anyhow::anyhow!("OpenSSH client (ssh) is not installed or available on PATH")
                } else {
                    anyhow::anyhow!("Failed to launch ssh: {error}")
                }
            })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            if stderr.is_empty() {
                bail!(
                    "ssh -G exited with status {}",
                    output.status.code().unwrap_or(1)
                );
            }
            bail!("{stderr}");
        }
        parse_ssh_control_options(&String::from_utf8_lossy(&output.stdout))
    } else {
        let status = Command::new("ssh")
            .arg("-V")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    anyhow::anyhow!("OpenSSH client (ssh) is not installed or available on PATH")
                } else {
                    anyhow::anyhow!("Failed to launch ssh: {error}")
                }
            })?;
        if !status.success() {
            bail!(
                "OpenSSH client (ssh) exited with status {}",
                status.code().unwrap_or(1)
            );
        }
        SshControlOptions::default()
    };

    let mut cache = ready_cache().lock().unwrap();
    if cache.len() >= 32 {
        cache.retain(|_, (cached_at, _)| cached_at.elapsed() < READY_CACHE_TTL);
        if cache.len() >= 32 {
            cache.clear();
        }
    }
    cache.insert(cache_key, (Instant::now(), options.clone()));
    Ok(options)
}

fn cleanup_stale_control_socket(socket_path: &str) -> Result<bool> {
    let path = Path::new(socket_path);
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_socket() => {
            fs::remove_file(path).with_context(|| {
                format!("Failed to remove stale SSH control socket {socket_path}")
            })?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

pub fn check_openssh_control_master(
    control: &SshControlOptions,
    host: &str,
    cleanup_stale: bool,
) -> Result<ControlMasterState> {
    let output = Command::new("ssh")
        .env("LC_ALL", "C")
        .args(["-O", "check"])
        .args(control.check_args())
        .arg(host)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .context("Failed to check OpenSSH ControlMaster status")?;
    if output.status.success() {
        return Ok(ControlMasterState::Active);
    }
    if cleanup_stale {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if let Some(socket_path) = parse_stale_control_socket_path(&stderr)
            && cleanup_stale_control_socket(&socket_path).unwrap_or(false)
        {
            return Ok(ControlMasterState::StaleSocketRemoved(socket_path));
        }
    }
    Ok(ControlMasterState::Inactive)
}

pub fn ensure_openssh_ready() -> Result<()> {
    ensure_openssh_ready_internal(None).map(|_| ())
}

pub fn ensure_openssh_ready_for_host(host: &str) -> Result<SshControlOptions> {
    ensure_openssh_ready_internal(Some(host))
}
