#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod platform;

fn main() {
    if let Err(error) = daemon::run() {
        daemon::log_line(&format!("fatal: {error:#}"));
        std::process::exit(1);
    }
}

mod daemon {
    use crate::platform;
    use anyhow::{Context, Result, ensure};
    use oryc_core::{
        bridge::{
            self, BridgeRequest, BridgeResponse, ControlCommand, ControlMasterState,
            ControlRequest, ControlResponse, DaemonEndpoint, DaemonStatus, HostStatus,
            HostTransport, SshControlOptions, SshFailureKind,
        },
        launch, paths, programs,
    };
    use serde::Deserialize;
    use std::{
        collections::{BTreeMap, HashMap, HashSet},
        fs::{self, File, OpenOptions},
        io::{BufRead, BufReader, Write},
        net::{TcpListener, TcpStream},
        path::{Path, PathBuf},
        process::{Child, Command, Stdio},
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        thread,
        time::{Duration, Instant},
    };

    const REMOTE_CLIENT_SCRIPT: &str = include_str!("../../../integrations/herdr/oryc-client.py");
    const MAX_LOG_BYTES: u64 = 512 * 1024;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct TargetSpec {
        pub alias: String,
        pub ssh_target: String,
        pub source: String,
        pub transport: HostTransport,
    }

    #[derive(Clone, Debug)]
    struct SharedHostState {
        alias: String,
        ssh_target: String,
        source: String,
        transport: String,
        state: String,
        local_port: Option<u16>,
        remote_port: Option<u16>,
        detail: String,
    }

    impl SharedHostState {
        fn new(spec: &TargetSpec) -> Self {
            Self {
                alias: spec.alias.clone(),
                ssh_target: spec.ssh_target.clone(),
                source: spec.source.clone(),
                transport: spec.transport.label(),
                state: "starting".into(),
                local_port: None,
                remote_port: None,
                detail: String::new(),
            }
        }

        fn snapshot(&self) -> HostStatus {
            HostStatus {
                alias: self.alias.clone(),
                ssh_target: self.ssh_target.clone(),
                source: self.source.clone(),
                transport: self.transport.clone(),
                state: self.state.clone(),
                local_port: self.local_port,
                remote_port: self.remote_port,
                detail: self.detail.clone(),
            }
        }
    }

    struct WorkerHandle {
        spec: TargetSpec,
        stop: Arc<AtomicBool>,
        retry_signal: Arc<AtomicBool>,
        state: Arc<Mutex<SharedHostState>>,
        thread: Option<thread::JoinHandle<()>>,
    }

