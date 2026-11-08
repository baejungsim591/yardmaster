//! Caches: logs and temporary files agents leave behind, as Reclaim candidates.
//!
//! Only what nothing reads again is offered. Caches an agent refills on its next start
//! (Codex's plugin and marketplace copies, catalog caches) are left alone: the space
//! would come straight back. Each kind has one place and one name shape:
//!
//! | Kind | Where | Shape |
//! |---|---|---|
//! | debug log | Claude Code `debug/` | `<id>.txt` |
//! | shell snapshot | Claude Code `shell-snapshots/` | `snapshot-<shell>-<ms>-<random>.sh` |
//! | MCP logs | Claude Code's cache folder | `<project>/mcp-logs-<server>/<file>.jsonl` or `.txt` |
//! | temporary clone | Codex `.tmp/` | `git-<random>` |
//! | temporary file | Codex's folder | `..codex-global-state.json.tmp-<ms>-<uuid>` |
//!
//! Finding them reads directory listings only; moving them goes through
//! [`prune`](crate::prune) like everything else.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use yardmaster_core::Agent;

use crate::claude::is_plain_name;
use crate::fsutil::{modified_ms, subdirs, tree_bytes, tree_modified_ms};
use crate::model::Session;
use crate::prune::{Candidate, ItemKind, Roots, RECENT_WRITE_MS};

const SNAPSHOT_PREFIX: &str = "snapshot-";
const MCP_LOGS_PREFIX: &str = "mcp-logs-";
const TEMP_CLONE_PREFIX: &str = "git-";
/// Codex writes `.codex-global-state.json` through a temporary file; an interrupted
/// write leaves this behind. Only this file's temporaries are offered: a temporary of
/// a credentials file is never matched.
const TEMP_FILE_PREFIX: &str = "..codex-global-state.json.tmp-";

/// The agent whose folder holds `kind`, for cache kinds.
pub(crate) fn agent_of(kind: ItemKind) -> Option<Agent> {
    match kind {
        ItemKind::DebugLog | ItemKind::ShellSnapshot | ItemKind::McpLogs => Some(Agent::ClaudeCode),
        ItemKind::TempClone | ItemKind::TempFile => Some(Agent::Codex),
        ItemKind::Session | ItemKind::Worktree => None,
    }
}

/// Whether `parts` (relative to the kind's root) has the shape of `kind` named `id`.
pub(crate) fn is_shape(kind: ItemKind, parts: &[&str], id: &str) -> bool {
    match (kind, parts) {
        (ItemKind::DebugLog, ["debug", name]) => is_plain_name(id) && *name == format!("{id}.txt"),
        (ItemKind::ShellSnapshot, ["shell-snapshots", name]) => {
            *name == id && is_snapshot_name(name)
        }
        (ItemKind::McpLogs, [project, dir, file]) => {
            id == format!("{project}/{dir}")
                && is_plain_name(project)
                && is_mcp_logs_dir(dir)
                && is_log_file(file)
        }
        (ItemKind::TempClone, [".tmp", name]) => *name == id && is_temp_clone(name),
        (ItemKind::TempFile, [name]) => *name == id && is_temp_file(name),
        _ => false,
    }
}

fn is_snapshot_name(name: &str) -> bool {
    is_plain_name(name)
        && name.len() > SNAPSHOT_PREFIX.len() + 3
        && name.starts_with(SNAPSHOT_PREFIX)
        && Path::new(name).extension().is_some_and(|e| e == "sh")
}

fn is_mcp_logs_dir(name: &str) -> bool {
    is_plain_name(name) && name.len() > MCP_LOGS_PREFIX.len() && name.starts_with(MCP_LOGS_PREFIX)
}

fn is_log_file(name: &str) -> bool {
    is_plain_name(name)
        && Path::new(name)
            .extension()
            .is_some_and(|e| e == "jsonl" || e == "txt")
}

fn is_temp_clone(name: &str) -> bool {
    name.strip_prefix(TEMP_CLONE_PREFIX).is_some_and(|rest| {
        (1..=32).contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_alphanumeric())
    })
}

fn is_temp_file(name: &str) -> bool {
    name.strip_prefix(TEMP_FILE_PREFIX).is_some_and(|rest| {
        !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
    })
}

