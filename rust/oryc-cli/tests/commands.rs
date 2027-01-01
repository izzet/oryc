//! Runs the real `oryc` with its own data folder. A thread plays the open window,
//! and the real bridge runs against a stand-in `ssh`.

use oryc_core::{
    DocumentFormat, DocumentStatus, Target,
    control::{self, Delivery, Inspection, OpenDocument, Window},
};
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const PATIENCE: Duration = Duration::from_secs(30);
/// What makes a host use the system's own `ssh`, and what `oryc` then calls it.
const SYSTEM_SSH: &[&str] = if cfg!(windows) {
    &["--wsl", "Fixture"]
} else {
    &["--openssh"]
};
const SYSTEM_SSH_LABEL: &str = if cfg!(windows) {
    "wsl:Fixture"
} else {
    "openssh"
};

fn executable(name: &str) -> String {
    format!("{name}{}", env::consts::EXE_SUFFIX)
}

/// Finds what Cargo built for the other packages, which `cargo test --workspace` does.
fn built(path: &str) -> PathBuf {
    env::current_exe()
        .unwrap()
        .ancestors()
        .map(|folder| folder.join(executable(path)))
        .find(|path| path.is_file())
        .unwrap_or_else(|| panic!("{path} is not built; run `cargo test --workspace`"))
}

