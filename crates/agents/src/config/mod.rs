//! Config: what each agent loads from disk, in one inventory.
//!
//! Every agent keeps its MCP servers, skills, rule files, hooks, and permissions in
//! its own files and shapes. This module reads them all (never writes, never reads
//! credential values) and answers: which MCP server is configured where, which skills
//! each tool sees and whether the copies drifted from `~/.agents/skills`, which rule
//! files a project has and whether `CLAUDE.md` and `AGENTS.md` still say the same
//! thing, which hooks run on which event, and which permission settings deserve a
//! second look.
//!
//! | Agent | Files read |
//! |---|---|
//! | Claude Code | `~/.claude.json` (`mcpServers`, `projects.*.mcpServers`), `settings.json` and `settings.local.json` (user and project), `.mcp.json` (project), `skills/`, `CLAUDE.md`, `CLAUDE.local.md`, `rules/*.md` |
//! | Codex | `config.toml` (user and project `.codex/`), `hooks.json`, `skills/`, `AGENTS.md` |
//! | Cursor | `mcp.json`, `hooks.json` (user and project `.cursor/`), `skills/`, `rules/*.mdc`, `.cursorrules` |
//! | Gemini CLI | `settings.json` (user and project `.gemini/`), `skills/`, `GEMINI.md` |
//! | Pi | `mcp.json` (user `~/.pi/agent`, project `.pi/`), `skills/`, `AGENTS.md`, `CLAUDE.md` |
//! | Qwen Code | `settings.json` (user `~/.qwen`, project `.qwen/`; Gemini format), `skills/`, `QWEN.md`, `AGENTS.md` |
//! | Kimi Code | `mcp.json` (user `~/.kimi-code`, project `.kimi-code/`), `skills/`, `AGENTS.md` |
//! | Antigravity | `mcp_config.json` (user `~/.gemini/antigravity`, workspace `.agents/`); MCP only |
//! | OpenCode | `opencode.json` / `opencode.jsonc` (user `~/.config/opencode`, project root and `.opencode/`), `skills/`, `AGENTS.md` |
//!
//! Secrets: environment values, headers, and tokens in these files are never copied
//! into the inventory, only their key names and whether a value looks like a
//! credential ([`McpServer::has_secrets`]). Hook commands go through
//! `yardmaster_core::redact_text`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::Serialize;
use yardmaster_core::Agent;

use crate::model::Session;
use crate::paths;

pub mod antigravity;
pub mod budget;
pub mod claude;
pub mod codex;
mod common;
pub mod cursor;
mod findings;
pub mod gemini;
pub mod hooks;
pub mod kimi;
pub mod launch;
pub mod opencode;
pub mod pi;
pub mod qwen;
mod rules;
pub(crate) mod skills;
pub mod usage;

pub use budget::{
    estimate_tokens, tokens_label, tokens_short, AgentBudget, BudgetRule, BudgetSkill,
    BudgetSource, ProjectBudget, RuleReach,
};
pub use findings::{Finding, FindingCode, RemoveLine, Severity};
pub use usage::{usage, usage_at, ConfigUsage, UsageCount, USAGE_DAYS};

