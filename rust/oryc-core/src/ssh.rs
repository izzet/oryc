use crate::failure::PendingFile;
use crate::{Browser, Prompt, RemoteEntry, Target, auth::Broker, launch::validate_host};
use anyhow::{Context, Result, bail, ensure};
use russh::{
    MethodKind, client, kex,
    keys::{self, PublicKeyOrCertificate},
};
use russh_sftp::{client::SftpSession, protocol::FileAttributes};
use std::{
    borrow::Cow,
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex as StdMutex, OnceLock},
    time::{Duration, Instant},
};
use tokio::io::AsyncReadExt;
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

pub fn home() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_default()
}
fn expand(value: &str) -> PathBuf {
    if let Some(rest) = value
        .strip_prefix("~/")
        .or_else(|| value.strip_prefix("~\\"))
    {
        home().join(rest)
    } else {
        PathBuf::from(value.replace(
            "__PROGRAMDATA__",
            &std::env::var("PROGRAMDATA").unwrap_or_default(),
        ))
    }
}

pub fn aliases() -> Vec<String> {
    fn visit(
        path: &Path,
        depth: usize,
        seen: &mut BTreeSet<PathBuf>,
        names: &mut BTreeSet<String>,
    ) {
        if depth > 8 || seen.len() > 100 || !seen.insert(path.to_owned()) {
            return;
        }
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            let mut parts = line.split_whitespace();
            match parts.next().unwrap_or("").to_lowercase().as_str() {
                "host" => {
                    for alias in parts {
                        if !alias.contains(['*', '?', '!']) && validate_host(alias).is_ok() {
                            names.insert(alias.into());
                        }
                    }
                }
                "include" => {
                    for pattern in parts {
                        let pattern = expand(pattern.trim_matches('"'));
                        let pattern = if pattern.is_absolute() {
                            pattern
                        } else {
                            home().join(".ssh").join(pattern)
                        };
                        if let Ok(paths) = glob::glob(&pattern.to_string_lossy()) {
                            for file in paths.flatten() {
                                visit(&file, depth + 1, seen, names);
                            }
                        }
                    }
                }
                _ => (),
            }
        }
    }
    let mut names = BTreeSet::new();
    visit(
        &home().join(".ssh/config"),
        0,
        &mut BTreeSet::new(),
        &mut names,
    );
    if let Ok(home_dir) = crate::paths::home_dir()
        && let Ok(bridge_cfg) = crate::bridge::load_hosts(&home_dir)
    {
        for entry in &bridge_cfg.hosts {
            let trimmed = entry.host().trim();
            if validate_host(trimmed).is_ok() {
                names.insert(trimmed.to_owned());
            }
        }
    }
    names.into_iter().collect()
}

#[derive(Clone)]
pub struct Config {
    pub alias: String,
    pub host: String,
    pub user: String,
    pub port: u16,
    identities: Vec<PathBuf>,
    trust_files: Vec<PathBuf>,
    agent: Option<String>,
    identities_only: bool,
    password: bool,
    interactive: bool,
    kex: Vec<kex::Name>,
}

// Intersect OpenSSH's effective host policy with algorithms supported here.
// NIST ECDH is implemented by russh but omitted from its default preferences.
fn key_exchanges(configured: Option<&str>) -> Result<Vec<kex::Name>> {
    let defaults = russh::Preferred::default();
    let Some(configured) = configured else {
        return Ok(defaults.kex.to_vec());
    };
    let compatible = [
        kex::ECDH_SHA2_NISTP256,
        kex::ECDH_SHA2_NISTP384,
        kex::ECDH_SHA2_NISTP521,
    ];
    let mut selected = Vec::new();
    for name in configured.split(',') {
        if let Ok(algorithm) = kex::Name::try_from(name)
            && (defaults.kex.contains(&algorithm) || compatible.contains(&algorithm))
            && !selected.contains(&algorithm)
        {
            selected.push(algorithm);
        }
    }
    ensure!(
        !selected.is_empty(),
        "Unsupported SSH KexAlgorithms: no supported key exchange remains for this host"
    );
    // These are protocol markers, not configurable key-exchange algorithms.
    selected.extend([
        kex::EXTENSION_SUPPORT_AS_CLIENT,
        kex::EXTENSION_SUPPORT_AS_SERVER,
        kex::EXTENSION_OPENSSH_STRICT_KEX_AS_CLIENT,
        kex::EXTENSION_OPENSSH_STRICT_KEX_AS_SERVER,
    ]);
    Ok(selected)
}

fn client_options(exchanges: Vec<kex::Name>) -> client::Config {
    client::Config {
        inactivity_timeout: Some(Duration::from_secs(300)),
        keepalive_interval: Some(Duration::from_secs(30)),
        keepalive_max: 3,
        preferred: russh::Preferred {
            kex: Cow::Owned(exchanges),
            ..Default::default()
        },
        ..Default::default()
    }
}

type ConfigCacheKey = (String, Option<String>, Option<u16>);
const CONFIG_CACHE_TTL: Duration = Duration::from_secs(30);

fn config_cache() -> &'static StdMutex<HashMap<ConfigCacheKey, (Instant, Config)>> {
    static CACHE: OnceLock<StdMutex<HashMap<ConfigCacheKey, (Instant, Config)>>> = OnceLock::new();
    CACHE.get_or_init(|| StdMutex::new(HashMap::new()))
}

async fn join_bounded<T, F: std::future::Future<Output = T>>(futures: Vec<F>) -> Vec<T> {
    let mut pinned: Vec<_> = futures.into_iter().map(Box::pin).collect();
    let mut done: Vec<Option<T>> = (0..pinned.len()).map(|_| None).collect();
    let mut remaining = pinned.len();
    std::future::poll_fn(|cx| {
        for (i, fut) in pinned.iter_mut().enumerate() {
            if done[i].is_some() {
                continue;
            }
            if let std::task::Poll::Ready(val) = fut.as_mut().poll(cx) {
                done[i] = Some(val);
                remaining -= 1;
            }
        }
        if remaining == 0 {
            std::task::Poll::Ready(())
        } else {
            std::task::Poll::Pending
        }
    })
    .await;
    done.into_iter().map(Option::unwrap).collect()
}

