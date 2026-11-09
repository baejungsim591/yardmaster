//! The Hygiene view: credentials that ended up in agent files, and what one session did.
//!
//! Read-only over `yardmaster_agents::hygiene`. The credential value never reaches this
//! module (hits carry only a fingerprint, a key name, and a masked preview); every label
//! the WebView shows is made here.

use std::path::Path;

use serde::{Deserialize, Serialize};
use yardmaster_agents::hygiene::{Action, Audit, Confidence, SecretGroup, SecretHit, SecretReport};
use yardmaster_agents::usage::{local_format, rfc3339_ms};
use yardmaster_agents::Session;
use yardmaster_core::Agent;

use crate::sessions::{count_label, key as session_key, project_label, size_label, tilde};

/// Hits listed per group; the rest is counted in `more`.
const HITS_PER_GROUP: usize = 50;
/// Longest session label.
const LABEL_CHARS: usize = 60;

/// What the Secrets section asks for.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SecretsRequest {
    /// Only this agent's sessions; all agents when absent. Config files are always scanned.
    pub agent: Option<Agent>,
}

/// The result of one scan.
#[derive(Debug, Clone, Serialize)]
pub struct SecretsPayload {
    /// `12 credentials in 291 places`.
    pub summary: String,
    /// `786 MB in 1,297 files · 1.5 s`.
    pub detail: String,
    /// Groups with high confidence (the nav badge).
    pub high: u32,
    /// High confidence first, then the most places first.
    pub groups: Vec<SecretGroupRow>,
    /// Anything the scan could not do.
    pub notes: Vec<String>,
}

/// One credential wherever it appears.
#[derive(Debug, Clone, Serialize)]
pub struct SecretGroupRow {
    /// Stable React key.
    pub key: String,
    /// `known token`, `private key`, …
    pub kind: String,
    /// `GitHub token`, the key name, …
    pub label: String,
    /// The key or variable name when there is one.
    pub key_name: Option<String>,
    /// `high` or `medium`.
    pub confidence: String,
    /// Occurrences.
    pub places: u32,
    /// Distinct sessions.
    pub sessions: u32,
    /// Distinct files.
    pub files: u32,
    /// The first places, capped.
    pub hits: Vec<SecretHitRow>,
    /// Places beyond the cap.
    pub more: u32,
    /// Every chat (`agent:id`) with a hit in this group, listed or not, each once:
    /// what "archive the chats" acts on. Hits outside a session have no key here.
    pub session_keys: Vec<String>,
}

/// One occurrence of a credential.
#[derive(Debug, Clone, Serialize)]
pub struct SecretHitRow {
    /// Stable React key.
    pub key: String,
    /// `prompt`, `tool output`, `file`, …
    pub r#where: String,
    /// Tilde path.
    pub file: String,
    /// Absolute path.
    pub path: String,
    /// 1-based line.
    pub line: u32,
    /// `agent:id` of the session the file belongs to.
    pub session_key: Option<String>,
    /// Title or first prompt of that session.
    pub session_label: Option<String>,
    /// The line with the credential masked.
    pub preview: String,
}

/// One number with a name.
#[derive(Debug, Clone, Serialize)]
pub struct Stat {
    /// `Commands`.
    pub label: String,
    /// `42`.
    pub value: String,
}

/// What one session did.
#[derive(Debug, Clone, Serialize)]
pub struct AuditPayload {
    /// `Codex · ~/project · 12 turns`.
    pub header: String,
    /// Title or first prompt.
    pub title: String,
    /// Commands, writes, reads, fetches, searches, risky.
    pub counts: Vec<Stat>,
    /// The actions that deserve a look.
    pub risky: Vec<ActionRow>,
    /// Every action in order.
    pub actions: Vec<ActionRow>,
    /// Distinct commands with how often they ran.
    pub commands: Vec<CommandRow>,
    /// Files the session wrote.
    pub files_written: Vec<String>,
    /// Files the session read.
    pub files_read: Vec<String>,
    /// URLs the session fetched.
    pub urls: Vec<String>,
}

/// One tool call.
#[derive(Debug, Clone, Serialize)]
pub struct ActionRow {
    /// Stable React key.
    pub key: String,
    /// Position in the session.
    pub index: u32,
    /// `HH:MM` as recorded, or empty.
    pub time: String,
    /// `command`, `write`, `read`, …
    pub kind: String,
    /// The tool's name.
    pub tool: String,
    /// The command line, path, or URL.
    pub detail: Option<String>,
    /// Why it deserves a look.
    pub risks: Vec<String>,
}

