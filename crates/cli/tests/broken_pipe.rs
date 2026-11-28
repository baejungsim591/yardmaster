//! `yardmaster settings | head` style use: the reader of stdout goes away before the
//! program has printed. That must end quietly with exit code 0, not a panic.

#![cfg(unix)]

use std::process::{Command, Stdio};

#[test]
fn a_closed_stdout_pipe_ends_quietly() {
    let dir = std::env::temp_dir().join(format!("ym-cli-pipe-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_yardmaster"))
        .arg("settings")
        .env("YARDMASTER_CONFIG_DIR", &dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Close the read end before the program writes (it takes a moment to start).
    drop(child.stdout.take());
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!stderr.contains("panicked"), "{stderr}");
    assert_eq!(output.status.code(), Some(0), "{stderr}");
}
