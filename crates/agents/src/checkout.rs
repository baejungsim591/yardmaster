//! The git worktree a session works in, when its folder is a linked worktree.
//!
//! A linked worktree has a `.git` *file* (`gitdir: <repo>/.git/worktrees/<name>`)
//! instead of a `.git` directory. The repository is three levels above that gitdir,
//! the branch is in `<gitdir>/HEAD`. Only the session's folder and its parents are
//! looked at; no git command runs.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// A linked git worktree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worktree {
    /// The worktree's root (the folder holding the `.git` file).
    pub path: PathBuf,
    /// The repository it belongs to.
    pub repo: PathBuf,
    /// The checked-out branch, when `HEAD` names one.
    pub branch: Option<String>,
}

/// How many parent folders are checked above `dir`.
const MAX_UP: usize = 12;

/// The linked worktree containing `dir`, if any.
#[must_use]
pub fn worktree_of(dir: &Path) -> Option<Worktree> {
    let mut current = Some(dir);
    for _ in 0..=MAX_UP {
        let here = current?;
        let dot_git = here.join(".git");
        if let Ok(meta) = fs::metadata(&dot_git) {
            if meta.is_dir() {
                return None; // the main checkout
            }
            if meta.is_file() {
                let text = fs::read_to_string(&dot_git).ok()?;
                let gitdir = parse_gitdir(&text, here)?;
                return Some(Worktree {
                    path: here.to_path_buf(),
                    repo: repo_of(&gitdir)?,
                    branch: branch_of(&gitdir),
                });
            }
        }
        current = here.parent();
    }
    None
}

/// `gitdir: /repo/.git/worktrees/name` (absolute or relative to the worktree).
fn parse_gitdir(text: &str, worktree: &Path) -> Option<PathBuf> {
    let rest = text.lines().next()?.trim().strip_prefix("gitdir:")?.trim();
    if rest.is_empty() {
        return None;
    }
    let path = Path::new(rest);
    Some(if path.is_absolute() {
        path.to_path_buf()
    } else {
        worktree.join(path)
    })
}

/// `<repo>/.git/worktrees/<name>` → `<repo>`.
fn repo_of(gitdir: &Path) -> Option<PathBuf> {
    let worktrees = gitdir.parent()?;
    if worktrees.file_name()?.to_str()? != "worktrees" {
        return None;
    }
    let dot_git = worktrees.parent()?;
    if dot_git.file_name()?.to_str()? != ".git" {
        return None;
    }
    dot_git.parent().map(Path::to_path_buf)
}

/// `ref: refs/heads/feature/x` → `feature/x`; a detached `HEAD` is `None`.
fn branch_of(gitdir: &Path) -> Option<String> {
    let head = fs::read_to_string(gitdir.join("HEAD")).ok()?;
    let name = head
        .trim()
        .strip_prefix("ref:")?
        .trim()
        .strip_prefix("refs/heads/")?;
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_linked_worktree_from_a_subfolder() {
        let dir = std::env::temp_dir().join(format!("yardmaster-checkout-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let repo = dir.join("repo");
        let gitdir = repo.join(".git/worktrees/feature");
        fs::create_dir_all(&gitdir).unwrap();
        fs::write(gitdir.join("HEAD"), "ref: refs/heads/feature/x\n").unwrap();
        let wt = dir.join("repo/.claude/worktrees/feature");
        fs::create_dir_all(wt.join("src")).unwrap();
        fs::write(wt.join(".git"), format!("gitdir: {}\n", gitdir.display())).unwrap();

        let found = worktree_of(&wt.join("src")).unwrap();
        assert_eq!(found.path, wt);
        assert_eq!(found.repo, repo);
        assert_eq!(found.branch.as_deref(), Some("feature/x"));

        fs::write(gitdir.join("HEAD"), "0123456789abcdef\n").unwrap();
        assert_eq!(worktree_of(&wt).unwrap().branch, None);

        // The main checkout has a `.git` directory: not a worktree.
        fs::create_dir_all(repo.join("src")).unwrap();
        assert_eq!(worktree_of(&repo.join("src")), None);
        assert_eq!(worktree_of(&dir), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_gitdir_lines() {
        assert_eq!(
            parse_gitdir("gitdir: /r/.git/worktrees/a\n", Path::new("/w")),
            Some(PathBuf::from("/r/.git/worktrees/a"))
        );
        assert_eq!(
            parse_gitdir("gitdir: ../.git/worktrees/a", Path::new("/w")),
            Some(PathBuf::from("/w/../.git/worktrees/a"))
        );
        assert_eq!(parse_gitdir("nope", Path::new("/w")), None);
        assert_eq!(
            repo_of(Path::new("/r/.git/worktrees/a")),
            Some(PathBuf::from("/r"))
        );
        assert_eq!(repo_of(Path::new("/r/.git/modules/a")), None);
    }
}
