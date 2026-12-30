//! Direct connections to an SSH server inside the test: host keys, the ways to
//! sign in, and browsing. The resolved settings go into the cache first, so
//! neither `ssh` nor the user's own files are read.
use crate::Challenge;
use crate::ssh::*;
use russh::{Channel, ChannelId, MethodSet, server};
use russh_sftp::protocol::{Attrs, File, Handle, Name, Status, StatusCode};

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
