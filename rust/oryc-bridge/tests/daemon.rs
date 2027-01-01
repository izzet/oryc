//! Runs the real daemon against stand-in `ssh`, `herdr` and `oryc` programs, with
//! its own data folder and hostnames that can never resolve.

use oryc_core::bridge::{
    self, BridgeConfig, BridgeRequest, BridgeResponse, ControlCommand, ControlResponse,
    DaemonEndpoint, DaemonStatus, HostStatus,
};
use oryc_core::programs::IF_NEEDED;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const PATIENCE: Duration = Duration::from_secs(30);
const NO_HOSTS: &str = r#"{"hosts":[],"include_herdr_machines":false}"#;
/// How a host is reached through the system's own `ssh`, as `hosts.json` says it.
const SYSTEM_SSH: &str = if cfg!(windows) {
    r#"{"wsl":{"distro":"Fixture"}}"#
} else {
    r#""open_ssh""#
};
const SYSTEM_SSH_LABEL: &str = if cfg!(windows) {
    "wsl:Fixture"
} else {
    "openssh"
};

fn wait_for<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + PATIENCE;
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(50));
    }
}

fn executable(name: &str) -> String {
    format!("{name}{}", env::consts::EXE_SUFFIX)
}

/// Cargo builds examples into the profile folder, somewhere above the test itself.
fn stand_in() -> PathBuf {
    let test = env::current_exe().unwrap();
    test.ancestors()
        .map(|folder| folder.join("examples").join(executable("fake-ssh")))
        .find(|path| path.is_file())
        .expect("the fake-ssh example was not built")
}

fn daemon_command(data: &Path, herdr_machines: &str) -> Command {
    let programs = data.join("programs");
    let path = env::var_os("PATH").unwrap_or_default();
    let path =
        env::join_paths(std::iter::once(programs.clone()).chain(env::split_paths(&path))).unwrap();
    // Windows prefers System32 to PATH, and the program's own folder to both. The
    // daemon has to run beside the stand-in `wsl` to find it before the real one.
    let daemon = if cfg!(windows) {
        let copy = programs.join("oryc-bridge.exe");
        if !copy.exists() {
            fs::create_dir_all(&programs).unwrap();
            fs::copy(env!("CARGO_BIN_EXE_oryc-bridge"), &copy).unwrap();
        }
        copy
    } else {
        env!("CARGO_BIN_EXE_oryc-bridge").into()
    };
    let mut command = Command::new(daemon);
    command
        .env("ORYC_TEST_DATA_DIR", data)
        .env("HOME", data)
        .env("ORYC_CLI_PATH", programs.join(executable("oryc")))
        .env("HERDR_BIN_PATH", programs.join(executable("herdr")))
        .env("FAKE_SSH_DIR", data.join("sent"))
        .env("FAKE_HERDR_MACHINES", herdr_machines)
        .env("PATH", path)
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    command
}

struct Bridge {
    data: tempfile::TempDir,
    daemon: Child,
    endpoint: DaemonEndpoint,
}

impl Bridge {
    fn start(hosts: &str, herdr_machines: &str) -> Self {
        Self::start_with(hosts, herdr_machines, &[])
    }

    fn start_with(hosts: &str, herdr_machines: &str, args: &[&str]) -> Self {
        let data = tempfile::tempdir().unwrap();
        for directory in ["home", "programs", "sent"] {
            fs::create_dir_all(data.path().join(directory)).unwrap();
        }
        for program in ["ssh", "wsl", "herdr", "oryc"] {
            let copy = data.path().join("programs").join(executable(program));
            fs::copy(stand_in(), copy).unwrap();
        }
        fs::write(data.path().join("home/hosts.json"), hosts).unwrap();
        let mut daemon = daemon_command(data.path(), herdr_machines)
            .args(args)
            .spawn()
            .unwrap();
        let directory = bridge::directory(&data.path().join("runtime"));
        let endpoint = wait_for("the daemon to start", || {
            assert!(daemon.try_wait().unwrap().is_none(), "the daemon exited");
            bridge::load_endpoint(&directory).ok().flatten()
        });
        Self {
            data,
            daemon,
            endpoint,
        }
    }

