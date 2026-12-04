//! The Config view: what each agent loads (MCP servers, skills, rules, hooks,
//! permissions), read from `yardmaster_agents::config`.
//!
//! The inventory is read-only and never carries secret values; every label the view
//! shows (tilde paths, state words, the summary line) is made here.

use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};
use yardmaster_agents::config::hooks::{hook_flags, when_label, HookFlagKind};
use yardmaster_agents::config::{
    tokens_label, tokens_short, AgentBudget, ConfigUsage, DriftState, Finding, FindingCode,
    Inventory, McpServer, RuleFile, RuleKind, Scope, Severity, Skill, SkillInstall, SkillLink,
    Transport, UsageCount, USAGE_DAYS,
};
use yardmaster_agents::usage::local_format;
use yardmaster_agents::write::rules::MAX_RULE_BYTES;
use yardmaster_core::Agent;

use crate::sessions::{count_label, project_label, size_label, tilde};

/// What the Config view asks for.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ConfigRequest {
    /// Only this agent's entries; all agents when absent.
    pub agent: Option<Agent>,
}

/// Everything the Config view shows.
#[derive(Debug, Clone, Serialize)]
pub struct ConfigPayload {
    /// `3 MCP servers · 41 skills · 12 rule files · 5 hooks across 9 projects`.
    pub summary: String,
    /// Number of warnings among the findings (the nav badge).
    pub warnings: u32,
    /// Most serious first.
    pub findings: Vec<FindingRow>,
    /// The same server across agents, one row each.
    pub mcp: Vec<McpRow>,
    /// Column headers of the skills table.
    pub skill_hosts: Vec<String>,
    /// The same columns with what the view needs to draw and hide them.
    pub skill_columns: Vec<SkillColumn>,
    /// What each cell state means, for the legend.
    pub skill_legend: Vec<SkillLegend>,
    /// One row per skill.
    pub skills: Vec<SkillRow>,
    /// Rule files, user level first.
    pub rules: Vec<RuleRow>,
    /// Rule file pairs that may have drifted.
    pub drift: Vec<DriftRow>,
    /// Hooks.
    pub hooks: Vec<HookRow>,
    /// Permission settings, one group per agent.
    pub permissions: Vec<PermissionGroup>,
    /// Configuration files that were read.
    pub files: Vec<FileRow>,
    /// Project folders that were looked at.
    pub projects: u32,
    /// What every session starts with, per project (an estimate).
    pub budgets: Vec<BudgetRow>,
}

/// The estimated context budget of one project: what every session starts with.
#[derive(Debug, Clone, Serialize)]
pub struct BudgetRow {
    /// Stable React key.
    pub key: String,
    /// The project, tilde-shortened.
    pub project: String,
    /// Agents that start with the same things are one group.
    pub groups: Vec<BudgetGroup>,
}

/// One or more agents that start with the same rule files, skills, and servers.
#[derive(Debug, Clone, Serialize)]
pub struct BudgetGroup {
    /// The agents' labels.
    pub agents: Vec<String>,
    /// The agents themselves, for their marks.
    pub agent_ids: Vec<Agent>,
    /// Estimated tokens (rules and skills index; MCP not counted).
    pub total_tokens: u64,
    /// `~4.2k tokens + 3 MCP servers, not counted`.
    pub label: String,
    /// `~4.2k tokens`.
    pub total_label: String,
    /// `rules ~2.1k, skills ~1.4k`.
    pub parts: String,
    /// The sized parts of the estimate, largest first: rule files, then the skills
    /// index. Each is one segment of the bar.
    pub components: Vec<BudgetComponent>,
    /// `+ 3 MCP servers, not sized`, or nothing without servers.
    pub mcp_note: Option<String>,
    /// The enabled servers' names (their tool schemas are not on disk).
    pub servers: Vec<String>,
    /// The rule files that apply, outermost first.
    pub rules: Vec<BudgetRuleRow>,
    /// Skills in the index.
    pub skills: u32,
    /// Enabled MCP servers (their tool schemas are not on disk, so not counted).
    pub mcp_servers: u32,
}

/// One sized part of a budget: the rule files, or the skills index.
#[derive(Debug, Clone, Serialize)]
pub struct BudgetComponent {
    /// `rules` or `skills`: picks the series colour.
    pub key: &'static str,
    /// `Rule files`, `Skills index`.
    pub label: &'static str,
    /// Estimated tokens.
    pub tokens: u64,
    /// `~2.1k`.
    pub value: String,
    /// `3 files`, `41 skills`.
    pub note: String,
    /// What adds up to it, largest first (at most [`BUDGET_ITEMS`]).
    pub items: Vec<BudgetItem>,
    /// `and 12 more, ~1.1k`, when items were left out.
    pub more: Option<String>,
}

/// One rule file or skill inside a budget part.
#[derive(Debug, Clone, Serialize)]
pub struct BudgetItem {
    /// Tilde path of the rule file, or the skill's name.
    pub label: String,
    /// `global`, `parent folder`, `project` for a rule file; empty for a skill.
    pub detail: String,
    /// Absolute path of a rule file, for its tooltip.
    pub path: Option<String>,
    /// Estimated tokens.
    pub tokens: u64,
    /// `~2.1k`.
    pub value: String,
}

/// The most items a budget part lists; the rest are summed in `more`.
pub const BUDGET_ITEMS: usize = 12;

/// One rule file in a budget.
#[derive(Debug, Clone, Serialize)]
pub struct BudgetRuleRow {
    /// Tilde path.
    pub file: String,
    /// Absolute path.
    pub path: String,
    /// `CLAUDE.md`, ...
    pub kind: String,
    /// `global`, `parent folder`, or `this project`.
    pub source: String,
    /// `~2.1k tokens`.
    pub tokens: String,
}

/// Usage counts of MCP servers and skills over the last days, from transcripts.
#[derive(Debug, Clone, Serialize)]
pub struct UsagePayload {
    /// The window in days.
    pub days: u64,
    /// `412 transcripts, 1.2 GB, 6 s`.
    pub note: String,
    /// One row per (agent, server).
    pub mcp: Vec<UsageRow>,
    /// One row per MCP server group (the Config view's MCP rows), summed over the
    /// agents whose calls are counted; groups with no such agent are left out.
    pub mcp_groups: Vec<McpUsageRow>,
    /// One row per skill.
    pub skills: Vec<UsageRow>,
}

/// How often one MCP server was used, summed over the agents that have it.
#[derive(Debug, Clone, Serialize)]
pub struct McpUsageRow {
    /// The group's identity, as `McpRow::identity`.
    pub identity: String,
    /// Calls in the window.
    pub count: u32,
    /// `Used 14 times in 30 days`, `Used once in 30 days`, `Not used in 30 days`.
    pub label: String,
    /// `Last 3 Nov 2026`, or empty.
    pub last_used: String,
}

/// How often one MCP server or skill was used.
#[derive(Debug, Clone, Serialize)]
pub struct UsageRow {
    /// The agent's label.
    pub agent: String,
    /// The server's or skill's name.
    pub name: String,
    /// Calls in the window.
    pub count: u32,
    /// `used 14 times`, `used once`, `not used in 30 days`.
    pub label: String,
    /// `Last 3 Nov 2026`, or empty.
    pub last_used: String,
}

/// One finding.
#[derive(Debug, Clone, Serialize)]
pub struct FindingRow {
    /// Stable React key.
    pub key: String,
    /// `warn` or `info`.
    pub severity: String,
    /// The finding code label (`bypass_permissions`).
    pub code: String,
    /// The agent concerned.
    pub agent: Option<String>,
    /// One sentence.
    pub message: String,
    /// The exact setting text to remove from the file, for broad permissions.
    pub copy_line: Option<String>,
    /// `~/.claude/settings.json`.
    pub file: String,
    /// Absolute path.
    pub path: String,
    /// `user`, `project`, `local`.
    pub scope: String,
    /// The project, tilde-shortened.
    pub project: Option<String>,
    /// The Config section the finding is about (`mcp`, `skills`, `rules`, `hooks`,
    /// `permissions`), when the view has one for it.
    pub section: Option<String>,
    /// The row to scroll to inside that section: a hook's or rule's `key`, a
    /// permission group's `key`, or a skill's file path; `None` when the whole section
    /// is meant.
    pub target: Option<String>,
}

/// One MCP server across agents.
#[derive(Debug, Clone, Serialize)]
pub struct McpRow {
    /// Stable React key.
    pub key: String,
    /// The server's name.
    pub name: String,
    /// What the check command is given to pick this group: the identity (command line
    /// or URL, normalised), or agent and name when the transport is unknown.
    pub identity: String,
    /// The command line or URL, or `no command or URL`.
    pub how: String,
    /// `stdio`, `http`, `sse`, `unknown`.
    pub kind: String,
    /// `Runs a local command (stdio)`, `Remote server over HTTP`, …: the transport
    /// icon's tooltip.
    pub kind_label: &'static str,
    /// Every agent that has it.
    pub agents: Vec<McpMember>,
    /// `on` (every entry switched on), `partly`, or `off`.
    pub state: &'static str,
    /// `On in 2 agents`, `On in Claude Code, off in Codex`, `Off in every agent`.
    pub state_label: String,
    /// Agents with user-level MCP servers that lack this one.
    pub missing: Vec<String>,
    /// The same agents, to pass back to the copy command.
    pub missing_ids: Vec<Agent>,
    /// The entry a copy starts from: a user-level one that is on and has no secret,
    /// else one that is on and has no secret, else the first.
    pub copy_from: Option<Agent>,
    /// `Add to Codex, Gemini CLI…`, when some agent lacks it.
    pub copy_label: Option<String>,
    /// What the copy does, for its tooltip.
    pub copy_note: Option<String>,
}

