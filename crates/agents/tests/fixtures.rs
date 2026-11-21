//! Adapters against hand-written fixture trees in `tests/fixtures/`. The fixtures mirror
//! the shapes of real Claude Code 2.1, Codex 0.35–0.153, Gemini CLI, Cursor, Antigravity,
//! Pi, Qwen Code, and Kimi Code files but contain no real transcript content: never copy
//! a real transcript in here, they carry secrets.

// Integration-test helpers are not under `cfg(test)`, so clippy's tests exemption misses
// them; tests may panic on unexpected states (CLAUDE.md).
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use yardmaster_agents::export::ExportOptions;
use yardmaster_agents::usage::{rfc3339_ms, usage_in};
use yardmaster_agents::{
    resume_command, search, session_markdown, Antigravity, ClaudeCode, Codex, Cursor, GeminiCli,
    KimiCode, Pi, QwenCode, SearchOptions, Session, TokenTotals, UsageOptions, Vendor,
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
    let got = ClaudeCode::at(&nowhere).sessions().unwrap().sessions;
    assert!(got.is_empty(), "{got:?}");
    let got = Codex::at(&nowhere).sessions().unwrap().sessions;
    assert!(got.is_empty(), "{got:?}");
    let got = GeminiCli::at(&nowhere).sessions().unwrap().sessions;
    assert!(got.is_empty(), "{got:?}");
    let vendors: [Box<dyn Vendor>; 5] = [
        Box::new(Cursor::at(&nowhere).with_user_dir(None)),
        Box::new(Antigravity::at(&nowhere)),
        Box::new(Pi::at(&nowhere)),
        Box::new(QwenCode::at(&nowhere)),
        Box::new(KimiCode::at(&nowhere)),
    ];
    for v in vendors {
        assert!(v.sessions().unwrap().sessions.is_empty(), "{:?}", v.agent());
    }
}

/// Every entry of a session as `text` or `tool: detail`.
fn shown(s: &Session) -> Vec<String> {
    yardmaster_agents::transcript::read_file(&s.agent, &s.paths[0])
        .unwrap()
        .iter()
        .map(|e| match e {
            yardmaster_agents::Entry::Message { text, .. } => text.clone(),
            yardmaster_agents::Entry::Tool { name, detail, .. } => {
                format!("{name}: {}", detail.as_deref().unwrap_or(""))
            }
        })
        .collect()
}

#[test]
fn cursor_sessions_from_fixture() {
    let root = fixture("cursor/dot-cursor");
    let scan = Cursor::at(&root)
        .with_user_dir(Some(fixture("cursor/user")))
        .sessions()
        .unwrap();
    assert_eq!(scan.sessions.len(), 1, "the subagent folds into its parent");
    let s = &scan.sessions[0];
    let id = "44444444-aaaa-4bbb-8ccc-dddddddddddd";
    assert_eq!(s.id, id);
    assert_eq!(s.cwd.as_deref(), Some(Path::new("/tmp/cursor-demo")));
    assert_eq!(
        s.first_prompt.as_deref(),
        Some("add a retry to the fetch helper")
    );
    assert_eq!(s.turns, 2);
    assert_eq!(s.subagents, 1);
    assert_eq!(s.tokens.total(), 0, "Cursor records no tokens");
    let dir = root
        .join("projects/tmp-cursor-demo/agent-transcripts")
        .join(id);
    assert_eq!(
        s.paths,
        vec![dir.join(format!("{id}.jsonl")), dir.join("subagents")]
    );
    assert_eq!(s.bytes, s.paths.iter().map(|p| walk(p)).sum::<u64>());
    assert_eq!(resume_command(s), None);
    assert_eq!(
        shown(s),
        vec![
            "add a retry to the fetch helper",
            "I'll look at the helper first.",
            "Read: /tmp/cursor-demo/src/fetch.ts",
            "StrReplace: /tmp/cursor-demo/src/fetch.ts",
            "Retry added with three attempts.",
            "now run the tests",
            "Shell: npm test",
        ]
    );
    let hits = search(&scan.sessions, "three attempts", SearchOptions::default());
    assert_eq!(hits.hits.len(), 1);
}

