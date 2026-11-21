//! Stopping what agent sessions hold. Every signal goes through
//! [`yardmaster_core::stop_process_safely`] (protected list, identity re-check, graceful
//! first, force only when the caller asks); nothing here signals a process directly.

use yardmaster_core::{stop_process_safely, KillOptions, StopReport};

use crate::leftovers::Leftover;
use crate::live::LiveSession;

/// Why a session cannot be ended from here.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EndRefused {
    /// The Claude desktop app owns the session; ending it from outside would leave
    /// the app showing a broken conversation.
    #[error("this session runs inside the Claude desktop app; end it there")]
    HostedByDesktopApp,
    /// The scan never saw the agent's process, so there is no identity to check.
    #[error("the session's process was not seen; scan again")]
    NoProcess,
}

/// End a running session: the agent process with its whole tree, then any trees it
/// started that were reparented away from it. Graceful unless `options` asks to force.
///
/// # Errors
///
/// [`EndRefused`] when the session belongs to the Claude desktop app or the scan did
/// not record its process.
pub fn end_session(
    session: &LiveSession,
    options: &KillOptions,
) -> Result<Vec<StopReport>, EndRefused> {
    if session.entrypoint.as_deref() == Some("claude-desktop") {
        return Err(EndRefused::HostedByDesktopApp);
    }
    if session.process.pid == 0 || session.process.pid != session.pid {
        return Err(EndRefused::NoProcess);
    }
    let options = KillOptions {
        kill_tree: true,
        ..options.clone()
    };
    Ok(std::iter::once(&session.process)
        .chain(&session.detached)
        .map(|target| stop_process_safely(target, &options))
        .collect())
}

/// Stop one leftover the user picked, with its tree, even when its session is only
/// unclear. Protected and other users' processes are still refused by the core.
#[must_use]
pub fn stop_leftover(leftover: &Leftover, options: &KillOptions) -> StopReport {
    let options = KillOptions {
        kill_tree: true,
        ..options.clone()
    };
    stop_process_safely(&leftover.process, &options)
}

/// Stop leftovers, each with its tree. Only [`Leftover::sweepable`] ones are touched;
/// the rest are skipped without a report, so callers list what they asked for.
#[must_use]
pub fn sweep<'a>(
    leftovers: impl IntoIterator<Item = &'a Leftover>,
    options: &KillOptions,
) -> Vec<StopReport> {
    let options = KillOptions {
        kill_tree: true,
        ..options.clone()
    };
    leftovers
        .into_iter()
        .filter(|l| l.sweepable())
        .map(|l| stop_process_safely(&l.process, &options))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use yardmaster_core::{Agent, KillOutcome, ProcessTarget};

    use super::*;
    use crate::leftovers::LeftoverReason;
    use crate::live::{Footprint, LiveStatus};

    fn session(entrypoint: Option<&str>, process: ProcessTarget) -> LiveSession {
        LiveSession {
            agent: Agent::ClaudeCode,
            pid: process.pid,
            session_id: None,
            title: None,
            cwd: None,
            status: LiveStatus::Idle,
            status_since_ms: None,
            started_at_ms: None,
            entrypoint: entrypoint.map(str::to_owned),
            transcript: None,
            process,
            detached: Vec::new(),
            footprint: Footprint::default(),
            terminal: None,
            worktree: None,
        }
    }

    #[test]
    fn desktop_sessions_and_unseen_processes_are_refused() {
        let target = ProcessTarget {
            pid: 4242,
            same_user: true,
            ..ProcessTarget::default()
        };
        assert_eq!(
            end_session(
                &session(Some("claude-desktop"), target),
                &KillOptions::default()
            ),
            Err(EndRefused::HostedByDesktopApp)
        );
        assert_eq!(
            end_session(
                &session(Some("cli"), ProcessTarget::default()),
                &KillOptions::default()
            ),
            Err(EndRefused::NoProcess)
        );
    }

    #[test]
    fn sweep_stops_only_sweepable_leftovers() {
        let Ok(mut child) = std::process::Command::new("sleep").arg("60").spawn() else {
            eprintln!("sleep unavailable; skipping");
            return;
        };
        let leftover = |pid: u32, reason: LeftoverReason| Leftover {
            agent: Agent::ClaudeCode,
            session_id: None,
            reason,
            process: ProcessTarget {
                pid,
                same_user: true,
                ..ProcessTarget::default()
            },
            command: "sleep 60".into(),
            cwd: Some(PathBuf::from("/tmp")),
            footprint: Footprint::default(),
            protected: None,
        };
        let unsure = leftover(child.id(), LeftoverReason::SessionUnknown);
        let got = sweep([&unsure], &KillOptions::default());
        assert!(got.is_empty(), "{got:?}");

        let ended = leftover(child.id(), LeftoverReason::SessionEnded);
        let reports = sweep([&ended], &KillOptions::default());
        let _ = child.wait();
        assert_eq!(reports.len(), 1);
        assert!(
            matches!(
                reports[0].outcome,
                KillOutcome::Terminated | KillOutcome::Forced
            ),
            "{reports:?}"
        );
    }
}
