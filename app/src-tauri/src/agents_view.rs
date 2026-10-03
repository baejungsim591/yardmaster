//! Live agent sessions for the Now view, the tray, and notifications.
//!
//! Like `view` for ports: every label is computed here from `portkit-agents`, the
//! WebView only renders. The poller compares a stable signature between scans so CPU
//! jitter never re-renders, and decides which state changes deserve a notification.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

use portkit_agents::{LiveScan, LiveSession, LiveStatus};
use portkit_core::AppSettings;
use serde::Serialize;

use crate::poller::Notice;

/// Entry point of sessions hosted by the Claude desktop app, which notifies on its own.
const CLAUDE_DESKTOP_ENTRYPOINT: &str = "claude-desktop";

/// At most this many agent notifications per scan.
const MAX_NOTICES: usize = 3;

/// Everything the Now view and the tray need about live sessions.
#[derive(Debug, Clone, Default, Serialize)]
pub struct AgentsPayload {
    /// When the scan ran, milliseconds since the Unix epoch.
    pub taken_at_ms: u64,
    /// Live sessions, Claude Code first, then by start time.
    pub rows: Vec<AgentRow>,
    /// Sessions blocked on the user.
    pub waiting: usize,
    /// `2 agents · 1 waiting`, empty when nothing runs.
    pub summary: String,
}

/// One live session plus its labels.
#[derive(Debug, Clone, Serialize)]
pub struct AgentRow {
    /// Stable key across scans: `pid:session-id`.
    pub key: String,
    /// Labels for the list.
    pub display: AgentDisplay,
    /// The raw session.
    pub live: LiveSession,
}

/// Labels for one live session.
#[derive(Debug, Clone, Serialize)]
pub struct AgentDisplay {
    /// `Claude Code`.
    pub agent: String,
    /// Session title, else the project name, else the agent.
    pub title: String,
    /// Last path component of the working directory.
    pub project: Option<String>,
    /// Working directory, home shortened to `~`.
    pub folder: Option<String>,
    /// `working`, `waiting`, `idle`, `unknown`; mirrors [`LiveStatus`].
    pub status: LiveStatus,
    /// `Working`, `Waiting for you`, `Idle`, `Running`.
    pub status_label: String,
    /// `for 4 minutes`, when the vendor records when the state changed.
    pub since: Option<String>,
    /// `in Claude Desktop`, `in a terminal`, `in VS Code`.
    pub host: Option<String>,
    /// `5 processes · 520 MB · 7% CPU`; CPU only from 1 %.
    pub meta: String,
    /// Ports held by the session's process tree.
    pub ports: Vec<u16>,
}

/// Build the payload from a scan.
#[must_use]
pub fn payload(scan: &LiveScan, home: Option<&Path>) -> AgentsPayload {
    let rows: Vec<AgentRow> = scan
        .sessions
        .iter()
        .map(|s| row(s, scan.taken_at_ms, home))
        .collect();
    let waiting = scan.waiting();
    AgentsPayload {
        taken_at_ms: scan.taken_at_ms,
        summary: summary(rows.len(), waiting),
        waiting,
        rows,
    }
}

fn summary(running: usize, waiting: usize) -> String {
    if running == 0 {
        return String::new();
    }
    let mut out = format!("{running} agent{}", if running == 1 { "" } else { "s" });
    if waiting > 0 {
        let _ = write!(out, " · {waiting} waiting");
    }
    out
}