/// One agent's entry for an MCP server.
#[derive(Debug, Clone, Serialize)]
pub struct McpMember {
    /// The agent's label.
    pub agent: String,
    /// The agent itself, for the view to pass back to the write commands.
    pub agent_id: Agent,
    /// `user`, `project`, `local`.
    pub scope: String,
    /// False when the file disables it.
    pub enabled: bool,
    /// A credential sits in the file.
    pub secret: bool,
    /// Tilde path of the file.
    pub file: String,
    /// Absolute path.
    pub path: String,
    /// `global · ~/.claude.json · off · secret in file`.
    pub detail: String,
}

/// One skill.
#[derive(Debug, Clone, Serialize)]
pub struct SkillRow {
    /// Stable React key.
    pub key: String,
    /// The folder name.
    pub name: String,
    /// The front-matter description.
    pub description: Option<String>,
    /// Whether the canonical folder has it.
    pub canonical: bool,
    /// One cell per skill host, in `skill_hosts` order.
    pub cells: Vec<SkillCell>,
    /// Project-level installs: `Codex in ~/code/app`.
    pub projects: Vec<String>,
    /// What is wrong with its `SKILL.md` against the Agent Skills specification, for
    /// the files in view (the canonical copy's, and the selected agent's installs').
    pub problems: Vec<SkillProblemRow>,
}

/// One way a `SKILL.md` departs from the Agent Skills specification.
#[derive(Debug, Clone, Serialize)]
pub struct SkillProblemRow {
    /// The problem code label (`bad_name`, `no_description`, `long_body`, …).
    pub code: String,
    /// One sentence naming the offending value or count.
    pub detail: String,
    /// Tilde path of the `SKILL.md`.
    pub file: String,
    /// Absolute path.
    pub path: String,
}

/// One agent's user-level copy of a skill.
#[derive(Debug, Clone, Serialize)]
pub struct SkillCell {
    /// The agent's label.
    pub agent: String,
    /// The agent itself, for the view to pass back to the write commands.
    pub agent_id: Agent,
    /// `link`, `shared`, `copy`, `stale`, `own`, `none`, `unsupported`.
    pub state: String,
    /// The word the cell shows: `Linked`, `Shared`, `Copy`, `Differs`, `Only here`,
    /// `Missing`, `Not shared`.
    pub label: String,
    /// One sentence for the tooltip, naming the agent.
    pub detail: String,
    /// Absolute path of the install.
    pub path: Option<String>,
}

/// One column of the skills matrix: an installed agent that loads skills.
#[derive(Debug, Clone, Serialize)]
pub struct SkillColumn {
    /// The agent's label.
    pub agent: String,
    /// The agent itself (what the hide setting stores and the write commands take).
    pub agent_id: Agent,
    /// Yardmaster can link a shared skill into its folder.
    pub can_link: bool,
    /// It reads `~/.agents/skills` itself, so it needs no link.
    pub reads_shared: bool,
}

/// What one cell state means.
#[derive(Debug, Clone, Serialize)]
pub struct SkillLegend {
    /// The state, as in [`SkillCell::state`].
    pub state: String,
    /// The word the cell shows.
    pub label: String,
    /// One sentence.
    pub detail: String,
}

/// One rule file.
#[derive(Debug, Clone, Serialize)]
pub struct RuleRow {
    /// Stable React key.
    pub key: String,
    /// Tilde path.
    pub file: String,
    /// Absolute path.
    pub path: String,
    /// `CLAUDE.md`, `AGENTS.md`, …
    pub kind: String,
    /// Agent labels that load it.
    pub readers: Vec<String>,
    /// The same agents, for their marks.
    pub reader_ids: Vec<Agent>,
    /// Line count.
    pub lines: u32,
    /// `4.2 KB`.
    pub size: String,
    /// Estimated tokens (characters / 4).
    pub tokens: u64,
    /// `~2.1k tokens`, an estimate.
    pub tokens_label: String,
    /// Where it is loaded: `every project`, a project, or `~/a and 2 more`.
    pub loaded_in: String,
    /// `adds ~2.1k tokens to every session in ~/code/app`.
    pub adds: String,
    /// `user`, `project`, `local`.
    pub scope: String,
    /// The project, tilde-shortened.
    pub project: Option<String>,
    /// `Changed 3 Oct 2026`, or empty.
    pub modified: String,
    /// `@` imports.
    pub imports: Vec<String>,
    /// Link target when the file is a symbolic link.
    pub link_to: Option<String>,
    /// Yardmaster can edit it: a plain `CLAUDE.md`, `AGENTS.md`, or `GEMINI.md` of at
    /// most 1 MiB (not a link, not a Cursor rule).
    pub editable: bool,
    /// `global`, or `project · ~/code/app`.
    pub scope_label: String,
    /// How it relates to its drift partner, when it has one.
    pub drift: Option<RuleDrift>,
}

/// A rule file's drift state, seen from that file.
#[derive(Debug, Clone, Serialize)]
pub struct RuleDrift {
    /// `same`, `linked`, `imported`, `different`.
    pub state: &'static str,
    /// `Differs from AGENTS.md`, `Same text as CLAUDE.md`, `Imports AGENTS.md`, …
    pub label: String,
}

/// Two rule files that may have drifted.
#[derive(Debug, Clone, Serialize)]
pub struct DriftRow {
    /// Stable React key.
    pub key: String,
    /// The project, tilde-shortened.
    pub project: Option<String>,
    /// Absolute path of the first file, to pass back to the drift-fix command.
    pub path: String,
    /// First file name.
    pub left: String,
    /// Second file name.
    pub right: String,
    /// `same`, `linked`, `imported`, `different`.
    pub state: String,
    /// `CLAUDE.md and AGENTS.md differ`.
    pub label: String,
    /// The first file can become an import of the second (they are identical or
    /// differ; a link or an import already loads it).
    pub fixable: bool,
}

/// One hook.
#[derive(Debug, Clone, Serialize)]
pub struct HookRow {
    /// Stable React key.
    pub key: String,
    /// The agent's label.
    pub agent: String,
    /// The agent itself, for its mark.
    pub agent_id: Agent,
    /// `PreToolUse`, …
    pub event: String,
    /// When it runs, in plain words: `before every shell command`.
    pub when: String,
    /// The tool matcher.
    pub matcher: Option<String>,
    /// `command`, `prompt`, …
    pub kind: String,
    /// The (redacted) command line.
    pub command: Option<String>,
    /// `5 s`.
    pub timeout: Option<String>,
    /// `user`, `project`, `local`.
    pub scope: String,
    /// `global`, or `project · ~/code/app`.
    pub scope_label: String,
    /// The project, tilde-shortened.
    pub project: Option<String>,
    /// Tilde path of the file.
    pub file: String,
    /// Absolute path.
    pub path: String,
    /// Quiet warnings read from its event and command (Yardmaster never edits hooks).
    pub flags: Vec<HookFlagRow>,
}

/// One quiet warning about a hook.
#[derive(Debug, Clone, Serialize)]
pub struct HookFlagRow {
    /// `network`, `writes_outside`, `every_tool_call`, `missing_script`,
    /// `destructive`, `pipe_to_shell`.
    pub kind: HookFlagKind,
    /// `network`, `writes outside`, …
    pub label: &'static str,
    /// `talks to the network (curl)`.
    pub reason: String,
}

/// One permission setting.
#[derive(Debug, Clone, Serialize)]
pub struct PermissionRow {
    /// Stable React key.
    pub key: String,
    /// The agent's label.
    pub agent: String,
    /// `permissions.allow`, …
    pub setting: String,
    /// The values as written.
    pub values: Vec<String>,
    /// `user`, `project`, `local`.
    pub scope: String,
    /// The project, tilde-shortened.
    pub project: Option<String>,
    /// Tilde path of the file.
    pub file: String,
    /// Absolute path.
    pub path: String,
}

/// All permission settings of one agent: a collapsible box in the view.
#[derive(Debug, Clone, Serialize)]
pub struct PermissionGroup {
    /// Stable React key; also what a finding's `target` names.
    pub key: String,
    /// The agent's label.
    pub agent: String,
    /// The agent, for its mark.
    pub agent_id: Agent,
    /// One line for the header: `41 allow · 3 ask · defaultMode default`.
    pub summary: String,
    /// A finding with severity `warn` concerns this agent's permissions.
    pub risky: bool,
    /// Those findings' sentences.
    pub warnings: Vec<String>,
    /// One section per file and project, user first, then project, then local.
    pub sections: Vec<PermissionSection>,
    /// Folder-trust rows (`hasTrustDialogAccepted`, `trust_level`), kept apart: there is
    /// one per project and they would bury the rest.
    pub trust: Vec<PermissionRow>,
    /// `31 trusted, 5 not`, empty when there are none.
    pub trust_summary: String,
}

/// The settings of one agent read from one file.
#[derive(Debug, Clone, Serialize)]
pub struct PermissionSection {
    /// Stable React key.
    pub key: String,
    /// `user`, `project`, `local`.
    pub scope: String,
    /// `global`, `project · ~/code/app`, `local · ~/code/app`.
    pub label: String,
    /// Tilde path of the file.
    pub file: String,
    /// Absolute path.
    pub path: String,
    /// `3 settings`.
    pub count: String,
    /// The settings in this file.
    pub rows: Vec<PermissionRow>,
}

/// One configuration file that was read.
#[derive(Debug, Clone, Serialize)]
pub struct FileRow {
    /// Stable React key.
    pub key: String,
    /// Tilde path.
    pub file: String,
    /// Absolute path.
    pub path: String,
    /// The agent's label.
    pub agent: String,
    /// `user`, `project`, `local`.
    pub scope: String,
    /// The project, tilde-shortened.
    pub project: Option<String>,
    /// `1.2 KB`.
    pub size: String,
    /// Why it could not be read.
    pub problem: Option<String>,
}

