//! Token estimates for rule files and the context budget of a project: what every
//! session in it starts with, before the user types anything.
//!
//! Everything here is an estimate, and says so. No tokenizer is bundled: a count is
//! the number of characters divided by four, rounded up, which is close for English
//! prose and Markdown and low for code, symbols, and CJK text. What is counted:
//!
//! - rule files an agent loads at start (user level, the project's own, and those of
//!   a parent folder that is itself a known project, the way agents walk up the
//!   tree), whole, as written. `@` imports, conditional rules (`.claude/rules` with
//!   `paths`, Cursor rules that are not always on), and nested files an agent loads
//!   only when it reads a file below them are not modelled, so the figure is an
//!   upper bound for rules and a lower bound for imports;
//! - the skills index: the name and description of every skill the agent sees in that
//!   project. The skill bodies load only when a skill is used and are not counted.
//!
//! MCP tool schemas live in the server, not on disk, so they are not counted; the
//! budget reports how many servers are on instead.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::Serialize;
use yardmaster_core::Agent;

use super::{Inventory, RuleFile, RuleKind, Scope};

/// Characters per token in the estimate.
const CHARS_PER_TOKEN: u64 = 4;
/// Characters a skills-index entry adds around the name and description (a list
/// marker, a colon, a newline).
const INDEX_ENTRY_OVERHEAD: u64 = 4;

/// Estimated tokens in `chars` characters: one per four, rounded up.
#[must_use]
pub fn estimate_tokens(chars: u64) -> u64 {
    chars.div_ceil(CHARS_PER_TOKEN)
}

/// `~850 tokens`, `~2.1k tokens`, `~12k tokens`: the estimate as the clients show it,
/// always with the tilde that marks it as an estimate.
#[must_use]
pub fn tokens_label(tokens: u64) -> String {
    format!("~{} tokens", tokens_short(tokens))
}

/// `850`, `2.1k`, `12k`: the number alone, for tables that carry the unit elsewhere.
#[must_use]
pub fn tokens_short(tokens: u64) -> String {
    if tokens < 1000 {
        return tokens.to_string();
    }
    // Tenths of a thousand, rounded.
    let tenths = (tokens + 50) / 100;
    if tenths >= 100 || tenths % 10 == 0 {
        format!("{}k", tenths / 10)
    } else {
        format!("{}.{}k", tenths / 10, tenths % 10)
    }
}

/// Which sessions load a rule file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RuleReach {
    /// Every session of its readers, in every project (a user-level file).
    pub every_project: bool,
    /// The projects whose sessions load it: the project that holds the file and the
    /// known projects below it (a session started in a subfolder still walks up).
    pub projects: Vec<PathBuf>,
}

/// The reach of a rule file of `scope` held by `project`, among the known `projects`.
pub(super) fn reach_of(scope: Scope, project: Option<&Path>, projects: &[PathBuf]) -> RuleReach {
    match (scope, project) {
        (Scope::User, _) | (_, None) => RuleReach {
            every_project: true,
            projects: Vec::new(),
        },
        (_, Some(holder)) => RuleReach {
            every_project: false,
            projects: projects
                .iter()
                .filter(|p| p.starts_with(holder))
                .cloned()
                .collect(),
        },
    }
}

/// Where a rule in a budget comes from, relative to the project it is counted for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetSource {
    /// A user-level file: every project has it.
    Global,
    /// A file of a parent folder that is a known project.
    Parent,
    /// The project's own file.
    Project,
}

impl BudgetSource {
    /// `global`, `project`, `parent`.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Project => "project",
            Self::Parent => "parent folder",
        }
    }
}

/// One rule file in a budget.
#[derive(Debug, Clone, Serialize)]
pub struct BudgetRule {
    /// The file.
    pub path: PathBuf,
    /// Its kind.
    pub kind: RuleKind,
    /// Where it comes from.
    pub source: BudgetSource,
    /// Its estimated tokens.
    pub tokens: u64,
}

/// What one agent starts every session in a project with.
#[derive(Debug, Clone, Serialize)]
pub struct AgentBudget {
    /// The agent.
    pub agent: Agent,
    /// The rule files it loads, global first.
    pub rules: Vec<BudgetRule>,
    /// Estimated tokens in those rule files.
    pub rule_tokens: u64,
    /// Skills it sees.
    pub skills: u32,
    /// Estimated tokens in their index entries (name and description).
    pub skills_tokens: u64,
    /// Each skill's index entry, largest first (ties by name).
    pub skill_entries: Vec<BudgetSkill>,
    /// Enabled MCP servers it starts with; their tool schemas are not counted.
    pub mcp_servers: u32,
    /// Their names, sorted.
    pub servers: Vec<String>,
    /// `rule_tokens + skills_tokens`: the estimate, without MCP.
    pub total_tokens: u64,
}

