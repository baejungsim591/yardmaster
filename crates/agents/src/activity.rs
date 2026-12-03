//! Activity: the shell commands agents ran and the files they wrote or edited, across
//! sessions, read-only.
//!
//! Built on [`hygiene::audit`](crate::hygiene::audit), so a command carries the same
//! risk flags the per-session audit shows and a file change uses the same tool
//! classification. Three steps, so a client can cache the expensive middle one:
//!
//! 1. [`select`]: which sessions fall in the filters (agent, project, time), from the
//!    scan alone.
//! 2. [`read_many`]: each selected session's [`SessionActivity`], read in parallel
//!    (one transcript per thread, at most 8 threads).
//! 3. [`command_report`] and [`file_report`]: rows across sessions, newest first, with
//!    the risky-only, time, and text filters.
//!
//! Command text and paths are masked here ([`mask_secrets`]) before any client sees
//! them. Commands are at most 200 characters (the audit's cut). A tool call without
//! its own timestamp (Cursor records none) takes its session's last activity time and
//! is marked untimed.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;

use serde::Serialize;
use yardmaster_core::Agent;

use crate::hygiene::audit::targets_of;
use crate::hygiene::{audit, mask_secrets, ActionKind, Risk};
use crate::model::Session;
use crate::usage::rfc3339_ms;

/// Upper bound on worker threads in [`read_many`].
const MAX_THREADS: usize = 8;

/// Touches kept per file in a [`FileSummary`], newest first.
pub const MAX_TOUCHES: usize = 20;

/// One shell command a session ran.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommandRun {
    /// When, milliseconds since the Unix epoch, as the vendor recorded it.
    pub at_ms: Option<u64>,
    /// The vendor's tool name (`Bash`, `shell`, `run_shell_command`, …).
    pub tool: String,
    /// The command on one line, secrets masked, at most 200 characters.
    pub text: String,
    /// Why it deserves a look, from the audit; empty for most commands.
    pub risks: Vec<Risk>,
}

/// One file a session wrote or edited.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileChange {
    /// When, milliseconds since the Unix epoch, as the vendor recorded it.
    pub at_ms: Option<u64>,
    /// The vendor's tool name (`Edit`, `apply_patch`, `write_file`, …).
    pub tool: String,
    /// [`ActionKind::Write`] (written whole) or [`ActionKind::Edit`] (edited, patched,
    /// or deleted).
    pub kind: ActionKind,
    /// The file; a relative path recorded by the agent is joined to the session's
    /// folder.
    pub path: PathBuf,
}

/// What one session ran and changed, in transcript order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SessionActivity {
    /// Shell commands.
    pub commands: Vec<CommandRun>,
    /// Files written or edited.
    pub files: Vec<FileChange>,
}

/// Read one session's commands and file changes.
///
/// # Errors
///
/// When the transcript cannot be read.
pub fn session_activity(session: &Session) -> crate::Result<SessionActivity> {
    let audit = audit(session)?;
    let mut out = SessionActivity::default();
    for action in audit.actions {
        let at_ms = action.at.as_deref().and_then(rfc3339_ms);
        match action.kind {
            ActionKind::Command => {
                let Some(text) = action.detail.as_deref().map(mask_secrets) else {
                    continue;
                };
                out.commands.push(CommandRun {
                    at_ms,
                    tool: action.tool,
                    text,
                    risks: action.risks,
                });
            }
            ActionKind::Write | ActionKind::Edit => {
                for target in targets_of(action.kind, action.detail.as_deref()) {
                    out.files.push(FileChange {
                        at_ms,
                        tool: action.tool.clone(),
                        kind: action.kind,
                        path: resolve(&mask_secrets(&target), session.cwd.as_deref()),
                    });
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

/// `path` as recorded, joined to `cwd` when relative.
fn resolve(path: &str, cwd: Option<&Path>) -> PathBuf {
    let p = PathBuf::from(path);
    match cwd {
        Some(dir) if p.is_relative() => dir.join(p),
        _ => p,
    }
}

/// Each of `indices` (into `sessions`) with its activity, read in parallel, in the
/// order given; `None` when the transcript cannot be read.
#[must_use]
pub fn read_many(sessions: &[Session], indices: &[usize]) -> Vec<(usize, Option<SessionActivity>)> {
    read_parallel(sessions, indices, |s| session_activity(s).ok())
}

/// `read` applied to each of `indices` (into `sessions`) on up to 8 threads, in the
/// order given; `None` where `read` gives none (or the index is out of range).
pub(crate) fn read_parallel<T, F>(
    sessions: &[Session],
    indices: &[usize],
    read: F,
) -> Vec<(usize, Option<T>)>
where
    T: Send,
    F: Fn(&Session) -> Option<T> + Sync,
{
    let next = AtomicUsize::new(0);
    let found: Mutex<Vec<(usize, usize, Option<T>)>> = Mutex::new(Vec::new());
    let threads = thread::available_parallelism()
        .map_or(2, std::num::NonZeroUsize::get)
        .clamp(1, MAX_THREADS)
        .min(indices.len().max(1));
    thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let mut local = Vec::new();
                loop {
                    let n = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&i) = indices.get(n) else {
                        break;
                    };
                    let activity = sessions.get(i).and_then(&read);
                    local.push((n, i, activity));
                }
                if let Ok(mut f) = found.lock() {
                    f.extend(local);
                }
            });
        }
    });
    let mut out = found.into_inner().unwrap_or_default();
    out.sort_by_key(|(n, _, _)| *n);
    out.into_iter().map(|(_, i, a)| (i, a)).collect()
}