/// Build the view's payload from an inventory, keeping only `request.agent`'s entries.
#[must_use]
pub fn payload(inv: &Inventory, request: &ConfigRequest, home: Option<&Path>) -> ConfigPayload {
    let wanted = request.agent.as_ref();
    let keep = |agent: &Agent| wanted.is_none_or(|w| w == agent);
    let proj = |p: &Option<std::path::PathBuf>| p.as_deref().map(|p| tilde(p, home));
    let file = |p: &Path| tilde(p, home);
    let path = |p: &Path| p.display().to_string();

    let findings: Vec<FindingRow> = inv
        .findings
        .iter()
        .enumerate()
        .filter(|(_, f)| f.agent.as_ref().is_none_or(keep))
        .map(|(i, f)| {
            let (section, target) = finding_focus(inv, f);
            FindingRow {
                key: format!("f{i}"),
                severity: severity_label(f.severity).to_owned(),
                code: f.code.label().to_owned(),
                agent: f.agent.as_ref().map(Agent::label),
                message: f.message.clone(),
                copy_line: inv.remove_line(f).map(str::to_owned),
                file: file(&f.source),
                path: path(&f.source),
                scope: f.scope.label().to_owned(),
                project: proj(&f.project),
                section: section.map(str::to_owned),
                target,
            }
        })
        .collect();
    let warnings =
        u32::try_from(findings.iter().filter(|f| f.severity == "warn").count()).unwrap_or(u32::MAX);

    let mcp = mcp_rows(inv, wanted, home);
    let skill_hosts: Vec<String> = inv.skill_hosts.iter().map(|h| h.agent.label()).collect();
    let skill_columns = skill_columns(inv);
    let skills = skill_rows(inv, wanted, home);

    let rules = rule_rows(inv, wanted, home);
    let drift = drift_rows(inv, home);
    let (hooks, permissions, files) = setting_rows(inv, wanted, home);

    let projects = u32::try_from(inv.projects.len()).unwrap_or(u32::MAX);
    ConfigPayload {
        summary: summary(mcp.len(), skills.len(), rules.len(), hooks.len(), projects),
        warnings,
        findings,
        mcp,
        skill_hosts,
        skill_columns,
        skill_legend: skill_legend(),
        skills,
        rules,
        drift,
        hooks,
        permissions,
        files,
        projects,
        budgets: budget_rows(inv, wanted, home),
    }
}

/// `every project`, the one project, or `~/a and 2 more`.
fn loaded_in(rule: &RuleFile, home: Option<&Path>) -> String {
    if rule.reach.every_project {
        return "every project".to_owned();
    }
    match rule.reach.projects.as_slice() {
        [] => "no known project".to_owned(),
        [one] => tilde(one, home),
        [first, rest @ ..] => format!("{} and {} more", tilde(first, home), rest.len()),
    }
}

/// `adds ~2.1k tokens to every session in ~/code/app`.
fn adds_label(rule: &RuleFile, home: Option<&Path>) -> String {
    let tokens = tokens_label(rule.tokens);
    if rule.reach.every_project {
        format!("adds {tokens} to every session, in every project")
    } else if rule.reach.projects.is_empty() {
        format!("adds {tokens} to sessions in its folder")
    } else {
        format!(
            "adds {tokens} to every session in {}",
            loaded_in(rule, home)
        )
    }
}

fn budget_rows(inv: &Inventory, wanted: Option<&Agent>, home: Option<&Path>) -> Vec<BudgetRow> {
    inv.budgets
        .iter()
        .enumerate()
        .filter_map(|(i, b)| {
            let mut groups: Vec<(&AgentBudget, Vec<Agent>)> = Vec::new();
            for a in b
                .agents
                .iter()
                .filter(|a| wanted.is_none_or(|w| w == &a.agent))
            {
                let same = |g: &AgentBudget| {
                    g.skills == a.skills
                        && g.skills_tokens == a.skills_tokens
                        && g.skill_entries == a.skill_entries
                        && g.servers == a.servers
                        && g.rules.len() == a.rules.len()
                        && g.rules
                            .iter()
                            .zip(&a.rules)
                            .all(|(x, y)| x.path == y.path && x.tokens == y.tokens)
                };
                match groups.iter_mut().find(|(g, _)| same(g)) {
                    Some((_, agents)) => agents.push(a.agent.clone()),
                    None => groups.push((a, vec![a.agent.clone()])),
                }
            }
            if groups.is_empty() {
                return None;
            }
            Some(BudgetRow {
                key: format!("b{i}"),
                project: tilde(&b.project, home),
                groups: groups
                    .into_iter()
                    .map(|(a, agent_ids)| BudgetGroup {
                        agents: agent_ids.iter().map(Agent::label).collect(),
                        agent_ids,
                        total_tokens: a.total_tokens,
                        label: a.label(),
                        total_label: tokens_label(a.total_tokens),
                        parts: a.parts_label(),
                        components: budget_components(a, home),
                        mcp_note: match a.mcp_servers {
                            0 => None,
                            1 => Some("+ 1 MCP server, not sized".to_owned()),
                            n => Some(format!("+ {n} MCP servers, not sized")),
                        },
                        servers: a.servers.clone(),
                        rules: a
                            .rules
                            .iter()
                            .map(|r| BudgetRuleRow {
                                file: tilde(&r.path, home),
                                path: r.path.display().to_string(),
                                kind: r.kind.label().to_owned(),
                                source: r.source.label().to_owned(),
                                tokens: tokens_label(r.tokens),
                            })
                            .collect(),
                        skills: a.skills,
                        mcp_servers: a.mcp_servers,
                    })
                    .collect(),
            })
        })
        .collect()
}

/// The sized parts of one budget, largest first: the rule files and the skills index,
/// each with what adds up to it.
fn budget_components(a: &AgentBudget, home: Option<&Path>) -> Vec<BudgetComponent> {
    let mut out = Vec::new();
    if !a.rules.is_empty() {
        let mut items: Vec<BudgetItem> = a
            .rules
            .iter()
            .map(|r| BudgetItem {
                label: tilde(&r.path, home),
                detail: r.source.label().to_owned(),
                path: Some(r.path.display().to_string()),
                tokens: r.tokens,
                value: format!("~{}", tokens_short(r.tokens)),
            })
            .collect();
        items.sort_by_key(|x| std::cmp::Reverse(x.tokens));
        out.push(budget_component(
            "rules",
            "Rule files",
            a.rule_tokens,
            plural(a.rules.len(), "file", "files"),
            items,
        ));
    }
    if a.skills > 0 {
        let items: Vec<BudgetItem> = a
            .skill_entries
            .iter()
            .map(|s| BudgetItem {
                label: s.name.clone(),
                detail: String::new(),
                path: None,
                tokens: s.tokens,
                value: format!("~{}", tokens_short(s.tokens)),
            })
            .collect();
        out.push(budget_component(
            "skills",
            "Skills index",
            a.skills_tokens,
            plural(a.skills as usize, "skill", "skills"),
            items,
        ));
    }
    out.sort_by_key(|x| std::cmp::Reverse(x.tokens));
    out
}

/// One budget part, its items cut to [`BUDGET_ITEMS`] with the rest summed.
fn budget_component(
    key: &'static str,
    label: &'static str,
    tokens: u64,
    note: String,
    mut items: Vec<BudgetItem>,
) -> BudgetComponent {
    let rest: Vec<BudgetItem> = items.split_off(items.len().min(BUDGET_ITEMS));
    let more = (!rest.is_empty()).then(|| {
        let sum: u64 = rest.iter().map(|i| i.tokens).sum();
        format!("and {} more, ~{}", rest.len(), tokens_short(sum))
    });
    BudgetComponent {
        key,
        label,
        tokens,
        value: format!("~{}", tokens_short(tokens)),
        note,
        items,
        more,
    }
}

/// The usage payload: counts as the scanner reported them, labels made here.
/// `seconds` is how long the count took; `inv` gives the MCP server groups the
/// counts are summed over.
#[must_use]
pub fn usage_payload(inv: &Inventory, usage: &ConfigUsage, seconds: u64) -> UsagePayload {
    let last = |ms: Option<u64>| {
        ms.map(|ms| local_format(ms, "%-d %b %Y"))
            .filter(|s| !s.is_empty())
            .map_or_else(String::new, |d| format!("Last {d}"))
    };
    let row = |u: &UsageCount| UsageRow {
        agent: u.agent.label(),
        name: u.name.clone(),
        count: u.count,
        label: u.label(USAGE_DAYS),
        last_used: last(u.last_used_ms),
    };
    let mcp_groups = inv
        .mcp_groups()
        .iter()
        .filter_map(|g| {
            let counted: Vec<&UsageCount> = g
                .members
                .iter()
                .filter_map(|&m| {
                    let s = &inv.mcp[m];
                    usage.mcp_count(&s.agent, &s.name)
                })
                .collect();
            if counted.is_empty() {
                return None;
            }
            // The same entry can be read from two files of one agent: count it once.
            let mut seen: Vec<(&Agent, &str)> = Vec::new();
            let mut count = 0u32;
            let mut latest: Option<u64> = None;
            for u in counted {
                if seen.contains(&(&u.agent, u.name.as_str())) {
                    continue;
                }
                seen.push((&u.agent, u.name.as_str()));
                count = count.saturating_add(u.count);
                latest = latest.max(u.last_used_ms);
            }
            Some(McpUsageRow {
                identity: g.key.clone(),
                count,
                label: group_use_label(count, usage.days),
                last_used: last(latest),
            })
        })
        .collect();
    UsagePayload {
        days: usage.days,
        note: format!(
            "{} {}, {}, {seconds} s",
            count_label(u64::from(usage.sessions)),
            if usage.sessions == 1 {
                "transcript"
            } else {
                "transcripts"
            },
            size_label(usage.bytes),
        ),
        mcp: usage.mcp.iter().map(row).collect(),
        mcp_groups,
        skills: usage.skills.iter().map(row).collect(),
    }
}

