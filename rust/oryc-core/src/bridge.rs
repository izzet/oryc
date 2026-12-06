//! Loopback RPC bridge so a remote SSH host can invoke local Windows Oryc
//! commands over a forwarded port or socket without transferring document bytes
//! over the control channel.

use crate::launch;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    time::Duration,
};
use uuid::Uuid;

pub const MAX_LINE_BYTES: usize = 64 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const IO_TIMEOUT: Duration = Duration::from_secs(330);

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BridgeConfig {
    pub addr: String,
    pub token: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BridgeRequest {
    pub token: String,
    pub args: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BridgeResponse {
    pub ok: bool,
    pub exit_code: i32,
    #[serde(default)]
    pub stdout: String,
    #[serde(default)]
    pub stderr: String,
}

pub fn generate_token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let a = a.as_bytes();
    let b = b.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn resolve_posix_path(cwd: &str, input: &str) -> Result<String> {
    ensure!(
        !input.is_empty() && !input.contains(['\0', '\n', '\r', '\\']),
        "Expected a POSIX path without backslashes or control characters"
    );
    let drive = input.as_bytes().get(1) == Some(&b':') && input.as_bytes()[0].is_ascii_alphabetic();
    ensure!(
        !drive,
        "Remote callers cannot reference Windows drive paths"
    );

    let base = if input.starts_with('/') {
        input.to_owned()
    } else {
        ensure!(
            cwd.starts_with('/') && !cwd.contains(['\0', '\n', '\r', '\\']),
            "Expected an absolute remote working directory"
        );
        format!("{cwd}/{input}")
    };

    let mut parts: Vec<&str> = Vec::new();
    for segment in base.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    Ok(if parts.is_empty() {
        "/".to_owned()
    } else {
        format!("/{}", parts.join("/"))
    })
}

/// Rewrites CLI arguments coming from a remote host so any target path is
/// forced onto `bridge_host` and local Windows filesystem targets are rejected.
pub fn rewrite_remote_args(
    args: &[String],
    cwd: Option<&str>,
    bridge_host: &str,
) -> Result<Vec<String>> {
    launch::validate_host(bridge_host)?;
    ensure!(args.len() <= 64, "Too many arguments");
    for arg in args {
        ensure!(
            !arg.contains(['\0', '\n', '\r']),
            "Arguments cannot contain control characters"
        );
    }

    let remote_cwd = cwd.unwrap_or("/");
    let first = args.first().map(String::as_str);
    if matches!(
        args.iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .as_slice(),
        ["--help" | "-h" | "--version"]
            | [
                "open"
                    | "list"
                    | "ls"
                    | "inspect"
                    | "wait"
                    | "annotate"
                    | "show"
                    | "focus"
                    | "close",
                "--help" | "-h",
            ]
    ) || matches!(
        first,
        Some("list" | "ls" | "inspect" | "wait" | "annotate" | "show" | "focus" | "close")
    ) {
        return Ok(args.to_vec());
    }

    let mut prefix = Vec::new();
    let mut rest = args;
    if first == Some("open") {
        prefix.push("open".to_owned());
        rest = &args[1..];
        while let Some(flag) = rest.first().map(String::as_str) {
            if flag == launch::NEW_WINDOW {
                prefix.push(flag.to_owned());
                rest = &rest[1..];
            } else if flag == "--id" {
                let id = rest.get(1).context("Expected an ID after '--id'")?;
                prefix.push(flag.to_owned());
                prefix.push(id.clone());
                rest = &rest[2..];
            } else {
                break;
            }
        }
    }

    let (target_slice, root_arg) = match rest {
        [head @ .., flag, root] if flag == "--root" => (head, Some(root.as_str())),
        _ => (rest, None),
    };

    let rewritten_target = match target_slice {
        [] => Vec::new(),
        [flag, host, path] if flag == "--remote" => {
            launch::validate_host(host)?;
            ensure!(
                host == bridge_host,
                "Remote callers can only target host '{bridge_host}'"
            );
            let resolved = resolve_posix_path(remote_cwd, path)?;
            vec!["--remote".to_owned(), bridge_host.to_owned(), resolved]
        }
        [value] if !value.starts_with('-') => {
            let resolved = resolve_remote_target(value, remote_cwd, bridge_host)?;
            vec!["--remote".to_owned(), bridge_host.to_owned(), resolved]
        }
        _ => bail!("Expected a file path. Run oryc --help for usage."),
    };

    prefix.extend(rewritten_target);
    if let Some(root) = root_arg {
        prefix.push("--root".to_owned());
        prefix.push(resolve_posix_path(remote_cwd, root)?);
    }
    Ok(prefix)
}

fn resolve_remote_target(value: &str, remote_cwd: &str, bridge_host: &str) -> Result<String> {
    let drive = value.as_bytes().get(1) == Some(&b':') && value.as_bytes()[0].is_ascii_alphabetic();
    ensure!(
        !drive && !value.starts_with("\\\\"),
        "Remote callers cannot open local Windows paths"
    );
    if let Some((host, path)) = value.split_once(":/") {
        launch::validate_host(host)?;
        ensure!(
            host == bridge_host,
            "Remote callers can only target host '{bridge_host}'"
        );
        return resolve_posix_path(remote_cwd, &format!("/{path}"));
    }
    resolve_posix_path(remote_cwd, value)
}

pub fn read_bounded_line(reader: &mut impl BufRead, max_bytes: usize) -> Result<String> {
    let mut buffer = Vec::new();
    let mut limited = reader.take((max_bytes + 1) as u64);
    let read = limited.read_until(b'\n', &mut buffer)?;
    ensure!(read > 0, "Connection closed before receiving data");
    ensure!(buffer.len() <= max_bytes, "Bridge message exceeds size cap");
    let text = String::from_utf8(buffer).context("Bridge message is not valid UTF-8")?;
    Ok(text.trim_end_matches(['\r', '\n']).to_owned())
}

pub fn send_request(config: &BridgeConfig, request: &BridgeRequest) -> Result<BridgeResponse> {
    let payload = format!("{}\n", serde_json::to_string(request)?);
    ensure!(
        payload.len() <= MAX_LINE_BYTES,
        "Bridge request exceeds size cap"
    );

    #[cfg(unix)]
    if let Some(socket_path) = config
        .addr
        .strip_prefix("unix://")
        .or_else(|| config.addr.starts_with('/').then_some(config.addr.as_str()))
    {
        use std::os::unix::net::UnixStream;
        let mut stream = UnixStream::connect(socket_path)
            .with_context(|| format!("Could not connect to Oryc bridge at {socket_path}"))?;
        let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
        let _ = stream.set_write_timeout(Some(CONNECT_TIMEOUT));
        return exchange(&mut stream, payload.as_bytes());
    }

    let socket_addr: SocketAddr = config
        .addr
        .parse()
        .with_context(|| format!("Invalid Oryc bridge address '{}'", config.addr))?;
    ensure!(
        socket_addr.ip().is_loopback(),
        "Oryc bridge connections are restricted to loopback addresses"
    );
    let mut stream = TcpStream::connect_timeout(&socket_addr, CONNECT_TIMEOUT)
        .with_context(|| format!("Could not connect to Oryc bridge at {socket_addr}"))?;
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(CONNECT_TIMEOUT));
    exchange(&mut stream, payload.as_bytes())
}

fn exchange<S: Read + Write>(stream: &mut S, payload: &[u8]) -> Result<BridgeResponse> {
    stream.write_all(payload)?;
    stream.flush()?;
    let mut reader = BufReader::new(stream);
    let line = read_bounded_line(&mut reader, MAX_LINE_BYTES)?;
    Ok(serde_json::from_str(&line)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn resolves_posix_paths_without_windows_contamination() {
        assert_eq!(
            resolve_posix_path("/work/docs", "../charts/fig.png").unwrap(),
            "/work/charts/fig.png"
        );
        assert_eq!(
            resolve_posix_path("/work", "./paper.pdf").unwrap(),
            "/work/paper.pdf"
        );
        assert_eq!(
            resolve_posix_path("/work", "/tmp/out.pdf").unwrap(),
            "/tmp/out.pdf"
        );
        assert!(resolve_posix_path("/work", "C:\\secret.pdf").is_err());
        assert!(resolve_posix_path("/work", "a\\b.pdf").is_err());
    }

    #[test]
    fn rewrites_remote_open_targets_and_blocks_cross_host_pivots() {
        let args: Vec<String> = vec!["open", "--new-window", "--id", "fig", "./chart.png"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(
            rewrite_remote_args(&args, Some("/work/out"), "devbox").unwrap(),
            vec![
                "open",
                "--new-window",
                "--id",
                "fig",
                "--remote",
                "devbox",
                "/work/out/chart.png"
            ]
        );

        let root_args: Vec<String> = vec!["docs/report.md", "--root", "."]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(
            rewrite_remote_args(&root_args, Some("/repo"), "devbox").unwrap(),
            vec![
                "--remote",
                "devbox",
                "/repo/docs/report.md",
                "--root",
                "/repo"
            ]
        );

        let other_host: Vec<String> = vec!["open", "--remote", "other", "/etc/passwd"]
            .into_iter()
            .map(String::from)
            .collect();
        assert!(rewrite_remote_args(&other_host, Some("/"), "devbox").is_err());

        let windows_local: Vec<String> = vec!["open", "C:\\Windows\\win.ini"]
            .into_iter()
            .map(String::from)
            .collect();
        assert!(rewrite_remote_args(&windows_local, Some("/"), "devbox").is_err());

        for help_args in [vec!["--help"], vec!["open", "--help"], vec!["--version"]] {
            let owned: Vec<String> = help_args.into_iter().map(String::from).collect();
            assert_eq!(
                rewrite_remote_args(&owned, Some("/"), "devbox").unwrap(),
                owned
            );
        }
    }

    #[test]
    fn token_comparison_is_exact() {
        let token = generate_token();
        assert_eq!(token.len(), 64);
        assert!(constant_time_eq(&token, &token));
        assert!(!constant_time_eq(&token, "wrong"));
        let mut altered = token.clone();
        altered.replace_range(0..1, if token.starts_with('a') { "b" } else { "a" });
        assert!(!constant_time_eq(&token, &altered));
    }

    #[test]
    fn loopback_tcp_round_trip() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let line = read_bounded_line(&mut reader, MAX_LINE_BYTES).unwrap();
            let req: BridgeRequest = serde_json::from_str(&line).unwrap();
            assert_eq!(req.token, "secret");
            assert_eq!(req.args, vec!["list", "--json"]);
            let resp = BridgeResponse {
                ok: true,
                exit_code: 0,
                stdout: "[]\n".into(),
                stderr: String::new(),
            };
            writeln!(stream, "{}", serde_json::to_string(&resp).unwrap()).unwrap();
        });

        let config = BridgeConfig {
            addr,
            token: "secret".into(),
        };
        let response = send_request(
            &config,
            &BridgeRequest {
                token: "secret".into(),
                args: vec!["list".into(), "--json".into()],
                cwd: Some("/work".into()),
            },
        )
        .unwrap();
        server.join().unwrap();
        assert!(response.ok);
        assert_eq!(response.stdout, "[]\n");
    }
}
