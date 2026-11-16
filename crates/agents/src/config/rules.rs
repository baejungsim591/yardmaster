//! Rule files: the instructions each agent loads from the user's folder and from a
//! project. Reading them is enough to say how big they are and whether the ones
//! different agents read for the same folder still agree.
//!
//! | Kind | User level | Project |
//! |---|---|---|
//! | `CLAUDE.md` | `~/.claude/CLAUDE.md` | `CLAUDE.md`, `.claude/CLAUDE.md` |
//! | `CLAUDE.local.md` | | `CLAUDE.local.md` |
//! | `.claude/rules` | `~/.claude/rules/*.md` | `.claude/rules/*.md` |
//! | `AGENTS.md` | `~/.codex/AGENTS.md`, `~/.config/opencode/AGENTS.md`, `~/.pi/agent/AGENTS.md`, `~/.kimi-code/AGENTS.md` | `AGENTS.md` |
//! | `GEMINI.md` | `~/.gemini/GEMINI.md` | `GEMINI.md` |
//! | `QWEN.md` | `~/.qwen/QWEN.md` | `QWEN.md` |
//! | `.cursor/rules` | | `.cursor/rules/*.mdc` |
//! | `.cursorrules` | | `.cursorrules` |
//!
//! Drift is checked between `CLAUDE.md` and `AGENTS.md`, between `GEMINI.md` and
//! `AGENTS.md`, and between `QWEN.md` and `AGENTS.md`, wherever both exist for the same folder (at user level, against the
//! first `AGENTS.md` found: Codex's, else OpenCode's, Pi's, Kimi Code's).
//!
//! Pi, Qwen Code, and Kimi Code read a project's `AGENTS.md`; Pi also reads a
//! project's `CLAUDE.md`. Antigravity has no rule files here.
//!
//! A project's `AGENTS.md` is read by every agent that reads that file name; a
//! user-level one only by the agent whose folder it is in. OpenCode's own fallback to
//! `CLAUDE.md` is not modelled: it applies to one version only and only when there is
//! no `AGENTS.md`, so it never decides which rules apply once an `AGENTS.md` exists.

use std::fs;
use std::path::{Path, PathBuf};

use yardmaster_core::Agent;

use super::budget::{estimate_tokens, reach_of};
use super::{ConfigRoots, Drift, DriftState, Inventory, RuleFile, RuleKind, RuleReach, Scope};
use crate::fsutil::{files_with_ext, modified_ms};

/// Read every rule file under the roots and in the projects.
pub(super) fn read(roots: &ConfigRoots, projects: &[PathBuf], inv: &mut Inventory) {
    let mut user = user_files(roots);
    inv.drift.extend(drift_in(&user, None));
    set_reach(&mut user, projects);
    inv.rules.extend(user);
    for project in projects {
        let mut files = project_files(project);
        inv.drift.extend(drift_in(&files, Some(project)));
        set_reach(&mut files, projects);
        inv.rules.extend(files);
    }
}

/// Fill in which sessions load each file, now that the list of projects is known.
fn set_reach(files: &mut [RuleFile], projects: &[PathBuf]) {
    for file in files {
        file.reach = reach_of(file.scope, file.project.as_deref(), projects);
    }
}

fn user_files(roots: &ConfigRoots) -> Vec<RuleFile> {
    let mut out = Vec::new();
    if let Some(claude) = roots.claude.as_deref() {
        // `RuleKind::ClaudeMd` lists Pi as a reader of project files; the user-level
        // one in Claude Code's folder is Claude Code's alone.
        if let Some(mut file) = rule_file(
            RuleKind::ClaudeMd,
            Scope::User,
            None,
            claude.join("CLAUDE.md"),
        ) {
            file.readers = vec![Agent::ClaudeCode];
            out.push(file);
        }
        push_dir(
            &mut out,
            RuleKind::ClaudeRule,
            Scope::User,
            None,
            &claude.join("rules"),
            "md",
        );
    }
    if let Some(codex) = roots.codex.as_deref() {
        push_user_agents_md(&mut out, codex.join("AGENTS.md"), Agent::Codex);
    }
    if let Some(gemini) = roots.gemini.as_deref() {
        push_file(
            &mut out,
            RuleKind::GeminiMd,
            Scope::User,
            None,
            gemini.join("GEMINI.md"),
        );
    }
    if let Some(opencode) = roots.opencode.as_deref() {
        push_user_agents_md(&mut out, opencode.join("AGENTS.md"), Agent::OpenCode);
    }
    if let Some(pi) = roots.pi.as_deref() {
        push_user_agents_md(&mut out, pi.join("AGENTS.md"), Agent::Pi);
    }
    if let Some(qwen) = roots.qwen.as_deref() {
        push_file(
            &mut out,
            RuleKind::QwenMd,
            Scope::User,
            None,
            qwen.join("QWEN.md"),
        );
    }
    if let Some(kimi) = roots.kimi.as_deref() {
        push_user_agents_md(&mut out, kimi.join("AGENTS.md"), Agent::KimiCode);
    }
    out
}