fn remote(path: &str) -> Target {
    Target::Remote {
        host: "devbox".into(),
        path: path.into(),
        user: None,
        port: None,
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

struct Output {
    ok: bool,
    out: String,
    error: String,
}

struct Oryc {
    data: tempfile::TempDir,
    uses_bridge: bool,
}

impl Oryc {
    fn new() -> Self {
        let data = tempfile::tempdir().unwrap();
        for folder in ["home", "programs", "sent"] {
            fs::create_dir(data.path().join(folder)).unwrap();
        }
        Self {
            data,
            uses_bridge: false,
        }
    }

    fn with_bridge() -> Self {
        let mut oryc = Self::new();
        oryc.uses_bridge = true;
        for program in ["ssh", "herdr", "oryc"] {
            let copy = oryc.data.path().join("programs").join(executable(program));
            fs::copy(built("examples/fake-ssh"), copy).unwrap();
        }
        // Windows prefers System32 to PATH, and the program's own folder to both.
        // Both programs have to run beside the stand-in `wsl` to find it first.
        if cfg!(windows) {
            let app = oryc.data.path().join("app");
            fs::create_dir(&app).unwrap();
            for (program, built) in [
                ("wsl", built("examples/fake-ssh")),
                ("oryc", env!("CARGO_BIN_EXE_oryc").into()),
                ("oryc-bridge", built("oryc-bridge")),
            ] {
                fs::copy(built, app.join(executable(program))).unwrap();
            }
        }
        // Otherwise a new bridge also asks Herdr for its machines.
        oryc.prints(&["bridge", "herdr-sync", "off"], "Herdr machine sync: off.");
        oryc
    }

    fn command(&self, args: &[&str]) -> Command {
        let data = self.data.path();
        let programs = data.join("programs");
        let path = env::var_os("PATH").unwrap_or_default();
        let path =
            env::join_paths(std::iter::once(programs.clone()).chain(env::split_paths(&path)))
                .unwrap();
        let oryc = if self.uses_bridge && cfg!(windows) {
            data.join("app/oryc.exe")
        } else {
            env!("CARGO_BIN_EXE_oryc").into()
        };
        let mut command = Command::new(oryc);
        command
            .args(args)
            .current_dir(data)
            .env("ORYC_TEST_DATA_DIR", data)
            .env("HOME", data)
            // On Linux, this also tells `oryc` that it is not on a remote host.
            .env("ORYC_DESKTOP_PATH", data.join("no-desktop-app"))
            .env("ORYC_CLI_PATH", programs.join(executable("oryc")))
            .env("HERDR_BIN_PATH", programs.join(executable("herdr")))
            .env("FAKE_SSH_DIR", data.join("sent"))
            .env("FAKE_HERDR_MACHINES", "[]")
            .env("PATH", path)
            .env_remove("ORYC_BRIDGE_CONFIG")
            .env_remove("ORYC_BRIDGE_ADDR")
            .env_remove("ORYC_BRIDGE_TOKEN")
            .stdin(Stdio::null());
        if self.uses_bridge {
            let bridge = if cfg!(windows) {
                data.join("app/oryc-bridge.exe")
            } else {
                built("oryc-bridge")
            };
            command.env("ORYC_BRIDGE_PATH", bridge);
        }
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        let output = self.command(args).output().unwrap();
        Output {
            ok: output.status.success(),
            out: String::from_utf8(output.stdout).unwrap().trim().to_owned(),
            error: String::from_utf8(output.stderr).unwrap().trim().to_owned(),
        }
    }

    fn succeeds(&self, args: &[&str]) -> String {
        let output = self.run(args);
        assert!(output.ok, "{args:?}: {}", output.error);
        output.out
    }

    fn prints(&self, args: &[&str], expected: &str) {
        assert_eq!(self.succeeds(args), expected, "{args:?}");
    }

    fn fails(&self, args: &[&str], expected: &str) {
        let output = self.run(args);
        assert!(!output.ok, "{args:?} succeeded: {}", output.out);
        assert!(
            output.error.contains(expected),
            "{args:?}: {}",
            output.error
        );
    }

    fn json(&self, args: &[&str]) -> Value {
        serde_json::from_str(&self.succeeds(args)).unwrap()
    }

    /// Waits until `bridge status` mentions every one of `parts`.
    fn bridge_shows(&self, parts: &[&str]) -> String {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let status = self.succeeds(&["bridge", "status"]);
            if parts.iter().all(|part| status.contains(part)) {
                return status;
            }
            assert!(Instant::now() < deadline, "no {parts:?} in {status}");
            thread::sleep(Duration::from_millis(100));
        }
    }

    fn window(&self, id: &str, target: Target) -> OpenWindow {
        OpenWindow::new(&self.data.path().join("runtime"), id, target)
    }
}

impl Drop for Oryc {
    fn drop(&mut self) {
        if self.uses_bridge {
            let _ = self.command(&["bridge", "stop"]).output();
        }
    }
}

/// Stands in for a window of the desktop app and remembers what it was asked.
struct OpenWindow {
    asked: Arc<Mutex<Vec<Value>>>,
    closed: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl OpenWindow {
    fn new(runtime: &std::path::Path, id: &str, target: Target) -> Self {
        let window = Window::register(&control::directory(runtime)).unwrap();
        let document = OpenDocument {
            id: id.into(),
            target: target.clone(),
        };
        window.publish(document, "document").unwrap();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let closed = Arc::new(AtomicBool::new(false));
        let (requests, stop, id) = (asked.clone(), closed.clone(), id.to_owned());
        let thread = thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                window
                    .handle_requests(|request| {
                        let mut asked = serde_json::to_value(&request.action).unwrap();
                        let action = asked["action"].as_str().unwrap().to_owned();
                        asked.as_object_mut().unwrap().remove("action");
                        requests
                            .lock()
                            .unwrap()
                            .push(json!({ action.clone(): asked }));
                        Ok(match action.as_str() {
                            "inspect" | "wait" => Delivery::Inspection(Inspection {
                                id: id.clone(),
                                target: target.clone(),
                                format: DocumentFormat::from_name(target.path()),
                                status: DocumentStatus::Watching,
                                detail: "Updated just now".into(),
                                ready: true,
                                rendered_revision: Some(3),
                                rendered: None,
                                open_comments: 2,
                            }),
                            "show" => anyhow::bail!("The PDF has 2 pages"),
                            _ => Delivery::Done,
                        })
                    })
                    .unwrap();
                thread::sleep(Duration::from_millis(5));
            }
        });
        Self {
            asked,
            closed,
            thread: Some(thread),
        }
    }

    fn asked(&self) -> Vec<Value> {
        std::mem::take(&mut self.asked.lock().unwrap())
    }
}

