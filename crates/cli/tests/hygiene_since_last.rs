//! `yardmaster hygiene --since-last` against a hand-written transcript
//! (`crates/agents/tests/fixtures/hygiene-since/`, fake token shapes only) and
//! hand-made scan records in a temporary data folder. The command must read the record
//! and never write it.

// Integration-test helpers are not under `cfg(test)`, so clippy's tests exemption misses
// them; tests may panic on unexpected states (CLAUDE.md).
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use yardmaster_agents::hygiene::{Confidence, ScanLog, ScanRun, ScannedGroup, SecretKind};

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("ym-cli-since-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home")).unwrap();
        Self { root }
    }

    fn data(&self) -> PathBuf {
        self.root.join("data")
    }

    /// Run `yardmaster hygiene <args>` with every agent folder pointed at the fixture or
    /// at the empty temporary home, never at the real machine.
    fn hygiene(&self, args: &[&str]) -> Output {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../agents/tests/fixtures/hygiene-since/claude");
        let home = self.root.join("home");
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_yardmaster"));
        cmd.arg("hygiene")
            .args(args)
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("APPDATA", home.join("AppData/Roaming"))
            .env("LOCALAPPDATA", home.join("AppData/Local"))
            .env("XDG_CONFIG_HOME", home.join(".config"))
            .env("XDG_DATA_HOME", home.join(".local/share"))
            .env("XDG_CACHE_HOME", home.join(".cache"))
            .env("CLAUDE_CONFIG_DIR", &fixture)
            .env("YARDMASTER_DATA_DIR", self.data())
            .env("YARDMASTER_CONFIG_DIR", self.root.join("config"))
            .env("NO_COLOR", "1");
        for var in [
            "CODEX_HOME",
            "GEMINI_CLI_HOME",
            "KIMI_CODE_HOME",
            "PI_CODING_AGENT_DIR",
            "PI_CODING_AGENT_SESSION_DIR",
            "QWEN_HOME",
            "QWEN_RUNTIME_DIR",
        ] {
            cmd.env_remove(var);
        }
        cmd.output().unwrap()
    }

    /// Store a hand-made record whose runs saw `fingerprints`, one run each.
    fn record(&self, runs: &[&[&str]]) -> Vec<u8> {
        let mut log = ScanLog::default();
        for (i, fps) in runs.iter().enumerate() {
            log.record(ScanRun {
                at_ms: 1_764_500_000_000 + u64::try_from(i).unwrap() * 3_600_000,
                scheduled: true,
                high: u32::try_from(fps.len()).unwrap(),
                groups: fps
                    .iter()
                    .map(|fp| ScannedGroup {
                        fingerprint: (*fp).to_owned(),
                        kind: SecretKind::KnownToken,
                        confidence: Confidence::High,
                        label: "GitHub token".to_owned(),
                    })
                    .collect(),
                ..ScanRun::default()
            });
        }
        log.save(&self.data()).unwrap();
        std::fs::read(ScanLog::path(&self.data())).unwrap()
    }

    fn stored(&self) -> Option<Vec<u8>> {
        std::fs::read(ScanLog::path(&self.data())).ok()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn json(out: &Output) -> serde_json::Value {
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stderr)))
}

/// Fingerprints of the fixture's credentials, from a plain `--json` scan.
fn fingerprints(sandbox: &Sandbox) -> Vec<String> {
    let out = sandbox.hygiene(&["--json"]);
    let value = json(&out);
    let groups = value["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 2, "{value}");
    assert!(groups.iter().all(|g| g.get("is_new").is_none()));
    groups
        .iter()
        .map(|g| g["fingerprint"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn without_a_record_it_says_so_and_writes_nothing() {
    let sandbox = Sandbox::new("none");
    let out = sandbox.hygiene(&["--since-last"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("No earlier scan is on record"), "{stdout}");
    assert!(stdout.contains("NEW"), "{stdout}");
    // Nothing to compare against: any high-confidence credential still exits 2.
    assert_eq!(out.status.code(), Some(2));
    // The values never reach the output.
    assert!(!stdout.contains("ghp_AbCdEfGh"), "{stdout}");
    assert!(!stdout.contains("AKIAFAKEFAKE"), "{stdout}");

    let value = json(&sandbox.hygiene(&["--since-last", "--json"]));
    assert_eq!(value["since_last"]["recorded"], false);
    assert_eq!(value["since_last"]["new"], 0);
    assert!(value["groups"]
        .as_array()
        .unwrap()
        .iter()
        .all(|g| g["is_new"] == false));
    assert_eq!(sandbox.stored(), None, "the CLI must not create the record");
}

#[test]
fn it_marks_what_the_record_has_not_seen_and_leaves_the_record_alone() {
    let sandbox = Sandbox::new("marks");
    let fps = fingerprints(&sandbox);
    let before = sandbox.record(&[&[fps[0].as_str()]]);

    let out = sandbox.hygiene(&["--since-last", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(2),
        "a new high-confidence credential"
    );
    let value = json(&out);
    assert_eq!(value["since_last"]["recorded"], true);
    assert_eq!(value["since_last"]["new"], 1);
    assert_eq!(value["since_last"]["last_scan_scheduled"], true);
    for g in value["groups"].as_array().unwrap() {
        let new = g["fingerprint"] == fps[1].as_str();
        assert_eq!(g["is_new"], new, "{g}");
    }

    let text = sandbox.hygiene(&["--since-last"]);
    let stdout = String::from_utf8_lossy(&text.stdout);
    assert!(
        stdout.contains("1 credential new since the last recorded scan"),
        "{stdout}"
    );
    assert!(stdout.contains("(new)"), "{stdout}");
    assert_eq!(sandbox.stored(), Some(before), "the record must not change");
}

#[test]
fn nothing_new_exits_zero_even_with_old_credentials() {
    let sandbox = Sandbox::new("old");
    let fps = fingerprints(&sandbox);
    let all: Vec<&str> = fps.iter().map(String::as_str).collect();
    let before = sandbox.record(&[&all, &all]);

    let out = sandbox.hygiene(&["--since-last"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("0 credentials new since the last recorded scan"),
        "{stdout}"
    );
    assert!(!stdout.contains("(new)"), "{stdout}");
    assert_eq!(out.status.code(), Some(0), "{stdout}");
    // Without --since-last the old behaviour stays: any high-confidence one exits 2.
    assert_eq!(sandbox.hygiene(&[]).status.code(), Some(2));
    assert_eq!(sandbox.stored(), Some(before));
}
