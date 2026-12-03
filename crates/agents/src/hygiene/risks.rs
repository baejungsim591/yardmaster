//! Risks: every risky action across agents and sessions in a time window, read-only.
//!
//! Built on [`audit`]: the same classification and [`Risk`] flags, kept only for the
//! actions with at least one risk. Two steps, so a client can cache the expensive
//! first one per session (keyed by the session's modification time and size):
//!
//! 1. [`session_risks`] / [`read_many`]: one session's risky actions, detail masked
//!    with [`mask_secrets`], in transcript order.
//! 2. [`risk_feed`]: rows across sessions in the window, newest first, the same detail
//!    and risks within one session collapsed into one row with a count, and counts per
//!    risk, agent, and project for filter chips.
//!
//! Each facet's counts apply the other facets' filters but not its own, so a chip
//! says how many rows picking it would show.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::Serialize;
use yardmaster_core::Agent;

use crate::activity::{read_parallel, select, session_time, ActivityOptions};
use crate::hygiene::{audit, mask_secrets, ActionKind, Audit, Risk};
use crate::model::Session;
use crate::usage::rfc3339_ms;

/// Days the feed covers when the caller does not say.
pub const DEFAULT_DAYS: u32 = 7;

/// One risky tool call of one session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RiskyAction {
    /// Position among the session's tool calls, from 0 (the audit's `index`).
    pub index: usize,
    /// When, milliseconds since the Unix epoch, as the vendor recorded it.
    pub at_ms: Option<u64>,
    /// What kind of action.
    pub kind: ActionKind,
    /// The vendor's tool name.
    pub tool: String,
    /// The command, path, or URL, secrets masked, at most 200 characters.
    pub detail: Option<String>,
    /// Why it deserves a look; never empty.
    pub risks: Vec<Risk>,
}

/// One session's risky actions, in transcript order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SessionRisks {
    /// The actions with at least one risk.
    pub actions: Vec<RiskyAction>,
}

impl SessionRisks {
    /// The risky actions of an audit, detail masked.
    #[must_use]
    pub fn from_audit(audit: &Audit) -> Self {
        let actions = audit
            .actions
            .iter()
            .filter(|a| !a.risks.is_empty())
            .map(|a| RiskyAction {
                index: a.index,
                at_ms: a.at.as_deref().and_then(rfc3339_ms),
                kind: a.kind,
                tool: a.tool.clone(),
                detail: a.detail.as_deref().map(mask_secrets),
                risks: a.risks.clone(),
            })
            .collect();
        Self { actions }
    }
}

/// Read one session's risky actions.
///
/// # Errors
///
/// When the transcript cannot be read.
pub fn session_risks(session: &Session) -> crate::Result<SessionRisks> {
    Ok(SessionRisks::from_audit(&audit(session)?))
}

/// Each of `indices` (into `sessions`) with its risky actions, read in parallel (at
/// most 8 threads), in the order given; `None` when the transcript cannot be read.
#[must_use]
pub fn read_many(sessions: &[Session], indices: &[usize]) -> Vec<(usize, Option<SessionRisks>)> {
    read_parallel(sessions, indices, |s| session_risks(s).ok())
}

/// Indices of `sessions` active at or after `since_ms` (all when `None`): the ones
/// [`risk_feed`] needs read.
#[must_use]
pub fn sessions_in_window(sessions: &[Session], since_ms: Option<u64>) -> Vec<usize> {
    select(
        sessions,
        &ActivityOptions {
            since_ms,
            ..ActivityOptions::default()
        },
    )
}

/// Filters for [`risk_feed`]. The default keeps everything.
#[derive(Debug, Clone, Default)]
pub struct RiskOptions {
    /// Only actions at or after this time (milliseconds since the Unix epoch). An
    /// action without its own time takes its session's last activity.
    pub since_ms: Option<u64>,
    /// Only this risk.
    pub risk: Option<Risk>,
    /// Only this agent's sessions.
    pub agent: Option<Agent>,
    /// Only sessions whose folder is exactly this one.
    pub project: Option<PathBuf>,
    /// Most rows returned; 0 means all.
    pub limit: usize,
}

