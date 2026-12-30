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
    user_home_dir: Option<&Path>,
    test_data_dir: Option<&Path>,
) -> Result<PathBuf> {
    if let Some(dir) = test_data_dir {
        return Ok(dir.join("home"));
    }
    Ok(user_home_dir
        .context("Could not find user home directory")?
        .join(DOT_DIR))
}

pub fn resolve_runtime_dir(
    local_data_dir: Option<&Path>,
    test_data_dir: Option<&Path>,
) -> Result<PathBuf> {
    if let Some(dir) = test_data_dir {
        return Ok(dir.join(RUNTIME_DIR));
    }
    Ok(local_data_dir
        .context("Could not find local application data directory")?
        .join(INSTALL_DIR)
        .join(RUNTIME_DIR))
}

/// Returns `~/.oryc` for durable user preferences, SSH trust, hosts, and agent files.
pub fn home_dir() -> Result<PathBuf> {
    let test_data_dir = test_data_dir();
    resolve_home_dir(dirs::home_dir().as_deref(), test_data_dir.as_deref())
}

/// Returns `%LOCALAPPDATA%\Oryc\runtime` on Windows, `~/Library/Application Support/Oryc/runtime` on macOS, or the local data equivalent for caches, IPC locks, and daemon runtime state.
pub fn runtime_dir() -> Result<PathBuf> {
    let test_data_dir = test_data_dir();
    resolve_runtime_dir(dirs::data_local_dir().as_deref(), test_data_dir.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_default_home_and_runtime_paths() {
        let user_home_dir = Path::new("/users/alice");
        let local_data_dir = Path::new("/users/alice/appdata-local");
        assert_eq!(
            resolve_home_dir(Some(user_home_dir), None).unwrap(),
            user_home_dir.join(".oryc")
        );
        assert_eq!(
            resolve_runtime_dir(Some(local_data_dir), None).unwrap(),
            local_data_dir.join("Oryc").join("runtime")
        );
    }

    #[test]
    fn test_override_isolates_both_home_and_runtime() {
        let test_data_dir = Path::new("/tmp/oryc-e2e");
        let user_home_dir = Path::new("/users/alice");
        let local_data_dir = Path::new("/users/alice/appdata-local");
        assert_eq!(
            resolve_home_dir(Some(user_home_dir), Some(test_data_dir)).unwrap(),
            test_data_dir.join("home")
        );
        assert_eq!(
            resolve_runtime_dir(Some(local_data_dir), Some(test_data_dir)).unwrap(),
            test_data_dir.join("runtime")
        );
    }

    #[test]
    fn errors_when_system_directory_is_missing_without_override() {
        assert!(resolve_home_dir(None, None).is_err());
        assert!(resolve_runtime_dir(None, None).is_err());
    }
}