/// Filters for [`select`], [`command_report`], and [`file_report`]. The default keeps
/// everything.
#[derive(Debug, Clone, Default)]
pub struct ActivityOptions {
    /// Only activity at or after this time (milliseconds since the Unix epoch).
    pub since_ms: Option<u64>,
    /// Only this agent's sessions.
    pub agent: Option<Agent>,
    /// Only sessions whose folder is this one or below it.
    pub project: Option<PathBuf>,
    /// Only commands with at least one risk flag ([`command_report`] only).
    pub risky_only: bool,
    /// Only commands, or files, whose (masked) text or path contains this,
    /// case-insensitively.
    pub query: Option<String>,
    /// Most rows returned (commands, or files per project); 0 means all.
    pub limit: usize,
}

/// A session's last known time: last activity, else file modification, else start.
#[must_use]
pub fn session_time(session: &Session) -> Option<u64> {
    session
        .last_activity_at
        .as_deref()
        .and_then(rfc3339_ms)
        .or(session.modified_ms)
        .or_else(|| session.started_at.as_deref().and_then(rfc3339_ms))
}

/// Indices of `sessions` that match the agent and project filters and were active at
/// or after `since_ms` (a session with no known time is left out when it is set).
#[must_use]
pub fn select(sessions: &[Session], options: &ActivityOptions) -> Vec<usize> {
    sessions
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            options.agent.as_ref().is_none_or(|a| *a == s.agent)
                && options
                    .project
                    .as_deref()
                    .is_none_or(|dir| s.cwd.as_deref().is_some_and(|c| c.starts_with(dir)))
                && options
                    .since_ms
                    .is_none_or(|since| session_time(s).is_some_and(|t| t >= since))
        })
        .map(|(i, _)| i)
        .collect()
}

/// One command in [`CommandReport`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommandRow {
    /// The session, as an index into the `sessions` given to [`command_report`].
    pub session: usize,
    /// The session's agent.
    pub agent: Agent,
    /// The session's folder.
    pub cwd: Option<PathBuf>,
    /// When: the vendor's time for the call, else the session's last activity.
    pub at_ms: Option<u64>,
    /// Whether `at_ms` is the call's own time.
    pub timed: bool,
    /// The vendor's tool name.
    pub tool: String,
    /// The command, secrets masked.
    pub text: String,
    /// Risk flags.
    pub risks: Vec<Risk>,
}

/// Commands across sessions.
#[derive(Debug, Clone, Default, Serialize)]
pub struct CommandReport {
    /// Matching commands, newest first, at most `limit`.
    pub commands: Vec<CommandRow>,
    /// Matching commands before the limit.
    pub total: usize,
    /// Matching commands with at least one risk flag (before `risky_only`).
    pub risky: usize,
    /// Sessions with at least one matching command.
    pub sessions: usize,
    /// Agents whose matching commands carry no time of their own.
    pub untimed: Vec<Agent>,
}