/// `Used 14 times in 30 days`, `Used once in 30 days`, `Not used in 30 days`.
fn group_use_label(count: u32, days: u64) -> String {
    match count {
        0 => format!("Not used in {days} days"),
        1 => format!("Used once in {days} days"),
        n => format!("Used {} times in {days} days", count_label(u64::from(n))),
    }
}

fn mcp_rows(inv: &Inventory, wanted: Option<&Agent>, home: Option<&Path>) -> Vec<McpRow> {
    let keep = |agent: &Agent| wanted.is_none_or(|w| w == agent);
    let file = |p: &Path| tilde(p, home);
    let path = |p: &Path| p.display().to_string();
    inv.mcp_groups()
        .iter()
        .enumerate()
        .filter_map(|(i, g)| {
            let members: Vec<&McpServer> = g.members.iter().map(|&m| &inv.mcp[m]).collect();
            if !members.iter().any(|m| keep(&m.agent)) {
                return None;
            }
            let first = members.first()?;
            let missing_ids: Vec<Agent> = if members.iter().any(|m| m.scope == Scope::User) {
                missing_agents(inv, &members)
                    .into_iter()
                    .filter(|a| keep(a))
                    .collect()
            } else {
                Vec::new()
            };
            let missing: Vec<String> = missing_ids.iter().map(Agent::label).collect();
            let shown: Vec<&McpServer> =
                members.iter().copied().filter(|m| keep(&m.agent)).collect();
            let (state, state_label) = mcp_state(&shown);
            let copy_from = copy_source(&members).map(|m| m.agent.clone());
            let copy_label =
                (!missing.is_empty()).then(|| format!("Add to {}…", list_short(&missing)));
            let copy_note = copy_from
                .as_ref()
                .filter(|_| !missing.is_empty())
                .map(|from| {
                    format!(
                        "Preview adding {} to {} with each agent's own mcp add command, copying \
                     the {} entry. Nothing is written until you apply; entries with \
                     environment values or headers are not copied.",
                        g.name,
                        list_and(&missing),
                        from.label()
                    )
                });
            Some(McpRow {
                key: format!("m{i}"),
                name: g.name.clone(),
                identity: g.key.clone(),
                how: transport_how(&first.transport),
                kind: transport_kind(&first.transport).to_owned(),
                kind_label: transport_kind_label(&first.transport),
                state,
                state_label,
                missing_ids,
                copy_from,
                copy_label,
                copy_note,
                agents: shown
                    .iter()
                    .map(|m| McpMember {
                        agent: if inv.in_written_file(m) {
                            m.agent.label()
                        } else {
                            // The second Claude Code state file: named, so it is not
                            // mistaken for the one copies go to.
                            format!("{} ({})", m.agent.label(), file(&m.source))
                        },
                        agent_id: m.agent.clone(),
                        scope: m.scope.label().to_owned(),
                        enabled: m.enabled,
                        secret: m.has_secrets,
                        file: file(&m.source),
                        path: path(&m.source),
                        detail: member_detail(m, home),
                    })
                    .collect(),
                missing,
            })
        })
        .collect()
}

fn skill_rows(inv: &Inventory, wanted: Option<&Agent>, home: Option<&Path>) -> Vec<SkillRow> {
    let keep = |agent: &Agent| wanted.is_none_or(|w| w == agent);
    inv.skills
        .iter()
        .enumerate()
        .map(|(i, s)| SkillRow {
            key: format!("s{i}"),
            name: s.name.clone(),
            description: s.description.clone(),
            canonical: s.canonical.is_some(),
            cells: inv
                .skill_hosts
                .iter()
                .map(|h| skill_cell(s, &h.agent))
                .collect(),
            projects: s
                .installs
                .iter()
                .filter(|n| n.scope != Scope::User && keep(&n.agent))
                .map(|n| {
                    format!(
                        "{} in {}",
                        n.agent.label(),
                        n.project
                            .as_deref()
                            .map_or_else(|| "a project".to_owned(), |p| tilde(p, home))
                    )
                })
                .collect(),
            problems: skill_problem_rows(s, wanted, home),
        })
        .collect()
}

/// The problems of `skill`'s files that are in view for `wanted`: all of them without
/// an agent choice, else the canonical copy's (every agent's folder links to or copies
/// it) and those of that agent's own installs.
pub(crate) fn skill_problem_rows(
    skill: &Skill,
    wanted: Option<&Agent>,
    home: Option<&Path>,
) -> Vec<SkillProblemRow> {
    let in_view = |file: &Path| {
        wanted.is_none_or(|agent| {
            skill
                .canonical
                .as_deref()
                .is_some_and(|canonical| file.starts_with(canonical))
                || skill
                    .installs
                    .iter()
                    .any(|i| &i.agent == agent && file.starts_with(&i.path))
        })
    };
    skill
        .problems
        .iter()
        .filter(|p| in_view(&p.path))
        .map(|p| SkillProblemRow {
            code: p.code.label().to_owned(),
            detail: p.detail.clone(),
            file: tilde(&p.path, home),
            path: p.path.display().to_string(),
        })
        .collect()
}

fn rule_rows(inv: &Inventory, wanted: Option<&Agent>, home: Option<&Path>) -> Vec<RuleRow> {
    let proj = |p: &Option<std::path::PathBuf>| p.as_deref().map(|p| tilde(p, home));
    let file = |p: &Path| tilde(p, home);
    let path = |p: &Path| p.display().to_string();
    inv.rules
        .iter()
        .enumerate()
        .filter(|(_, r)| wanted.is_none_or(|w| r.readers.contains(w)))
        .map(|(i, r)| RuleRow {
            key: format!("r{i}"),
            file: file(&r.path),
            path: path(&r.path),
            kind: r.kind.label().to_owned(),
            readers: r.readers.iter().map(Agent::label).collect(),
            reader_ids: r.readers.clone(),
            lines: r.lines,
            size: size_label(r.bytes),
            tokens: r.tokens,
            tokens_label: tokens_label(r.tokens),
            loaded_in: loaded_in(r, home),
            adds: adds_label(r, home),
            scope: r.scope.label().to_owned(),
            project: proj(&r.project),
            modified: r
                .modified_ms
                .map(|ms| local_format(ms, "%-d %b %Y"))
                .filter(|s| !s.is_empty())
                .map_or_else(String::new, |d| format!("Changed {d}")),
            imports: r.imports.clone(),
            link_to: r.link_to.as_deref().map(file),
            editable: rule_editable(r.kind, r.bytes, r.link_to.is_some()),
            scope_label: scope_label(r.scope, r.project.as_deref(), home),
            drift: rule_drift(inv, r),
        })
        .collect()
}

fn drift_rows(inv: &Inventory, home: Option<&Path>) -> Vec<DriftRow> {
    let proj = |p: &Option<std::path::PathBuf>| p.as_deref().map(|p| tilde(p, home));
    let path = |p: &Path| p.display().to_string();
    inv.drift
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let left = file_name(&d.left);
            let right = file_name(&d.right);
            DriftRow {
                key: format!("d{i}"),
                project: proj(&d.project),
                label: drift_label(&left, &right, d.state),
                path: path(&d.left),
                fixable: matches!(d.state, DriftState::Same | DriftState::Different),
                left,
                right,
                state: drift_state(d.state).to_owned(),
            }
        })
        .collect()
}

fn setting_rows(
    inv: &Inventory,
    wanted: Option<&Agent>,
    home: Option<&Path>,
) -> (Vec<HookRow>, Vec<PermissionGroup>, Vec<FileRow>) {
    let keep = |agent: &Agent| wanted.is_none_or(|w| w == agent);
    let proj = |p: &Option<std::path::PathBuf>| p.as_deref().map(|p| tilde(p, home));
    let file = |p: &Path| tilde(p, home);
    let path = |p: &Path| p.display().to_string();
    let hooks: Vec<HookRow> = inv
        .hooks
        .iter()
        .enumerate()
        .filter(|(_, h)| keep(&h.agent))
        .map(|(i, h)| HookRow {
            key: format!("h{i}"),
            agent: h.agent.label(),
            agent_id: h.agent.clone(),
            event: h.event.clone(),
            when: when_label(&h.event, h.matcher.as_deref()),
            matcher: h.matcher.clone(),
            kind: h.kind.clone(),
            command: h.command.clone(),
            timeout: h.timeout_s.map(|s| format!("{s} s")),
            scope: h.scope.label().to_owned(),
            scope_label: scope_label(h.scope, h.project.as_deref(), home),
            project: proj(&h.project),
            file: file(&h.source),
            path: path(&h.source),
            flags: hook_flags(h, home, &|p: &Path| p.exists())
                .into_iter()
                .map(|f| HookFlagRow {
                    kind: f.kind,
                    label: f.kind.label(),
                    reason: f.reason,
                })
                .collect(),
        })
        .collect();

    let rows: Vec<(Scope, PermissionRow)> = inv
        .permissions
        .iter()
        .enumerate()
        .filter(|(_, p)| keep(&p.agent))
        .map(|(i, p)| {
            (
                p.scope,
                PermissionRow {
                    key: format!("p{i}"),
                    agent: p.agent.label(),
                    setting: p.setting.clone(),
                    values: p.values.clone(),
                    scope: p.scope.label().to_owned(),
                    project: proj(&p.project),
                    file: file(&p.source),
                    path: path(&p.source),
                },
            )
        })
        .collect();
    let permissions = permission_groups(inv, &rows, home);

    let files: Vec<FileRow> = inv
        .sources
        .iter()
        .enumerate()
        .filter(|(_, s)| keep(&s.agent))
        .map(|(i, s)| FileRow {
            key: format!("x{i}"),
            file: file(&s.path),
            path: path(&s.path),
            agent: s.agent.label(),
            scope: s.scope.label().to_owned(),
            project: proj(&s.project),
            size: size_label(s.bytes),
            problem: s.problem.clone(),
        })
        .collect();

    (hooks, permissions, files)
}