impl Drop for OpenWindow {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
        let _ = self.thread.take().unwrap().join();
    }
}

#[test]
fn lists_and_inspects_open_documents() {
    let oryc = Oryc::new();
    oryc.prints(&["list"], "No open documents.");
    assert_eq!(oryc.json(&["list", "--json"]), json!([]));
    oryc.fails(
        &["inspect", "--id", "paper"],
        "No open document has Oryc ID 'paper'",
    );

    let _paper = oryc.window("paper", remote("/work/paper.pdf"));
    let _plot = oryc.window("p", remote("/work/plot.png"));
    oryc.prints(
        &["list"],
        "ID     SOURCE\n\
         p      devbox:/work/plot.png\n\
         paper  devbox:/work/paper.pdf",
    );
    oryc.prints(
        &["inspect", "--id", "paper"],
        "paper  devbox:/work/paper.pdf\n\
         Format: Pdf\n\
         Status: Watching\n\
         Rendered revision: 3\n\
         Open comments: 2\n\
         Updated just now",
    );
    let waited = oryc.json(&[
        "inspect",
        "--id",
        "paper",
        "--wait",
        "--timeout",
        "5",
        "--json",
    ]);
    assert_eq!(waited["rendered_revision"], 3);
    assert_eq!(waited["target"]["path"], "/work/paper.pdf");

    oryc.fails(&["list", "--all"], "Usage: oryc list [--json]");
    oryc.fails(&["inspect"], "--id is required");
    let timeout = ["inspect", "--id", "paper", "--timeout", "5"];
    oryc.fails(&timeout, "--timeout requires --wait");
    let too_long = ["inspect", "--id", "paper", "--wait", "--timeout", "301"];
    oryc.fails(&too_long, "Use a timeout of 1–300 seconds");
}

#[test]
fn passes_commands_to_the_window() {
    let oryc = Oryc::new();
    let window = oryc.window("paper", remote("/work/paper.pdf"));

    oryc.prints(&["focus", "--id", "paper"], "");
    oryc.prints(&["close", "--id", "paper"], "");
    oryc.prints(&["annotate", "--id", "paper", "--clear"], "");
    assert_eq!(
        window.asked(),
        [
            json!({ "focus": {} }),
            json!({ "close": {} }),
            json!({ "clear_annotation": {} })
        ]
    );

    let annotate = [
        "annotate",
        "--id",
        "paper",
        "--page",
        "2",
        "--rect",
        "10,20,30,40",
        "--message",
        "Here",
    ];
    oryc.prints(&annotate, "");
    assert_eq!(
        window.asked(),
        [json!({ "annotate": { "annotation": {
            "anchor": {
                "kind": "pdf",
                "page": 2,
                "rect": { "x": 10, "y": 20, "width": 30, "height": 40 }
            },
            "message": "Here"
        } } })]
    );

    // What the window answers reaches the person who asked.
    let show = ["show", "--id", "paper", "--page", "9"];
    oryc.fails(&show, "oryc: The PDF has 2 pages");

    window.asked();
    let open = [
        "open",
        "--id",
        "paper",
        "--remote",
        "devbox",
        "/work/new.pdf",
    ];
    oryc.prints(&open, "");
    assert_eq!(window.asked()[0]["open"]["target"]["path"], "/work/new.pdf");

    let pdf = oryc.data.path().join("out.pdf");
    let pdf = pdf.to_str().unwrap();
    oryc.prints(&["export", "--id", "paper", "-o", pdf], pdf);
    assert_eq!(window.asked()[0]["export_pdf"]["destination"], pdf);
    let nowhere = oryc.data.path().join("missing").join("out.pdf");
    let nowhere = ["export", "--id", "paper", "-o", nowhere.to_str().unwrap()];
    oryc.fails(&nowhere, "does not exist");
    assert_eq!(window.asked(), [] as [Value; 0]);

    oryc.fails(
        &["open", "--remote", "devbox", "/work/other.pdf"],
        "Desktop application not found",
    );
}

