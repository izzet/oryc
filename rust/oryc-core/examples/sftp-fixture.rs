//! A read-only SFTP server on loopback for the GUI tests. It serves one folder to
//! the user `fixture`, whose password is test data, and prints its port and key
//! fingerprint.
//!
//! Under the name `ssh` or `wsl` it stands in for that program in the tests of
//! `Session`, and serves the folder without opening a connection.

use anyhow::{Context, Result, ensure};
use russh::{Channel, ChannelId, MethodKind, MethodSet, keys, server};
use russh_sftp::protocol::{
    Attrs, Data, File, FileAttributes, Handle, Name, OpenFlags, Status, StatusCode,
};
use std::{
    collections::HashSet,
    io::{Read, Seek, SeekFrom, Write},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

const PASSWORD: &str = "sshpdf-test-only";

struct Ssh {
    root: PathBuf,
    channel: Option<Channel<server::Msg>>,
}

fn refuse() -> server::Auth {
    server::Auth::Reject {
        proceed_with_methods: Some(MethodSet::from(&[MethodKind::Password][..])),
        partial_success: false,
    }
}

impl server::Handler for Ssh {
    type Error = anyhow::Error;

    async fn auth_none(&mut self, _user: &str) -> Result<server::Auth> {
        Ok(refuse())
    }

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<server::Auth> {
        Ok(if user == "fixture" && password == PASSWORD {
            server::Auth::Accept
        } else {
            refuse()
        })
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
        let folder = Folder {
            root: self.root.clone(),
            listed: HashSet::new(),
        };
        tokio::spawn(russh_sftp::server::run(channel.into_stream(), folder));
        Ok(())
    }
}

/// Handles are the paths themselves, so there is nothing to keep open.
struct Folder {
    root: PathBuf,
    listed: HashSet<String>,
}

impl Folder {
    /// The file a client's path names, never one outside the served folder.
    fn local(&self, path: &str) -> Result<PathBuf, StatusCode> {
        let mut file = self.root.clone();
        for part in path.split('/') {
            match part {
                "" | "." => {}
                ".." => return Err(StatusCode::PermissionDenied),
                part if part.contains(['\\', ':']) => return Err(StatusCode::PermissionDenied),
                part => file.push(part),
            }
        }
        Ok(file)
    }

    fn attributes(&self, path: &str) -> Result<FileAttributes, StatusCode> {
        let metadata = std::fs::metadata(self.local(path)?).map_err(|_| StatusCode::NoSuchFile)?;
        Ok(FileAttributes::from(&metadata))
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

    async fn realpath(&mut self, id: u32, path: String) -> Result<Name, StatusCode> {
        // Clients rely on the server to collapse `..`, as OpenSSH does.
        let mut parts = Vec::new();
        for part in path.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    parts.pop();
                }
                part => parts.push(part),
            }
        }
        Ok(Name {
            id,
            files: vec![File::dummy(format!("/{}", parts.join("/")))],
        })
    }

    async fn stat(&mut self, id: u32, path: String) -> Result<Attrs, StatusCode> {
        let attrs = self.attributes(&path)?;
        Ok(Attrs { id, attrs })
    }

    async fn lstat(&mut self, id: u32, path: String) -> Result<Attrs, StatusCode> {
        self.stat(id, path).await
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
        self.attributes(&filename)?;
        Ok(Handle {
            id,
            handle: filename,
        })
    }

    async fn read(
        &mut self,
        id: u32,
        handle: String,
        offset: u64,
        len: u32,
    ) -> Result<Data, StatusCode> {
        let mut file =
            std::fs::File::open(self.local(&handle)?).map_err(|_| StatusCode::NoSuchFile)?;
        file.seek(SeekFrom::Start(offset))
            .map_err(|_| StatusCode::Failure)?;
        let mut data = Vec::new();
        file.take(u64::from(len))
            .read_to_end(&mut data)
            .map_err(|_| StatusCode::Failure)?;
        if data.is_empty() {
            return Err(StatusCode::Eof);
        }
        Ok(Data { id, data })
    }

    async fn opendir(&mut self, id: u32, path: String) -> Result<Handle, StatusCode> {
        if !self.local(&path)?.is_dir() {
            return Err(StatusCode::NoSuchFile);
        }
        self.listed.remove(&path);
        Ok(Handle { id, handle: path })
    }

    async fn readdir(&mut self, id: u32, handle: String) -> Result<Name, StatusCode> {
        if !self.listed.insert(handle.clone()) {
            return Err(StatusCode::Eof);
        }
        let entries =
            std::fs::read_dir(self.local(&handle)?).map_err(|_| StatusCode::NoSuchFile)?;
        let files = entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let attributes = FileAttributes::from(&entry.metadata().ok()?);
                Some(File::new(entry.file_name().to_string_lossy(), attributes))
            })
            .collect();
        Ok(Name { id, files })
    }

    async fn close(&mut self, id: u32, _handle: String) -> Result<Status, StatusCode> {
        Ok(done(id))
    }
}

