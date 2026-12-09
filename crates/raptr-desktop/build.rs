//! Reads `tauri.conf.json` and `capabilities/`, and embeds the icons and Windows resources.
//! Also records the commit the app is built from, for the About panel.

use std::process::Command;

fn main() {
    let commit = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if let Some(commit) = commit {
        println!("cargo:rustc-env=RAPTR_COMMIT={commit}");
    }
    // Rebuild when the commit changes: git's own paths, which also work in a worktree
    // (where .git is a file).
    for path in ["HEAD", "refs/heads"] {
        let found = Command::new("git")
            .args(["rev-parse", "--git-path", path])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| std::path::PathBuf::from(s.trim()))
            .filter(|p| p.exists());
        if let Some(p) = found {
            println!("cargo:rerun-if-changed={}", p.display());
        }
    }
    tauri_build::build();
}
