//! Gemini's quota while the Gemini app is closed: the `agy` CLI that ships inside the
//! app (`Gemini.app/Contents/Helpers/agy`) prints the same quota summary the app's
//! agent server answers, with `agy -p /usage --output-format json` (CodexBar, MIT,
//! ideas only: `AntigravityProviderDescriptor.swift`, `AntigravityQuotaSummaryParser`;
//! no code copied).
//!
//! The run is the user's choice (Settings → Limits, off by default) and is kept small:
//! - `/usage` is a local slash command; no prompt reaches a model.
//! - The working folder is Yardmaster's own `data_dir()/gemini-probe`, stdin is empty,
//!   and `AGY_CLI_DISABLE_AUTO_UPDATE=true` stops a background update.
//! - `open`, `xdg-open`, and `BROWSER` point at a stub that exits 1, so a failed silent
//!   sign-in cannot open a browser; the user signs in by running `agy` themselves.
//! - At most [`TIMEOUT`]; our own child is then ended by handle ([`std::process::Child::kill`]),
//!   never by pid. Output is capped at [`MAX_OUTPUT`]; stderr is never shown (it may
//!   name the account).
//! - Nothing is written to agy's files by Yardmaster; agy keeps its own sign-in and
//!   logs under `~/.gemini/antigravity-cli`.

#[cfg(unix)]
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long one `agy` run may take before it is stopped.
pub const TIMEOUT: Duration = Duration::from_secs(90);
/// The most output kept from one run.
#[cfg_attr(not(unix), allow(dead_code))] // only the Unix runner reads output
const MAX_OUTPUT: usize = 1024 * 1024;

/// What `agy` answered, or why there is nothing to parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AgyOutcome {
    /// Its standard output (JSON when it worked).
    #[cfg_attr(not(unix), allow(dead_code))] // only the Unix runner and tests build it
    Output(Vec<u8>),
    /// It could not be started, timed out, or the platform has no stub for `open`.
    Failed(String),
}

/// Runs `agy` once; tests use a fake.
pub(crate) trait AgyRunner {
    fn run(&self, agy: &Path, probe_dir: &Path) -> AgyOutcome;
}

/// The real runner.
pub(crate) struct RealAgy;

impl AgyRunner for RealAgy {
    fn run(&self, agy: &Path, probe_dir: &Path) -> AgyOutcome {
        run_agy(agy, probe_dir)
    }
}

/// Where the `agy` runs happen: `gemini-probe` under Yardmaster's data directory.
#[must_use]
pub fn probe_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("gemini-probe")
}

/// The `agy` binary: the one inside the Gemini app first (`/Applications` or
/// `~/Applications`), else one on `PATH` or in Homebrew's folders.
#[must_use]
pub fn find_agy(home: &Path) -> Option<PathBuf> {
    let bundled = [PathBuf::from("/Applications"), home.join("Applications")]
        .into_iter()
        .map(|apps| apps.join("Gemini.app/Contents/Helpers/agy"));
    bundled
        .filter(|_| cfg!(target_os = "macos"))
        .find(|p| is_program(p))
        .or_else(|| crate::write::cli::find("agy", home))
}

#[cfg(unix)]
fn is_program(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_program(path: &Path) -> bool {
    path.is_file()
}

/// One run of `agy -p /usage --output-format json` in `probe_dir`.
#[cfg(unix)]
fn run_agy(agy: &Path, probe_dir: &Path) -> AgyOutcome {
    use std::process::{Command, Stdio};
    use std::time::Instant;

    let stubs = match open_stubs(probe_dir) {
        Ok(dir) => dir,
        Err(e) => return AgyOutcome::Failed(format!("could not prepare the probe folder ({e})")),
    };
    let mut path = std::ffi::OsString::from(stubs.as_os_str());
    path.push(":");
    path.push(crate::write::cli::child_path(agy));
    let mut cmd = Command::new(agy);
    cmd.args([
        "-p",
        "/usage",
        "--output-format",
        "json",
        "--print-timeout",
        "75s",
    ])
    .current_dir(probe_dir)
    .env("PATH", path)
    .env("BROWSER", stubs.join("open"))
    .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true")
    .env("NO_COLOR", "1")
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return AgyOutcome::Failed(format!("could not start agy ({e})")),
    };
    let stdout = child.stdout.take();
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut kept = Vec::new();
        if let Some(mut pipe) = stdout {
            let mut buf = [0u8; 8192];
            while let Ok(n) = pipe.read(&mut buf) {
                if n == 0 {
                    break;
                }
                // Past the cap the rest is read and dropped, so agy never blocks.
                let room = MAX_OUTPUT.saturating_sub(kept.len());
                kept.extend_from_slice(&buf[..n.min(room)]);
            }
        }
        let _ = send.send(kept);
    });
    let deadline = Instant::now() + TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Ok(None) | Err(_) => {
                // Our own child, ended by handle.
                let _ = child.kill();
                let _ = child.wait();
                return AgyOutcome::Failed(format!(
                    "agy did not answer within {} s and was stopped.",
                    TIMEOUT.as_secs()
                ));
            }
        }
    }
    // A process agy left behind may hold the pipe open: wait for the output briefly,
    // never for that process.
    let out = receive
        .recv_timeout(Duration::from_secs(5))
        .unwrap_or_default();
    AgyOutcome::Output(out)
}