/// Where each agent keeps its configuration. Every root is optional: an agent that is
/// not installed contributes nothing.
#[derive(Debug, Clone)]
pub struct ConfigRoots {
    /// The user's home directory.
    pub home: PathBuf,
    /// Claude Code's folder (`$CLAUDE_CONFIG_DIR` or `~/.claude`).
    pub claude: Option<PathBuf>,
    /// Claude Code's app-owned state file, the one `write` adds servers to:
    /// `~/.claude.json` (what the desktop app and a plain `claude` use), or the one in
    /// Claude Code's folder when only that exists.
    pub claude_json: Option<PathBuf>,
    /// A second Claude Code state file, read but never written: `.claude.json` inside
    /// `$CLAUDE_CONFIG_DIR` or `~/.claude`, which Claude Code keeps when it is started
    /// with `CLAUDE_CONFIG_DIR` set (a shell alias, say), present next to the first.
    pub claude_json_extra: Option<PathBuf>,
    /// Codex's folder (`$CODEX_HOME` or `~/.codex`).
    pub codex: Option<PathBuf>,
    /// Cursor's folder (`~/.cursor`).
    pub cursor: Option<PathBuf>,
    /// Gemini CLI's folder (`~/.gemini`).
    pub gemini: Option<PathBuf>,
    /// OpenCode's user configuration folder (`$XDG_CONFIG_HOME/opencode`, else
    /// `~/.config/opencode`, on every OS).
    pub opencode: Option<PathBuf>,
    /// Antigravity's data folder (`~/.gemini/antigravity`).
    pub antigravity: Option<PathBuf>,
    /// Antigravity's settings folder (`~/.gemini/config`): user skills in `skills/`,
    /// MCP servers in `mcp_config.json`. The Gemini app's agent reads it too.
    pub antigravity_config: Option<PathBuf>,
    /// Pi's agent folder (`$PI_CODING_AGENT_DIR` or `~/.pi/agent`).
    pub pi: Option<PathBuf>,
    /// Qwen Code's folder (`$QWEN_HOME` or `~/.qwen`).
    pub qwen: Option<PathBuf>,
    /// Kimi Code's folder (`$KIMI_CODE_HOME` or `~/.kimi-code`).
    pub kimi: Option<PathBuf>,
    /// The canonical skills folder shared by every agent (`~/.agents/skills`).
    pub skills: Option<PathBuf>,
}

impl ConfigRoots {
    /// The roots on this machine, honouring `CLAUDE_CONFIG_DIR`, `CODEX_HOME`,
    /// `XDG_CONFIG_HOME` (OpenCode), `PI_CODING_AGENT_DIR`, `QWEN_HOME`, and
    /// `KIMI_CODE_HOME`.
    /// `None` when no home directory is known.
    #[must_use]
    pub fn detect() -> Option<Self> {
        let home = paths::home()?;
        let claude = paths::claude_root();
        let (claude_json, claude_json_extra) = claude_state_files(&home, claude.as_deref());
        Some(Self {
            claude,
            claude_json,
            claude_json_extra,
            codex: paths::codex_root(),
            cursor: Some(home.join(".cursor")),
            gemini: paths::gemini_root(),
            opencode: paths::opencode_config_dir(),
            antigravity: paths::antigravity_root(),
            antigravity_config: paths::antigravity_config_root(),
            pi: paths::pi_root(),
            qwen: paths::qwen_root(),
            kimi: paths::kimi_root(),
            skills: Some(home.join(".agents").join("skills")),
            home,
        })
    }

    /// The default layout under one home directory, ignoring environment overrides
    /// (for tests and fixtures).
    #[must_use]
    pub fn under(home: impl Into<PathBuf>) -> Self {
        let home = home.into();
        Self {
            claude: Some(home.join(".claude")),
            claude_json: Some(home.join(".claude.json")),
            claude_json_extra: None,
            codex: Some(home.join(".codex")),
            cursor: Some(home.join(".cursor")),
            gemini: Some(home.join(".gemini")),
            opencode: Some(home.join(".config").join("opencode")),
            antigravity: Some(home.join(".gemini").join("antigravity")),
            antigravity_config: Some(home.join(".gemini").join("config")),
            pi: Some(home.join(".pi").join("agent")),
            qwen: Some(home.join(".qwen")),
            kimi: Some(home.join(".kimi-code")),
            skills: Some(home.join(".agents").join("skills")),
            home,
        }
    }
}

/// Claude Code's state files: the one writes go to, and a second one to read. `~/.claude.json`
/// is the first whenever it exists; the file in Claude Code's folder (`claude_dir`) is
/// the second when it exists too, or the first when it is the only one.
fn claude_state_files(
    home: &Path,
    claude_dir: Option<&Path>,
) -> (Option<PathBuf>, Option<PathBuf>) {
    let main = home.join(".claude.json");
    let in_dir = claude_dir
        .map(|d| d.join(".claude.json"))
        .filter(|p| *p != main && p.is_file());
    match in_dir {
        Some(other) if main.is_file() => (Some(main), Some(other)),
        Some(other) => (Some(other), None),
        None => (Some(main), None),
    }
}

/// Where a setting lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// The user's own files under their home directory: every project sees it.
    User,
    /// A file inside a project meant to be shared (checked in): `.mcp.json`,
    /// `AGENTS.md`, `.claude/settings.json`.
    Project,
    /// A per-project setting that stays on this machine: `settings.local.json`,
    /// `CLAUDE.local.md`, the project entries of `~/.claude.json`.
    Local,
}

