//! File-based git inspection: branch, detached HEAD, linked worktrees.
//!
//! No `git` subprocess is spawned; everything is read from `.git`, `HEAD`, and
//! `commondir`, which is cheap enough to run on every poll. Adapted from portman
//! `Core/GitInspector.swift` (MIT) with the worktree-vs-submodule distinction from
//! WhatThePort `ProjectResolver.swift` (MIT-claimed) and portless `auto.ts` (Apache-2.0).

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Where `HEAD` points.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "value")]
pub enum Head {
    /// Checked-out branch name.
    Branch(String),
    /// Detached at this commit (first 7 hex characters).
    Detached(String),
    /// `HEAD` could not be read.
    Unknown,
}

/// A linked worktree (`git worktree add`), as opposed to the main checkout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeInfo {
    /// Directory name of the worktree checkout.
    pub name: String,
    /// Root of the main checkout that owns the shared `.git`, when resolvable.
    pub main_root: Option<PathBuf>,
    /// The worktree lives in a directory an AI agent or agent manager creates.
    pub agent_managed: bool,
    /// The linked gitdir no longer exists (worktree pruned while the process runs).
    pub gitdir_missing: bool,
}

/// Git facts about a checkout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitInfo {
    /// Directory containing `.git` (a directory or a file).
    pub repo_root: PathBuf,
    /// Per-checkout git directory (`.git`, or `<common>/worktrees/<name>` for a linked
    /// worktree).
    pub git_dir: PathBuf,
    /// Shared git directory; equals `git_dir` outside worktrees.
    pub common_dir: PathBuf,
    /// Current `HEAD`.
    pub head: Head,
    /// Present for linked worktrees only.
    pub worktree: Option<WorktreeInfo>,
}

impl GitInfo {
    /// Branch name when on a branch.
    #[must_use]
    pub fn branch(&self) -> Option<&str> {
        match &self.head {
            Head::Branch(b) => Some(b),
            _ => None,
        }
    }
}

/// Path fragments that identify agent-created worktrees (heuristic, keep extending).
const AGENT_WORKTREE_MARKERS: &[&str] = &[
    "/.claude/worktrees/",
    "/.claude/workspaces/",
    "/claude/workspaces/",
    "/.codex/workspaces/",
    "/codex/workspaces/",
    "/conductor/workspaces/",
    "/.worktrees/",
];

/// Read git facts for a directory that contains `.git`.
///
/// Returns `None` if `repo_root/.git` is neither a directory nor a readable `gitdir:`
/// pointer file.
#[must_use]
pub fn read_repo(repo_root: &Path) -> Option<GitInfo> {
    let dot_git = repo_root.join(".git");
    let meta = std::fs::symlink_metadata(&dot_git).ok()?;

    if meta.is_dir() {
        let head = read_head(&dot_git);
        return Some(GitInfo {
            repo_root: repo_root.to_path_buf(),
            git_dir: dot_git.clone(),
            common_dir: dot_git,
            head,
            worktree: None,
        });
    }
    if !meta.is_file() {
        return None;
    }

    let git_dir = parse_gitdir_file(&dot_git, repo_root)?;
    let gitdir_missing = !git_dir.is_dir();
    let is_worktree = is_worktree_gitdir(&git_dir);
    let common_dir = read_commondir(&git_dir).unwrap_or_else(|| git_dir.clone());
    let head = read_head(&git_dir);

    let worktree = is_worktree.then(|| WorktreeInfo {
        name: repo_root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        main_root: common_dir.parent().map(Path::to_path_buf),
        agent_managed: is_agent_managed(repo_root),
        gitdir_missing,
    });

    Some(GitInfo {
        repo_root: repo_root.to_path_buf(),
        git_dir,
        common_dir,
        head,
        worktree,
    })
}

fn parse_gitdir_file(dot_git: &Path, repo_root: &Path) -> Option<PathBuf> {
    let text = read_small(dot_git)?;
    let line = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("gitdir:"))?;
    let raw = line.trim().replace('\\', "/");
    let path = PathBuf::from(raw);
    let absolute = if path.is_absolute() {
        path
    } else {
        repo_root.join(path)
    };
    Some(normalize(&absolute))
}

fn read_commondir(git_dir: &Path) -> Option<PathBuf> {
    let text = read_small(&git_dir.join("commondir"))?;
    let raw = text.trim().replace('\\', "/");
    let path = PathBuf::from(raw);
    let absolute = if path.is_absolute() {
        path
    } else {
        git_dir.join(path)
    };
    Some(normalize(&absolute))
}