/// No stub for `open` here, so a failed sign-in could open a browser: not run.
#[cfg(not(unix))]
fn run_agy(_agy: &Path, _probe_dir: &Path) -> AgyOutcome {
    AgyOutcome::Failed("The agy source needs macOS or Linux.".to_owned())
}

/// `probe_dir/bin` with `open` and `xdg-open` stubs that exit 1 (mode 0700).
#[cfg(unix)]
fn open_stubs(probe_dir: &Path) -> std::io::Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let bin = probe_dir.join("bin");
    std::fs::create_dir_all(&bin)?;
    for name in ["open", "xdg-open"] {
        let path = bin.join(name);
        std::fs::write(&path, "#!/bin/sh\nexit 1\n")?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(bin)
}

/// Why an `agy` usage report gave no groups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AgyFailure {
    /// agy is not signed in (the user runs it once and signs in).
    SignedOut,
    /// Anything else, as a sentence that never repeats the report's text.
    Other(String),
}

/// The groups in an `agy` usage report, or why there are none. A report that is not
/// `SUCCESS` reads as signed out when it says so, else as a plain failure; its text
/// is never repeated (it may name the account).
pub(crate) fn report_groups(out: &[u8]) -> Result<Vec<serde_json::Value>, AgyFailure> {
    use serde_json::Value;
    let other = |s: &str| AgyFailure::Other(s.to_owned());
    let text = String::from_utf8_lossy(out);
    let v: Value = match serde_json::from_str(text.trim()) {
        Ok(v) => v,
        Err(_) if says_sign_in(&text) => return Err(AgyFailure::SignedOut),
        Err(_) if text.trim().is_empty() => return Err(other("agy ended without a usage report.")),
        Err(_) => {
            return Err(other(
                "agy answered with something other than its usage report.",
            ))
        }
    };
    let status = v.get("status").and_then(Value::as_str).unwrap_or_default();
    if status != "SUCCESS" {
        let said = v
            .get("response")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if says_sign_in(said) {
            return Err(AgyFailure::SignedOut);
        }
        return Err(other("agy did not report the quota."));
    }
    let command = v.get("command");
    if command.and_then(|c| c.get("name")).and_then(Value::as_str) != Some("usage") {
        return Err(other(
            "agy answered with something other than its usage report.",
        ));
    }
    command
        .and_then(|c| c.get("data"))
        .and_then(|d| d.get("groups"))
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| other("agy's usage report has no quota groups."))
}

fn says_sign_in(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    [
        "sign in",
        "sign-in",
        "signin",
        "log in",
        "login",
        "oauth",
        "unauthenticated",
        "credential",
    ]
    .iter()
    .any(|w| t.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_usage_report_gives_its_groups() {
        let out = br#"{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[{"name":"Gemini Models","buckets":[]}]}}}"#;
        let groups = report_groups(out).unwrap();
        assert_eq!(groups.len(), 1);
    }

    #[test]
    fn failures_never_repeat_the_report_text() {
        let signed_out =
            br#"{"status":"ERROR","response":"Please sign in as someone@example.com"}"#;
        assert_eq!(
            report_groups(signed_out).unwrap_err(),
            AgyFailure::SignedOut
        );
        let other =
            br#"{"status":"ERROR","response":"quota service down for someone@example.com"}"#;
        assert_eq!(
            report_groups(other).unwrap_err(),
            AgyFailure::Other("agy did not report the quota.".to_owned())
        );
        let AgyFailure::Other(empty) = report_groups(b"").unwrap_err() else {
            panic!("empty output is a plain failure");
        };
        assert!(empty.contains("without"));
        assert_eq!(
            report_groups(b"Error: login required").unwrap_err(),
            AgyFailure::SignedOut
        );
        let wrong = br#"{"status":"SUCCESS","command":{"name":"help","data":{}}}"#;
        let AgyFailure::Other(why) = report_groups(wrong).unwrap_err() else {
            panic!("a wrong report is a plain failure");
        };
        assert!(why.contains("something other"));
    }

    #[cfg(unix)]
    #[test]
    fn the_run_uses_stubs_and_its_own_folder() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("ym-agy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // A fake agy that prints its arguments, folder, and environment as a report.
        let fake = dir.join("agy");
        std::fs::write(
            &fake,
            "#!/bin/sh\nprintf '{\"status\":\"SUCCESS\",\"args\":\"%s\",\"cwd\":\"%s\",\"browser\":\"%s\",\"update\":\"%s\",\"open\":\"%s\"}' \"$*\" \"$(pwd)\" \"$BROWSER\" \"$AGY_CLI_DISABLE_AUTO_UPDATE\" \"$(command -v open)\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let probe = dir.join("probe");
        std::fs::create_dir_all(&probe).unwrap();
        let AgyOutcome::Output(out) = RealAgy.run(&fake, &probe) else {
            panic!("the fake should run");
        };
        let v: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(
            v["args"],
            "-p /usage --output-format json --print-timeout 75s"
        );
        let cwd = std::fs::canonicalize(&probe).unwrap();
        assert_eq!(
            std::fs::canonicalize(v["cwd"].as_str().unwrap()).unwrap(),
            cwd
        );
        assert_eq!(v["update"], "true");
        assert!(v["browser"].as_str().unwrap().ends_with("bin/open"));
        assert!(v["open"].as_str().unwrap().ends_with("probe/bin/open"));
        let stub = std::process::Command::new(probe.join("bin/open"))
            .status()
            .unwrap();
        assert!(!stub.success());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
