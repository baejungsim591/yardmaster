//! Build script: embeds the Tauri config, the short git hash shown in Settings, and, on
//! Windows, the app icon.
fn main() {
    // `YARDMASTER_GIT_HASH` is "unknown" when git or the repository is missing.
    let hash = git(&["rev-parse", "--short", "HEAD"]).unwrap_or_else(|| "unknown".to_owned());
    println!("cargo:rustc-env=YARDMASTER_GIT_HASH={hash}");
    // Rebuild when HEAD moves: a commit changes the branch ref, not `HEAD` itself, and
    // in a worktree neither lives under `../../.git`, so ask git for the paths.
    let mut watch = vec!["HEAD".to_owned(), "packed-refs".to_owned()];
    if let Some(branch) = git(&["symbolic-ref", "-q", "HEAD"]) {
        watch.push(branch);
    }
    for name in watch {
        // A missing file would make cargo rerun this script on every build.
        if let Some(path) =
            git(&["rev-parse", "--git-path", &name]).filter(|p| std::path::Path::new(p).exists())
        {
            println!("cargo:rerun-if-changed={path}");
        }
    }
    tauri_build::build();
}

/// One trimmed line of `git <args>` output, or `None` when git is missing or fails.
fn git(args: &[&str]) -> Option<String> {
    std::process::Command::new("git")
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}
