//! Prompts: what the user typed, across agents and projects, newest first.
//!
//! Sources, read-only:
//!
//! | Agent | File | Fields used |
//! |---|---|---|
//! | Claude Code | `history.jsonl` in the Claude folder (`$CLAUDE_CONFIG_DIR` or `~/.claude`) | `display`, `timestamp` (ms), `project`, `sessionId` |
//! | Codex | `history.jsonl` in `$CODEX_HOME` or `~/.codex` | `text`, `ts` (s), `session_id` |
//! | Gemini CLI | `tmp/<project>/logs.json` in `~/.gemini` | `type` = `user`, `message`, `timestamp`, `sessionId` |
//!
//! Every other agent keeps no prompt history of its own; for those (and for an agent
//! above whose file is missing) each session's first prompt stands in
//! ([`PromptSource::FirstPrompt`], already on [`Session`], so no transcript is read).
//! Claude Code's `pastedContents` are never read: `display` holds a `[Pasted text #1]`
//! placeholder instead.
//!
//! Text is masked here, before any client sees it: every credential the hygiene
//! scanner recognises and everything `redact_text` masks
//! ([`mask_secrets`](crate::hygiene::mask_secrets)). A prompt links to the session it
//! was typed in by session id, else by agent, folder, and time.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;
use yardmaster_core::Agent;

use crate::hygiene::mask_secrets;
use crate::jsonl::for_each_line;
use crate::model::Session;
use crate::usage::rfc3339_ms;

/// Longest prompt text kept, in characters.
pub const MAX_PROMPT_CHARS: usize = 4_000;

/// Slack around a session's first and last timestamp when a prompt without a session
/// id is matched by time.
const MATCH_SLACK_MS: u64 = 60_000;

/// Where each agent's prompt history lives. `None` skips that agent's file.
#[derive(Debug, Clone, Default)]
pub struct PromptRoots {
    /// Claude Code's folder (holds `history.jsonl`).
    pub claude: Option<PathBuf>,
    /// Codex's folder (holds `history.jsonl`).
    pub codex: Option<PathBuf>,
    /// Gemini CLI's folder (holds `tmp/<project>/logs.json`).
    pub gemini: Option<PathBuf>,
}

impl PromptRoots {
    /// The default folders, honouring `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, and
    /// `GEMINI_CLI_HOME` like the session adapters do.
    #[must_use]
    pub fn from_env() -> Self {
        Self {
            claude: crate::paths::claude_root(),
            codex: crate::paths::codex_root(),
            gemini: crate::paths::gemini_root(),
        }
    }
}

/// Where a prompt was read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptSource {
    /// The agent's own prompt history file: every prompt, in full.
    History,
    /// The first prompt of a session (on one line, cut to 240 characters), for agents
    /// that keep no prompt history.
    FirstPrompt,
}

/// One prompt the user typed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Prompt {
    /// Which agent it was typed into.
    pub agent: Agent,
    /// The text, secrets masked, at most [`MAX_PROMPT_CHARS`] characters.
    pub text: String,
    /// When, milliseconds since the Unix epoch, when known.
    pub at_ms: Option<u64>,
    /// The folder it was typed in: recorded by the agent, else the matched session's.
    pub cwd: Option<PathBuf>,
    /// The session id the agent recorded with it, when it did.
    pub session_id: Option<String>,
    /// The session it belongs to, as an index into the `sessions` given to [`prompts`].
    pub session: Option<usize>,
    /// Where it was read from.
    pub source: PromptSource,
}

/// How an agent's prompts are known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptCoverage {
    /// From the agent's prompt history file.
    History,
    /// Only each session's first prompt: the agent keeps no prompt history (or its
    /// file is missing).
    FirstPrompts,
}

/// What was found for one agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AgentPrompts {
    /// The agent.
    pub agent: Agent,
    /// How its prompts are known.
    pub coverage: PromptCoverage,
    /// Prompts read (before filters).
    pub count: usize,
}

/// Prompts per folder, for a project filter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectCount {
    /// The folder.
    pub cwd: PathBuf,
    /// Prompts typed there within the time range.
    pub count: usize,
}

