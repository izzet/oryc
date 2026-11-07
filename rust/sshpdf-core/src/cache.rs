use anyhow::Result;
use std::{
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
};

pub struct Cache {
    pub path: PathBuf,
    lease: Option<File>,
    root: PathBuf,
}
impl Cache {
    pub fn new(root: &Path) -> Result<Self> {
        std::fs::create_dir_all(root)?;
        let root = root.canonicalize()?;
        let cleanup = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(root.join("cleanup.lock"))?;
        cleanup.lock()?;
        for entry in std::fs::read_dir(&root)?.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !name
                .strip_prefix("session-")
                .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
                || entry.file_type()?.is_symlink()
            {
                continue;
            }
            // Only a direct, resolved child of our cache directory can be removed.
            if !path
                .canonicalize()
                .is_ok_and(|p| p.parent() == Some(root.as_path()))
            {
                continue;
            }
            if let Ok(lease) = OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(path.join("lease"))
            {
                if lease.try_lock().is_ok() {
                    drop(lease);
                    let _ = std::fs::remove_dir_all(path);
                }
            }
        }
        let path = root.join(format!("session-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&path)?;
        let lease = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path.join("lease"))?;
        lease.lock()?;
        Ok(Self {
            path,
            lease: Some(lease),
            root,
        })
    }
}
impl Drop for Cache {
    fn drop(&mut self) {
        drop(self.lease.take());
        if self
            .path
            .canonicalize()
            .is_ok_and(|p| p.parent() == Some(self.root.as_path()))
        {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cleanup_preserves_other_live_windows() {
        let root = tempfile::tempdir().unwrap();
        let first = Cache::new(root.path()).unwrap();
        std::fs::write(first.path.join("pdf"), b"private").unwrap();
        let second = Cache::new(root.path()).unwrap();
        assert!(first.path.join("pdf").exists());
        drop(second);
        assert!(first.path.exists());
        let path = first.path.clone();
        drop(first);
        assert!(!path.exists());
    }
}