impl Scope {
    /// `user`, `project`, `local`.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Project => "project",
            Self::Local => "local",
        }
    }
}

/// Everything the agents on this machine load, from every file this module knows.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Inventory {
    /// The project folders whose files were looked at (from the agents' own project
    /// lists and the sessions' working folders; existing folders only).
    pub projects: Vec<PathBuf>,
    /// Every configured MCP server, per agent and scope.
    pub mcp: Vec<McpServer>,
    /// Skills by name, with every place a tool loads them from.
    pub skills: Vec<Skill>,
    /// Agents with a user-level skills folder (so a missing skill is a gap, not an
    /// agent that does not do skills).
    pub skill_hosts: Vec<SkillHost>,
    /// Rule files (`CLAUDE.md`, `AGENTS.md`, …), user level first, then per project.
    pub rules: Vec<RuleFile>,
    /// Pairs of rule files for the same folder that may have drifted apart.
    pub drift: Vec<Drift>,
    /// Every hook, per agent, scope, and event.
    pub hooks: Vec<Hook>,
    /// Permission-related settings, one row per setting.
    pub permissions: Vec<Permission>,
    /// What deserves a look, most serious first.
    pub findings: Vec<Finding>,
    /// For a finding about a setting, the exact text a user would remove from the
    /// file to clear it (Yardmaster never edits vendor settings; see
    /// [`Inventory::remove_line`]).
    pub remove_lines: Vec<RemoveLine>,
    /// What every session in each project starts with, estimated, per agent
    /// ([`budget`]).
    pub budgets: Vec<ProjectBudget>,
    /// The files that were read, with their problems.
    pub sources: Vec<Source>,
    /// Problems that did not fit anywhere else.
    pub notes: Vec<String>,
    /// The second Claude Code state file that was read ([`ConfigRoots::claude_json_extra`]);
    /// its entries are shown but never count as what `write` would change.
    pub claude_json_extra: Option<PathBuf>,
}

/// One configured MCP server as one agent sees it.
#[derive(Debug, Clone, Serialize)]
pub struct McpServer {
    /// The agent whose file names it.
    pub agent: Agent,
    /// The server's name in that file.
    pub name: String,
    /// Where the entry lives.
    pub scope: Scope,
    /// The project it is limited to (project and local scope).
    pub project: Option<PathBuf>,
    /// The file it was read from.
    pub source: PathBuf,
    /// How the agent starts or reaches it.
    pub transport: Transport,
    /// False when the file disables it (`disabled`, `enabled = false`, or Claude
    /// Code's `disabledMcpjsonServers`).
    pub enabled: bool,
    /// Environment variable names passed to the server, plus the header names of an
    /// OpenCode remote server (values are never read out).
    pub env_keys: Vec<String>,
    /// An environment value or header in the file looks like a credential, or a
    /// header has a non-empty value. The value itself stays in the file.
    pub has_secrets: bool,
    /// What the server is, independent of the agent: the command line or the URL,
    /// normalised, so the same server configured in two tools groups together.
    pub identity: String,
}

/// How an agent reaches an MCP server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Transport {
    /// A local process on stdio.
    Stdio {
        /// The executable.
        command: String,
        /// Its arguments.
        args: Vec<String>,
    },
    /// Streamable HTTP.
    Http {
        /// The endpoint.
        url: String,
    },
    /// Server-sent events (older remote servers).
    Sse {
        /// The endpoint.
        url: String,
    },
    /// Neither a command nor a URL was found.
    Unknown,
}

impl Transport {
    /// The identity string for grouping: the command line, or the URL, lowercased,
    /// with one space between words and no trailing slash.
    #[must_use]
    pub fn identity(&self) -> String {
        match self {
            Self::Stdio { command, args } => {
                let mut words = vec![common::base_name(command)];
                words.extend(args.iter().map(|a| a.trim().to_owned()));
                words
                    .into_iter()
                    .filter(|w| !w.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
                    .to_lowercase()
            }
            Self::Http { url } | Self::Sse { url } => {
                url.trim().trim_end_matches('/').to_lowercase()
            }
            Self::Unknown => String::new(),
        }
    }

    /// `command args` or the URL, as the user wrote it.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Stdio { command, args } => {
                let mut s = command.clone();
                for a in args {
                    s.push(' ');
                    s.push_str(a);
                }
                s
            }
            Self::Http { url } | Self::Sse { url } => url.clone(),
            Self::Unknown => String::new(),
        }
    }
}