#[test]
fn keeps_a_conversation_about_a_figure() {
    let oryc = Oryc::new();
    let window = oryc.window("plot", remote("/work/plot.png"));
    let plot = ["--remote", "devbox", "/work/plot.png"];
    let comment = |action: &str, rest: &[&str]| {
        oryc.succeeds(&[&["comment", action][..], &plot, rest].concat())
    };

    assert_eq!(comment("list", &[]), "No comments.");
    assert_eq!(
        comment(
            "add",
            &[
                "--rect",
                "1,2,30,40",
                "--message",
                "Too dark",
                "--author",
                "user"
            ]
        ),
        "c1  [open · user]  image (1, 2 30x40)  Too dark"
    );
    // A window that shows the file is told to read its comments again.
    assert_eq!(window.asked(), [json!({ "refresh_comments": {} })]);

    let waiting: Value = serde_json::from_str(&comment("list", &["--wait", "--json"])).unwrap();
    assert_eq!(waiting[0]["body"], "Too dark");

    comment("reply", &["--comment", "c1", "--message", "Lighter now"]);
    assert_eq!(
        comment("move", &["--comment", "c1", "--rect", "5,6,7,8"]),
        "c1  [open · user]  image (5, 6 7x8)  Too dark\n\
         \x20 └─ moved by agent from image (1, 2 30x40)\n\
         \x20 └─ r1: Lighter now (agent)"
    );
    assert!(comment("resolve", &["--comment", "c1"]).starts_with("c1  [resolved · user]"));
    assert_eq!(comment("list", &["--status", "open"]), "No comments.");
    assert!(comment("reopen", &["--comment", "c1"]).starts_with("c1  [open · user]"));
    // The ID of the window works as well as the file.
    let by_id = oryc.json(&["comment", "list", "--id", "plot", "--json"]);
    assert_eq!(by_id[0]["replies"][0]["body"], "Lighter now");
    assert_eq!(
        comment("delete", &["--comment", "c1"]),
        "Deleted comment c1."
    );
    assert_eq!(comment("list", &["--status", "all"]), "No comments.");

    let missing = ["--comment", "c9", "--rect", "1,1,1,1"];
    let missing = [&["comment", "move"][..], &plot, &missing].concat();
    oryc.fails(&missing, "No comment with ID 'c9'");
    oryc.fails(
        &["comment", "list", "--id", "other"],
        "No open document has Oryc ID 'other'",
    );
}

#[test]
fn places_comments_on_pages_and_text() {
    let oryc = Oryc::new();
    let add = |file: &str, place: &[&str]| {
        let start = ["comment", "add", file, "--message", "Hm"];
        let line = oryc.succeeds(&[&start[..], place].concat());
        line.split("]  ").nth(1).unwrap().to_owned()
    };
    let pdf = "devbox:/work/paper.pdf";
    assert_eq!(add(pdf, &["--page", "2"]), "page 2  Hm");
    assert_eq!(
        add(pdf, &["--page", "3", "--quote", "we show"]),
        "page 3 \"we show\"  Hm"
    );
    let moved = [
        "comment",
        "move",
        pdf,
        "--comment",
        "c2",
        "--quote",
        "we prove",
    ];
    assert!(
        oryc.succeeds(&moved)
            .contains("moved by agent from page 3 \"we show\"")
    );

    let notes = "devbox:/work/notes.md";
    assert_eq!(add(notes, &["--heading", "Plan"]), "heading 'Plan'  Hm");
    assert_eq!(add(notes, &["--quote", "soon"]), "\"soon\"  Hm");
    assert_eq!(
        add(notes, &["--heading", "Plan", "--quote", "soon"]),
        "heading 'Plan' \"soon\"  Hm"
    );
}

