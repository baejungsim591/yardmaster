//! Row model sent to the WebView and the diff between two polls.
//!
//! The frontend never derives port facts on its own: every label it shows (`Next.js 14`,
//! `Claude Code`, `agent session ended`) is computed here from `yardmaster-core` methods and
//! shipped alongside the raw [`PortEntry`].
//!
//! Diffing is keyed by `(pid, port, protocol)` and gated by a stable signature, so idle
//! ticks emit nothing and CPU jitter never re-renders the list. The keyed diff plus the
//! signature gate adapt ideas from `portiye` (`watch.rs`, MIT) and `PortNanny`
//! (`stableSignature`, MIT).

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::net::IpAddr;

use serde::{Deserialize, Serialize};
use yardmaster_core::{Config, PortEntry, Protocol, Snapshot};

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
    /// Best short name: the user label when set, else project name, framework, or
    /// process name.
    pub title: String,
    /// User label from the config, if any.
    pub label: Option<String>,
    /// Pinned to the top by the user.
    pub pinned: bool,
    /// Hidden explicitly by the user (independent of `classification.hidden_by_default`).
    pub user_hidden: bool,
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
    /// Same URL on this machine's LAN address, only when the socket is bound to all
    /// interfaces (so it is actually reachable) and a LAN address is known.
    pub lan_url: Option<String>,
    /// One plain sentence on whether stopping this is a good idea, e.g. "Dev server you
    /// started 2 hours ago; safe to stop." Derived from category, owner, and age.
    pub safety: String,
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

/// Convert a snapshot into rows sorted with pinned ports first, then by port.
#[must_use]
pub fn rows(snapshot: &Snapshot, config: &Config, lan_ip: Option<IpAddr>) -> Vec<PortRow> {
    let mut out: Vec<PortRow> = snapshot
        .entries
        .iter()
        .map(|e| row_with_lan(e, config, lan_ip, snapshot.taken_at_ms))
        .collect();
    out.sort_by_key(|r| (!r.display.pinned, r.key.port, r.key.protocol, r.key.pid));
    out
}

/// Build one row without LAN context (tests, callers without network info).
#[must_use]
pub fn row(entry: &PortEntry, config: &Config) -> PortRow {
    row_with_lan(entry, config, None, 0)
}

/// Build one row.
#[must_use]
pub fn row_with_lan(
    entry: &PortEntry,
    config: &Config,
    lan_ip: Option<IpAddr>,
    now_ms: u64,
) -> PortRow {
    let project = entry.project.as_ref();
    let git = project.and_then(|p| p.git.as_ref());
    let label = config.label(entry.protocol, entry.port).map(str::to_string);
    let display = RowDisplay {
        title: label.clone().unwrap_or_else(|| entry.title().to_string()),
        label,
        pinned: config.is_pinned(entry.protocol, entry.port),
        user_hidden: config.is_hidden(entry.protocol, entry.port),
        project: project.map(|p| p.name.clone()),
        framework: project
            .and_then(|p| p.framework.as_ref())
            .map(yardmaster_core::FrameworkTag::display),
        branch: git.and_then(|g| g.branch()).map(str::to_string),
        worktree: git
            .and_then(|g| g.worktree.as_ref())
            .map(|w| w.name.clone()),
        agent: entry.agent.as_ref().map(|a| a.agent.label()),
        agent_alive: entry.agent.as_ref().and_then(|a| a.session_alive),
        orphan: entry.orphan.map(|o| o.label().to_string()),
        url: http_url(entry),
        lan_url: lan_url(entry, lan_ip),
        safety: safety(entry, now_ms),
        memory: human_bytes(entry.memory_bytes),
    };
    PortRow {
        key: RowKey::of(entry),
        signature: signature(entry, &display),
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
        yardmaster_core::Category::Database | yardmaster_core::Category::System
    ) {
        return None;
    }
    Some(format!("http://localhost:{}", entry.port))
}

/// LAN URL when the listener is reachable from other machines.
fn lan_url(entry: &PortEntry, lan_ip: Option<IpAddr>) -> Option<String> {
    if entry.scope != yardmaster_core::BindScope::Network || http_url(entry).is_none() {
        return None;
    }
    lan_ip.map(|ip| match ip {
        IpAddr::V4(v4) => format!("http://{v4}:{}", entry.port),
        IpAddr::V6(v6) => format!("http://[{v6}]:{}", entry.port),
    })
}

