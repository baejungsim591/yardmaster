//! The Config view: what each agent loads (MCP servers, skills, rules, hooks,
//! permissions), read from `yardmaster_agents::config`.
//!
//! The inventory is read-only and never carries secret values; every label the view
//! shows (tilde paths, state words, the summary line) is made here.

use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};
use yardmaster_agents::config::{
    tokens_label, AgentBudget, ConfigUsage, DriftState, Inventory, McpServer, RuleFile, RuleKind,
    Scope, Severity, Skill, SkillInstall, SkillLink, Transport, UsageCount, USAGE_DAYS,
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
    /// Permission settings.
    pub permissions: Vec<PermissionRow>,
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
    /// Estimated tokens (rules and skills index; MCP not counted).
    pub total_tokens: u64,
    /// `~4.2k tokens + 3 MCP servers, not counted`.
    pub label: String,
    /// `rules ~2.1k, skills ~1.4k`.
    pub parts: String,
    /// The rule files that apply, outermost first.
    pub rules: Vec<BudgetRuleRow>,
    /// Skills in the index.
    pub skills: u32,
    /// Enabled MCP servers (their tool schemas are not on disk, so not counted).
    pub mcp_servers: u32,
}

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
    /// One row per skill.
    pub skills: Vec<UsageRow>,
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
    /// Every agent that has it.
    pub agents: Vec<McpMember>,
    /// Agents with user-level MCP servers that lack this one.
    pub missing: Vec<String>,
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
    /// `PreToolUse`, …
    pub event: String,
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
    /// The project, tilde-shortened.
    pub project: Option<String>,
    /// Tilde path of the file.
    pub file: String,
    /// Absolute path.
    pub path: String,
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
        .map(|(i, f)| FindingRow {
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
            let mut groups: Vec<(&AgentBudget, Vec<String>)> = Vec::new();
            for a in b
                .agents
                .iter()
                .filter(|a| wanted.is_none_or(|w| w == &a.agent))
            {
                let same = |g: &AgentBudget| {
                    g.skills == a.skills
                        && g.skills_tokens == a.skills_tokens
                        && g.mcp_servers == a.mcp_servers
                        && g.rules.len() == a.rules.len()
                        && g.rules
                            .iter()
                            .zip(&a.rules)
                            .all(|(x, y)| x.path == y.path && x.tokens == y.tokens)
                };
                match groups.iter_mut().find(|(g, _)| same(g)) {
                    Some((_, agents)) => agents.push(a.agent.label()),
                    None => groups.push((a, vec![a.agent.label()])),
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
                    .map(|(a, agents)| BudgetGroup {
                        agents,
                        total_tokens: a.total_tokens,
                        label: a.label(),
                        parts: a.parts_label(),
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

/// The usage payload: counts as the scanner reported them, labels made here.
/// `seconds` is how long the count took.
#[must_use]
pub fn usage_payload(usage: &ConfigUsage, seconds: u64) -> UsagePayload {
    let row = |u: &UsageCount| UsageRow {
        agent: u.agent.label(),
        name: u.name.clone(),
        count: u.count,
        label: u.label(USAGE_DAYS),
        last_used: u
            .last_used_ms
            .map(|ms| local_format(ms, "%-d %b %Y"))
            .filter(|s| !s.is_empty())
            .map_or_else(String::new, |d| format!("Last {d}")),
    };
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
        skills: usage.skills.iter().map(row).collect(),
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
            let missing = if members.iter().any(|m| m.scope == Scope::User) {
                missing_agents(inv, &members)
                    .into_iter()
                    .filter(|a| keep(a))
                    .map(|a| a.label())
                    .collect()
            } else {
                Vec::new()
            };
            Some(McpRow {
                key: format!("m{i}"),
                name: g.name.clone(),
                identity: g.key.clone(),
                how: transport_how(&first.transport),
                kind: transport_kind(&first.transport).to_owned(),
                agents: members
                    .iter()
                    .filter(|m| keep(&m.agent))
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
) -> (Vec<HookRow>, Vec<PermissionRow>, Vec<FileRow>) {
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
            event: h.event.clone(),
            matcher: h.matcher.clone(),
            kind: h.kind.clone(),
            command: h.command.clone(),
            timeout: h.timeout_s.map(|s| format!("{s} s")),
            scope: h.scope.label().to_owned(),
            project: proj(&h.project),
            file: file(&h.source),
            path: path(&h.source),
        })
        .collect();

    let permissions: Vec<PermissionRow> = inv
        .permissions
        .iter()
        .enumerate()
        .filter(|(_, p)| keep(&p.agent))
        .map(|(i, p)| PermissionRow {
            key: format!("p{i}"),
            agent: p.agent.label(),
            setting: p.setting.clone(),
            values: p.values.clone(),
            scope: p.scope.label().to_owned(),
            project: proj(&p.project),
            file: file(&p.source),
            path: path(&p.source),
        })
        .collect();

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
                Agent::ClaudeCode | Agent::Codex | Agent::Cursor | Agent::GeminiCli
            ),
            reads_shared: matches!(
                h.agent,
                Agent::OpenCode | Agent::Pi | Agent::QwenCode | Agent::KimiCode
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
}