/// One skill, by name, across every place a tool loads it from.
#[derive(Debug, Clone, Serialize)]
pub struct Skill {
    /// The folder name (`avoid-ai-writing`).
    pub name: String,
    /// `description` from the `SKILL.md` front matter, when there is one.
    pub description: Option<String>,
    /// The copy in the canonical folder (`~/.agents/skills/<name>`), when there is one.
    pub canonical: Option<PathBuf>,
    /// Every tool folder that has it, user level first.
    pub installs: Vec<SkillInstall>,
    /// What is wrong with its `SKILL.md` against the Agent Skills specification: one
    /// check per distinct file (the canonical copy and every copy or native install; a
    /// link points at the canonical file, so it is not checked twice). Empty when the
    /// skill is valid.
    pub problems: Vec<SkillProblem>,
}

/// One way a `SKILL.md` departs from the Agent Skills specification
/// (<https://agentskills.io/specification>).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkillProblem {
    /// The `SKILL.md` that was checked.
    pub path: PathBuf,
    /// What kind of problem.
    pub code: SkillProblemCode,
    /// One sentence that names the offending value or count.
    pub detail: String,
}

/// What kind of problem a `SKILL.md` has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillProblemCode {
    /// The file does not start with a YAML front matter block (`---` … `---`).
    NoFrontMatter,
    /// The front matter has no `name`.
    NoName,
    /// `name` is not 1 to 64 lowercase letters, digits, and single hyphens, or it starts
    /// or ends with a hyphen.
    BadName,
    /// `name` is not the name of the skill's folder.
    NameMismatch,
    /// The front matter has no `description`, or an empty one.
    NoDescription,
    /// `description` is longer than 1024 characters.
    LongDescription,
    /// The file is longer than 500 lines (a recommendation, not a rule).
    LongBody,
}

impl SkillProblemCode {
    /// A short machine-friendly label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::NoFrontMatter => "no_front_matter",
            Self::NoName => "no_name",
            Self::BadName => "bad_name",
            Self::NameMismatch => "name_mismatch",
            Self::NoDescription => "no_description",
            Self::LongDescription => "long_description",
            Self::LongBody => "long_body",
        }
    }
}

/// One tool folder that loads a skill.
#[derive(Debug, Clone, Serialize)]
pub struct SkillInstall {
    /// The agent that reads this folder.
    pub agent: Agent,
    /// User level or inside a project.
    pub scope: Scope,
    /// The project (project scope).
    pub project: Option<PathBuf>,
    /// `~/.claude/skills/<name>`.
    pub path: PathBuf,
    /// Whether this is a link to the canonical copy, a separate copy, or a skill
    /// that exists only here.
    pub link: SkillLink,
    /// For a copy: whether its `SKILL.md` still matches the canonical one.
    pub in_sync: Option<bool>,
}

/// How a tool's skill folder relates to the canonical copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillLink {
    /// A symbolic link into the canonical folder.
    Link,
    /// A real folder with the same name as a canonical skill.
    Copy,
    /// No canonical counterpart: the skill lives only in this tool.
    Native,
}

/// An installed agent that loads user-level skills (its own folder exists).
#[derive(Debug, Clone, Serialize)]
pub struct SkillHost {
    /// The agent.
    pub agent: Agent,
    /// Its user-level skills folder, which may not exist yet.
    pub path: PathBuf,
}

/// One rule (instructions) file an agent loads.
#[derive(Debug, Clone, Serialize)]
pub struct RuleFile {
    /// Which kind of file.
    pub kind: RuleKind,
    /// The agents that load this kind.
    pub readers: Vec<Agent>,
    /// User level, project, or local.
    pub scope: Scope,
    /// The project (project and local scope).
    pub project: Option<PathBuf>,
    /// The file.
    pub path: PathBuf,
    /// Its size.
    pub bytes: u64,
    /// Its line count.
    pub lines: u32,
    /// When it was last changed.
    pub modified_ms: Option<u64>,
    /// `@path` imports (Claude Code) found in it.
    pub imports: Vec<String>,
    /// Where it points when it is a symbolic link.
    pub link_to: Option<PathBuf>,
    /// Its estimated size in tokens (characters / 4, rounded up; see [`budget`]).
    pub tokens: u64,
    /// Which sessions load it.
    pub reach: RuleReach,
}