fn row(s: &LiveSession, now_ms: u64, home: Option<&Path>) -> AgentRow {
    let project = s
        .cwd
        .as_deref()
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().into_owned());
    let agent = s.agent.label();
    let title = s
        .title
        .clone()
        .filter(|t| !t.trim().is_empty())
        .or_else(|| project.clone())
        .unwrap_or_else(|| agent.clone());
    let processes = s.footprint.pids.len();
    let mut meta = format!(
        "{processes} process{} · {}",
        if processes == 1 { "" } else { "es" },
        memory_label(s.footprint.memory_bytes),
    );
    if s.footprint.cpu_percent >= 1.0 {
        let _ = write!(meta, " · {:.0}% CPU", s.footprint.cpu_percent);
    }
    AgentRow {
        key: format!("{}:{}", s.pid, s.session_id.as_deref().unwrap_or("")),
        display: AgentDisplay {
            agent,
            title,
            project,
            folder: s.cwd.as_deref().map(|c| tilde(c, home)),
            status: s.status,
            status_label: status_label(s.status).to_owned(),
            since: s
                .status_since_ms
                .filter(|since| *since <= now_ms)
                .map(|since| duration_label(now_ms - since)),
            host: s
                .entrypoint
                .as_deref()
                .and_then(host_label)
                .map(str::to_owned),
            meta,
            ports: s.footprint.ports.clone(),
        },
        live: s.clone(),
    }
}

fn status_label(status: LiveStatus) -> &'static str {
    match status {
        LiveStatus::Working => "Working",
        LiveStatus::Waiting => "Waiting for you",
        LiveStatus::Idle => "Idle",
        LiveStatus::Unknown => "Running",
    }
}

fn host_label(entrypoint: &str) -> Option<&'static str> {
    match entrypoint {
        "claude-desktop" => Some("in Claude Desktop"),
        "cli" => Some("in a terminal"),
        "claude-vscode" | "vscode" => Some("in VS Code"),
        "app-server" => Some("in the Codex app"),
        _ => None,
    }
}

/// `for 40 seconds`, `for 4 minutes`, `for 2 hours`.
fn duration_label(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        0..=59 => "for under a minute".into(),
        60..=119 => "for 1 minute".into(),
        120..=3599 => format!("for {} minutes", s / 60),
        3600..=7199 => "for 1 hour".into(),
        _ => format!("for {} hours", s / 3600),
    }
}

#[allow(clippy::cast_precision_loss)] // display only
fn memory_label(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{mb:.0} MB")
    }
}

fn tilde(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => path.display().to_string(),
    }
}

/// Hash of what the list renders, rounded so CPU and memory noise is not a change.
#[must_use]
pub fn signature(rows: &[AgentRow]) -> u64 {
    let mut h = DefaultHasher::new();
    for r in rows {
        r.key.hash(&mut h);
        r.display.title.hash(&mut h);
        r.display.status.hash(&mut h);
        r.display.since.hash(&mut h);
        r.display.ports.hash(&mut h);
        r.live.footprint.pids.len().hash(&mut h);
        (r.live.footprint.memory_bytes / (16 * 1024 * 1024)).hash(&mut h);
        // Whole tens of percent: "3% → 4%" is noise, "5% → 60%" is news.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // display bucket
        let cpu = (r.live.footprint.cpu_percent / 10.0).max(0.0) as u32;
        cpu.hash(&mut h);
    }
    h.finish()
}