/// A command and how often it ran.
#[derive(Debug, Clone, Serialize)]
pub struct CommandRow {
    /// The command line.
    pub text: String,
    /// Times it ran.
    pub count: u32,
}

/// Sessions the scan covers: `agent`'s, or all.
#[must_use]
pub fn select(sessions: &[Session], request: &SecretsRequest) -> Vec<Session> {
    sessions
        .iter()
        .filter(|s| request.agent.as_ref().is_none_or(|a| &s.agent == a))
        .cloned()
        .collect()
}

/// Labels for a scan over `sessions` (the slice it was computed from).
#[must_use]
pub fn secrets_payload(
    report: &SecretReport,
    sessions: &[Session],
    duration_ms: u64,
    home: Option<&Path>,
) -> SecretsPayload {
    let high = report
        .groups
        .iter()
        .filter(|g| g.confidence == Confidence::High)
        .count();
    let mut notes = report.notes.clone();
    if report.unreadable > 0 {
        notes.push(format!(
            "{} could not be read",
            plural(report.unreadable, "file")
        ));
    }
    SecretsPayload {
        summary: summary_label(report.groups.len(), report.hit_count()),
        detail: detail_label(report.bytes, report.files_scanned, duration_ms),
        high: u32::try_from(high).unwrap_or(u32::MAX),
        groups: report
            .groups
            .iter()
            .map(|g| group_row(g, sessions, home))
            .collect(),
        notes,
    }
}

fn group_row(group: &SecretGroup, sessions: &[Session], home: Option<&Path>) -> SecretGroupRow {
    let kind = group.kind.label();
    SecretGroupRow {
        key: format!("{}:{kind}", group.fingerprint),
        kind: kind.to_owned(),
        label: group.label.clone(),
        key_name: group.key.clone(),
        confidence: match group.confidence {
            Confidence::High => "high",
            Confidence::Medium => "medium",
        }
        .to_owned(),
        places: clamp(group.hits.len()),
        sessions: clamp(group.sessions),
        files: clamp(group.files),
        hits: group
            .hits
            .iter()
            .take(HITS_PER_GROUP)
            .enumerate()
            .map(|(i, h)| hit_row(&group.fingerprint, i, h, sessions, home))
            .collect(),
        more: clamp(group.hits.len().saturating_sub(HITS_PER_GROUP)),
        session_keys: chat_keys(group, sessions),
    }
}

/// Distinct session keys of `group`'s hits, in first-seen order.
fn chat_keys(group: &SecretGroup, sessions: &[Session]) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for hit in &group.hits {
        if let Some(session) = hit.location.session.and_then(|i| sessions.get(i)) {
            let key = session_key(session);
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
    }
    keys
}

fn hit_row(
    fingerprint: &str,
    index: usize,
    hit: &SecretHit,
    sessions: &[Session],
    home: Option<&Path>,
) -> SecretHitRow {
    let loc = &hit.location;
    let session = loc.session.and_then(|i| sessions.get(i));
    SecretHitRow {
        key: format!("{fingerprint}:{index}"),
        r#where: loc.r#where.label().to_owned(),
        file: tilde(&loc.file, home),
        path: loc.file.display().to_string(),
        line: loc.line,
        session_key: session.map(session_key),
        session_label: session.map(label_of),
        preview: hit.preview.clone(),
    }
}

/// `12 credentials in 291 places`.
fn summary_label(groups: usize, places: usize) -> String {
    if groups == 0 {
        return "No credentials found".to_owned();
    }
    format!(
        "{} in {}",
        plural(groups, "credential"),
        plural(places, "place")
    )
}

/// `786.0 MB in 1,297 files · 1.5 s`.
#[allow(clippy::cast_precision_loss)] // display only
fn detail_label(bytes: u64, files: usize, duration_ms: u64) -> String {
    format!(
        "{} in {} · {:.1} s",
        size_label(bytes),
        plural(files, "file"),
        duration_ms as f64 / 1000.0
    )
}

/// `1 file`, `1,297 files`.
fn plural(n: usize, noun: &str) -> String {
    let digits = n.to_string();
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    format!("{grouped} {noun}{}", if n == 1 { "" } else { "s" })
}