/// Kinds of rule files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleKind {
    /// `CLAUDE.md` (also `.claude/CLAUDE.md`).
    ClaudeMd,
    /// `CLAUDE.local.md`.
    ClaudeLocalMd,
    /// `.claude/rules/*.md`.
    ClaudeRule,
    /// `AGENTS.md`.
    AgentsMd,
    /// `GEMINI.md`.
    GeminiMd,
    /// `QWEN.md` (Qwen Code).
    QwenMd,
    /// `.cursor/rules/*.mdc`.
    CursorRule,
    /// `.cursorrules` (legacy).
    Cursorrules,
}

impl RuleKind {
    /// The agents that load this kind of file.
    #[must_use]
    pub fn readers(self) -> Vec<Agent> {
        match self {
            // Pi also loads a project's `CLAUDE.md` (it looks for `AGENTS.md` first and
            // falls back to `CLAUDE.md`, which does not change drift: that compares
            // file contents, not readers).
            Self::ClaudeMd => vec![Agent::ClaudeCode, Agent::Pi],
            Self::ClaudeLocalMd | Self::ClaudeRule => vec![Agent::ClaudeCode],
            Self::AgentsMd => vec![
                Agent::Codex,
                Agent::Cursor,
                Agent::CopilotCli,
                Agent::OpenCode,
                Agent::Pi,
                Agent::QwenCode,
                Agent::KimiCode,
            ],
            Self::GeminiMd => vec![Agent::GeminiCli],
            Self::QwenMd => vec![Agent::QwenCode],
            Self::CursorRule | Self::Cursorrules => vec![Agent::Cursor],
        }
    }

    /// `CLAUDE.md`, `AGENTS.md`, …
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::ClaudeMd => "CLAUDE.md",
            Self::ClaudeLocalMd => "CLAUDE.local.md",
            Self::ClaudeRule => ".claude/rules",
            Self::AgentsMd => "AGENTS.md",
            Self::GeminiMd => "GEMINI.md",
            Self::QwenMd => "QWEN.md",
            Self::CursorRule => ".cursor/rules",
            Self::Cursorrules => ".cursorrules",
        }
    }
}

/// Two rule files for the same folder that different agents read.
#[derive(Debug, Clone, Serialize)]
pub struct Drift {
    /// The project, or `None` for the user-level pair.
    pub project: Option<PathBuf>,
    /// The first file (`CLAUDE.md`, `GEMINI.md`, or `QWEN.md`).
    pub left: PathBuf,
    /// The second file (`AGENTS.md`).
    pub right: PathBuf,
    /// How they relate.
    pub state: DriftState,
}

/// How two rule files relate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DriftState {
    /// Byte-identical.
    Same,
    /// One is a symbolic link to the other.
    Linked,
    /// One consists of an `@` import of the other.
    Imported,
    /// They differ.
    Different,
}

/// One hook an agent runs on an event.
#[derive(Debug, Clone, Serialize)]
pub struct Hook {
    /// The agent.
    pub agent: Agent,
    /// Where it is configured.
    pub scope: Scope,
    /// The project (project and local scope).
    pub project: Option<PathBuf>,
    /// The file.
    pub source: PathBuf,
    /// `PreToolUse`, `SessionStart`, `beforeShellExecution`, …
    pub event: String,
    /// The tool matcher, when the event takes one.
    pub matcher: Option<String>,
    /// `command`, `prompt`, `agent`, … (as written).
    pub kind: String,
    /// The command line (redacted), for command hooks.
    pub command: Option<String>,
    /// Its timeout in seconds, when set.
    pub timeout_s: Option<u64>,
}

