//! Reclaim actions for the main window: the prune preview, the prune itself, and the
//! archive. Every move and delete happens in `yardmaster_agents::prune`; this module keeps
//! the last preview so "Move to archive" runs exactly the plan the user reviewed, and
//! computes every label the view shows.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use yardmaster_agents::prune::{PruneItem, Refused, RestoreReport};
use yardmaster_agents::{Batch, PrunePlan, PruneReport, Selection};
use yardmaster_core::Agent;

use crate::sessions::{project_label, size_label, tilde};
use crate::view::human_age;

/// Items listed in a preview; the rest are counted.
const PREVIEW_ITEMS: usize = 50;

/// The last preview, kept until it is run or replaced. Managed Tauri state.
#[derive(Default)]
pub struct PendingPlan(pub Mutex<Option<(u64, PrunePlan)>>);

/// What the view asks to prune.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PruneRequest {
    /// Sessions not written for this many days.
    pub older_than_days: Option<u32>,
    /// `claude-code` or `codex`; all agents when absent.
    pub agent: Option<Agent>,
    /// Exact session ids.
    #[serde(default)]
    pub ids: Vec<String>,
}

impl PruneRequest {
    /// The selection for `yardmaster_agents::plan_prune`.
    #[must_use]
    pub fn selection(&self) -> Selection {
        Selection {
            ids: self.ids.clone(),
            older_than_ms: self
                .older_than_days
                .map(|d| u64::from(d).saturating_mul(86_400_000)),
            agent: self.agent.clone(),
            project: None,
        }
    }
}

/// The dry run as the view shows it.
#[derive(Debug, Clone, Serialize)]
pub struct PrunePreview {
    /// Pass back to `run_prune` to execute this exact plan.
    pub plan_id: u64,
    /// Sessions that would move.
    pub sessions: usize,
    /// `1.2 GB`.
    pub size: String,
    /// `142 sessions · 1.2 GB`, or `Nothing to move`.
    pub summary: String,
    /// `3 stay: 2 running now, 1 written in the last 10 minutes`.
    pub refused: Option<String>,
    /// The largest items first, at most [`PREVIEW_ITEMS`].
    pub items: Vec<PreviewItem>,
    /// Items not listed.
    pub more: usize,
    /// Where they go, home shortened to `~`.
    pub archive_dir: String,
}

/// One session in a preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PreviewItem {
    /// `agent:id`.
    pub key: String,
    /// `Claude Code`.
    pub agent: String,
    /// Title, or `Untitled`.
    pub title: String,
    /// Project folder name.
    pub project: String,
    /// `40 days ago`.
    pub active: Option<String>,
    /// `3.1 MB`.
    pub size: String,
}

/// Result of a prune, restore, or delete.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReclaimResult {
    /// `done`, `partial` (some refused or failed), or `nothing`.
    pub result: &'static str,
    /// One sentence.
    pub message: String,
}

/// The archive as the view shows it.
#[derive(Debug, Clone, Serialize)]
pub struct ArchivePayload {
    /// Bytes across all batches.
    pub bytes: u64,
    /// `1.2 GB`.
    pub total: String,
    /// The archive folder, home shortened.
    pub dir: String,
    /// Newest first.
    pub batches: Vec<BatchRow>,
    /// Unreadable batches.
    pub notes: Vec<String>,
}

/// One archived batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BatchRow {
    /// Batch id, for restore and delete.
    pub id: String,
    /// `142 sessions`.
    pub title: String,
    /// `archived 3 days ago · Claude Code, Codex · yardmaster, app, +4`.
    pub detail: String,
    /// `1.2 GB`.
    pub size: String,
    /// Bytes.
    pub bytes: u64,
}

/// Label a plan for the view.
#[must_use]
pub fn preview(
    plan: &PrunePlan,
    plan_id: u64,
    now_s: u64,
    archive_dir: &Path,
    home: Option<&Path>,
) -> PrunePreview {
    let mut items: Vec<&PruneItem> = plan.items().iter().collect();
    items.sort_by_key(|i| std::cmp::Reverse(i.bytes));
    let more = items.len().saturating_sub(PREVIEW_ITEMS);
    let n = plan.items().len();
    PrunePreview {
        plan_id,
        sessions: n,
        size: size_label(plan.bytes()),
        summary: if n == 0 {
            "Nothing to move".to_owned()
        } else {
            format!(
                "{} · {}",
                plural(n, "session", "sessions"),
                size_label(plan.bytes())
            )
        },
        refused: refused_label(plan.refused()),
        items: items
            .into_iter()
            .take(PREVIEW_ITEMS)
            .map(|i| PreviewItem {
                key: format!("{}:{}", agent_slug(&i.agent), i.session_id),
                agent: i.agent.label(),
                title: i
                    .title
                    .as_deref()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .unwrap_or("Untitled")
                    .to_owned(),
                project: project_label(i.cwd.as_deref()),
                active: i.modified_ms.map(|ms| human_age(now_s, ms / 1000)),
                size: size_label(i.bytes),
            })
            .collect(),
        more,
        archive_dir: tilde(archive_dir, home),
    }
}

