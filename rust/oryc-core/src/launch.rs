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

const CROCKFORD_B32: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
const SLUG_MAX_LEN: usize = 8;

fn target_slug(path: &str) -> String {
    let filename = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let slug: String = filename
        .bytes()
        .filter(|byte| byte.is_ascii_alphanumeric())
        .take(SLUG_MAX_LEN)
        .map(|byte| byte.to_ascii_lowercase() as char)
        .collect();
    if slug.is_empty() { "doc".into() } else { slug }
}

fn encode_crockford_b32(mut value: u64) -> String {
    let mut buf = [0u8; 13];
    for slot in buf.iter_mut().rev() {
        *slot = CROCKFORD_B32[(value & 0x1f) as usize];
        value >>= 5;
    }
    String::from_utf8(buf.to_vec()).expect("ASCII Crockford Base32")
}

/// Canonical 256-bit SHA-256 digest identifying a normalized document target.
pub fn target_digest(target: &Target) -> [u8; 32] {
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
    hasher.finalize().into()
}

/// Deterministic CLI/control ID: `<slug>-<13-char Crockford Base32 of 64-bit SHA-256>`.
pub fn target_id(target: &Target) -> String {
    let mut normalized = target.clone();
    canonicalize_target(&mut normalized);
    let digest = target_digest(&normalized);
    let bits = u64::from_be_bytes(digest[..8].try_into().expect("SHA-256 has 8+ bytes"));
    let slug = target_slug(normalized.path());
    format!("{slug}-{}", encode_crockford_b32(bits))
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
    fn target_id_uses_slug_and_crockford_base32_hash() {
        let a = Target::Remote {
            host: "devbox".into(),
            path: "/work/FLOWS.md".into(),
            user: None,
            port: None,
        };
        let b = Target::Remote {
            host: "devbox".into(),
            path: "/work/b.pdf".into(),
            user: None,
            port: None,
        };
        let non_ascii_ext = Target::Remote {
            host: "devbox".into(),
            path: "/work/文档.png".into(),
            user: None,
            port: None,
        };
        let non_ascii_only = Target::Remote {
            host: "devbox".into(),
            path: "/work/文档".into(),
            user: None,
            port: None,
        };
        let id_a = target_id(&a);
        let (slug_a, hash_a) = id_a.split_once('-').unwrap();
        assert_eq!(slug_a, "flowsmd");
        assert_eq!(hash_a.len(), 13);
        assert!(hash_a.bytes().all(|byte| CROCKFORD_B32.contains(&byte)));
        assert_eq!(id_a, target_id(&a));
        assert_ne!(id_a, target_id(&b));
        assert!(target_id(&non_ascii_ext).starts_with("png-"));
        assert!(target_id(&non_ascii_only).starts_with("doc-"));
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
