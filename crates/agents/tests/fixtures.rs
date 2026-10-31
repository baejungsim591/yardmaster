//! Adapters against hand-written fixture trees in `tests/fixtures/`. The fixtures mirror
//! the shapes of real Claude Code 2.1, Codex 0.35–0.153, and Gemini CLI files but contain no real
//! transcript content: never copy a real transcript in here, they carry secrets.

// Integration-test helpers are not under `cfg(test)`, so clippy's tests exemption misses
// them; tests may panic on unexpected states (CLAUDE.md).
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use yardmaster_agents::export::ExportOptions;
use yardmaster_agents::usage::{rfc3339_ms, usage_in};
use yardmaster_agents::{
    resume_command, search, session_markdown, ClaudeCode, Codex, GeminiCli, SearchOptions, Session,
    TokenTotals, UsageOptions, Vendor,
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
fn gemini_sessions_from_fixture() {
    let root = fixture("gemini");
    let scan = GeminiCli::at(&root).sessions().unwrap();
    assert_eq!(scan.sessions.len(), 3, "the subagent folds into its parent");

    let s = find(&scan.sessions, "22222222");
    assert_eq!(s.title.as_deref(), Some("Add a health endpoint"));
    assert_eq!(s.cwd.as_deref(), Some(Path::new("/tmp/gemini-demo")));
    assert_eq!(s.first_prompt.as_deref(), Some("add a health endpoint"));
    assert_eq!(
        s.turns, 2,
        "injected context, slash commands, and rewound prompts are not turns"
    );
    assert_eq!(s.subagents, 1);
    assert!(!s.subagent);
    assert_eq!(
        s.models,
        vec!["gemini-3-flash-preview", "gemini-3-pro-preview"]
    );
    assert_eq!(
        s.tokens,
        TokenTotals {
            input: 1230,
            cache_read: 2300,
            cache_write: 0,
            output: 87,
            reasoning: 10,
        },
        "rewound replies still used tokens; rewrites count once"
    );
    assert_eq!(slot_sum(s), s.tokens);
    assert_eq!(s.started_at.as_deref(), Some("2026-10-30T09:00:00.000Z"));
    assert_eq!(
        s.last_activity_at.as_deref(),
        Some("2026-10-30T09:02:06.000Z")
    );
    assert_eq!(s.skipped_lines, 1, "the half-written last line");
    let demo = root.join("tmp/gemini-demo");
    let id = "22222222-aaaa-4bbb-8ccc-dddddddddddd";
    let expected = vec![
        demo.join("chats/session-2026-10-30T09-00-22222222.jsonl"),
        demo.join(format!("logs/session-{id}.jsonl")),
        demo.join(format!("tool-outputs/session-{id}")),
        demo.join(id),
        demo.join(format!("chats/{id}/x7k2pq9m.jsonl")),
    ];
    assert_eq!(s.paths, expected);
    assert_eq!(s.bytes, expected.iter().map(|p| walk(p)).sum::<u64>());
    assert_eq!(
        resume_command(s).as_deref(),
        Some("cd /tmp/gemini-demo && gemini --resume 22222222-aaaa-4bbb-8ccc-dddddddddddd")
    );

    let api = find(&scan.sessions, "33333333");
    assert_eq!(
        api.cwd.as_deref(),
        Some(Path::new("/tmp/api-service")),
        "from projects.json"
    );
    assert_eq!(api.title, None);
    assert_eq!(api.first_prompt.as_deref(), Some("explain @src/main.rs"));
    assert_eq!(api.tokens.output, 42);
    assert_eq!(api.tokens.reasoning, 12);

    let legacy = find(&scan.sessions, "legacy01");
    assert_eq!(legacy.cwd, None, "a hashed folder name cannot be reversed");
    assert_eq!(legacy.turns, 1);
    assert_eq!(legacy.tokens.total(), 425);
    assert_eq!(legacy.skipped_lines, 0);

    let sessions = &scan.sessions;
    let result = search(sessions, "health endpoint", SearchOptions::default());
    assert_eq!(result.hits.len(), 1);
    assert_eq!(result.unreadable, 0);
    let result = search(sessions, "log every request", SearchOptions::default());
    assert!(result.hits.is_empty(), "rewound messages are gone");

    let md = session_markdown(s, ExportOptions::default()).unwrap();
    assert!(md.starts_with("# Add a health endpoint\n"), "{md}");
    assert!(md.contains("add a health endpoint"));
    assert!(md.contains("I'll add the route."));
    assert!(
        md.contains("- write_file: `/tmp/gemini-demo/src/health.ts`"),
        "{md}"
    );
    assert!(md.contains("- run_shell_command: `npm test`"), "{md}");
    assert!(!md.contains("session_context"));
    assert!(!md.contains("Logging added."));
    let md = session_markdown(api, ExportOptions::default()).unwrap();
    assert!(md.contains("It starts the server on port 8080."));
    assert!(!md.contains("Weighing"), "thoughts are left out");
}

fn slot_sum(s: &Session) -> TokenTotals {
    let mut sum = TokenTotals::default();
    for slot in &s.usage {
        sum.add(&slot.tokens);
    }
    sum
}

#[test]
fn usage_slots_add_up() {
    let mut sessions = ClaudeCode::at(fixture("claude"))
        .sessions()
        .unwrap()
        .sessions;
    sessions.extend(Codex::at(fixture("codex")).sessions().unwrap().sessions);
    for s in &sessions {
        assert_eq!(slot_sum(s), s.tokens, "slots of {}", s.id);
    }

    let claude = find(&sessions, "11111111");
    let ten = rfc3339_ms("2026-09-30T10:00:00Z").unwrap();
    assert!(
        claude.usage.iter().all(|u| u.start_ms == ten),
        "all in 10:00–10:15"
    );
    let models: Vec<Option<&str>> = claude.usage.iter().map(|u| u.model.as_deref()).collect();
    assert_eq!(
        models,
        vec![None, Some("claude-test-1"), Some("claude-test-small")],
        "the synthetic answer has no model; the subagent's answer is folded in"
    );

    let codex = find(&sessions, "aaaaaaaa");
    let mini: u64 = codex
        .usage
        .iter()
        .filter(|u| u.model.as_deref() == Some("gpt-test-mini"))
        .map(|u| u.tokens.total())
        .sum();
    assert!(
        mini > 0 && mini < codex.tokens.total(),
        "deltas follow the turn's model"
    );
    assert!(codex
        .usage
        .iter()
        .any(|u| u.model.as_deref() == Some("gpt-test-codex")));

    let limits = codex.rate_limits.as_ref().unwrap();
    assert_eq!(limits.at_ms, rfc3339_ms("2026-09-30T10:00:02Z").unwrap());
    assert_eq!(limits.windows.len(), 1);
    assert!((limits.windows[0].used_percent - 12.0).abs() < f64::EPSILON);
    assert_eq!(limits.windows[0].window_minutes, Some(300));
    assert_eq!(limits.windows[0].resets_at_ms, Some(1_790_000_000_000));

    // Late evening of 30 September in UTC+14 is already 1 October.
    let utc = chrono::FixedOffset::east_opt(0).unwrap();
    let kiribati = chrono::FixedOffset::east_opt(14 * 3600).unwrap();
    let now = rfc3339_ms("2026-10-01T12:00:00Z").unwrap();
    let week = UsageOptions {
        days: 7,
        ..UsageOptions::default()
    };
    let report = usage_in(&sessions, &week, now, &utc);
    assert_eq!(report.days.len(), 7);
    let sept_30 = report.days.iter().find(|d| d.date == "2026-09-30").unwrap();
    let expected = claude.tokens.total() + codex.tokens.total();
    assert_eq!(sept_30.tokens.total(), expected);
    assert_eq!(
        report.total.total(),
        expected,
        "the September 1 session is older"
    );
    assert_eq!(report.rate_limits.as_ref(), Some(limits));
    let shifted = usage_in(&sessions, &week, now, &kiribati);
    let oct_1 = shifted
        .days
        .iter()
        .find(|d| d.date == "2026-10-01")
        .unwrap();
    assert_eq!(oct_1.tokens.total(), expected);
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
    assert!(GeminiCli::at(&nowhere)
        .sessions()
        .unwrap()
        .sessions
        .is_empty());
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