/// One sentence a person can act on. Kept deliberately plain.
fn safety(entry: &PortEntry, now_ms: u64) -> String {
    use yardmaster_core::Category;
    let age = entry
        .started_at
        .filter(|_| now_ms > 0)
        .map(|s| human_age(now_ms / 1000, s));
    if !entry.same_user {
        return "Runs as another user; this app cannot stop it.".into();
    }
    match entry.classification.category {
        Category::Database => {
            return "Database server. Protected: stopping it can lose unsaved data; use its own \
                    tooling."
                .into();
        }
        Category::Docker => {
            return "Owned by Docker. Protected: stop the container instead of this process."
                .into();
        }
        Category::Editor => {
            return "Helper of your editor. Protected: closing the editor removes it.".into();
        }
        Category::System => return "Operating-system service. Protected.".into(),
        Category::Dev | Category::Other => {}
    }
    let who = match entry.agent.as_ref() {
        Some(a) if a.session_alive == Some(false) => {
            format!("started by a {} session that has ended", a.agent.label())
        }
        Some(a) if a.session_alive == Some(true) => {
            format!("started by a running {} session", a.agent.label())
        }
        Some(a) => format!("started from {}", a.agent.label()),
        None => "started by you".into(),
    };
    let when = age.map(|a| format!(" {a}")).unwrap_or_default();
    match entry.orphan {
        Some(yardmaster_core::OrphanReason::CwdDeleted) => {
            format!("Its folder no longer exists and it was {who}{when}. Safe to stop.")
        }
        Some(yardmaster_core::OrphanReason::AgentSessionEnded) => {
            format!("Nobody is driving it: {who}{when}. Safe to stop.")
        }
        Some(yardmaster_core::OrphanReason::LauncherGone) => {
            format!("Its launcher is gone; it was {who}{when}. Probably safe to stop.")
        }
        None => format!("Dev server {who}{when}. Stopping sends SIGTERM first."),
    }
}

/// `2 hours ago` style age.
pub(crate) fn human_age(now_s: u64, started_s: u64) -> String {
    let s = now_s.saturating_sub(started_s);
    match s {
        0..=89 => "just now".into(),
        90..=5399 => format!("{} minutes ago", (s + 30) / 60),
        5400..=129_599 => format!("{} hours ago", (s + 1800) / 3600),
        _ => format!("{} days ago", (s + 43_200) / 86_400),
    }
}