/// Whether a setting is a folder-trust record, one per project.
fn is_trust(setting: &str) -> bool {
    matches!(setting, "hasTrustDialogAccepted" | "trust_level")
}

/// Settings that hold a list of rules; the header counts them.
fn is_list(setting: &str) -> bool {
    matches!(
        setting,
        "permissions.allow"
            | "permissions.deny"
            | "permissions.ask"
            | "permissions.additionalDirectories"
    )
}

fn permission_key(agent: &Agent) -> String {
    format!("pg-{}", agent.label().to_lowercase().replace(' ', "-"))
}

/// Finding codes about an agent's approval or sandbox settings.
fn is_permission_code(code: FindingCode) -> bool {
    matches!(
        code,
        FindingCode::BypassPermissions
            | FindingCode::SkipPermissionPrompt
            | FindingCode::NoGuardrails
            | FindingCode::BlanketAllow
            | FindingCode::FullAccess
            | FindingCode::NeverAsk
    )
}

/// The Config section a finding is about and, where there is one, the row in it.
fn finding_focus(inv: &Inventory, f: &Finding) -> (Option<&'static str>, Option<String>) {
    match f.code {
        c if is_permission_code(c) => (Some("permissions"), f.agent.as_ref().map(permission_key)),
        FindingCode::TrustedMcp | FindingCode::AllProjectMcp | FindingCode::McpOnlyIn => {
            (Some("mcp"), None)
        }
        FindingCode::HookNetwork
        | FindingCode::HookDestructive
        | FindingCode::HookPipeToShell
        | FindingCode::HookWritesOutside => {
            let target = inv
                .hooks
                .iter()
                .position(|h| h.source == f.source && Some(&h.agent) == f.agent.as_ref())
                .map(|i| format!("h{i}"));
            (Some("hooks"), target)
        }
        FindingCode::RulesDrift => (
            Some("rules"),
            inv.rules
                .iter()
                .position(|r| r.path == f.source)
                .map(|i| format!("r{i}")),
        ),
        FindingCode::SkillOutOfSync
        | FindingCode::SkillsMissing
        | FindingCode::SkillInvalid
        | FindingCode::SkillTooLong => (Some("skills"), Some(f.source.display().to_string())),
        FindingCode::Unreadable => match inv.rules.iter().position(|r| r.path == f.source) {
            Some(i) => (Some("rules"), Some(format!("r{i}"))),
            None => (None, None),
        },
        _ => (None, None),
    }
}

/// `41 allow · 3 ask · defaultMode default`: counts of the rule lists, then the single
/// values, at most four parts.
fn permission_summary(rows: &[&PermissionRow]) -> String {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    let mut scalars: Vec<String> = Vec::new();
    for r in rows {
        if is_list(&r.setting) {
            let name = r.setting.strip_prefix("permissions.").unwrap_or(&r.setting);
            match counts.iter_mut().find(|(n, _)| *n == name) {
                Some((_, c)) => *c += r.values.len(),
                None => counts.push((name, r.values.len())),
            }
        } else if r.values.len() == 1 {
            let text = format!(
                "{} {}",
                r.setting.trim_start_matches("permissions."),
                r.values[0]
            );
            if !scalars.contains(&text) {
                scalars.push(text);
            }
        }
    }
    let mut parts: Vec<String> = counts.iter().map(|(n, c)| format!("{c} {n}")).collect();
    parts.extend(scalars);
    let more = parts.len().saturating_sub(4);
    parts.truncate(4);
    if more > 0 {
        parts.push(format!("{more} more"));
    }
    parts.join(" · ")
}

/// `31 trusted, 5 not`.
fn trust_summary(rows: &[PermissionRow]) -> String {
    if rows.is_empty() {
        return String::new();
    }
    let yes = rows
        .iter()
        .filter(|r| {
            matches!(
                r.values.first().map(String::as_str),
                Some("true" | "trusted")
            )
        })
        .count();
    let no = rows.len() - yes;
    if no == 0 {
        format!("{yes} trusted")
    } else {
        format!("{yes} trusted, {no} not")
    }
}

fn scope_rank(s: Scope) -> u8 {
    match s {
        Scope::User => 0,
        Scope::Project => 1,
        Scope::Local => 2,
    }
}

/// Group the permission rows by agent, then by file.
fn permission_groups(
    inv: &Inventory,
    rows: &[(Scope, PermissionRow)],
    home: Option<&Path>,
) -> Vec<PermissionGroup> {
    let mut agents: Vec<Agent> = Vec::new();
    for p in &inv.permissions {
        if rows.iter().any(|(_, r)| r.agent == p.agent.label()) && !agents.contains(&p.agent) {
            agents.push(p.agent.clone());
        }
    }
    let mut groups: Vec<PermissionGroup> = agents
        .into_iter()
        .map(|agent| {
            let label = agent.label();
            let (trust, mut rest): (Vec<_>, Vec<_>) = rows
                .iter()
                .filter(|(_, r)| r.agent == label)
                .partition(|(_, r)| is_trust(&r.setting));
            let trust: Vec<PermissionRow> = trust.into_iter().map(|(_, r)| r.clone()).collect();
            let summary = permission_summary(&rest.iter().map(|(_, r)| r).collect::<Vec<_>>());
            rest.sort_by(|(a, ra), (b, rb)| {
                scope_rank(*a)
                    .cmp(&scope_rank(*b))
                    .then_with(|| ra.project.cmp(&rb.project))
                    .then_with(|| ra.path.cmp(&rb.path))
            });
            let mut sections: Vec<PermissionSection> = Vec::new();
            for (scope, r) in rest {
                let same = sections
                    .last()
                    .is_some_and(|s| s.path == r.path && s.rows[0].project == r.project);
                if !same {
                    sections.push(PermissionSection {
                        key: format!("{}-s{}", permission_key(&agent), sections.len()),
                        scope: r.scope.clone(),
                        label: scope_label(*scope, r.project.as_deref().map(Path::new), home),
                        file: r.file.clone(),
                        path: r.path.clone(),
                        count: String::new(),
                        rows: Vec::new(),
                    });
                }
                if let Some(s) = sections.last_mut() {
                    s.rows.push(r.clone());
                }
            }
            for s in &mut sections {
                s.count = plural(s.rows.len(), "setting", "settings");
            }
            let warnings: Vec<String> = inv
                .findings
                .iter()
                .filter(|f| {
                    f.severity == Severity::Warn
                        && is_permission_code(f.code)
                        && f.agent.as_ref() == Some(&agent)
                })
                .map(|f| f.message.clone())
                .collect();
            PermissionGroup {
                key: permission_key(&agent),
                agent: label,
                agent_id: agent,
                summary,
                risky: !warnings.is_empty(),
                warnings,
                sections,
                trust_summary: trust_summary(&trust),
                trust,
            }
        })
        .collect();
    groups.sort_by_key(|g| !g.risky);
    groups
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!(
        "{} {}",
        count_label(n as u64),
        if n == 1 { one } else { many }
    )
}

/// `3 MCP servers · 41 skills · 12 rule files · 5 hooks across 9 projects`.
fn summary(mcp: usize, skills: usize, rules: usize, hooks: usize, projects: u32) -> String {
    format!(
        "{} · {} · {} · {} across {}",
        plural(mcp, "MCP server", "MCP servers"),
        plural(skills, "skill", "skills"),
        plural(rules, "rule file", "rule files"),
        plural(hooks, "hook", "hooks"),
        plural(projects as usize, "project", "projects"),
    )
}

fn severity_label(s: Severity) -> &'static str {
    match s {
        Severity::Warn => "warn",
        Severity::Info => "info",
    }
}

fn transport_how(t: &Transport) -> String {
    let label = t.label();
    if label.trim().is_empty() {
        "no command or URL".to_owned()
    } else {
        label
    }
}

fn transport_kind(t: &Transport) -> &'static str {
    match t {
        Transport::Stdio { .. } => "stdio",
        Transport::Http { .. } => "http",
        Transport::Sse { .. } => "sse",
        Transport::Unknown => "unknown",
    }
}

fn transport_kind_label(t: &Transport) -> &'static str {
    match t {
        Transport::Stdio { .. } => "Runs a local command (stdio)",
        Transport::Http { .. } => "Remote server over HTTP",
        Transport::Sse { .. } => "Remote server over SSE",
        Transport::Unknown => "Transport not recognised",
    }
}

/// Whether a server's entries in view are switched on: `on`, `partly`, or `off`, and
/// the words for it.
fn mcp_state(members: &[&McpServer]) -> (&'static str, String) {
    let mut on: Vec<String> = Vec::new();
    let mut off: Vec<String> = Vec::new();
    for m in members {
        let list = if m.enabled { &mut on } else { &mut off };
        let label = m.agent.label();
        if !list.contains(&label) {
            list.push(label);
        }
    }
    // An agent with one entry on and another off counts as on.
    off.retain(|a| !on.contains(a));
    match (on.len(), off.len()) {
        (0, _) => ("off", "Off in every agent that lists it".to_owned()),
        (_, 0) if on.len() == 1 => ("on", format!("On in {}", on[0])),
        (n, 0) => ("on", format!("On in {n} agents")),
        _ => (
            "partly",
            format!("On in {}, off in {}", list_and(&on), list_and(&off)),
        ),
    }
}