/// One skill's entry in the index an agent loads at start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BudgetSkill {
    /// The skill's name.
    pub name: String,
    /// Estimated tokens in its name and description.
    pub tokens: u64,
}

impl AgentBudget {
    /// `~4.2k tokens + 3 MCP servers, not counted`, or `~4.2k tokens` without servers.
    #[must_use]
    pub fn label(&self) -> String {
        let total = tokens_label(self.total_tokens);
        match self.mcp_servers {
            0 => total,
            1 => format!("{total} + 1 MCP server, not counted"),
            n => format!("{total} + {n} MCP servers, not counted"),
        }
    }

    /// `rules ~2.1k, skills ~1.4k` (the parts that are not zero).
    #[must_use]
    pub fn parts_label(&self) -> String {
        let mut parts = Vec::new();
        if self.rule_tokens > 0 {
            parts.push(format!("rules ~{}", tokens_short(self.rule_tokens)));
        }
        if self.skills > 0 {
            parts.push(format!("skills ~{}", tokens_short(self.skills_tokens)));
        }
        parts.join(", ")
    }
}

/// What every session in one project starts with, per agent.
#[derive(Debug, Clone, Serialize)]
pub struct ProjectBudget {
    /// The project folder.
    pub project: PathBuf,
    /// One entry per agent that loads anything there.
    pub agents: Vec<AgentBudget>,
}

/// The estimated context budget of every known project (a project with nothing loaded
/// for any agent is left out).
#[must_use]
pub fn budgets(inv: &Inventory) -> Vec<ProjectBudget> {
    inv.projects
        .iter()
        .filter_map(|project| {
            let agents = agents_for(inv, project);
            (!agents.is_empty()).then(|| ProjectBudget {
                project: project.clone(),
                agents,
            })
        })
        .collect()
}

fn agents_for(inv: &Inventory, project: &Path) -> Vec<AgentBudget> {
    let mut agents: Vec<Agent> = Vec::new();
    let mut note = |agent: &Agent| {
        if !agents.contains(agent) {
            agents.push(agent.clone());
        }
    };
    inv.rules
        .iter()
        .flat_map(|r| r.readers.iter())
        .for_each(&mut note);
    inv.skills
        .iter()
        .flat_map(|s| s.installs.iter().map(|i| &i.agent))
        .for_each(&mut note);
    inv.mcp.iter().map(|m| &m.agent).for_each(&mut note);
    agents.sort_by_key(Agent::label);
    agents
        .iter()
        .map(|a| budget_for(inv, project, a))
        .filter(|b| !b.rules.is_empty() || b.skills > 0 || b.mcp_servers > 0)
        .collect()
}

/// The budget of `agent` in `project`.
#[must_use]
pub fn budget_for(inv: &Inventory, project: &Path, agent: &Agent) -> AgentBudget {
    // A scope-limited item applies when it belongs to the project or a parent folder.
    let applies = |scope: Scope, holder: Option<&Path>| {
        scope == Scope::User || holder.is_some_and(|h| project.starts_with(h))
    };

    let mut rules: Vec<BudgetRule> = inv
        .rules
        .iter()
        .filter(|r| r.readers.contains(agent) && applies(r.scope, r.project.as_deref()))
        .map(|r| BudgetRule {
            path: r.path.clone(),
            kind: r.kind,
            source: source_of(r, project),
            tokens: r.tokens,
        })
        .collect();
    if *agent == Agent::Pi {
        pi_prefers_agents_md(inv, project, &mut rules);
    }
    rules.sort_by(|a, b| (a.source, &a.path).cmp(&(b.source, &b.path)));
    let rule_tokens = rules.iter().map(|r| r.tokens).sum::<u64>();

    let mut skills = 0u32;
    let mut skills_chars = 0u64;
    let mut skill_entries: Vec<BudgetSkill> = Vec::new();
    for skill in &inv.skills {
        let sees = skill
            .installs
            .iter()
            .any(|i| i.agent == *agent && applies(i.scope, i.project.as_deref()));
        if sees {
            skills += 1;
            let chars = skill.name.chars().count() as u64
                + skill
                    .description
                    .as_deref()
                    .map_or(0, |d| d.chars().count() as u64)
                + INDEX_ENTRY_OVERHEAD;
            skills_chars += chars;
            skill_entries.push(BudgetSkill {
                name: skill.name.clone(),
                tokens: estimate_tokens(chars),
            });
        }
    }
    let skills_tokens = estimate_tokens(skills_chars);
    skill_entries.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.name.cmp(&b.name)));

    let servers: BTreeSet<&str> = inv
        .mcp
        .iter()
        .filter(|m| m.agent == *agent && m.enabled && applies(m.scope, m.project.as_deref()))
        .map(|m| m.name.as_str())
        .collect();

    AgentBudget {
        agent: agent.clone(),
        rules,
        rule_tokens,
        skills,
        skills_tokens,
        skill_entries,
        mcp_servers: u32::try_from(servers.len()).unwrap_or(u32::MAX),
        servers: servers.iter().map(|s| (*s).to_owned()).collect(),
        total_tokens: rule_tokens + skills_tokens,
    }
}