/// One row of the feed: an action, or identical ones of one session collapsed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RiskRow {
    /// Index into the sessions given to [`risk_feed`].
    pub session: usize,
    /// The agent that ran it.
    pub agent: Agent,
    /// The session's folder.
    pub cwd: Option<PathBuf>,
    /// The newest occurrence's position among the session's tool calls.
    pub index: usize,
    /// The newest occurrence's time; the session's last activity when untimed.
    pub at_ms: Option<u64>,
    /// False when the vendor recorded no time for the call (Cursor).
    pub timed: bool,
    /// What kind of action.
    pub kind: ActionKind,
    /// The vendor's tool name.
    pub tool: String,
    /// The command, path, or URL, secrets masked.
    pub detail: Option<String>,
    /// Why it deserves a look.
    pub risks: Vec<Risk>,
    /// How many times the session did exactly this in the window.
    pub count: u32,
}

/// Actions with one risk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RiskCount {
    /// The risk.
    pub risk: Risk,
    /// Actions (not rows) with it.
    pub count: u32,
}

/// Risky actions of one agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AgentCount {
    /// The agent.
    pub agent: Agent,
    /// Actions.
    pub count: u32,
}

/// Risky actions in one project folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectCount {
    /// The session folder; `None` for sessions without one.
    pub project: Option<PathBuf>,
    /// Actions.
    pub count: u32,
}

/// Risky actions across sessions.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RiskFeed {
    /// Newest first, at most `limit`.
    pub rows: Vec<RiskRow>,
    /// Rows that match before the limit.
    pub total: usize,
    /// Actions in those rows (each row's `count` summed).
    pub actions: u32,
    /// Sessions with at least one matching row.
    pub sessions: usize,
    /// Sessions read.
    pub scanned: usize,
    /// Sessions whose transcript could not be read.
    pub unreadable: usize,
    /// Per risk, in the order risks are declared; risks with none left out.
    pub by_risk: Vec<RiskCount>,
    /// Per agent, most first.
    pub by_agent: Vec<AgentCount>,
    /// Per project folder, most first.
    pub by_project: Vec<ProjectCount>,
    /// Anything the feed could not do.
    pub notes: Vec<String>,
}

/// Collapse key within one session: identical kind, detail, and risks.
type Same<'a> = (ActionKind, Option<&'a str>, &'a [Risk]);

/// The feed over `read` (pairs of an index into `sessions` and that session's risky
/// actions); `unreadable` sessions are counted in a note.
#[must_use]
pub fn risk_feed(
    sessions: &[Session],
    read: &[(usize, &SessionRisks)],
    unreadable: usize,
    options: &RiskOptions,
) -> RiskFeed {
    let mut feed = RiskFeed {
        scanned: read.len(),
        unreadable,
        ..RiskFeed::default()
    };
    let mut tally = Tally::default();
    let mut rows: Vec<RiskRow> = Vec::new();
    let mut with_rows = 0;

    for &(i, risks) in read {
        let Some(session) = sessions.get(i) else {
            continue;
        };
        let fallback = session_time(session);
        let agent_ok = options.agent.as_ref().is_none_or(|a| *a == session.agent);
        let project_ok = options
            .project
            .as_deref()
            .is_none_or(|p| session.cwd.as_deref() == Some(p));
        let mut collapsed: HashMap<Same<'_>, usize> = HashMap::new();
        let mut mine: Vec<RiskRow> = Vec::new();
        for action in &risks.actions {
            let at_ms = action.at_ms.or(fallback);
            if !in_window(at_ms, options.since_ms) {
                continue;
            }
            let risk_ok = options.risk.is_none_or(|r| action.risks.contains(&r));
            if agent_ok && project_ok {
                for r in &action.risks {
                    *tally.risk.entry(*r).or_default() += 1;
                }
            }
            if risk_ok && project_ok {
                *tally.agent.entry(session.agent.clone()).or_default() += 1;
            }
            if risk_ok && agent_ok {
                *tally.project.entry(session.cwd.clone()).or_default() += 1;
            }
            if !(risk_ok && agent_ok && project_ok) {
                continue;
            }
            let key = (
                action.kind,
                action.detail.as_deref(),
                action.risks.as_slice(),
            );
            if let Some(&n) = collapsed.get(&key) {
                let row = &mut mine[n];
                row.count += 1;
                if at_ms >= row.at_ms {
                    row.at_ms = at_ms;
                    row.index = action.index;
                    row.timed = action.at_ms.is_some();
                }
                continue;
            }
            collapsed.insert(key, mine.len());
            mine.push(RiskRow {
                session: i,
                agent: session.agent.clone(),
                cwd: session.cwd.clone(),
                index: action.index,
                at_ms,
                timed: action.at_ms.is_some(),
                kind: action.kind,
                tool: action.tool.clone(),
                detail: action.detail.clone(),
                risks: action.risks.clone(),
                count: 1,
            });
        }
        if !mine.is_empty() {
            with_rows += 1;
        }
        rows.extend(mine);
    }

    // Newest first; untimed last; then by session and newest action.
    rows.sort_by(|a, b| {
        b.at_ms
            .cmp(&a.at_ms)
            .then(a.session.cmp(&b.session))
            .then(b.index.cmp(&a.index))
    });
    feed.total = rows.len();
    feed.actions = rows.iter().map(|r| r.count).sum();
    feed.sessions = with_rows;
    if options.limit > 0 {
        rows.truncate(options.limit);
    }
    feed.rows = rows;

    tally.into_feed(&mut feed);

    if unreadable > 0 {
        feed.notes.push(format!(
            "{unreadable} {} could not be read",
            if unreadable == 1 {
                "session"
            } else {
                "sessions"
            }
        ));
    }
    feed
}

