//! How often the MCP servers and skills in the inventory were used in the last 30 days,
//! counted from the agents' own transcripts.
//!
//! This reads transcripts, so it is separate from [`inventory`](super::inventory) and
//! runs only on request. It reports counts and dates, never what a call said or did.
//!
//! - **MCP servers.** A call to a server's tool is a `tool_use` named
//!   `mcp__<server>__<tool>` (Claude Code), and the same name in the transcripts of
//!   the other agents whose transcripts [`crate::transcript`] reads (Codex, Cursor,
//!   Pi, Qwen Code, Kimi Code, Antigravity). A server is matched by its name, after
//!   the agent's own rewriting of characters outside `[A-Za-z0-9_-]` to `_`, ignoring
//!   case. Gemini CLI and OpenCode are not counted: their tool names do not carry the
//!   server, or their sessions are not transcripts here; the result has no entry
//!   rather than a false zero.
//! - **Skills.** Claude Code's `Skill` tool, by the skill's name (a plugin prefix is
//!   dropped). A skill typed as a slash command, or read by an agent with a shell
//!   command, is not a tool call and is not counted.
//!
//! Only the main transcript of a session whose file changed in the window is read (a
//! subagent's own file is not), and a Claude Code line older than the window is
//! skipped. Like [`crate::search`], each line is checked as raw bytes first and parsed
//! only when it can hold a match, and the files are spread over a few threads.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;

use serde::Serialize;
use serde_json::Value;
use yardmaster_core::Agent;

use super::Inventory;
use crate::jsonl::for_each_line;
use crate::model::Session;
use crate::transcript::{parse_line, Entry};
use crate::usage::rfc3339_ms;

/// The window, in days.
pub const USAGE_DAYS: u64 = 30;
/// Upper bound on worker threads.
const MAX_THREADS: usize = 8;
const DAY_MS: u64 = 86_400_000;

/// How often one MCP server or skill was used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UsageCount {
    /// The agent whose transcripts were counted.
    pub agent: Agent,
    /// The server's or skill's name as the inventory has it.
    pub name: String,
    /// Calls in the window.
    pub count: u32,
    /// When the latest counted call was made (milliseconds since the Unix epoch), if
    /// its line carried a timestamp.
    pub last_used_ms: Option<u64>,
}

impl UsageCount {
    /// `used 14 times`, `used once`, or `not used in 30 days`.
    #[must_use]
    pub fn label(&self, days: u64) -> String {
        match self.count {
            0 => format!("not used in {days} days"),
            1 => "used once".to_owned(),
            n => format!("used {n} times"),
        }
    }
}

/// Usage counts for the inventory's MCP servers and skills.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ConfigUsage {
    /// The window, in days.
    pub days: u64,
    /// Transcripts read.
    pub sessions: u32,
    /// Transcript bytes read.
    pub bytes: u64,
    /// Transcripts that could not be read.
    pub unreadable: u32,
    /// One entry per (agent, server) of an agent whose tool calls are counted, zero
    /// counts included.
    pub mcp: Vec<UsageCount>,
    /// One entry per skill that Claude Code sees, zero counts included.
    pub skills: Vec<UsageCount>,
}

impl ConfigUsage {
    /// The count for `agent`'s MCP server `name`, when it is counted.
    #[must_use]
    pub fn mcp_count(&self, agent: &Agent, name: &str) -> Option<&UsageCount> {
        self.mcp
            .iter()
            .find(|u| u.agent == *agent && u.name == name)
    }

    /// The count for the skill `name`, when it is counted.
    #[must_use]
    pub fn skill_count(&self, name: &str) -> Option<&UsageCount> {
        self.skills.iter().find(|u| u.name == name)
    }
}

/// Agents whose transcripts [`parse_line`] reads and whose tool names carry the MCP
/// server.
fn counts_mcp(agent: &Agent) -> bool {
    matches!(
        agent,
        Agent::ClaudeCode
            | Agent::Codex
            | Agent::Cursor
            | Agent::Pi
            | Agent::QwenCode
            | Agent::KimiCode
            | Agent::Antigravity
    )
}

/// [`usage_at`] as of now.
#[must_use]
pub fn usage(inv: &Inventory, sessions: &[Session]) -> ConfigUsage {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    usage_at(inv, sessions, now_ms)
}

