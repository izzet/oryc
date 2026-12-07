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
