//! Loopback RPC bridge so a remote SSH host can invoke local Windows Oryc
//! commands over a forwarded port or socket without transferring document bytes
//! over the control channel.

use crate::launch;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    time::Duration,
};
use tempfile::NamedTempFile;
use uuid::Uuid;

pub const MAX_LINE_BYTES: usize = 64 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const IO_TIMEOUT: Duration = Duration::from_secs(330);
const CONTROL_FILE: &str = "control.json";
const HOSTS_FILE: &str = "hosts.json";

pub const CONTROL_SOCKET_PATH: &str = "~/.oryc/ssh-cm-%C";
const CONTROL_PATH_OPT: &str = "ControlPath=~/.oryc/ssh-cm-%C";

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HostTransport {
    #[default]
    Ssh,
    Wsl {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        distro: Option<String>,
    },
}

impl HostTransport {
    pub fn is_wsl(&self) -> bool {
        matches!(self, Self::Wsl { .. })
    }

    pub fn distro(&self) -> Option<&str> {
        match self {
            Self::Ssh => None,
            Self::Wsl { distro } => distro.as_deref(),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Ssh => "ssh".into(),
            Self::Wsl { distro: None } => "wsl".into(),
            Self::Wsl {
                distro: Some(distro),
            } => format!("wsl:{distro}"),
        }
    }
}

pub fn validate_wsl_distro(distro: &str) -> Result<()> {
    ensure!(
        !distro.is_empty()
            && distro.len() <= 128
            && !distro.starts_with('-')
            && distro
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')),
        "WSL distribution name must contain only ASCII letters, digits, '.', '_', or '-'"
    );
    Ok(())
}

pub fn wsl_exec_prefix(distro: Option<&str>) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(distro) = distro {
        args.push("-d".into());
        args.push(distro.to_owned());
    }
    args.push("--exec".into());
    args
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WslControlOptions {
    pub has_control_path: bool,
    pub has_control_master: bool,
    pub has_control_persist: bool,
}

impl WslControlOptions {
    pub fn ssh_mux_args(&self, master_yes: bool) -> Vec<&'static str> {
        let mut args = Vec::new();
        if master_yes {
            args.extend(["-o", "ControlMaster=yes"]);
        } else if !self.has_control_master {
            args.extend(["-o", "ControlMaster=auto"]);
        }
        if !self.has_control_path {
            args.extend(["-o", CONTROL_PATH_OPT]);
        }
        if !self.has_control_persist {
            args.extend(["-o", "ControlPersist=yes"]);
        }
        args.extend([
            "-o",
            "ServerAliveInterval=30",
            "-o",
            "ServerAliveCountMax=3",
            "-o",
            "TCPKeepAlive=yes",
        ]);
        args
    }

    pub fn check_args(&self) -> Vec<&'static str> {
        if self.has_control_path {
            Vec::new()
        } else {
            vec!["-o", CONTROL_PATH_OPT]
        }
    }
}