pub async fn resolve(target: &Target) -> Result<Config> {
    let Target::Remote {
        host: alias,
        user,
        port,
        ..
    } = target
    else {
        bail!("Not a remote document")
    };
    validate_host(alias)?;
    let cache_key = (alias.clone(), user.clone(), *port);
    if let Some((cached_at, config)) = config_cache().lock().unwrap().get(&cache_key)
        && cached_at.elapsed() < CONFIG_CACHE_TTL
    {
        return Ok(config.clone());
    }
    let mut cmd = tokio::process::Command::new("ssh");
    cmd.arg("-G");
    if let Some(port) = port {
        ensure!(*port > 0, "Port must be between 1 and 65535");
        cmd.args(["-p", &port.to_string()]);
    }
    if let Some(user) = user {
        ensure!(
            !user.is_empty() && !user.contains(['\0', '\n', '\r']),
            "Invalid SSH username"
        );
        cmd.args(["-l", user]);
    }
    cmd.arg(alias);
    crate::platform::configure_hidden_tokio_command(&mut cmd);
    let result = tokio::time::timeout(Duration::from_secs(10), cmd.output())
        .await
        .context("SSH config lookup timed out")?;
    let text = match result {
        Ok(output) => { ensure!(output.status.success(), "Invalid SSH configuration: {}", String::from_utf8_lossy(&output.stderr)); String::from_utf8(output.stdout)? },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && user.is_some() => format!("hostname {alias}\nuser {}\nport {}\n", user.as_deref().unwrap(), port.unwrap_or(22)),
        Err(error) => return Err(error).context("OpenSSH is needed to resolve aliases; use a custom host with an explicit username if ssh is unavailable"),
    };
    let values = |name: &str| {
        text.lines()
            .filter_map(|line| line.strip_prefix(&format!("{name} ")))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let first = |name: &str| values(name).into_iter().next();
    for name in [
        "proxyjump",
        "proxycommand",
        "hostkeyalias",
        "certificatefile",
    ] {
        if let Some(value) = first(name) {
            #[cfg(target_os = "macos")]
            let hint = format!(
                "Unsupported SSH setting {name}: direct connections do not support it. Run `oryc bridge add {alias} --openssh` and `oryc bridge reconnect {alias}` to use OpenSSH instead"
            );
            #[cfg(not(target_os = "macos"))]
            let hint = format!(
                "Unsupported SSH setting {name}: native direct connections are supported; edit this profile or choose a direct host"
            );
            ensure!(value == "none", "{hint}");
        }
    }
    if let Some(value) = first("gssapiauthentication") {
        #[cfg(target_os = "macos")]
        let hint = format!(
            "GSSAPI is not supported by direct connections. Run `oryc bridge add {alias} --openssh` and `oryc bridge reconnect {alias}` to use OpenSSH instead"
        );
        #[cfg(not(target_os = "macos"))]
        let hint = "GSSAPI is not supported by this transport".to_owned();
        ensure!(value != "yes", "{hint}");
    }
    let trust_files = ["userknownhostsfile", "globalknownhostsfile"]
        .iter()
        .flat_map(|n| values(n))
        .flat_map(|v| v.split_whitespace().map(expand).collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let identities = values("identityfile")
        .iter()
        .filter(|s| s.as_str() != "none")
        .map(|v| expand(v))
        .collect::<Vec<_>>();
    let config = Config {
        alias: alias.clone(),
        host: first("hostname").context("SSH hostname missing")?,
        user: first("user").context("SSH username missing")?,
        port: first("port").unwrap_or("22".into()).parse()?,
        identities: if identities.is_empty() {
            vec![home().join(".ssh/id_ed25519"), home().join(".ssh/id_rsa")]
        } else {
            identities
        },
        trust_files: if trust_files.is_empty() {
            vec![home().join(".ssh/known_hosts")]
        } else {
            trust_files
        },
        agent: first("identityagent"),
        identities_only: first("identitiesonly").as_deref() == Some("yes"),
        password: first("passwordauthentication").as_deref() != Some("no"),
        interactive: first("kbdinteractiveauthentication").as_deref() != Some("no"),
        kex: key_exchanges(first("kexalgorithms").as_deref())?,
    };
    let mut cache = config_cache().lock().unwrap();
    if cache.len() >= 32 {
        cache.retain(|_, (cached_at, _)| cached_at.elapsed() < CONFIG_CACHE_TTL);
        if cache.len() >= 32 {
            cache.clear();
        }
    }
    cache.insert(cache_key, (Instant::now(), config.clone()));
    Ok(config)
}

struct Handler {
    config: Config,
    app_trust: PathBuf,
    broker: Arc<Broker>,
    owner: String,
    cancel: CancellationToken,
}
impl client::Handler for Handler {
    type Error = anyhow::Error;
    async fn check_server_key(&mut self, server: &PublicKeyOrCertificate) -> Result<bool> {
        ensure!(
            server.certificate().is_none(),
            "Host certificates are not supported; connection blocked"
        );
        let key = server.public_key();
        let mut matched = false;
        for path in self
            .config
            .trust_files
            .iter()
            .chain(std::iter::once(&self.app_trust))
        {
            match std::fs::read_to_string(path) {
                Ok(text) => {
                    for line in text
                        .lines()
                        .filter(|l| !l.trim().is_empty() && !l.trim().starts_with('#'))
                    {
                        let first = line.split_whitespace().next().unwrap_or("");
                        ensure!(
                            !first.starts_with('@') && !first.contains(['*', '?', '!']),
                            "Unsupported known_hosts marker/pattern in {}. Connection blocked rather than bypassing trust policy",
                            path.display()
                        );
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e).context("Cannot read host trust file"),
            }
            matched |= keys::check_known_hosts_path(&self.config.host, self.config.port, &key, path)
                .context("HOST KEY CHANGED: connection blocked. Verify the server identity independently before correcting the trusted key")?;
        }
        if matched {
            return Ok(true);
        }
        let fingerprint = key.fingerprint(keys::HashAlg::Sha256);
        let detail = format!(
            "{}:{} · {}\n{}\nVerify this fingerprint before trusting this server.",
            self.config.host,
            self.config.port,
            key.algorithm(),
            fingerprint
        );
        let answer = self
            .broker
            .ask(
                &self.owner,
                "trust",
                "Unknown SSH host",
                &detail,
                vec![],
                &self.cancel,
            )
            .await?;
        match answer.first().map(String::as_str) {
            Some("once") => Ok(true),
            Some("save") => {
                keys::known_hosts::learn_known_hosts_path(
                    &self.config.host,
                    self.config.port,
                    &key,
                    &self.app_trust,
                )?;
                Ok(true)
            }
            _ => bail!("Connection cancelled: host key was not trusted"),
        }
    }
}

struct ChildStdio {
    stdout: tokio::process::ChildStdout,
    stdin: tokio::process::ChildStdin,
}

impl tokio::io::AsyncRead for ChildStdio {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.stdout).poll_read(cx, buf)
    }
}

impl tokio::io::AsyncWrite for ChildStdio {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut self.stdin).poll_write(cx, buf)
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.stdin).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.stdin).poll_shutdown(cx)
    }
}

enum SessionTransport {
    Direct(client::Handle<Handler>),
    #[cfg(any(windows, target_os = "macos"))]
    Mux(Box<tokio::sync::Mutex<tokio::process::Child>>),
}

pub struct Session {
    pub sftp: SftpSession,
    transport: SessionTransport,
    pub config: Config,
}

