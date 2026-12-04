use crate::Target;
use anyhow::{Result, ensure};
use std::path::Path;

pub const NEW_WINDOW: &str = "--new-window";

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
}
