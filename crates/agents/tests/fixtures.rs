//! Adapters against hand-written fixture trees in `tests/fixtures/`. The fixtures mirror
//! the shapes of real Claude Code 2.1 and Codex 0.35–0.153 files but contain no real
//! transcript content: never copy a real transcript in here, they carry secrets.

// Integration-test helpers are not under `cfg(test)`, so clippy's tests exemption misses
// them; tests may panic on unexpected states (CLAUDE.md).
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use yardmaster_agents::export::ExportOptions;
use yardmaster_agents::{
    search, session_markdown, ClaudeCode, Codex, SearchOptions, Session, TokenTotals, Vendor,
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn find<'a>(sessions: &'a [Session], id_prefix: &str) -> &'a Session {
    sessions
        .iter()
        .find(|s| s.id.starts_with(id_prefix))
        .unwrap_or_else(|| panic!("no session {id_prefix}"))
}

#[test]
fn claude_sessions_from_fixture() {
    let scan = ClaudeCode::at(fixture("claude")).sessions().unwrap();
    assert_eq!(scan.sessions.len(), 2, "memory/ is not a session");

    let s = find(&scan.sessions, "11111111");
    assert_eq!(s.title.as_deref(), Some("Health endpoint + test"));
    assert_eq!(s.cwd.as_deref(), Some(Path::new("/tmp/demo")));
    assert_eq!(s.git_branch.as_deref(), Some("feature/health"));
    assert_eq!(s.agent_version.as_deref(), Some("2.1.200"));
    assert_eq!(s.turns, 2, "meta and tool-result lines are not prompts");
    assert_eq!(s.subagents, 1);
    assert_eq!(s.models, vec!["claude-test-1", "claude-test-small"]);
    assert_eq!(
        s.tokens,
        TokenTotals {
            input: 18,
            cache_read: 2250,
            cache_write: 200,
            output: 69,
            reasoning: 3,
        }
    );
    assert_eq!(s.started_at.as_deref(), Some("2026-09-30T09:59:59.000Z"));
    assert_eq!(
        s.last_activity_at.as_deref(),
        Some("2026-09-30T10:06:00.000Z"),
        "subagent activity counts"
    );
    assert_eq!(s.skipped_lines, 1, "the half-written last line");
    assert_eq!(
        s.paths.len(),
        4,
        "transcript, sidecar directory, file history, debug log: {:?}",
        s.paths
    );
    assert!(s.paths[1].is_dir());
    assert!(s.paths[2].ends_with("file-history/11111111-1111-4111-8111-111111111111"));
    assert!(s.paths[3].ends_with("debug/11111111-1111-4111-8111-111111111111.txt"));
    let on_disk: u64 = s.paths.iter().map(|p| walk(p)).sum();
    assert_eq!(s.bytes, on_disk);

    let old = find(&scan.sessions, "22222222");
    assert_eq!(old.tokens.input, 6, "usage without message ids is summed");
    assert_eq!(old.tokens.output, 4);
    assert_eq!(old.turns, 1);
    assert_eq!(old.title, None);
    assert_eq!(
        s.first_prompt.as_deref(),
        Some("Add a health check endpoint")
    );
    assert_eq!(old.first_prompt.as_deref(), Some("hello"));

    assert!(scan
        .notes
        .iter()
        .any(|n| n.contains("skipped 1 unreadable line")));
}

#[test]
fn codex_sessions_from_fixture() {
    let scan = Codex::at(fixture("codex")).sessions().unwrap();
    assert_eq!(
        scan.sessions.len(),
        3,
        "spawned subagent folded, guardian kept, non-rollout file ignored"
    );

    let s = find(&scan.sessions, "aaaaaaaa");
    assert_eq!(s.title.as_deref(), Some("Add health check"));
    assert_eq!(s.cwd.as_deref(), Some(Path::new("/tmp/demo")));
    assert_eq!(s.git_branch.as_deref(), Some("main"));
    assert_eq!(s.agent_version.as_deref(), Some("0.150.0"));
    assert_eq!(s.turns, 2);
    assert_eq!(s.models, vec!["gpt-test-codex", "gpt-test-mini"]);
    assert_eq!(s.subagents, 1);
    assert_eq!(
        s.tokens,
        TokenTotals {
            input: 900,
            cache_read: 2500,
            cache_write: 100,
            output: 240,
            reasoning: 80,
        },
        "largest cumulative total plus the folded subagent"
    );
    assert_eq!(
        s.last_activity_at.as_deref(),
        Some("2026-09-30T10:12:00.000Z")
    );
    assert_eq!(s.paths.len(), 2);
    assert!(!s.archived && !s.subagent);
    assert_eq!(s.skipped_lines, 0);

    let guardian = find(&scan.sessions, "cccccccc");
    assert!(guardian.subagent);

    let legacy = find(&scan.sessions, "dddddddd");
    assert!(legacy.archived);
    assert_eq!(legacy.git_branch.as_deref(), Some("legacy-branch"));
    assert_eq!(legacy.turns, 2);
    assert_eq!(
        legacy.started_at.as_deref(),
        Some("2025-09-06T12:53:16.000Z")
    );
    assert_eq!(legacy.title, None, "empty thread names are ignored");
    assert_eq!(legacy.tokens, TokenTotals::default());
    assert_eq!(
        s.first_prompt.as_deref(),
        Some("Add a health check to the API")
    );
    assert_eq!(legacy.first_prompt.as_deref(), Some("fix the build"));

    assert!(scan.notes.is_empty(), "{:?}", scan.notes);
}

#[test]
fn search_and_export_fixtures() {
    let mut sessions = ClaudeCode::at(fixture("claude"))
        .sessions()
        .unwrap()
        .sessions;
    sessions.extend(Codex::at(fixture("codex")).sessions().unwrap().sessions);

    let result = search(&sessions, "health check", SearchOptions::default());
    let ids: Vec<&str> = result
        .hits
        .iter()
        .map(|h| sessions[h.index].id.as_str())
        .collect();
    assert_eq!(ids.len(), 2, "{ids:?}");
    assert!(ids.iter().any(|id| id.starts_with("11111111")));
    assert!(ids.iter().any(|id| id.starts_with("aaaaaaaa")));
    assert_eq!(result.unreadable, 0);

    let claude = find(&sessions, "11111111");
    let md = session_markdown(claude, ExportOptions::default()).unwrap();
    assert!(md.starts_with("# Health endpoint + test\n"), "{md}");
    assert!(md.contains("## You · 2026-09-30 10:00 UTC\n\nAdd a health check endpoint\n"));
    assert!(md.contains("- Bash: `ls`"));
    assert!(md.contains("\n\nNow add a test\n"));
    assert!(!md.contains("system-reminder"), "meta lines are left out");

    let codex = find(&sessions, "aaaaaaaa");
    let md = session_markdown(codex, ExportOptions::default()).unwrap();
    assert!(md.contains("Add a health check to the API"));
    assert!(md.contains("Added GET /healthz returning 200."));
    assert!(!md.contains("environment_context"));
}

#[test]
fn missing_roots_are_empty_not_errors() {
    let nowhere = fixture("does-not-exist");
    assert!(ClaudeCode::at(&nowhere)
        .sessions()
        .unwrap()
        .sessions
        .is_empty());
    assert!(Codex::at(&nowhere).sessions().unwrap().sessions.is_empty());
}

fn walk(path: &Path) -> u64 {
    let meta = std::fs::symlink_metadata(path).unwrap();
    if meta.is_file() {
        return meta.len();
    }
    std::fs::read_dir(path)
        .unwrap()
        .map(|e| walk(&e.unwrap().path()))
        .sum()
}
