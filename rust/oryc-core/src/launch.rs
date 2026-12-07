use crate::Target;
use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};
use std::path::Path;

pub fn canonicalize_target(target: &mut Target) {
    if let Target::Local { path } = target
        && let Ok(canonical) = std::fs::canonicalize(&*path)
    {
        *path = canonical.to_string_lossy().into_owned();
    }
}

/// Deterministic CLI/control ID for an unnamed open target (first 10 hex chars of SHA-256).
pub fn target_id(target: &Target) -> String {
    let mut normalized = target.clone();
    canonicalize_target(&mut normalized);
    let mut hasher = Sha256::new();
    match &normalized {
        Target::Local { path } => {
            hasher.update(b"local\0");
            hasher.update(path.as_bytes());
        }
        Target::Remote {
            host,
            path,
            user,
            port,
        } => {
            hasher.update(b"remote\0");
            hasher.update(host.as_bytes());
            hasher.update(b"\0");
            if let Some(user) = user {
                hasher.update(user.as_bytes());
            }
            hasher.update(b"\0");
            if let Some(port) = port {
                hasher.update(port.to_le_bytes());
            }
            hasher.update(b"\0");
            hasher.update(path.as_bytes());
        }
    }
    let digest = hasher.finalize();
    format!(
        "{:02x}{:02x}{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2], digest[3], digest[4]
    )
}

pub fn parse(value: &str, cwd: &Path) -> Result<Target> {
    ensure!(
        !value.contains(['\0', '\n', '\r']),
        "Invalid document argument"
    );
    let drive = value.as_bytes().get(1) == Some(&b':') && value.as_bytes()[0].is_ascii_alphabetic();
    if !drive
        && !value.starts_with("\\\\")
        && let Some((host, path)) = value.split_once(":/")
    {
        validate_host(host)?;
        return Ok(Target::Remote {
            host: host.into(),
            path: format!("/{path}"),
            user: None,
            port: None,
        });
    }
    let path = Path::new(value);
    let absolute = if path.is_absolute() || drive {
        path.to_owned()
    } else {
        cwd.join(path)
    };
    Ok(Target::Local {
        path: absolute.to_string_lossy().into_owned(),
    })
}
pub fn validate_host(host: &str) -> Result<()> {
    ensure!(
        !host.is_empty()
            && !host.starts_with('-')
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ".-_@".contains(c)),
        "Use a hostname or SSH alias, not a shell command"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn launch_routing() {
        assert!(matches!(
            parse("iit-ares:/home/a b/main.pdf", Path::new("C:/repo")).unwrap(),
            Target::Remote { .. }
        ));
        assert!(matches!(
            parse("C:\\papers\\main.pdf", Path::new("C:/repo")).unwrap(),
            Target::Local { .. }
        ));
        assert!(parse("bad;touch:/tmp/a.pdf", Path::new(".")).is_err());
        assert!(
            matches!(parse("notes.pdf", Path::new("C:/repo")).unwrap(), Target::Local{path} if path.contains("repo"))
        );
    }

    #[test]
    fn target_id_is_deterministic_hex_and_distinct_per_target() {
        let a = Target::Remote {
            host: "devbox".into(),
            path: "/work/a.pdf".into(),
            user: None,
            port: None,
        };
        let b = Target::Remote {
            host: "devbox".into(),
            path: "/work/b.pdf".into(),
            user: None,
            port: None,
        };
        let id_a = target_id(&a);
        assert_eq!(id_a.len(), 10);
        assert!(
            id_a.bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        );
        assert_eq!(id_a, target_id(&a));
        assert_ne!(id_a, target_id(&b));
    }

    #[test]
    fn target_id_canonicalizes_equivalent_local_paths() {
        let root = tempfile::tempdir().unwrap();
        let nested = root.path().join("sub");
        std::fs::create_dir_all(&nested).unwrap();
        let file = root.path().join("paper.pdf");
        std::fs::write(&file, b"%PDF-1.4").unwrap();

        let direct = parse("paper.pdf", root.path()).unwrap();
        let relative = parse("./sub/../paper.pdf", root.path()).unwrap();
        assert_eq!(target_id(&direct), target_id(&relative));
    }
}
