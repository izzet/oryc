use anyhow::{Context, Result, bail};
use oryc_core::{bridge, paths};
use std::path::PathBuf;

pub const BRIDGE_SUBCOMMANDS_USAGE: &str = "start | stop | status [--json] | reload | list | add HOST | reconnect HOST | remove HOST | herdr-sync on|off";

pub fn run_remote_client(args: Vec<String>) -> Result<()> {
    if matches!(args.first().map(String::as_str), Some("bridge")) {
        bail!("oryc bridge must run on the desktop host displaying Oryc");
    }
    if matches!(args.first().map(String::as_str), Some("export")) {
        bail!("oryc export must run on the desktop host displaying Oryc");
    }
    let config = load_bridge_config()?;
    let cwd = std::env::current_dir()
        .ok()
        .map(|path| path.to_string_lossy().into_owned());
    let response = bridge::send_request(
        &config,
        &bridge::BridgeRequest {
            token: config.token.clone(),
            args,
            cwd,
        },
    )?;
    if !response.stdout.is_empty() {
        print!("{}", response.stdout);
    }
    if !response.stderr.is_empty() {
        eprint!("{}", response.stderr);
    }
    if !response.ok {
        std::process::exit(if response.exit_code == 0 {
            1
        } else {
            response.exit_code
        });
    }
    Ok(())
}

fn load_bridge_config() -> Result<bridge::BridgeConfig> {
    if let Ok(path) = std::env::var("ORYC_BRIDGE_CONFIG")
        && !path.is_empty()
    {
        let raw = std::fs::read_to_string(&path)
            .with_context(|| format!("Could not read Oryc bridge config at {path}"))?;
        return Ok(serde_json::from_str(&raw)?);
    }
    if let (Ok(addr), Ok(token)) = (
        std::env::var("ORYC_BRIDGE_ADDR"),
        std::env::var("ORYC_BRIDGE_TOKEN"),
    ) && !addr.is_empty()
        && !token.is_empty()
    {
        return Ok(bridge::BridgeConfig { addr, token });
    }

    let mut candidates = Vec::new();
    if let Ok(home_dir) = paths::home_dir() {
        candidates.push(home_dir.join("bridge.json"));
    }
    if let Some(xdg_config_dir) = std::env::var_os("XDG_CONFIG_HOME") {
        candidates.push(
            PathBuf::from(xdg_config_dir)
                .join("oryc")
                .join("bridge.json"),
        );
    }
    if let Some(home_dir) = dirs::home_dir() {
        candidates.push(home_dir.join(".config").join("oryc").join("bridge.json"));
    }
    if let Some(config_dir) = dirs::config_dir() {
        candidates.push(config_dir.join("oryc").join("bridge.json"));
    }
    for path in &candidates {
        if path.is_file() {
            let raw = std::fs::read_to_string(path).with_context(|| {
                format!("Could not read Oryc bridge config at {}", path.display())
            })?;
            return Ok(serde_json::from_str(&raw)?);
        }
    }
    bail!(
        "No Oryc bridge configured. Start the Oryc bridge on your desktop or set ORYC_BRIDGE_ADDR and ORYC_BRIDGE_TOKEN."
    );
}
