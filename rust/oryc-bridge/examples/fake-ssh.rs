//! Stands in for `ssh`, `herdr` and `oryc` in the daemon tests, which copy it
//! under each of those names. It never opens a connection.

use std::{
    env, fs,
    io::{self, Read},
    path::PathBuf,
    process::ExitCode,
    thread,
    time::Duration,
};

const REMOTE_PORT: u16 = 40123;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let name = env::current_exe()
        .ok()
        .and_then(|path| {
            path.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        })
        .unwrap_or_default();
    match name.as_str() {
        "ssh" if args.iter().any(|arg| arg == "-N") => tunnel(&args),
        "ssh" => remote_command(&args),
        "herdr" => {
            println!("{}", env::var("FAKE_HERDR_MACHINES").unwrap_or_default());
            ExitCode::SUCCESS
        }
        "oryc" => oryc(&args),
        _ => fail(2, "run this under the name of the program it stands in for"),
    }
}

fn fail(code: u8, message: &str) -> ExitCode {
    eprintln!("{message}");
    ExitCode::from(code)
}

/// `ssh -N ... -R forward host`: the host's name decides how the tunnel behaves.
fn tunnel(args: &[String]) -> ExitCode {
    let host = args.last().map(String::as_str).unwrap_or_default();
    if host.starts_with("denied") {
        return fail(255, "fixture: Permission denied (publickey).");
    }
    if host.starts_with("changed") {
        return fail(255, "Host key verification failed.");
    }
    eprintln!("Allocated port {REMOTE_PORT} for remote forward to 127.0.0.1:0");
    if host.starts_with("dropped") {
        thread::sleep(Duration::from_secs(1));
        return fail(255, "Connection reset by peer");
    }
    // The daemon ends this process; the limit is for a test run that dies.
    thread::sleep(Duration::from_secs(180));
    ExitCode::SUCCESS
}

/// `ssh ... host command`: keeps what the daemon would have installed there.
fn remote_command(args: &[String]) -> ExitCode {
    let [.., host, command] = args else {
        return fail(2, "expected a host and a command");
    };
    let mut input = Vec::new();
    if io::stdin().read_to_end(&mut input).is_err() {
        return fail(2, "could not read the input");
    }
    if host.starts_with("readonly") {
        return fail(1, "mkdir: cannot create directory: Read-only file system");
    }
    let kind = if command.contains("bridge.json") {
        "bridge.json"
    } else {
        "client"
    };
    let Some(directory) = env::var_os("FAKE_SSH_DIR").map(PathBuf::from) else {
        return fail(2, "FAKE_SSH_DIR is not set");
    };
    if let Err(error) = fs::write(directory.join(format!("{host}.{kind}")), input) {
        return fail(2, &error.to_string());
    }
    if host.starts_with("slow") && kind == "client" {
        thread::sleep(Duration::from_secs(3));
    }
    ExitCode::SUCCESS
}

/// The local CLI: prints the arguments it was given, one per line.
fn oryc(args: &[String]) -> ExitCode {
    if args.iter().any(|arg| arg.ends_with("missing.png")) {
        return fail(3, "oryc: no such file");
    }
    for arg in args {
        println!("{arg}");
    }
    ExitCode::SUCCESS
}
