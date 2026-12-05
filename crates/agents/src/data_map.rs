//! What each agent keeps on disk, by category. Read-only.
//!
//! One walk per vendor (through `yardmaster_space::size::measure_all`, so sizes are
//! allocated bytes and a hard-linked file counts once) over the folders the vendor's
//! adapter already knows. Each entry in the vendor's folder is sorted into a
//! [`Category`] by its place and name alone; a few folders (Claude Code's `projects`,
//! Gemini CLI's `tmp`) are opened one more level so a project's `memory` or a project's
//! `chats` land in the right place. Only directory listings are read: no file is ever
//! opened, so sign-in files are counted by size and never by content, and a result holds
//! category totals only (never a file name).
//!
//! [`Category::Kept`] is the locked one: memory, rule files, settings, skills, agents,
//! commands, plugins, and sign-in files. Nothing in Yardmaster moves it; it is measured
//! so the picture adds up. [`category_of`] says which categories the prune planner
//! ([`crate::prune`]) can clean today, so a client may show "can go" figures only where
//! they exist.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use yardmaster_core::Agent;

use crate::paths;
use crate::prune::ItemKind;

/// A kind of agent data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    /// Session transcripts and their databases.
    Sessions,
    /// File history and snapshots an agent keeps to undo its edits.
    Checkpoints,
    /// Logs, debug output, and shell snapshots.
    Logs,
    /// Caches and temporary files.
    Caches,
    /// Anything else in the agent's folder.
    Other,
    /// Memory, rule files, settings, skills, agents, commands, plugins, sign-in files.
    /// Yardmaster never moves these.
    Kept,
}

impl Category {
    /// Every category, in the order a client lists them (Kept last).
    pub const ALL: [Self; 6] = [
        Self::Sessions,
        Self::Checkpoints,
        Self::Logs,
        Self::Caches,
        Self::Other,
        Self::Kept,
    ];

    /// `Sessions`, `Checkpoints`, `Logs and debug`, …
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Sessions => "Sessions",
            Self::Checkpoints => "Checkpoints",
            Self::Logs => "Logs and debug",
            Self::Caches => "Caches",
            Self::Other => "Other",
            Self::Kept => "Kept",
        }
    }

    /// The `snake_case` id a client keys on.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Sessions => "sessions",
            Self::Checkpoints => "checkpoints",
            Self::Logs => "logs",
            Self::Caches => "caches",
            Self::Other => "other",
            Self::Kept => "kept",
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|c| *c == self).unwrap_or(0)
    }
}

/// The category whose data a prune item of `kind` comes from, when that is a category
/// here; `None` for items that live outside the agent's folder (worktrees).
#[must_use]
pub fn category_of(kind: ItemKind) -> Option<Category> {
    match kind {
        ItemKind::Session => Some(Category::Sessions),
        ItemKind::DebugLog | ItemKind::ShellSnapshot | ItemKind::McpLogs => Some(Category::Logs),
        ItemKind::TempClone | ItemKind::TempFile => Some(Category::Caches),
        ItemKind::Worktree => None,
    }
}

/// One category's size for one agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CategorySize {
    /// Which category.
    pub category: Category,
    /// Bytes allocated on disk, hard links once.
    pub bytes: u64,
    /// Files counted.
    pub files: u64,
}

/// What one agent keeps on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VendorMap {
    /// Which agent.
    pub agent: Agent,
    /// Its data folder.
    pub dir: PathBuf,
    /// Sum of `categories`.
    pub total_bytes: u64,
    /// Categories with something in them, in [`Category::ALL`] order.
    pub categories: Vec<CategorySize>,
}

/// The folders to read for each agent.
#[derive(Debug, Clone, Default)]
pub struct DataRoots {
    /// Claude Code's folder (`~/.claude`).
    pub claude: Option<PathBuf>,
    /// Claude Code's cache folder (MCP server logs).
    pub claude_cache: Option<PathBuf>,
    /// `~/.claude.json` (settings and sign-in), when it sits outside `claude`.
    pub claude_json: Option<PathBuf>,
    /// Codex's folder (`~/.codex`).
    pub codex: Option<PathBuf>,
    /// Gemini CLI's folder (`~/.gemini`).
    pub gemini: Option<PathBuf>,
    /// OpenCode's data folder.
    pub opencode: Option<PathBuf>,
    /// OpenCode's configuration folder (all of it is Kept).
    pub opencode_config: Option<PathBuf>,
}

