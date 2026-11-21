//! Processes an agent session started that are no longer below it in the process tree.
//!
//! A tool call that backgrounds a server (`npm run dev &`, `nohup …`) leaves a process
//! behind when its shell exits. The OS reparents it: to launchd on macOS, to init or a
//! `systemd --user` subreaper on Linux. On Windows the parent PID is left pointing at a
//! process that no longer exists, or at a recycled PID that started later. The process
//! still carries the agent's environment markers (`CLAUDE_PID`,
//! `CLAUDE_CODE_SESSION_ID`, `CODEX_THREAD_ID`, …), read through the core allowlist.
//! Such a process is
//!
//! - **detached** while its session is still running: it counts towards that
//!   session's footprint and stops with the session;
//! - a **leftover** once the session has ended: listed for the user to sweep.
//!
//! Detection only reads. Stopping goes through [`crate::stop`], which calls
//! `yardmaster_core::stop_process_safely`.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use yardmaster_core::agent::{attribute, signature};
use yardmaster_core::redact::redact_cmdline;
use yardmaster_core::{Agent, Confidence, ProcessFacts, ProcessTable, ProcessTarget, Snapshot};

use crate::live::{footprint, Footprint, LiveSession};

/// Launchers whose children are the user's own sessions, never an agent's leftovers.
const NEVER_LEFTOVER: &[&str] = &["tmux", "screen", "zellij", "sshd", "mosh-server"];

/// Processes that adopt orphans (init and per-user subreapers).
const ADOPTERS: &[&str] = &["launchd", "systemd", "init"];

/// Longest command line kept for display.
const COMMAND_CHARS: usize = 160;

/// Why a leftover is listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeftoverReason {
    /// The agent session that started it is no longer running.
    SessionEnded,
    /// It carries an agent's markers, but no running session of that agent claims it,
    /// while other sessions of the same agent are running. Never swept automatically.
    SessionUnknown,
}

/// A process tree left behind by an agent session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Leftover {
    /// Which agent started it.
    pub agent: Agent,
    /// Short (8 char) id of the session that started it, when the markers carry one.
    pub session_id: Option<String>,
    /// Why it is listed.
    pub reason: LeftoverReason,
    /// The root of the tree, as it was seen.
    pub process: ProcessTarget,
    /// Redacted, shortened command line of the root.
    pub command: String,
    /// Working directory of the root.
    pub cwd: Option<PathBuf>,
    /// What the tree holds.
    pub footprint: Footprint,
    /// Matched protected-list entry; such a process is shown but never swept.
    pub protected: Option<String>,
}

impl Leftover {
    /// Safe to stop without asking about each one: its session has ended, it is the
    /// user's own process, and it is not on the protected list.
    #[must_use]
    pub fn sweepable(&self) -> bool {
        self.reason == LeftoverReason::SessionEnded
            && self.process.same_user
            && self.protected.is_none()
    }
}

/// Result of [`classify`].
#[derive(Debug, Default)]
pub(crate) struct Found {
    /// `(index into sessions, root pid)` for trees that belong to a running session.
    pub detached: Vec<(usize, u32)>,
    /// Trees whose session is gone.
    pub leftovers: Vec<Leftover>,
}

/// Roots of the user's process trees whose launcher is gone, excluding everything in
/// `claimed` (the live sessions' own trees). Markers are not needed yet: the caller
/// loads them for exactly these PIDs.
pub(crate) fn detached_roots(table: &ProcessTable, claimed: &BTreeSet<u32>) -> Vec<u32> {
    table
        .iter()
        .filter(|f| {
            f.pid > 1
                && f.pid != table.current_pid()
                && !claimed.contains(&f.pid)
                && table.is_current_user(f.user.as_deref())
                && !NEVER_LEFTOVER.contains(&f.exe_basename().as_str())
                && !ADOPTERS.contains(&f.exe_basename().as_str())
                && launcher_gone(table, f)
        })
        .map(|f| f.pid)
        .collect()
}