fn source_of(rule: &RuleFile, project: &Path) -> BudgetSource {
    match (rule.scope, rule.project.as_deref()) {
        (Scope::User, _) => BudgetSource::Global,
        (_, Some(holder)) if holder == project => BudgetSource::Project,
        _ => BudgetSource::Parent,
    }
}

/// Pi reads a folder's `AGENTS.md` and falls back to `CLAUDE.md` only without one: drop
/// the `CLAUDE.md` of a folder that has both.
fn pi_prefers_agents_md(inv: &Inventory, project: &Path, rules: &mut Vec<BudgetRule>) {
    let holders_with_agents: BTreeSet<&Path> = inv
        .rules
        .iter()
        .filter(|r| r.kind == RuleKind::AgentsMd && r.readers.contains(&Agent::Pi))
        .filter_map(|r| r.project.as_deref())
        .filter(|h| project.starts_with(h))
        .collect();
    rules.retain(|rule| {
        rule.kind != RuleKind::ClaudeMd
            || !inv.rules.iter().any(|r| {
                r.path == rule.path
                    && r.project
                        .as_deref()
                        .is_some_and(|h| holders_with_agents.contains(h))
            })
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{
        Skill, SkillInstall, SkillLink, {McpServer, Transport},
    };

    #[test]
    fn estimates_are_a_quarter_of_the_characters_rounded_up() {
        assert_eq!(estimate_tokens(0), 0);
        assert_eq!(estimate_tokens(1), 1);
        assert_eq!(estimate_tokens(4), 1);
        assert_eq!(estimate_tokens(5), 2);
        assert_eq!(estimate_tokens(8400), 2100);
    }

    #[test]
    fn labels_say_they_are_estimates() {
        assert_eq!(tokens_label(0), "~0 tokens");
        assert_eq!(tokens_label(850), "~850 tokens");
        assert_eq!(tokens_label(999), "~999 tokens");
        assert_eq!(tokens_label(1000), "~1k tokens");
        assert_eq!(tokens_label(2100), "~2.1k tokens");
        assert_eq!(tokens_label(2149), "~2.1k tokens");
        assert_eq!(tokens_label(12_340), "~12k tokens");
        assert_eq!(tokens_short(9990), "10k");
    }

    fn rule(kind: RuleKind, scope: Scope, project: Option<&str>, tokens: u64) -> RuleFile {
        let name = kind.label();
        let holder = project.map(PathBuf::from);
        RuleFile {
            kind,
            readers: kind.readers(),
            scope,
            project: holder.clone(),
            path: holder
                .clone()
                .unwrap_or_else(|| PathBuf::from("/home/u"))
                .join(name),
            bytes: tokens * 4,
            lines: 1,
            modified_ms: None,
            imports: vec![],
            link_to: None,
            tokens,
            reach: reach_of(scope, holder.as_deref(), &[]),
        }
    }

    fn skill(
        name: &str,
        description: &str,
        agent: Agent,
        scope: Scope,
        project: Option<&str>,
    ) -> Skill {
        Skill {
            name: name.into(),
            description: Some(description.into()),
            canonical: None,
            installs: vec![SkillInstall {
                agent,
                scope,
                project: project.map(PathBuf::from),
                path: PathBuf::from("/x").join(name),
                link: SkillLink::Native,
                in_sync: None,
            }],
            problems: vec![],
        }
    }

    fn server(
        agent: Agent,
        name: &str,
        scope: Scope,
        project: Option<&str>,
        enabled: bool,
    ) -> McpServer {
        McpServer {
            agent,
            name: name.into(),
            scope,
            project: project.map(PathBuf::from),
            source: PathBuf::from("/x"),
            transport: Transport::Unknown,
            enabled,
            env_keys: vec![],
            has_secrets: false,
            identity: name.into(),
        }
    }

    #[test]
    fn reach_covers_the_project_and_the_known_projects_below_it() {
        let projects = vec![
            PathBuf::from("/w/app"),
            PathBuf::from("/w/app/web"),
            PathBuf::from("/w/other"),
        ];
        let r = reach_of(Scope::Project, Some(Path::new("/w/app")), &projects);
        assert!(!r.every_project);
        assert_eq!(r.projects, vec![projects[0].clone(), projects[1].clone()]);
        assert!(reach_of(Scope::User, None, &projects).every_project);
    }

    #[test]
    fn budget_adds_global_project_and_parent_rules_skills_and_counts_servers() {
        let inv = Inventory {
            projects: vec![PathBuf::from("/w/app"), PathBuf::from("/w/app/web")],
            rules: vec![
                rule(RuleKind::ClaudeMd, Scope::User, None, 500),
                rule(RuleKind::ClaudeMd, Scope::Project, Some("/w/app"), 1000),
                rule(RuleKind::ClaudeMd, Scope::Project, Some("/w/app/web"), 200),
                rule(RuleKind::AgentsMd, Scope::Project, Some("/w/app"), 700),
            ],
            skills: vec![
                skill("a", &"x".repeat(96), Agent::ClaudeCode, Scope::User, None),
                skill("b", "", Agent::ClaudeCode, Scope::Project, Some("/w/other")),
            ],
            mcp: vec![
                server(Agent::ClaudeCode, "figma", Scope::User, None, true),
                server(Agent::ClaudeCode, "off", Scope::User, None, false),
                server(Agent::ClaudeCode, "p", Scope::Project, Some("/w/app"), true),
            ],
            ..Inventory::default()
        };
        let web = budget_for(&inv, Path::new("/w/app/web"), &Agent::ClaudeCode);
        // Global 500 + the parent's 1000 + its own 200.
        assert_eq!(web.rule_tokens, 1700);
        assert_eq!(web.rules.len(), 3);
        assert_eq!(web.rules[0].source, BudgetSource::Global);
        assert_eq!(web.rules[1].source, BudgetSource::Parent);
        assert_eq!(web.rules[2].source, BudgetSource::Project);
        // One skill: 1 + 96 + 4 characters = 101 → 26 tokens.
        assert_eq!(web.skills, 1);
        assert_eq!(web.skills_tokens, 26);
        assert_eq!(web.total_tokens, 1726);
        // `figma` and the parent's project server; the disabled one is not counted.
        assert_eq!(web.mcp_servers, 2);
        assert_eq!(web.servers, vec!["figma", "p"]);
        assert_eq!(
            web.skill_entries,
            vec![BudgetSkill {
                name: "a".into(),
                tokens: 26
            }]
        );
        assert_eq!(web.label(), "~1.7k tokens + 2 MCP servers, not counted");

        // Codex reads AGENTS.md only, not CLAUDE.md.
        let codex = budget_for(&inv, Path::new("/w/app"), &Agent::Codex);
        assert_eq!(codex.rule_tokens, 700);
        assert_eq!(codex.mcp_servers, 0);

        let all = budgets(&inv);
        assert_eq!(all.len(), 2);
        assert!(all[0].agents.iter().any(|a| a.agent == Agent::Codex));
    }

    #[test]
    fn pi_does_not_load_claude_md_beside_an_agents_md() {
        let inv = Inventory {
            projects: vec![PathBuf::from("/w/app")],
            rules: vec![
                rule(RuleKind::ClaudeMd, Scope::Project, Some("/w/app"), 100),
                rule(RuleKind::AgentsMd, Scope::Project, Some("/w/app"), 300),
            ],
            ..Inventory::default()
        };
        let pi = budget_for(&inv, Path::new("/w/app"), &Agent::Pi);
        assert_eq!(pi.rule_tokens, 300);
        let claude = budget_for(&inv, Path::new("/w/app"), &Agent::ClaudeCode);
        assert_eq!(claude.rule_tokens, 100);
    }
}
