//! The write path of the Config view: copy an MCP server to other agents, link or
//! unlink skills. Every change is planned and applied in `yardmaster_agents::write`;
//! this module keeps the last plan so "Apply" runs exactly what the user reviewed (like
//! `reclaim::PendingPlan` does for Reclaim) and makes every label the view shows. It
//! never writes anything itself.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use yardmaster_agents::write::{
    apply_mcp_copy, apply_skill_links, Applied, McpCopyPlan, Outcome, PlanKind, Planned,
    SkillLinkPlan, WriteReport,
};
use yardmaster_core::Agent;

/// What `apply_write` says when the plan it was given is not the pending one.
const STALE: &str = "that preview is out of date; review again";

static NEXT_PLAN_ID: AtomicU64 = AtomicU64::new(1);

/// A fresh plan id: each preview gets one, and only that preview can be applied with it.
#[must_use]
pub fn next_plan_id() -> u64 {
    NEXT_PLAN_ID.fetch_add(1, Ordering::Relaxed)
}

/// A reviewed plan, ready to apply.
#[derive(Debug, Clone)]
pub enum WritePlan {
    /// Copy an MCP server to other agents (their own `mcp add` commands).
    Mcp(Box<McpCopyPlan>),
    /// Link or unlink skills.
    Skills(SkillLinkPlan),
}

impl WritePlan {
    /// Apply the plan. Blocking: an MCP copy runs each agent's own command, up to a
    /// minute apiece.
    #[must_use]
    pub fn apply(&self) -> WriteReport {
        match self {
            Self::Mcp(plan) => apply_mcp_copy(plan),
            Self::Skills(plan) => apply_skill_links(plan),
        }
    }
}

/// The last preview, kept until it is applied or replaced. Managed Tauri state.
#[derive(Default)]
pub struct PendingWrite(pub Mutex<Option<(u64, WritePlan)>>);

impl PendingWrite {
    /// Keep `plan` as the one pending preview, replacing any earlier one.
    ///
    /// # Errors
    ///
    /// Returns a message when the lock is poisoned.
    pub fn store(&self, plan_id: u64, plan: WritePlan) -> Result<(), String> {
        *self.0.lock().map_err(|e| e.to_string())? = Some((plan_id, plan));
        Ok(())
    }

    /// Take the pending plan if it is `plan_id`; otherwise leave it where it is. A plan
    /// is taken once, so applying twice cannot write twice.
    ///
    /// # Errors
    ///
    /// Returns a message when `plan_id` is not the pending preview.
    pub fn take(&self, plan_id: u64) -> Result<WritePlan, String> {
        let mut slot = self.0.lock().map_err(|e| e.to_string())?;
        match slot.take() {
            Some((id, plan)) if id == plan_id => Ok(plan),
            other => {
                *slot = other;
                Err(STALE.to_owned())
            }
        }
    }
}

/// Copy one MCP server.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct McpCopyRequest {
    /// The server's name.
    pub name: String,
    /// The agent whose entry is copied; any agent when absent.
    pub from: Option<Agent>,
    /// The agents to copy to; every installed agent that lacks it when empty.
    #[serde(default)]
    pub to: Vec<Agent>,
}

/// Link skills into agents, or remove those links.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SkillLinkRequest {
    /// Skill folder names; every skill in `~/.agents/skills` when empty.
    #[serde(default)]
    pub names: Vec<String>,
    /// The agents to link into (or unlink from); every agent with a user-level skills
    /// folder when empty.
    #[serde(default)]
    pub agents: Vec<Agent>,
    /// Remove links instead of making them.
    #[serde(default)]
    pub unlink: bool,
}

/// The dry run as the view shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WritePreview {
    /// Pass back to `apply_write` to perform exactly this plan.
    pub plan_id: u64,
    /// `Copy figma to other agents`, `Link 3 skills`, `Unlink avoid-ai-writing`.
    pub title: String,
    /// Steps that change something; the Apply button's count.
    pub writes: usize,
    /// What will change first, then what is refused, then what is already in place.
    pub steps: Vec<WriteStepRow>,
}

/// One planned step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WriteStepRow {
    /// Stable React key.
    pub key: String,
    /// `Claude Code`.
    pub agent: String,
    /// The server or skill.
    pub item: String,
    /// `write`, `skip`, or `refuse`.
    pub kind: &'static str,
    /// For a write: the exact command or link. Otherwise why not.
    pub detail: String,
}