/// A user-level `AGENTS.md`: only the agent whose folder it is in reads it, unlike a
/// project's, which every agent that reads `AGENTS.md` loads.
fn push_user_agents_md(out: &mut Vec<RuleFile>, path: PathBuf, reader: Agent) {
    if let Some(mut file) = rule_file(RuleKind::AgentsMd, Scope::User, None, path) {
        file.readers = vec![reader];
        out.push(file);
    }
}

fn project_files(project: &Path) -> Vec<RuleFile> {
    const FILES: [(RuleKind, Scope, &str); 7] = [
        (RuleKind::ClaudeMd, Scope::Project, "CLAUDE.md"),
        (RuleKind::ClaudeMd, Scope::Project, ".claude/CLAUDE.md"),
        (RuleKind::ClaudeLocalMd, Scope::Local, "CLAUDE.local.md"),
        (RuleKind::AgentsMd, Scope::Project, "AGENTS.md"),
        (RuleKind::GeminiMd, Scope::Project, "GEMINI.md"),
        (RuleKind::QwenMd, Scope::Project, "QWEN.md"),
        (RuleKind::Cursorrules, Scope::Project, ".cursorrules"),
    ];
    const DIRS: [(RuleKind, &str, &str); 2] = [
        (RuleKind::ClaudeRule, ".claude/rules", "md"),
        (RuleKind::CursorRule, ".cursor/rules", "mdc"),
    ];
    let mut out = Vec::new();
    let p = Some(project);
    for (kind, scope, rel) in FILES {
        push_file(&mut out, kind, scope, p, project.join(rel));
    }
    for (kind, rel, ext) in DIRS {
        push_dir(&mut out, kind, Scope::Project, p, &project.join(rel), ext);
    }
    out
}

fn push_file(
    out: &mut Vec<RuleFile>,
    kind: RuleKind,
    scope: Scope,
    project: Option<&Path>,
    path: PathBuf,
) {
    if let Some(file) = rule_file(kind, scope, project, path) {
        out.push(file);
    }
}

fn push_dir(
    out: &mut Vec<RuleFile>,
    kind: RuleKind,
    scope: Scope,
    project: Option<&Path>,
    dir: &Path,
    ext: &str,
) {
    let Ok(paths) = files_with_ext(dir, ext) else {
        return;
    };
    for path in paths {
        push_file(out, kind, scope, project, path);
    }
}

/// The rule file at `path`, or `None` when there is no regular file there.
fn rule_file(
    kind: RuleKind,
    scope: Scope,
    project: Option<&Path>,
    path: PathBuf,
) -> Option<RuleFile> {
    let link_to = fs::read_link(&path).ok();
    let bytes = fs::read(&path).ok()?;
    if !fs::metadata(&path).ok()?.is_file() {
        return None;
    }
    let text = String::from_utf8_lossy(&bytes);
    Some(RuleFile {
        kind,
        readers: kind.readers(),
        scope,
        project: project.map(Path::to_path_buf),
        lines: line_count(&text),
        imports: imports(&text),
        modified_ms: modified_ms(&path),
        bytes: bytes.len() as u64,
        tokens: estimate_tokens(text.chars().count() as u64),
        reach: RuleReach::default(),
        path,
        link_to,
    })
}