/// `snapshot-zsh-1791025974505-jgin8z.sh` → when it was taken (milliseconds).
fn snapshot_ms(name: &str) -> Option<u64> {
    let body = name.strip_prefix(SNAPSHOT_PREFIX)?.strip_suffix(".sh")?;
    let mut parts = body.split('-');
    let _shell = parts.next()?;
    parts.next()?.parse().ok()
}

/// A Claude Code session captures its shell when it starts. A snapshot may be in use
/// when a running session started no more than [`RECENT_WRITE_MS`] before it was taken
/// (or later), or when a running session's start is unknown.
pub(crate) fn snapshot_in_use(name: &str, claude: &[(Option<u64>, Option<PathBuf>)]) -> bool {
    if claude.is_empty() {
        return false;
    }
    let Some(ms) = snapshot_ms(name) else {
        return true;
    };
    claude
        .iter()
        .any(|(start, _)| start.is_none_or(|s| ms.saturating_add(RECENT_WRITE_MS) >= s))
}

/// MCP logs are in use while a Claude Code session runs in their project (or in a
/// folder that is unknown).
pub(crate) fn mcp_logs_in_use(id: &str, claude: &[(Option<u64>, Option<PathBuf>)]) -> bool {
    let project = id.split('/').next().unwrap_or_default();
    claude.iter().any(|(_, cwd)| {
        cwd.as_deref()
            .is_none_or(|c| project_dir_name(c) == project)
    })
}

/// Claude Code names a project's folders after its path, every character that is not
/// an ASCII letter or digit replaced by `-` (`/Users/me/app` → `-Users-me-app`).
fn project_dir_name(cwd: &Path) -> String {
    cwd.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// Every cache item under `roots`. `sessions` name the project folder of MCP logs.
pub(crate) fn find(roots: &Roots, sessions: &[Session]) -> Vec<Candidate> {
    let mut out = Vec::new();
    if let Some(root) = &roots.claude {
        claude_files(root, &mut out);
    }
    if let Some(cache) = &roots.claude_cache {
        let projects: HashMap<String, &Path> = sessions
            .iter()
            .filter(|s| s.agent == Agent::ClaudeCode)
            .filter_map(|s| s.cwd.as_deref())
            .map(|c| (project_dir_name(c), c))
            .collect();
        mcp_logs(cache, &projects, &mut out);
    }
    if let Some(root) = &roots.codex {
        codex_leftovers(root, &mut out);
    }
    out
}

fn claude_files(root: &Path, out: &mut Vec<Candidate>) {
    for path in regular_files(&root.join("debug")) {
        let Some(name) = file_name(&path) else {
            continue;
        };
        let Some(id) = name.strip_suffix(".txt").filter(|id| is_plain_name(id)) else {
            continue;
        };
        let short: String = id.chars().take(8).collect();
        out.push(file_candidate(
            ItemKind::DebugLog,
            Agent::ClaudeCode,
            id,
            format!("Debug log {short}"),
            root,
            path.clone(),
        ));
    }
    for path in regular_files(&root.join("shell-snapshots")) {
        let Some(name) = file_name(&path).filter(|n| is_snapshot_name(n)) else {
            continue;
        };
        let shell = name
            .strip_prefix(SNAPSHOT_PREFIX)
            .and_then(|b| b.split('-').next())
            .unwrap_or("shell");
        out.push(file_candidate(
            ItemKind::ShellSnapshot,
            Agent::ClaudeCode,
            &name,
            format!("Shell snapshot ({shell})"),
            root,
            path.clone(),
        ));
    }
}

fn mcp_logs(cache: &Path, projects: &HashMap<String, &Path>, out: &mut Vec<Candidate>) {
    for project_dir in subdirs(cache).unwrap_or_default() {
        let Some(project) = file_name(&project_dir).filter(|n| is_plain_name(n)) else {
            continue;
        };
        for logs in subdirs(&project_dir).unwrap_or_default() {
            let Some(dir) = file_name(&logs).filter(|n| is_mcp_logs_dir(n)) else {
                continue;
            };
            let files: Vec<PathBuf> = regular_files(&logs)
                .into_iter()
                .filter(|f| file_name(f).is_some_and(|n| is_log_file(&n)))
                .collect();
            if files.is_empty() {
                continue;
            }
            let server = &dir[MCP_LOGS_PREFIX.len()..];
            out.push(Candidate {
                kind: ItemKind::McpLogs,
                agent: Agent::ClaudeCode,
                id: format!("{project}/{dir}"),
                title: Some(format!("{server} MCP logs")),
                cwd: projects.get(&project).map(|p| p.to_path_buf()),
                modified_ms: files.iter().filter_map(|f| modified_ms(f)).max(),
                bytes: files
                    .iter()
                    .map(|f| tree_bytes(f))
                    .fold(0, u64::saturating_add),
                root: Some(cache.to_path_buf()),
                paths: files,
            });
        }
    }
}

fn codex_leftovers(root: &Path, out: &mut Vec<Candidate>) {
    for dir in subdirs(&root.join(".tmp")).unwrap_or_default() {
        let Some(name) = file_name(&dir).filter(|n| is_temp_clone(n)) else {
            continue;
        };
        out.push(Candidate {
            kind: ItemKind::TempClone,
            agent: Agent::Codex,
            id: name,
            title: Some("Temporary git clone".to_owned()),
            cwd: None,
            modified_ms: tree_modified_ms(&dir),
            bytes: tree_bytes(&dir),
            root: Some(root.to_path_buf()),
            paths: vec![dir],
        });
    }
    for path in regular_files(root) {
        let Some(name) = file_name(&path).filter(|n| is_temp_file(n)) else {
            continue;
        };
        out.push(file_candidate(
            ItemKind::TempFile,
            Agent::Codex,
            &name,
            "Interrupted write of .codex-global-state.json".to_owned(),
            root,
            path.clone(),
        ));
    }
}

fn file_candidate(
    kind: ItemKind,
    agent: Agent,
    id: &str,
    title: String,
    root: &Path,
    path: PathBuf,
) -> Candidate {
    Candidate {
        kind,
        agent,
        id: id.to_owned(),
        title: Some(title),
        cwd: None,
        modified_ms: modified_ms(&path),
        bytes: tree_bytes(&path),
        root: Some(root.to_path_buf()),
        paths: vec![path],
    }
}

/// Regular files directly inside `dir` (links skipped), sorted.
fn regular_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .collect();
    out.sort();
    out
}