/// Count the use of the inventory's MCP servers and skills in the [`USAGE_DAYS`] days
/// before `now_ms` (milliseconds since the Unix epoch).
#[must_use]
pub fn usage_at(inv: &Inventory, sessions: &[Session], now_ms: u64) -> ConfigUsage {
    let cutoff = now_ms.saturating_sub(USAGE_DAYS * DAY_MS);
    let recent: Vec<&Session> = sessions
        .iter()
        .filter(|s| counts_mcp(&s.agent) && s.store.is_none() && s.transcript().is_some())
        .filter(|s| s.modified_ms.is_some_and(|m| m >= cutoff))
        .collect();

    let next = AtomicUsize::new(0);
    let totals = Mutex::new(Tally::default());
    let threads = thread::available_parallelism()
        .map_or(2, std::num::NonZeroUsize::get)
        .clamp(1, MAX_THREADS)
        .min(recent.len().max(1));
    thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let mut local = Tally::default();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(session) = recent.get(i) else {
                        break;
                    };
                    count_session(session, cutoff, &mut local);
                }
                if let Ok(mut t) = totals.lock() {
                    t.merge(local);
                }
            });
        }
    });
    let tally = totals.into_inner().unwrap_or_default();

    let mut out = ConfigUsage {
        days: USAGE_DAYS,
        sessions: u32::try_from(recent.len()).unwrap_or(u32::MAX),
        bytes: tally.bytes,
        unreadable: tally.unreadable,
        ..ConfigUsage::default()
    };
    for server in inv.mcp.iter().filter(|s| counts_mcp(&s.agent)) {
        if out.mcp_count(&server.agent, &server.name).is_some() {
            continue;
        }
        let key = (server.agent.label(), server_key(&server.name));
        let (count, last) = tally.mcp.get(&key).copied().unwrap_or((0, 0));
        out.mcp.push(UsageCount {
            agent: server.agent.clone(),
            name: server.name.clone(),
            count,
            last_used_ms: (last > 0).then_some(last),
        });
    }
    for skill in inv
        .skills
        .iter()
        .filter(|s| s.installs.iter().any(|i| i.agent == Agent::ClaudeCode))
    {
        let (count, last) = tally
            .skills
            .get(&skill.name.to_lowercase())
            .copied()
            .unwrap_or((0, 0));
        out.skills.push(UsageCount {
            agent: Agent::ClaudeCode,
            name: skill.name.clone(),
            count,
            last_used_ms: (last > 0).then_some(last),
        });
    }
    out
}

/// Counts and the latest call time, keyed by agent label and lowercase server name,
/// or by lowercase skill name.
#[derive(Default)]
struct Tally {
    mcp: BTreeMap<(String, String), (u32, u64)>,
    skills: BTreeMap<String, (u32, u64)>,
    bytes: u64,
    unreadable: u32,
}

impl Tally {
    fn merge(&mut self, other: Tally) {
        for (key, (count, last)) in other.mcp {
            bump(self.mcp.entry(key).or_default(), count, last);
        }
        for (key, (count, last)) in other.skills {
            bump(self.skills.entry(key).or_default(), count, last);
        }
        self.bytes = self.bytes.saturating_add(other.bytes);
        self.unreadable += other.unreadable;
    }
}

fn bump(slot: &mut (u32, u64), count: u32, last: u64) {
    slot.0 = slot.0.saturating_add(count);
    slot.1 = slot.1.max(last);
}

/// One tool call that counts.
enum Call {
    /// A tool of the MCP server with this (lowercase, rewritten) name.
    Mcp(String),
    /// The Claude Code skill with this (lowercase) name.
    Skill(String),
}

fn count_session(session: &Session, cutoff: u64, tally: &mut Tally) {
    let Some(path) = session.transcript() else {
        return;
    };
    let claude = session.agent == Agent::ClaudeCode;
    let agent = session.agent.label();
    let mut calls: Vec<(Call, Option<u64>)> = Vec::new();
    let mut entries = Vec::new();
    let mut bytes = 0u64;
    let read = for_each_line(path, |line| {
        bytes = bytes.saturating_add(line.len() as u64 + 1);
        // Tool names are plain ASCII, which JSON does not escape.
        let may_hold = contains(line, b"mcp__") || (claude && contains(line, b"\"Skill\""));
        if !may_hold {
            return true;
        }
        calls.clear();
        if claude {
            claude_calls(line, cutoff, &mut calls);
        } else {
            entries.clear();
            parse_line(&session.agent, line, &mut entries);
            for entry in &entries {
                if let Entry::Tool { name, at, .. } = entry {
                    if let Some(server) = mcp_server(name) {
                        calls.push((Call::Mcp(server), at.as_deref().and_then(rfc3339_ms)));
                    }
                }
            }
        }
        for (call, at) in calls.drain(..) {
            if at.is_some_and(|t| t < cutoff) {
                continue;
            }
            let last = at.unwrap_or(0);
            match call {
                Call::Mcp(server) => {
                    bump(
                        tally.mcp.entry((agent.clone(), server)).or_default(),
                        1,
                        last,
                    );
                }
                Call::Skill(name) => bump(tally.skills.entry(name).or_default(), 1, last),
            }
        }
        true
    });
    tally.bytes = tally.bytes.saturating_add(bytes);
    if read.is_err() {
        tally.unreadable += 1;
    }
}