/// The entry a copy starts from: a user-level one that is on and has no secret, else
/// one that is on and has no secret, else the first.
fn copy_source<'a>(members: &[&'a McpServer]) -> Option<&'a McpServer> {
    members
        .iter()
        .find(|m| m.scope == Scope::User && m.enabled && !m.has_secrets)
        .or_else(|| members.iter().find(|m| m.enabled && !m.has_secrets))
        .or_else(|| members.first())
        .copied()
}

/// `Codex`, `Codex and Cursor`, `Codex, Cursor and Pi`.
fn list_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// `Codex, Gemini CLI`, or `Codex, Gemini CLI and 3 more` past three names.
fn list_short(items: &[String]) -> String {
    if items.len() <= 3 {
        items.join(", ")
    } else {
        format!("{} and {} more", items[..2].join(", "), items.len() - 2)
    }
}

/// `global · ~/.claude.json · off · secret in file`.
fn member_detail(m: &McpServer, home: Option<&Path>) -> String {
    let mut parts = vec![
        scope_label(m.scope, m.project.as_deref(), home),
        tilde(&m.source, home),
    ];
    if !m.enabled {
        parts.push("off".to_owned());
    }
    if m.has_secrets {
        parts.push("secret in file".to_owned());
    }
    parts.join(" · ")
}

/// `global`, `project · ~/code/app`, or `local · ~/code/app` (a per-project setting
/// that stays on this machine).
fn scope_label(scope: Scope, project: Option<&Path>, home: Option<&Path>) -> String {
    let word = match scope {
        Scope::User => return "global".to_owned(),
        Scope::Project => "project",
        Scope::Local => "local",
    };
    match project {
        Some(p) => format!("{word} · {}", tilde(p, home)),
        None => word.to_owned(),
    }
}

/// How `rule` relates to its drift partner, seen from `rule`.
fn rule_drift(inv: &Inventory, rule: &RuleFile) -> Option<RuleDrift> {
    let (d, here_is_left) = inv.drift.iter().find_map(|d| {
        if d.left == rule.path {
            Some((d, true))
        } else if d.right == rule.path {
            Some((d, false))
        } else {
            None
        }
    })?;
    let other = file_name(if here_is_left { &d.right } else { &d.left });
    let imports_other = rule.imports.iter().any(|i| i.ends_with(other.as_str()));
    let label = match d.state {
        DriftState::Same => format!("Same text as {other}, kept apart"),
        DriftState::Different => format!("Differs from {other}"),
        DriftState::Linked => format!("Linked with {other}"),
        DriftState::Imported if imports_other => format!("Imports {other}"),
        DriftState::Imported => format!("Imported by {other}"),
    };
    Some(RuleDrift {
        state: drift_state(d.state),
        label,
    })
}

/// Agents that have a user-level MCP server but none of this group's in the file a
/// copy writes (an entry only in the second Claude Code state file leaves Claude Code
/// missing, since a copy goes to `~/.claude.json`).
fn missing_agents(inv: &Inventory, members: &[&McpServer]) -> Vec<Agent> {
    let has: BTreeSet<String> = members
        .iter()
        .filter(|m| m.scope == Scope::User && inv.in_written_file(m))
        .map(|m| m.agent.label())
        .collect();
    let mut out: Vec<Agent> = Vec::new();
    for s in inv.mcp.iter().filter(|s| s.scope == Scope::User) {
        if !has.contains(&s.agent.label()) && !out.contains(&s.agent) {
            out.push(s.agent.clone());
        }
    }
    out
}

/// The state of `skill` in `agent`'s user-level skills folder.
fn skill_cell(skill: &Skill, agent: &Agent) -> SkillCell {
    let install = skill
        .installs
        .iter()
        .find(|i| i.scope == Scope::User && &i.agent == agent);
    let state = skill_state(skill, install);
    let who = agent.label();
    let (label, detail) = skill_state_text(state, &who);
    SkillCell {
        agent: who,
        agent_id: agent.clone(),
        state: state.to_owned(),
        label: label.to_owned(),
        detail,
        path: install.map(|i| i.path.display().to_string()),
    }
}

/// How `install` (or its absence) relates `skill` to the shared copy in
/// `~/.agents/skills`: `link`, `shared` (the agent reads that folder itself), `copy`,
/// `stale` (a copy that differs), `own` (only in the agent's folder), `none` (missing,
/// can be linked), or `unsupported` (missing, and there is no shared copy to link).
pub(crate) fn skill_state(skill: &Skill, install: Option<&SkillInstall>) -> &'static str {
    match install {
        Some(i) => match (i.link, i.in_sync) {
            (SkillLink::Link, _) if skill.canonical.as_deref() == Some(i.path.as_path()) => {
                "shared"
            }
            (SkillLink::Link, _) => "link",
            (SkillLink::Copy, Some(false)) => "stale",
            (SkillLink::Copy, _) => "copy",
            (SkillLink::Native, _) => "own",
        },
        None if skill.canonical.is_some() => "none",
        None => "unsupported",
    }
}

/// The word and the sentence for a cell state; `who` is the agent's label.
pub(crate) fn skill_state_text(state: &str, who: &str) -> (&'static str, String) {
    match state {
        "link" => (
            "Linked",
            format!("{who}'s folder holds a link to the shared skill in ~/.agents/skills"),
        ),
        "shared" => (
            "Shared",
            format!("{who} reads ~/.agents/skills itself, so it loads the shared skill with no link"),
        ),
        "copy" => (
            "Copy",
            format!("A separate copy in {who}'s folder; its SKILL.md matches the shared one today, but the two can drift apart"),
        ),
        "stale" => (
            "Differs",
            format!("A separate copy in {who}'s folder whose SKILL.md differs from the shared one"),
        ),
        "own" => (
            "Only here",
            format!("Only in {who}'s folder; it is not in ~/.agents/skills"),
        ),
        "none" => (
            "Missing",
            format!("{who} does not have it; the shared skill can be linked into its folder"),
        ),
        _ => (
            "Not shared",
            format!("It is not in ~/.agents/skills, so there is nothing to link into {who}"),
        ),
    }
}

/// The legend rows, in the order the cells are explained.
fn skill_legend() -> Vec<SkillLegend> {
    [
        "link",
        "shared",
        "copy",
        "stale",
        "own",
        "none",
        "unsupported",
    ]
    .into_iter()
    .map(|state| {
        let (label, detail) = skill_state_text(state, "the agent");
        SkillLegend {
            state: state.to_owned(),
            label: label.to_owned(),
            detail,
        }
    })
    .collect()
}

/// One column per installed agent that loads skills.
fn skill_columns(inv: &Inventory) -> Vec<SkillColumn> {
    inv.skill_hosts
        .iter()
        .map(|h| SkillColumn {
            agent: h.agent.label(),
            agent_id: h.agent.clone(),
            can_link: matches!(
                h.agent,
                Agent::ClaudeCode | Agent::Codex | Agent::Cursor | Agent::Antigravity
            ),
            reads_shared: matches!(
                h.agent,
                Agent::GeminiCli | Agent::OpenCode | Agent::Pi | Agent::QwenCode | Agent::KimiCode
            ),
        })
        .collect()
}

fn drift_state(s: DriftState) -> &'static str {
    match s {
        DriftState::Same => "same",
        DriftState::Linked => "linked",
        DriftState::Imported => "imported",
        DriftState::Different => "different",
    }
}

fn drift_label(left: &str, right: &str, state: DriftState) -> String {
    match state {
        DriftState::Same => format!("{left} and {right} are identical"),
        DriftState::Linked => format!("{left} and {right} are linked"),
        DriftState::Imported => format!("{left} and {right}: one imports the other"),
        DriftState::Different => format!("{left} and {right} differ"),
    }
}

/// Whether the write path accepts this rule file (`write::rules`): only `CLAUDE.md`,
/// `AGENTS.md`, and `GEMINI.md`, as plain files of at most 1 MiB.
fn rule_editable(kind: RuleKind, bytes: u64, is_link: bool) -> bool {
    matches!(
        kind,
        RuleKind::ClaudeMd | RuleKind::AgentsMd | RuleKind::GeminiMd
    ) && !is_link
        && usize::try_from(bytes).is_ok_and(|b| b <= MAX_RULE_BYTES)
}