    impl WorkerHandle {
        fn stop_and_join(mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
            }
        }
    }

    fn bridge_dir() -> Result<PathBuf> {
        Ok(bridge::directory(&paths::runtime_dir()?))
    }

    pub fn log_line(message: &str) {
        let Ok(bridge_dir) = bridge_dir() else {
            return;
        };
        let _ = fs::create_dir_all(&bridge_dir);
        let path = bridge_dir.join("bridge.log");
        if let Ok(meta) = fs::metadata(&path)
            && meta.len() > MAX_LOG_BYTES
        {
            let _ = fs::rename(&path, bridge_dir.join("bridge.log.old"));
        }
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{message}");
        }
    }

    /// Waits for a bridge that is closing, and returns `None` if one is running.
    fn acquire_daemon_lock(bridge_dir: &Path) -> Result<Option<File>> {
        fs::create_dir_all(bridge_dir)?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(bridge_dir.join(bridge::LOCK_FILE))?;
        let deadline = Instant::now() + bridge::CLOSE_TIMEOUT;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Some(file)),
                Err(std::fs::TryLockError::WouldBlock) => {}
                Err(error) => return Err(error.into()),
            }
            if bridge::load_endpoint(bridge_dir)?.is_some() {
                return Ok(None);
            }
            ensure!(
                Instant::now() < deadline,
                "Timed out waiting for the previous bridge to close"
            );
            thread::sleep(Duration::from_millis(50));
        }
    }

    #[derive(Deserialize)]
    struct HerdrMachine {
        target: String,
        #[serde(default)]
        enabled: bool,
    }

    fn query_herdr_machines() -> Vec<TargetSpec> {
        let mut command = Command::new(platform::herdr_binary());
        command
            .args(["machine", "list", "--json"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        platform::configure_command(&mut command);
        let Ok(output) = command.output() else {
            return Vec::new();
        };
        if !output.status.success() {
            return Vec::new();
        }
        extract_herdr_targets(&output.stdout)
    }

    pub fn extract_herdr_targets(json_bytes: &[u8]) -> Vec<TargetSpec> {
        let Ok(machines) = serde_json::from_slice::<Vec<HerdrMachine>>(json_bytes) else {
            return Vec::new();
        };
        let mut specs = Vec::new();
        for machine in machines {
            if !machine.enabled {
                continue;
            }
            let ssh_target = machine.target.trim();
            if ssh_target.is_empty()
                || ssh_target.contains(['\0', '\n', '\r', ' ', '\t', '"', '\'', '&', '|', ';'])
            {
                continue;
            }
            let alias = if let Some(rest) = ssh_target.strip_prefix("ssh://") {
                let host_part = rest.rsplit('@').next().unwrap_or(rest);
                host_part.split(':').next().unwrap_or(host_part)
            } else {
                ssh_target
            };
            if launch::validate_host(alias).is_err() {
                continue;
            }
            specs.push(TargetSpec {
                alias: alias.to_owned(),
                ssh_target: ssh_target.to_owned(),
                source: "herdr".to_owned(),
                transport: HostTransport::Ssh,
            });
        }
        specs
    }

    fn collect_targets() -> Result<(bool, Vec<TargetSpec>)> {
        let config = bridge::load_hosts(&paths::home_dir()?)?;
        let mut by_alias: BTreeMap<String, TargetSpec> = BTreeMap::new();
        for entry in &config.hosts {
            let trimmed = entry.host().trim();
            if launch::validate_host(trimmed).is_ok() {
                by_alias.insert(
                    trimmed.to_owned(),
                    TargetSpec {
                        alias: trimmed.to_owned(),
                        ssh_target: trimmed.to_owned(),
                        source: "oryc".to_owned(),
                        transport: entry.transport().clone(),
                    },
                );
            }
        }
        if config.include_herdr_machines {
            for spec in query_herdr_machines() {
                by_alias.entry(spec.alias.clone()).or_insert(spec);
            }
        }
        Ok((
            config.include_herdr_machines,
            by_alias.into_values().collect(),
        ))
    }

    pub fn parse_allocated_port(line: &str) -> Option<u16> {
        let rest = line.split("Allocated port ").nth(1)?;
        let digits = rest.split_whitespace().next()?;
        digits.parse::<u16>().ok()
    }

    fn run_oryc_cli(oryc_exe: &Path, args: &[String]) -> BridgeResponse {
        let mut command = Command::new(oryc_exe);
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        platform::configure_command(&mut command);
        match command.output() {
            Ok(output) => BridgeResponse {
                ok: output.status.success(),
                exit_code: output.status.code().unwrap_or(1),
                stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            },
            Err(error) => BridgeResponse {
                ok: false,
                exit_code: 1,
                stdout: String::new(),
                stderr: format!(
                    "oryc: Failed to invoke {}: {error}\n",
                    platform::ORYC_BINARY
                ),
            },
        }
    }

    fn handle_rpc_client(mut stream: TcpStream, alias: &str, token: &str, oryc_exe: &Path) {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
        let response = match stream.try_clone() {
            Ok(cloned) => {
                let mut reader = BufReader::new(cloned);
                match bridge::read_bounded_line(&mut reader, bridge::MAX_LINE_BYTES) {
                    Ok(line) => match serde_json::from_str::<BridgeRequest>(&line) {
                        Ok(req) if bridge::constant_time_eq(&req.token, token) => {
                            let label = req.args.first().map(String::as_str).unwrap_or("open");
                            log_line(&format!("[oryc-bridge] Received {label} from {alias}"));
                            match bridge::rewrite_remote_args(&req.args, req.cwd.as_deref(), alias)
                            {
                                Ok(rewritten) => run_oryc_cli(oryc_exe, &rewritten),
                                Err(error) => BridgeResponse {
                                    ok: false,
                                    exit_code: 1,
                                    stdout: String::new(),
                                    stderr: format!("oryc: {error:#}\n"),
                                },
                            }
                        }
                        Ok(_) => BridgeResponse {
                            ok: false,
                            exit_code: 1,
                            stdout: String::new(),
                            stderr: "oryc: Unauthorized bridge request\n".into(),
                        },
                        Err(error) => BridgeResponse {
                            ok: false,
                            exit_code: 1,
                            stdout: String::new(),
                            stderr: format!("oryc: Invalid bridge request: {error}\n"),
                        },
                    },
                    Err(error) => BridgeResponse {
                        ok: false,
                        exit_code: 1,
                        stdout: String::new(),
                        stderr: format!("oryc: {error:#}\n"),
                    },
                }
            }
            Err(error) => BridgeResponse {
                ok: false,
                exit_code: 1,
                stdout: String::new(),
                stderr: format!("oryc: {error}\n"),
            },
        };
        if let Ok(encoded) = serde_json::to_string(&response) {
            let _ = writeln!(stream, "{encoded}");
            let _ = stream.flush();
        }
    }

    fn ssh_pipe_write(
        spec: &TargetSpec,
        mux_control: Option<&SshControlOptions>,
        remote_cmd: &str,
        input: &[u8],
    ) -> Result<()> {
        let mut command = platform::build_mux_ssh_command(&spec.transport, mux_control);
        command
            .args([
                "-T",
                "-o",
                "BatchMode=yes",
                "-o",
                "ConnectTimeout=10",
                &spec.ssh_target,
                remote_cmd,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        platform::configure_command(&mut command);
        let mut child = command.spawn().with_context(|| {
            format!(
                "Failed to launch {} for {}",
                spec.transport.label(),
                spec.ssh_target
            )
        })?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(input)?;
        }
        let output = child.wait_with_output()?;
        ensure!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
        Ok(())
    }

    fn install_remote_bridge_files(
        spec: &TargetSpec,
        mux_control: Option<&SshControlOptions>,
        remote_port: u16,
        token: &str,
    ) -> Result<()> {
        let bridge_json = format!(
            "{}\n",
            serde_json::to_string(&bridge::BridgeConfig {
                addr: format!("127.0.0.1:{remote_port}"),
                token: token.to_owned(),
            })?
        );
        ssh_pipe_write(
            spec,
            mux_control,
            "umask 077 && mkdir -p ~/.oryc && cat > ~/.oryc/bridge.json",
            bridge_json.as_bytes(),
        )
        .with_context(|| format!("Could not write remote bridge.json on {}", spec.ssh_target))?;

        let script = REMOTE_CLIENT_SCRIPT.replace("\r\n", "\n");
        let _ = ssh_pipe_write(
            spec,
            mux_control,
            "umask 077 && mkdir -p ~/.local/bin && if [ ! -e ~/.local/bin/oryc ] || grep -q 'loopback JSON bridge' ~/.local/bin/oryc 2>/dev/null; then cat > ~/.local/bin/oryc && chmod 700 ~/.local/bin/oryc; else cat >/dev/null; fi",
            script.as_bytes(),
        );
        Ok(())
    }

    fn parse_mux_forward_port(stdout: &str, stderr: &str) -> Option<u16> {
        stdout
            .lines()
            .find_map(|line| {
                let trimmed = line.trim();
                trimmed
                    .parse::<u16>()
                    .ok()
                    .filter(|&port| port > 0)
                    .or_else(|| parse_allocated_port(trimmed))
            })
            .or_else(|| stderr.lines().find_map(parse_allocated_port))
    }

    fn run_mux_ssh_output(
        spec: &TargetSpec,
        mut command: Command,
    ) -> std::result::Result<(String, String), (SshFailureKind, String)> {
        let output = command.output().map_err(|error| {
            (
                SshFailureKind::Transient,
                format!("{} failed: {error}", spec.transport.label()),
            )
        })?;
        let stdout = platform::decode_mux_output(&spec.transport, &output.stdout);
        let stderr = platform::decode_mux_output(&spec.transport, &output.stderr);
        if !output.status.success() {
            let kind = bridge::classify_ssh_failure(&stderr);
            let detail = stderr
                .lines()
                .rev()
                .find(|line| !line.trim().is_empty())
                .map(|line| line.trim().to_owned())
                .unwrap_or_else(|| {
                    format!("{} exited ({})", spec.transport.label(), output.status)
                });
            return Err((kind, detail));
        }
        Ok((stdout, stderr))
    }

    fn mux_ssh_check(spec: &TargetSpec, control: &SshControlOptions) -> bool {
        platform::build_mux_ssh_command(&spec.transport, None)
            .args(["-O", "check"])
            .args(control.check_args())
            .arg(&spec.ssh_target)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    fn mux_ssh_cancel_forward(
        spec: &TargetSpec,
        control: &SshControlOptions,
        remote_port: u16,
        local_port: u16,
    ) {
        let forward = format!("127.0.0.1:{remote_port}:127.0.0.1:{local_port}");
        let _ = platform::build_mux_ssh_command(&spec.transport, None)
            .args(["-O", "cancel"])
            .args(control.check_args())
            .args(["-R", &forward, &spec.ssh_target])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    fn run_mux_tunnel(
        spec: &TargetSpec,
        local_port: u16,
        token: &str,
        stop: &AtomicBool,
        state: &Mutex<SharedHostState>,
    ) -> std::result::Result<(), (SshFailureKind, String)> {
        let mux_control =
            platform::mux_ready_for_host(&spec.transport, &spec.ssh_target).map_err(|error| {
                let detail = format!("{error:#}");
                (bridge::classify_ssh_failure(&detail), detail)
            })?;

        match platform::check_mux_master(&spec.transport, &mux_control, &spec.ssh_target, true) {
            Ok(ControlMasterState::Active) => {}
            Ok(master_state) => {
                if let ControlMasterState::StaleSocketRemoved(path) = master_state {
                    log_line(&format!(
                        "[oryc-bridge] Removed stale SSH control socket for {}: {path}",
                        spec.alias
                    ));
                }
                // Try non-interactive master setup once for key-auth hosts;
                // password/MFA hosts fail with Permission denied -> auth_needed.
                let mut master = platform::build_mux_ssh_command(&spec.transport, None);
                master
                    .args([
                        "-M",
                        "-N",
                        "-f",
                        "-o",
                        "BatchMode=yes",
                        "-o",
                        "ConnectTimeout=10",
                    ])
                    .args(mux_control.ssh_mux_args(true))
                    .arg(&spec.ssh_target);
                run_mux_ssh_output(spec, master)?;
                if !mux_ssh_check(spec, &mux_control) {
                    return Err((
                        SshFailureKind::Transient,
                        "SSH ControlMaster did not stay active".into(),
                    ));
                }
            }
            Err(error) => {
                let detail = format!("{error:#}");
                return Err((bridge::classify_ssh_failure(&detail), detail));
            }
        }

        // OpenSSH's mux client ignores `-N` without `-O` and opens a shell that exits
        // on EOF; use `-O forward` so the reverse forward lives directly on the master.
        let forward = format!("127.0.0.1:0:127.0.0.1:{local_port}");
        let mut forward_cmd = platform::build_mux_ssh_command(&spec.transport, None);
        forward_cmd
            .args(["-O", "forward", "-o", "ExitOnForwardFailure=yes"])
            .args(mux_control.check_args())
            .args(["-R", &forward, &spec.ssh_target]);
        let (stdout, stderr) = run_mux_ssh_output(spec, forward_cmd)?;
        let remote_port = parse_mux_forward_port(&stdout, &stderr).ok_or_else(|| {
            (
                SshFailureKind::Transient,
                "Could not determine allocated remote forward port from SSH ControlMaster".into(),
            )
        })?;

        if let Err(error) =
            install_remote_bridge_files(spec, Some(&mux_control), remote_port, token)
        {
            mux_ssh_cancel_forward(spec, &mux_control, remote_port, local_port);
            return Err((SshFailureKind::Transient, format!("{error:#}")));
        }

        log_line(&format!(
            "[oryc-bridge] Connected {} (remote 127.0.0.1:{remote_port} -> local 127.0.0.1:{local_port})",
            spec.alias
        ));
        {
            let mut guard = state.lock().unwrap();
            guard.state = "connected".into();
            guard.remote_port = Some(remote_port);
            guard.detail.clear();
        }

        const CHECK_INTERVAL: Duration = Duration::from_secs(5);
        let mut next_check = Instant::now() + CHECK_INTERVAL;
        while !stop.load(Ordering::SeqCst) {
            if Instant::now() >= next_check {
                if !mux_ssh_check(spec, &mux_control) {
                    return Err((
                        SshFailureKind::Transient,
                        "SSH ControlMaster session closed".into(),
                    ));
                }
                next_check = Instant::now() + CHECK_INTERVAL;
            }
            thread::sleep(Duration::from_millis(200));
        }

        mux_ssh_cancel_forward(spec, &mux_control, remote_port, local_port);
        Ok(())
    }

    fn run_ssh_tunnel(
        spec: &TargetSpec,
        local_port: u16,
        token: &str,
        stop: &AtomicBool,
        state: &Mutex<SharedHostState>,
    ) -> std::result::Result<(), (SshFailureKind, String)> {
        {
            let mut guard = state.lock().unwrap();
            guard.state = "connecting".into();
            guard.remote_port = None;
            guard.detail.clear();
        }
        if spec.transport.is_mux() {
            return run_mux_tunnel(spec, local_port, token, stop, state);
        }
        let forward = format!("127.0.0.1:0:127.0.0.1:{local_port}");
        let mut command = Command::new(platform::SSH_BINARY);
        command
            .args([
                "-N",
                "-T",
                "-o",
                "BatchMode=yes",
                "-o",
                "ExitOnForwardFailure=yes",
                "-o",
                "LogLevel=INFO",
                "-o",
                "ServerAliveInterval=30",
                "-o",
                "ServerAliveCountMax=3",
                "-R",
                &forward,
                &spec.ssh_target,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        platform::configure_command(&mut command);
        let mut child = command.spawn().map_err(|e| {
            (
                SshFailureKind::Transient,
                format!("{} failed: {e}", spec.transport.label()),
            )
        })?;

        let stderr = child.stderr.take().ok_or_else(|| {
            let _ = child.kill();
            let _ = child.wait();
            (
                SshFailureKind::Transient,
                format!("Missing stderr pipe on {}", platform::SSH_BINARY),
            )
        })?;

        let (tx, rx) = mpsc::channel::<String>();
        let reader_thread = thread::spawn(move || {
            let reader = BufReader::new(stderr);
            for line in reader.lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });

        let result = monitor_tunnel(&mut child, &rx, spec, local_port, token, stop, state);
        let _ = child.kill();
        let _ = child.wait();
        let _ = reader_thread.join();
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn monitor_tunnel(
        child: &mut Child,
        rx: &mpsc::Receiver<String>,
        spec: &TargetSpec,
        local_port: u16,
        token: &str,
        stop: &AtomicBool,
        state: &Mutex<SharedHostState>,
    ) -> std::result::Result<(), (SshFailureKind, String)> {
        let mut last_error = String::new();
        let mut stderr_buf = String::new();
        let mut connected = false;
        let alloc_deadline = Instant::now() + Duration::from_secs(20);

        while !stop.load(Ordering::SeqCst) {
            while let Ok(line) = rx.try_recv() {
                if !connected && let Some(remote_port) = parse_allocated_port(&line) {
                    if let Err(error) = install_remote_bridge_files(spec, None, remote_port, token)
                    {
                        return Err((SshFailureKind::Transient, format!("{error:#}")));
                    }
                    connected = true;
                    log_line(&format!(
                        "[oryc-bridge] Connected {} (remote 127.0.0.1:{remote_port} -> local 127.0.0.1:{local_port})",
                        spec.alias
                    ));
                    let mut guard = state.lock().unwrap();
                    guard.state = "connected".into();
                    guard.remote_port = Some(remote_port);
                    guard.detail.clear();
                } else {
                    if !line.trim().is_empty() {
                        last_error = line.trim().to_owned();
                    }
                    stderr_buf.push_str(&line);
                    stderr_buf.push('\n');
                }
            }

            if let Ok(Some(status)) = child.try_wait() {
                let kind = bridge::classify_ssh_failure(&stderr_buf);
                let msg = if last_error.is_empty() {
                    format!("{} exited ({status})", spec.transport.label())
                } else {
                    last_error
                };
                return Err((kind, msg));
            }
            if !connected && Instant::now() >= alloc_deadline {
                return Err((
                    SshFailureKind::Transient,
                    "Timed out waiting for SSH reverse-forward port allocation".into(),
                ));
            }
            thread::sleep(Duration::from_millis(100));
        }
        Ok(())
    }

    fn spawn_host_worker(spec: TargetSpec, oryc_exe: PathBuf) -> WorkerHandle {
        let stop = Arc::new(AtomicBool::new(false));
        let retry_signal = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(SharedHostState::new(&spec)));

        let worker_spec = spec.clone();
        let worker_stop = stop.clone();
        let worker_retry = retry_signal.clone();
        let worker_state = state.clone();

        let thread = thread::spawn(move || {
            let token = bridge::generate_token();
            let listener = match TcpListener::bind("127.0.0.1:0") {
                Ok(listener) => listener,
                Err(error) => {
                    let mut guard = worker_state.lock().unwrap();
                    guard.state = "error".into();
                    guard.detail = format!("Could not bind loopback listener: {error}");
                    return;
                }
            };
            let local_port = match listener.local_addr() {
                Ok(addr) => addr.port(),
                Err(error) => {
                    let mut guard = worker_state.lock().unwrap();
                    guard.state = "error".into();
                    guard.detail = format!("Could not read local listener port: {error}");
                    return;
                }
            };
            let _ = listener.set_nonblocking(true);
            {
                let mut guard = worker_state.lock().unwrap();
                guard.local_port = Some(local_port);
            }

            let rpc_stop = worker_stop.clone();
            let rpc_alias = worker_spec.alias.clone();
            let rpc_token = token.clone();
            let rpc_thread = thread::spawn(move || {
                while !rpc_stop.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let _ = stream.set_nonblocking(false);
                            let alias = rpc_alias.clone();
                            let token = rpc_token.clone();
                            let exe = oryc_exe.clone();
                            thread::spawn(move || handle_rpc_client(stream, &alias, &token, &exe));
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(50));
                        }
                        Err(error) => {
                            log_line(&format!(
                                "[oryc-bridge] Accept error on {rpc_alias}: {error}"
                            ));
                            thread::sleep(Duration::from_millis(200));
                        }
                    }
                }
            });

            let mut backoff_secs = 5u64;
            while !worker_stop.load(Ordering::SeqCst) {
                match run_ssh_tunnel(
                    &worker_spec,
                    local_port,
                    &token,
                    &worker_stop,
                    &worker_state,
                ) {
                    Ok(()) => break,
                    Err((kind, detail)) => {
                        log_line(&format!("[oryc-bridge] {}: {detail}", worker_spec.alias));
                        let paused = matches!(
                            kind,
                            SshFailureKind::AuthFailed
                                | SshFailureKind::HostKeyFailed
                                | SshFailureKind::Unavailable
                        );
                        {
                            let mut guard = worker_state.lock().unwrap();
                            guard.remote_port = None;
                            guard.state = match kind {
                                SshFailureKind::AuthFailed => "auth_needed",
                                SshFailureKind::HostKeyFailed => "host_key_failed",
                                SshFailureKind::Unavailable => {
                                    platform::unavailable_state_name(&worker_spec.transport)
                                }
                                SshFailureKind::Transient => "reconnecting",
                            }
                            .into();
                            guard.detail = detail;
                        }
                        if paused {
                            while !worker_stop.load(Ordering::SeqCst)
                                && !worker_retry.swap(false, Ordering::SeqCst)
                            {
                                thread::sleep(Duration::from_millis(250));
                            }
                            backoff_secs = 5;
                        } else {
                            let wake_at = Instant::now() + Duration::from_secs(backoff_secs);
                            backoff_secs = (backoff_secs * 2).min(60);
                            while !worker_stop.load(Ordering::SeqCst)
                                && Instant::now() < wake_at
                                && !worker_retry.swap(false, Ordering::SeqCst)
                            {
                                thread::sleep(Duration::from_millis(250));
                            }
                        }
                    }
                }
            }

            let _ = rpc_thread.join();
        });

        WorkerHandle {
            spec,
            stop,
            retry_signal,
            state,
            thread: Some(thread),
        }
    }

    fn sync_workers(
        oryc_exe: &Path,
        workers: &mut HashMap<String, WorkerHandle>,
        include_herdr_machines: &mut bool,
        retry_paused: bool,
    ) {
        let Ok((herdr_enabled, specs)) = collect_targets() else {
            return;
        };
        *include_herdr_machines = herdr_enabled;
        let desired: HashSet<String> = specs.iter().map(|s| s.alias.clone()).collect();
        let existing: Vec<String> = workers.keys().cloned().collect();
        for alias in existing {
            if !desired.contains(&alias)
                && let Some(worker) = workers.remove(&alias)
            {
                worker.stop_and_join();
            }
        }
        for spec in specs {
            if let Some(worker) = workers.get(&spec.alias) {
                if worker.spec != spec {
                    let old = workers.remove(&spec.alias).unwrap();
                    old.stop_and_join();
                    workers.insert(
                        spec.alias.clone(),
                        spawn_host_worker(spec, oryc_exe.to_owned()),
                    );
                } else if retry_paused {
                    worker.retry_signal.store(true, Ordering::SeqCst);
                }
            } else {
                workers.insert(
                    spec.alias.clone(),
                    spawn_host_worker(spec, oryc_exe.to_owned()),
                );
            }
        }
    }

    fn handle_control(
        mut stream: TcpStream,
        control_token: &str,
        oryc_exe: &Path,
        workers: &mut HashMap<String, WorkerHandle>,
        include_herdr_machines: &mut bool,
        stop_daemon: &AtomicBool,
    ) {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
        let response = match stream.try_clone() {
            Ok(cloned) => {
                let mut reader = BufReader::new(cloned);
                match bridge::read_bounded_line(&mut reader, bridge::MAX_LINE_BYTES) {
                    Ok(line) => match serde_json::from_str::<ControlRequest>(&line) {
                        Ok(req) if bridge::constant_time_eq(&req.token, control_token) => match req
                            .command
                        {
                            ControlCommand::Status => ControlResponse {
                                ok: true,
                                status: Some(build_status(workers, *include_herdr_machines)),
                                error: String::new(),
                            },
                            ControlCommand::Reload => {
                                sync_workers(oryc_exe, workers, include_herdr_machines, true);
                                ControlResponse {
                                    ok: true,
                                    status: Some(build_status(workers, *include_herdr_machines)),
                                    error: String::new(),
                                }
                            }
                            ControlCommand::Stop => {
                                stop_daemon.store(true, Ordering::SeqCst);
                                ControlResponse {
                                    ok: true,
                                    status: None,
                                    error: String::new(),
                                }
                            }
                        },
                        Ok(_) => ControlResponse {
                            ok: false,
                            status: None,
                            error: "Unauthorized bridge control request".into(),
                        },
                        Err(error) => ControlResponse {
                            ok: false,
                            status: None,
                            error: format!("Invalid control request: {error}"),
                        },
                    },
                    Err(error) => ControlResponse {
                        ok: false,
                        status: None,
                        error: format!("{error:#}"),
                    },
                }
            }
            Err(error) => ControlResponse {
                ok: false,
                status: None,
                error: format!("{error}"),
            },
        };
        if let Ok(encoded) = serde_json::to_string(&response) {
            let _ = writeln!(stream, "{encoded}");
            let _ = stream.flush();
        }
    }

    fn build_status(
        workers: &HashMap<String, WorkerHandle>,
        include_herdr_machines: bool,
    ) -> DaemonStatus {
        let mut hosts: Vec<HostStatus> = workers
            .values()
            .map(|worker| worker.state.lock().unwrap().snapshot())
            .collect();
        hosts.sort_by(|a, b| a.alias.cmp(&b.alias));
        DaemonStatus {
            pid: std::process::id(),
            include_herdr_machines,
            hosts,
        }
    }

    pub fn run() -> Result<()> {
        let if_needed = std::env::args().any(|arg| arg == programs::IF_NEEDED);
        if if_needed && collect_targets()?.1.is_empty() {
            return Ok(());
        }
        let bridge_dir = bridge_dir()?;
        let Some(_lock) = acquire_daemon_lock(&bridge_dir)? else {
            return Ok(());
        };
        let stop_daemon = Arc::new(AtomicBool::new(false));
        let _guard = platform::install_process_guard(stop_daemon.clone());
        let oryc_exe = platform::resolve_sibling_oryc()?;

        let control_token = bridge::generate_token();
        let control_listener =
            TcpListener::bind("127.0.0.1:0").context("Could not bind local bridge control port")?;
        let control_port = control_listener.local_addr()?.port();
        let _ = control_listener.set_nonblocking(true);

        bridge::write_endpoint(
            &bridge_dir,
            &DaemonEndpoint {
                port: control_port,
                token: control_token.clone(),
                pid: std::process::id(),
            },
        )?;
        log_line(&format!(
            "[oryc-bridge] Daemon started (pid {}, control 127.0.0.1:{control_port})",
            std::process::id()
        ));

        let mut workers: HashMap<String, WorkerHandle> = HashMap::new();
        let mut include_herdr_machines = true;
        sync_workers(&oryc_exe, &mut workers, &mut include_herdr_machines, false);

        let mut next_resync = Instant::now() + Duration::from_secs(30);
        while !stop_daemon.load(Ordering::SeqCst) && !platform::poll_signal_stop() {
            match control_listener.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    handle_control(
                        stream,
                        &control_token,
                        &oryc_exe,
                        &mut workers,
                        &mut include_herdr_machines,
                        &stop_daemon,
                    );
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    if Instant::now() >= next_resync {
                        sync_workers(&oryc_exe, &mut workers, &mut include_herdr_machines, false);
                        next_resync = Instant::now() + Duration::from_secs(30);
                    }
                    thread::sleep(Duration::from_millis(100));
                }
                Err(error) => {
                    log_line(&format!("[oryc-bridge] Control accept error: {error}"));
                    thread::sleep(Duration::from_millis(250));
                }
            }
        }

        bridge::remove_endpoint(&bridge_dir);
        // Tell them all first, so that they close at the same time.
        for worker in workers.values() {
            worker.stop.store(true, Ordering::SeqCst);
        }
        for (_, worker) in workers {
            worker.stop_and_join();
        }
        log_line("[oryc-bridge] Daemon stopped");
        // On Windows, dropping the process guard ends this process.
        oryc_core::coverage::save();
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn extracts_only_enabled_safe_herdr_targets() {
            let json = br#"[
                {"id":"1","label":"prod","target":"build-server","enabled":true},
                {"id":"2","label":"off","target":"disabled-host","enabled":false},
                {"id":"3","label":"uri","target":"ssh://alice@devbox:2222","enabled":true},
                {"id":"4","label":"bad","target":"bad;rm -rf /","enabled":true}
            ]"#;
            let specs = extract_herdr_targets(json);
            assert_eq!(
                specs,
                vec![
                    TargetSpec {
                        alias: "build-server".into(),
                        ssh_target: "build-server".into(),
                        source: "herdr".into(),
                        transport: HostTransport::Ssh,
                    },
                    TargetSpec {
                        alias: "devbox".into(),
                        ssh_target: "ssh://alice@devbox:2222".into(),
                        source: "herdr".into(),
                        transport: HostTransport::Ssh,
                    },
                ]
            );
        }

        #[test]
        fn parses_allocated_remote_forward_port() {
            assert_eq!(
                parse_allocated_port("Allocated port 38251 for remote forward to 127.0.0.1:57696"),
                Some(38251)
            );
            assert_eq!(
                parse_allocated_port(
                    "Allocated port 41234 for mux remote forward to 127.0.0.1:50000"
                ),
                Some(41234)
            );
            assert_eq!(parse_allocated_port("Permission denied"), None);
        }

        #[test]
        fn parses_mux_forward_port_from_stdout_or_stderr() {
            assert_eq!(parse_mux_forward_port("37627\n", ""), Some(37627));
            assert_eq!(
                parse_mux_forward_port(
                    "",
                    "Allocated port 38251 for remote forward to 127.0.0.1:57696\n"
                ),
                Some(38251)
            );
            assert_eq!(parse_mux_forward_port("0\n", ""), None);
            assert_eq!(parse_mux_forward_port("", "Permission denied\n"), None);
        }
    }
}