/// Actions per facet value while the feed is built.
#[derive(Default)]
struct Tally {
    risk: HashMap<Risk, u32>,
    agent: HashMap<Agent, u32>,
    project: HashMap<Option<PathBuf>, u32>,
}

impl Tally {
    /// Sorted into the feed: risks in declaration order, agents and projects most first.
    fn into_feed(self, feed: &mut RiskFeed) {
        let mut risks: Vec<RiskCount> = self
            .risk
            .into_iter()
            .map(|(risk, count)| RiskCount { risk, count })
            .collect();
        risks.sort_by_key(|c| c.risk);
        feed.by_risk = risks;
        let mut agents: Vec<AgentCount> = self
            .agent
            .into_iter()
            .map(|(agent, count)| AgentCount { agent, count })
            .collect();
        agents.sort_by(|a, b| {
            b.count
                .cmp(&a.count)
                .then_with(|| a.agent.label().cmp(&b.agent.label()))
        });
        feed.by_agent = agents;
        let mut projects: Vec<ProjectCount> = self
            .project
            .into_iter()
            .map(|(project, count)| ProjectCount { project, count })
            .collect();
        projects.sort_by(|a, b| {
            b.count
                .cmp(&a.count)
                .then_with(|| a.project.cmp(&b.project))
        });
        feed.by_project = projects;
    }
}

/// Select, read, and build the feed in one call (no cache): for the CLI and the MCP
/// server.
#[must_use]
pub fn risk_feed_for(sessions: &[Session], options: &RiskOptions) -> RiskFeed {
    let picked = sessions_in_window(sessions, options.since_ms);
    let read = read_many(sessions, &picked);
    let unreadable = read.iter().filter(|(_, r)| r.is_none()).count();
    let refs: Vec<(usize, &SessionRisks)> = read
        .iter()
        .filter_map(|(i, r)| r.as_ref().map(|r| (*i, r)))
        .collect();
    risk_feed(sessions, &refs, unreadable, options)
}