/// Filters for [`prompts`]. The default keeps everything.
#[derive(Debug, Clone, Default)]
pub struct PromptOptions {
    /// Only prompts at or after this time (milliseconds since the Unix epoch); prompts
    /// with no known time are dropped when set.
    pub since_ms: Option<u64>,
    /// Only this agent's prompts.
    pub agent: Option<Agent>,
    /// Only prompts typed in this folder or below it.
    pub project: Option<PathBuf>,
    /// Only prompts whose (masked) text or folder contains this, case-insensitively.
    pub query: Option<String>,
    /// Most prompts returned, newest first; 0 means all.
    pub limit: usize,
}

/// What [`prompts`] found.
#[derive(Debug, Clone, Default, Serialize)]
pub struct PromptReport {
    /// Matching prompts, newest first, at most `limit`.
    pub prompts: Vec<Prompt>,
    /// Matching prompts before the limit.
    pub total: usize,
    /// Per agent: how its prompts are known and how many were read.
    pub agents: Vec<AgentPrompts>,
    /// Folders with prompts in the time range (before the agent, project, and text
    /// filters), most prompts first.
    pub projects: Vec<ProjectCount>,
    /// History lines that could not be parsed.
    pub skipped_lines: u32,
    /// Files that could not be read, in words.
    pub notes: Vec<String>,
}

/// Every prompt from the agents' history files, plus first prompts of `sessions` whose
/// agent has none, linked to `sessions`, masked, filtered by `options`.
#[must_use]
pub fn prompts(roots: &PromptRoots, sessions: &[Session], options: &PromptOptions) -> PromptReport {
    let mut report = PromptReport::default();
    let mut all: Vec<Prompt> = Vec::new();
    let mut from_history: Vec<Agent> = Vec::new();

    let readers: [(Agent, Option<PathBuf>, ReadFn); 3] = [
        (
            Agent::ClaudeCode,
            roots.claude.as_ref().map(|r| r.join("history.jsonl")),
            read_claude,
        ),
        (
            Agent::Codex,
            roots.codex.as_ref().map(|r| r.join("history.jsonl")),
            read_codex,
        ),
        (Agent::GeminiCli, roots.gemini.clone(), read_gemini),
    ];
    for (agent, path, read) in readers {
        let Some(path) = path else { continue };
        let mut found = Vec::new();
        match read(&path, &mut found) {
            Ok(skipped) => report.skipped_lines = report.skipped_lines.saturating_add(skipped),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => report.notes.push(format!(
                "{}: cannot read {}: {err}",
                agent.label(),
                path.display()
            )),
        }
        if !found.is_empty() {
            from_history.push(agent.clone());
            report.agents.push(AgentPrompts {
                agent,
                coverage: PromptCoverage::History,
                count: found.len(),
            });
            all.extend(found);
        }
    }

    let mut first: BTreeMap<String, AgentPrompts> = BTreeMap::new();
    for (index, session) in sessions.iter().enumerate() {
        if from_history.contains(&session.agent) || session.subagent {
            continue;
        }
        let Some(text) = session.first_prompt.as_deref().map(str::trim) else {
            continue;
        };
        if text.is_empty() {
            continue;
        }
        let at_ms = session
            .started_at
            .as_deref()
            .and_then(rfc3339_ms)
            .or(session.modified_ms);
        all.push(Prompt {
            agent: session.agent.clone(),
            text: clean(text),
            at_ms,
            cwd: session.cwd.clone(),
            session_id: Some(session.id.clone()),
            session: Some(index),
            source: PromptSource::FirstPrompt,
        });
        first
            .entry(session.agent.label())
            .or_insert_with(|| AgentPrompts {
                agent: session.agent.clone(),
                coverage: PromptCoverage::FirstPrompts,
                count: 0,
            })
            .count += 1;
    }
    report.agents.extend(first.into_values());

    link(&mut all, sessions);
    all.retain(|p| {
        options
            .since_ms
            .is_none_or(|since| p.at_ms.is_some_and(|at| at >= since))
    });
    report.projects = project_counts(&all);

    let query = options
        .query
        .as_deref()
        .map(|q| q.trim().to_lowercase())
        .filter(|q| !q.is_empty());
    all.retain(|p| {
        options.agent.as_ref().is_none_or(|a| *a == p.agent)
            && options
                .project
                .as_deref()
                .is_none_or(|dir| p.cwd.as_deref().is_some_and(|c| c.starts_with(dir)))
            && query.as_deref().is_none_or(|q| matches_query(p, q))
    });
    all.sort_by_key(|p| std::cmp::Reverse(p.at_ms));
    report.total = all.len();
    if options.limit > 0 {
        all.truncate(options.limit);
    }
    report.prompts = all;
    report
}