/// One permission-related setting.
#[derive(Debug, Clone, Serialize)]
pub struct Permission {
    /// The agent.
    pub agent: Agent,
    /// Where it is set.
    pub scope: Scope,
    /// The project (project and local scope).
    pub project: Option<PathBuf>,
    /// The file.
    pub source: PathBuf,
    /// `permissions.allow`, `defaultMode`, `approval_policy`, `sandbox_mode`,
    /// `trust_level`, …
    pub setting: String,
    /// The value or values, as written.
    pub values: Vec<String>,
}

/// A configuration file that was read.
#[derive(Debug, Clone, Serialize)]
pub struct Source {
    /// The agent that reads it.
    pub agent: Agent,
    /// Its scope.
    pub scope: Scope,
    /// The project (project and local scope).
    pub project: Option<PathBuf>,
    /// The file.
    pub path: PathBuf,
    /// Its size.
    pub bytes: u64,
    /// When it was last changed.
    pub modified_ms: Option<u64>,
    /// Why it could not be read or parsed, when it could not.
    pub problem: Option<String>,
}

/// The project folders the agents themselves list (Claude Code's `projects`, Codex's
/// trusted projects) that exist, other than the home folder and the agents' own
/// folders. Reclaim looks for build output under them.
#[must_use]
pub fn known_project_folders(roots: &ConfigRoots) -> Vec<PathBuf> {
    let mut projects: BTreeSet<PathBuf> = BTreeSet::new();
    projects.extend(claude::known_projects(roots));
    projects.extend(codex::known_projects(roots));
    projects
        .into_iter()
        .filter(|p| is_project_folder(roots, p))
        .collect()
}

/// Read every agent's configuration under `roots`. `project_hints` are folders to
/// look at in addition to the ones the agents themselves list (typically the
/// sessions' working folders); folders that do not exist are skipped.
#[must_use]
pub fn inventory(roots: &ConfigRoots, project_hints: &[PathBuf]) -> Inventory {
    let mut inv = Inventory::default();
    let mut projects: BTreeSet<PathBuf> = project_hints.iter().cloned().collect();
    projects.extend(claude::known_projects(roots));
    projects.extend(codex::known_projects(roots));
    inv.projects = projects
        .into_iter()
        .filter(|p| is_project_folder(roots, p))
        .collect();

    let projects = inv.projects.clone();
    claude::read(roots, &projects, &mut inv);
    codex::read(roots, &projects, &mut inv);
    cursor::read(roots, &projects, &mut inv);
    gemini::read(roots, &projects, &mut inv);
    opencode::read(roots, &projects, &mut inv);
    pi::read(roots, &projects, &mut inv);
    qwen::read(roots, &projects, &mut inv);
    kimi::read(roots, &projects, &mut inv);
    antigravity::read(roots, &projects, &mut inv);
    skills::read(roots, &projects, &mut inv);
    rules::read(roots, &projects, &mut inv);
    findings::derive(&mut inv);
    inv.sort();
    inv.budgets = budget::budgets(&inv);
    inv
}

/// [`inventory`] for this machine, with the sessions' working folders as hints.
/// `None` when no home directory is known.
#[must_use]
pub fn inventory_for(sessions: &[Session]) -> Option<Inventory> {
    let roots = ConfigRoots::detect()?;
    let hints: Vec<PathBuf> = sessions.iter().filter_map(|s| s.cwd.clone()).collect();
    Some(inventory(&roots, &hints))
}

/// A folder worth scanning for project-level files: it exists, is a directory, and is
/// neither a filesystem root, the home directory, nor one of the agents' own folders
/// (a session started in `~` or `~/.claude` would otherwise read the user-level files
/// a second time as project files).
fn is_project_folder(roots: &ConfigRoots, path: &Path) -> bool {
    if path.parent().is_none() || !path.is_dir() {
        return false;
    }
    let own = [
        Some(roots.home.as_path()),
        roots.claude.as_deref(),
        roots.codex.as_deref(),
        roots.cursor.as_deref(),
        roots.gemini.as_deref(),
        roots.opencode.as_deref(),
        roots.antigravity.as_deref(),
        roots.antigravity_config.as_deref(),
        roots.pi.as_deref(),
        roots.qwen.as_deref(),
        roots.kimi.as_deref(),
        roots.skills.as_deref(),
    ];
    !own.into_iter()
        .flatten()
        .any(|root| same_folder(root, path))
}