/// Commands from `read` (session index and its activity, as from [`read_many`]),
/// filtered by time, risk, and text, newest first.
#[must_use]
pub fn command_report(
    sessions: &[Session],
    read: &[(usize, &SessionActivity)],
    options: &ActivityOptions,
) -> CommandReport {
    let query = lower_query(options.query.as_deref());
    let mut report = CommandReport::default();
    let mut rows = Vec::new();
    let mut with_rows = 0usize;
    for &(i, activity) in read {
        let Some(session) = sessions.get(i) else {
            continue;
        };
        let fallback = session_time(session);
        let before = rows.len();
        for c in &activity.commands {
            let at_ms = c.at_ms.or(fallback);
            if !in_range(at_ms, options.since_ms)
                || query
                    .as_deref()
                    .is_some_and(|q| !c.text.to_lowercase().contains(q))
            {
                continue;
            }
            if !c.risks.is_empty() {
                report.risky += 1;
            } else if options.risky_only {
                continue;
            }
            if c.at_ms.is_none() && !report.untimed.contains(&session.agent) {
                report.untimed.push(session.agent.clone());
            }
            rows.push(CommandRow {
                session: i,
                agent: session.agent.clone(),
                cwd: session.cwd.clone(),
                at_ms,
                timed: c.at_ms.is_some(),
                tool: c.tool.clone(),
                text: c.text.clone(),
                risks: c.risks.clone(),
            });
        }
        if rows.len() > before {
            with_rows += 1;
        }
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.at_ms));
    report.total = rows.len();
    report.sessions = with_rows;
    if options.limit > 0 {
        rows.truncate(options.limit);
    }
    report.commands = rows;
    report
}

/// One change to a file in a [`FileSummary`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileTouch {
    /// The session, as an index into the `sessions` given to [`file_report`].
    pub session: usize,
    /// The session's agent.
    pub agent: Agent,
    /// When: the vendor's time for the call, else the session's last activity.
    pub at_ms: Option<u64>,
    /// Whether `at_ms` is the call's own time.
    pub timed: bool,
    /// Written whole or edited.
    pub kind: ActionKind,
    /// The vendor's tool name.
    pub tool: String,
}

/// One file agents changed, within a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileSummary {
    /// The file.
    pub path: PathBuf,
    /// The path below the project folder, when it is below it.
    pub relative: Option<PathBuf>,
    /// The latest change.
    pub last_ms: Option<u64>,
    /// Changes in the time range.
    pub changes: usize,
    /// Agents that changed it, in order of first appearance.
    pub agents: Vec<Agent>,
    /// The changes, newest first, at most [`MAX_TOUCHES`].
    pub touches: Vec<FileTouch>,
}

/// The files agents changed in one project folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectFiles {
    /// The sessions' folder; `None` for sessions without one.
    pub project: Option<PathBuf>,
    /// The latest change in the project.
    pub last_ms: Option<u64>,
    /// Files, most recently changed first, at most `limit`.
    pub files: Vec<FileSummary>,
    /// Files before the limit.
    pub total: usize,
}

/// Files across sessions, grouped by project.
#[derive(Debug, Clone, Default, Serialize)]
pub struct FileReport {
    /// Projects, most recently changed first.
    pub projects: Vec<ProjectFiles>,
    /// Distinct files across projects (before the limit).
    pub files: usize,
    /// Changes across projects.
    pub changes: usize,
    /// Agents whose matching changes carry no time of their own.
    pub untimed: Vec<Agent>,
}