pub fn parse_wsl_ssh_control_options(ssh_g_stdout: &str) -> WslControlOptions {
    let mut options = WslControlOptions::default();
    for line in ssh_g_stdout.lines() {
        let trimmed = line.trim();
        if let Some(value) = trimmed.strip_prefix("controlpath ") {
            let value = value.trim();
            options.has_control_path = !value.is_empty() && value != "none";
        } else if let Some(value) = trimmed.strip_prefix("controlmaster ") {
            let value = value.trim();
            options.has_control_master =
                !value.is_empty() && !matches!(value, "false" | "no" | "none");
        } else if let Some(value) = trimmed.strip_prefix("controlpersist ") {
            let value = value.trim();
            options.has_control_persist =
                !value.is_empty() && !matches!(value, "no" | "0" | "none");
        }
    }
    options
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum HostEntry {
    Name(String),
    Configured {
        host: String,
        #[serde(default)]
        transport: HostTransport,
    },
}

impl HostEntry {
    pub fn host(&self) -> &str {
        match self {
            Self::Name(host) => host,
            Self::Configured { host, .. } => host,
        }
    }

    pub fn transport(&self) -> &HostTransport {
        match self {
            Self::Name(_) => &HostTransport::Ssh,
            Self::Configured { transport, .. } => transport,
        }
    }
}

impl From<&str> for HostEntry {
    fn from(value: &str) -> Self {
        Self::Name(value.to_owned())
    }
}

impl From<String> for HostEntry {
    fn from(value: String) -> Self {
        Self::Name(value)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct HostConfig {
    pub hosts: Vec<HostEntry>,
    pub include_herdr_machines: bool,
}

impl HostConfig {
    pub fn upsert_host(&mut self, host: String, transport: HostTransport) {
        let entry = match transport {
            HostTransport::Ssh => HostEntry::Name(host.clone()),
            HostTransport::Wsl { .. } => HostEntry::Configured {
                host: host.clone(),
                transport,
            },
        };
        if let Some(existing) = self.hosts.iter_mut().find(|item| item.host() == host) {
            *existing = entry;
        } else {
            self.hosts.push(entry);
        }
    }

    pub fn remove_host(&mut self, host: &str) -> bool {
        let before = self.hosts.len();
        self.hosts.retain(|existing| existing.host() != host);
        self.hosts.len() < before
    }

    pub fn entry(&self, host: &str) -> Option<&HostEntry> {
        self.hosts.iter().find(|existing| existing.host() == host)
    }

    pub fn wsl_distro(&self, host: &str) -> Option<Option<&str>> {
        match self.entry(host)?.transport() {
            HostTransport::Wsl { distro } => Some(distro.as_deref()),
            HostTransport::Ssh => None,
        }
    }
}

impl Default for HostConfig {
    fn default() -> Self {
        Self {
            hosts: Vec::new(),
            include_herdr_machines: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DaemonEndpoint {
    pub port: u16,
    pub token: String,
    pub pid: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ControlCommand {
    Status,
    Reload,
    Stop,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ControlRequest {
    pub token: String,
    pub command: ControlCommand,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct HostStatus {
    pub alias: String,
    pub ssh_target: String,
    pub source: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub transport: String,
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_port: Option<u16>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DaemonStatus {
    pub pid: u32,
    pub include_herdr_machines: bool,
    pub hosts: Vec<HostStatus>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ControlResponse {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<DaemonStatus>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SshFailureKind {
    Transient,
    AuthFailed,
    HostKeyFailed,
    Unavailable,
}

pub fn decode_wsl_output(bytes: &[u8]) -> String {
    let utf16_like = bytes.len() >= 2
        && bytes.len().is_multiple_of(2)
        && bytes.iter().skip(1).step_by(2).any(|&b| b == 0);
    if utf16_like {
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| u16::from_le_bytes(pair))
            .collect();
        if let Ok(decoded) = String::from_utf16(&units) {
            return decoded.trim_matches(['\0', '\r', '\n', ' ']).to_owned();
        }
    }
    String::from_utf8_lossy(bytes)
        .trim_matches(['\0', '\r', '\n', ' '])
        .to_owned()
}

pub fn classify_wsl_unavailable(detail: &str) -> bool {
    let lower = detail.to_ascii_lowercase();
    lower.contains("wsl_e_")
        || lower.contains("no installed distributions")
        || lower.contains("no distribution with the supplied name")
        || lower.contains("wsl (wsl.exe) is not")
        || lower.contains("openssh client (ssh) is not installed inside wsl")
        || lower.contains("failed to launch wsl.exe")
        || lower.contains("command not found")
        || lower.contains("ssh: not found")
}

#[cfg(windows)]
type WslReadyCacheKey = (Option<String>, Option<String>);
#[cfg(windows)]
type WslReadyCacheMap =
    std::collections::HashMap<WslReadyCacheKey, (std::time::Instant, WslControlOptions)>;

#[cfg(windows)]
fn wsl_ready_cache() -> &'static std::sync::Mutex<WslReadyCacheMap> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<WslReadyCacheMap>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

#[cfg(windows)]
const WSL_READY_CACHE_TTL: Duration = Duration::from_secs(30);

#[cfg(windows)]
fn ensure_wsl_ssh_ready_internal(
    distro: Option<&str>,
    host: Option<&str>,
) -> Result<WslControlOptions> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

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
        .creation_flags(0x08000000)
        .output()
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                anyhow::anyhow!("WSL (wsl.exe) is not installed or available on PATH")
            } else {
                anyhow::anyhow!("Failed to launch wsl.exe: {error}")
            }
        })?;
    if !output.status.success() {
        let stderr = decode_wsl_output(&output.stderr);
        if stderr.is_empty() {
            bail!(
                "WSL exited with status {} while preparing ~/.oryc",
                output.status.code().unwrap_or(1)
            );
        }
        bail!("{stderr}");
    }
    let stdout = decode_wsl_output(&output.stdout);
    let options = parse_wsl_ssh_control_options(&stdout);
    let mut cache = wsl_ready_cache().lock().unwrap();
    if cache.len() >= 32 {
        cache.retain(|_, (cached_at, _)| cached_at.elapsed() < WSL_READY_CACHE_TTL);
        if cache.len() >= 32 {
            cache.clear();
        }
    }
    cache.insert(cache_key, (std::time::Instant::now(), options.clone()));
    Ok(options)
}

pub fn parse_stale_control_socket_path(stderr: &str) -> Option<String> {
    for line in stderr.lines() {
        let Some(rest) = line.trim().strip_prefix("Control socket connect(") else {
            continue;
        };
        let Some((path, reason)) = rest.rsplit_once("): ") else {
            continue;
        };
        let reason_lower = reason.trim().to_ascii_lowercase();
        let is_stale = reason_lower.contains("connection refused")
            || reason_lower.contains("connection reset");
        if is_stale && path.starts_with('/') && !path.contains('\0') {
            return Some(path.to_owned());
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WslControlMasterState {
    Active,
    Inactive,
    StaleSocketRemoved(String),
}

#[cfg(windows)]
fn cleanup_wsl_stale_control_socket(distro: Option<&str>, socket_path: &str) -> Result<bool> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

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
        .creation_flags(0x08000000)
        .status()
        .context("Failed to remove stale WSL SSH control socket")?;
    Ok(status.success())
}

#[cfg(windows)]
pub fn check_wsl_control_master(
    distro: Option<&str>,
    control: &WslControlOptions,
    host: &str,
    cleanup_stale: bool,
) -> Result<WslControlMasterState> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    let output = Command::new("wsl.exe")
        .env("WSL_UTF8", "1")
        .args(wsl_exec_prefix(distro))
        .args(["env", "LC_ALL=C", "ssh", "-O", "check"])
        .args(control.check_args())
        .arg(host)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(0x08000000)
        .output()
        .context("Failed to check WSL SSH ControlMaster status")?;
    if output.status.success() {
        return Ok(WslControlMasterState::Active);
    }
    if cleanup_stale {
        let stderr = decode_wsl_output(&output.stderr);
        if let Some(socket_path) = parse_stale_control_socket_path(&stderr)
            && cleanup_wsl_stale_control_socket(distro, &socket_path).unwrap_or(false)
        {
            return Ok(WslControlMasterState::StaleSocketRemoved(socket_path));
        }
    }
    Ok(WslControlMasterState::Inactive)
}

#[cfg(windows)]
pub fn ensure_wsl_ssh_ready(distro: Option<&str>) -> Result<()> {
    ensure_wsl_ssh_ready_internal(distro, None).map(|_| ())
}

#[cfg(windows)]
pub fn ensure_wsl_ssh_ready_for_host(
    distro: Option<&str>,
    host: &str,
) -> Result<WslControlOptions> {
    ensure_wsl_ssh_ready_internal(distro, Some(host))
}

pub fn classify_ssh_failure(stderr: &str) -> SshFailureKind {
    if classify_wsl_unavailable(stderr) {
        return SshFailureKind::Unavailable;
    }
    let lower = stderr.to_ascii_lowercase();
    if lower.contains("host key verification failed")
        || lower.contains("remote host identification has changed")
    {
        return SshFailureKind::HostKeyFailed;
    }
    if lower.contains("permission denied")
        || lower.contains("authentication failed")
        || lower.contains("no more authentication methods")
    {
        return SshFailureKind::AuthFailed;
    }
    SshFailureKind::Transient
}

pub fn directory(data_dir: &Path) -> PathBuf {
    data_dir.join("bridge-v1")
}

pub fn write_atomic_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let parent = path.parent().context("Missing target directory")?;
    fs::create_dir_all(parent)?;
    let mut temp = NamedTempFile::new_in(parent)?;
    serde_json::to_writer_pretty(&mut temp, value)?;
    temp.write_all(b"\n")?;
    temp.flush()?;
    temp.persist(path)?;
    Ok(())
}

pub fn load_hosts(root: &Path) -> Result<HostConfig> {
    let path = root.join(HOSTS_FILE);
    match fs::read(&path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(HostConfig::default()),
        Err(error) => Err(error.into()),
    }
}

pub fn update_hosts(
    root: &Path,
    mutate: impl FnOnce(&mut HostConfig) -> Result<()>,
) -> Result<HostConfig> {
    fs::create_dir_all(root)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join("hosts.lock"))?;
    lock.lock()?;
    let mut config = load_hosts(root)?;
    mutate(&mut config)?;
    write_atomic_json(&root.join(HOSTS_FILE), &config)?;
    Ok(config)
}

pub fn write_endpoint(root: &Path, endpoint: &DaemonEndpoint) -> Result<()> {
    write_atomic_json(&root.join(CONTROL_FILE), endpoint)
}

pub fn remove_endpoint(root: &Path) {
    let _ = fs::remove_file(root.join(CONTROL_FILE));
}

pub fn load_endpoint(root: &Path) -> Result<Option<DaemonEndpoint>> {
    let lock_path = root.join("daemon.lock");
    let lock = match OpenOptions::new().read(true).write(true).open(&lock_path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if lock.try_lock().is_ok() {
        return Ok(None);
    }
    match fs::read(root.join(CONTROL_FILE)) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub fn send_control(endpoint: &DaemonEndpoint, command: ControlCommand) -> Result<ControlResponse> {
    let addr: SocketAddr = format!("127.0.0.1:{}", endpoint.port).parse()?;
    let request = ControlRequest {
        token: endpoint.token.clone(),
        command,
    };
    let payload = format!("{}\n", serde_json::to_string(&request)?);
    let mut stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT)
        .context("Could not connect to the Oryc bridge daemon")?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(CONNECT_TIMEOUT));
    stream.write_all(payload.as_bytes())?;
    stream.flush()?;
    let mut reader = BufReader::new(&mut stream);
    let line = read_bounded_line(&mut reader, MAX_LINE_BYTES)?;
    Ok(serde_json::from_str(&line)?)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BridgeConfig {
    pub addr: String,
    pub token: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BridgeRequest {
    pub token: String,
    pub args: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BridgeResponse {
    pub ok: bool,
    pub exit_code: i32,
    #[serde(default)]
    pub stdout: String,
    #[serde(default)]
    pub stderr: String,
}

pub fn generate_token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let a = a.as_bytes();
    let b = b.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn resolve_posix_path(cwd: &str, input: &str) -> Result<String> {
    ensure!(
        !input.is_empty() && !input.contains(['\0', '\n', '\r', '\\']),
        "Expected a POSIX path without backslashes or control characters"
    );
    let drive = input.as_bytes().get(1) == Some(&b':') && input.as_bytes()[0].is_ascii_alphabetic();
    ensure!(
        !drive,
        "Remote callers cannot reference Windows drive paths"
    );

    let base = if input.starts_with('/') {
        input.to_owned()
    } else {
        ensure!(
            cwd.starts_with('/') && !cwd.contains(['\0', '\n', '\r', '\\']),
            "Expected an absolute remote working directory"
        );
        format!("{cwd}/{input}")
    };

    let mut parts: Vec<&str> = Vec::new();
    for segment in base.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    Ok(if parts.is_empty() {
        "/".to_owned()
    } else {
        format!("/{}", parts.join("/"))
    })
}

/// Rewrites CLI arguments coming from a remote host so any target path is
/// forced onto `bridge_host` and local Windows filesystem targets are rejected.
pub fn rewrite_remote_args(
    args: &[String],
    cwd: Option<&str>,
    bridge_host: &str,
) -> Result<Vec<String>> {
    launch::validate_host(bridge_host)?;
    ensure!(args.len() <= 64, "Too many arguments");
    for arg in args {
        ensure!(
            !arg.contains(['\0', '\n', '\r']),
            "Arguments cannot contain control characters"
        );
    }

    let remote_cwd = cwd.unwrap_or("/");
    let first = args.first().map(String::as_str);
    if matches!(
        args.iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .as_slice(),
        ["--help" | "-h" | "--version" | "-V"]
            | [
                "open"
                    | "list"
                    | "ls"
                    | "inspect"
                    | "annotate"
                    | "show"
                    | "focus"
                    | "close"
                    | "comment",
                "--help" | "-h",
            ]
    ) || matches!(
        first,
        Some("list" | "ls" | "inspect" | "annotate" | "show" | "focus" | "close")
    ) {
        return Ok(args.to_vec());
    }

    if first == Some("comment") {
        return rewrite_remote_comment_args(args, remote_cwd, bridge_host);
    }

    let mut prefix = Vec::new();
    let mut rest = args;
    if first == Some("open") {
        prefix.push("open".to_owned());
        rest = &args[1..];
        while let Some(flag) = rest.first().map(String::as_str) {
            if flag == "--id" {
                let id = rest.get(1).context("Expected an ID after '--id'")?;
                prefix.push(flag.to_owned());
                prefix.push(id.clone());
                rest = &rest[2..];
            } else {
                break;
            }
        }
    }

    let (target_slice, root_arg) = match rest {
        [head @ .., flag, root] if flag == "--root" => (head, Some(root.as_str())),
        _ => (rest, None),
    };

    let rewritten_target = match target_slice {
        [] => Vec::new(),
        [flag, host, path] if flag == "--remote" => {
            launch::validate_host(host)?;
            ensure!(
                host == bridge_host,
                "Remote callers can only target host '{bridge_host}'"
            );
            let resolved = resolve_posix_path(remote_cwd, path)?;
            vec!["--remote".to_owned(), bridge_host.to_owned(), resolved]
        }
        [value] if !value.starts_with('-') => {
            let resolved = resolve_remote_target(value, remote_cwd, bridge_host)?;
            vec!["--remote".to_owned(), bridge_host.to_owned(), resolved]
        }
        _ => bail!("Expected a file path. Run oryc --help for usage."),
    };

    prefix.extend(rewritten_target);
    if let Some(root) = root_arg {
        prefix.push("--root".to_owned());
        prefix.push(resolve_posix_path(remote_cwd, root)?);
    }
    Ok(prefix)
}

fn rewrite_remote_comment_args(
    args: &[String],
    remote_cwd: &str,
    bridge_host: &str,
) -> Result<Vec<String>> {
    let mut out = Vec::with_capacity(args.len() + 2);
    let mut index = 0;
    let mut saw_target = false;
    while index < args.len() {
        let arg = &args[index];
        if index <= 1 {
            out.push(arg.clone());
            index += 1;
            continue;
        }
        if matches!(
            arg.as_str(),
            "--id"
                | "--status"
                | "--comment"
                | "--rect"
                | "--page"
                | "--heading"
                | "--quote"
                | "--occurrence"
                | "--message"
                | "--author"
                | "--timeout"
        ) {
            let value = args
                .get(index + 1)
                .with_context(|| format!("Expected a value after '{arg}'"))?;
            out.push(arg.clone());
            out.push(value.clone());
            index += 2;
            continue;
        }
        if arg == "--remote" {
            ensure!(!saw_target, "Unexpected extra target argument");
            let host = args
                .get(index + 1)
                .context("Expected host after '--remote'")?;
            let path = args
                .get(index + 2)
                .context("Expected path after '--remote HOST'")?;
            launch::validate_host(host)?;
            ensure!(
                host == bridge_host,
                "Remote callers can only target host '{bridge_host}'"
            );
            out.push("--remote".to_owned());
            out.push(bridge_host.to_owned());
            out.push(resolve_posix_path(remote_cwd, path)?);
            saw_target = true;
            index += 3;
            continue;
        }
        if arg.starts_with('-') {
            out.push(arg.clone());
            index += 1;
            continue;
        }
        ensure!(!saw_target, "Unexpected argument '{arg}'");
        let resolved = resolve_remote_target(arg, remote_cwd, bridge_host)?;
        out.push("--remote".to_owned());
        out.push(bridge_host.to_owned());
        out.push(resolved);
        saw_target = true;
        index += 1;
    }
    Ok(out)
}

fn resolve_remote_target(value: &str, remote_cwd: &str, bridge_host: &str) -> Result<String> {
    let drive = value.as_bytes().get(1) == Some(&b':') && value.as_bytes()[0].is_ascii_alphabetic();
    ensure!(
        !drive && !value.starts_with("\\\\"),
        "Remote callers cannot open local Windows paths"
    );
    if let Some((host, path)) = value.split_once(":/") {
        launch::validate_host(host)?;
        ensure!(
            host == bridge_host,
            "Remote callers can only target host '{bridge_host}'"
        );
        return resolve_posix_path(remote_cwd, &format!("/{path}"));
    }
    resolve_posix_path(remote_cwd, value)
}

pub fn read_bounded_line(reader: &mut impl BufRead, max_bytes: usize) -> Result<String> {
    let mut buffer = Vec::new();
    let mut limited = reader.take((max_bytes + 1) as u64);
    let read = limited.read_until(b'\n', &mut buffer)?;
    ensure!(read > 0, "Connection closed before receiving data");
    ensure!(buffer.len() <= max_bytes, "Bridge message exceeds size cap");
    let text = String::from_utf8(buffer).context("Bridge message is not valid UTF-8")?;
    Ok(text.trim_end_matches(['\r', '\n']).to_owned())
}

pub fn send_request(config: &BridgeConfig, request: &BridgeRequest) -> Result<BridgeResponse> {
    let payload = format!("{}\n", serde_json::to_string(request)?);
    ensure!(
        payload.len() <= MAX_LINE_BYTES,
        "Bridge request exceeds size cap"
    );

    #[cfg(unix)]
    if let Some(socket_path) = config
        .addr
        .strip_prefix("unix://")
        .or_else(|| config.addr.starts_with('/').then_some(config.addr.as_str()))
    {
        use std::os::unix::net::UnixStream;
        let mut stream = UnixStream::connect(socket_path)
            .with_context(|| format!("Could not connect to Oryc bridge at {socket_path}"))?;
        let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
        let _ = stream.set_write_timeout(Some(CONNECT_TIMEOUT));
        return exchange(&mut stream, payload.as_bytes());
    }

    let socket_addr: SocketAddr = config
        .addr
        .parse()
        .with_context(|| format!("Invalid Oryc bridge address '{}'", config.addr))?;
    ensure!(
        socket_addr.ip().is_loopback(),
        "Oryc bridge connections are restricted to loopback addresses"
    );
    let mut stream = TcpStream::connect_timeout(&socket_addr, CONNECT_TIMEOUT)
        .with_context(|| format!("Could not connect to Oryc bridge at {socket_addr}"))?;
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(CONNECT_TIMEOUT));
    exchange(&mut stream, payload.as_bytes())
}

fn exchange<S: Read + Write>(stream: &mut S, payload: &[u8]) -> Result<BridgeResponse> {
    stream.write_all(payload)?;
    stream.flush()?;
    let mut reader = BufReader::new(stream);
    let line = read_bounded_line(&mut reader, MAX_LINE_BYTES)?;
    Ok(serde_json::from_str(&line)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn resolves_posix_paths_without_windows_contamination() {
        assert_eq!(
            resolve_posix_path("/work/docs", "../charts/fig.png").unwrap(),
            "/work/charts/fig.png"
        );
        assert_eq!(
            resolve_posix_path("/work", "./paper.pdf").unwrap(),
            "/work/paper.pdf"
        );
        assert_eq!(
            resolve_posix_path("/work", "/tmp/out.pdf").unwrap(),
            "/tmp/out.pdf"
        );
        assert!(resolve_posix_path("/work", "C:\\secret.pdf").is_err());
        assert!(resolve_posix_path("/work", "a\\b.pdf").is_err());
    }

    #[test]
    fn rewrites_remote_open_targets_and_blocks_cross_host_pivots() {
        let args: Vec<String> = vec!["open", "--id", "fig", "./chart.png"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(
            rewrite_remote_args(&args, Some("/work/out"), "devbox").unwrap(),
            vec![
                "open",
                "--id",
                "fig",
                "--remote",
                "devbox",
                "/work/out/chart.png"
            ]
        );

        let root_args: Vec<String> = vec!["docs/report.md", "--root", "."]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(
            rewrite_remote_args(&root_args, Some("/repo"), "devbox").unwrap(),
            vec![
                "--remote",
                "devbox",
                "/repo/docs/report.md",
                "--root",
                "/repo"
            ]
        );

        let unnamed: Vec<String> = vec!["open", "./chart.png"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(
            rewrite_remote_args(&unnamed, Some("/work/out"), "devbox").unwrap(),
            vec!["open", "--remote", "devbox", "/work/out/chart.png"]
        );

        let removed_flag: Vec<String> = vec!["open", "--new-window", "./chart.png"]
            .into_iter()
            .map(String::from)
            .collect();
        assert!(rewrite_remote_args(&removed_flag, Some("/work/out"), "devbox").is_err());

        let comment_path: Vec<String> = vec!["comment", "list", "./chart.png", "--json"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(
            rewrite_remote_args(&comment_path, Some("/work/out"), "devbox").unwrap(),
            vec![
                "comment",
                "list",
                "--remote",
                "devbox",
                "/work/out/chart.png",
                "--json"
            ]
        );

        let comment_id: Vec<String> = vec![
            "comment",
            "resolve",
            "--id",
            "chart",
            "--comment",
            "c1",
            "--json",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert_eq!(
            rewrite_remote_args(&comment_id, Some("/work/out"), "devbox").unwrap(),
            comment_id
        );

        let comment_wait: Vec<String> = vec![
            "comment",
            "list",
            "--wait",
            "--timeout",
            "90",
            "./chart.png",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert_eq!(
            rewrite_remote_args(&comment_wait, Some("/work/out"), "devbox").unwrap(),
            vec![
                "comment",
                "list",
                "--wait",
                "--timeout",
                "90",
                "--remote",
                "devbox",
                "/work/out/chart.png"
            ]
        );

        let other_host: Vec<String> = vec!["open", "--remote", "other", "/etc/passwd"]
            .into_iter()
            .map(String::from)
            .collect();
        assert!(rewrite_remote_args(&other_host, Some("/"), "devbox").is_err());

        let windows_local: Vec<String> = vec!["open", "C:\\Windows\\win.ini"]
            .into_iter()
            .map(String::from)
            .collect();
        assert!(rewrite_remote_args(&windows_local, Some("/"), "devbox").is_err());

        for help_args in [vec!["--help"], vec!["open", "--help"], vec!["--version"]] {
            let owned: Vec<String> = help_args.into_iter().map(String::from).collect();
            assert_eq!(
                rewrite_remote_args(&owned, Some("/"), "devbox").unwrap(),
                owned
            );
        }
    }

    #[test]
    fn token_comparison_is_exact() {
        let token = generate_token();
        assert_eq!(token.len(), 64);
        assert!(constant_time_eq(&token, &token));
        assert!(!constant_time_eq(&token, "wrong"));
        let mut altered = token.clone();
        altered.replace_range(0..1, if token.starts_with('a') { "b" } else { "a" });
        assert!(!constant_time_eq(&token, &altered));
    }

    #[test]
    fn loopback_tcp_round_trip() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let line = read_bounded_line(&mut reader, MAX_LINE_BYTES).unwrap();
            let req: BridgeRequest = serde_json::from_str(&line).unwrap();
            assert_eq!(req.token, "secret");
            assert_eq!(req.args, vec!["list", "--json"]);
            let resp = BridgeResponse {
                ok: true,
                exit_code: 0,
                stdout: "[]\n".into(),
                stderr: String::new(),
            };
            writeln!(stream, "{}", serde_json::to_string(&resp).unwrap()).unwrap();
        });

        let config = BridgeConfig {
            addr,
            token: "secret".into(),
        };
        let response = send_request(
            &config,
            &BridgeRequest {
                token: "secret".into(),
                args: vec!["list".into(), "--json".into()],
                cwd: Some("/work".into()),
            },
        )
        .unwrap();
        server.join().unwrap();
        assert!(response.ok);
        assert_eq!(response.stdout, "[]\n");
    }

    #[test]
    fn host_config_updates_and_ssh_failure_classification() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = update_hosts(dir.path(), |hosts| {
            hosts.upsert_host("devbox".into(), HostTransport::Ssh);
            hosts.upsert_host(
                "cluster".into(),
                HostTransport::Wsl {
                    distro: Some("Ubuntu".into()),
                },
            );
            hosts.include_herdr_machines = false;
            Ok(())
        })
        .unwrap();
        assert_eq!(cfg.hosts.len(), 2);
        assert_eq!(cfg.wsl_distro("devbox"), None);
        assert_eq!(cfg.wsl_distro("cluster"), Some(Some("Ubuntu")));
        assert!(!cfg.include_herdr_machines);
        assert_eq!(load_hosts(dir.path()).unwrap(), cfg);

        // Existing bare-string hosts.json format remains readable.
        fs::write(
            dir.path().join(HOSTS_FILE),
            r#"{"hosts":["legacy-box"],"include_herdr_machines":true}"#,
        )
        .unwrap();
        let legacy = load_hosts(dir.path()).unwrap();
        assert_eq!(legacy.hosts, vec![HostEntry::from("legacy-box")]);
        assert_eq!(legacy.wsl_distro("legacy-box"), None);

        assert_eq!(
            classify_ssh_failure("Permission denied (publickey)."),
            SshFailureKind::AuthFailed
        );
        assert_eq!(
            classify_ssh_failure("Host key verification failed."),
            SshFailureKind::HostKeyFailed
        );
        assert_eq!(
            classify_ssh_failure("ssh: connect to host devbox: Connection timed out"),
            SshFailureKind::Transient
        );
        assert_eq!(
            classify_ssh_failure(
                "There is no distribution with the supplied name. Error code: Wsl/Service/WSL_E_DISTRO_NOT_FOUND"
            ),
            SshFailureKind::Unavailable
        );
        assert_eq!(
            classify_ssh_failure("OpenSSH client (ssh) is not installed inside WSL"),
            SshFailureKind::Unavailable
        );

        let utf16: Vec<u8> = "WSL_E_DISTRO_NOT_FOUND"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(decode_wsl_output(&utf16), "WSL_E_DISTRO_NOT_FOUND");
        assert_eq!(decode_wsl_output(b"plain utf8\r\n"), "plain utf8");

        assert!(validate_wsl_distro("Ubuntu-24.04").is_ok());
        assert!(validate_wsl_distro("-Ubuntu").is_err());
        assert!(validate_wsl_distro("").is_err());

        let existing = parse_wsl_ssh_control_options(
            "hostname cluster.example.edu\ncontrolmaster auto\ncontrolpath /home/user/.ssh/cm-123\ncontrolpersist 28800\n",
        );
        assert_eq!(
            existing,
            WslControlOptions {
                has_control_path: true,
                has_control_master: true,
                has_control_persist: true,
            }
        );
        assert!(existing.check_args().is_empty());
        assert_eq!(
            existing.ssh_mux_args(false),
            vec![
                "-o",
                "ServerAliveInterval=30",
                "-o",
                "ServerAliveCountMax=3",
                "-o",
                "TCPKeepAlive=yes",
            ]
        );
        assert_eq!(
            existing.ssh_mux_args(true),
            vec![
                "-o",
                "ControlMaster=yes",
                "-o",
                "ServerAliveInterval=30",
                "-o",
                "ServerAliveCountMax=3",
                "-o",
                "TCPKeepAlive=yes",
            ]
        );

        let unconfigured = parse_wsl_ssh_control_options(
            "controlmaster false\ncontrolpath none\ncontrolpersist no\n",
        );
        assert_eq!(unconfigured, WslControlOptions::default());
        assert_eq!(
            unconfigured.check_args(),
            vec!["-o", "ControlPath=~/.oryc/ssh-cm-%C"]
        );
        assert_eq!(
            unconfigured.ssh_mux_args(false),
            vec![
                "-o",
                "ControlMaster=auto",
                "-o",
                "ControlPath=~/.oryc/ssh-cm-%C",
                "-o",
                "ControlPersist=yes",
                "-o",
                "ServerAliveInterval=30",
                "-o",
                "ServerAliveCountMax=3",
                "-o",
                "TCPKeepAlive=yes",
            ]
        );
    }

    #[test]
    fn parses_stale_control_socket_paths_from_ssh_check_stderr() {
        assert_eq!(
            parse_stale_control_socket_path(
                "Control socket connect(/home/user/.ssh/cm-43af9414882c0d659a50ba7dfc8396b8fcb8a857): Connection refused\n"
            ),
            Some("/home/user/.ssh/cm-43af9414882c0d659a50ba7dfc8396b8fcb8a857".into())
        );
        assert_eq!(
            parse_stale_control_socket_path(
                "Control socket connect(/home/user/.oryc/ssh-cm-abc): Connection reset by peer"
            ),
            Some("/home/user/.oryc/ssh-cm-abc".into())
        );
        assert_eq!(
            parse_stale_control_socket_path(
                "Control socket connect(/home/user/.ssh/cm-123): No such file or directory"
            ),
            None
        );
        assert_eq!(
            parse_stale_control_socket_path(
                "Control socket connect(/home/user/.ssh/cm-123): Permission denied"
            ),
            None
        );
        assert_eq!(
            parse_stale_control_socket_path(
                "Control socket connect(relative/path): Connection refused"
            ),
            None
        );
        assert_eq!(
            parse_stale_control_socket_path("Master running (pid=12345)"),
            None
        );
    }
}