fn launcher_gone(table: &ProcessTable, facts: &ProcessFacts) -> bool {
    let Some(parent) = facts.parent_pid else {
        return true;
    };
    if parent <= 1 {
        return true;
    }
    let Some(p) = table.get(parent) else {
        return true; // Windows keeps a dead parent's PID
    };
    let recycled = matches!((p.started_at, facts.started_at), (Some(ps), Some(cs)) if ps > cs);
    recycled || ADOPTERS.contains(&p.exe_basename().as_str())
}

/// Sort `roots` (markers loaded) into trees detached from a running session and
/// leftovers of ended ones. Roots without agent markers are ignored.
pub(crate) fn classify(
    table: &ProcessTable,
    roots: &[u32],
    sessions: &[LiveSession],
    ports: Option<&Snapshot>,
    extra_protected: &[String],
) -> Found {
    let mut found = Found::default();
    for &pid in roots {
        let Some(facts) = table.get(pid) else {
            continue;
        };
        let Some(owner) = attribute(table, pid) else {
            continue;
        };
        if owner.confidence != Confidence::Agent {
            continue;
        }
        if let Some(index) = owning_session(table, facts, &owner, sessions) {
            found.detached.push((index, pid));
            continue;
        }
        // A recorded agent PID settles it: dead or recycled means the session ended.
        // Without one, another running session of the same agent might own the tree.
        let unsure = match owner.session_pid {
            Some(spid) => agent_alive(table, facts, spid, &owner.agent),
            None => sessions.iter().any(|s| s.agent == owner.agent),
        };
        let reason = if unsure {
            LeftoverReason::SessionUnknown
        } else {
            LeftoverReason::SessionEnded
        };
        let process = ProcessTarget::from_facts(facts, table);
        found.leftovers.push(Leftover {
            agent: owner.agent,
            session_id: owner.session_id,
            reason,
            protected: process.protected_match(extra_protected),
            process,
            command: command_line(facts),
            cwd: facts.cwd.clone(),
            footprint: footprint(table, &[pid], ports),
        });
    }
    found
        .leftovers
        .sort_by_key(|l| std::cmp::Reverse(l.footprint.memory_bytes));
    found
}

/// `spid` is a running `agent` process that started no later than the tree did (so
/// not a recycled PID).
fn agent_alive(table: &ProcessTable, tree: &ProcessFacts, spid: u32, agent: &Agent) -> bool {
    table.get(spid).is_some_and(|s| {
        let started_before = match (s.started_at, tree.started_at) {
            (Some(ss), Some(ts)) => ss <= ts,
            _ => true,
        };
        started_before && signature(s).is_some_and(|(a, _)| a == *agent)
    })
}

/// The running session this tree came from: by the agent PID in its markers, else by
/// session id.
fn owning_session(
    table: &ProcessTable,
    facts: &ProcessFacts,
    owner: &yardmaster_core::AgentOwner,
    sessions: &[LiveSession],
) -> Option<usize> {
    if let Some(spid) = owner.session_pid {
        if agent_alive(table, facts, spid, &owner.agent) {
            if let Some(i) = sessions
                .iter()
                .position(|s| s.agent == owner.agent && s.footprint.pids.contains(&spid))
            {
                return Some(i);
            }
        }
    }
    let short = owner.session_id.as_deref().filter(|s| !s.is_empty())?;
    sessions.iter().position(|s| {
        s.agent == owner.agent
            && s.session_id
                .as_deref()
                .is_some_and(|id| id.starts_with(short))
    })
}