#[test]
fn antigravity_sessions_from_fixture() {
    let tmp = std::env::temp_dir().join(format!("ym-agy-fixture-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    copy_dir(&fixture("antigravity"), &tmp);
    let id = "66666666-aaaa-4bbb-8ccc-dddddddddddd";
    {
        let db = rusqlite::Connection::open(tmp.join("conversation_summaries.db")).unwrap();
        db.execute_batch(
            "CREATE TABLE conversation_summaries (conversation_id TEXT PRIMARY KEY, title TEXT, \
             workspace_uris TEXT, parent_conversation_id TEXT, other TEXT);",
        )
        .unwrap();
        db.execute(
            "INSERT INTO conversation_summaries VALUES (?1, 'Health check route', \
             '[\"file:///tmp/agy-demo\"]', NULL, 'not read')",
            [id],
        )
        .unwrap();
    }
    let scan = Antigravity::at(&tmp).sessions().unwrap();
    assert_eq!(scan.sessions.len(), 1);
    let s = &scan.sessions[0];
    assert_eq!(s.id, id);
    assert_eq!(s.title.as_deref(), Some("Health check route"));
    assert_eq!(s.cwd.as_deref(), Some(Path::new("/tmp/agy-demo")));
    assert_eq!(s.first_prompt.as_deref(), Some("add a health check route"));
    assert_eq!(s.turns, 1);
    assert_eq!(
        s.tokens,
        TokenTotals {
            input: 145,
            cache_read: 12_300,
            cache_write: 0,
            output: 47,
            reasoning: 0,
        }
    );
    assert_eq!(slot_sum(s), s.tokens);
    assert_eq!(s.started_at.as_deref(), Some("2026-11-06T10:00:00Z"));
    assert_eq!(resume_command(s), None);
    assert_eq!(
        shown(s),
        vec![
            "add a health check route",
            "Starting with the router.",
            "view_file: /tmp/agy-demo/src/router.rs",
            "run_command: cargo test",
            "The health check route is in place.",
        ]
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn pi_sessions_from_fixture() {
    let root = fixture("pi/sessions");
    let scan = Pi::at(&root).sessions().unwrap();
    assert_eq!(scan.sessions.len(), 1);
    let s = &scan.sessions[0];
    assert_eq!(s.id, "77777777-aaaa-4bbb-8ccc-dddddddddddd");
    assert_eq!(s.title.as_deref(), Some("Tabs in the parser"));
    assert_eq!(s.cwd.as_deref(), Some(Path::new("/tmp/pi-demo")));
    assert_eq!(
        s.first_prompt.as_deref(),
        Some("make the parser accept tabs")
    );
    assert_eq!(s.turns, 2);
    assert_eq!(s.models, vec!["deepseek-v4", "kimi-k2.5"]);
    assert_eq!(
        s.tokens,
        TokenTotals {
            input: 2470,
            cache_read: 2400,
            cache_write: 0,
            output: 185,
            reasoning: 20,
        },
        "replies and the compaction summary"
    );
    assert_eq!(slot_sum(s), s.tokens);
    assert_eq!(s.skipped_lines, 1, "the half-written last line");
    assert_eq!(s.started_at.as_deref(), Some("2026-11-05T08:00:00.000Z"));
    assert_eq!(
        resume_command(s).as_deref(),
        Some("cd /tmp/pi-demo && pi --session 77777777-aaaa-4bbb-8ccc-dddddddddddd")
    );
    assert_eq!(
        shown(s),
        vec![
            "make the parser accept tabs",
            "Checking the tokenizer.",
            "read: src/lex.rs",
            "edit: src/lex.rs",
            "Tabs are whitespace now.",
            "and newlines?",
            "Newlines were already handled.",
        ]
    );
}

#[test]
fn qwen_sessions_from_fixture() {
    let root = fixture("qwen");
    let scan = QwenCode::at(&root).sessions().unwrap();
    assert_eq!(scan.sessions.len(), 1);
    let s = &scan.sessions[0];
    let id = "88888888-aaaa-4bbb-8ccc-dddddddddddd";
    assert_eq!(s.id, id);
    assert_eq!(s.title.as_deref(), Some("Cache config lookups"));
    assert_eq!(s.cwd.as_deref(), Some(Path::new("/tmp/qwen-demo")));
    assert_eq!(s.git_branch.as_deref(), Some("feature/cache"));
    assert_eq!(s.agent_version.as_deref(), Some("0.9.1"));
    assert_eq!(s.first_prompt.as_deref(), Some("cache the config lookups"));
    assert_eq!(s.turns, 1, "a slash command is not a turn");
    assert_eq!(s.models, vec!["qwen3-coder-plus"]);
    assert_eq!(
        s.tokens,
        TokenTotals {
            input: 600,
            cache_read: 5500,
            cache_write: 0,
            output: 115,
            reasoning: 15,
        }
    );
    assert_eq!(slot_sum(s), s.tokens);
    let chats = root.join("projects/-tmp-qwen-demo/chats");
    assert_eq!(
        s.paths,
        vec![
            chats.join(format!("{id}.jsonl")),
            chats.join(format!("{id}.runtime.json"))
        ]
    );
    assert_eq!(s.bytes, s.paths.iter().map(|p| walk(p)).sum::<u64>());
    assert_eq!(
        resume_command(s).as_deref(),
        Some("cd /tmp/qwen-demo && qwen --resume 88888888-aaaa-4bbb-8ccc-dddddddddddd")
    );
    assert_eq!(
        shown(s),
        vec![
            "cache the config lookups",
            "Reading the loader.",
            "read_file: /tmp/qwen-demo/src/config.ts",
            "edit: /tmp/qwen-demo/src/config.ts",
            "Lookups are memoised now.",
        ]
    );
}

#[test]
fn kimi_sessions_from_fixture() {
    let root = fixture("kimi");
    let scan = KimiCode::at(&root).sessions().unwrap();
    assert_eq!(scan.sessions.len(), 1);
    let s = &scan.sessions[0];
    assert_eq!(s.id, "99999999-aaaa-4bbb-8ccc-dddddddddddd");
    assert_eq!(s.title.as_deref(), Some("Rename the store module"));
    assert_eq!(s.cwd.as_deref(), Some(Path::new("/tmp/kimi-demo")));
    assert_eq!(
        s.first_prompt.as_deref(),
        Some("rename the store module to cache")
    );
    assert_eq!(s.turns, 2, "a plugin command is not a typed prompt");
    assert_eq!(s.subagents, 1);
    assert_eq!(s.models, vec!["kimi-k2.5", "kimi-k2.5-turbo"]);
    assert_eq!(
        s.tokens,
        TokenTotals {
            input: 1360,
            cache_read: 800,
            cache_write: 0,
            output: 110,
            reasoning: 0,
        },
        "reply usage in the main wire, usage records in the subagent's, nothing twice"
    );
    assert_eq!(slot_sum(s), s.tokens);
    let dir =
        root.join("sessions/wd_tmp-kimi-demo_0123456789ab/99999999-aaaa-4bbb-8ccc-dddddddddddd");
    assert_eq!(s.paths[0], dir.join("agents/main/wire.jsonl"));
    assert_eq!(s.bytes, walk(&dir));
    assert_eq!(
        resume_command(s).as_deref(),
        Some("cd /tmp/kimi-demo && kimi --session 99999999-aaaa-4bbb-8ccc-dddddddddddd")
    );
    assert_eq!(
        shown(s),
        vec![
            "rename the store module to cache",
            "Moving the file first.",
            "Shell: git mv src/store.ts src/cache.ts",
            "Renamed to cache.ts.",
            "also update the imports",
        ]
    );
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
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
