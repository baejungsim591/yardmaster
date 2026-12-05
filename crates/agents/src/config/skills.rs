//! Skills: the `SKILL.md` folders each tool loads, and how they relate to the
//! canonical copy in `~/.agents/skills` (the folder `npx skills` installs into and
//! links from each tool's own `skills/` folder).
//!
//! | Where | Who reads it |
//! |---|---|
//! | `~/.agents/skills/<name>` | canonical; OpenCode, Gemini CLI (0.26+), Pi, Qwen Code, and Kimi Code read it directly |
//! | `~/.claude/skills/<name>`, `<project>/.claude/skills/<name>` | Claude Code |
//! | `~/.codex/skills/<name>`, `<project>/.codex/skills/<name>` | Codex |
//! | `~/.cursor/skills/<name>`, `<project>/.cursor/skills/<name>` | Cursor |
//! | `~/.gemini/skills/<name>`, `<project>/.gemini/skills/<name>` | Gemini CLI (also reads `~/.agents/skills`) |
//! | `~/.gemini/config/skills/<name>`, `<project>/.agents/skills/<name>` | Antigravity: the agent in Google's Gemini app, `agy`, and the IDE (never `~/.agents/skills`) |
//! | `~/.pi/agent/skills/<name>`, `<project>/.pi/skills/<name>` | Pi (also reads `~/.agents/skills`) |
//! | `~/.qwen/skills/<name>`, `<project>/.qwen/skills/<name>` | Qwen Code (also reads `~/.agents/skills`) |
//! | `~/.kimi-code/skills/<name>` | Kimi Code (also reads `~/.agents/skills`; only the `<name>/SKILL.md` form, not a flat `<name>.md`) |
//! | `~/.config/opencode/skills/<name>`, `<project>/.opencode/skills/<name>`, `<project>/.agents/skills/<name>` | OpenCode |
//!
//! A folder counts as a skill when it holds a `SKILL.md`. Hidden folders (Codex's
//! `.system`) are skipped. Whether a tool's folder is a link into the canonical one,
//! a separate copy, or a skill that exists only there is decided per folder; a copy
//! is in sync when its `SKILL.md` is byte-identical to the canonical one. OpenCode
//! loads the canonical folder itself, so (when it is installed) each canonical skill
//! gets an OpenCode install that is a link. OpenCode also loads Claude Code's skills
//! folders; those skills are listed under Claude Code, not repeated for OpenCode.
//!
//! Every distinct `SKILL.md` (the canonical one, and each copy or native install; a
//! link is the canonical file again) is checked against the Agent Skills specification
//! (<https://agentskills.io/specification>): front matter, a `name` that is valid and
//! equals the folder name, a `description` of 1 to 1024 characters, and a body of at
//! most 500 lines. The result is `Skill::problems`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use yardmaster_core::Agent;

use super::{
    ConfigRoots, Inventory, Scope, Skill, SkillHost, SkillInstall, SkillLink, SkillProblem,
    SkillProblemCode,
};