/// Hash of the fields the list renders, rounded so noise does not count as a change.
fn signature(entry: &PortEntry, display: &RowDisplay) -> u64 {
    let mut h = DefaultHasher::new();
    display.label.hash(&mut h);
    display.pinned.hash(&mut h);
    display.user_hidden.hash(&mut h);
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
            .map(yardmaster_core::FrameworkTag::display)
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

/// Whether a row is shown without the "show hidden" toggle.
#[must_use]
pub fn is_shown(row: &PortRow) -> bool {
    !row.entry.classification.hidden_by_default && !row.display.user_hidden
}

/// Number of rows shown by default (system, editor helpers, and user-hidden excluded).
#[must_use]
pub fn visible_count(rows: &[PortRow]) -> usize {
    rows.iter().filter(|r| is_shown(r)).count()
}

/// Number of shown rows classified as dev servers.
#[must_use]
pub fn dev_count(rows: &[PortRow]) -> usize {
    rows.iter()
        .filter(|r| {
            is_shown(r) && r.entry.classification.category == yardmaster_core::Category::Dev
        })
        .count()
}

/// Whether any shown row deserves a glance: an orphan, or a web server reachable from
/// the LAN.
#[must_use]
pub fn needs_attention(rows: &[PortRow]) -> bool {
    rows.iter()
        .filter(|r| is_shown(r))
        .any(|r| r.entry.orphan.is_some() || r.display.lan_url.is_some())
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
    use yardmaster_core::{BindScope, Category, Classification};

    fn cfg() -> Config {
        Config::default()
    }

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
            row(&entry(3000, 1, 10 << 20), &cfg()),
            row(&entry(4000, 2, 10 << 20), &cfg()),
        ];
        let next = vec![
            row(&entry(3000, 1, 40 << 20), &cfg()),
            row(&entry(5000, 3, 10 << 20), &cfg()),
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
        let found = diff(&[row(&a, &cfg())], &[row(&b, &cfg())]);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn pid_change_on_same_port_is_remove_plus_add() {
        let d = diff(
            &[row(&entry(3000, 1, 0), &cfg())],
            &[row(&entry(3000, 2, 0), &cfg())],
        );
        assert_eq!(d.added.len(), 1);
        assert_eq!(d.removed.len(), 1);
        assert!(d.updated.is_empty(), "{:?}", d.updated);
    }

    #[test]
    fn url_only_for_web_like_tcp_ports() {
        let mut e = entry(5432, 1, 0);
        assert_eq!(
            row(&e, &cfg()).display.url.as_deref(),
            Some("http://localhost:5432")
        );
        e.classification.category = Category::Database;
        assert!(row(&e, &cfg()).display.url.is_none());
        e.classification.category = Category::Dev;
        e.protocol = Protocol::Udp;
        assert!(row(&e, &cfg()).display.url.is_none());
    }

    #[test]
    fn safety_sentences_cover_the_main_cases() {
        let mut e = entry(3000, 1, 0);
        e.started_at = Some(1_000);
        let now_ms = (1_000 + 2 * 3600) * 1000;
        assert_eq!(
            safety(&e, now_ms),
            "Dev server started by you 2 hours ago. Stopping sends SIGTERM first."
        );
        e.classification.category = Category::Database;
        assert!(safety(&e, now_ms).starts_with("Database server."));
        e.classification.category = Category::Dev;
        e.orphan = Some(yardmaster_core::OrphanReason::CwdDeleted);
        assert!(safety(&e, now_ms).ends_with("Safe to stop."));
        e.same_user = false;
        assert!(safety(&e, now_ms).contains("another user"));
    }

    #[test]
    fn dev_count_and_attention_follow_shown_rows() {
        let config = Config::default();
        let mut db = entry(5432, 1, 0);
        db.classification.category = Category::Database;
        let mut lan = entry(3000, 2, 0);
        lan.scope = BindScope::Network;
        let ip = Some("10.0.0.5".parse().expect("ip"));
        let rows = vec![
            row(&db, &config),
            row_with_lan(&lan, &config, ip, 0),
            row(&entry(8080, 3, 0), &config),
        ];
        assert_eq!(visible_count(&rows), 3);
        assert_eq!(dev_count(&rows), 2);
        assert!(needs_attention(&rows));
        assert!(!needs_attention(&rows[..1]));
        let mut orphan = entry(4000, 4, 0);
        orphan.orphan = Some(yardmaster_core::OrphanReason::CwdDeleted);
        assert!(needs_attention(&[row(&orphan, &config)]));
    }

    #[test]
    fn lan_url_only_for_network_scope() {
        let mut e = entry(3000, 1, 0);
        let ip = Some("192.168.1.20".parse().expect("ip"));
        assert!(lan_url(&e, ip).is_none());
        e.scope = BindScope::Network;
        assert_eq!(lan_url(&e, ip).as_deref(), Some("http://192.168.1.20:3000"));
        assert!(lan_url(&e, None).is_none());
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
            notes: Vec::new(),
        };
        let ports: Vec<u16> = rows(&snap, &cfg(), None)
            .iter()
            .map(|r| r.key.port)
            .collect();
        assert_eq!(ports, vec![3000, 8080]);
    }

    #[test]
    fn pinned_rows_sort_first_and_labels_replace_titles() {
        let snap = Snapshot {
            taken_at_ms: 0,
            entries: vec![entry(3000, 1, 0), entry(8080, 2, 0)],
            notes: Vec::new(),
        };
        let mut config = Config::default();
        config.toggle_pin(Protocol::Tcp, 8080);
        config.set_label(Protocol::Tcp, 8080, Some("API"));
        config.toggle_hidden(Protocol::Tcp, 3000);
        let rows = rows(&snap, &config, None);
        assert_eq!(rows[0].key.port, 8080);
        assert!(rows[0].display.pinned);
        assert_eq!(rows[0].display.title, "API");
        assert_eq!(rows[0].display.label.as_deref(), Some("API"));
        assert!(rows[1].display.user_hidden);
        assert_eq!(visible_count(&rows), 1);
    }

    #[test]
    fn config_changes_count_as_updates() {
        let e = entry(3000, 1, 0);
        let mut config = Config::default();
        let before = row(&e, &config);
        config.toggle_pin(Protocol::Tcp, 3000);
        let after = row(&e, &config);
        assert_eq!(diff(&[before], &[after]).updated.len(), 1);
    }
}
