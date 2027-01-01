//! Stands in for `ssh`, `wsl`, `herdr` and `oryc` in the daemon and command tests,
//! which copy it under each of those names. It never opens a connection.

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
        "ssh" => ssh(&args),
        "wsl" => wsl(&args),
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

fn ssh(args: &[String]) -> ExitCode {
    let has = |option: &str| args.iter().any(|arg| arg == option);
    if has("-G") || has("-V") {
        // No settings of its own, so Oryc adds the ones it needs.
        ExitCode::SUCCESS
    } else if has("-O") {
        ask_master(args)
    } else if has("-M") {
        start_master(args)
    } else if has("-N") {
        tunnel(args)
    } else {
        remote_command(args)
    }
}

/// `wsl [-d distro] --exec program ...`
fn wsl(args: &[String]) -> ExitCode {
    let args = match args {
        [option, _, rest @ ..] if option == "-d" => rest,
        _ => args,
    };
    match args {
        [_, program, rest @ ..] if program == "ssh" => ssh(rest),
        [_, program, _, _, rest @ ..] if program == "env" => ssh(rest),
        [_, program, _, script, ..] if program == "sh" => {
            if script.contains("rm -f") {
                let _ = fs::remove_file(sent("stale.sock"));
            }
            ExitCode::SUCCESS
        }
        _ => fail(2, "expected a program to run"),
    }
}

/// A file in the folder where the tests look for what the host received.
fn sent(name: &str) -> PathBuf {
    PathBuf::from(env::var_os("FAKE_SSH_DIR").expect("FAKE_SSH_DIR is not set")).join(name)
}

/// `ssh -M -N -f ... host`: signs in and leaves a connection that others share.
fn start_master(args: &[String]) -> ExitCode {
    let host = args.last().map(String::as_str).unwrap_or_default();
    let unattended = args.iter().any(|arg| arg == "BatchMode=yes");
    if host.starts_with("denied") || (host.starts_with("locked") && unattended) {
        return fail(255, "fixture: Permission denied (password).");
    }
    // A host may turn sharing off, which `ssh` does not report.
    if !host.starts_with("unshared") {
        fs::write(sent(&format!("{host}.master")), "").unwrap();
    }
    ExitCode::SUCCESS
}

/// `ssh -O command ... host`: talks to the shared connection, if there is one.
fn ask_master(args: &[String]) -> ExitCode {
    let host = args.last().map(String::as_str).unwrap_or_default();
    let stale = sent("stale.sock");
    if host.starts_with("stale") && stale.exists() {
        // Inside WSL, the path is a Linux one.
        let path = if cfg!(windows) {
            "/stale.sock".into()
        } else {
            stale.display().to_string()
        };
        return fail(
            255,
            &format!("Control socket connect({path}): Connection refused"),
        );
    }
    if !sent(&format!("{host}.master")).exists() {
        return fail(
            255,
            "Control socket connect(/none): No such file or directory",
        );
    }
    if args.iter().any(|arg| arg == "forward") {
        println!("{REMOTE_PORT}");
    } else if args.iter().any(|arg| arg == "cancel") {
        fs::write(sent(&format!("{host}.cancelled")), "").unwrap();
    }
    ExitCode::SUCCESS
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
    if let Err(error) = fs::write(sent(&format!("{host}.{kind}")), input) {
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