type ReadFn = fn(&Path, &mut Vec<Prompt>) -> std::io::Result<u32>;

/// Masked, trimmed, cut to [`MAX_PROMPT_CHARS`].
fn clean(text: &str) -> String {
    let masked = mask_secrets(text.trim());
    if masked.chars().count() <= MAX_PROMPT_CHARS {
        return masked;
    }
    let mut cut: String = masked.chars().take(MAX_PROMPT_CHARS - 1).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('…');
    cut
}

fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Claude Code's `history.jsonl`: `{display, timestamp (ms), project, sessionId}`.
fn read_claude(path: &Path, out: &mut Vec<Prompt>) -> std::io::Result<u32> {
    for_each_line(path, |line| {
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            return false;
        };
        let Some(text) = str_field(&v, "display") else {
            return true;
        };
        out.push(Prompt {
            agent: Agent::ClaudeCode,
            text: clean(text),
            at_ms: v.get("timestamp").and_then(Value::as_u64),
            cwd: str_field(&v, "project").map(PathBuf::from),
            session_id: str_field(&v, "sessionId").map(str::to_owned),
            session: None,
            source: PromptSource::History,
        });
        true
    })
}

/// Codex's `history.jsonl`: `{session_id, ts (s), text}`.
fn read_codex(path: &Path, out: &mut Vec<Prompt>) -> std::io::Result<u32> {
    for_each_line(path, |line| {
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            return false;
        };
        let Some(text) = str_field(&v, "text") else {
            return true;
        };
        out.push(Prompt {
            agent: Agent::Codex,
            text: clean(text),
            at_ms: v
                .get("ts")
                .and_then(Value::as_u64)
                .map(|s| s.saturating_mul(1000)),
            cwd: None,
            session_id: str_field(&v, "session_id").map(str::to_owned),
            session: None,
            source: PromptSource::History,
        });
        true
    })
}

/// Gemini CLI's `tmp/<project>/logs.json`: a JSON array of `{sessionId, messageId,
/// type, message, timestamp}`; only `user` entries are prompts. The folder comes from
/// the project's `.project_root` or `projects.json`.
fn read_gemini(root: &Path, out: &mut Vec<Prompt>) -> std::io::Result<u32> {
    let tmp = root.join("tmp");
    let projects = fs::read_dir(&tmp)?;
    let registry = crate::gemini::read_registry(root);
    let mut skipped = 0u32;
    let mut dirs: Vec<PathBuf> = projects
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    dirs.sort();
    for dir in dirs {
        let Ok(bytes) = fs::read(dir.join("logs.json")) else {
            continue;
        };
        let Ok(Value::Array(items)) = serde_json::from_slice::<Value>(&bytes) else {
            skipped = skipped.saturating_add(1);
            continue;
        };
        let cwd = crate::gemini::project_folder(&dir, &registry);
        for item in &items {
            if item.get("type").and_then(Value::as_str) != Some("user") {
                continue;
            }
            let Some(text) = str_field(item, "message") else {
                continue;
            };
            out.push(Prompt {
                agent: Agent::GeminiCli,
                text: clean(text),
                at_ms: str_field(item, "timestamp").and_then(rfc3339_ms),
                cwd: cwd.clone(),
                session_id: str_field(item, "sessionId").map(str::to_owned),
                session: None,
                source: PromptSource::History,
            });
        }
    }
    Ok(skipped)
}

/// A session's first and last time and its index.
type Span = (u64, u64, usize);