fn file_name(p: &Path) -> String {
    p.file_name().map_or_else(
        || project_label(Some(p)),
        |n| n.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use yardmaster_agents::config::{SkillHost, SkillInstall};

    use super::*;

    fn perm(
        agent: Agent,
        scope: Scope,
        project: Option<&str>,
        setting: &str,
        values: &[&str],
    ) -> yardmaster_agents::config::Permission {
        yardmaster_agents::config::Permission {
            agent,
            scope,
            project: project.map(PathBuf::from),
            source: PathBuf::from("/h/.claude/settings.json"),
            setting: setting.to_owned(),
            values: values.iter().map(|v| (*v).to_owned()).collect(),
        }
    }

    #[test]
    #[allow(clippy::field_reassign_with_default)] // the inventory has many fields; the test sets two
    fn permissions_group_by_agent_and_scope() {
        let mut inv = Inventory::default();
        inv.permissions = vec![
            perm(
                Agent::ClaudeCode,
                Scope::Local,
                Some("/h/a"),
                "permissions.allow",
                &["Bash(ls)", "Bash(cat)"],
            ),
            perm(
                Agent::ClaudeCode,
                Scope::User,
                None,
                "permissions.allow",
                &["Read"],
            ),
            perm(
                Agent::ClaudeCode,
                Scope::User,
                None,
                "permissions.defaultMode",
                &["default"],
            ),
            perm(
                Agent::ClaudeCode,
                Scope::Local,
                Some("/h/a"),
                "hasTrustDialogAccepted",
                &["true"],
            ),
            perm(
                Agent::Codex,
                Scope::User,
                None,
                "sandbox_mode",
                &["danger-full-access"],
            ),
        ];
        inv.findings = vec![Finding {
            severity: Severity::Warn,
            code: FindingCode::FullAccess,
            agent: Some(Agent::Codex),
            scope: Scope::User,
            project: None,
            source: PathBuf::from("/h/.codex/config.toml"),
            message: "Codex runs without a sandbox".to_owned(),
        }];
        let p = payload(&inv, &ConfigRequest::default(), Some(Path::new("/h")));
        assert_eq!(p.permissions[0].agent, "Codex", "risky agents come first");
        assert!(p.permissions[0].risky);
        let claude = &p.permissions[1];
        assert_eq!(claude.summary, "3 allow · defaultMode default");
        assert_eq!(claude.sections.len(), 2);
        assert_eq!(claude.sections[0].label, "global");
        assert_eq!(claude.sections[1].label, "local · ~/a");
        assert_eq!(claude.trust_summary, "1 trusted");
        assert_eq!(p.findings[0].section.as_deref(), Some("permissions"));
        assert_eq!(
            p.findings[0].target.as_deref(),
            Some(p.permissions[0].key.as_str())
        );
    }

    #[test]
    fn summary_pluralises() {
        assert_eq!(
            summary(3, 41, 12, 5, 9),
            "3 MCP servers · 41 skills · 12 rule files · 5 hooks across 9 projects"
        );
        assert_eq!(
            summary(1, 1, 1, 1, 1),
            "1 MCP server · 1 skill · 1 rule file · 1 hook across 1 project"
        );
    }

    #[test]
    fn an_entry_only_in_the_second_claude_file_leaves_claude_code_missing() {
        let transport = Transport::Http {
            url: "https://mcp.figma.com/mcp".into(),
        };
        let server = |agent: Agent, source: &str| McpServer {
            agent,
            name: "figma".into(),
            scope: Scope::User,
            project: None,
            source: PathBuf::from(source),
            identity: transport.identity(),
            transport: transport.clone(),
            enabled: true,
            env_keys: Vec::new(),
            has_secrets: false,
        };
        let inv = Inventory {
            mcp: vec![
                server(Agent::ClaudeCode, "/h/.claude/.claude.json"),
                server(Agent::Codex, "/h/.codex/config.toml"),
            ],
            claude_json_extra: Some(PathBuf::from("/h/.claude/.claude.json")),
            ..Inventory::default()
        };
        let p = payload(&inv, &ConfigRequest { agent: None }, Some(Path::new("/h")));
        let row = &p.mcp[0];
        assert_eq!(row.agents[0].agent, "Claude Code (~/.claude/.claude.json)");
        assert_eq!(row.agents[1].agent, "Codex");
        assert_eq!(row.missing, vec!["Claude Code"]);
    }

    #[test]
    fn skill_states() {
        let install = |link, in_sync, path: &str| SkillInstall {
            agent: Agent::Codex,
            scope: Scope::User,
            project: None,
            path: PathBuf::from(path),
            link,
            in_sync,
        };
        let skill = |canonical: bool| Skill {
            name: "x".into(),
            description: None,
            canonical: canonical.then(|| PathBuf::from("/h/.agents/skills/x")),
            installs: Vec::new(),
            problems: Vec::new(),
        };
        let shared = skill(true);
        let linked = install(SkillLink::Link, Some(true), "/h/.codex/skills/x");
        assert_eq!(skill_state(&shared, Some(&linked)), "link");
        let reads = install(SkillLink::Link, Some(true), "/h/.agents/skills/x");
        assert_eq!(skill_state(&shared, Some(&reads)), "shared");
        let same = install(SkillLink::Copy, Some(true), "/h/.codex/skills/x");
        assert_eq!(skill_state(&shared, Some(&same)), "copy");
        let differs = install(SkillLink::Copy, Some(false), "/h/.codex/skills/x");
        assert_eq!(skill_state(&shared, Some(&differs)), "stale");
        let own = install(SkillLink::Native, None, "/h/.codex/skills/x");
        assert_eq!(skill_state(&skill(false), Some(&own)), "own");
        assert_eq!(skill_state(&shared, None), "none");
        assert_eq!(skill_state(&skill(false), None), "unsupported");
    }

    #[test]
    fn every_state_has_a_word_and_a_sentence_naming_the_agent() {
        let legend = skill_legend();
        assert_eq!(legend.len(), 7);
        let labels: Vec<&str> = legend.iter().map(|l| l.label.as_str()).collect();
        assert_eq!(
            labels,
            vec![
                "Linked",
                "Shared",
                "Copy",
                "Differs",
                "Only here",
                "Missing",
                "Not shared"
            ]
        );
        for state in [
            "link",
            "shared",
            "copy",
            "stale",
            "own",
            "none",
            "unsupported",
        ] {
            assert!(
                skill_state_text(state, "Codex").1.contains("Codex"),
                "{state}"
            );
        }
    }

    #[test]
    fn cells_follow_hosts_and_filter_applies() {
        let skill = Skill {
            name: "x".into(),
            description: None,
            canonical: Some(PathBuf::from("/h/.agents/skills/x")),
            installs: vec![SkillInstall {
                agent: Agent::Codex,
                scope: Scope::User,
                project: None,
                path: PathBuf::from("/h/.codex/skills/x"),
                link: SkillLink::Copy,
                in_sync: Some(false),
            }],
            problems: Vec::new(),
        };
        let inv = Inventory {
            skills: vec![skill],
            skill_hosts: vec![
                SkillHost {
                    agent: Agent::ClaudeCode,
                    path: PathBuf::from("/h/.claude/skills"),
                },
                SkillHost {
                    agent: Agent::Codex,
                    path: PathBuf::from("/h/.codex/skills"),
                },
            ],
            ..Inventory::default()
        };
        let p = payload(
            &inv,
            &ConfigRequest {
                agent: Some(Agent::Codex),
            },
            Some(Path::new("/h")),
        );
        assert_eq!(p.skill_hosts, vec!["Claude Code", "Codex"]);
        assert_eq!(p.skills[0].cells[0].state, "none");
        assert_eq!(p.skills[0].cells[1].state, "stale");
        assert_eq!(p.skills[0].cells[0].agent_id, Agent::ClaudeCode);
        assert_eq!(p.skills[0].cells[1].agent_id, Agent::Codex);
        assert_eq!(p.warnings, 0);
    }

    #[test]
    fn skill_problems_follow_the_agent_choice() {
        use yardmaster_agents::config::{SkillProblem, SkillProblemCode};
        let problem = |path: &str, code| SkillProblem {
            path: PathBuf::from(path),
            code,
            detail: "the front matter has no name".into(),
        };
        let skill = Skill {
            name: "x".into(),
            description: None,
            canonical: Some(PathBuf::from("/h/.agents/skills/x")),
            installs: vec![SkillInstall {
                agent: Agent::Codex,
                scope: Scope::User,
                project: None,
                path: PathBuf::from("/h/.codex/skills/x"),
                link: SkillLink::Copy,
                in_sync: Some(true),
            }],
            problems: vec![
                problem("/h/.agents/skills/x/SKILL.md", SkillProblemCode::NoName),
                problem("/h/.codex/skills/x/SKILL.md", SkillProblemCode::NoName),
                problem("/h/.codex/skills/x/SKILL.md", SkillProblemCode::LongBody),
            ],
        };
        let inv = Inventory {
            skills: vec![skill],
            ..Inventory::default()
        };
        let home = Some(Path::new("/h"));
        let all = payload(&inv, &ConfigRequest::default(), home);
        let rows = &all.skills[0].problems;
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].code, "no_name");
        assert_eq!(rows[0].file, "~/.agents/skills/x/SKILL.md");
        assert_eq!(rows[0].path, "/h/.agents/skills/x/SKILL.md");
        assert_eq!(rows[2].code, "long_body");

        let claude = payload(
            &inv,
            &ConfigRequest {
                agent: Some(Agent::ClaudeCode),
            },
            home,
        );
        assert_eq!(
            claude.skills[0].problems.len(),
            1,
            "only the canonical copy"
        );
        let codex = payload(
            &inv,
            &ConfigRequest {
                agent: Some(Agent::Codex),
            },
            home,
        );
        assert_eq!(codex.skills[0].problems.len(), 3);
    }

    #[test]
    fn only_plain_claude_agents_and_gemini_files_are_editable() {
        assert!(rule_editable(RuleKind::ClaudeMd, 2_000, false));
        assert!(rule_editable(RuleKind::AgentsMd, 0, false));
        assert!(rule_editable(RuleKind::GeminiMd, 1024 * 1024, false));
        assert!(!rule_editable(RuleKind::GeminiMd, 1024 * 1024 + 1, false));
        assert!(!rule_editable(RuleKind::ClaudeMd, 10, true), "a link");
        assert!(!rule_editable(RuleKind::CursorRule, 10, false));
        assert!(!rule_editable(RuleKind::ClaudeLocalMd, 10, false));
    }

    #[test]
    fn drift_labels_name_both_files() {
        assert_eq!(
            drift_label("CLAUDE.md", "AGENTS.md", DriftState::Different),
            "CLAUDE.md and AGENTS.md differ"
        );
    }

    fn figma(agent: Agent, enabled: bool, secret: bool) -> McpServer {
        let transport = Transport::Http {
            url: "https://mcp.figma.com/mcp".into(),
        };
        McpServer {
            agent,
            name: "figma".into(),
            scope: Scope::User,
            project: None,
            source: PathBuf::from("/h/.claude.json"),
            identity: transport.identity(),
            transport,
            enabled,
            env_keys: Vec::new(),
            has_secrets: secret,
        }
    }

    #[test]
    fn mcp_state_says_where_a_server_is_on() {
        let on = figma(Agent::ClaudeCode, true, false);
        let off = figma(Agent::Codex, false, false);
        let codex_on = figma(Agent::Codex, true, false);
        assert_eq!(mcp_state(&[&on]), ("on", "On in Claude Code".to_owned()));
        assert_eq!(
            mcp_state(&[&on, &codex_on]),
            ("on", "On in 2 agents".to_owned())
        );
        assert_eq!(
            mcp_state(&[&on, &off]),
            ("partly", "On in Claude Code, off in Codex".to_owned())
        );
        assert_eq!(
            mcp_state(&[&off]),
            ("off", "Off in every agent that lists it".to_owned())
        );
        assert_eq!(
            mcp_state(&[&codex_on, &off]).0,
            "on",
            "one entry on is enough"
        );
    }

    #[test]
    fn copies_start_from_an_entry_that_is_on_and_has_no_secret() {
        let secret = figma(Agent::ClaudeCode, true, true);
        let off = figma(Agent::Cursor, false, false);
        let good = figma(Agent::Codex, true, false);
        let from = copy_source(&[&secret, &off, &good]).map(|m| m.agent.clone());
        assert_eq!(from, Some(Agent::Codex));
        assert_eq!(
            copy_source(&[&secret]).map(|m| m.agent.clone()),
            Some(Agent::ClaudeCode)
        );
        assert!(copy_source(&[]).is_none());
    }

    #[test]
    fn name_lists() {
        let names = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(list_and(&names(&["Codex"])), "Codex");
        assert_eq!(list_and(&names(&["Codex", "Pi"])), "Codex and Pi");
        assert_eq!(list_and(&names(&["A", "B", "C"])), "A, B and C");
        assert_eq!(list_short(&names(&["A", "B", "C"])), "A, B, C");
        assert_eq!(list_short(&names(&["A", "B", "C", "D"])), "A, B and 2 more");
    }

    #[test]
    fn mcp_rows_offer_a_copy_to_the_agents_that_miss_it() {
        let elsewhere = |agent, name: &str, source: &str| {
            let transport = Transport::Http {
                url: format!("https://{name}.example/mcp"),
            };
            McpServer {
                name: name.into(),
                source: PathBuf::from(source),
                identity: transport.identity(),
                transport,
                ..figma(agent, true, false)
            }
        };
        let inv = Inventory {
            mcp: vec![
                figma(Agent::ClaudeCode, true, false),
                elsewhere(Agent::Codex, "other", "/h/.codex/config.toml"),
                elsewhere(Agent::GeminiCli, "x", "/h/.gemini/settings.json"),
            ],
            ..Inventory::default()
        };
        let p = payload(&inv, &ConfigRequest::default(), Some(Path::new("/h")));
        let row = p.mcp.iter().find(|r| r.name == "figma").expect("figma row");
        assert_eq!(row.state, "on");
        assert_eq!(row.copy_from, Some(Agent::ClaudeCode));
        assert_eq!(row.missing_ids, vec![Agent::Codex, Agent::GeminiCli]);
        assert_eq!(row.copy_label.as_deref(), Some("Add to Codex, Gemini CLI…"));
        assert!(row
            .copy_note
            .as_deref()
            .is_some_and(|n| n.contains("to Codex and Gemini CLI")));
        assert_eq!(row.agents[0].detail, "global · ~/.claude.json");
    }

    #[test]
    fn scope_labels() {
        let home = Some(Path::new("/h"));
        assert_eq!(scope_label(Scope::User, None, home), "global");
        assert_eq!(
            scope_label(Scope::Project, Some(Path::new("/h/code/app")), home),
            "project · ~/code/app"
        );
        assert_eq!(
            scope_label(Scope::Local, Some(Path::new("/h/code/app")), home),
            "local · ~/code/app"
        );
        assert_eq!(scope_label(Scope::Project, None, home), "project");
    }

    fn rule(path: &str, imports: &[&str]) -> RuleFile {
        RuleFile {
            kind: RuleKind::ClaudeMd,
            readers: vec![Agent::ClaudeCode],
            scope: Scope::Project,
            project: Some(PathBuf::from("/h/app")),
            path: PathBuf::from(path),
            bytes: 10,
            lines: 1,
            modified_ms: None,
            imports: imports.iter().map(|s| (*s).to_owned()).collect(),
            link_to: None,
            tokens: 3,
            reach: yardmaster_agents::config::RuleReach {
                every_project: false,
                projects: Vec::new(),
            },
        }
    }

    #[test]
    fn rule_drift_is_seen_from_each_side() {
        use yardmaster_agents::config::Drift;
        let claude = rule("/h/app/CLAUDE.md", &["@AGENTS.md"]);
        let agents = rule("/h/app/AGENTS.md", &[]);
        let lone = rule("/h/other/CLAUDE.md", &[]);
        let inv = |state| Inventory {
            drift: vec![Drift {
                project: Some(PathBuf::from("/h/app")),
                left: PathBuf::from("/h/app/CLAUDE.md"),
                right: PathBuf::from("/h/app/AGENTS.md"),
                state,
            }],
            ..Inventory::default()
        };
        let label = |inv: &Inventory, r: &RuleFile| rule_drift(inv, r).map(|d| d.label);
        let imported = inv(DriftState::Imported);
        assert_eq!(
            label(&imported, &claude).as_deref(),
            Some("Imports AGENTS.md")
        );
        assert_eq!(
            label(&imported, &agents).as_deref(),
            Some("Imported by CLAUDE.md")
        );
        assert_eq!(label(&imported, &lone), None);
        let differs = inv(DriftState::Different);
        let d = rule_drift(&differs, &agents).expect("drift");
        assert_eq!(
            (d.state, d.label.as_str()),
            ("different", "Differs from CLAUDE.md")
        );
        assert_eq!(
            label(&inv(DriftState::Same), &claude).as_deref(),
            Some("Same text as AGENTS.md, kept apart")
        );
    }

    #[test]
    fn budget_components_put_the_largest_first_and_cut_long_lists() {
        use yardmaster_agents::config::{BudgetRule, BudgetSkill, BudgetSource};
        let skill_entries: Vec<BudgetSkill> = (0..15u64)
            .map(|i| BudgetSkill {
                name: format!("s{i}"),
                tokens: 100 - i,
            })
            .collect();
        let a = AgentBudget {
            agent: Agent::ClaudeCode,
            rules: vec![
                BudgetRule {
                    path: PathBuf::from("/h/.claude/CLAUDE.md"),
                    kind: RuleKind::ClaudeMd,
                    source: BudgetSource::Global,
                    tokens: 40,
                },
                BudgetRule {
                    path: PathBuf::from("/h/app/CLAUDE.md"),
                    kind: RuleKind::ClaudeMd,
                    source: BudgetSource::Project,
                    tokens: 400,
                },
            ],
            rule_tokens: 440,
            skills: 15,
            skills_tokens: 1_395,
            skill_entries,
            mcp_servers: 2,
            servers: vec!["figma".into(), "p".into()],
            total_tokens: 1_835,
        };
        let parts = budget_components(&a, Some(Path::new("/h")));
        assert_eq!(parts[0].key, "skills");
        assert_eq!(parts[0].note, "15 skills");
        assert_eq!(parts[0].items.len(), BUDGET_ITEMS);
        assert_eq!(parts[0].items[0].label, "s0");
        // 3 left over: 88 + 87 + 86.
        assert_eq!(parts[0].more.as_deref(), Some("and 3 more, ~261"));
        assert_eq!(parts[1].key, "rules");
        assert_eq!(parts[1].note, "2 files");
        assert_eq!(parts[1].items[0].label, "~/app/CLAUDE.md");
        assert_eq!(parts[1].items[0].detail, "project");
        assert!(parts[1].more.is_none());
    }

    #[test]
    fn mcp_use_is_summed_over_a_server_s_entries() {
        let inv = Inventory {
            mcp: vec![
                figma(Agent::ClaudeCode, true, false),
                McpServer {
                    source: PathBuf::from("/h/.codex/config.toml"),
                    ..figma(Agent::Codex, true, false)
                },
                McpServer {
                    source: PathBuf::from("/h/.claude/.claude.json"),
                    ..figma(Agent::ClaudeCode, true, false)
                },
            ],
            ..Inventory::default()
        };
        let count = |agent, count, last| UsageCount {
            agent,
            name: "figma".into(),
            count,
            last_used_ms: last,
        };
        let usage = ConfigUsage {
            days: 30,
            sessions: 2,
            bytes: 10,
            unreadable: 0,
            mcp: vec![
                count(Agent::ClaudeCode, 12, Some(1_000)),
                count(Agent::Codex, 2, Some(5_000)),
            ],
            skills: Vec::new(),
        };
        let p = usage_payload(&inv, &usage, 1);
        assert_eq!(p.mcp_groups.len(), 1);
        assert_eq!(p.mcp_groups[0].count, 14, "Claude Code counted once");
        assert_eq!(p.mcp_groups[0].label, "Used 14 times in 30 days");
        assert_eq!(group_use_label(1, 30), "Used once in 30 days");
        assert_eq!(group_use_label(0, 30), "Not used in 30 days");
    }
}
