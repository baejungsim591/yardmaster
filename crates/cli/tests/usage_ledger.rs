//! `yardmaster usage` reads the app's usage ledger (a hand-made one in a temporary data
//! folder) so sessions whose transcripts are gone still count, and never writes it: not
//! after a run, not to set a broken file aside. Every agent folder points at an empty
//! temporary home, never at the real machine.

// Integration-test helpers are not under `cfg(test)`, so clippy's tests exemption misses
// them; tests may panic on unexpected states (CLAUDE.md).
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::process::{Command, Output};

use yardmaster_agents::{Ledger, Session, TokenTotals, UsageSlot};
use yardmaster_core::Agent;

/// 2026-10-03T00:00:00Z.
const OCT_3: u64 = 1_790_985_600_000;

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("ym-cli-ledger-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home")).unwrap();
        Self { root }
    }

    fn ledger_path(&self) -> PathBuf {
        Ledger::path(&self.root.join("data"))
    }

    fn usage(&self, args: &[&str]) -> Output {
        let home = self.root.join("home");
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_yardmaster"));
        cmd.args(["--json", "usage"])
            .args(args)
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("APPDATA", home.join("AppData/Roaming"))
            .env("LOCALAPPDATA", home.join("AppData/Local"))
            .env("XDG_CONFIG_HOME", home.join(".config"))
            .env("XDG_DATA_HOME", home.join(".local/share"))
            .env("XDG_CACHE_HOME", home.join(".cache"))
            .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
            .env("YARDMASTER_DATA_DIR", self.root.join("data"))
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
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn gone_session(agent: Agent, id: &str, input: u64) -> Session {
    let mut s = Session::new(agent, id.to_owned(), PathBuf::from(format!("/gone/{id}")));
    s.cwd = Some(PathBuf::from("/w/app"));
    s.usage = vec![UsageSlot {
        start_ms: OCT_3,
        model: Some("model-x".to_owned()),
        tokens: TokenTotals {
            input,
            ..TokenTotals::default()
        },
    }];
    s
}

#[test]
fn deleted_sessions_count_and_the_ledger_is_not_written() {
    let sandbox = Sandbox::new("count");
    let mut ledger = Ledger::default();
    ledger.record(
        &[
            gone_session(Agent::ClaudeCode, "c1", 120),
            gone_session(Agent::Codex, "x1", 30),
        ],
        OCT_3,
    );
    let path = sandbox.ledger_path();
    ledger.save(&path).unwrap();
    let before = std::fs::read(&path).unwrap();

    let out = sandbox.usage(&["--days", "0"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["total"]["input"], 150, "{report}");
    assert_eq!(report["session_count"], 2);
    assert_eq!(std::fs::read(&path).unwrap(), before, "read only");
}

#[test]
fn a_broken_ledger_is_left_where_it_is() {
    let sandbox = Sandbox::new("broken");
    let path = sandbox.ledger_path();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"{ broken").unwrap();

    let out = sandbox.usage(&["--days", "0"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["session_count"], 0);
    assert_eq!(std::fs::read(&path).unwrap(), b"{ broken");
    assert!(!path.with_file_name("ledger.json.bad").exists());
}