/// Link each prompt to its session: by recorded session id, else by agent, folder,
/// and time. A linked prompt without a folder takes the session's.
fn link(prompts: &mut [Prompt], sessions: &[Session]) {
    let mut by_id: HashMap<(String, &str), usize> = HashMap::new();
    let mut by_cwd: HashMap<(String, &Path), Vec<Span>> = HashMap::new();
    for (i, s) in sessions.iter().enumerate() {
        by_id.entry((s.agent.label(), s.id.as_str())).or_insert(i);
        let Some(cwd) = s.cwd.as_deref() else {
            continue;
        };
        let start = s.started_at.as_deref().and_then(rfc3339_ms);
        let end = s
            .last_activity_at
            .as_deref()
            .and_then(rfc3339_ms)
            .or(s.modified_ms);
        if let (Some(start), Some(end)) = (start.or(end), end.or(start)) {
            by_cwd
                .entry((s.agent.label(), cwd))
                .or_default()
                .push((start, end, i));
        }
    }
    for p in prompts.iter_mut().filter(|p| p.session.is_none()) {
        let label = p.agent.label();
        let by_session = p
            .session_id
            .as_deref()
            .and_then(|id| by_id.get(&(label.clone(), id)).copied());
        let by_time = || {
            let (cwd, at) = (p.cwd.as_deref()?, p.at_ms?);
            by_cwd
                .get(&(label.clone(), cwd))?
                .iter()
                .filter(|(start, end, _)| {
                    at.saturating_add(MATCH_SLACK_MS) >= *start
                        && at <= end.saturating_add(MATCH_SLACK_MS)
                })
                .min_by_key(|(start, _, _)| at.abs_diff(*start))
                .map(|(_, _, i)| *i)
        };
        p.session = by_session.or_else(by_time);
        if p.cwd.is_none() {
            p.cwd = p.session.and_then(|i| sessions[i].cwd.clone());
        }
    }
}

fn project_counts(prompts: &[Prompt]) -> Vec<ProjectCount> {
    let mut counts: HashMap<&Path, usize> = HashMap::new();
    for p in prompts {
        if let Some(cwd) = p.cwd.as_deref() {
            *counts.entry(cwd).or_default() += 1;
        }
    }
    let mut out: Vec<ProjectCount> = counts
        .into_iter()
        .map(|(cwd, count)| ProjectCount {
            cwd: cwd.to_path_buf(),
            count,
        })
        .collect();
    out.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.cwd.cmp(&b.cwd)));
    out
}