/// The calls on one Claude Code line: `tool_use` blocks of the assistant message.
fn claude_calls(line: &[u8], cutoff: u64, out: &mut Vec<(Call, Option<u64>)>) {
    let Ok(value) = serde_json::from_slice::<Value>(line) else {
        return;
    };
    let at = value
        .get("timestamp")
        .and_then(Value::as_str)
        .and_then(rfc3339_ms);
    if at.is_some_and(|t| t < cutoff) {
        return;
    }
    let Some(blocks) = value.pointer("/message/content").and_then(Value::as_array) else {
        return;
    };
    for block in blocks {
        if block.get("type").and_then(Value::as_str) != Some("tool_use") {
            continue;
        }
        let Some(name) = block.get("name").and_then(Value::as_str) else {
            continue;
        };
        if name == "Skill" {
            if let Some(skill) = block.pointer("/input/skill").and_then(Value::as_str) {
                // `plugin:skill` and `skill` are the same skill.
                let skill = skill.rsplit(':').next().unwrap_or(skill).trim();
                if !skill.is_empty() {
                    out.push((Call::Skill(skill.to_lowercase()), at));
                }
            }
        } else if let Some(server) = mcp_server(name) {
            out.push((Call::Mcp(server), at));
        }
    }
}

/// The server in a tool name `mcp__<server>__<tool>`, lowercase.
fn mcp_server(tool: &str) -> Option<String> {
    let rest = tool.strip_prefix("mcp__")?;
    let server = rest.split("__").next().filter(|s| !s.is_empty())?;
    Some(server.to_lowercase())
}