fn clamp(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The session's title, else its first prompt, else `Untitled`; cut to one short line.
fn label_of(session: &Session) -> String {
    let text = session
        .title
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .or(session.first_prompt.as_deref())
        .unwrap_or("Untitled");
    truncate(text)
}

fn truncate(text: &str) -> String {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= LABEL_CHARS {
        return one_line;
    }
    let cut: String = one_line.chars().take(LABEL_CHARS - 1).collect();
    format!("{}…", cut.trim_end())
}

/// Labels for one session's audit.
#[must_use]
pub fn audit_payload(session: &Session, audit: &Audit, home: Option<&Path>) -> AuditPayload {
    let stat = |label: &str, n: u32| Stat {
        label: label.to_owned(),
        value: count_label(u64::from(n)),
    };
    let c = &audit.counts;
    let rows: Vec<ActionRow> = audit.actions.iter().map(action_row).collect();
    let risky = audit
        .risky
        .iter()
        .filter_map(|&i| rows.get(i).cloned())
        .collect();
    AuditPayload {
        header: header_label(session, audit.turns, home),
        title: label_of(session),
        counts: vec![
            stat("Commands", c.commands),
            stat("Writes", c.writes),
            stat("Reads", c.reads),
            stat("Fetches", c.fetches),
            stat("Searches", c.searches),
            stat("Risky", c.risky),
        ],
        risky,
        actions: rows,
        commands: audit
            .commands
            .iter()
            .map(|c| CommandRow {
                text: c.text.clone(),
                count: c.count,
            })
            .collect(),
        files_written: audit.files_written.clone(),
        files_read: audit.files_read.clone(),
        urls: audit.urls.clone(),
    }
}

/// `Codex · ~/project · 12 turns`.
fn header_label(session: &Session, turns: u32, home: Option<&Path>) -> String {
    let project = session
        .cwd
        .as_deref()
        .map_or_else(|| project_label(None), |c| tilde(c, home));
    let turns = plural(turns as usize, "turn");
    format!("{} · {project} · {turns}", session.agent.label())
}

fn action_row(a: &Action) -> ActionRow {
    ActionRow {
        key: format!("a{}", a.index),
        index: clamp(a.index),
        time: time_label(a.at.as_deref()),
        kind: a.kind.label().to_owned(),
        tool: a.tool.clone(),
        detail: a.detail.clone(),
        risks: a.risks.iter().map(|r| r.label().to_owned()).collect(),
    }
}

/// `HH:MM` in the local time zone from an RFC 3339 timestamp (`2026-10-09T14:32:11Z`).
/// When the timestamp does not parse, the `HH:MM` as the vendor wrote it; empty when it
/// does not look like a timestamp at all.
fn time_label(at: Option<&str>) -> String {
    at.and_then(|t| {
        if let Some(ms) = rfc3339_ms(t) {
            return Some(local_format(ms, "%H:%M"));
        }
        let (date, time) = t.split_once('T')?;
        let hm = time.get(..5)?;
        (date.len() == 10 && hm.as_bytes().get(2) == Some(&b':')).then(|| hm.to_owned())
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_counts_and_pluralises() {
        assert_eq!(summary_label(0, 0), "No credentials found");
        assert_eq!(summary_label(1, 1), "1 credential in 1 place");
        assert_eq!(summary_label(12, 291), "12 credentials in 291 places");
    }

    #[test]
    fn detail_groups_thousands() {
        assert_eq!(
            detail_label(786 * 1024 * 1024, 1297, 1500),
            "786.0 MB in 1,297 files · 1.5 s"
        );
    }

    #[test]
    fn times_are_local_or_sliced_or_empty() {
        let at = "2026-10-09T14:32:11.120Z";
        let local = rfc3339_ms(at).map(|ms| local_format(ms, "%H:%M"));
        assert_eq!(Some(time_label(Some(at))), local);
        // Unparseable but shaped like a timestamp: the written HH:MM.
        assert_eq!(time_label(Some("2026-10-09T14:32:11")), "14:32");
        assert_eq!(time_label(Some("yesterday")), "");
        assert_eq!(time_label(None), "");
    }

    #[test]
    fn long_labels_are_cut_on_one_line() {
        let long = "word ".repeat(30);
        let cut = truncate(&long);
        assert!(cut.chars().count() <= LABEL_CHARS);
        assert!(cut.ends_with('…'));
        assert_eq!(truncate("a\n  b"), "a b");
    }

    #[test]
    fn header_names_agent_project_and_turns() {
        let s = Session::new(
            Agent::Codex,
            "x".into(),
            std::path::PathBuf::from("x.jsonl"),
        );
        assert_eq!(
            header_label(&s, 1, None),
            "Codex · No folder recorded · 1 turn"
        );
    }
}
