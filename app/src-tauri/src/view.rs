//! Row model sent to the WebView and the diff between two polls.
//!
//! The frontend never derives port facts on its own: every label it shows (`Next.js 14`,
//! `Claude Code`, `agent session ended`) is computed here from `portkit-core` methods and
//! shipped alongside the raw [`PortEntry`].
//!
//! Diffing is keyed by `(pid, port, protocol)` and gated by a stable signature, so idle
//! ticks emit nothing and CPU jitter never re-renders the list. The keyed diff plus the
//! signature gate adapt ideas from `portiye` (`watch.rs`, MIT) and `PortNanny`
//! (`stableSignature`, MIT).

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use portkit_core::{PortEntry, Protocol, Snapshot};
use serde::{Deserialize, Serialize};

/// Identity of a row across polls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RowKey {
    /// Owning process.
    pub pid: u32,
    /// Bound port.
    pub port: u16,
    /// Transport.
    pub protocol: Protocol,
}

impl RowKey {
    /// Key of an entry.
    #[must_use]
    pub fn of(entry: &PortEntry) -> Self {
        Self {
            pid: entry.pid,
            port: entry.port,
            protocol: entry.protocol,
        }
    }
}

/// Pre-rendered labels for one row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowDisplay {
    /// Best short name for the process (project name, framework, or process name).
    pub title: String,
    /// Project name when detected.
    pub project: Option<String>,
    /// `Next.js 14` style framework label.
    pub framework: Option<String>,
    /// Git branch or short detached head.
    pub branch: Option<String>,
    /// Linked worktree name when the project runs from one.
    pub worktree: Option<String>,
    /// Agent or editor that started the process.
    pub agent: Option<String>,
    /// Whether the owning agent session is still alive (`None` when unknown).
    pub agent_alive: Option<bool>,
    /// Orphan hint.
    pub orphan: Option<String>,
    /// URL to open in the browser, when the port looks like an HTTP server.
    pub url: Option<String>,
    /// `92 MB` style memory label.
    pub memory: String,
}

/// One list row: identity, labels, and the full entry for the detail view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortRow {
    /// Identity across polls.
    pub key: RowKey,
    /// Stable signature; not serialised, used only for change detection.
    #[serde(skip)]
    pub signature: u64,
    /// Labels for the list.
    pub display: RowDisplay,
    /// Raw entry.
    pub entry: PortEntry,
}

/// Payload of the `ports://snapshot` event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapshotPayload {
    /// Milliseconds since the Unix epoch.
    pub taken_at_ms: u64,
    /// Every row, sorted by port.
    pub rows: Vec<PortRow>,
}

/// Payload of the `ports://changed` event.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Diff {
    /// Rows that appeared.
    pub added: Vec<PortRow>,
    /// Rows that disappeared.
    pub removed: Vec<RowKey>,
    /// Rows whose signature changed.
    pub updated: Vec<PortRow>,
}

impl Diff {
    /// True when nothing changed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.updated.is_empty()
    }
}

/// Convert a snapshot into sorted rows.
#[must_use]
pub fn rows(snapshot: &Snapshot) -> Vec<PortRow> {
    let mut out: Vec<PortRow> = snapshot.entries.iter().map(row).collect();
    out.sort_by_key(|r| (r.key.port, r.key.protocol, r.key.pid));
    out
}

/// Build one row.
#[must_use]
pub fn row(entry: &PortEntry) -> PortRow {
    let project = entry.project.as_ref();
    let git = project.and_then(|p| p.git.as_ref());
    let display = RowDisplay {
        title: entry.title().to_string(),
        project: project.map(|p| p.name.clone()),
        framework: project
            .and_then(|p| p.framework.as_ref())
            .map(portkit_core::FrameworkTag::display),
        branch: git.and_then(|g| g.branch()).map(str::to_string),
        worktree: git
            .and_then(|g| g.worktree.as_ref())
            .map(|w| w.name.clone()),
        agent: entry.agent.as_ref().map(|a| a.agent.label()),
        agent_alive: entry.agent.as_ref().and_then(|a| a.session_alive),
        orphan: entry.orphan.map(|o| o.label().to_string()),
        url: http_url(entry),
        memory: human_bytes(entry.memory_bytes),
    };
    PortRow {
        key: RowKey::of(entry),
        signature: signature(entry),
        display,
        entry: entry.clone(),
    }
}

/// `http://localhost:<port>` for TCP listeners that are plausibly web servers.
fn http_url(entry: &PortEntry) -> Option<String> {
    if entry.protocol != Protocol::Tcp || entry.classification.helper_port {
        return None;
    }
    if matches!(
        entry.classification.category,
        portkit_core::Category::Database | portkit_core::Category::System
    ) {
        return None;
    }
    Some(format!("http://localhost:{}", entry.port))
}