fn command_line(facts: &ProcessFacts) -> String {
    let mut args = redact_cmdline(&facts.cmdline);
    // The full interpreter path is noise next to the arguments; keep its basename.
    if let Some(first) = args.first_mut() {
        if let Some(base) = std::path::Path::new(first.as_str()).file_name() {
            *first = base.to_string_lossy().into_owned();
        }
    }
    let joined = if args.is_empty() {
        facts.name.clone()
    } else {
        args.join(" ")
    };
    if joined.chars().count() > COMMAND_CHARS {
        let cut: String = joined.chars().take(COMMAND_CHARS - 1).collect();
        format!("{cut}…")
    } else {
        joined
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use yardmaster_core::ProcessFacts;

    use super::*;
    use crate::live::{Footprint, LiveStatus};

    fn facts(pid: u32, parent: Option<u32>, name: &str, started: u64) -> ProcessFacts {
        ProcessFacts {
            pid,
            parent_pid: parent,
            name: name.into(),
            exe: Some(PathBuf::from(format!("/bin/{name}"))),
            cmdline: vec![format!("/usr/bin/{name}"), "run".into(), "dev".into()],
            cwd: Some(PathBuf::from("/work/app")),
            started_at: Some(started),
            user: Some("501".into()),
            cpu_percent: 0.0,
            memory_bytes: 100,
            markers: BTreeMap::new(),
        }
    }

    fn with_markers(mut f: ProcessFacts, markers: &[(&'static str, &str)]) -> ProcessFacts {
        f.markers = markers.iter().map(|(k, v)| (*k, (*v).to_owned())).collect();
        f
    }

    fn session(agent: Agent, pid: u32, id: &str, pids: Vec<u32>) -> LiveSession {
        LiveSession {
            agent,
            pid,
            session_id: Some(id.into()),
            title: None,
            cwd: None,
            status: LiveStatus::Idle,
            status_since_ms: None,
            started_at_ms: None,
            entrypoint: None,
            transcript: None,
            process: ProcessTarget::default(),
            detached: Vec::new(),
            terminal: None,
            worktree: None,
            footprint: Footprint {
                pids,
                ..Footprint::default()
            },
        }
    }

    fn claude_child(pid: u32, claude_pid: &str, started: u64) -> ProcessFacts {
        with_markers(
            facts(pid, Some(1), "node", started),
            &[
                ("CLAUDECODE", "1"),
                ("CLAUDE_PID", claude_pid),
                ("CLAUDE_CODE_SESSION_ID", "aaaabbbb-1111"),
            ],
        )
    }

    #[test]
    fn roots_are_trees_whose_launcher_is_gone() {
        let table = ProcessTable::from_facts(
            vec![
                facts(1, None, "launchd", 1),
                facts(10, Some(1), "node", 10),  // reparented to init
                facts(11, Some(10), "node", 11), // child of a root: not a root
                facts(20, Some(77), "node", 20), // parent gone (Windows)
                facts(30, Some(31), "node", 30), // parent recycled after it started
                facts(31, Some(1), "bash", 40),
                facts(40, Some(1), "tmux", 40), // multiplexer: never a leftover
                facts(50, Some(51), "node", 50), // adopted by a subreaper
                facts(51, Some(1), "systemd", 5),
                facts(60, Some(1), "node", 60), // claimed by a live session
                facts(999, Some(1), "yardmaster", 1),
            ],
            999,
        );
        let roots = detached_roots(&table, &BTreeSet::from([60]));
        assert_eq!(roots, vec![10, 20, 30, 31, 50]);
    }

    #[test]
    fn a_dead_claude_session_leaves_a_leftover() {
        let table = ProcessTable::from_facts(
            vec![
                facts(1, None, "launchd", 1),
                claude_child(10, "4000", 100),
                facts(11, Some(10), "esbuild", 101),
                facts(999, Some(1), "yardmaster", 1),
            ],
            999,
        );
        let found = classify(&table, &[10], &[], None, &[]);
        assert!(found.detached.is_empty(), "{:?}", found.detached);
        assert_eq!(found.leftovers.len(), 1);
        let l = &found.leftovers[0];
        assert_eq!(l.agent, Agent::ClaudeCode);
        assert_eq!(l.reason, LeftoverReason::SessionEnded);
        assert_eq!(l.session_id.as_deref(), Some("aaaabbbb"));
        assert_eq!(l.footprint.pids, vec![10, 11]);
        assert_eq!(l.command, "node run dev");
        assert!(l.sweepable());
    }

    #[test]
    fn a_tree_from_a_running_session_is_detached_not_left_over() {
        let table = ProcessTable::from_facts(
            vec![
                facts(1, None, "launchd", 1),
                facts(4000, Some(1), "claude", 50),
                claude_child(10, "4000", 100),
                facts(999, Some(1), "yardmaster", 1),
            ],
            999,
        );
        let live = [session(
            Agent::ClaudeCode,
            4000,
            "aaaabbbb-1111",
            vec![4000],
        )];
        let found = classify(&table, &[10], &live, None, &[]);
        assert_eq!(found.detached, vec![(0, 10)]);
        assert!(found.leftovers.is_empty(), "{:?}", found.leftovers);
    }

    #[test]
    fn a_recycled_agent_pid_does_not_claim_an_older_tree() {
        // PID 4000 is a claude that started after the tree did: not its session.
        let table = ProcessTable::from_facts(
            vec![
                facts(1, None, "launchd", 1),
                facts(4000, Some(1), "claude", 500),
                claude_child(10, "4000", 100),
                facts(999, Some(1), "yardmaster", 1),
            ],
            999,
        );
        let live = [session(
            Agent::ClaudeCode,
            4000,
            "ccccdddd-2222",
            vec![4000],
        )];
        let found = classify(&table, &[10], &live, None, &[]);
        assert!(found.detached.is_empty(), "{:?}", found.detached);
        // The recorded agent is gone even though another Claude session is running.
        assert_eq!(found.leftovers[0].reason, LeftoverReason::SessionEnded);
        assert!(found.leftovers[0].sweepable());
    }

    #[test]
    fn codex_trees_match_by_thread_and_unmarked_or_editor_trees_are_ignored() {
        let table = ProcessTable::from_facts(
            vec![
                facts(1, None, "launchd", 1),
                with_markers(
                    facts(10, Some(1), "node", 10),
                    &[("CODEX_THREAD_ID", "0199aaaa-bbbb-cccc")],
                ),
                with_markers(
                    facts(20, Some(1), "node", 10),
                    &[("CODEX_THREAD_ID", "0199ffff-0000")],
                ),
                facts(30, Some(1), "node", 10),
                with_markers(
                    facts(40, Some(1), "node", 10),
                    &[("TERM_PROGRAM", "vscode")],
                ),
                facts(999, Some(1), "yardmaster", 1),
            ],
            999,
        );
        let live = [session(Agent::Codex, 500, "0199aaaa-bbbb-cccc", vec![500])];
        let found = classify(&table, &[10, 20, 30, 40], &live, None, &[]);
        assert_eq!(found.detached, vec![(0, 10)]);
        assert_eq!(found.leftovers.len(), 1);
        assert_eq!(found.leftovers[0].process.pid, 20);
        assert_eq!(found.leftovers[0].reason, LeftoverReason::SessionUnknown);
    }

    #[test]
    fn protected_leftovers_are_listed_but_not_sweepable() {
        let table = ProcessTable::from_facts(
            vec![
                facts(1, None, "launchd", 1),
                with_markers(
                    facts(10, Some(1), "postgres", 10),
                    &[("CLAUDECODE", "1"), ("CLAUDE_PID", "4000")],
                ),
                facts(999, Some(1), "yardmaster", 1),
            ],
            999,
        );
        let found = classify(&table, &[10], &[], None, &[]);
        assert_eq!(found.leftovers[0].protected.as_deref(), Some("postgres"));
        assert!(!found.leftovers[0].sweepable());
    }
}
