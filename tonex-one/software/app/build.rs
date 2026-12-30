//! Stamps the build with its git position (`TONEX_BUILD`) and links the ToneX One icon on Windows.

use std::path::Path;
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn watch_if_exists(path: &Path) {
    if path.is_file() {
        println!("cargo:rerun-if-changed={}", path.display());
    }
}

fn watch_git_path(name: &str) -> Option<String> {
    let path_str = git(&["rev-parse", "--git-path", name])?;
    watch_if_exists(Path::new(&path_str));
    Some(path_str)
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if let Some(head_str) = watch_git_path("HEAD") {
        watch_git_path("index");
        if let Ok(head_contents) = std::fs::read_to_string(&head_str) {
            if let Some(ref_name) = head_contents.trim().strip_prefix("ref: ") {
                let ref_exists = git(&["rev-parse", "--git-path", ref_name.trim()])
                    .is_some_and(|p| {
                        let ref_path = Path::new(&p);
                        if ref_path.is_file() {
                            watch_if_exists(ref_path);
                            true
                        } else {
                            false
                        }
                    });
                if !ref_exists {
                    watch_git_path("packed-refs");
                }
            }
        }
    }
    let build = match (git(&["rev-list", "--count", "HEAD"]), git(&["rev-parse", "--short", "HEAD"])) {
        (Some(n), Some(hash)) => {
            let dirty = git(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty());
            format!("build {n} · {hash}{}", if dirty { "+" } else { "" })
        }
        _ => "local".to_string(),
    };
    println!("cargo:rustc-env=TONEX_BUILD={build}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=app.rc");
        println!("cargo:rerun-if-changed=../assets/logo/app.ico");
        embed_resource::compile("app.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("linking ToneX One app icon");
    }
}
