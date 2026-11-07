use anyhow::{Context, Result, bail, ensure};
use russh::keys::PublicKeyOrCertificate;
use russh::{client, keys};
use russh_sftp::client::SftpSession;
use sha2::{Digest, Sha256};
use std::{path::PathBuf, process::Command, sync::Arc, time::Duration};
use tokio::io::AsyncReadExt;

struct Trust {
    host: String,
    port: u16,
    known_hosts: PathBuf,
}

impl client::Handler for Trust {
    type Error = anyhow::Error;

    async fn check_server_key(&mut self, server: &PublicKeyOrCertificate) -> Result<bool> {
        ensure!(
            server.certificate().is_none(),
            "Host certificates are outside this spike"
        );
        let key = server.public_key();
        ensure!(
            keys::check_known_hosts_path(&self.host, self.port, &key, &self.known_hosts)
                .context("Host-key verification failed (possibly changed key)")?,
            "Unknown host key: explicitly trust it using OpenSSH first; this probe never adds trust"
        );
        println!("PASS host key matched known_hosts");
        Ok(true)
    }
}

fn effective_config(alias: &str) -> Result<(String, String, u16)> {
    ensure!(
        !alias.starts_with('-') && !alias.contains(['\n', '\r']),
        "Invalid alias"
    );
    let output = Command::new("ssh").args(["-G", alias]).output()?;
    ensure!(output.status.success(), "ssh -G failed");
    let config = String::from_utf8(output.stdout)?;
    let value = |name: &str| {
        config
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{name} ")))
            .map(str::to_owned)
    };
    for name in ["proxycommand", "proxyjump", "hostkeyalias"] {
        if let Some(v) = value(name) {
            ensure!(v == "none", "Unsupported {name}: {v}");
        }
    }
    Ok((
        value("hostname").context("Missing hostname")?,
        value("user").context("Missing user")?,
        value("port").context("Missing port")?.parse()?,
    ))
}

#[tokio::main]
async fn main() -> Result<()> {
    tokio::time::timeout(Duration::from_secs(90), run())
        .await
        .context("Probe timed out")?
}

async fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    ensure!(
        args.len() >= 2,
        "Usage: sshpdf-verify ALIAS ABSOLUTE_PDF_PATH [--password]"
    );
    let (host, user, mut port) = effective_config(&args[0])?;
    if let Ok(value) = std::env::var("SSHPDF_VERIFY_PORT") {
        port = value.parse()?;
    }
    ensure!(args[1].starts_with('/'), "Remote path must be absolute");
    let known_hosts = std::env::var_os("SSHPDF_VERIFY_KNOWN_HOSTS")
        .map(PathBuf::from)
        .unwrap_or(
            PathBuf::from(std::env::var_os("USERPROFILE").context("No USERPROFILE")?)
                .join(".ssh/known_hosts"),
        );
    let trust = Trust {
        host: host.clone(),
        port,
        known_hosts,
    };
    let config = client::Config {
        inactivity_timeout: Some(Duration::from_secs(30)),
        ..Default::default()
    };
    let mut session = client::connect(Arc::new(config), (host.as_str(), port), trust).await?;

    if args
        .iter()
        .any(|arg| arg == "--password" || arg == "--fixture-password")
    {
        let password = if args.iter().any(|arg| arg == "--fixture-password") {
            ensure!(
                host == "127.0.0.1" && user == "fixture",
                "Fixture password only permitted for loopback fixture user"
            );
            "sshpdf-test-only".to_owned()
        } else {
            rpassword::prompt_password("SSH account password (not saved): ")?
        };
        ensure!(
            session
                .authenticate_password(&user, password)
                .await?
                .success(),
            "Password authentication rejected"
        );
        println!("PASS password authentication");
    } else {
        #[cfg(windows)]
        let mut agent =
            keys::agent::client::AgentClient::connect_named_pipe(r"\\.\pipe\openssh-ssh-agent")
                .await?;
        #[cfg(not(windows))]
        let mut agent = keys::agent::client::AgentClient::connect_env().await?;
        let identity_path = args
            .iter()
            .position(|arg| arg == "--identity")
            .map(|i| args.get(i + 1).context("--identity needs a path"))
            .transpose()?;
        let mut authenticated = false;
        for identity in if identity_path.is_some() {
            Vec::new()
        } else {
            agent.request_identities().await?
        } {
            let keys::agent::AgentIdentity::PublicKey { key, .. } = identity else {
                continue;
            };
            let hash = session.best_supported_rsa_hash().await?.flatten();
            if session
                .authenticate_publickey_with(&user, key, hash, &mut agent)
                .await?
                .success()
            {
                authenticated = true;
                break;
            }
        }
        if authenticated {
            println!("PASS native SSH authentication using Windows agent");
        } else {
            println!("Trying local identity file");
            let path = identity_path.map(PathBuf::from).unwrap_or(
                PathBuf::from(std::env::var_os("USERPROFILE").context("No USERPROFILE")?)
                    .join(".ssh/id_ed25519"),
            );
            let key = match keys::load_secret_key(&path, None) {
                Ok(key) => key,
                Err(keys::Error::KeyIsEncrypted) => {
                    let passphrase = if args.iter().any(|arg| arg == "--fixture-passphrase") {
                        ensure!(
                            host == "127.0.0.1" && user == "fixture",
                            "Fixture passphrase only permitted for loopback fixture user"
                        );
                        "sshpdf-test-only".to_owned()
                    } else {
                        rpassword::prompt_password("Private-key passphrase (not saved): ")?
                    };
                    keys::load_secret_key(&path, Some(&passphrase))?
                }
                Err(error) => return Err(error.into()),
            };
            let hash = session.best_supported_rsa_hash().await?.flatten();
            ensure!(
                session
                    .authenticate_publickey(
                        &user,
                        keys::PrivateKeyWithHashAlg::new(Arc::new(key), hash)
                    )
                    .await?
                    .success(),
                "Identity key rejected"
            );
            println!("PASS native SSH authentication using local Ed25519 key");
        }
    }

    let channel = session.channel_open_session().await?;
    channel.request_subsystem(true, "sftp").await?;
    let sftp = SftpSession::new(channel.into_stream()).await?;
    let parent = args[1]
        .rsplit_once('/')
        .map(|(dir, _)| if dir.is_empty() { "/" } else { dir })
        .unwrap();
    let entries = sftp.read_dir(parent).await?;
    println!("PASS SFTP directory listing: {} entries", entries.count());
    let before = sftp.metadata(&args[1]).await?;
    ensure!(before.is_regular(), "Not a regular file");
    let size = before.size.context("No file size")?;
    ensure!(
        size <= 250 * 1024 * 1024,
        "Exceeds 250 MiB verification limit"
    );
    let file = sftp.open(&args[1]).await?;
    let mut bytes = Vec::new();
    file.take(size + 1).read_to_end(&mut bytes).await?;
    let after = sftp.metadata(&args[1]).await?;
    ensure!(
        bytes.len() as u64 == size && before.size == after.size && before.mtime == after.mtime,
        "File changed during download or incomplete transfer"
    );
    if !bytes.windows(5).take(1024).any(|w| w == b"%PDF-") {
        bail!("No PDF header in first 1024 bytes");
    }
    println!(
        "PASS SFTP stat/download: {} bytes; sha256 {:x}",
        bytes.len(),
        Sha256::digest(&bytes)
    );
    if let Some(path) = std::env::var_os("SSHPDF_VERIFY_OUTPUT") {
        tokio::fs::write(path, &bytes).await?;
        println!("Saved requested local verification snapshot");
    }
    sftp.close().await?;
    session
        .disconnect(
            russh::Disconnect::ByApplication,
            "Verification complete",
            "en",
        )
        .await?;
    Ok(())
}