/// The two paths name the same folder (by canonical path when both resolve).
fn same_folder(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

impl Inventory {
    /// True when `server` comes from the file its agent's own command writes, so a copy
    /// to that agent would find it there: everything except the second Claude Code
    /// state file.
    #[must_use]
    pub fn in_written_file(&self, server: &McpServer) -> bool {
        self.claude_json_extra.as_ref() != Some(&server.source)
    }

    /// Order every list the way clients show it: user scope first, then by project,
    /// then by name; findings most serious first.
    fn sort(&mut self) {
        self.mcp.sort_by(|a, b| {
            (a.scope, &a.project, &a.name, a.agent.label()).cmp(&(
                b.scope,
                &b.project,
                &b.name,
                b.agent.label(),
            ))
        });
        self.skills.sort_by(|a, b| a.name.cmp(&b.name));
        for skill in &mut self.skills {
            skill.installs.sort_by(|a, b| {
                (a.scope, &a.project, a.agent.label()).cmp(&(b.scope, &b.project, b.agent.label()))
            });
        }
        self.skill_hosts.sort_by_key(|h| h.agent.label());
        self.rules
            .sort_by(|a, b| (a.scope, &a.project, &a.path).cmp(&(b.scope, &b.project, &b.path)));
        self.drift
            .sort_by(|a, b| (&a.project, &a.left).cmp(&(&b.project, &b.left)));
        self.hooks.sort_by(|a, b| {
            (a.agent.label(), a.scope, &a.project, &a.event).cmp(&(
                b.agent.label(),
                b.scope,
                &b.project,
                &b.event,
            ))
        });
        self.permissions.sort_by(|a, b| {
            (a.agent.label(), a.scope, &a.project, &a.setting).cmp(&(
                b.agent.label(),
                b.scope,
                &b.project,
                &b.setting,
            ))
        });
        self.sources
            .sort_by(|a, b| (a.scope, &a.project, &a.path).cmp(&(b.scope, &b.project, &b.path)));
        self.findings.sort_by(|a, b| {
            (a.severity, &a.project, a.code.label(), &a.source).cmp(&(
                b.severity,
                &b.project,
                b.code.label(),
                &b.source,
            ))
        });
    }

    /// The MCP servers grouped by [`McpServer::identity`]: the same server in several
    /// tools appears once with every agent that has it. Order follows `self.mcp`.
    #[must_use]
    pub fn mcp_groups(&self) -> Vec<McpGroup> {
        let mut groups: Vec<McpGroup> = Vec::new();
        for (index, server) in self.mcp.iter().enumerate() {
            let key = if server.identity.is_empty() {
                format!("{}\u{0}{}", server.agent.label(), server.name)
            } else {
                server.identity.clone()
            };
            if let Some(g) = groups.iter_mut().find(|g| g.key == key) {
                g.members.push(index);
                if !g.agents.contains(&server.agent) {
                    g.agents.push(server.agent.clone());
                }
            } else {
                groups.push(McpGroup {
                    key,
                    name: server.name.clone(),
                    agents: vec![server.agent.clone()],
                    members: vec![index],
                });
            }
        }
        groups
    }
}

/// The same MCP server across agents.
#[derive(Debug, Clone, Serialize)]
pub struct McpGroup {
    /// The identity (or agent + name when the transport is unknown).
    pub key: String,
    /// The name the first member uses.
    pub name: String,
    /// Every agent that has it, in first-seen order.
    pub agents: Vec<Agent>,
    /// Indices into [`Inventory::mcp`].
    pub members: Vec<usize>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_claude_state_file_in_home_is_the_one_written() {
        let home =
            std::env::temp_dir().join(format!("yardmaster-claude-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let dir = home.join(".claude");
        std::fs::create_dir_all(&dir).unwrap();
        let main = home.join(".claude.json");
        let in_dir = dir.join(".claude.json");

        // Neither exists yet: writes go to ~/.claude.json.
        assert_eq!(
            claude_state_files(&home, Some(&dir)),
            (Some(main.clone()), None)
        );
        // Only the one in Claude Code's folder: that is the one in use.
        std::fs::write(&in_dir, "{}").unwrap();
        assert_eq!(
            claude_state_files(&home, Some(&dir)),
            (Some(in_dir.clone()), None)
        );
        // Both: ~/.claude.json is written, the other is read as well.
        std::fs::write(&main, "{}").unwrap();
        assert_eq!(
            claude_state_files(&home, Some(&dir)),
            (Some(main.clone()), Some(in_dir.clone()))
        );
        // `CLAUDE_CONFIG_DIR` pointing at home is one file, not two.
        assert_eq!(
            claude_state_files(&home, Some(&home)),
            (Some(main.clone()), None)
        );
        assert_eq!(claude_state_files(&home, None), (Some(main), None));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn identity_normalises_command_lines() {
        let a = Transport::Stdio {
            command: "/usr/local/bin/npx".into(),
            args: vec!["-y".into(), "@Figma/mcp".into()],
        };
        let b = Transport::Stdio {
            command: "npx".into(),
            args: vec!["-y ".into(), "@figma/mcp".into()],
        };
        assert_eq!(a.identity(), b.identity());
        assert_eq!(a.identity(), "npx -y @figma/mcp");
        assert_eq!(
            Transport::Http {
                url: "https://MCP.example.com/v1/".into()
            }
            .identity(),
            "https://mcp.example.com/v1"
        );
        assert_eq!(Transport::Unknown.identity(), "");
    }

    #[test]
    fn groups_merge_the_same_server_across_agents() {
        let mk = |agent: Agent, name: &str, url: &str| McpServer {
            agent,
            name: name.into(),
            scope: Scope::User,
            project: None,
            source: PathBuf::from("/x"),
            transport: Transport::Http { url: url.into() },
            enabled: true,
            env_keys: vec![],
            has_secrets: false,
            identity: Transport::Http { url: url.into() }.identity(),
        };
        let inv = Inventory {
            mcp: vec![
                mk(
                    Agent::ClaudeCode,
                    "atlassian",
                    "https://mcp.atlassian.com/v1/mcp",
                ),
                mk(
                    Agent::Codex,
                    "Atlassian",
                    "https://mcp.atlassian.com/v1/mcp/",
                ),
                mk(Agent::Codex, "figma", "https://mcp.figma.com/"),
            ],
            ..Inventory::default()
        };
        let groups = inv.mcp_groups();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].agents, vec![Agent::ClaudeCode, Agent::Codex]);
        assert_eq!(groups[0].members, vec![0, 1]);
        assert_eq!(groups[1].name, "figma");
    }

    #[test]
    fn home_and_agent_roots_are_not_projects() {
        let dir =
            std::env::temp_dir().join(format!("yardmaster-cfg-projects-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".claude")).unwrap();
        std::fs::create_dir_all(dir.join("work")).unwrap();
        let roots = ConfigRoots::under(&dir);
        assert!(!is_project_folder(&roots, &dir));
        assert!(!is_project_folder(&roots, &dir.join(".claude")));
        assert!(!is_project_folder(&roots, &dir.join("missing")));
        assert!(is_project_folder(&roots, &dir.join("work")));
        assert!(!is_project_folder(&roots, Path::new("/")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn roots_under_home_use_the_default_layout() {
        let roots = ConfigRoots::under("/home/u");
        assert_eq!(roots.claude.as_deref(), Some(Path::new("/home/u/.claude")));
        assert_eq!(
            roots.claude_json.as_deref(),
            Some(Path::new("/home/u/.claude.json"))
        );
        assert_eq!(
            roots.skills.as_deref(),
            Some(Path::new("/home/u/.agents/skills"))
        );
        assert_eq!(
            roots.opencode.as_deref(),
            Some(Path::new("/home/u/.config/opencode"))
        );
    }

    #[test]
    fn opencode_reads_agents_md() {
        assert!(RuleKind::AgentsMd.readers().contains(&Agent::OpenCode));
        assert!(!RuleKind::ClaudeMd.readers().contains(&Agent::OpenCode));
    }

    #[test]
    fn skill_problem_codes_serialise_as_snake_case_labels() {
        for code in [
            SkillProblemCode::NoFrontMatter,
            SkillProblemCode::NoName,
            SkillProblemCode::BadName,
            SkillProblemCode::NameMismatch,
            SkillProblemCode::NoDescription,
            SkillProblemCode::LongDescription,
            SkillProblemCode::LongBody,
        ] {
            assert_eq!(
                serde_json::to_value(code).unwrap(),
                serde_json::json!(code.label())
            );
        }
    }
}