#[test]
fn says_when_the_bridge_is_not_running() {
    let oryc = Oryc::new();
    oryc.prints(&["bridge", "status"], "Oryc bridge is not running.");
    oryc.prints(&["bridge", "stop"], "Oryc bridge is not running.");
    assert_eq!(
        oryc.json(&["bridge", "status", "--json"]),
        json!({ "running": false, "hosts": [] })
    );
    oryc.prints(
        &["bridge", "list"],
        "Herdr machine sync: on\nExplicit hosts: (none)",
    );
    oryc.fails(
        &["bridge", "reconnect", "new.invalid"],
        "Host 'new.invalid' is not configured",
    );
    oryc.fails(&["bridge", "restart"], "Usage: oryc bridge (start | stop");
}

#[test]
fn manages_the_bridge_and_its_hosts() {
    let oryc = Oryc::with_bridge();
    oryc.prints(
        &["bridge", "add", "ok.invalid"],
        "Added 'ok.invalid' (ssh).\n\
         Oryc bridge is connecting. Check it with `oryc bridge status`.",
    );
    oryc.bridge_shows(&["ok.invalid", "connected", "(remote :40123 -> local :"]);
    oryc.prints(
        &["bridge", "list"],
        "Herdr machine sync: off\nExplicit hosts:\n  ok.invalid",
    );

    let running = oryc.json(&["bridge", "status", "--json"]);
    assert_eq!(running["running"], true);
    assert_eq!(running["hosts"][0]["state"], "connected");
    let pid = format!("pid {}", running["pid"]);
    assert!(oryc.succeeds(&["bridge", "start"]).contains(&pid));

    // A stopped bridge has closed its tunnels, so the next one starts at once.
    for _ in 0..3 {
        oryc.prints(&["bridge", "stop"], "Oryc bridge stopped.");
        oryc.prints(&["bridge", "status"], "Oryc bridge is not running.");
        let started = oryc.succeeds(&["bridge", "start"]);
        assert!(!started.contains(&pid), "{started}");
        oryc.bridge_shows(&["ok.invalid", "connected"]);
    }
    let reconnected = oryc.succeeds(&["bridge", "reconnect", "ok.invalid"]);
    assert!(reconnected.contains("connected"), "{reconnected}");

    oryc.succeeds(&["bridge", "add", "denied.invalid"]);
    oryc.bridge_shows(&[
        "denied.invalid",
        "auth_needed",
        "Permission denied (publickey).; run `oryc bridge reconnect denied.invalid`",
    ]);

    for host in ["ok.invalid", "denied.invalid"] {
        let removed = format!("Removed '{host}'.");
        oryc.prints(&["bridge", "remove", host], &removed);
    }
    oryc.prints(
        &["bridge", "remove", "ok.invalid"],
        "Host 'ok.invalid' was not in the explicit list.",
    );
    let empty = oryc.succeeds(&["bridge", "reload"]);
    assert!(empty.contains("No bridged hosts configured."), "{empty}");
    oryc.prints(&["bridge", "herdr-sync", "on"], "Herdr machine sync: on.");
    oryc.bridge_shows(&["herdr sync: on"]);
}