/// `3 stay: 2 running now, 1 written in the last 10 minutes`.
fn refused_label(refused: &[Refused]) -> Option<String> {
    if refused.is_empty() {
        return None;
    }
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for r in refused {
        let label = r.reason.label();
        match counts.iter_mut().find(|(l, _)| *l == label) {
            Some((_, n)) => *n += 1,
            None => counts.push((label, 1)),
        }
    }
    let parts: Vec<String> = counts.iter().map(|(l, n)| format!("{n} {l}")).collect();
    Some(format!("{} stay: {}", refused.len(), parts.join(", ")))
}

/// Label what a prune did.
#[must_use]
pub fn prune_result(report: &PruneReport) -> ReclaimResult {
    let moved = report.archived.len();
    let mut message = if moved == 0 {
        "Nothing was moved.".to_owned()
    } else {
        format!(
            "Moved {} ({}) to the archive. Restore them there, or delete the batch to free the space.",
            plural(moved, "session", "sessions"),
            size_label(report.bytes)
        )
    };
    if let Some(refused) = refused_label(&report.refused) {
        let _ = write!(message, " {refused} (checked again just now).");
    }
    if let Some(first) = report.failed.first() {
        let _ = write!(
            message,
            " {} could not be moved: {}",
            plural(report.failed.len(), "session", "sessions"),
            first.error
        );
    }
    let clean = report.refused.is_empty() && report.failed.is_empty();
    ReclaimResult {
        result: match (moved, clean) {
            (0, true) => "nothing",
            (_, true) => "done",
            _ => "partial",
        },
        message,
    }
}

/// Label what a restore did.
#[must_use]
pub fn restore_result(report: &RestoreReport) -> ReclaimResult {
    let n = report.restored.len();
    let mut message = if n == 0 {
        "Nothing was restored.".to_owned()
    } else {
        format!(
            "Restored {} ({}).",
            plural(n, "session", "sessions"),
            size_label(report.bytes)
        )
    };
    if let Some((_, reason)) = report.skipped.first() {
        let _ = write!(
            message,
            " {} kept in the archive: {reason}.",
            plural(report.skipped.len(), "session", "sessions")
        );
    }
    ReclaimResult {
        result: match (n, report.skipped.is_empty()) {
            (0, true) => "nothing",
            (_, true) => "done",
            _ => "partial",
        },
        message,
    }
}

/// Label what deleting batches did.
#[must_use]
pub fn purge_result(results: &[yardmaster_agents::Result<u64>]) -> ReclaimResult {
    let freed = results
        .iter()
        .filter_map(|r| r.as_ref().ok())
        .fold(0u64, |a, b| a.saturating_add(*b));
    let deleted = results.iter().filter(|r| r.is_ok()).count();
    let mut message = if deleted == 0 {
        "Nothing was deleted.".to_owned()
    } else {
        format!("Deleted for good. Freed {}.", size_label(freed))
    };
    if let Some(Err(err)) = results.iter().find(|r| r.is_err()) {
        let _ = write!(message, " {err}");
    }
    ReclaimResult {
        result: match (deleted, deleted == results.len()) {
            (0, true) => "nothing",
            (_, true) => "done",
            _ => "partial",
        },
        message,
    }
}

/// Label the archive.
#[must_use]
pub fn archive_payload(
    batches: &[Batch],
    notes: Vec<String>,
    dir: &Path,
    now_s: u64,
    home: Option<&Path>,
) -> ArchivePayload {
    let bytes = batches.iter().fold(0u64, |a, b| a.saturating_add(b.bytes));
    ArchivePayload {
        bytes,
        total: size_label(bytes),
        dir: tilde(dir, home),
        batches: batches.iter().map(|b| batch_row(b, now_s)).collect(),
        notes,
    }
}