fn read_head(git_dir: &Path) -> Head {
    let Some(text) = read_small(&git_dir.join("HEAD")) else {
        return Head::Unknown;
    };
    parse_head(&text)
}

fn parse_head(text: &str) -> Head {
    let line = text.lines().next().unwrap_or("").trim();
    if let Some(branch) = line.strip_prefix("ref: refs/heads/") {
        return Head::Branch(branch.to_owned());
    }
    if line.len() >= 7 && line.chars().all(|c| c.is_ascii_hexdigit()) {
        return Head::Detached(line[..7].to_owned());
    }
    Head::Unknown
}

/// `<common>/.git/worktrees/<name>` is a linked worktree; `.git/modules/<name>` is a
/// submodule and must not be reported as one.
fn is_worktree_gitdir(git_dir: &Path) -> bool {
    let parts: Vec<&str> = git_dir
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => s.to_str(),
            _ => None,
        })
        .collect();
    parts.len() >= 2 && parts[parts.len() - 2] == "worktrees"
}

fn is_agent_managed(path: &Path) -> bool {
    let text = format!("{}/", path.to_string_lossy().replace('\\', "/"));
    AGENT_WORKTREE_MARKERS.iter().any(|m| text.contains(m))
}

fn read_small(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() > 4096 {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// Lexically fold `.` and `..` without touching the filesystem (the target may be gone).
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, content: &str) {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(path, content).expect("write");
    }

    #[test]
    fn parses_branch_and_detached_heads() {
        assert_eq!(
            parse_head("ref: refs/heads/feature/x\n"),
            Head::Branch("feature/x".into())
        );
        assert_eq!(
            parse_head("0123456789abcdef0123456789abcdef01234567"),
            Head::Detached("0123456".into())
        );
        assert_eq!(parse_head("garbage"), Head::Unknown);
    }

    #[test]
    fn plain_repository() {
        let dir = tempfile::tempdir().expect("tmp");
        write(&dir.path().join(".git/HEAD"), "ref: refs/heads/main\n");
        let info = read_repo(dir.path()).expect("repo");
        assert_eq!(info.branch(), Some("main"));
        assert!(info.worktree.is_none());
        assert_eq!(info.common_dir, dir.path().join(".git"));
    }

    #[test]
    fn linked_worktree_with_relative_gitdir() {
        let dir = tempfile::tempdir().expect("tmp");
        let main = dir.path().join("repo");
        let wt = dir.path().join("repo-wt");
        write(&main.join(".git/HEAD"), "ref: refs/heads/main\n");
        write(
            &main.join(".git/worktrees/repo-wt/HEAD"),
            "ref: refs/heads/feature\n",
        );
        write(&main.join(".git/worktrees/repo-wt/commondir"), "../..\n");
        write(&wt.join(".git"), "gitdir: ../repo/.git/worktrees/repo-wt\n");

        let info = read_repo(&wt).expect("worktree");
        assert_eq!(info.branch(), Some("feature"));
        let worktree = info.worktree.expect("linked worktree");
        assert_eq!(worktree.name, "repo-wt");
        assert_eq!(worktree.main_root.as_deref(), Some(main.as_path()));
        assert!(!worktree.gitdir_missing);
        assert!(!worktree.agent_managed);
    }

    #[test]
    fn submodule_is_not_a_worktree() {
        let dir = tempfile::tempdir().expect("tmp");
        let sub = dir.path().join("repo/lib");
        write(
            &dir.path().join("repo/.git/modules/lib/HEAD"),
            "ref: refs/heads/dev\n",
        );
        write(&sub.join(".git"), "gitdir: ../.git/modules/lib\n");
        let info = read_repo(&sub).expect("submodule");
        assert_eq!(info.branch(), Some("dev"));
        assert!(info.worktree.is_none());
    }

    #[test]
    fn pruned_worktree_is_flagged() {
        let dir = tempfile::tempdir().expect("tmp");
        let wt = dir.path().join(".claude/worktrees/task-1");
        write(
            &wt.join(".git"),
            "gitdir: /nonexistent/.git/worktrees/task-1\n",
        );
        let info = read_repo(&wt).expect("worktree");
        let worktree = info.worktree.expect("linked");
        assert!(worktree.gitdir_missing);
        assert!(worktree.agent_managed);
        assert_eq!(info.head, Head::Unknown);
    }
}