/// Files from `read`, grouped by the session's folder, filtered by time and path text.
#[must_use]
pub fn file_report(
    sessions: &[Session],
    read: &[(usize, &SessionActivity)],
    options: &ActivityOptions,
) -> FileReport {
    let query = lower_query(options.query.as_deref());
    let mut report = FileReport::default();
    let mut by_project: BTreeMap<Option<PathBuf>, HashMap<PathBuf, FileSummary>> = BTreeMap::new();
    for &(i, activity) in read {
        let Some(session) = sessions.get(i) else {
            continue;
        };
        let fallback = session_time(session);
        for f in &activity.files {
            let at_ms = f.at_ms.or(fallback);
            if !in_range(at_ms, options.since_ms)
                || query
                    .as_deref()
                    .is_some_and(|q| !f.path.to_string_lossy().to_lowercase().contains(q))
            {
                continue;
            }
            if f.at_ms.is_none() && !report.untimed.contains(&session.agent) {
                report.untimed.push(session.agent.clone());
            }
            report.changes += 1;
            let files = by_project.entry(session.cwd.clone()).or_default();
            let entry = files.entry(f.path.clone()).or_insert_with(|| FileSummary {
                path: f.path.clone(),
                relative: session
                    .cwd
                    .as_deref()
                    .and_then(|dir| f.path.strip_prefix(dir).ok())
                    .filter(|r| !r.as_os_str().is_empty())
                    .map(Path::to_path_buf),
                last_ms: None,
                changes: 0,
                agents: Vec::new(),
                touches: Vec::new(),
            });
            entry.changes += 1;
            entry.last_ms = entry.last_ms.max(at_ms);
            if !entry.agents.contains(&session.agent) {
                entry.agents.push(session.agent.clone());
            }
            entry.touches.push(FileTouch {
                session: i,
                agent: session.agent.clone(),
                at_ms,
                timed: f.at_ms.is_some(),
                kind: f.kind,
                tool: f.tool.clone(),
            });
        }
    }
    for (project, files) in by_project {
        let mut files: Vec<FileSummary> = files.into_values().collect();
        for f in &mut files {
            f.touches.sort_by_key(|t| std::cmp::Reverse(t.at_ms));
            f.touches.truncate(MAX_TOUCHES);
        }
        files.sort_by(|a, b| b.last_ms.cmp(&a.last_ms).then_with(|| a.path.cmp(&b.path)));
        report.files += files.len();
        let total = files.len();
        let last_ms = files.first().and_then(|f| f.last_ms);
        if options.limit > 0 {
            files.truncate(options.limit);
        }
        report.projects.push(ProjectFiles {
            project,
            last_ms,
            files,
            total,
        });
    }
    report.projects.sort_by(|a, b| {
        b.last_ms
            .cmp(&a.last_ms)
            .then_with(|| a.project.cmp(&b.project))
    });
    report
}

fn lower_query(query: Option<&str>) -> Option<String> {
    query
        .map(|q| q.trim().to_lowercase())
        .filter(|q| !q.is_empty())
}