/// What applying a plan did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WriteResult {
    /// Steps written and verified.
    pub done: usize,
    /// Steps attempted and not verified.
    pub failed: usize,
    /// `2 done, 1 failed`, or `Nothing changed`.
    pub summary: String,
    /// Written and failed steps first, then refused, then skipped.
    pub rows: Vec<WriteResultRow>,
}

/// One applied step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WriteResultRow {
    /// Stable React key.
    pub key: String,
    /// `Claude Code`.
    pub agent: String,
    /// The server or skill.
    pub item: String,
    /// `done`, `skipped`, `refused`, or `failed`.
    pub outcome: &'static str,
    /// What was written, or why not.
    pub detail: String,
}

/// Label a dry run for the view.
#[must_use]
pub fn preview(plan_id: u64, title: &str, steps: &[Planned]) -> WritePreview {
    let mut rows: Vec<(u8, WriteStepRow)> = steps
        .iter()
        .enumerate()
        .map(|(i, s)| {
            (
                kind_rank(s.kind),
                WriteStepRow {
                    key: step_key(i, &s.agent, &s.item),
                    agent: s.agent.label(),
                    item: s.item.clone(),
                    kind: kind_label(s.kind),
                    detail: s.detail.clone(),
                },
            )
        })
        .collect();
    rows.sort_by_key(|(rank, _)| *rank);
    WritePreview {
        plan_id,
        title: title.to_owned(),
        writes: steps.iter().filter(|s| s.kind == PlanKind::Write).count(),
        steps: rows.into_iter().map(|(_, row)| row).collect(),
    }
}

/// Label what applying a plan did.
#[must_use]
pub fn result(report: &WriteReport) -> WriteResult {
    let (done, failed) = (report.done(), report.failed());
    let mut rows: Vec<(u8, WriteResultRow)> = report
        .results
        .iter()
        .enumerate()
        .map(|(i, a)| (outcome_rank(a), result_row(i, a)))
        .collect();
    rows.sort_by_key(|(rank, _)| *rank);
    WriteResult {
        done,
        failed,
        summary: summary(done, failed),
        rows: rows.into_iter().map(|(_, row)| row).collect(),
    }
}

/// `Copy figma to other agents`.
#[must_use]
pub fn mcp_title(name: &str) -> String {
    format!("Copy {name} to other agents")
}

/// `Link tdd`, `Link 3 skills`, `Unlink avoid-ai-writing`. The skills are the ones the
/// request named, or, for a request for all of them, the ones the plan has steps for.
#[must_use]
pub fn skills_title(unlink: bool, names: &[String], steps: &[Planned]) -> String {
    let source: Vec<&str> = if names.is_empty() {
        steps.iter().map(|s| s.item.as_str()).collect()
    } else {
        names.iter().map(String::as_str).collect()
    };
    let mut items: Vec<&str> = Vec::new();
    for item in source {
        if !items.contains(&item) {
            items.push(item);
        }
    }
    let verb = if unlink { "Unlink" } else { "Link" };
    match items.as_slice() {
        [] => format!("{verb} skills"),
        [one] => format!("{verb} {one}"),
        many => format!("{verb} {} skills", many.len()),
    }
}

fn result_row(index: usize, applied: &Applied) -> WriteResultRow {
    WriteResultRow {
        key: step_key(index, &applied.agent, &applied.item),
        agent: applied.agent.label(),
        item: applied.item.clone(),
        outcome: outcome_label(applied.outcome),
        detail: applied.detail.clone(),
    }
}

fn step_key(index: usize, agent: &Agent, item: &str) -> String {
    format!("{index}:{}:{item}", agent.label())
}

fn summary(done: usize, failed: usize) -> String {
    match (done, failed) {
        (0, 0) => "Nothing changed".to_owned(),
        (done, 0) => format!("{done} done"),
        (0, failed) => format!("{failed} failed"),
        (done, failed) => format!("{done} done, {failed} failed"),
    }
}

fn kind_label(kind: PlanKind) -> &'static str {
    match kind {
        PlanKind::Write => "write",
        PlanKind::Skip => "skip",
        PlanKind::Refuse => "refuse",
    }
}

