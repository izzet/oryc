use crate::Store;
use anyhow::{Result, ensure};
use std::{io::Write, path::Path};

pub fn load(path: &Path) -> Result<Store> {
    if !path.exists() {
        return Ok(Store::default());
    }
    let store: Store = serde_json::from_slice(&std::fs::read(path)?)?;
    ensure!(
        store.schema_version == 1,
        "Unsupported settings schema; existing settings have not been overwritten"
    );
    Ok(store)
}
pub fn save(path: &Path, store: &Store) -> Result<()> {
    let dir = path.parent().unwrap();
    std::fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(&serde_json::to_vec_pretty(store)?)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

/// Serialize a read-modify-replace transaction across independent preview processes.
pub fn update(path: &Path, mutate: impl FnOnce(&mut Store)) -> Result<Store> {
    update_if(path, |store| {
        mutate(store);
        true
    })
}

/// Like [`update`], but skips writing and fsyncing when `mutate` reports no change.
pub fn update_if(path: &Path, mutate: impl FnOnce(&mut Store) -> bool) -> Result<Store> {
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path.with_extension("lock"))?;
    lock.lock()?;
    let mut store = load(path)?;
    if mutate(&mut store) {
        save(path, &store)?;
    }
    Ok(store)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn atomic_replace_roundtrip() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("state.json");
        let mut store = Store::default();
        save(&path, &store).unwrap();
        store.settings.poll_ms = 2000;
        save(&path, &store).unwrap();
        assert_eq!(load(&path).unwrap().settings.poll_ms, 2000);
        assert!(!std::fs::read_to_string(path).unwrap().contains("password"));
    }
    #[test]
    fn concurrent_updates_do_not_lose_other_windows_changes() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("state.json");
        let workers: Vec<_> = (0..8)
            .map(|_| {
                let path = path.clone();
                std::thread::spawn(move || {
                    for _ in 0..10 {
                        update(&path, |s| s.settings.max_mb += 1).unwrap();
                    }
                })
            })
            .collect();
        for worker in workers {
            worker.join().unwrap();
        }
        assert_eq!(load(&path).unwrap().settings.max_mb, 330);
    }
}