impl DataRoots {
    /// The default locations, honouring the vendors' override variables.
    #[must_use]
    pub fn default_locations() -> Self {
        Self {
            claude: paths::claude_root(),
            claude_cache: paths::claude_cache_root(),
            claude_json: paths::home().map(|h| h.join(".claude.json")),
            codex: paths::codex_root(),
            gemini: paths::gemini_root(),
            opencode: paths::opencode_root(),
            opencode_config: paths::opencode_config_dir(),
        }
    }
}

/// Which vendor's layout applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layout {
    Claude,
    Codex,
    Gemini,
    OpenCode,
}

/// What to do with an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    /// The whole entry belongs to one category.
    Is(Category),
    /// Look inside it (a directory); a file here counts as Other.
    Descend,
}

/// Measure every agent whose folder exists. Agents with nothing on disk are left out.
#[must_use]
pub fn scan(roots: &DataRoots) -> Vec<VendorMap> {
    let mut out = Vec::new();
    let mut add = |agent: Agent, layout: Layout, root: &Path, extra: &[(Category, PathBuf)]| {
        if let Some(map) = scan_vendor(agent, layout, root, extra) {
            out.push(map);
        }
    };
    if let Some(root) = &roots.claude {
        let mut extra = Vec::new();
        if let Some(cache) = &roots.claude_cache {
            extra.push((Category::Logs, cache.clone()));
        }
        if let Some(json) = &roots.claude_json {
            if !json.starts_with(root) {
                extra.push((Category::Kept, json.clone()));
            }
        }
        add(Agent::ClaudeCode, Layout::Claude, root, &extra);
    }
    if let Some(root) = &roots.codex {
        add(Agent::Codex, Layout::Codex, root, &[]);
    }
    if let Some(root) = &roots.gemini {
        add(Agent::GeminiCli, Layout::Gemini, root, &[]);
    }
    if let Some(root) = &roots.opencode {
        let extra: Vec<(Category, PathBuf)> = roots
            .opencode_config
            .iter()
            .map(|c| (Category::Kept, c.clone()))
            .collect();
        add(Agent::OpenCode, Layout::OpenCode, root, &extra);
    }
    out
}

fn scan_vendor(
    agent: Agent,
    layout: Layout,
    root: &Path,
    extra: &[(Category, PathBuf)],
) -> Option<VendorMap> {
    if !root.is_dir() {
        return None;
    }
    let mut found = Vec::new();
    collect(layout, root, &mut Vec::new(), &mut found);
    found.extend(extra.iter().cloned());
    let mut items: Vec<Vec<PathBuf>> = vec![Vec::new(); Category::ALL.len()];
    for (category, path) in found {
        items[category.index()].push(path);
    }
    let measures = yardmaster_space::size::measure_all(&items, 0);
    let categories: Vec<CategorySize> = Category::ALL
        .iter()
        .zip(measures)
        .filter(|(_, m)| m.bytes > 0 || m.files > 0)
        .map(|(category, m)| CategorySize {
            category: *category,
            bytes: m.bytes,
            files: m.files,
        })
        .collect();
    let total_bytes = categories.iter().map(|c| c.bytes).sum();
    Some(VendorMap {
        agent,
        dir: root.to_path_buf(),
        total_bytes,
        categories,
    })
}

/// Sorts the entries under `root/rel` into `out` (names only, nothing is opened).
fn collect(layout: Layout, root: &Path, rel: &mut Vec<String>, out: &mut Vec<(Category, PathBuf)>) {
    let dir = rel.iter().fold(root.to_path_buf(), |p, part| p.join(part));
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            out.push((Category::Other, entry.path()));
            continue;
        };
        rel.push(name);
        let parts: Vec<&str> = rel.iter().map(String::as_str).collect();
        match classify(layout, &parts) {
            None => {}
            Some(Verdict::Is(category)) => out.push((category, entry.path())),
            Some(Verdict::Descend) => {
                let real_dir = entry.file_type().is_ok_and(|t| t.is_dir());
                if real_dir {
                    collect(layout, root, rel, out);
                } else {
                    out.push((Category::Other, entry.path()));
                }
            }
        }
        rel.pop();
    }
}