    fn control(&self, command: ControlCommand) -> ControlResponse {
        bridge::send_control(&self.endpoint, command).unwrap()
    }

    fn status(&self) -> DaemonStatus {
        self.control(ControlCommand::Status).status.unwrap()
    }

    fn host(&self, alias: &str, state: &str) -> HostStatus {
        wait_for(&format!("{alias} to be {state}"), || {
            self.status()
                .hosts
                .into_iter()
                .find(|host| host.alias == alias && host.state == state)
        })
    }

    fn sent(&self, file: &str) -> String {
        fs::read_to_string(self.data.path().join("sent").join(file)).unwrap()
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        // Asking it to stop lets it end its tunnels and write coverage data.
        let _ = bridge::send_control(&self.endpoint, ControlCommand::Stop);
        let deadline = Instant::now() + PATIENCE;
        while Instant::now() < deadline {
            if !matches!(self.daemon.try_wait(), Ok(None)) {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

/// What a shared connection leaves behind when it ends without cleaning up.
fn leave_stale_socket(sent: &Path) {
    let path = sent.join("stale.sock");
    #[cfg(unix)]
    drop(std::os::unix::net::UnixListener::bind(path).unwrap());
    #[cfg(windows)]
    fs::write(path, "").unwrap();
}

/// The contents of `hosts.json` when these hosts use the system's own `ssh`.
fn through_system_ssh(hosts: &[&str]) -> String {
    let hosts: Vec<String> = hosts
        .iter()
        .map(|host| format!(r#"{{"host":"{host}","transport":{SYSTEM_SSH}}}"#))
        .collect();
    format!(
        r#"{{"hosts":[{}],"include_herdr_machines":false}}"#,
        hosts.join(",")
    )
}

/// Sends what the remote client would, to the daemon's end of the tunnel.
fn ask(config: &BridgeConfig, token: &str, args: &[&str]) -> BridgeResponse {
    let request = BridgeRequest {
        token: token.to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        cwd: Some("/work".into()),
    };
    bridge::send_request(config, &request).unwrap()
}

#[test]
fn connects_a_host_and_relays_its_commands() {
    let bridge = Bridge::start(
        r#"{"hosts":["ok.invalid"],"include_herdr_machines":false}"#,
        "[]",
    );
    let host = bridge.host("ok.invalid", "connected");
    assert_eq!(host.source, "oryc");
    assert_eq!(host.transport, "ssh");
    assert_eq!(host.remote_port, Some(40123));

    let installed: BridgeConfig =
        serde_json::from_str(&bridge.sent("ok.invalid.bridge.json")).unwrap();
    assert_eq!(installed.addr, "127.0.0.1:40123");
    let client = bridge.sent("ok.invalid.client");
    assert!(client.contains("loopback JSON bridge"));

    let config = BridgeConfig {
        addr: format!("127.0.0.1:{}", host.local_port.unwrap()),
        token: installed.token,
    };
    let opened = ask(&config, &config.token, &["open", "chart.png"]);
    assert!(opened.ok, "{}", opened.stderr);
    assert_eq!(
        opened.stdout.lines().collect::<Vec<_>>(),
        ["open", "--remote", "ok.invalid", "/work/chart.png"]
    );

    let failed = ask(&config, &config.token, &["open", "missing.png"]);
    assert_eq!((failed.ok, failed.exit_code), (false, 3));
    assert!(failed.stderr.contains("no such file"), "{}", failed.stderr);

    let elsewhere = ["open", "--remote", "other.invalid", "/work/chart.png"];
    let refused = ask(&config, &config.token, &elsewhere);
    assert!(!refused.ok);
    assert!(
        refused.stderr.contains("can only target host"),
        "{}",
        refused.stderr
    );

    let stranger = ask(&config, "not-the-token", &["list"]);
    assert!(!stranger.ok);
    assert!(
        stranger.stderr.contains("Unauthorized"),
        "{}",
        stranger.stderr
    );

    // The client the daemon installs has to speak the daemon's protocol.
    let script = bridge.data.path().join("oryc-client.py");
    fs::write(&script, client).unwrap();
    let python = if cfg!(windows) { "python" } else { "python3" };
    let output = Command::new(python)
        .arg(&script)
        .args(["open", "/work/chart.png"])
        .env_remove("ORYC_BRIDGE_CONFIG")
        .env("ORYC_BRIDGE_ADDR", &config.addr)
        .env("ORYC_BRIDGE_TOKEN", &config.token)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let printed = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        printed.lines().collect::<Vec<_>>(),
        ["open", "--remote", "ok.invalid", "/work/chart.png"]
    );
}

#[test]
fn says_why_a_host_is_not_connected() {
    let bridge = Bridge::start(
        r#"{"hosts":["denied.invalid","changed.invalid","dropped.invalid","readonly.invalid"],
            "include_herdr_machines":false}"#,
        "[]",
    );
    let denied = bridge.host("denied.invalid", "auth_needed");
    assert!(
        denied.detail.contains("Permission denied"),
        "{}",
        denied.detail
    );
    bridge.host("changed.invalid", "host_key_failed");
    bridge.host("dropped.invalid", "reconnecting");
    let readonly = bridge.host("readonly.invalid", "reconnecting");
    assert!(
        readonly
            .detail
            .contains("Could not write remote bridge.json"),
        "{}",
        readonly.detail
    );
    assert_eq!(readonly.remote_port, None);
}

#[test]
fn shares_a_connection_of_the_systems_ssh() {
    let hosts = through_system_ssh(&["ok.invalid", "denied.invalid", "readonly.invalid"]);
    let mut bridge = Bridge::start(&hosts, "[]");
    let host = bridge.host("ok.invalid", "connected");
    assert_eq!(host.transport, SYSTEM_SSH_LABEL);
    assert_eq!(host.remote_port, Some(40123));
    let installed: BridgeConfig =
        serde_json::from_str(&bridge.sent("ok.invalid.bridge.json")).unwrap();
    assert_eq!(installed.addr, "127.0.0.1:40123");
    let config = BridgeConfig {
        addr: format!("127.0.0.1:{}", host.local_port.unwrap()),
        token: installed.token,
    };
    assert!(ask(&config, &config.token, &["list"]).ok);

    let denied = bridge.host("denied.invalid", "auth_needed");
    assert!(
        denied.detail.contains("Permission denied"),
        "{}",
        denied.detail
    );
    let readonly = bridge.host("readonly.invalid", "reconnecting");
    assert!(
        readonly.detail.contains("Read-only file system"),
        "{}",
        readonly.detail
    );
    // It takes back the port it had opened on that host.
    assert_eq!(bridge.sent("readonly.invalid.cancelled"), "");

    fs::remove_file(bridge.data.path().join("sent/ok.invalid.master")).unwrap();
    let closed = bridge.host("ok.invalid", "reconnecting");
    assert_eq!(closed.detail, "SSH ControlMaster session closed");
    assert!(bridge.control(ControlCommand::Reload).ok);
    bridge.host("ok.invalid", "connected");

    assert!(bridge.control(ControlCommand::Stop).ok);
    wait_for("the daemon to exit", || bridge.daemon.try_wait().unwrap());
    assert_eq!(bridge.sent("ok.invalid.cancelled"), "");
}

#[test]
fn clears_what_an_ended_shared_connection_left() {
    let bridge = Bridge::start(NO_HOSTS, "[]");
    let sent = bridge.data.path().join("sent");
    leave_stale_socket(&sent);
    fs::write(
        bridge.data.path().join("home/hosts.json"),
        through_system_ssh(&["stale.invalid"]),
    )
    .unwrap();
    assert!(bridge.control(ControlCommand::Reload).ok);
    bridge.host("stale.invalid", "connected");
    assert!(!sent.join("stale.sock").exists());
}

#[test]
fn reload_follows_the_hosts_file() {
    let bridge = Bridge::start(NO_HOSTS, "[]");
    assert_eq!(bridge.status().hosts, []);

    let hosts = bridge.data.path().join("home/hosts.json");
    fs::write(
        &hosts,
        r#"{"hosts":["later.invalid"],"include_herdr_machines":false}"#,
    )
    .unwrap();
    assert!(bridge.control(ControlCommand::Reload).ok);
    bridge.host("later.invalid", "connected");

    fs::write(&hosts, NO_HOSTS).unwrap();
    let after = bridge.control(ControlCommand::Reload).status.unwrap();
    assert_eq!(after.hosts, []);
}

#[test]
fn follows_enabled_herdr_machines() {
    let bridge = Bridge::start(
        r#"{"hosts":[],"include_herdr_machines":true}"#,
        r#"[{"target":"herdr.invalid","enabled":true},{"target":"off.invalid","enabled":false}]"#,
    );
    assert_eq!(bridge.host("herdr.invalid", "connected").source, "herdr");
    let status = bridge.status();
    assert!(status.include_herdr_machines);
    assert_eq!(status.hosts.len(), 1);
}

#[test]
fn runs_once_answers_only_its_owner_and_stops_when_asked() {
    let mut bridge = Bridge::start(NO_HOSTS, "[]");
    let second = daemon_command(bridge.data.path(), "[]").status().unwrap();
    assert!(second.success(), "a second daemon should leave quietly");
    assert_eq!(bridge.status().pid, bridge.daemon.id());

    let stranger = DaemonEndpoint {
        token: "not-the-token".into(),
        ..bridge.endpoint.clone()
    };
    let refused = bridge::send_control(&stranger, ControlCommand::Stop).unwrap();
    assert!(!refused.ok);
    assert!(refused.error.contains("Unauthorized"), "{}", refused.error);

    assert!(bridge.control(ControlCommand::Stop).ok);
    wait_for("the daemon to exit", || bridge.daemon.try_wait().unwrap());
    let directory = bridge::directory(&bridge.data.path().join("runtime"));
    assert_eq!(bridge::load_endpoint(&directory).unwrap(), None);
}

#[test]
fn starts_while_the_previous_one_is_still_closing() {
    let mut bridge = Bridge::start(
        r#"{"hosts":["slow.invalid"],"include_herdr_machines":false}"#,
        "[]",
    );
    let directory = bridge::directory(&bridge.data.path().join("runtime"));
    let installing = bridge.data.path().join("sent/slow.invalid.client");
    wait_for("the slow host", || installing.exists().then_some(()));
    fs::write(bridge.data.path().join("home/hosts.json"), NO_HOSTS).unwrap();

    assert!(bridge.control(ControlCommand::Stop).ok);
    wait_for("the daemon to start closing", || {
        bridge::load_endpoint(&directory)
            .unwrap()
            .is_none()
            .then_some(())
    });
    assert!(bridge::is_running(&directory).unwrap());

    let next = daemon_command(bridge.data.path(), "[]").spawn().unwrap();
    let mut previous = std::mem::replace(&mut bridge.daemon, next);
    bridge.endpoint = wait_for("the next daemon to start", || {
        bridge::load_endpoint(&directory).unwrap()
    });
    assert_eq!(bridge.status().pid, bridge.daemon.id());
    wait_for("the daemon to exit", || previous.try_wait().unwrap());
}

#[test]
fn leaves_at_once_when_not_needed() {
    let data = tempfile::tempdir().unwrap();
    fs::create_dir_all(data.path().join("home")).unwrap();
    fs::write(data.path().join("home/hosts.json"), NO_HOSTS).unwrap();
    let status = daemon_command(data.path(), "[]")
        .arg(IF_NEEDED)
        .status()
        .unwrap();
    assert!(status.success());
    let directory = bridge::directory(&data.path().join("runtime"));
    assert_eq!(bridge::load_endpoint(&directory).unwrap(), None);
}

#[test]
fn stays_when_a_host_needs_it() {
    let bridge = Bridge::start_with(
        r#"{"hosts":["needed.invalid"],"include_herdr_machines":false}"#,
        "[]",
        &[IF_NEEDED],
    );
    bridge.host("needed.invalid", "connected");
}
