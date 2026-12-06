//! Shared filesystem locations for Oryc user data and ephemeral runtime state.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

const DOT_DIR: &str = ".oryc";
const INSTALL_DIR: &str = "Oryc";
const RUNTIME_DIR: &str = "runtime";

fn test_data_dir() -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("ORYC_TEST_DATA_DIR")
        && !path.is_empty()
    {
        return Some(PathBuf::from(path));
    }
    None
}

pub fn resolve_home_dir(
    system_home: Option<&Path>,
    test_override: Option<&Path>,
) -> Result<PathBuf> {
    if let Some(dir) = test_override {
        return Ok(dir.join("home"));
    }
    Ok(system_home
        .context("Could not find user home directory")?
        .join(DOT_DIR))
}

pub fn resolve_runtime_dir(
    local_data: Option<&Path>,
    test_override: Option<&Path>,
) -> Result<PathBuf> {
    if let Some(dir) = test_override {
        return Ok(dir.join(RUNTIME_DIR));
    }
    Ok(local_data
        .context("Could not find local application data directory")?
        .join(INSTALL_DIR)
        .join(RUNTIME_DIR))
}

/// Returns `~/.oryc` for durable user preferences, SSH trust, hosts, and agent files.
pub fn home_dir() -> Result<PathBuf> {
    let override_dir = test_data_dir();
    resolve_home_dir(dirs::home_dir().as_deref(), override_dir.as_deref())
}

/// Returns `%LOCALAPPDATA%\Oryc\runtime` (or local data equivalent) for caches, IPC locks, and daemon runtime state.
pub fn runtime_dir() -> Result<PathBuf> {
    let override_dir = test_data_dir();
    resolve_runtime_dir(dirs::data_local_dir().as_deref(), override_dir.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_default_home_and_runtime_paths() {
        let home = Path::new("/users/alice");
        let local = Path::new("/users/alice/appdata-local");
        assert_eq!(
            resolve_home_dir(Some(home), None).unwrap(),
            home.join(".oryc")
        );
        assert_eq!(
            resolve_runtime_dir(Some(local), None).unwrap(),
            local.join("Oryc").join("runtime")
        );
    }

    #[test]
    fn test_override_isolates_both_home_and_runtime() {
        let override_dir = Path::new("/tmp/oryc-e2e");
        let home = Path::new("/users/alice");
        let local = Path::new("/users/alice/appdata-local");
        assert_eq!(
            resolve_home_dir(Some(home), Some(override_dir)).unwrap(),
            override_dir.join("home")
        );
        assert_eq!(
            resolve_runtime_dir(Some(local), Some(override_dir)).unwrap(),
            override_dir.join("runtime")
        );
    }

    #[test]
    fn errors_when_system_directory_is_missing_without_override() {
        assert!(resolve_home_dir(None, None).is_err());
        assert!(resolve_runtime_dir(None, None).is_err());
    }
}