/// Lines in `text`: a trailing newline does not start another line.
fn line_count(text: &str) -> u32 {
    if text.is_empty() {
        return 0;
    }
    let newlines = text.matches('\n').count();
    let count = if text.ends_with('\n') {
        newlines
    } else {
        newlines + 1
    };
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// Claude Code's `@path` imports: a word starting with `@` whose rest looks like a
/// path (`~`, `.`, `/`, or a name with a slash or a dot), not an e-mail address or a
/// scoped package name used in prose.
fn imports(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for word in text.split_whitespace() {
        let Some(rest) = word.strip_prefix('@') else {
            continue;
        };
        let rest = rest.trim_end_matches([',', '.', ';', ':', ')', ']']);
        if rest.is_empty() || rest.contains('@') {
            continue;
        }
        let last = rest.rsplit('/').next().unwrap_or(rest);
        let path_like = rest.starts_with(['~', '.', '/']) || last.contains('.');
        if path_like && !out.contains(&rest.to_owned()) {
            out.push(rest.to_owned());
        }
    }
    out
}

/// Drift between `CLAUDE.md` / `GEMINI.md` / `QWEN.md` and `AGENTS.md` among `files`.
fn drift_in(files: &[RuleFile], project: Option<&Path>) -> Vec<Drift> {
    let agents = files.iter().find(|f| f.kind == RuleKind::AgentsMd);
    let Some(agents) = agents else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for kind in [RuleKind::ClaudeMd, RuleKind::GeminiMd, RuleKind::QwenMd] {
        // The root CLAUDE.md wins over .claude/CLAUDE.md when both exist.
        let Some(left) = files.iter().find(|f| f.kind == kind) else {
            continue;
        };
        out.push(Drift {
            project: project.map(Path::to_path_buf),
            left: left.path.clone(),
            right: agents.path.clone(),
            state: compare(left, agents),
        });
    }
    out
}

fn compare(left: &RuleFile, right: &RuleFile) -> DriftState {
    if is_link_between(left, right) {
        return DriftState::Linked;
    }
    let (Ok(a), Ok(b)) = (fs::read(&left.path), fs::read(&right.path)) else {
        return DriftState::Different;
    };
    if a == b {
        return DriftState::Same;
    }
    if imports_only(&a, &right.path) || imports_only(&b, &left.path) {
        return DriftState::Imported;
    }
    DriftState::Different
}

/// One of the two is a symbolic link that resolves to the other.
fn is_link_between(left: &RuleFile, right: &RuleFile) -> bool {
    if left.link_to.is_none() && right.link_to.is_none() {
        return false;
    }
    match (fs::canonicalize(&left.path), fs::canonicalize(&right.path)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// `text` is nothing but an `@` import of `other` (by file name), with optional
/// blank lines and comments around it.
fn imports_only(text: &[u8], other: &Path) -> bool {
    let Some(name) = other.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let text = String::from_utf8_lossy(text);
    let mut saw_import = false;
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with("<!--") {
            continue;
        }
        let Some(target) = line.strip_prefix('@') else {
            return false;
        };
        let target = target.trim().trim_start_matches("./");
        if target != name && !target.ends_with(&format!("/{name}")) {
            return false;
        }
        saw_import = true;
    }
    saw_import
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_lines() {
        assert_eq!(line_count(""), 0);
        assert_eq!(line_count("a"), 1);
        assert_eq!(line_count("a\n"), 1);
        assert_eq!(line_count("a\nb"), 2);
        assert_eq!(line_count("a\nb\n\n"), 3);
    }

    #[test]
    fn finds_imports_not_mentions() {
        let text = "See @docs/style.md and @~/.claude/shared.md.\nMail me@example.com; use @anthropic-ai/sdk.\n@README.md";
        assert_eq!(
            imports(text),
            vec!["docs/style.md", "~/.claude/shared.md", "README.md"]
        );
    }

    #[test]
    fn import_only_files() {
        let agents = Path::new("/p/AGENTS.md");
        assert!(imports_only(b"@AGENTS.md\n", agents));
        assert!(imports_only(
            b"\n<!-- keep in sync -->\n@./AGENTS.md\n",
            agents
        ));
        assert!(imports_only(b"@/p/AGENTS.md", agents));
        assert!(!imports_only(b"# Rules\n@AGENTS.md\n", agents));
        assert!(!imports_only(b"", agents));
        assert!(!imports_only(b"@CLAUDE.md", agents));
    }

    #[test]
    fn user_level_agents_md_is_read_by_its_own_agent_only() {
        let dir =
            std::env::temp_dir().join(format!("yardmaster-rules-user-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for folder in [".claude", ".codex", ".config/opencode"] {
            fs::create_dir_all(dir.join(folder)).unwrap();
        }
        fs::write(dir.join(".claude/CLAUDE.md"), "# Rules\n").unwrap();
        fs::write(dir.join(".codex/AGENTS.md"), "# Rules\n").unwrap();
        fs::write(dir.join(".config/opencode/AGENTS.md"), "# Other\n\nrules\n").unwrap();

        let roots = ConfigRoots::under(&dir);
        let files = user_files(&roots);
        let agents: Vec<&RuleFile> = files
            .iter()
            .filter(|f| f.kind == RuleKind::AgentsMd)
            .collect();
        assert_eq!(agents.len(), 2);
        assert_eq!(agents[0].readers, vec![Agent::Codex]);
        assert!(agents[0].path.ends_with(".codex/AGENTS.md"));
        assert_eq!(agents[1].readers, vec![Agent::OpenCode]);
        assert!(agents[1].path.ends_with(".config/opencode/AGENTS.md"));
        assert_eq!(agents[1].lines, 3);
        assert_eq!(agents[1].scope, Scope::User);
        assert!(files
            .iter()
            .filter(|f| f.kind == RuleKind::ClaudeMd)
            .all(|f| f.readers == vec![Agent::ClaudeCode]));

        // Drift keeps comparing against the first AGENTS.md (Codex's).
        let drift = drift_in(&files, None);
        assert_eq!(drift.len(), 1);
        assert!(drift[0].right.ends_with(".codex/AGENTS.md"));
        assert_eq!(drift[0].state, DriftState::Same);

        // OpenCode alone is enough to be compared with CLAUDE.md.
        fs::remove_file(dir.join(".codex/AGENTS.md")).unwrap();
        let drift = drift_in(&user_files(&roots), None);
        assert_eq!(drift.len(), 1);
        assert!(drift[0].right.ends_with(".config/opencode/AGENTS.md"));
        assert_eq!(drift[0].state, DriftState::Different);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn drift_states_on_disk() {
        let dir = std::env::temp_dir().join(format!("yardmaster-rules-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("AGENTS.md"), "# Rules\n- be kind\n").unwrap();
        fs::write(dir.join("CLAUDE.md"), "# Rules\n- be kind\n").unwrap();
        fs::write(dir.join("GEMINI.md"), "@AGENTS.md\n").unwrap();
        let mut files = Vec::new();
        push_file(
            &mut files,
            RuleKind::ClaudeMd,
            Scope::Project,
            Some(&dir),
            dir.join("CLAUDE.md"),
        );
        push_file(
            &mut files,
            RuleKind::AgentsMd,
            Scope::Project,
            Some(&dir),
            dir.join("AGENTS.md"),
        );
        push_file(
            &mut files,
            RuleKind::GeminiMd,
            Scope::Project,
            Some(&dir),
            dir.join("GEMINI.md"),
        );
        let drift = drift_in(&files, Some(&dir));
        assert_eq!(drift.len(), 2);
        assert_eq!(drift[0].state, DriftState::Same);
        assert_eq!(drift[1].state, DriftState::Imported);
        assert_eq!(files[1].lines, 2);
        assert_eq!(files[1].readers, RuleKind::AgentsMd.readers());

        fs::write(dir.join("CLAUDE.md"), "# Rules\n- be brief\n").unwrap();
        let mut files = Vec::new();
        push_file(
            &mut files,
            RuleKind::ClaudeMd,
            Scope::Project,
            Some(&dir),
            dir.join("CLAUDE.md"),
        );
        push_file(
            &mut files,
            RuleKind::AgentsMd,
            Scope::Project,
            Some(&dir),
            dir.join("AGENTS.md"),
        );
        assert_eq!(drift_in(&files, Some(&dir))[0].state, DriftState::Different);
        let _ = fs::remove_dir_all(&dir);
    }
}
