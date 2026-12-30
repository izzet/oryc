use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn git(repo_root: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(repo_root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .args(["-c", "safe.directory=*"])
        .args(args);
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    Some(text.trim().to_owned())
}

fn resolve_git_dir(repo_root: &Path) -> Option<PathBuf> {
    let dot_git = repo_root.join(".git");
    if dot_git.is_dir() {
        return Some(dot_git);
    }
    let content = fs::read_to_string(&dot_git).ok()?;
    let gitdir = content.trim().strip_prefix("gitdir:")?.trim();
    let path = PathBuf::from(gitdir);
    Some(if path.is_absolute() {
        path
    } else {
        repo_root.join(path)
    })
}

fn watch_git_head(repo_root: &Path) {
    let Some(git_dir) = resolve_git_dir(repo_root) else {
        return;
    };
    let head = git_dir.join("HEAD");
    if head.is_file() {
        println!("cargo:rerun-if-changed={}", head.display());
        if let Ok(content) = fs::read_to_string(&head)
            && let Some(reference) = content.trim().strip_prefix("ref:")
        {
            let reference = reference.trim();
            let ref_path = git_dir.join(reference);
            if ref_path.is_file() {
                println!("cargo:rerun-if-changed={}", ref_path.display());
            } else {
                let packed = git_dir.join("packed-refs");
                if packed.is_file() {
                    println!("cargo:rerun-if-changed={}", packed.display());
                }
            }
        }
    }
}

fn main() {
    println!("cargo::rustc-check-cfg=cfg(coverage)");
    println!("cargo:rerun-if-env-changed=ORYC_GIT_SHA");
    println!("cargo:rerun-if-env-changed=ORYC_GIT_DIRTY");
    println!("cargo:rerun-if-env-changed=ORYC_BUILD_DATE");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let repo_root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .unwrap_or(&manifest_dir);

    watch_git_head(repo_root);

    let sha = env::var("ORYC_GIT_SHA")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| git(repo_root, &["rev-parse", "--short=7", "HEAD"]))
        .unwrap_or_default();

    let dirty = env::var("ORYC_GIT_DIRTY")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            git(
                repo_root,
                &["status", "--porcelain", "--untracked-files=no"],
            )
            .map(|out| if out.is_empty() { "false" } else { "true" }.to_owned())
        })
        .unwrap_or_else(|| "false".to_owned());

    let date = env::var("ORYC_BUILD_DATE")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| git(repo_root, &["show", "-s", "--format=%cs", "HEAD"]))
        .unwrap_or_default();

    println!("cargo:rustc-env=ORYC_GIT_SHA={sha}");
    println!("cargo:rustc-env=ORYC_GIT_DIRTY={dirty}");
    println!("cargo:rustc-env=ORYC_BUILD_DATE={date}");
}