fn outcome_label(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Done => "done",
        Outcome::Skipped => "skipped",
        Outcome::Refused => "refused",
        Outcome::Failed => "failed",
    }
}

/// Sort key for a dry run: what changes first, then what is refused (the user may want
/// to act on it), then what is already in place.
fn kind_rank(kind: PlanKind) -> u8 {
    match kind {
        PlanKind::Write => 0,
        PlanKind::Refuse => 1,
        PlanKind::Skip => 2,
    }
}

/// Sort key for a result: what happened first, with failures right after, then refusals,
/// then what was already in place.
fn outcome_rank(applied: &Applied) -> u8 {
    match applied.outcome {
        Outcome::Done => 0,
        Outcome::Failed => 1,
        Outcome::Refused => 2,
        Outcome::Skipped => 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn planned(agent: Agent, item: &str, kind: PlanKind, detail: &str) -> Planned {
        Planned {
            agent,
            item: item.to_owned(),
            kind,
            detail: detail.to_owned(),
        }
    }

    fn applied(agent: Agent, item: &str, outcome: Outcome, detail: &str) -> Applied {
        Applied {
            agent,
            item: item.to_owned(),
            outcome,
            detail: detail.to_owned(),
        }
    }

    #[test]
    fn requests_deserialize_with_defaults() {
        let copy: McpCopyRequest = serde_json::from_str(
            r#"{"name":"figma","from":"claude-code","to":["codex","open-code"]}"#,
        )
        .unwrap();
        assert_eq!(copy.name, "figma");
        assert_eq!(copy.from, Some(Agent::ClaudeCode));
        assert_eq!(copy.to, vec![Agent::Codex, Agent::OpenCode]);
        let bare: McpCopyRequest = serde_json::from_str(r#"{"name":"figma","from":null}"#).unwrap();
        assert_eq!(bare.from, None);
        assert!(bare.to.is_empty());

        let links: SkillLinkRequest =
            serde_json::from_str(r#"{"names":["tdd"],"agents":["gemini-cli"],"unlink":true}"#)
                .unwrap();
        assert_eq!(links.names, vec!["tdd".to_owned()]);
        assert_eq!(links.agents, vec![Agent::GeminiCli]);
        assert!(links.unlink);
        let all: SkillLinkRequest = serde_json::from_str("{}").unwrap();
        assert!(all.names.is_empty() && all.agents.is_empty() && !all.unlink);
    }

    #[test]
    fn a_preview_counts_writes_and_lists_changes_first() {
        let steps = [
            planned(Agent::ClaudeCode, "figma", PlanKind::Skip, "already there"),
            planned(
                Agent::Cursor,
                "figma",
                PlanKind::Refuse,
                "Cursor has no command that adds a server",
            ),
            planned(
                Agent::Codex,
                "figma",
                PlanKind::Write,
                "codex mcp add figma --url https://mcp.example.com/mcp",
            ),
        ];
        let shown = preview(7, "Copy figma to other agents", &steps);
        assert_eq!(shown.plan_id, 7);
        assert_eq!(shown.title, "Copy figma to other agents");
        assert_eq!(shown.writes, 1);
        let order: Vec<(&str, &str)> = shown
            .steps
            .iter()
            .map(|s| (s.agent.as_str(), s.kind))
            .collect();
        assert_eq!(
            order,
            [
                ("Codex", "write"),
                ("Cursor", "refuse"),
                ("Claude Code", "skip")
            ]
        );
        assert_eq!(
            shown.steps[0].detail,
            "codex mcp add figma --url https://mcp.example.com/mcp"
        );
        let keys: std::collections::BTreeSet<&str> =
            shown.steps.iter().map(|s| s.key.as_str()).collect();
        assert_eq!(keys.len(), 3, "keys are unique");
    }

    #[test]
    fn an_empty_plan_has_nothing_to_apply() {
        let shown = preview(1, "Link skills", &[]);
        assert_eq!(shown.writes, 0);
        assert!(shown.steps.is_empty());
    }

    #[test]
    fn same_order_within_a_kind() {
        let steps = [
            planned(Agent::Codex, "a", PlanKind::Write, "x"),
            planned(Agent::Codex, "b", PlanKind::Skip, "y"),
            planned(Agent::Cursor, "a", PlanKind::Write, "z"),
            planned(Agent::Cursor, "b", PlanKind::Skip, "w"),
        ];
        let shown = preview(1, "Link 2 skills", &steps);
        let order: Vec<(&str, &str)> = shown
            .steps
            .iter()
            .map(|s| (s.agent.as_str(), s.item.as_str()))
            .collect();
        assert_eq!(
            order,
            [
                ("Codex", "a"),
                ("Cursor", "a"),
                ("Codex", "b"),
                ("Cursor", "b")
            ]
        );
    }

    #[test]
    fn results_are_summarised() {
        assert_eq!(summary(0, 0), "Nothing changed");
        assert_eq!(summary(2, 0), "2 done");
        assert_eq!(summary(0, 1), "1 failed");
        assert_eq!(summary(2, 1), "2 done, 1 failed");

        let report = WriteReport {
            results: vec![
                applied(Agent::Cursor, "figma", Outcome::Refused, "no command"),
                applied(Agent::OpenCode, "figma", Outcome::Skipped, "already there"),
                applied(Agent::Codex, "figma", Outcome::Failed, "not verified"),
                applied(
                    Agent::ClaudeCode,
                    "figma",
                    Outcome::Done,
                    "added to ~/.claude.json",
                ),
                applied(Agent::GeminiCli, "figma", Outcome::Done, "added"),
            ],
        };
        let shown = result(&report);
        assert_eq!((shown.done, shown.failed), (2, 1));
        assert_eq!(shown.summary, "2 done, 1 failed");
        let order: Vec<(&str, &str)> = shown
            .rows
            .iter()
            .map(|r| (r.agent.as_str(), r.outcome))
            .collect();
        assert_eq!(
            order,
            [
                ("Claude Code", "done"),
                ("Gemini CLI", "done"),
                ("Codex", "failed"),
                ("Cursor", "refused"),
                ("OpenCode", "skipped"),
            ]
        );
        assert_eq!(shown.rows[0].detail, "added to ~/.claude.json");
        assert_eq!(result(&WriteReport::default()).summary, "Nothing changed");
    }

    #[test]
    fn titles_name_the_work() {
        assert_eq!(mcp_title("figma"), "Copy figma to other agents");
        let names = |n: &[&str]| n.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let steps = [
            planned(Agent::Codex, "tdd", PlanKind::Write, "x"),
            planned(Agent::Cursor, "tdd", PlanKind::Write, "x"),
            planned(Agent::Codex, "research", PlanKind::Skip, "x"),
            planned(Agent::Codex, "grilling", PlanKind::Skip, "x"),
        ];
        assert_eq!(skills_title(false, &names(&["tdd"]), &steps), "Link tdd");
        assert_eq!(
            skills_title(true, &names(&["avoid-ai-writing"]), &steps),
            "Unlink avoid-ai-writing"
        );
        assert_eq!(
            skills_title(false, &names(&["a", "b", "a"]), &steps),
            "Link 2 skills"
        );
        assert_eq!(skills_title(false, &[], &steps), "Link 3 skills");
        assert_eq!(skills_title(true, &[], &[]), "Unlink skills");
    }

    #[test]
    fn a_plan_is_applied_once_and_only_by_its_id() {
        let pending = PendingWrite::default();
        let plan = |name: &str| {
            WritePlan::Skills(
                // No such skill exists in an empty skills folder; the plan has no steps.
                yardmaster_agents::write::plan_skill_unlinks(
                    &yardmaster_agents::ConfigRoots::under("/nonexistent-home-for-test"),
                    &[name.to_owned()],
                    &[Agent::Codex],
                )
                .unwrap(),
            )
        };
        assert_eq!(pending.take(1).unwrap_err(), STALE, "nothing is pending");
        pending.store(1, plan("a")).unwrap();
        assert_eq!(pending.take(2).unwrap_err(), STALE, "wrong id");
        assert!(
            pending.0.lock().unwrap().is_some(),
            "a wrong id leaves the plan pending"
        );
        pending.store(3, plan("b")).unwrap();
        assert_eq!(
            pending.take(1).unwrap_err(),
            STALE,
            "replaced by a newer one"
        );
        assert!(pending.take(3).is_ok());
        assert_eq!(pending.take(3).unwrap_err(), STALE, "taken once");
    }

    #[test]
    fn plan_ids_increase() {
        let a = next_plan_id();
        let b = next_plan_id();
        assert!(b > a);
    }
}