#[test]
fn signs_in_through_the_systems_ssh() {
    let oryc = Oryc::with_bridge();
    let through_system_ssh = |action: &str, host: &str| {
        let args = [&["bridge", action, host][..], SYSTEM_SSH].concat();
        oryc.run(&args)
    };
    let added = through_system_ssh("add", "locked.invalid");
    assert!(added.ok, "{}", added.error);
    assert!(
        added
            .out
            .starts_with(&format!("Added 'locked.invalid' ({SYSTEM_SSH_LABEL}).")),
        "{}",
        added.out
    );
    // The bridge cannot type a password, so it says what the user can do.
    oryc.bridge_shows(&[
        "locked.invalid",
        "auth_needed",
        "run `oryc bridge reconnect locked.invalid`",
    ]);
    let listed = oryc.succeeds(&["bridge", "list"]);
    let expected = format!("locked.invalid [{SYSTEM_SSH_LABEL}]");
    assert!(listed.contains(&expected), "{listed}");

    let signed_in = oryc.succeeds(&["bridge", "reconnect", "locked.invalid"]);
    assert!(
        signed_in.contains("Authenticating 'locked.invalid' via"),
        "{signed_in}"
    );
    assert!(signed_in.contains("(remote :40123"), "{signed_in}");
    let again = oryc.succeeds(&["bridge", "reconnect", "locked.invalid"]);
    assert!(
        again.contains("session for 'locked.invalid' is already active."),
        "{again}"
    );

    leave_stale_socket(&oryc.data.path().join("sent"));
    let cleared = through_system_ssh("reconnect", "stale.invalid");
    assert!(cleared.ok, "{}", cleared.error);
    assert!(cleared.out.contains("Removed stale"), "{}", cleared.out);

    for (host, reason) in [
        (
            "denied.invalid",
            "authentication for 'denied.invalid' failed",
        ),
        ("unshared.invalid", "multiplexing may have been disabled"),
    ] {
        let refused = through_system_ssh("reconnect", host);
        assert!(!refused.ok, "{host}: {}", refused.out);
        assert!(refused.error.contains(reason), "{host}: {}", refused.error);
    }
    oryc.fails(
        &["bridge", "reconnect"],
        "Usage: oryc bridge reconnect HOST",
    );
    let (elsewhere, instead) = if cfg!(windows) {
        ("--openssh", "use --wsl on Windows")
    } else {
        ("--wsl", "use --openssh instead")
    };
    oryc.fails(&["bridge", "add", "new.invalid", elsewhere], instead);
}

/// On a remote host, `oryc` passes its arguments to the bridge on the desktop.
#[cfg(target_os = "linux")]
#[test]
fn asks_the_desktop_when_it_runs_on_a_remote_host() {
    use std::io::{BufRead, BufReader, Write};

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let desktop = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).unwrap();
        let reply = json!({ "ok": false, "exit_code": 3, "stdout": "one\n", "stderr": "two\n" });
        writeln!(stream, "{reply}").unwrap();
        serde_json::from_str::<Value>(&line).unwrap()
    });
    let oryc = Oryc::new();
    let output = oryc
        .command(&["open", "plot.png"])
        .env("ORYC_BRIDGE_ADDR", address)
        .env("ORYC_BRIDGE_TOKEN", "secret")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(output.stdout, b"one\n");
    assert_eq!(output.stderr, b"two\n");
    let request = desktop.join().unwrap();
    assert_eq!(request["token"], "secret");
    assert_eq!(request["args"], json!(["open", "plot.png"]));

    // Away from a desktop app, and with no bridge to ask.
    let alone = oryc.data.path().join("programs/oryc");
    fs::copy(env!("CARGO_BIN_EXE_oryc"), &alone).unwrap();
    let unconfigured = Command::new(alone)
        .arg("list")
        .env("ORYC_TEST_DATA_DIR", oryc.data.path())
        .env("HOME", oryc.data.path())
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("ORYC_DESKTOP_PATH")
        .env_remove("ORYC_BRIDGE_CONFIG")
        .env_remove("ORYC_BRIDGE_ADDR")
        .env_remove("ORYC_BRIDGE_TOKEN")
        .output()
        .unwrap();
    let error = String::from_utf8(unconfigured.stderr).unwrap();
    assert!(error.contains("No Oryc bridge configured"), "{error}");
}