/// True for a name that holds a sign-in or secret by its name alone.
fn credential_name(lower: &str) -> bool {
    ["credential", "oauth", "auth", "token", "secret", "account"]
        .iter()
        .any(|w| lower.contains(w))
}

/// The verdict for the entry at `rel` (names from the vendor folder down); `None` skips
/// it (not this agent's data).
fn classify(layout: Layout, rel: &[&str]) -> Option<Verdict> {
    let name = *rel.last()?;
    let lower = name.to_ascii_lowercase();
    if credential_name(&lower) {
        return Some(Verdict::Is(Category::Kept));
    }
    let is = |c| Some(Verdict::Is(c));
    match (layout, rel.len()) {
        (Layout::Claude, 1) => match name {
            "projects" | "plugins" => Some(Verdict::Descend),
            "file-history" => is(Category::Checkpoints),
            "debug" | "shell-snapshots" | "child-logs" => is(Category::Logs),
            "cache" | "paste-cache" => is(Category::Caches),
            "CLAUDE.md" | "skills" | "agents" | "commands" | "rules" | "hooks"
            | "output-styles" | "keybindings.json" | ".claude.json" => is(Category::Kept),
            _ if lower.starts_with("settings")
                || lower.starts_with("remote-settings")
                || lower.starts_with("policy-limits")
                || lower.starts_with("statusline") =>
            {
                is(Category::Kept)
            }
            _ => is(Category::Other),
        },
        // `projects/<folder>`: one folder per working directory.
        (Layout::Claude, 2) if rel[0] == "projects" => Some(Verdict::Descend),
        (Layout::Claude, 3) if rel[0] == "projects" => is(if name == "memory" {
            Category::Kept
        } else {
            Category::Sessions
        }),
        // `plugins/cache` is downloaded copies; the rest says what is installed.
        (Layout::Claude, _) if rel[0] == "plugins" => is(if name == "cache" {
            Category::Caches
        } else {
            Category::Kept
        }),
        (Layout::Codex, 1) => match name {
            "sessions" | "archived_sessions" | "session_index.jsonl" | "history.jsonl" => {
                is(Category::Sessions)
            }
            "log" | "shell_snapshots" => is(Category::Logs),
            "cache" | ".tmp" | "tmp" | "models_cache.json" | "vendor_imports" => {
                is(Category::Caches)
            }
            "memories"
            | "AGENTS.md"
            | "config.toml"
            | "rules"
            | "skills"
            | "hooks.json"
            | "prompts"
            | "plugins"
            | "installation_id"
            | "internal_storage.json" => is(Category::Kept),
            _ if lower.starts_with("..codex-global-state.json.tmp") => is(Category::Caches),
            _ if lower.starts_with("logs_") => is(Category::Logs),
            _ if lower.starts_with("memories_") || lower.starts_with(".codex-global-state") => {
                is(Category::Kept)
            }
            _ => is(Category::Other),
        },
        (Layout::Gemini, 1) => match name {
            // The Gemini app's own folders sit beside Gemini CLI's; not this agent's.
            _ if lower.starts_with("antigravity") => None,
            "tmp" => Some(Verdict::Descend),
            "history" => is(Category::Checkpoints),
            "config"
            | "settings.json"
            | "GEMINI.md"
            | "skills"
            | "extensions"
            | "commands"
            | "agents"
            | "projects.json"
            | "installation_id"
            | "trustedFolders.json" => is(Category::Kept),
            _ => is(Category::Other),
        },
        // `tmp/<project>`: a project folder (or some other tool's folder, read the same way).
        (Layout::Gemini, 2) if rel[0] == "tmp" => Some(Verdict::Descend),
        (Layout::Gemini, 3) if rel[0] == "tmp" => match name {
            "chats" => is(Category::Sessions),
            "logs" | "logs.json" => is(Category::Logs),
            "tool-outputs" => is(Category::Caches),
            _ if lower.starts_with("checkpoint") => is(Category::Checkpoints),
            _ => is(Category::Other),
        },
        (Layout::OpenCode, 1) => match name {
            "storage" => is(Category::Sessions),
            "snapshot" => is(Category::Checkpoints),
            "log" => is(Category::Logs),
            "tool-output" | "bin" | "repos" => is(Category::Caches),
            _ if lower.starts_with("opencode.db") => is(Category::Sessions),
            _ => is(Category::Other),
        },
        _ => is(Category::Other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("yardmaster-data-map-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, bytes: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![b'x'; bytes]).unwrap();
    }

    fn bytes_of(map: &VendorMap, category: Category) -> u64 {
        map.categories
            .iter()
            .find(|c| c.category == category)
            .map_or(0, |c| c.bytes)
    }

    fn files_of(map: &VendorMap, category: Category) -> u64 {
        map.categories
            .iter()
            .find(|c| c.category == category)
            .map_or(0, |c| c.files)
    }

    #[test]
    fn claude_code_files_land_in_their_categories() {
        let home = temp_dir("claude");
        let claude = home.join(".claude");
        let cache = home.join("cache");
        write(&claude.join("projects/-w-app/abc.jsonl"), 100);
        write(&claude.join("projects/-w-app/abc/subagents/x.jsonl"), 100);
        write(&claude.join("projects/-w-app/memory/MEMORY.md"), 100);
        write(&claude.join("file-history/abc/v1"), 100);
        write(&claude.join("debug/abc.txt"), 100);
        write(&claude.join("shell-snapshots/snapshot-1.sh"), 100);
        write(&claude.join("paste-cache/p1"), 100);
        write(&claude.join("plugins/cache/p/x.js"), 100);
        write(&claude.join("plugins/installed_plugins.json"), 100);
        write(&claude.join("CLAUDE.md"), 100);
        write(&claude.join("settings.json"), 100);
        write(&claude.join(".credentials.json"), 100);
        write(&claude.join("skills/s/SKILL.md"), 100);
        write(&claude.join("history.jsonl"), 100);
        write(&cache.join("-w-app/mcp-logs-x/1.jsonl"), 100);
        write(&home.join(".claude.json"), 100);

        let maps = scan(&DataRoots {
            claude: Some(claude),
            claude_cache: Some(cache),
            claude_json: Some(home.join(".claude.json")),
            ..DataRoots::default()
        });
        let [map] = maps.as_slice() else {
            panic!("one vendor expected, got {}", maps.len());
        };
        assert_eq!(map.agent, Agent::ClaudeCode);
        assert_eq!(files_of(map, Category::Sessions), 2);
        assert_eq!(files_of(map, Category::Checkpoints), 1);
        // debug + shell snapshot + MCP logs
        assert_eq!(files_of(map, Category::Logs), 3);
        // paste-cache + plugins/cache
        assert_eq!(files_of(map, Category::Caches), 2);
        assert_eq!(files_of(map, Category::Other), 1);
        // memory, installed plugins, CLAUDE.md, settings, credentials, skill, ~/.claude.json
        assert_eq!(files_of(map, Category::Kept), 7);
        assert_eq!(
            map.total_bytes,
            map.categories.iter().map(|c| c.bytes).sum::<u64>()
        );
        // The Kept category is last.
        assert_eq!(
            map.categories.last().map(|c| c.category),
            Some(Category::Kept)
        );
        let _ = fs::remove_dir_all(home);
    }

    #[test]
    fn codex_gemini_and_opencode_files_land_in_their_categories() {
        let home = temp_dir("others");
        let codex = home.join(".codex");
        write(&codex.join("sessions/2026/12/05/rollout-1.jsonl"), 100);
        write(&codex.join("archived_sessions/r.jsonl"), 100);
        write(&codex.join("log/codex.log"), 100);
        write(&codex.join("logs_2.sqlite"), 100);
        write(&codex.join(".tmp/git-AbC/HEAD"), 100);
        write(&codex.join("..codex-global-state.json.tmp-1-ab"), 100);
        write(&codex.join("memories/m.md"), 100);
        write(&codex.join("auth.json"), 100);
        write(&codex.join("config.toml"), 100);
        write(&codex.join("worktrees/w/f"), 100);

        let gemini = home.join(".gemini");
        write(&gemini.join("tmp/proj/chats/session-1.jsonl"), 100);
        write(&gemini.join("tmp/proj/logs.json"), 100);
        write(&gemini.join("tmp/proj/checkpoint-a.json"), 100);
        write(&gemini.join("tmp/proj/tool-outputs/o"), 100);
        write(&gemini.join("history/h/objects/1"), 100);
        write(&gemini.join("oauth_creds.json"), 100);
        write(&gemini.join("settings.json"), 100);
        write(&gemini.join("antigravity/convo/1"), 100);

        let opencode = home.join("share/opencode");
        let opencode_config = home.join("config/opencode");
        write(&opencode.join("opencode.db"), 100);
        write(&opencode.join("opencode.db-wal"), 100);
        write(&opencode.join("log/1.log"), 100);
        write(&opencode.join("snapshot/s/1"), 100);
        write(&opencode.join("tool-output/t"), 100);
        write(&opencode.join("auth.json"), 100);
        write(&opencode_config.join("opencode.json"), 100);
        write(&opencode_config.join("skills/x/SKILL.md"), 100);

        let maps = scan(&DataRoots {
            codex: Some(codex),
            gemini: Some(gemini),
            opencode: Some(opencode),
            opencode_config: Some(opencode_config),
            ..DataRoots::default()
        });
        assert_eq!(maps.len(), 3);
        let find = |agent: &Agent| maps.iter().find(|m| &m.agent == agent).unwrap();

        let codex = find(&Agent::Codex);
        assert_eq!(files_of(codex, Category::Sessions), 2);
        assert_eq!(files_of(codex, Category::Logs), 2);
        assert_eq!(files_of(codex, Category::Caches), 2);
        assert_eq!(files_of(codex, Category::Kept), 3);
        assert_eq!(files_of(codex, Category::Other), 1);

        let gemini = find(&Agent::GeminiCli);
        assert_eq!(files_of(gemini, Category::Sessions), 1);
        assert_eq!(files_of(gemini, Category::Logs), 1);
        assert_eq!(files_of(gemini, Category::Checkpoints), 2);
        assert_eq!(files_of(gemini, Category::Caches), 1);
        // sign-in and settings; the Antigravity folder is not Gemini CLI's
        assert_eq!(files_of(gemini, Category::Kept), 2);
        assert_eq!(files_of(gemini, Category::Other), 0);

        let opencode = find(&Agent::OpenCode);
        assert_eq!(files_of(opencode, Category::Sessions), 2);
        assert_eq!(files_of(opencode, Category::Logs), 1);
        assert_eq!(files_of(opencode, Category::Checkpoints), 1);
        assert_eq!(files_of(opencode, Category::Caches), 1);
        // auth.json plus the whole configuration folder
        assert_eq!(files_of(opencode, Category::Kept), 3);
        assert!(bytes_of(opencode, Category::Kept) > 0);
        let _ = fs::remove_dir_all(home);
    }

    #[test]
    fn missing_folders_are_left_out() {
        let home = temp_dir("missing");
        let maps = scan(&DataRoots {
            claude: Some(home.join("nope")),
            ..DataRoots::default()
        });
        assert!(maps.is_empty());
        let _ = fs::remove_dir_all(home);
    }

    #[test]
    fn credential_names_are_kept_at_any_depth() {
        assert_eq!(
            classify(Layout::Codex, &["mcp-oauth-locks"]),
            Some(Verdict::Is(Category::Kept))
        );
        assert_eq!(
            classify(Layout::Claude, &["projects", "p", "memory"]),
            Some(Verdict::Is(Category::Kept))
        );
        assert_eq!(
            classify(Layout::Claude, &["projects", "p", "s.jsonl"]),
            Some(Verdict::Is(Category::Sessions))
        );
    }

    #[test]
    fn prune_kinds_map_to_categories() {
        assert_eq!(category_of(ItemKind::Session), Some(Category::Sessions));
        assert_eq!(category_of(ItemKind::McpLogs), Some(Category::Logs));
        assert_eq!(category_of(ItemKind::TempFile), Some(Category::Caches));
        assert_eq!(category_of(ItemKind::Worktree), None);
    }
}
