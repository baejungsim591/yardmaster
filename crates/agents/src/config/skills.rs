//! Skills: the `SKILL.md` folders each tool loads, and how they relate to the
//! canonical copy in `~/.agents/skills` (the folder `npx skills` installs into and
//! links from each tool's own `skills/` folder).
//!
//! | Where | Who reads it |
//! |---|---|
//! | `~/.agents/skills/<name>` | canonical; nothing reads it directly |
//! | `~/.claude/skills/<name>`, `<project>/.claude/skills/<name>` | Claude Code |
//! | `~/.codex/skills/<name>`, `<project>/.codex/skills/<name>` | Codex |
//! | `~/.cursor/skills/<name>`, `<project>/.cursor/skills/<name>` | Cursor |
//! | `~/.gemini/skills/<name>`, `<project>/.gemini/skills/<name>` | Gemini CLI |
//!
//! A folder counts as a skill when it holds a `SKILL.md`. Hidden folders (Codex's
//! `.system`) are skipped. Whether a tool's folder is a link into the canonical one,
//! a separate copy, or a skill that exists only there is decided per folder; a copy
//! is in sync when its `SKILL.md` is byte-identical to the canonical one.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use yardmaster_core::Agent;

use super::{ConfigRoots, Inventory, Scope, Skill, SkillHost, SkillInstall, SkillLink};

const SKILL_FILE: &str = "SKILL.md";

/// Read the canonical folder and every tool's skills folders into the inventory.
pub(super) fn read(roots: &ConfigRoots, projects: &[PathBuf], inv: &mut Inventory) {
    let canonical_dir = roots.skills.as_deref();
    let canonical: BTreeMap<String, PathBuf> = canonical_dir
        .map(|dir| list_skills(dir).into_iter().collect())
        .unwrap_or_default();
    let mut skills: BTreeMap<String, Skill> = canonical
        .iter()
        .map(|(name, path)| {
            (
                name.clone(),
                Skill {
                    name: name.clone(),
                    description: description(path),
                    canonical: Some(path.clone()),
                    installs: Vec::new(),
                },
            )
        })
        .collect();

    let hosts = [
        (Agent::ClaudeCode, roots.claude.as_deref(), ".claude"),
        (Agent::Codex, roots.codex.as_deref(), ".codex"),
        (Agent::Cursor, roots.cursor.as_deref(), ".cursor"),
        (Agent::GeminiCli, roots.gemini.as_deref(), ".gemini"),
    ];
    for (agent, root, folder) in hosts {
        if let Some(dir) = root.map(|r| r.join("skills")) {
            if dir.is_dir() {
                inv.skill_hosts.push(SkillHost {
                    agent: agent.clone(),
                    path: dir.clone(),
                });
                add_installs(
                    &mut skills,
                    &canonical,
                    canonical_dir,
                    &agent,
                    Scope::User,
                    None,
                    &dir,
                );
            }
        }
        for project in projects {
            let dir = project.join(folder).join("skills");
            if dir.is_dir() {
                add_installs(
                    &mut skills,
                    &canonical,
                    canonical_dir,
                    &agent,
                    Scope::Project,
                    Some(project),
                    &dir,
                );
            }
        }
    }
    inv.skills.extend(skills.into_values());
}

/// Every skill folder directly inside `dir` (links followed), by name.
fn list_skills(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if name.starts_with('.') || !path.join(SKILL_FILE).is_file() {
            continue;
        }
        out.push((name, path));
    }
    out.sort();
    out
}

#[allow(clippy::too_many_arguments)] // one call site per host; a struct would only rename the arguments
fn add_installs(
    skills: &mut BTreeMap<String, Skill>,
    canonical: &BTreeMap<String, PathBuf>,
    canonical_dir: Option<&Path>,
    agent: &Agent,
    scope: Scope,
    project: Option<&Path>,
    dir: &Path,
) {
    for (name, path) in list_skills(dir) {
        let counterpart = canonical.get(&name);
        let (link, in_sync) = classify(&path, counterpart.map(PathBuf::as_path), canonical_dir);
        let install = SkillInstall {
            agent: agent.clone(),
            scope,
            project: project.map(Path::to_path_buf),
            path: path.clone(),
            link,
            in_sync,
        };
        skills
            .entry(name.clone())
            .or_insert_with(|| Skill {
                name,
                description: description(&path),
                canonical: None,
                installs: Vec::new(),
            })
            .installs
            .push(install);
    }
}

/// Link into the canonical folder, copy of a canonical skill (in sync or not), or
/// a skill that only exists here.
fn classify(
    path: &Path,
    counterpart: Option<&Path>,
    canonical_dir: Option<&Path>,
) -> (SkillLink, Option<bool>) {
    let is_link = fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink());
    if is_link {
        if let (Some(dir), Ok(target)) = (canonical_dir, fs::canonicalize(path)) {
            if let Ok(dir) = fs::canonicalize(dir) {
                if target.starts_with(&dir) {
                    return (SkillLink::Link, Some(true));
                }
            }
        }
    }
    match counterpart {
        Some(canonical) => {
            let same = match (
                fs::read(path.join(SKILL_FILE)),
                fs::read(canonical.join(SKILL_FILE)),
            ) {
                (Ok(a), Ok(b)) => a == b,
                _ => false,
            };
            (SkillLink::Copy, Some(same))
        }
        None => (SkillLink::Native, None),
    }
}