fn in_window(at_ms: Option<u64>, since_ms: Option<u64>) -> bool {
    since_ms.is_none_or(|since| at_ms.is_some_and(|at| at >= since))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hygiene::Action;

    const HOUR: u64 = 60 * 60 * 1000;

    fn session(agent: Agent, id: &str, cwd: &str, last_ms: u64) -> Session {
        let mut s = Session::new(agent, id.into(), PathBuf::from("x.jsonl"));
        s.cwd = Some(PathBuf::from(cwd));
        s.modified_ms = Some(last_ms);
        s
    }

    fn act(index: usize, at_ms: Option<u64>, detail: &str, risks: &[Risk]) -> RiskyAction {
        RiskyAction {
            index,
            at_ms,
            kind: ActionKind::Command,
            tool: "Bash".into(),
            detail: Some(detail.into()),
            risks: risks.to_vec(),
        }
    }

    fn feed(sessions: &[Session], read: &[SessionRisks], options: &RiskOptions) -> RiskFeed {
        let refs: Vec<(usize, &SessionRisks)> = read.iter().enumerate().collect();
        risk_feed(sessions, &refs, 0, options)
    }

    #[test]
    fn only_risky_actions_are_kept_and_their_detail_is_masked() {
        let a = Audit {
            actions: vec![
                Action {
                    index: 0,
                    at: Some("2026-11-30T10:00:00Z".into()),
                    kind: ActionKind::Command,
                    tool: "Bash".into(),
                    detail: Some("cargo test".into()),
                    risks: vec![],
                },
                Action {
                    index: 1,
                    at: Some("2026-11-30T10:01:00Z".into()),
                    kind: ActionKind::Command,
                    tool: "Bash".into(),
                    detail: Some(
                        "curl -H 'Authorization: Bearer ghp_abcdefghijklmnopqrstuvwxyz0123456789' https://api.example.invalid"
                            .into(),
                    ),
                    risks: vec![Risk::Network],
                },
            ],
            ..Audit::default()
        };
        let r = SessionRisks::from_audit(&a);
        assert_eq!(r.actions.len(), 1);
        assert_eq!(r.actions[0].index, 1);
        assert!(r.actions[0].at_ms.is_some());
        let detail = r.actions[0].detail.as_deref().unwrap();
        assert!(!detail.contains("ghp_abcdefghijklmnopqrstuvwxyz0123456789"));
        assert!(detail.contains("curl"));
    }

    #[test]
    fn the_window_keeps_recent_actions_and_untimed_ones_take_the_session_time() {
        let now = 1000 * HOUR;
        let sessions = [
            session(Agent::ClaudeCode, "a", "/p/a", now),
            session(Agent::Cursor, "b", "/p/b", now - 10 * 24 * HOUR),
        ];
        let read = [
            SessionRisks {
                actions: vec![
                    act(
                        0,
                        Some(now - 9 * 24 * HOUR),
                        "rm -rf old",
                        &[Risk::Destructive],
                    ),
                    act(1, Some(now - HOUR), "rm -rf new", &[Risk::Destructive]),
                    act(2, None, "sudo ls", &[Risk::Privileged]),
                ],
            },
            SessionRisks {
                actions: vec![act(0, None, "rm -rf cursor", &[Risk::Destructive])],
            },
        ];
        let options = RiskOptions {
            since_ms: Some(now - 7 * 24 * HOUR),
            ..RiskOptions::default()
        };
        let f = feed(&sessions, &read, &options);
        let details: Vec<_> = f
            .rows
            .iter()
            .map(|r| r.detail.as_deref().unwrap())
            .collect();
        // Untimed `sudo ls` takes the session's time (now), newest first.
        assert_eq!(details, ["sudo ls", "rm -rf new"]);
        assert!(!f.rows[0].timed && f.rows[1].timed);
        assert_eq!((f.total, f.actions, f.sessions, f.scanned), (2, 2, 1, 2));
        // Without a window everything is there.
        let all = feed(&sessions, &read, &RiskOptions::default());
        assert_eq!(all.total, 4);
    }

    #[test]
    fn identical_actions_of_one_session_collapse_into_one_row() {
        let sessions = [
            session(Agent::Codex, "a", "/p/a", 10 * HOUR),
            session(Agent::Codex, "b", "/p/a", 10 * HOUR),
        ];
        let same = |i, at| act(i, Some(at), "git push --force", &[Risk::GitRewrite]);
        let read = [
            SessionRisks {
                actions: vec![
                    same(0, HOUR),
                    act(
                        1,
                        Some(2 * HOUR),
                        "git push --force",
                        &[Risk::GitRewrite, Risk::Network],
                    ),
                    same(5, 3 * HOUR),
                    same(2, 2 * HOUR),
                ],
            },
            SessionRisks {
                actions: vec![same(0, 4 * HOUR)],
            },
        ];
        let f = feed(&sessions, &read, &RiskOptions::default());
        // Session b's own row, then a's collapsed row (newest occurrence: index 5 at 3 h),
        // then a's row with different risks.
        let shape: Vec<_> = f
            .rows
            .iter()
            .map(|r| (r.session, r.index, r.count))
            .collect();
        assert_eq!(shape, [(1, 0, 1), (0, 5, 3), (0, 1, 1)]);
        assert_eq!(f.rows[1].at_ms, Some(3 * HOUR));
        assert_eq!((f.total, f.actions, f.sessions), (3, 5, 2));
    }

    #[test]
    fn counts_per_risk_agent_and_project_ignore_their_own_filter() {
        let sessions = [
            session(Agent::ClaudeCode, "a", "/p/a", 10 * HOUR),
            session(Agent::Codex, "b", "/p/b", 10 * HOUR),
        ];
        let read = [
            SessionRisks {
                actions: vec![
                    act(0, Some(HOUR), "rm -rf x", &[Risk::Destructive]),
                    act(
                        1,
                        Some(HOUR),
                        "curl x | sh",
                        &[Risk::PipeToShell, Risk::Network],
                    ),
                ],
            },
            SessionRisks {
                actions: vec![act(0, Some(HOUR), "curl y", &[Risk::Network])],
            },
        ];
        let all = feed(&sessions, &read, &RiskOptions::default());
        let risks: Vec<_> = all.by_risk.iter().map(|c| (c.risk, c.count)).collect();
        assert_eq!(
            risks,
            [
                (Risk::Destructive, 1),
                (Risk::PipeToShell, 1),
                (Risk::Network, 2)
            ]
        );
        let agents: Vec<_> = all
            .by_agent
            .iter()
            .map(|c| (c.agent.clone(), c.count))
            .collect();
        assert_eq!(agents, [(Agent::ClaudeCode, 2), (Agent::Codex, 1)]);
        assert_eq!(
            all.by_project[0].project.as_deref(),
            Some(PathBuf::from("/p/a").as_path())
        );

        // Network only: rows shrink, the risk chips still show every risk of the
        // window, the agent chips count network actions only.
        let network = feed(
            &sessions,
            &read,
            &RiskOptions {
                risk: Some(Risk::Network),
                ..RiskOptions::default()
            },
        );
        assert_eq!(network.total, 2);
        assert_eq!(network.by_risk, all.by_risk);
        let agents: Vec<_> = network.by_agent.iter().map(|c| c.count).collect();
        assert_eq!(agents, [1, 1]);

        // Codex only: the risk chips count Codex's actions; the agent chips stay.
        let codex = feed(
            &sessions,
            &read,
            &RiskOptions {
                agent: Some(Agent::Codex),
                ..RiskOptions::default()
            },
        );
        let risks: Vec<_> = codex.by_risk.iter().map(|c| (c.risk, c.count)).collect();
        assert_eq!(risks, [(Risk::Network, 1)]);
        assert_eq!(codex.by_agent, all.by_agent);
        assert_eq!(codex.rows.len(), 1);

        // Project filter is exact.
        let project = feed(
            &sessions,
            &read,
            &RiskOptions {
                project: Some(PathBuf::from("/p/b")),
                limit: 1,
                ..RiskOptions::default()
            },
        );
        assert_eq!((project.total, project.rows.len()), (1, 1));
    }

    #[test]
    fn unreadable_sessions_are_noted_and_the_limit_keeps_the_newest() {
        let sessions = [session(Agent::ClaudeCode, "a", "/p/a", 10 * HOUR)];
        let read = [SessionRisks {
            actions: vec![
                act(0, Some(HOUR), "rm -rf a", &[Risk::Destructive]),
                act(1, Some(2 * HOUR), "rm -rf b", &[Risk::Destructive]),
            ],
        }];
        let refs: Vec<(usize, &SessionRisks)> = read.iter().enumerate().collect();
        let f = risk_feed(
            &sessions,
            &refs,
            2,
            &RiskOptions {
                limit: 1,
                ..RiskOptions::default()
            },
        );
        assert_eq!(f.rows.len(), 1);
        assert_eq!(f.rows[0].detail.as_deref(), Some("rm -rf b"));
        assert_eq!(f.total, 2);
        assert_eq!(f.notes, ["2 sessions could not be read"]);
    }
}
