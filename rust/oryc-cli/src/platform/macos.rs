use anyhow::{Context, Result, bail, ensure};
use oryc_core::bridge;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub use super::unix::*;

pub const BRIDGE_SUBCOMMANDS_USAGE: &str = "start | stop | status [--json] | reload | list | add HOST [--openssh] | reconnect HOST [--openssh] | remove HOST | herdr-sync on|off | autostart on|off|status";

const LAUNCH_AGENT_LABEL: &str = "app.oryc.bridge";

fn launch_agent_plist_path() -> Result<PathBuf> {
    let home = dirs::home_dir().context("Could not find user home directory")?;
    Ok(home
        .join("Library")
        .join("LaunchAgents")
        .join(format!("{LAUNCH_AGENT_LABEL}.plist")))
}

fn current_uid() -> Result<String> {
    let output = Command::new("id")
        .arg("-u")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .context("Could not determine current user ID")?;
    ensure!(output.status.success(), "id -u failed");
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn render_launch_agent_plist(bridge_exe: &Path) -> String {
    let exe = xml_escape(&bridge_exe.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{LAUNCH_AGENT_LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{exe}</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <dict>
    <key>SuccessfulExit</key>
    <false/>
  </dict>
</dict>
</plist>
"#
    )
}

fn launchctl_bootout(uid: &str, plist: &Path) {
    let domain = format!("gui/{uid}");
    let _ = Command::new("launchctl")
        .args(["bootout", &domain])
        .arg(plist)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

pub fn handle_bridge_extra(args: &[String], bridge_dir: &Path) -> Option<Result<()>> {
    let [sub, rest @ ..] = args else {
        return None;
    };
    if sub != "autostart" {
        return None;
    }
    Some(run_autostart(rest, bridge_dir))
}

fn run_autostart(args: &[String], bridge_dir: &Path) -> Result<()> {
    let plist = launch_agent_plist_path()?;
    match args {
        [mode] if mode == "on" => {
            let bridge_exe = if let Some(path) = std::env::var_os("ORYC_BRIDGE_PATH") {
                PathBuf::from(path)
            } else {
                resolve_sibling_exe(BRIDGE_BINARY)?
            };
            ensure!(
                bridge_exe.is_file(),
                "Bridge executable not found at {}. Install Oryc or build oryc-bridge.",
                bridge_exe.display()
            );
            if let Some(parent) = plist.parent() {
                fs::create_dir_all(parent)?;
            }
            let uid = current_uid()?;
            launchctl_bootout(&uid, &plist);
            fs::write(&plist, render_launch_agent_plist(&bridge_exe))?;
            let domain = format!("gui/{uid}");
            let output = Command::new("launchctl")
                .args(["bootstrap", &domain])
                .arg(&plist)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()
                .context("Failed to run launchctl bootstrap")?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                bail!(
                    "Could not load LaunchAgent {}: {}",
                    plist.display(),
                    if stderr.is_empty() {
                        format!("exit {}", output.status)
                    } else {
                        stderr
                    }
                );
            }
            println!("Oryc bridge autostart enabled ({}).", plist.display());
            Ok(())
        }
        [mode] if mode == "off" => {
            let uid = current_uid()?;
            launchctl_bootout(&uid, &plist);
            if plist.exists() {
                fs::remove_file(&plist)?;
            }
            if let Some(endpoint) = bridge::load_endpoint(bridge_dir)? {
                let _ = bridge::send_control(&endpoint, bridge::ControlCommand::Stop);
            }
            println!("Oryc bridge autostart disabled.");
            Ok(())
        }
        [mode] if mode == "status" => {
            if plist.is_file() {
                println!("Oryc bridge autostart: on ({})", plist.display());
            } else {
                println!("Oryc bridge autostart: off");
            }
            Ok(())
        }
        _ => bail!("Usage: oryc bridge autostart (on | off | status)"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_valid_launch_agent_plist() {
        let plist = render_launch_agent_plist(Path::new(
            "/Applications/Oryc.app/Contents/MacOS/oryc-bridge",
        ));
        assert!(plist.contains("<string>app.oryc.bridge</string>"));
        assert!(
            plist.contains("<string>/Applications/Oryc.app/Contents/MacOS/oryc-bridge</string>")
        );
        assert!(plist.contains("<key>RunAtLoad</key>"));
    }
}