/// Hash of the fields the list renders, rounded so noise does not count as a change.
fn signature(entry: &PortEntry) -> u64 {
    let mut h = DefaultHasher::new();
    entry.process_name.hash(&mut h);
    entry.cwd.hash(&mut h);
    entry.cwd_exists.hash(&mut h);
    entry.scope.hash(&mut h);
    entry.bind_addrs.hash(&mut h);
    (entry.memory_bytes / (1 << 20)).hash(&mut h);
    entry.orphan.hash(&mut h);
    entry.classification.category.hash(&mut h);
    entry.classification.hidden_by_default.hash(&mut h);
    if let Some(p) = &entry.project {
        p.name.hash(&mut h);
        p.framework
            .as_ref()
            .map(portkit_core::FrameworkTag::display)
            .hash(&mut h);
        p.git.as_ref().and_then(|g| g.branch()).hash(&mut h);
    }
    if let Some(a) = &entry.agent {
        a.agent.label().hash(&mut h);
        a.session_alive.hash(&mut h);
    }
    h.finish()
}

/// Compute what changed between two sorted row lists.
#[must_use]
pub fn diff(prev: &[PortRow], next: &[PortRow]) -> Diff {
    let before: HashMap<RowKey, u64> = prev.iter().map(|r| (r.key, r.signature)).collect();
    let after: HashMap<RowKey, u64> = next.iter().map(|r| (r.key, r.signature)).collect();

    let mut out = Diff::default();
    for r in next {
        match before.get(&r.key) {
            None => out.added.push(r.clone()),
            Some(sig) if *sig != r.signature => out.updated.push(r.clone()),
            Some(_) => {}
        }
    }
    out.removed = prev
        .iter()
        .filter(|r| !after.contains_key(&r.key))
        .map(|r| r.key)
        .collect();
    out
}

/// Number of rows shown by default (system and editor helpers are hidden).
#[must_use]
pub fn visible_count(rows: &[PortRow]) -> usize {
    rows.iter()
        .filter(|r| !r.entry.classification.hidden_by_default)
        .count()
}

#[allow(clippy::cast_precision_loss)] // display only
fn human_bytes(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    let mb = bytes as f64 / MB;
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{mb:.0} MB")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use portkit_core::{BindScope, Category, Classification};

    fn entry(port: u16, pid: u32, mem: u64) -> PortEntry {
        PortEntry {
            port,
            protocol: Protocol::Tcp,
            bind_addrs: vec!["127.0.0.1".parse().expect("ip")],
            scope: BindScope::Loopback,
            pid,
            parent_pid: None,
            process_name: "node".into(),
            exe: None,
            cmdline: vec![],
            cwd: None,
            cwd_exists: true,
            started_at: None,
            cpu_percent: 0.0,
            memory_bytes: mem,
            user: None,
            same_user: true,
            project: None,
            agent: None,
            orphan: None,
            classification: Classification {
                category: Category::Dev,
                hidden_by_default: false,
                helper_port: false,
                protected_by_default: false,
            },
        }
    }

    #[test]
    fn diff_reports_added_removed_updated() {
        let prev = vec![
            row(&entry(3000, 1, 10 << 20)),
            row(&entry(4000, 2, 10 << 20)),
        ];
        let next = vec![
            row(&entry(3000, 1, 40 << 20)),
            row(&entry(5000, 3, 10 << 20)),
        ];
        let d = diff(&prev, &next);
        assert_eq!(d.added.len(), 1);
        assert_eq!(d.added[0].key.port, 5000);
        assert_eq!(d.removed, vec![RowKey::of(&entry(4000, 2, 0))]);
        assert_eq!(d.updated.len(), 1);
        assert_eq!(d.updated[0].key.port, 3000);
    }

    #[test]
    fn cpu_and_sub_megabyte_memory_jitter_is_not_a_change() {
        let mut a = entry(3000, 1, 10 << 20);
        let mut b = entry(3000, 1, (10 << 20) + 4096);
        a.cpu_percent = 0.0;
        b.cpu_percent = 12.5;
        assert!(diff(&[row(&a)], &[row(&b)]).is_empty());
    }

    #[test]
    fn pid_change_on_same_port_is_remove_plus_add() {
        let d = diff(&[row(&entry(3000, 1, 0))], &[row(&entry(3000, 2, 0))]);
        assert_eq!(d.added.len(), 1);
        assert_eq!(d.removed.len(), 1);
        assert!(d.updated.is_empty());
    }

    #[test]
    fn url_only_for_web_like_tcp_ports() {
        let mut e = entry(5432, 1, 0);
        assert_eq!(
            row(&e).display.url.as_deref(),
            Some("http://localhost:5432")
        );
        e.classification.category = Category::Database;
        assert!(row(&e).display.url.is_none());
        e.classification.category = Category::Dev;
        e.protocol = Protocol::Udp;
        assert!(row(&e).display.url.is_none());
    }

    #[test]
    fn memory_label() {
        assert_eq!(human_bytes(92_667_904), "88 MB");
        assert_eq!(human_bytes(2 << 30), "2.0 GB");
    }

    #[test]
    fn rows_are_sorted_by_port() {
        let snap = Snapshot {
            taken_at_ms: 0,
            entries: vec![entry(8080, 1, 0), entry(3000, 2, 0)],
        };
        let ports: Vec<u16> = rows(&snap).iter().map(|r| r.key.port).collect();
        assert_eq!(ports, vec![3000, 8080]);
    }
}