/// How a server's name appears in a tool name: characters outside `[A-Za-z0-9_-]`
/// become `_`, and case is ignored.
fn server_key(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    let Some(&first) = needle.first() else {
        return true;
    };
    let mut from = 0;
    while let Some(pos) = haystack[from..].iter().position(|&b| b == first) {
        let at = from + pos;
        if haystack[at..].starts_with(needle) {
            return true;
        }
        from = at + 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::McpServer;
    use crate::config::{Scope, Skill, SkillInstall, SkillLink, Transport};
    use std::path::{Path, PathBuf};

    fn server(agent: Agent, name: &str) -> McpServer {
        McpServer {
            agent,
            name: name.into(),
            scope: Scope::User,
            project: None,
            source: PathBuf::from("/x"),
            transport: Transport::Unknown,
            enabled: true,
            env_keys: vec![],
            has_secrets: false,
            identity: name.into(),
        }
    }

    fn skill(name: &str, agent: Agent) -> Skill {
        Skill {
            name: name.into(),
            description: None,
            canonical: None,
            installs: vec![SkillInstall {
                agent,
                scope: Scope::User,
                project: None,
                path: PathBuf::from("/x").join(name),
                link: SkillLink::Native,
                in_sync: None,
            }],
            problems: vec![],
        }
    }

    fn session(agent: Agent, path: &Path, modified_ms: u64) -> Session {
        let mut s = Session::new(agent, "id".into(), path.to_path_buf());
        s.modified_ms = Some(modified_ms);
        s
    }

    const NOW: u64 = 1_800_000_000_000;

    fn ts(days_ago: u64) -> String {
        crate::usage::ms_rfc3339(NOW - days_ago * DAY_MS)
    }

    #[test]
    fn names_and_labels() {
        assert_eq!(mcp_server("mcp__Figma__get_file").as_deref(), Some("figma"));
        assert_eq!(mcp_server("mcp__x").as_deref(), Some("x"));
        assert_eq!(mcp_server("Bash"), None);
        assert_eq!(mcp_server("mcp____t"), None);
        assert_eq!(server_key("My Server.v2"), "my_server_v2");
        assert!(contains(b"abc mcp__x def", b"mcp__"));
        assert!(!contains(b"mcp_ _x", b"mcp__"));
        let u = |count| UsageCount {
            agent: Agent::ClaudeCode,
            name: "n".into(),
            count,
            last_used_ms: None,
        };
        assert_eq!(u(0).label(30), "not used in 30 days");
        assert_eq!(u(1).label(30), "used once");
        assert_eq!(u(14).label(30), "used 14 times");
    }

    #[test]
    fn counts_claude_mcp_and_skill_calls_inside_the_window() {
        let dir = std::env::temp_dir().join(format!("yardmaster-cfg-usage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let line = |days: u64, block: &str| {
            format!(
                r#"{{"type":"assistant","timestamp":"{}","message":{{"content":[{block}]}}}}"#,
                ts(days)
            )
        };
        let tool = |name: &str, input: &str| {
            format!(r#"{{"type":"tool_use","id":"t","name":"{name}","input":{input}}}"#)
        };
        let lines = [
            line(1, &tool("mcp__figma__get_file", "{}")),
            line(2, &tool("mcp__figma__get_node", "{}")),
            // Outside the window: not counted.
            line(45, &tool("mcp__figma__get_file", "{}")),
            line(3, &tool("Skill", r#"{"skill":"tdd"}"#)),
            line(4, &tool("Skill", r#"{"skill":"plugin:tdd"}"#)),
            // A text block that only mentions a tool name is not a call.
            line(
                1,
                r#"{"type":"text","text":"mcp__figma__get_file and \"Skill\""}"#,
            ),
            // Not JSON at all.
            "mcp__figma__ garbage".to_owned(),
        ];
        let path = dir.join("a.jsonl");
        std::fs::write(&path, lines.join("\n")).unwrap();

        let inv = Inventory {
            mcp: vec![
                server(Agent::ClaudeCode, "figma"),
                server(Agent::ClaudeCode, "unused"),
                // Gemini CLI is not counted, so it gets no entry (not a false zero).
                server(Agent::GeminiCli, "figma"),
            ],
            skills: vec![
                skill("tdd", Agent::ClaudeCode),
                skill("idle", Agent::ClaudeCode),
                skill("codex-only", Agent::Codex),
            ],
            ..Inventory::default()
        };
        let sessions = vec![
            session(Agent::ClaudeCode, &path, NOW - DAY_MS),
            // Not touched in the window: not read.
            session(Agent::ClaudeCode, &path, NOW - 40 * DAY_MS),
        ];
        let out = usage_at(&inv, &sessions, NOW);
        assert_eq!(out.sessions, 1);
        assert_eq!(out.unreadable, 0);
        assert_eq!(out.mcp.len(), 2);
        let figma = out.mcp_count(&Agent::ClaudeCode, "figma").unwrap();
        assert_eq!(figma.count, 2);
        assert_eq!(figma.last_used_ms, rfc3339_ms(&ts(1)));
        assert_eq!(
            out.mcp_count(&Agent::ClaudeCode, "unused").unwrap().count,
            0
        );
        assert!(out.mcp_count(&Agent::GeminiCli, "figma").is_none());
        assert_eq!(out.skill_count("tdd").unwrap().count, 2);
        assert_eq!(out.skill_count("idle").unwrap().count, 0);
        assert!(out.skill_count("codex-only").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn counts_codex_mcp_calls_and_reports_unreadable_files() {
        let dir =
            std::env::temp_dir().join(format!("yardmaster-cfg-usage-codex-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let call = |name: &str| {
            format!(
                r#"{{"timestamp":"{}","type":"response_item","payload":{{"type":"function_call","name":"{name}","arguments":"{{}}"}}}}"#,
                ts(1)
            )
        };
        let path = dir.join("rollout.jsonl");
        std::fs::write(
            &path,
            [call("mcp__atlassian__search"), call("shell")].join("\n"),
        )
        .unwrap();
        let inv = Inventory {
            mcp: vec![server(Agent::Codex, "atlassian")],
            ..Inventory::default()
        };
        let sessions = vec![
            session(Agent::Codex, &path, NOW - DAY_MS),
            session(Agent::Codex, &dir.join("missing.jsonl"), NOW - DAY_MS),
        ];
        let out = usage_at(&inv, &sessions, NOW);
        assert_eq!(out.mcp_count(&Agent::Codex, "atlassian").unwrap().count, 1);
        assert_eq!(out.unreadable, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