const SKILL_FILE: &str = "SKILL.md";
/// Longest `name` the specification allows.
const MAX_NAME_CHARS: usize = 64;
/// Longest `description` the specification allows.
const MAX_DESCRIPTION_CHARS: usize = 1024;
/// Length the specification recommends keeping `SKILL.md` under.
const MAX_LINES: usize = 500;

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
                    problems: Vec::new(),
                },
            )
        })
        .collect();

    let hosts = [
        (Agent::ClaudeCode, roots.claude.as_deref(), ".claude"),
        (Agent::Codex, roots.codex.as_deref(), ".codex"),
        (Agent::Cursor, roots.cursor.as_deref(), ".cursor"),
        (Agent::GeminiCli, roots.gemini.as_deref(), ".gemini"),
        // Antigravity's project folder is the canonical `.agents/skills`, read below
        // only when Antigravity is installed.
        (Agent::Antigravity, roots.antigravity_config.as_deref(), ""),
        (Agent::OpenCode, roots.opencode.as_deref(), ".opencode"),
        (Agent::Pi, roots.pi.as_deref(), ".pi"),
        (Agent::QwenCode, roots.qwen.as_deref(), ".qwen"),
        (Agent::KimiCode, roots.kimi.as_deref(), ".kimi-code"),
    ];
    for (agent, root, folder) in hosts {
        if let Some(dir) = root.map(|r| r.join("skills")) {
            // An installed agent (its own folder exists) is a host even before it has
            // a `skills/` folder: its column shows every skill as missing, or shared
            // when it reads `~/.agents/skills` itself.
            if root.is_some_and(Path::is_dir) {
                inv.skill_hosts.push(SkillHost {
                    agent: agent.clone(),
                    path: dir.clone(),
                });
            }
            if dir.is_dir() {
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
        for project in projects.iter().filter(|_| !folder.is_empty()) {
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

    add_shared_readers(roots, projects, &canonical, &mut skills);

    for skill in skills.values_mut() {
        skill.problems = problems(skill);
    }
    inv.skills.extend(skills.into_values());
}

/// Installs for the agents that read the canonical folders themselves: Gemini CLI
/// (0.26 and later), Pi, Qwen Code, and Kimi Code read `~/.agents/skills`; OpenCode
/// reads it and each project's `.agents/skills`; Antigravity only the project's.
fn add_shared_readers(
    roots: &ConfigRoots,
    projects: &[PathBuf],
    canonical: &BTreeMap<String, PathBuf>,
    skills: &mut BTreeMap<String, Skill>,
) {
    for (agent, root) in [
        (Agent::GeminiCli, roots.gemini.as_deref()),
        (Agent::Pi, roots.pi.as_deref()),
        (Agent::QwenCode, roots.qwen.as_deref()),
        (Agent::KimiCode, roots.kimi.as_deref()),
    ] {
        if root.is_some_and(Path::is_dir) {
            add_canonical_links(skills, canonical, &agent);
        }
    }
    // OpenCode reads `~/.agents/skills` and each project's `.agents/skills` itself;
    // Antigravity reads only the project's.
    let project_readers = [
        (Agent::OpenCode, roots.opencode.as_deref()),
        (Agent::Antigravity, roots.antigravity_config.as_deref()),
    ];
    if roots.opencode.as_deref().is_some_and(Path::is_dir) {
        add_canonical_links(skills, canonical, &Agent::OpenCode);
    }
    for (agent, root) in project_readers {
        if !root.is_some_and(Path::is_dir) {
            continue;
        }
        for project in projects {
            let dir = project.join(".agents").join("skills");
            if dir.is_dir() {
                add_installs(
                    skills,
                    canonical,
                    roots.skills.as_deref(),
                    &agent,
                    Scope::Project,
                    Some(project),
                    &dir,
                );
            }
        }
    }
}

/// Give `agent` an install of every canonical skill that its own skills folder does
/// not already provide: it loads `~/.agents/skills` directly, which is as good as a
/// link into it.
fn add_canonical_links(
    skills: &mut BTreeMap<String, Skill>,
    canonical: &BTreeMap<String, PathBuf>,
    agent: &Agent,
) {
    for (name, path) in canonical {
        let Some(skill) = skills.get_mut(name) else {
            continue;
        };
        let has_own = skill
            .installs
            .iter()
            .any(|i| i.agent == *agent && i.scope == Scope::User);
        if !has_own {
            skill.installs.push(SkillInstall {
                agent: agent.clone(),
                scope: Scope::User,
                project: None,
                path: path.clone(),
                link: SkillLink::Link,
                in_sync: Some(true),
            });
        }
    }
}

/// Every skill folder directly inside `dir` (links followed), by name.
pub(crate) fn list_skills(dir: &Path) -> Vec<(String, PathBuf)> {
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
                problems: Vec::new(),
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

/// What is wrong with each distinct `SKILL.md` of `skill`, canonical copy first. A
/// link install is the canonical file again, so only copies and native installs add a
/// file; two folders that resolve to one file are checked once.
fn problems(skill: &Skill) -> Vec<SkillProblem> {
    let dirs = skill.canonical.iter().chain(
        skill
            .installs
            .iter()
            .filter(|i| i.link != SkillLink::Link)
            .map(|i| &i.path),
    );
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for dir in dirs {
        let file = dir.join(SKILL_FILE);
        let identity = fs::canonicalize(&file).unwrap_or_else(|_| file.clone());
        if !seen.insert(identity) {
            continue;
        }
        let Ok(bytes) = fs::read(&file) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        for (code, detail) in check_text(&skill.name, &text) {
            out.push(SkillProblem {
                path: file.clone(),
                code,
                detail,
            });
        }
    }
    out
}

/// The problems in one `SKILL.md`, given the name of the folder it sits in. A file
/// without front matter reports only that (its missing fields would just repeat it).
pub(crate) fn check_text(folder: &str, text: &str) -> Vec<(SkillProblemCode, String)> {
    let mut out = Vec::new();
    match front_matter(text) {
        Err(reason) => out.push((SkillProblemCode::NoFrontMatter, reason.to_owned())),
        Ok(fields) => {
            match fields.name.as_deref() {
                None => out.push((
                    SkillProblemCode::NoName,
                    "the front matter has no name".to_owned(),
                )),
                Some(name) => {
                    if !valid_name(name) {
                        out.push((
                            SkillProblemCode::BadName,
                            format!(
                                "the name {} must be {MAX_NAME_CHARS} characters or fewer: lowercase letters, digits, and single hyphens, none at either end",
                                shown(name)
                            ),
                        ));
                    }
                    if name != folder {
                        out.push((
                            SkillProblemCode::NameMismatch,
                            format!(
                                "the name {} is not the folder name {}",
                                shown(name),
                                shown(folder)
                            ),
                        ));
                    }
                }
            }
            match fields.description.as_deref() {
                None => out.push((
                    SkillProblemCode::NoDescription,
                    "the front matter has no description".to_owned(),
                )),
                Some(description) => {
                    let chars = description.chars().count();
                    if chars > MAX_DESCRIPTION_CHARS {
                        out.push((
                            SkillProblemCode::LongDescription,
                            format!(
                                "the description is {chars} characters; the limit is {MAX_DESCRIPTION_CHARS}"
                            ),
                        ));
                    }
                }
            }
        }
    }
    let lines = text.lines().count();
    if lines > MAX_LINES {
        out.push((
            SkillProblemCode::LongBody,
            format!("SKILL.md is {lines} lines; the specification suggests under {MAX_LINES}"),
        ));
    }
    out
}

/// 1 to 64 characters of `a-z`, `0-9`, and `-`, with no hyphen at either end and no
/// two in a row.
pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= MAX_NAME_CHARS
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// `value` quoted for a sentence, cut short when it is long.
fn shown(value: &str) -> String {
    let mut chars = value.chars();
    let mut head: String = chars.by_ref().take(MAX_NAME_CHARS).collect();
    if chars.next().is_some() {
        head.push('…');
    }
    format!("{head:?}")
}

/// `name` and `description` from the front matter of a `SKILL.md` text (both `None`
/// without front matter).
pub(crate) fn name_and_description(text: &str) -> (Option<String>, Option<String>) {
    front_matter(text).map_or((None, None), |f| (f.name, f.description))
}

/// The two front matter fields the specification requires.
struct FrontMatter {
    name: Option<String>,
    description: Option<String>,
}

/// The YAML front matter of a `SKILL.md`, or why there is none.
fn front_matter(text: &str) -> Result<FrontMatter, &'static str> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return Err("SKILL.md does not start with YAML front matter (---)");
    }
    let mut block = Vec::new();
    let mut closed = false;
    for line in lines {
        if line.trim_end() == "---" {
            closed = true;
            break;
        }
        block.push(line);
    }
    if !closed {
        return Err("the front matter is not closed with ---");
    }
    Ok(FrontMatter {
        name: field(&block, "name"),
        description: field(&block, "description"),
    })
}

/// The value of the top-level `key:` in a front matter block, `None` when the key is
/// missing or its value is empty. Reads a plain, quoted, or block (`>`, `|`) scalar and
/// the indented lines that continue it.
fn field(block: &[&str], key: &str) -> Option<String> {
    let (at, rest) = block.iter().enumerate().find_map(|(i, line)| {
        let rest = line.strip_prefix(key)?.trim_start().strip_prefix(':')?;
        Some((i, rest.trim()))
    })?;
    let mut continuation = Vec::new();
    for line in block.iter().skip(at + 1) {
        if line.trim().is_empty() {
            continuation.push("");
        } else if line.starts_with([' ', '\t']) {
            continuation.push(line.trim());
        } else {
            break;
        }
    }
    let value = if rest.starts_with(['>', '|']) {
        let separator = if rest.starts_with('>') { " " } else { "\n" };
        continuation.join(separator)
    } else {
        let mut parts = vec![plain(rest)];
        parts.extend(continuation.into_iter().filter(|part| !part.is_empty()));
        unquote(&parts.join(" "))
    };
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

/// An unquoted scalar without its trailing ` # comment`.
fn plain(value: &str) -> &str {
    if value.starts_with(['"', '\'']) {
        value
    } else {
        value.split(" #").next().unwrap_or(value).trim_end()
    }
}

/// A scalar without its quotes (and their escapes, for the two quote styles).
fn unquote(value: &str) -> String {
    let value = value.trim();
    if let Some(inner) = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
        return inner.replace("\\\"", "\"").replace("\\\\", "\\");
    }
    if let Some(inner) = value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
        return inner.replace("''", "'");
    }
    value.to_owned()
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

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A skill folder at `folder` whose `SKILL.md` holds `text`.
    fn write_skill(folder: &Path, text: &str) {
        fs::create_dir_all(folder).unwrap();
        fs::write(folder.join(SKILL_FILE), text).unwrap();
    }

    fn valid_text(name: &str) -> String {
        format!("---\nname: {name}\ndescription: Does a thing\n---\n# Body\n")
    }

    fn codes(folder: &str, text: &str) -> Vec<SkillProblemCode> {
        check_text(folder, text)
            .into_iter()
            .map(|(code, _)| code)
            .collect()
    }

    #[test]
    fn front_matter_scalars() {
        let fields = |text: &str| front_matter(text).unwrap();
        let fm = fields("---\nname: 'it''s'\ndescription: \"say \\\"hi\\\"\"\n---\n");
        assert_eq!(fm.name.as_deref(), Some("it's"));
        assert_eq!(fm.description.as_deref(), Some("say \"hi\""));

        let fm = fields("---\nname: abc # a note\ndescription: Use for C# code\n---\n");
        assert_eq!(fm.name.as_deref(), Some("abc"));
        assert_eq!(fm.description.as_deref(), Some("Use for C# code"));

        let fm = fields("---\nname: x\ndescription: >\n  folded\n  text\n  more\n---\n");
        assert_eq!(fm.description.as_deref(), Some("folded text more"));
        let fm = fields("---\nname: x\ndescription: |-\n  one\n  two\n---\n");
        assert_eq!(fm.description.as_deref(), Some("one\ntwo"));
        let fm = fields("---\nname: x\ndescription: runs over\n  two lines\nlicense: MIT\n---\n");
        assert_eq!(fm.description.as_deref(), Some("runs over two lines"));

        // Look-alike keys and nested keys are not the field.
        let fm = fields("---\nnames: no\ndescription_long: no\nmetadata:\n  name: nested\n---\n");
        assert_eq!(fm.name, None);
        assert_eq!(fm.description, None);
        let fm = fields("---\nname:\ndescription: ''\n---\n");
        assert_eq!(fm.name, None);
        assert_eq!(fm.description, None);

        assert!(front_matter("---\r\nname: a\r\n---\r\n").is_ok());
        assert!(front_matter("\u{feff}---\nname: a\n---\n").is_ok());
        assert!(front_matter("# title\n---\nname: a\n---\n").is_err());
        assert!(front_matter("").is_err());
        assert!(front_matter("---\nname: a\n").is_err());
    }

    #[test]
    fn name_rules() {
        let long_ok = "a".repeat(64);
        let long_bad = "a".repeat(65);
        for ok in ["a", "a-b", "a1", "1a", "pdf-2-text", long_ok.as_str()] {
            assert!(valid_name(ok), "{ok} should be valid");
        }
        for bad in [
            "",
            "-a",
            "a-",
            "a--b",
            "A",
            "a_b",
            "a b",
            "é",
            long_bad.as_str(),
        ] {
            assert!(!valid_name(bad), "{bad} should be invalid");
        }
    }

    #[test]
    fn a_valid_skill_has_no_problems() {
        let got = check_text("my-skill", &valid_text("my-skill"));
        assert!(got.is_empty(), "{got:?}");
        let got = codes(
            "a",
            "---\nname: \"a\"\ndescription: >\n  Folded\n  text\n---\n",
        );
        assert!(got.is_empty(), "{got:?}");
        let got = codes(
            "a",
            "---\nname: a # why\ndescription: |-\n  Literal\n---\nbody",
        );
        assert!(got.is_empty(), "{got:?}");
        let got = codes("a", "\u{feff}---\r\nname: a\r\ndescription: x\r\n---\r\n");
        assert!(got.is_empty(), "{got:?}");
    }

    #[test]
    fn each_problem_code_is_triggered() {
        use SkillProblemCode as C;
        assert_eq!(codes("x", "# Just a heading\n"), vec![C::NoFrontMatter]);
        assert_eq!(
            codes("x", "---\nname: x\n"),
            vec![C::NoFrontMatter],
            "never closed"
        );
        assert_eq!(codes("x", "---\ndescription: d\n---\n"), vec![C::NoName]);
        assert_eq!(codes("x", "---\nname: x\n---\n"), vec![C::NoDescription]);
        assert_eq!(
            codes("x", "---\nname: x\ndescription:\n---\n"),
            vec![C::NoDescription]
        );
        assert_eq!(
            codes("My_Skill", "---\nname: My_Skill\ndescription: d\n---\n"),
            vec![C::BadName]
        );
        assert_eq!(
            codes("x", "---\nname: y\ndescription: d\n---\n"),
            vec![C::NameMismatch]
        );
        assert_eq!(
            codes("My Skill", "---\nname: my skill\ndescription: d\n---\n"),
            vec![C::BadName, C::NameMismatch]
        );

        let long = format!("---\nname: x\ndescription: {}\n---\n", "d".repeat(1025));
        assert_eq!(codes("x", &long), vec![C::LongDescription]);
        let edge = format!("---\nname: x\ndescription: {}\n---\n", "é".repeat(1024));
        assert!(codes("x", &edge).is_empty(), "1024 characters is allowed");

        let body =
            |lines: usize| format!("---\nname: x\ndescription: d\n---\n{}", "l\n".repeat(lines));
        assert_eq!(codes("x", &body(497)), vec![C::LongBody], "501 lines");
        assert!(codes("x", &body(496)).is_empty(), "500 lines is allowed");
        assert_eq!(
            codes("x", &format!("{}\n", "l\n".repeat(600))),
            vec![C::NoFrontMatter, C::LongBody]
        );
    }

    #[test]
    fn details_name_the_offending_value_and_nothing_else() {
        let found = check_text("x", "---\nname: y\ndescription: secret words\n---\n");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1, "the name \"y\" is not the folder name \"x\"");
        let long = format!("---\nname: {}\ndescription: d\n---\n", "n".repeat(80));
        let detail = &check_text(&"n".repeat(80), &long)[0].1;
        assert!(detail.contains('…') && !detail.contains(&"n".repeat(65)));
    }

    #[test]
    fn copies_are_checked_but_links_are_not() {
        let dir = temp("yardmaster-skill-problems");
        let bad = "---\nname: wrong\n---\n";
        write_skill(&dir.join(".agents/skills/s"), bad);
        write_skill(&dir.join(".claude/skills/s"), bad);
        write_skill(&dir.join(".codex/skills/own"), &valid_text("own"));
        #[cfg(unix)]
        {
            fs::create_dir_all(dir.join(".cursor/skills")).unwrap();
            std::os::unix::fs::symlink(dir.join(".agents/skills/s"), dir.join(".cursor/skills/s"))
                .unwrap();
        }
        let roots = ConfigRoots::under(&dir);
        let mut inv = Inventory::default();
        read(&roots, &[], &mut inv);

        let s = inv.skills.iter().find(|s| s.name == "s").unwrap();
        let per_file: Vec<SkillProblemCode> = s.problems.iter().map(|p| p.code).collect();
        assert_eq!(
            per_file,
            vec![
                SkillProblemCode::NameMismatch,
                SkillProblemCode::NoDescription,
                SkillProblemCode::NameMismatch,
                SkillProblemCode::NoDescription,
            ],
            "the canonical file and the claude copy, each once; the cursor link adds nothing"
        );
        assert!(s.problems[0].path.ends_with(".agents/skills/s/SKILL.md"));
        assert!(s.problems[2].path.ends_with(".claude/skills/s/SKILL.md"));
        let own = inv.skills.iter().find(|s| s.name == "own").unwrap();
        assert!(own.problems.is_empty(), "{:?}", own.problems);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_link_install_adds_no_file() {
        let dir = temp("yardmaster-skill-link-file");
        write_skill(&dir.join("canon/s"), &valid_text("s"));
        write_skill(&dir.join("elsewhere/s"), "no front matter\n");
        let mut skill = Skill {
            name: "s".into(),
            description: None,
            canonical: Some(dir.join("canon/s")),
            installs: vec![SkillInstall {
                agent: Agent::Codex,
                scope: Scope::User,
                project: None,
                path: dir.join("elsewhere/s"),
                link: SkillLink::Link,
                in_sync: Some(true),
            }],
            problems: Vec::new(),
        };
        let got = problems(&skill);
        assert!(got.is_empty(), "{got:?}");
        skill.installs[0].link = SkillLink::Copy;
        let found = problems(&skill);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].code, SkillProblemCode::NoFrontMatter);
        assert!(found[0].path.starts_with(dir.join("elsewhere")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn opencode_reads_the_canonical_folder_and_its_own() {
        let dir = temp("yardmaster-skills-opencode");
        let project = dir.join("proj");
        write_skill(&dir.join(".agents/skills/shared"), &valid_text("shared"));
        write_skill(&dir.join(".agents/skills/dup"), &valid_text("dup"));
        write_skill(
            &dir.join(".config/opencode/skills/mine"),
            &valid_text("mine"),
        );
        write_skill(&dir.join(".config/opencode/skills/dup"), &valid_text("dup"));
        write_skill(
            &project.join(".opencode/skills/local"),
            &valid_text("local"),
        );
        write_skill(&project.join(".agents/skills/crew"), &valid_text("crew"));

        let roots = ConfigRoots::under(&dir);
        let mut inv = Inventory::default();
        read(&roots, std::slice::from_ref(&project), &mut inv);

        let hosts: Vec<&Agent> = inv.skill_hosts.iter().map(|h| &h.agent).collect();
        assert_eq!(hosts, vec![&Agent::OpenCode]);
        assert!(inv.skill_hosts[0].path.ends_with(".config/opencode/skills"));
        let skill = |name: &str| inv.skills.iter().find(|s| s.name == name).unwrap();

        let shared = skill("shared");
        assert_eq!(shared.installs.len(), 1);
        let link = &shared.installs[0];
        assert_eq!(link.agent, Agent::OpenCode);
        assert_eq!((link.scope, link.link), (Scope::User, SkillLink::Link));
        assert_eq!(Some(&link.path), shared.canonical.as_ref());

        let dup = skill("dup");
        assert_eq!(dup.installs.len(), 1, "its own copy replaces the link");
        assert_eq!(dup.installs[0].link, SkillLink::Copy);
        assert_eq!(dup.installs[0].in_sync, Some(true));

        let mine = skill("mine");
        assert_eq!(mine.installs[0].link, SkillLink::Native);
        assert_eq!(mine.installs[0].scope, Scope::User);
        for name in ["local", "crew"] {
            let install = &skill(name).installs[0];
            assert_eq!(install.agent, Agent::OpenCode);
            assert_eq!(install.scope, Scope::Project);
            assert_eq!(install.project.as_deref(), Some(project.as_path()));
            assert_eq!(install.link, SkillLink::Native);
        }
        assert!(inv.skills.iter().all(|s| s.problems.is_empty()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_opencode_the_canonical_folder_has_no_reader() {
        let dir = temp("yardmaster-skills-no-opencode");
        let project = dir.join("proj");
        write_skill(&dir.join(".agents/skills/a"), &valid_text("a"));
        write_skill(&project.join(".agents/skills/b"), &valid_text("b"));
        let roots = ConfigRoots::under(&dir);
        let mut inv = Inventory::default();
        read(&roots, std::slice::from_ref(&project), &mut inv);
        assert!(inv.skill_hosts.is_empty(), "{:?}", inv.skill_hosts);
        let a = inv.skills.iter().find(|s| s.name == "a").unwrap();
        assert!(a.installs.is_empty(), "{:?}", a.installs);
        assert!(
            inv.skills.iter().all(|s| s.name != "b"),
            "a project's .agents/skills is only read on behalf of OpenCode"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