fn transport_failure(error: &anyhow::Error) -> bool {
    use russh_sftp::{client::error::Error as SftpError, protocol::StatusCode};
    fn is_transport(cause: &(dyn std::error::Error + 'static)) -> bool {
        if let Some(error) = cause.downcast_ref::<SftpError>() {
            return match error {
                SftpError::Status(status) => matches!(
                    status.status_code,
                    StatusCode::NoConnection | StatusCode::ConnectionLost | StatusCode::BadMessage
                ),
                _ => true,
            };
        }
        if let Some(error) = cause.downcast_ref::<std::io::Error>() {
            // std::io::Error does not expose its boxed error itself through source().
            return error.get_ref().is_some_and(|inner| is_transport(inner))
                || matches!(
                    error.kind(),
                    std::io::ErrorKind::BrokenPipe
                        | std::io::ErrorKind::ConnectionAborted
                        | std::io::ErrorKind::ConnectionReset
                        | std::io::ErrorKind::NotConnected
                        | std::io::ErrorKind::UnexpectedEof
                        | std::io::ErrorKind::TimedOut
                );
        }
        cause.is::<russh::Error>()
    }
    error.chain().any(is_transport)
}

impl Session {
    pub fn needs_reconnect(&self, error: &anyhow::Error) -> bool {
        let disconnected = match &self.transport {
            SessionTransport::Direct(handle) => handle.is_closed(),
            #[cfg(any(windows, target_os = "macos"))]
            SessionTransport::Mux(child) => child
                .try_lock()
                .is_ok_and(|mut proc_guard| matches!(proc_guard.try_wait(), Ok(Some(_)))),
        };
        disconnected || transport_failure(error)
    }

    #[cfg(any(windows, target_os = "macos"))]
    async fn finish_mux_sftp(
        mut child: tokio::process::Child,
        alias: &str,
        user: Option<&str>,
        port: Option<u16>,
        transport_label: &str,
        decode_stderr: fn(&[u8]) -> String,
        cancel: &CancellationToken,
    ) -> Result<Self> {
        let stdin = child
            .stdin
            .take()
            .with_context(|| format!("Missing {transport_label} SSH stdin"))?;
        let stdout = child
            .stdout
            .take()
            .with_context(|| format!("Missing {transport_label} SSH stdout"))?;
        let mut stderr = child
            .stderr
            .take()
            .with_context(|| format!("Missing {transport_label} SSH stderr"))?;
        let stderr_task = tokio::spawn(async move {
            let mut buf = Vec::new();
            let _ = (&mut stderr).take(16 * 1024).read_to_end(&mut buf).await;
            decode_stderr(&buf)
        });

        let sftp_init = tokio::select! {
            _ = cancel.cancelled() => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                bail!("Connection cancelled");
            }
            result = SftpSession::new(ChildStdio { stdout, stdin }) => result,
        };
        let sftp = match sftp_init {
            Ok(sftp) => {
                stderr_task.abort();
                sftp
            }
            Err(error) => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                let detail = tokio::time::timeout(Duration::from_secs(2), stderr_task)
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .unwrap_or_default();
                if matches!(
                    crate::bridge::classify_ssh_failure(&detail),
                    crate::bridge::SshFailureKind::AuthFailed
                ) {
                    bail!(
                        "Authentication required for {transport_label} host '{alias}'. Run `oryc bridge reconnect {alias}` in a terminal, then Retry."
                    );
                }
                if !detail.is_empty() {
                    bail!("{transport_label} SSH connection to '{alias}' failed: {detail}");
                }
                return Err(error).with_context(|| {
                    format!("Server did not provide SFTP over {transport_label}")
                });
            }
        };
        sftp.set_timeout(30);
        let config = Config {
            alias: alias.to_owned(),
            host: alias.to_owned(),
            user: user.unwrap_or_default().to_owned(),
            port: port.unwrap_or(22),
            identities: Vec::new(),
            trust_files: Vec::new(),
            agent: None,
            identities_only: false,
            password: false,
            interactive: false,
            kex: Vec::new(),
        };
        Ok(Self {
            sftp,
            transport: SessionTransport::Mux(Box::new(tokio::sync::Mutex::new(child))),
            config,
        })
    }

    #[cfg(target_os = "macos")]
    fn configured_openssh(host: &str) -> bool {
        let Ok(dir) = crate::paths::home_dir() else {
            return false;
        };
        let Ok(config) = crate::bridge::load_hosts(&dir) else {
            return false;
        };
        config.uses_openssh(host)
    }

    #[cfg(target_os = "macos")]
    async fn connect_openssh(target: &Target, cancel: &CancellationToken) -> Result<Self> {
        let Target::Remote {
            host: alias,
            user,
            port,
            ..
        } = target
        else {
            bail!("Not a remote document");
        };
        validate_host(alias)?;
        if let Some(port) = port {
            ensure!(*port > 0, "Port must be between 1 and 65535");
        }
        if let Some(user) = user {
            ensure!(
                !user.is_empty() && !user.contains(['\0', '\n', '\r']),
                "Invalid SSH username"
            );
        }

        let alias_owned = alias.clone();
        let control = tokio::select! {
            _ = cancel.cancelled() => bail!("Connection cancelled"),
            result = tokio::task::spawn_blocking(move || {
                crate::bridge::ensure_openssh_ready_for_host(&alias_owned)
            }) => {
                result.context("OpenSSH readiness task failed")??
            }
        };

        let mut cmd = tokio::process::Command::new("ssh");
        cmd.args([
            "-T",
            "-o",
            "BatchMode=yes",
            "-o",
            "ClearAllForwardings=yes",
            "-o",
            "ConnectTimeout=15",
        ])
        .args(control.ssh_mux_args(false));
        if let Some(port) = port {
            cmd.args(["-p", &port.to_string()]);
        }
        if let Some(user) = user {
            cmd.args(["-l", user]);
        }
        cmd.args([alias.as_str(), "-s", "sftp"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);

        let child = cmd.spawn().map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                anyhow::anyhow!("OpenSSH client (ssh) is not installed or available on PATH")
            } else {
                anyhow::anyhow!("Failed to launch ssh for SFTP: {error}")
            }
        })?;
        Self::finish_mux_sftp(
            child,
            alias,
            user.as_deref(),
            *port,
            "OpenSSH",
            |bytes| String::from_utf8_lossy(bytes).trim().to_owned(),
            cancel,
        )
        .await
    }

    #[cfg(windows)]
    fn configured_wsl_distro(host: &str) -> Option<Option<String>> {
        let dir = crate::paths::home_dir().ok()?;
        let config = crate::bridge::load_hosts(&dir).ok()?;
        config
            .wsl_distro(host)
            .map(|distro| distro.map(str::to_owned))
    }

    #[cfg(windows)]
    async fn connect_wsl(
        target: &Target,
        distro: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<Self> {
        let Target::Remote {
            host: alias,
            user,
            port,
            ..
        } = target
        else {
            bail!("Not a remote document");
        };
        validate_host(alias)?;
        if let Some(port) = port {
            ensure!(*port > 0, "Port must be between 1 and 65535");
        }
        if let Some(user) = user {
            ensure!(
                !user.is_empty() && !user.contains(['\0', '\n', '\r']),
                "Invalid SSH username"
            );
        }

        let distro_owned = distro.map(str::to_owned);
        let alias_owned = alias.clone();
        let control = tokio::select! {
            _ = cancel.cancelled() => bail!("Connection cancelled"),
            result = tokio::task::spawn_blocking(move || {
                crate::bridge::ensure_wsl_ssh_ready_for_host(
                    distro_owned.as_deref(),
                    &alias_owned,
                )
            }) => {
                result.context("WSL readiness task failed")??
            }
        };

        let mut cmd = tokio::process::Command::new("wsl.exe");
        cmd.env("WSL_UTF8", "1")
            .args(crate::bridge::wsl_exec_prefix(distro))
            .arg("ssh")
            .args([
                "-T",
                "-o",
                "BatchMode=yes",
                "-o",
                "ClearAllForwardings=yes",
                "-o",
                "ConnectTimeout=15",
            ])
            .args(control.ssh_mux_args(false));
        if let Some(port) = port {
            cmd.args(["-p", &port.to_string()]);
        }
        if let Some(user) = user {
            cmd.args(["-l", user]);
        }
        cmd.args([alias.as_str(), "-s", "sftp"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .creation_flags(0x08000000);

        let child = cmd.spawn().map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                anyhow::anyhow!("WSL (wsl.exe) is not installed or available on PATH")
            } else {
                anyhow::anyhow!("Failed to launch wsl.exe for SFTP: {error}")
            }
        })?;
        Self::finish_mux_sftp(
            child,
            alias,
            user.as_deref(),
            *port,
            "WSL",
            crate::bridge::decode_wsl_output,
            cancel,
        )
        .await
    }

    pub async fn connect(
        target: &Target,
        owner: &str,
        broker: Arc<Broker>,
        trust: PathBuf,
        cancel: &CancellationToken,
    ) -> Result<Self> {
        #[cfg(windows)]
        if let Target::Remote { host, .. } = target
            && let Some(distro) = Self::configured_wsl_distro(host)
        {
            return Self::connect_wsl(target, distro.as_deref(), cancel).await;
        }
        #[cfg(target_os = "macos")]
        if let Target::Remote { host, .. } = target
            && Self::configured_openssh(host)
        {
            return Self::connect_openssh(target, cancel).await;
        }
        let config = resolve(target).await?;
        let handler = Handler {
            config: config.clone(),
            app_trust: trust,
            broker: broker.clone(),
            owner: owner.into(),
            cancel: cancel.clone(),
        };
        let options = client_options(config.kex.clone());
        let mut handle = tokio::select! {
            _ = cancel.cancelled() => bail!("Connection cancelled"),
            result = tokio::time::timeout(Duration::from_secs(300), client::connect(Arc::new(options), (config.host.as_str(), config.port), handler)) => result.context("SSH handshake timed out")??,
        };
        let auth = handle.authenticate_none(&config.user).await?;
        let mut authenticated = auth.success();
        let mut methods = match auth {
            client::AuthResult::Failure {
                remaining_methods, ..
            } => remaining_methods,
            _ => russh::MethodSet::empty(),
        };
        if !authenticated && methods.contains(&MethodKind::PublicKey) {
            #[cfg(windows)]
            let agent = keys::agent::client::AgentClient::connect_named_pipe(
                config
                    .agent
                    .as_deref()
                    .filter(|s| *s != "none")
                    .unwrap_or(r"\\.\pipe\openssh-ssh-agent"),
            );
            #[cfg(not(windows))]
            let agent = async {
                match config
                    .agent
                    .as_deref()
                    .filter(|s| !matches!(*s, "none" | "SSH_AUTH_SOCK"))
                {
                    Some(path) => keys::agent::client::AgentClient::connect_uds(expand(path)).await,
                    None => keys::agent::client::AgentClient::connect_env().await,
                }
            };
            if config.agent.as_deref() != Some("none")
                && let Ok(Ok(mut agent)) = tokio::time::timeout(Duration::from_secs(2), agent).await
                && let Ok(identities) = agent.request_identities().await
            {
                for identity in identities.into_iter().take(6) {
                    let keys::agent::AgentIdentity::PublicKey { key, .. } = identity else {
                        continue;
                    };
                    if config.identities_only
                        && !config.identities.iter().any(|p| {
                            let pubpath = PathBuf::from(format!("{}.pub", p.display()));
                            std::fs::read_to_string(pubpath)
                                .ok()
                                .and_then(|s| keys::PublicKey::from_openssh(&s).ok())
                                .is_some_and(|k| k == key)
                        })
                    {
                        continue;
                    }
                    let hash = handle.best_supported_rsa_hash().await?.flatten();
                    match handle
                        .authenticate_publickey_with(&config.user, key, hash, &mut agent)
                        .await
                    {
                        Ok(result) if result.success() => {
                            authenticated = true;
                            break;
                        }
                        Ok(client::AuthResult::Failure {
                            remaining_methods, ..
                        }) => methods = remaining_methods,
                        _ => (),
                    }
                }
            }
            if !authenticated {
                for path in config.identities.iter().filter(|p| p.is_file()) {
                    let key = match keys::load_secret_key(path, None) {
                        Ok(key) => key,
                        Err(keys::Error::KeyIsEncrypted) => {
                            let answer = broker
                                .ask(
                                    owner,
                                    "passphrase",
                                    "Unlock private key",
                                    &format!("{} · {}", config.alias, path.display()),
                                    vec![Prompt {
                                        label: "Private-key passphrase".into(),
                                        echo: false,
                                    }],
                                    cancel,
                                )
                                .await?;
                            let secret =
                                Zeroizing::new(answer.into_iter().next().unwrap_or_default());
                            keys::load_secret_key(path, Some(&secret))
                                .context("Private-key passphrase was rejected")?
                        }
                        Err(_) => continue,
                    };
                    let hash = handle.best_supported_rsa_hash().await?.flatten();
                    let result = handle
                        .authenticate_publickey(
                            &config.user,
                            keys::PrivateKeyWithHashAlg::new(Arc::new(key), hash),
                        )
                        .await?;
                    if result.success() {
                        authenticated = true;
                        break;
                    }
                    if let client::AuthResult::Failure {
                        remaining_methods, ..
                    } = result
                    {
                        methods = remaining_methods;
                    }
                }
            }
        }
        for attempt in 0..3 {
            if authenticated {
                break;
            }
            if config.password && methods.contains(&MethodKind::Password) {
                let answer = broker
                    .ask(
                        owner,
                        "password",
                        "SSH account password",
                        &format!(
                            "{}@{}:{}{}",
                            config.user,
                            config.host,
                            config.port,
                            if attempt > 0 {
                                " · Previous password rejected"
                            } else {
                                ""
                            }
                        ),
                        vec![Prompt {
                            label: "Account password".into(),
                            echo: false,
                        }],
                        cancel,
                    )
                    .await?;
                let secret = Zeroizing::new(answer.into_iter().next().unwrap_or_default());
                let result = handle
                    .authenticate_password(&config.user, secret.as_str())
                    .await?;
                authenticated = result.success();
                if let client::AuthResult::Failure {
                    remaining_methods, ..
                } = result
                {
                    methods = remaining_methods;
                }
            } else if config.interactive && methods.contains(&MethodKind::KeyboardInteractive) {
                let mut response = handle
                    .authenticate_keyboard_interactive_start(&config.user, None::<String>)
                    .await?;
                for _ in 0..8 {
                    match response {
                        client::KeyboardInteractiveAuthResponse::Success => {
                            authenticated = true;
                            break;
                        }
                        client::KeyboardInteractiveAuthResponse::Failure {
                            remaining_methods,
                            ..
                        } => {
                            methods = remaining_methods;
                            break;
                        }
                        client::KeyboardInteractiveAuthResponse::InfoRequest {
                            name,
                            instructions,
                            prompts,
                        } => {
                            let prompts = prompts
                                .into_iter()
                                .map(|p| Prompt {
                                    label: p.prompt,
                                    echo: p.echo,
                                })
                                .collect();
                            let answers = broker
                                .ask(
                                    owner,
                                    "interactive",
                                    &format!("{} · {}", config.alias, name),
                                    &instructions,
                                    prompts,
                                    cancel,
                                )
                                .await?;
                            response = handle
                                .authenticate_keyboard_interactive_respond(answers)
                                .await?;
                        }
                    }
                }
            } else {
                break;
            }
        }
        ensure!(
            authenticated,
            "Authentication failed: no accepted credential or supported method. Retry to reconnect, or check the host's authentication policy"
        );
        let channel = handle.channel_open_session().await?;
        channel.request_subsystem(true, "sftp").await?;
        let sftp = SftpSession::new(channel.into_stream())
            .await
            .context("Server did not provide SFTP")?;
        sftp.set_timeout(30);
        Ok(Self {
            sftp,
            transport: SessionTransport::Direct(handle),
            config,
        })
    }
    pub async fn metadata(&self, path: &str) -> Result<FileAttributes> {
        Ok(self.sftp.metadata(path).await?)
    }
    pub async fn fetch(&self, path: &str, max: u64) -> Result<Vec<u8>> {
        ensure!(
            path.starts_with('/'),
            "Enter an absolute remote path; ~ expansion is not supported"
        );
        let before = self.metadata(path).await?;
        ensure!(before.is_regular(), "The remote path is not a regular file");
        let size = before.size.context("Server omitted the file size")?;
        ensure!(size <= max, "File exceeds configured size limit");
        let file = self.sftp.open(path).await?;
        let mut bytes = Vec::with_capacity(usize::try_from(size.min(max)).unwrap_or(0));
        file.take(max + 1).read_to_end(&mut bytes).await?;
        let after = self.metadata(path).await?;
        ensure!(
            bytes.len() as u64 == size && before.size == after.size && before.mtime == after.mtime,
            PendingFile("File changed during transfer; waiting for a complete rebuild")
        );
        Ok(bytes)
    }
    pub async fn list(&self, path: &str) -> Result<Vec<RemoteEntry>> {
        ensure!(path.starts_with('/'), "Enter an absolute directory path");
        let mut result = Vec::new();
        let mut symlinks = Vec::new();
        for entry in self.sftp.read_dir(path).await? {
            let name = entry.file_name();
            if name == "." || name == ".." {
                continue;
            }
            let full = format!("{}/{}", path.trim_end_matches('/'), name);
            let metadata = entry.metadata();
            if metadata.is_symlink() {
                symlinks.push((name, full, metadata.size));
            } else {
                result.push(RemoteEntry {
                    name,
                    path: full,
                    directory: metadata.is_dir(),
                    size: metadata.size,
                });
            }
        }
        for chunk in symlinks.chunks(8) {
            let resolved = join_bounded(
                chunk
                    .iter()
                    .map(|(_, full, _)| async move {
                        self.sftp
                            .metadata(full)
                            .await
                            .map(|m| m.is_dir())
                            .unwrap_or(false)
                    })
                    .collect(),
            )
            .await;
            for ((name, full, size), directory) in chunk.iter().zip(resolved) {
                result.push(RemoteEntry {
                    name: name.clone(),
                    path: full.clone(),
                    directory,
                    size: *size,
                });
            }
        }
        result.sort_by(|a, b| {
            b.directory
                .cmp(&a.directory)
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(result)
    }
    pub async fn browser(&self, id: String) -> Result<Browser> {
        Ok(Browser {
            id,
            host: self.config.alias.clone(),
            path: self.sftp.canonicalize(".").await?,
        })
    }
    pub async fn close(&self) {
        let _ = self.sftp.close().await;
        match &self.transport {
            SessionTransport::Direct(handle) => {
                let _ = handle
                    .disconnect(russh::Disconnect::ByApplication, "Closed", "en")
                    .await;
            }
            #[cfg(any(windows, target_os = "macos"))]
            SessionTransport::Mux(child) => {
                let mut guard = child.lock().await;
                let _ = guard.kill().await;
                let _ = guard.wait().await;
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod test_server {
    //! Hermetic SSH/SFTP fixture for remote rebuild and reconnect regressions.
    use super::*;
    use russh::{Channel, ChannelId, server};
    use russh_sftp::protocol::{Attrs, Data, Handle, OpenFlags, Status, StatusCode};
    use std::sync::Mutex;

    pub(crate) struct FileState {
        pub bytes: Option<Vec<u8>>,
        pub revision: u32,
        pub unstable: bool,
        pub replace_on_read: bool,
        pub authentications: u32,
    }

    struct Sftp(Arc<Mutex<FileState>>);
    impl russh_sftp::server::Handler for Sftp {
        type Error = StatusCode;
        fn unimplemented(&self) -> StatusCode {
            StatusCode::OpUnsupported
        }

        async fn stat(&mut self, id: u32, _path: String) -> Result<Attrs, StatusCode> {
            let mut state = self.0.lock().unwrap();
            let size = state.bytes.as_ref().ok_or(StatusCode::NoSuchFile)?.len();
            if state.unstable {
                state.revision += 1;
            }
            Ok(Attrs {
                id,
                attrs: FileAttributes {
                    size: Some(size as u64),
                    mtime: Some(state.revision),
                    permissions: Some(0o100644),
                    ..Default::default()
                },
            })
        }
        async fn fstat(&mut self, id: u32, handle: String) -> Result<Attrs, StatusCode> {
            self.stat(id, handle).await
        }
        async fn open(
            &mut self,
            id: u32,
            filename: String,
            _flags: OpenFlags,
            _attrs: FileAttributes,
        ) -> Result<Handle, StatusCode> {
            if self.0.lock().unwrap().bytes.is_none() {
                return Err(StatusCode::NoSuchFile);
            }
            Ok(Handle {
                id,
                handle: filename,
            })
        }
        async fn read(
            &mut self,
            id: u32,
            _handle: String,
            offset: u64,
            len: u32,
        ) -> Result<Data, StatusCode> {
            let mut state = self.0.lock().unwrap();
            let bytes = state.bytes.as_ref().ok_or(StatusCode::NoSuchFile)?;
            let offset = offset as usize;
            if offset >= bytes.len() {
                return Err(StatusCode::Eof);
            }
            let data = bytes[offset..bytes.len().min(offset + len as usize)].to_vec();
            if state.replace_on_read {
                state.replace_on_read = false;
                state.revision += 1;
                state.bytes = Some(b"%PDF-1 replacement during transfer".to_vec());
            }
            Ok(Data { id, data })
        }
        async fn close(&mut self, id: u32, _handle: String) -> Result<Status, StatusCode> {
            Ok(Status {
                id,
                status_code: StatusCode::Ok,
                error_message: String::new(),
                language_tag: String::new(),
            })
        }
    }

    struct Ssh {
        state: Arc<Mutex<FileState>>,
        channel: Option<Channel<server::Msg>>,
    }
    impl server::Handler for Ssh {
        type Error = anyhow::Error;
        async fn auth_password(&mut self, _user: &str, password: &str) -> Result<server::Auth> {
            if password != "fixture-only" {
                return Ok(server::Auth::reject());
            }
            self.state.lock().unwrap().authentications += 1;
            Ok(server::Auth::Accept)
        }
        async fn channel_open_session(
            &mut self,
            channel: Channel<server::Msg>,
            reply: server::ChannelOpenHandle,
            _session: &mut server::Session,
        ) -> Result<()> {
            self.channel = Some(channel);
            reply.accept().await;
            Ok(())
        }
        async fn subsystem_request(
            &mut self,
            id: ChannelId,
            name: &str,
            session: &mut server::Session,
        ) -> Result<()> {
            ensure!(name == "sftp", "expected SFTP");
            session.channel_success(id)?;
            let channel = self.channel.take().unwrap();
            let state = self.state.clone();
            tokio::spawn(async move {
                russh_sftp::server::run(channel.into_stream(), Sftp(state)).await;
            });
            Ok(())
        }
    }
    pub(crate) async fn connect() -> (Session, Arc<Mutex<FileState>>, tokio::task::JoinHandle<()>) {
        let state = Arc::new(Mutex::new(FileState {
            bytes: Some(b"%PDF-1 initial".to_vec()),
            revision: 1,
            unstable: false,
            replace_on_read: false,
            authentications: 0,
        }));
        let key = keys::PrivateKey::random(&mut rand::rng(), keys::Algorithm::Ed25519).unwrap();
        let public_key = key.public_key().to_openssh().unwrap();
        let options = Arc::new(server::Config {
            keys: vec![key],
            ..Default::default()
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let shared = state.clone();
        let fixture = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let session = server::run_stream(
                options,
                socket,
                Ssh {
                    state: shared,
                    channel: None,
                },
            )
            .await
            .unwrap();
            let _ = session.await;
        });
        let trust = tempfile::tempdir().unwrap();
        let trust_path = trust.path().join("known_hosts");
        std::fs::write(
            &trust_path,
            format!("[127.0.0.1]:{} {public_key}\n", address.port()),
        )
        .unwrap();
        let config = Config {
            alias: "127.0.0.1".into(),
            host: "127.0.0.1".into(),
            user: "fixture".into(),
            port: address.port(),
            identities: vec![],
            trust_files: vec![trust_path.clone()],
            agent: None,
            identities_only: true,
            password: true,
            interactive: false,
            kex: key_exchanges(None).unwrap(),
        };
        let handler = Handler {
            config: config.clone(),
            app_trust: trust_path,
            owner: "fixture".into(),
            broker: Arc::new(Broker::new(Arc::new(|| {}))),
            cancel: CancellationToken::new(),
        };
        let mut handle = client::connect(
            Arc::new(client_options(config.kex.clone())),
            address,
            handler,
        )
        .await
        .unwrap();
        assert!(
            handle
                .authenticate_password("fixture", "fixture-only")
                .await
                .unwrap()
                .success()
        );
        let channel = handle.channel_open_session().await.unwrap();
        channel.request_subsystem(true, "sftp").await.unwrap();
        let sftp = SftpSession::new(channel.into_stream()).await.unwrap();
        sftp.set_timeout(2);
        (
            Session {
                sftp,
                transport: super::SessionTransport::Direct(handle),
                config,
            },
            state,
            fixture,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Challenge;
    use russh::{Channel, ChannelId, MethodSet, server};
    use russh_sftp::protocol::{Attrs, File, Handle, Name, Status, StatusCode};

    #[test]
    fn file_errors_do_not_require_reauthentication() {
        use russh_sftp::{
            client::error::Error as SftpError,
            protocol::{Status, StatusCode},
        };
        for code in [
            StatusCode::NoSuchFile,
            StatusCode::PermissionDenied,
            StatusCode::Failure,
        ] {
            let error = anyhow::Error::new(SftpError::Status(Status {
                id: 1,
                status_code: code,
                error_message: "fixture".into(),
                language_tag: "en".into(),
            }))
            .context("remote stat failed");
            assert!(!transport_failure(&error));
        }
        assert!(!transport_failure(&anyhow::anyhow!(
            "File changed during transfer"
        )));
        assert!(!transport_failure(&anyhow::anyhow!(
            "Waiting for the rebuild to settle"
        )));
        assert!(transport_failure(&anyhow::Error::new(SftpError::Timeout)));
        assert!(transport_failure(&anyhow::Error::new(std::io::Error::new(
            std::io::ErrorKind::ConnectionReset,
            "fixture disconnected",
        ))));
        assert!(transport_failure(&anyhow::Error::new(
            std::io::Error::other(SftpError::IO("closed".into()))
        )));
    }

    #[test]
    fn configured_kex_order_and_exclusions_are_preserved() {
        let selected = key_exchanges(Some(
            "ecdh-sha2-nistp384,unknown,curve25519-sha256,ecdh-sha2-nistp384,diffie-hellman-group1-sha1,none",
        ))
        .unwrap();
        assert_eq!(&selected[..2], &[kex::ECDH_SHA2_NISTP384, kex::CURVE25519]);
        assert_eq!(selected.len(), 6);
        assert!(selected.contains(&kex::EXTENSION_OPENSSH_STRICT_KEX_AS_CLIENT));
        assert!(selected.contains(&kex::EXTENSION_SUPPORT_AS_CLIENT));
        assert!(!selected.contains(&kex::ECDH_SHA2_NISTP256));
        assert!(key_exchanges(Some("diffie-hellman-group1-sha1,none,unknown")).is_err());
        assert!(key_exchanges(Some("")).is_err());
        assert_eq!(
            key_exchanges(None).unwrap(),
            russh::Preferred::default().kex.as_ref()
        );
    }

    struct PasswordServer;

    impl server::Handler for PasswordServer {
        type Error = russh::Error;

        async fn auth_none(&mut self, _user: &str) -> Result<server::Auth, Self::Error> {
            Ok(server::Auth::Reject {
                proceed_with_methods: Some(MethodSet::from(&[MethodKind::Password][..])),
                partial_success: false,
            })
        }
    }

    struct PinnedServerKey(keys::PublicKey);

    impl client::Handler for PinnedServerKey {
        type Error = russh::Error;

        async fn check_server_key(
            &mut self,
            key: &PublicKeyOrCertificate,
        ) -> Result<bool, Self::Error> {
            Ok(key.certificate().is_none() && key.public_key() == self.0)
        }
    }

    #[tokio::test]
    async fn nist_ecdh_servers_reach_password_authentication() {
        tokio::time::timeout(Duration::from_secs(30), async {
            for algorithm in [
                kex::ECDH_SHA2_NISTP256,
                kex::ECDH_SHA2_NISTP384,
                kex::ECDH_SHA2_NISTP521,
            ] {
                let key = keys::PrivateKey::random(&mut rand::rng(), keys::Algorithm::Ed25519)
                    .unwrap();
                let pinned = PinnedServerKey(key.public_key().clone());
                let options = server::Config {
                    keys: vec![key],
                    preferred: russh::Preferred {
                        kex: Cow::Owned(vec![algorithm]),
                        ..Default::default()
                    },
                    auth_rejection_time: Duration::from_millis(1),
                    auth_rejection_time_initial: Some(Duration::from_millis(1)),
                    ..Default::default()
                };
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                let address = listener.local_addr().unwrap();
                let fixture = tokio::spawn(async move {
                    let (socket, _) = listener.accept().await.unwrap();
                    let session = server::run_stream(Arc::new(options), socket, PasswordServer)
                        .await
                        .unwrap();
                    session.await.unwrap();
                });
                let exchanges = key_exchanges(Some(
                    "curve25519-sha256,ecdh-sha2-nistp256,ecdh-sha2-nistp384,ecdh-sha2-nistp521,diffie-hellman-group14-sha256",
                ))
                .unwrap();
                let mut connection = client::connect(
                    Arc::new(client_options(exchanges)),
                    address,
                    pinned,
                )
                .await
                .unwrap();
                let client::AuthResult::Failure { remaining_methods, .. } =
                    connection.authenticate_none("fixture").await.unwrap()
                else {
                    panic!("expected password authentication after {algorithm:?}");
                };
                assert!(remaining_methods.contains(&MethodKind::Password));
                connection
                    .disconnect(russh::Disconnect::ByApplication, "test complete", "en")
                    .await
                    .unwrap();
                fixture.await.unwrap();
            }
        })
        .await
        .expect("local SSH negotiation timed out");
    }

    // Direct connections to a server inside the test. The resolved settings go
    // into the cache first, so neither `ssh` nor the user's files are read.

    const PASSWORD: &str = "open sesame";
    const CODE: &str = "123456";
    const FILE: u32 = 0o100644;
    const DIRECTORY: u32 = 0o040755;
    const LINK: u32 = 0o120777;

    #[derive(Clone, Default)]
    struct Accepts {
        password: bool,
        code: bool,
        key: Option<keys::PublicKey>,
    }

    impl Accepts {
        fn password() -> Self {
            Self {
                password: true,
                ..Self::default()
            }
        }

        fn reject(&self) -> server::Auth {
            let mut methods = Vec::new();
            if self.key.is_some() {
                methods.push(MethodKind::PublicKey);
            }
            if self.password {
                methods.push(MethodKind::Password);
            }
            if self.code {
                methods.push(MethodKind::KeyboardInteractive);
            }
            server::Auth::Reject {
                proceed_with_methods: Some(MethodSet::from(methods.as_slice())),
                partial_success: false,
            }
        }
    }

    struct Ssh {
        accepts: Accepts,
        channel: Option<Channel<server::Msg>>,
    }

    impl server::Handler for Ssh {
        type Error = anyhow::Error;

        async fn auth_none(&mut self, _user: &str) -> Result<server::Auth> {
            Ok(self.accepts.reject())
        }

        async fn auth_password(&mut self, _user: &str, password: &str) -> Result<server::Auth> {
            Ok(if self.accepts.password && password == PASSWORD {
                server::Auth::Accept
            } else {
                self.accepts.reject()
            })
        }

        async fn auth_publickey(
            &mut self,
            _user: &str,
            key: server::VerifiedPublicKey<'_>,
        ) -> Result<server::Auth> {
            let known = self.accepts.key.as_ref();
            Ok(
                if known.is_some_and(|known| known.key_data() == key.public_key.key_data()) {
                    server::Auth::Accept
                } else {
                    self.accepts.reject()
                },
            )
        }

        async fn auth_keyboard_interactive<'a>(
            &'a mut self,
            _user: &str,
            _submethods: &str,
            response: Option<server::Response<'a>>,
        ) -> Result<server::Auth> {
            let Some(mut response) = response else {
                return Ok(server::Auth::Partial {
                    name: "Two-step".into(),
                    instructions: "Enter the code".into(),
                    prompts: vec![("Code: ".into(), true)].into(),
                });
            };
            Ok(
                if response
                    .next()
                    .is_some_and(|code| &code[..] == CODE.as_bytes())
                {
                    server::Auth::Accept
                } else {
                    self.accepts.reject()
                },
            )
        }

        async fn channel_open_session(
            &mut self,
            channel: Channel<server::Msg>,
            reply: server::ChannelOpenHandle,
            _session: &mut server::Session,
        ) -> Result<()> {
            self.channel = Some(channel);
            reply.accept().await;
            Ok(())
        }

        async fn subsystem_request(
            &mut self,
            id: ChannelId,
            name: &str,
            session: &mut server::Session,
        ) -> Result<()> {
            ensure!(name == "sftp", "expected SFTP");
            session.channel_success(id)?;
            let channel = self.channel.take().context("no channel")?;
            tokio::spawn(async move {
                russh_sftp::server::run(channel.into_stream(), Folder { listed: false }).await;
            });
            Ok(())
        }
    }

    /// One folder, `/data`, with files, a subfolder and symbolic links.
    struct Folder {
        listed: bool,
    }

    fn attributes(permissions: u32) -> FileAttributes {
        FileAttributes {
            size: Some(100),
            mtime: Some(1),
            permissions: Some(permissions),
            ..Default::default()
        }
    }

    fn done(id: u32) -> Status {
        Status {
            id,
            status_code: StatusCode::Ok,
            error_message: String::new(),
            language_tag: String::new(),
        }
    }

    impl russh_sftp::server::Handler for Folder {
        type Error = StatusCode;

        fn unimplemented(&self) -> StatusCode {
            StatusCode::OpUnsupported
        }

        async fn realpath(&mut self, id: u32, _path: String) -> Result<Name, StatusCode> {
            Ok(Name {
                id,
                files: vec![File::dummy("/home/fixture")],
            })
        }

        async fn stat(&mut self, id: u32, path: String) -> Result<Attrs, StatusCode> {
            let permissions = match path.as_str() {
                "/data" | "/data/link-to-folder" => DIRECTORY,
                "/data/beta.txt" | "/data/link-to-file" => FILE,
                _ => return Err(StatusCode::NoSuchFile),
            };
            Ok(Attrs {
                id,
                attrs: attributes(permissions),
            })
        }

        async fn opendir(&mut self, id: u32, path: String) -> Result<Handle, StatusCode> {
            self.listed = false;
            Ok(Handle { id, handle: path })
        }

        async fn readdir(&mut self, id: u32, _handle: String) -> Result<Name, StatusCode> {
            if std::mem::replace(&mut self.listed, true) {
                return Err(StatusCode::Eof);
            }
            let files = [
                (".", DIRECTORY),
                ("..", DIRECTORY),
                ("beta.txt", FILE),
                ("Alpha.pdf", FILE),
                ("zoo", DIRECTORY),
                ("link-to-folder", LINK),
                ("link-to-file", LINK),
                ("broken", LINK),
            ]
            .map(|(name, permissions)| File::new(name, attributes(permissions)));
            Ok(Name {
                id,
                files: files.into(),
            })
        }

        async fn close(&mut self, id: u32, _handle: String) -> Result<Status, StatusCode> {
            Ok(done(id))
        }
    }

    struct Server {
        port: u16,
        key: keys::PublicKey,
        task: tokio::task::JoinHandle<()>,
    }

    impl Drop for Server {
        fn drop(&mut self) {
            self.task.abort();
        }
    }

    fn new_key() -> keys::PrivateKey {
        keys::PrivateKey::random(&mut rand::rng(), keys::Algorithm::Ed25519).unwrap()
    }

    async fn serve(accepts: Accepts) -> Server {
        let key = new_key();
        let public = key.public_key().clone();
        let options = Arc::new(server::Config {
            keys: vec![key],
            auth_rejection_time: Duration::from_millis(1),
            auth_rejection_time_initial: Some(Duration::from_millis(1)),
            ..Default::default()
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let task = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let handler = Ssh {
                    accepts: accepts.clone(),
                    channel: None,
                };
                let options = options.clone();
                tokio::spawn(async move {
                    if let Ok(session) = server::run_stream(options, socket, handler).await {
                        let _ = session.await;
                    }
                });
            }
        });
        Server {
            port,
            key: public,
            task,
        }
    }

    /// One made-up host, with its own trust files and prompts.
    struct Client {
        directory: tempfile::TempDir,
        target: Target,
        broker: Arc<Broker>,
    }

    impl Client {
        /// Trusts the server's key already, unless `configure` says otherwise.
        fn new(server: &Server, configure: impl FnOnce(&mut Config, &Path)) -> Self {
            let directory = tempfile::tempdir().unwrap();
            let alias = format!("{}.invalid", uuid::Uuid::new_v4().simple());
            let known_hosts = directory.path().join("known_hosts");
            trust(&known_hosts, server.port, &server.key);
            let mut config = Config {
                alias: alias.clone(),
                host: "127.0.0.1".into(),
                user: "fixture".into(),
                port: server.port,
                identities: vec![],
                trust_files: vec![known_hosts],
                agent: Some("none".into()),
                identities_only: true,
                password: true,
                interactive: true,
                kex: key_exchanges(None).unwrap(),
            };
            configure(&mut config, directory.path());
            config_cache()
                .lock()
                .unwrap()
                .insert((alias.clone(), None, None), (Instant::now(), config));
            Self {
                directory,
                target: Target::Remote {
                    host: alias,
                    path: "/data".into(),
                    user: None,
                    port: None,
                },
                broker: Arc::new(Broker::new(Arc::new(|| {}))),
            }
        }

        fn app_trust(&self) -> PathBuf {
            self.directory.path().join("app_known_hosts")
        }

        /// Connects, answering each prompt in turn and dismissing any beyond them.
        async fn connect(&self, answers: &[&str]) -> (Result<Session>, Vec<Challenge>) {
            let cancel = CancellationToken::new();
            let connect = Session::connect(
                &self.target,
                "window",
                self.broker.clone(),
                self.app_trust(),
                &cancel,
            );
            tokio::pin!(connect);
            let mut answers = answers.iter();
            let mut asked = Vec::new();
            let deadline = tokio::time::sleep(Duration::from_secs(30));
            tokio::pin!(deadline);
            loop {
                tokio::select! {
                    result = &mut connect => return (result, asked),
                    _ = &mut deadline => panic!("the connection did not finish"),
                    _ = tokio::time::sleep(Duration::from_millis(5)) => {
                        if let Some(challenge) = self.broker.list().pop() {
                            let answer = answers.next().map(|answer| vec![(*answer).to_owned()]);
                            self.broker.respond(&challenge.id, answer).unwrap();
                            asked.push(challenge);
                        }
                    }
                }
            }
        }
    }

    fn trust(path: &Path, port: u16, key: &keys::PublicKey) {
        let line = format!("[127.0.0.1]:{port} {}\n", key.to_openssh().unwrap());
        std::fs::write(path, line).unwrap();
    }

    fn write_key(path: &Path, key: &keys::PrivateKey) {
        let text = key.to_openssh(keys::ssh_key::LineEnding::LF).unwrap();
        std::fs::write(path, text.as_bytes()).unwrap();
    }

    fn kinds(asked: &[Challenge]) -> Vec<&str> {
        asked
            .iter()
            .map(|challenge| challenge.kind.as_str())
            .collect()
    }

    fn refusal(result: Result<Session>) -> String {
        match result {
            Ok(_) => panic!("the connection should have been refused"),
            Err(error) => format!("{error:#}"),
        }
    }

    #[tokio::test]
    async fn a_wrong_password_is_asked_for_again() {
        let server = serve(Accepts::password()).await;
        let client = Client::new(&server, |_, _| {});
        let (result, asked) = client.connect(&["wrong", PASSWORD]).await;
        result.unwrap().close().await;
        assert_eq!(kinds(&asked), ["password", "password"]);
        assert!(!asked[0].detail.contains("rejected"));
        assert!(asked[1].detail.contains("Previous password rejected"));
    }

    #[tokio::test]
    async fn gives_up_after_three_wrong_passwords() {
        let server = serve(Accepts::password()).await;
        let client = Client::new(&server, |_, _| {});
        let (result, asked) = client.connect(&["one", "two", "three", "four"]).await;
        assert!(refusal(result).contains("Authentication failed"));
        assert_eq!(asked.len(), 3);
    }

    #[tokio::test]
    async fn a_dismissed_prompt_cancels_the_connection() {
        let server = serve(Accepts::password()).await;
        let client = Client::new(&server, |_, _| {});
        let (result, asked) = client.connect(&[]).await;
        assert!(refusal(result).contains("cancelled"));
        assert_eq!(asked.len(), 1);
        assert!(client.broker.list().is_empty());
    }

    #[tokio::test]
    async fn answers_a_one_time_code_prompt() {
        let server = serve(Accepts {
            code: true,
            ..Accepts::default()
        })
        .await;
        let client = Client::new(&server, |_, _| {});
        let (result, asked) = client.connect(&[CODE]).await;
        result.unwrap().close().await;
        assert_eq!(kinds(&asked), ["interactive"]);
        assert_eq!(asked[0].detail, "Enter the code");
        assert_eq!(asked[0].prompts[0].label, "Code: ");
        assert!(asked[0].prompts[0].echo);
    }

    #[tokio::test]
    async fn signs_in_with_a_key_file() {
        let key = new_key();
        let server = serve(Accepts {
            key: Some(key.public_key().clone()),
            ..Accepts::default()
        })
        .await;
        let client = Client::new(&server, |config, directory| {
            write_key(&directory.join("id"), &key);
            config.identities = vec![directory.join("missing"), directory.join("id")];
        });
        let (result, asked) = client.connect(&[]).await;
        result.unwrap().close().await;
        assert!(asked.is_empty());
    }

    #[tokio::test]
    async fn asks_for_the_passphrase_of_a_locked_key() {
        let key = new_key();
        let server = serve(Accepts {
            key: Some(key.public_key().clone()),
            ..Accepts::default()
        })
        .await;
        let locked = key.encrypt(&mut rand::rng(), "hunter2").unwrap();
        let client = Client::new(&server, |config, directory| {
            write_key(&directory.join("id"), &locked);
            config.identities = vec![directory.join("id")];
        });
        let (result, asked) = client.connect(&["hunter2"]).await;
        result.unwrap().close().await;
        assert_eq!(kinds(&asked), ["passphrase"]);

        let (result, _) = client.connect(&["wrong"]).await;
        assert!(refusal(result).contains("passphrase was rejected"));
    }

    #[tokio::test]
    async fn an_unknown_host_key_is_trusted_once_or_saved() {
        let server = serve(Accepts::password()).await;
        let client = Client::new(&server, |config, directory| {
            config.trust_files = vec![directory.join("empty")];
        });

        let (result, asked) = client.connect(&["no"]).await;
        assert!(refusal(result).contains("not trusted"));
        assert_eq!(kinds(&asked), ["trust"]);
        assert!(asked[0].detail.contains("SHA256:"));

        let (result, _) = client.connect(&["once", PASSWORD]).await;
        result.unwrap().close().await;
        assert!(!client.app_trust().exists());

        let (result, asked) = client.connect(&["save", PASSWORD]).await;
        result.unwrap().close().await;
        assert_eq!(kinds(&asked), ["trust", "password"]);

        let (result, asked) = client.connect(&[PASSWORD]).await;
        result.unwrap().close().await;
        assert_eq!(kinds(&asked), ["password"]);
    }

    #[tokio::test]
    async fn a_changed_host_key_is_blocked_without_asking() {
        let server = serve(Accepts::password()).await;
        let client = Client::new(&server, |config, _| {
            trust(&config.trust_files[0], config.port, new_key().public_key());
        });
        let (result, asked) = client.connect(&["save", PASSWORD]).await;
        assert!(refusal(result).contains("HOST KEY CHANGED"));
        assert!(asked.is_empty());
    }

    #[tokio::test]
    async fn a_trust_file_with_patterns_is_not_bypassed() {
        let server = serve(Accepts::password()).await;
        let client = Client::new(&server, |config, _| {
            std::fs::write(&config.trust_files[0], "*.invalid ssh-ed25519 AAAA\n").unwrap();
        });
        let (result, asked) = client.connect(&[PASSWORD]).await;
        assert!(refusal(result).contains("Unsupported known_hosts"));
        assert!(asked.is_empty());
    }

    #[tokio::test]
    async fn lists_folders_first_and_follows_links() {
        let server = serve(Accepts::password()).await;
        let client = Client::new(&server, |_, _| {});
        let session = client.connect(&[PASSWORD]).await.0.unwrap();

        let browser = session.browser("browser".into()).await.unwrap();
        assert_eq!(browser.path, "/home/fixture");

        let entries = session.list("/data").await.unwrap();
        let listed: Vec<_> = entries
            .iter()
            .map(|entry| (entry.path.as_str(), entry.directory))
            .collect();
        assert_eq!(
            listed,
            [
                ("/data/link-to-folder", true),
                ("/data/zoo", true),
                ("/data/Alpha.pdf", false),
                ("/data/beta.txt", false),
                ("/data/broken", false),
                ("/data/link-to-file", false),
            ]
        );

        for (path, limit, reason) in [
            ("notes.pdf", 1000, "absolute remote path"),
            ("/data", 1000, "not a regular file"),
            ("/data/beta.txt", 10, "size limit"),
        ] {
            let error = session.fetch(path, limit).await.unwrap_err();
            assert!(error.to_string().contains(reason), "{path}: {error}");
        }
        assert!(session.list("data").await.is_err());
        session.close().await;
    }
}