/// Notices for sessions that just finished a turn or started waiting for the user.
///
/// Only while the popover is hidden, only when enabled, never for sessions hosted by
/// the Claude desktop app (it notifies itself), and only for transitions seen between
/// two scans (a session found already idle is not news).
#[must_use]
pub fn notifications(
    prev: &[AgentRow],
    next: &[AgentRow],
    settings: &AppSettings,
    visible: bool,
) -> Vec<Notice> {
    if !settings.notify_agents || visible {
        return Vec::new();
    }
    let before: HashMap<&str, LiveStatus> = prev
        .iter()
        .map(|r| (r.key.as_str(), r.display.status))
        .collect();
    let mut out = Vec::new();
    for r in next {
        if r.live.entrypoint.as_deref() == Some(CLAUDE_DESKTOP_ENTRYPOINT) {
            continue;
        }
        let Some(was) = before.get(r.key.as_str()).copied() else {
            continue;
        };
        let now = r.display.status;
        let title = match (was, now) {
            (w, LiveStatus::Waiting) if w != LiveStatus::Waiting => {
                format!("{} needs you", r.display.agent)
            }
            (LiveStatus::Working, LiveStatus::Idle) => format!("{} finished", r.display.agent),
            _ => continue,
        };
        let body = match &r.display.project {
            Some(p) if *p != r.display.title => format!("{} · {p}", r.display.title),
            _ => r.display.title.clone(),
        };
        out.push(Notice { title, body });
        if out.len() >= MAX_NOTICES {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use portkit_agents::Footprint;
    use portkit_core::Agent;

    use super::*;

    fn live(pid: u32, status: LiveStatus, entrypoint: &str) -> LiveSession {
        LiveSession {
            agent: Agent::ClaudeCode,
            pid,
            session_id: Some(format!("s{pid}")),
            title: Some("Fix the build".into()),
            cwd: Some(PathBuf::from("/home/u/web")),
            status,
            status_since_ms: Some(1_000),
            started_at_ms: Some(0),
            entrypoint: Some(entrypoint.into()),
            transcript: None,
            footprint: Footprint {
                pids: vec![pid, pid + 1],
                memory_bytes: 600 * 1024 * 1024,
                cpu_percent: 12.4,
                ports: vec![5173],
                children: vec!["node".into()],
            },
        }
    }

    fn rows(sessions: Vec<LiveSession>, now_ms: u64) -> Vec<AgentRow> {
        payload(
            &LiveScan {
                sessions,
                taken_at_ms: now_ms,
            },
            Some(Path::new("/home/u")),
        )
        .rows
    }

    #[test]
    fn labels() {
        let p = payload(
            &LiveScan {
                sessions: vec![
                    live(10, LiveStatus::Waiting, "cli"),
                    live(20, LiveStatus::Working, "cli"),
                ],
                taken_at_ms: 1_000 + 4 * 60_000,
            },
            Some(Path::new("/home/u")),
        );
        assert_eq!(p.summary, "2 agents · 1 waiting");
        let d = &p.rows[0].display;
        assert_eq!(d.status_label, "Waiting for you");
        assert_eq!(d.since.as_deref(), Some("for 4 minutes"));
        assert_eq!(d.host.as_deref(), Some("in a terminal"));
        assert_eq!(d.meta, "2 processes · 600 MB · 12% CPU");
        assert_eq!(d.project.as_deref(), Some("web"));
        assert_eq!(p.rows[0].key, "10:s10");
        assert_eq!(summary(0, 0), "");
    }

    #[test]
    fn notifies_on_finish_and_on_waiting_but_not_for_desktop_sessions() {
        let settings = AppSettings::default();
        let prev = rows(
            vec![
                live(10, LiveStatus::Working, "cli"),
                live(20, LiveStatus::Working, "cli"),
                live(30, LiveStatus::Working, "claude-desktop"),
            ],
            5_000,
        );
        let next = rows(
            vec![
                live(10, LiveStatus::Idle, "cli"),
                live(20, LiveStatus::Waiting, "cli"),
                live(30, LiveStatus::Idle, "claude-desktop"),
                live(40, LiveStatus::Waiting, "cli"), // new: not a transition
            ],
            6_000,
        );
        let n = notifications(&prev, &next, &settings, false);
        let titles: Vec<&str> = n.iter().map(|n| n.title.as_str()).collect();
        assert_eq!(
            titles,
            vec!["Claude Code finished", "Claude Code needs you"]
        );
        assert_eq!(n[0].body, "Fix the build · web");
        assert!(notifications(&prev, &next, &settings, true).is_empty());
        let off = AppSettings {
            notify_agents: false,
            ..AppSettings::default()
        };
        assert!(notifications(&prev, &next, &off, false).is_empty());
    }

    #[test]
    fn signature_ignores_small_cpu_and_memory_noise() {
        let a = rows(vec![live(10, LiveStatus::Working, "cli")], 2_000);
        let mut jitter = live(10, LiveStatus::Working, "cli");
        jitter.footprint.cpu_percent = 13.9;
        jitter.footprint.memory_bytes += 1024 * 1024;
        let b = rows(vec![jitter], 2_000);
        assert_eq!(signature(&a), signature(&b));
        let c = rows(vec![live(10, LiveStatus::Idle, "cli")], 2_000);
        assert_ne!(signature(&a), signature(&c));
    }
}