fn batch_row(batch: &Batch, now_s: u64) -> BatchRow {
    let mut agents: Vec<String> = Vec::new();
    let mut projects: Vec<String> = Vec::new();
    for s in &batch.sessions {
        let agent = s.agent.label();
        if !agents.contains(&agent) {
            agents.push(agent);
        }
        let project = project_label(s.cwd.as_deref());
        if !projects.contains(&project) {
            projects.push(project);
        }
    }
    agents.sort();
    let shown = projects.len().min(3);
    let mut project_list = projects[..shown].join(", ");
    if projects.len() > shown {
        let _ = write!(project_list, ", +{}", projects.len() - shown);
    }
    BatchRow {
        id: batch.id.clone(),
        title: plural(batch.sessions.len(), "session", "sessions"),
        detail: format!(
            "archived {} · {} · {project_list}",
            human_age(now_s, batch.created_at_ms / 1000),
            agents.join(", ")
        ),
        size: size_label(batch.bytes),
        bytes: batch.bytes,
    }
}

fn agent_slug(agent: &Agent) -> String {
    serde_json::to_value(agent)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| agent.label())
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use yardmaster_agents::prune::{ArchivedSession, PruneFailure, Pruned};
    use yardmaster_agents::PruneRefusal;

    use super::*;

    fn refused(reason: PruneRefusal) -> Refused {
        Refused {
            agent: Agent::Codex,
            session_id: "x".into(),
            title: None,
            cwd: None,
            bytes: 1,
            reason,
        }
    }

    #[test]
    fn requests_become_selections() {
        let req: PruneRequest =
            serde_json::from_str(r#"{"older_than_days":30,"agent":"codex"}"#).unwrap();
        let sel = req.selection();
        assert_eq!(sel.older_than_ms, Some(30 * 86_400_000));
        assert_eq!(sel.agent, Some(Agent::Codex));
        assert!(sel.ids.is_empty());
        let empty: PruneRequest = serde_json::from_str("{}").unwrap();
        assert_eq!(empty.selection(), Selection::default());
    }

    #[test]
    fn refusals_are_counted_by_reason() {
        let label = refused_label(&[
            refused(PruneRefusal::Live),
            refused(PruneRefusal::RecentlyWritten { modified_ms: 1 }),
            refused(PruneRefusal::Live),
        ]);
        assert_eq!(
            label.as_deref(),
            Some("3 stay: 2 running now, 1 written in the last 10 minutes")
        );
        assert_eq!(refused_label(&[]), None);
    }

    #[test]
    fn prune_results_say_what_happened() {
        let mut report = PruneReport::default();
        assert_eq!(prune_result(&report).result, "nothing");
        report.archived.push(Pruned {
            agent: Agent::ClaudeCode,
            session_id: "a".into(),
            title: None,
            bytes: 2048,
        });
        report.bytes = 2048;
        let done = prune_result(&report);
        assert_eq!(done.result, "done");
        assert!(done.message.starts_with("Moved 1 session (2.0 KB)"));
        report.refused.push(refused(PruneRefusal::Live));
        report.failed.push(PruneFailure {
            agent: Agent::Codex,
            session_id: "b".into(),
            title: None,
            error: "disk full".into(),
        });
        let partial = prune_result(&report);
        assert_eq!(partial.result, "partial");
        assert!(partial.message.contains("1 stay: 1 running now"));
        assert!(partial.message.contains("disk full"));
    }

    #[test]
    fn batches_are_summarised() {
        let session = |agent: Agent, cwd: &str| ArchivedSession {
            agent,
            session_id: "s".into(),
            title: None,
            cwd: Some(PathBuf::from(cwd)),
            modified_ms: None,
            root: PathBuf::from("/r"),
            entries: Vec::new(),
        };
        let batch = Batch {
            id: "1000".into(),
            created_at_ms: 1_000_000,
            bytes: 3 * 1024 * 1024,
            sessions: vec![
                session(Agent::Codex, "/w/a"),
                session(Agent::ClaudeCode, "/w/b"),
                session(Agent::Codex, "/w/a"),
                session(Agent::Codex, "/w/c"),
                session(Agent::Codex, "/w/d"),
            ],
        };
        let home = PathBuf::from("/home/u");
        let payload = archive_payload(
            &[batch],
            Vec::new(),
            Path::new("/home/u/archive"),
            1_000 + 3 * 86_400,
            Some(&home),
        );
        assert_eq!(payload.total, "3.0 MB");
        assert_eq!(
            payload.dir,
            format!("~{}archive", std::path::MAIN_SEPARATOR)
        );
        let row = &payload.batches[0];
        assert_eq!(row.title, "5 sessions");
        assert_eq!(
            row.detail,
            "archived 3 days ago · Claude Code, Codex · a, b, c, +1"
        );
    }
}