fn matches_query(p: &Prompt, query: &str) -> bool {
    p.text.to_lowercase().contains(query)
        || p.cwd
            .as_deref()
            .is_some_and(|c| c.to_string_lossy().to_lowercase().contains(query))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GH: &str = "ghp_FakeFakeFakeFakeFakeFakeFake00000000";
    const OPENAI: &str = "sk-proj-FakeFakeFake0123456789abcdefFAKE";

    fn dir(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("yardmaster-prompts-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn session(agent: Agent, id: &str, cwd: &str, start: &str, end: &str) -> Session {
        let mut s = Session::new(agent, id.into(), PathBuf::from("x.jsonl"));
        s.cwd = Some(PathBuf::from(cwd));
        s.started_at = Some(start.into());
        s.last_activity_at = Some(end.into());
        s
    }

    #[test]
    fn masks_tokens_in_prompt_text() {
        let text = clean(&format!("use {GH} and OPENAI_API_KEY={OPENAI} please"));
        assert!(!text.contains(GH), "{text}");
        assert!(!text.contains(OPENAI), "{text}");
        assert!(text.starts_with("use *** and OPENAI_API_KEY=***"), "{text}");
    }

    #[test]
    fn masks_private_key_blocks_across_lines() {
        let text = clean(
            "here:\n-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjEAAAA\nAAAABG5vbmUAAAA\n-----END OPENSSH PRIVATE KEY-----\nthanks",
        );
        assert!(!text.contains("b3BlbnNz"), "{text}");
        assert!(!text.contains("AAAABG5v"), "{text}");
        assert!(text.ends_with("\nthanks"), "{text}");
    }

    #[test]
    fn long_prompts_are_cut() {
        let text = clean(&"word ".repeat(2_000));
        assert!(text.chars().count() <= MAX_PROMPT_CHARS);
        assert!(text.ends_with('…'));
    }

    #[test]
    fn links_by_id_then_by_folder_and_time() {
        let sessions = vec![
            session(
                Agent::Codex,
                "c1",
                "/w/app",
                "2026-11-01T10:00:00Z",
                "2026-11-01T11:00:00Z",
            ),
            session(
                Agent::ClaudeCode,
                "a1",
                "/w/app",
                "2026-11-01T09:00:00Z",
                "2026-11-01T09:30:00Z",
            ),
        ];
        let at = |ts: &str| rfc3339_ms(ts);
        let mut list = vec![
            Prompt {
                agent: Agent::Codex,
                text: "x".into(),
                at_ms: at("2026-11-01T10:05:00Z"),
                cwd: None,
                session_id: Some("c1".into()),
                session: None,
                source: PromptSource::History,
            },
            Prompt {
                agent: Agent::ClaudeCode,
                text: "y".into(),
                at_ms: at("2026-11-01T09:10:00Z"),
                cwd: Some(PathBuf::from("/w/app")),
                session_id: None,
                session: None,
                source: PromptSource::History,
            },
            Prompt {
                agent: Agent::ClaudeCode,
                text: "z".into(),
                at_ms: at("2026-11-02T09:10:00Z"),
                cwd: Some(PathBuf::from("/w/app")),
                session_id: Some("gone".into()),
                session: None,
                source: PromptSource::History,
            },
        ];
        link(&mut list, &sessions);
        assert_eq!(list[0].session, Some(0));
        assert_eq!(list[0].cwd.as_deref(), Some(Path::new("/w/app")));
        assert_eq!(list[1].session, Some(1));
        assert_eq!(list[2].session, None);
    }

    #[test]
    fn reads_each_history_shape_and_falls_back_to_first_prompts() {
        let root = dir("shapes");
        let claude = root.join("claude");
        let codex = root.join("codex");
        let gemini = root.join("gemini");
        fs::create_dir_all(&claude).unwrap();
        fs::create_dir_all(&codex).unwrap();
        fs::create_dir_all(gemini.join("tmp/shop")).unwrap();
        fs::write(
            claude.join("history.jsonl"),
            format!(
                "{{\"display\":\"deploy with {GH}\",\"pastedContents\":{{}},\"timestamp\":1794000000000,\"project\":\"/w/shop\",\"sessionId\":\"a1\"}}\nnot json\n{{\"display\":\"  \",\"timestamp\":1}}\n"
            ),
        )
        .unwrap();
        fs::write(
            codex.join("history.jsonl"),
            "{\"session_id\":\"c1\",\"ts\":1794000100,\"text\":\"run the tests\"}\n",
        )
        .unwrap();
        fs::write(gemini.join("tmp/shop/.project_root"), "/w/shop\n").unwrap();
        fs::write(
            gemini.join("tmp/shop/logs.json"),
            "[{\"sessionId\":\"g1\",\"messageId\":0,\"type\":\"user\",\"message\":\"explain the cart\",\"timestamp\":\"2026-10-30T09:00:00.000Z\"},{\"sessionId\":\"g1\",\"messageId\":1,\"type\":\"gemini\",\"message\":\"no\"}]",
        )
        .unwrap();
        let mut pi = session(
            Agent::Pi,
            "p1",
            "/w/other",
            "2026-10-01T00:00:00Z",
            "2026-10-01T01:00:00Z",
        );
        pi.first_prompt = Some("trim the bundle".into());
        let sessions = vec![pi];
        let roots = PromptRoots {
            claude: Some(claude),
            codex: Some(codex),
            gemini: Some(gemini),
        };
        let report = prompts(&roots, &sessions, &PromptOptions::default());
        assert_eq!(report.total, 4);
        assert_eq!(report.skipped_lines, 1);
        let agents: Vec<(Agent, PromptCoverage, usize)> = report
            .agents
            .iter()
            .map(|a| (a.agent.clone(), a.coverage, a.count))
            .collect();
        assert_eq!(
            agents,
            vec![
                (Agent::ClaudeCode, PromptCoverage::History, 1),
                (Agent::Codex, PromptCoverage::History, 1),
                (Agent::GeminiCli, PromptCoverage::History, 1),
                (Agent::Pi, PromptCoverage::FirstPrompts, 1),
            ]
        );
        // Newest first: Codex (…100 s), Claude (…000 s), Gemini (Oct 30), Pi (Oct 1).
        assert_eq!(report.prompts[0].text, "run the tests");
        assert_eq!(report.prompts[1].text, "deploy with ***");
        assert_eq!(report.prompts[2].cwd.as_deref(), Some(Path::new("/w/shop")));
        assert_eq!(report.prompts[3].session, Some(0));
        assert_eq!(report.prompts[3].source, PromptSource::FirstPrompt);

        let filtered = prompts(
            &roots,
            &sessions,
            &PromptOptions {
                since_ms: rfc3339_ms("2026-10-15T00:00:00Z"),
                project: Some(PathBuf::from("/w/shop")),
                query: Some("CART".into()),
                ..PromptOptions::default()
            },
        );
        assert_eq!(filtered.total, 1);
        assert_eq!(filtered.prompts[0].agent, Agent::GeminiCli);
        assert_eq!(filtered.projects[0].cwd, PathBuf::from("/w/shop"));
        fs::remove_dir_all(root).unwrap();
    }
}
