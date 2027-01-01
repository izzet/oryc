//! Connects through the system's own `ssh`, which Oryc runs inside WSL on Windows.
//! A stand-in answers for both, so no test reaches a real host or distribution.

use oryc_core::{
    Target,
    auth::Broker,
    bridge::{self, HostTransport},
    ssh::{self, Session},
};
use std::{
    env, fs,
    path::PathBuf,
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

const PATIENCE: Duration = Duration::from_secs(30);

fn executable(name: &str) -> String {
    format!("{name}{}", env::consts::EXE_SUFFIX)
}

fn target(host: &str, user: Option<&str>, port: Option<u16>) -> Target {
    Target::Remote {
        host: host.into(),
        path: "/chart.png".into(),
        user: user.map(Into::into),
        port,
    }
}

/// The folders and programs of one test.
struct Sandbox {
    data: PathBuf,
}

impl Sandbox {
    /// Runs the test again in a process that sees only its own folders and the
    /// stand-in programs. Returns the sandbox there, and nothing out here.
    fn enter(test: &str) -> Option<Self> {
        if env::var_os("FAKE_SSH_DIR").is_some() {
            let data = env::var_os("ORYC_TEST_DATA_DIR").unwrap().into();
            return Some(Self { data });
        }
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path();
        for folder in ["home", "programs", "ssh/files/plots", "user/.ssh"] {
            fs::create_dir_all(data.join(folder)).unwrap();
        }
        fs::write(data.join("ssh/files/chart.png"), b"a chart").unwrap();

        let this = env::current_exe().unwrap();
        // Cargo builds examples into the profile folder, somewhere above the test.
        let stand_in = this
            .ancestors()
            .map(|folder| folder.join("examples").join(executable("sftp-fixture")))
            .find(|path| path.is_file())
            .expect("the sftp-fixture example was not built");
        let programs = data.join("programs");
        for program in ["ssh", "wsl"] {
            fs::copy(&stand_in, programs.join(executable(program))).unwrap();
        }
        // Windows prefers System32 to PATH, and the program's own folder to both. The
        // test has to run beside the stand-in `wsl` to find it before the real one.
        let this = if cfg!(windows) {
            let copy = programs.join("system-ssh.exe");
            fs::copy(this, &copy).unwrap();
            copy
        } else {
            this
        };
        let path = env::var_os("PATH").unwrap_or_default();
        let path = env::join_paths(std::iter::once(programs).chain(env::split_paths(&path)));
        let output = Command::new(this)
            .args([test, "--exact", "--nocapture"])
            .env("ORYC_TEST_DATA_DIR", data)
            .env("FAKE_SSH_DIR", data.join("ssh"))
            .env("HOME", data.join("user"))
            .env("USERPROFILE", data.join("user"))
            .env("PATH", path.unwrap())
            .output()
            .unwrap();
        let printed = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && printed.contains("1 passed"),
            "{printed}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        None
    }

    /// What `ssh -G` prints for a host.
    fn settings(&self, host: &str, settings: &str) {
        fs::write(self.data.join(format!("ssh/{host}.config")), settings).unwrap();
    }

    /// Makes Oryc use the system's own `ssh` for a host.
    fn use_system_ssh(&self, host: &str) {
        let transport = if cfg!(windows) {
            HostTransport::Wsl {
                distro: Some("Fixture".into()),
            }
        } else {
            HostTransport::OpenSsh
        };
        bridge::update_hosts(&self.data.join("home"), |config| {
            config.upsert_host(host.into(), transport);
            Ok(())
        })
        .unwrap();
    }

    /// The arguments of each call for a host, one call per line.
    fn calls(&self, host: &str) -> Vec<String> {
        fs::read_to_string(self.data.join(format!("ssh/{host}.calls")))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    async fn connect(
        &self,
        target: &Target,
        cancel: &CancellationToken,
    ) -> anyhow::Result<Session> {
        let broker = Arc::new(Broker::new(Arc::new(|| {})));
        let trust = self.data.join("known_hosts");
        Session::connect(target, "window", broker, trust, cancel).await
    }

    async fn refusal(&self, target: &Target) -> String {
        match self.connect(target, &CancellationToken::new()).await {
            Ok(_) => panic!("the connection should have failed"),
            Err(error) => format!("{error:#}"),
        }
    }
}

#[tokio::test]
async fn reads_files_through_the_systems_ssh() {
    let Some(sandbox) = Sandbox::enter("reads_files_through_the_systems_ssh") else {
        return;
    };
    sandbox.settings("ok.invalid", "");
    sandbox.use_system_ssh("ok.invalid");
    let target = target("ok.invalid", Some("alice"), Some(2222));
    let never = CancellationToken::new();
    let session = sandbox.connect(&target, &never).await.unwrap();

    let call = sandbox.calls("ok.invalid").pop().unwrap();
    assert!(
        call.ends_with("-p 2222 -l alice ok.invalid -s sftp"),
        "{call}"
    );
    // It must never wait for a password that nobody can type.
    assert!(call.contains("BatchMode=yes"), "{call}");
    assert!(call.contains("ControlPath=~/.oryc/"), "{call}");
    assert_eq!(call.starts_with("-d Fixture --exec ssh"), cfg!(windows));

    let listed = session.list("/").await.unwrap();
    let listed: Vec<_> = listed
        .iter()
        .map(|entry| (entry.path.as_str(), entry.directory))
        .collect();
    assert_eq!(listed, [("/plots", true), ("/chart.png", false)]);
    assert_eq!(session.fetch("/chart.png", 100).await.unwrap(), b"a chart");
    let browser = session.browser("window".into()).await.unwrap();
    assert_eq!((&*browser.host, &*browser.path), ("ok.invalid", "/"));

    let missing = session.fetch("/missing.png", 100).await.unwrap_err();
    assert!(!session.needs_reconnect(&missing), "{missing:#}");
    fs::write(sandbox.data.join("ssh/ok.invalid.drop"), "").unwrap();
    let deadline = Instant::now() + PATIENCE;
    let lost = loop {
        if let Err(error) = session.fetch("/chart.png", 100).await {
            break error;
        }
        assert!(Instant::now() < deadline, "the connection stayed open");
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert!(session.needs_reconnect(&lost), "{lost:#}");

    fs::remove_file(sandbox.data.join("ssh/ok.invalid.drop")).unwrap();
    let session = sandbox.connect(&target, &never).await.unwrap();
    assert_eq!(session.fetch("/chart.png", 100).await.unwrap(), b"a chart");
    session.close().await;
    assert!(session.fetch("/chart.png", 100).await.is_err());
}

#[tokio::test]
async fn keeps_the_hosts_own_connection_sharing() {
    let Some(sandbox) = Sandbox::enter("keeps_the_hosts_own_connection_sharing") else {
        return;
    };
    sandbox.settings(
        "ok.invalid",
        "controlmaster auto\ncontrolpath /tmp/shared-%C\ncontrolpersist 600\n",
    );
    sandbox.use_system_ssh("ok.invalid");
    let target = target("ok.invalid", None, None);
    let session = sandbox.connect(&target, &CancellationToken::new()).await;
    session.unwrap().close().await;
    let call = sandbox.calls("ok.invalid").pop().unwrap();
    assert!(call.ends_with("ok.invalid -s sftp"), "{call}");
    for option in ["ControlMaster", "ControlPath", "ControlPersist"] {
        assert!(!call.contains(option), "{call}");
    }
}

#[tokio::test]
async fn says_why_the_systems_ssh_did_not_connect() {
    let Some(sandbox) = Sandbox::enter("says_why_the_systems_ssh_did_not_connect") else {
        return;
    };
    for host in ["locked.invalid", "down.invalid", "silent.invalid"] {
        sandbox.settings(host, "");
        sandbox.use_system_ssh(host);
    }
    sandbox.use_system_ssh("unknown.invalid");
    for (host, reason) in [
        (
            "locked.invalid",
            "Run `oryc bridge reconnect locked.invalid`",
        ),
        ("down.invalid", "port 22: Connection refused"),
        (
            "unknown.invalid",
            "fixture: no settings for unknown.invalid",
        ),
    ] {
        let error = sandbox.refusal(&target(host, None, None)).await;
        assert!(error.contains(reason), "{error}");
    }
    let no_port = target("down.invalid", None, Some(0));
    assert_eq!(
        sandbox.refusal(&no_port).await,
        "Port must be between 1 and 65535"
    );
    let no_user = target("down.invalid", Some(""), None);
    assert_eq!(sandbox.refusal(&no_user).await, "Invalid SSH username");

    let silent = target("silent.invalid", None, None);
    let cancel = CancellationToken::new();
    let user_closes_the_window = async {
        let deadline = Instant::now() + PATIENCE;
        while sandbox.calls("silent.invalid").len() < 2 {
            assert!(Instant::now() < deadline, "it did not start to connect");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        cancel.cancel();
    };
    let (result, ()) = tokio::join!(sandbox.connect(&silent, &cancel), user_closes_the_window);
    assert_eq!(result.err().unwrap().to_string(), "Connection cancelled");
}

#[tokio::test]
async fn follows_the_settings_that_ssh_reports() {
    let Some(sandbox) = Sandbox::enter("follows_the_settings_that_ssh_reports") else {
        return;
    };
    sandbox.settings(
        "devbox",
        "hostname 10.0.0.5\nuser bob\nport 2200\nproxyjump none\n\
         identityfile ~/.ssh/work\nuserknownhostsfile ~/.ssh/known_hosts /etc/hosts.known\n",
    );
    let devbox = target("devbox", None, None);
    for _ in 0..2 {
        let config = ssh::resolve(&devbox).await.unwrap();
        assert_eq!(config.alias, "devbox");
        assert_eq!(
            (&*config.host, &*config.user, config.port),
            ("10.0.0.5", "bob", 2200)
        );
    }
    // The second answer is remembered.
    assert_eq!(sandbox.calls("devbox"), ["-G devbox"]);
    let changed = target("devbox", Some("alice"), Some(22));
    ssh::resolve(&changed).await.unwrap();
    assert_eq!(
        sandbox.calls("devbox").pop().unwrap(),
        "-G -p 22 -l alice devbox"
    );

    for (host, setting, reason) in [
        (
            "jump",
            "proxyjump gateway",
            Some("Unsupported SSH setting proxyjump"),
        ),
        (
            "old",
            "kexalgorithms diffie-hellman-group1-sha1",
            Some("no supported key exchange remains"),
        ),
        // Debian and Ubuntu turn this on for every host.
        (
            "ticket",
            "gssapiauthentication yes",
            (!cfg!(target_os = "linux")).then_some("GSSAPI is not supported"),
        ),
    ] {
        sandbox.settings(host, &format!("hostname 10.0.0.5\nuser bob\n{setting}\n"));
        match (ssh::resolve(&target(host, None, None)).await, reason) {
            (Ok(config), None) => assert_eq!(config.port, 22),
            (Err(error), Some(reason)) => {
                assert!(error.to_string().contains(reason), "{error:#}");
            }
            (result, _) => panic!("{host}: {:?}", result.err()),
        }
    }
    for (target, reason) in [
        (target("unknown", None, None), "Invalid SSH configuration"),
        (target("devbox", None, Some(0)), "Port must be between"),
        (target("devbox", Some("a\nb"), None), "Invalid SSH username"),
    ] {
        let error = ssh::resolve(&target).await.err().unwrap();
        assert!(error.to_string().contains(reason), "{error:#}");
    }
}

#[test]
fn suggests_hosts_from_every_settings_file() {
    let Some(sandbox) = Sandbox::enter("suggests_hosts_from_every_settings_file") else {
        return;
    };
    let user = sandbox.data.join("user");
    fs::create_dir(user.join(".ssh/conf.d")).unwrap();
    fs::write(
        user.join(".ssh/config"),
        "Include conf.d/*\nInclude ~/more\n\
         Host devbox *.example.com !not-this\n  User bob\n# Host old\n",
    )
    .unwrap();
    // A file that includes itself is read once.
    fs::write(
        user.join(".ssh/conf.d/work"),
        "host cluster # the big one\nInclude conf.d/work\n",
    )
    .unwrap();
    fs::write(user.join("more"), "Host laptop\n").unwrap();
    sandbox.use_system_ssh("bridged");
    assert_eq!(ssh::aliases(), ["bridged", "cluster", "devbox", "laptop"]);
}