fn in_range(at_ms: Option<u64>, since_ms: Option<u64>) -> bool {
    since_ms.is_none_or(|since| at_ms.is_some_and(|at| at >= since))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(agent: Agent, id: &str, cwd: &str, end: &str) -> Session {
        let mut s = Session::new(agent, id.into(), PathBuf::from("x.jsonl"));
        s.cwd = Some(PathBuf::from(cwd));
        s.last_activity_at = Some(end.into());
        s
    }

    fn cmd(at: Option<&str>, text: &str, risks: Vec<Risk>) -> CommandRun {
        CommandRun {
            at_ms: at.and_then(rfc3339_ms),
            tool: "Bash".into(),
            text: text.into(),
            risks,
        }
    }

    fn change(at: Option<&str>, path: &str, kind: ActionKind) -> FileChange {
        FileChange {
            at_ms: at.and_then(rfc3339_ms),
            tool: "Edit".into(),
            kind,
            path: PathBuf::from(path),
        }
    }

    #[test]
    fn resolves_relative_paths_against_the_session_folder() {
        assert_eq!(
            resolve("src/a.rs", Some(Path::new("/w/app"))),
            PathBuf::from("/w/app/src/a.rs")
        );
        assert_eq!(
            resolve("/etc/hosts", Some(Path::new("/w/app"))),
            PathBuf::from("/etc/hosts")
        );
        assert_eq!(resolve("a.rs", None), PathBuf::from("a.rs"));
    }

    #[test]
    fn selects_by_agent_project_and_time() {
        let sessions = vec![
            session(Agent::ClaudeCode, "a", "/w/app", "2026-11-10T00:00:00Z"),
            session(Agent::Codex, "b", "/w/app/sub", "2026-11-01T00:00:00Z"),
            session(Agent::Codex, "c", "/w/other", "2026-11-12T00:00:00Z"),
        ];
        let all = select(&sessions, &ActivityOptions::default());
        assert_eq!(all, vec![0, 1, 2]);
        let picked = select(
            &sessions,
            &ActivityOptions {
                since_ms: rfc3339_ms("2026-10-31T00:00:00Z"),
                agent: Some(Agent::Codex),
                project: Some(PathBuf::from("/w/app")),
                ..ActivityOptions::default()
            },
        );
        assert_eq!(picked, vec![1]);
    }

    #[test]
    fn commands_newest_first_with_risky_filter_and_untimed_fallback() {
        let sessions = vec![
            session(Agent::ClaudeCode, "a", "/w/app", "2026-11-10T00:00:00Z"),
            session(Agent::Cursor, "b", "/w/app", "2026-11-11T00:00:00Z"),
        ];
        let a = SessionActivity {
            commands: vec![
                cmd(Some("2026-11-09T10:00:00Z"), "cargo test", vec![]),
                cmd(
                    Some("2026-11-09T11:00:00Z"),
                    "rm -rf target",
                    vec![Risk::Destructive],
                ),
                cmd(Some("2026-10-01T11:00:00Z"), "ls", vec![]),
            ],
            files: vec![],
        };
        let b = SessionActivity {
            commands: vec![cmd(None, "npm install", vec![Risk::Install])],
            files: vec![],
        };
        let read = [(0, &a), (1, &b)];
        let options = ActivityOptions {
            since_ms: rfc3339_ms("2026-11-01T00:00:00Z"),
            ..ActivityOptions::default()
        };
        let report = command_report(&sessions, &read, &options);
        let texts: Vec<&str> = report.commands.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, vec!["npm install", "rm -rf target", "cargo test"]);
        assert_eq!(report.risky, 2);
        assert_eq!(report.sessions, 2);
        assert!(!report.commands[0].timed);
        assert_eq!(report.untimed, vec![Agent::Cursor]);

        let risky = command_report(
            &sessions,
            &read,
            &ActivityOptions {
                risky_only: true,
                query: Some("RM".into()),
                ..options
            },
        );
        assert_eq!(risky.total, 1);
        assert_eq!(risky.commands[0].session, 0);
    }

    #[test]
    fn files_group_by_project_with_touches_newest_first() {
        let sessions = vec![
            session(Agent::ClaudeCode, "a", "/w/app", "2026-11-10T00:00:00Z"),
            session(Agent::Codex, "b", "/w/app", "2026-11-11T00:00:00Z"),
            session(Agent::Codex, "c", "/w/other", "2026-11-05T00:00:00Z"),
        ];
        let a = SessionActivity {
            commands: vec![],
            files: vec![
                change(
                    Some("2026-11-09T10:00:00Z"),
                    "/w/app/src/a.rs",
                    ActionKind::Edit,
                ),
                change(
                    Some("2026-11-09T09:00:00Z"),
                    "/w/app/README.md",
                    ActionKind::Write,
                ),
            ],
        };
        let b = SessionActivity {
            commands: vec![],
            files: vec![change(
                Some("2026-11-11T08:00:00Z"),
                "/w/app/src/a.rs",
                ActionKind::Edit,
            )],
        };
        let c = SessionActivity {
            commands: vec![],
            files: vec![change(
                Some("2026-11-05T08:00:00Z"),
                "/tmp/x",
                ActionKind::Write,
            )],
        };
        let read = [(0, &a), (1, &b), (2, &c)];
        let report = file_report(&sessions, &read, &ActivityOptions::default());
        assert_eq!(report.files, 3);
        assert_eq!(report.changes, 4);
        assert_eq!(report.projects.len(), 2);
        let app = &report.projects[0];
        assert_eq!(app.project.as_deref(), Some(Path::new("/w/app")));
        assert_eq!(
            app.files[0].relative.as_deref(),
            Some(Path::new("src/a.rs"))
        );
        assert_eq!(app.files[0].changes, 2);
        assert_eq!(app.files[0].agents, vec![Agent::ClaudeCode, Agent::Codex]);
        assert_eq!(app.files[0].touches[0].session, 1);
        let other = &report.projects[1];
        assert_eq!(other.files[0].relative, None);

        let filtered = file_report(
            &sessions,
            &read,
            &ActivityOptions {
                query: Some("readme".into()),
                ..ActivityOptions::default()
            },
        );
        assert_eq!(filtered.files, 1);
        assert_eq!(filtered.projects.len(), 1);
    }
}