fn fail(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(255)
}

/// `ssh -G host` prints `host.config`, and `ssh ... host -s sftp` serves `files`.
/// The host's name decides how that goes.
async fn system_ssh(args: &[String]) -> Result<()> {
    let directory = PathBuf::from(std::env::var_os("FAKE_SSH_DIR").context("No FAKE_SSH_DIR")?);
    let last = args.last().context("Expected a host")?;
    if last != "sftp" {
        // Inside WSL, a shell script runs `ssh -G` for the host it is given.
        record(&directory, last, args)?;
        match std::fs::read_to_string(directory.join(format!("{last}.config"))) {
            Ok(settings) => print!("{settings}"),
            Err(_) => fail(&format!("fixture: no settings for {last}")),
        }
        return Ok(());
    }
    let host = &args[args.len().saturating_sub(3)];
    record(&directory, host, args)?;
    if host.starts_with("locked") {
        fail("fixture: Permission denied (publickey,password).");
    }
    if host.starts_with("down") {
        fail("ssh: connect to host down.invalid port 22: Connection refused");
    }
    if !host.starts_with("silent") {
        let folder = Folder {
            root: directory.join("files"),
            listed: HashSet::new(),
        };
        let stream = tokio::io::join(tokio::io::stdin(), tokio::io::stdout());
        russh_sftp::server::run(stream, folder).await;
    }
    // Oryc ends this process; the limit is for a test run that dies.
    for _ in 0..3600 {
        if directory.join(format!("{host}.drop")).exists() {
            fail("Connection reset by peer");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Ok(())
}

fn record(directory: &std::path::Path, host: &str, args: &[String]) -> Result<()> {
    let mut calls = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(directory.join(format!("{host}.calls")))?;
    writeln!(calls, "{}", args.join(" "))?;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let program = std::env::current_exe()?;
    if program
        .file_stem()
        .is_some_and(|name| name == "ssh" || name == "wsl")
    {
        let args: Vec<String> = std::env::args().skip(1).collect();
        return system_ssh(&args).await;
    }
    let root = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .context("Expected a folder to serve")?,
    );
    let key = keys::PrivateKey::random(&mut rand::rng(), keys::Algorithm::Ed25519)?;
    let fingerprint = key.public_key().fingerprint(keys::HashAlg::Sha256);
    let options = Arc::new(server::Config {
        keys: vec![key],
        auth_rejection_time: Duration::from_millis(1),
        auth_rejection_time_initial: Some(Duration::from_millis(1)),
        ..Default::default()
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    println!("{} {fingerprint}", listener.local_addr()?.port());

    let accept = async {
        while let Ok((socket, _)) = listener.accept().await {
            let handler = Ssh {
                root: root.clone(),
                channel: None,
            };
            let options = options.clone();
            tokio::spawn(async move {
                if let Ok(session) = server::run_stream(options, socket, handler).await {
                    let _ = session.await;
                }
            });
        }
    };
    // The test runner ends it; the limit is for a run that dies.
    let _ = tokio::time::timeout(Duration::from_secs(900), accept).await;
    Ok(())
}