fn file_name(path: &Path) -> Option<String> {
    path.file_name()?.to_str().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: u64 = 60 * 60 * 1000;

    #[test]
    fn shapes_are_exact() {
        let ok = |kind, rel: &str, id| {
            let parts: Vec<&str> = rel.split('/').collect();
            is_shape(kind, &parts, id)
        };
        assert!(ok(ItemKind::DebugLog, "debug/abc-1.txt", "abc-1"));
        assert!(!ok(ItemKind::DebugLog, "debug/abc-1.txt", "abc-2"));
        assert!(!ok(ItemKind::DebugLog, "debug/latest", "latest"));
        let snap = "snapshot-zsh-1791025974505-jgin8z.sh";
        assert!(ok(
            ItemKind::ShellSnapshot,
            &format!("shell-snapshots/{snap}"),
            snap
        ));
        assert!(!ok(
            ItemKind::ShellSnapshot,
            "shell-snapshots/notes.sh",
            "notes.sh"
        ));
        assert!(ok(
            ItemKind::McpLogs,
            "-Users-me-app/mcp-logs-github/2026-09-26T13-09-11-093Z.jsonl",
            "-Users-me-app/mcp-logs-github"
        ));
        assert!(!ok(
            ItemKind::McpLogs,
            "-Users-me-app/mcp-logs-github/config.json",
            "-Users-me-app/mcp-logs-github"
        ));
        assert!(!ok(
            ItemKind::McpLogs,
            "-Users-me-app/other/x.jsonl",
            "-Users-me-app/other"
        ));
        assert!(ok(ItemKind::TempClone, ".tmp/git-3DYCjD", "git-3DYCjD"));
        assert!(!ok(ItemKind::TempClone, ".tmp/plugins", "plugins"));
        assert!(!ok(ItemKind::TempClone, ".tmp/git-a.b", "git-a.b"));
        let tmp = "..codex-global-state.json.tmp-1784561465452-1911d883-8959";
        assert!(ok(ItemKind::TempFile, tmp, tmp));
        assert!(!ok(
            ItemKind::TempFile,
            ".auth.json.tmp-123",
            ".auth.json.tmp-123"
        ));
        assert!(!ok(
            ItemKind::TempFile,
            "..codex-global-state.json",
            "..codex-global-state.json"
        ));
    }

    #[test]
    fn snapshots_of_running_sessions_stay() {
        let snap = |ms: u64| format!("snapshot-zsh-{ms}-abc.sh");
        let start = 100 * HOUR;
        let running = [(Some(start), None)];
        assert!(!snapshot_in_use(&snap(start), &[]), "nothing runs");
        assert!(
            snapshot_in_use(&snap(start + 1000), &running),
            "taken at its start"
        );
        assert!(snapshot_in_use(&snap(start - 60_000), &running), "slack");
        assert!(
            !snapshot_in_use(&snap(start - 2 * HOUR), &running),
            "older session"
        );
        assert!(
            snapshot_in_use(&snap(start - 2 * HOUR), &[(None, None)]),
            "unknown start"
        );
        assert!(snapshot_in_use("snapshot-zsh-x.sh", &running), "unparsable");
    }

    #[test]
    fn mcp_logs_of_running_projects_stay() {
        let running = [(None, Some(PathBuf::from("/Users/me/my.app")))];
        assert!(mcp_logs_in_use("-Users-me-my-app/mcp-logs-x", &running));
        assert!(!mcp_logs_in_use("-Users-me-other/mcp-logs-x", &running));
        assert!(mcp_logs_in_use(
            "-Users-me-other/mcp-logs-x",
            &[(None, None)]
        ));
        assert!(!mcp_logs_in_use("-Users-me-other/mcp-logs-x", &[]));
    }

    #[test]
    fn finds_only_known_leftovers() {
        let dir = std::env::temp_dir().join(format!("yardmaster-caches-{}", std::process::id()));
        let claude = dir.join("claude");
        let cache = dir.join("cache");
        let codex = dir.join("codex");
        let write = |p: PathBuf, text: &str| {
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        };
        write(claude.join("debug/abc.txt"), "log");
        write(claude.join("shell-snapshots/snapshot-bash-1-x.sh"), "env");
        write(claude.join("settings.json"), "{}");
        write(cache.join("-w-app/mcp-logs-github/1.jsonl"), "12");
        write(cache.join("-w-app/mcp-logs-github/2.txt"), "345");
        write(cache.join("-w-app/mcp-logs-empty/notes.md"), "x");
        write(codex.join(".tmp/git-AbC123/HEAD"), "ref");
        write(codex.join(".tmp/plugins/x"), "keep");
        write(codex.join("..codex-global-state.json.tmp-12-ab"), "{}");
        write(codex.join("auth.json"), "{}");
        let roots = Roots {
            claude: Some(claude),
            claude_cache: Some(cache),
            codex: Some(codex),
            gemini: None,
            ..Roots::default()
        };
        let mut session = Session::new(Agent::ClaudeCode, "s".into(), PathBuf::from("/x"));
        session.cwd = Some(PathBuf::from("/w/app"));
        let found = find(&roots, &[session]);
        let kinds: Vec<ItemKind> = found.iter().map(|c| c.kind).collect();
        assert_eq!(
            kinds,
            [
                ItemKind::DebugLog,
                ItemKind::ShellSnapshot,
                ItemKind::McpLogs,
                ItemKind::TempClone,
                ItemKind::TempFile
            ]
        );
        let logs = &found[2];
        assert_eq!(logs.id, "-w-app/mcp-logs-github");
        assert_eq!(logs.bytes, 5);
        assert_eq!(logs.paths.len(), 2);
        assert_eq!(logs.cwd.as_deref(), Some(Path::new("/w/app")));
        assert_eq!(logs.title.as_deref(), Some("github MCP logs"));
        fs::remove_dir_all(dir).unwrap();
    }
}