/// `description:` from the YAML front matter of the folder's `SKILL.md`, unquoted
/// and on one line.
fn description(skill_dir: &Path) -> Option<String> {
    let text = fs::read_to_string(skill_dir.join(SKILL_FILE)).ok()?;
    front_matter_description(&text)
}

fn front_matter_description(text: &str) -> Option<String> {
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return None;
    }
    for line in lines {
        let line = line.trim_end();
        if line.trim() == "---" {
            break;
        }
        if let Some(rest) = line.strip_prefix("description:") {
            let value = rest.trim();
            let value = value
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
                .unwrap_or(value);
            let value = value.replace("\\\"", "\"");
            return (!value.is_empty() && value != ">" && value != "|").then_some(value);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn description_from_front_matter() {
        assert_eq!(
            front_matter_description(
                "---\nname: x\ndescription: \"Audit text, say \\\"no\\\"\"\n---\n# X"
            ),
            Some("Audit text, say \"no\"".into())
        );
        assert_eq!(
            front_matter_description("---\ndescription: 'single'\n---"),
            Some("single".into())
        );
        assert_eq!(
            front_matter_description("# No front matter\ndescription: x"),
            None
        );
        assert_eq!(
            front_matter_description("---\nname: x\n---\ndescription: later"),
            None
        );
        assert_eq!(
            front_matter_description("---\ndescription: >\n  folded\n---"),
            None
        );
    }

    #[test]
    fn classifies_copies_and_natives() {
        let dir = std::env::temp_dir().join(format!("yardmaster-skills-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let canonical = dir.join(".agents/skills");
        fs::create_dir_all(canonical.join("a")).unwrap();
        fs::write(
            canonical.join("a").join(SKILL_FILE),
            "---\ndescription: A\n---\n",
        )
        .unwrap();
        fs::create_dir_all(canonical.join("b")).unwrap();
        fs::write(
            canonical.join("b").join(SKILL_FILE),
            "---\ndescription: B\n---\n",
        )
        .unwrap();
        let claude = dir.join(".claude/skills");
        fs::create_dir_all(claude.join("a")).unwrap();
        fs::write(
            claude.join("a").join(SKILL_FILE),
            "---\ndescription: A\n---\n",
        )
        .unwrap();
        fs::create_dir_all(claude.join("b")).unwrap();
        fs::write(
            claude.join("b").join(SKILL_FILE),
            "---\ndescription: B2\n---\n",
        )
        .unwrap();
        fs::create_dir_all(claude.join("own")).unwrap();
        fs::write(
            claude.join("own").join(SKILL_FILE),
            "---\ndescription: Own\n---\n",
        )
        .unwrap();
        fs::create_dir_all(claude.join(".hidden")).unwrap();
        fs::write(claude.join(".hidden").join(SKILL_FILE), "x").unwrap();
        fs::create_dir_all(claude.join("not-a-skill")).unwrap();

        let roots = ConfigRoots::under(&dir);
        let mut inv = Inventory::default();
        read(&roots, &[], &mut inv);
        assert_eq!(inv.skill_hosts.len(), 1);
        assert_eq!(inv.skill_hosts[0].agent, Agent::ClaudeCode);
        let names: Vec<&str> = inv.skills.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["a", "b", "own"]);
        let a = &inv.skills[0];
        assert_eq!(a.description.as_deref(), Some("A"));
        assert!(a.canonical.is_some());
        assert_eq!(a.installs[0].link, SkillLink::Copy);
        assert_eq!(a.installs[0].in_sync, Some(true));
        let b = &inv.skills[1];
        assert_eq!(b.installs[0].in_sync, Some(false));
        let own = &inv.skills[2];
        assert!(own.canonical.is_none());
        assert_eq!(own.installs[0].link, SkillLink::Native);
        assert_eq!(own.installs[0].in_sync, None);
        assert_eq!(own.description.as_deref(), Some("Own"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn classifies_links_into_the_canonical_folder() {
        let dir =
            std::env::temp_dir().join(format!("yardmaster-skill-links-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let canonical = dir.join(".agents/skills");
        fs::create_dir_all(canonical.join("a")).unwrap();
        fs::write(
            canonical.join("a").join(SKILL_FILE),
            "---\ndescription: A\n---\n",
        )
        .unwrap();
        let codex = dir.join(".codex/skills");
        fs::create_dir_all(&codex).unwrap();
        std::os::unix::fs::symlink(canonical.join("a"), codex.join("a")).unwrap();
        let roots = ConfigRoots::under(&dir);
        let mut inv = Inventory::default();
        read(&roots, &[], &mut inv);
        assert_eq!(inv.skills.len(), 1);
        assert_eq!(inv.skills[0].installs[0].link, SkillLink::Link);
        assert_eq!(inv.skills[0].installs[0].agent, Agent::Codex);
        let _ = fs::remove_dir_all(&dir);
    }
}
