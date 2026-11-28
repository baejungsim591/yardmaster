//! `yardmaster skills search` and `yardmaster skills show`: find skill repositories on
//! GitHub (one request, only when the command runs) and look at one installed skill.
//! Both only read.

use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::bail;
use yardmaster_agents::config::{Scope, Skill, SkillLink};
use yardmaster_agents::skill_search::{search_skills, SkillRepo, MIN_QUERY_CHARS};
use yardmaster_agents::write::parse_skill_source;
use yardmaster_core::redact::{redact_text, strip_control};

use super::config::tilde;
use super::{truncate, ui};

/// Lines of `SKILL.md` that `skills show` prints.
const HEAD_LINES: usize = 20;
/// Most bytes of `SKILL.md` read for that.
const HEAD_BYTES: u64 = 16 * 1024;

/// `yardmaster skills search <text>`: one GET to api.github.com, sent only because this
/// command ran. No token or credential is sent.
pub(crate) fn search(json: bool, words: &[String]) -> anyhow::Result<()> {
    let query = words.join(" ");
    let query = query.trim();
    if query.chars().count() < MIN_QUERY_CHARS {
        bail!("give at least {MIN_QUERY_CHARS} characters to search for");
    }
    if query.contains('/')
        && !query.contains(char::is_whitespace)
        && parse_skill_source(query).is_ok()
    {
        bail!("'{query}' already reads as a skill source; `yardmaster skills add {query}` previews it");
    }
    let repos = search_skills(query).map_err(|why| anyhow::anyhow!(why))?;
    if json {
        println!("{}", serde_json::to_string_pretty(&repos)?);
        return Ok(());
    }
    if repos.is_empty() {
        println!(
            "No skill repositories found for \"{}\".",
            strip_control(query)
        );
        return Ok(());
    }
    println!("{}", repo_table(&repos));
    println!("`yardmaster skills add <name>` previews one before anything is installed.");
    Ok(())
}

fn repo_table(repos: &[SkillRepo]) -> comfy_table::Table {
    let mut table = ui::table();
    table.set_header(["REPOSITORY", "STARS", "UPDATED", "DESCRIPTION"]);
    if let Some(column) = table.column_mut(1) {
        column.set_cell_alignment(comfy_table::CellAlignment::Right);
    }
    for repo in repos {
        table.add_row([
            strip_control(&repo.name),
            repo.stars_label.clone(),
            repo.updated.clone().unwrap_or_default(),
            truncate(
                &strip_control(repo.description.as_deref().unwrap_or("")),
                80,
            ),
        ]);
    }
    table
}

/// `yardmaster skills show <name>`: what the inventory knows about one skill.
pub(crate) fn show(json: bool, name: &str) -> anyhow::Result<()> {
    let cwd = std::env::current_dir().ok();
    let inv = super::rules::inventory_here(cwd.as_deref())?;
    let skill = find(&inv.skills, name)?;
    let head = skill_md_path(skill).and_then(|p| read_head(&p, HEAD_LINES));
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "skill": skill,
                "skill_md_head": head.clone().unwrap_or_default(),
            }))?
        );
        return Ok(());
    }
    let home = yardmaster_agents::paths::home();
    print!("{}", describe(skill, head.as_deref(), home.as_deref()));
    Ok(())
}

/// The skill named `name`: exact, else the only one that differs by case.
fn find<'a>(skills: &'a [Skill], name: &str) -> anyhow::Result<&'a Skill> {
    if let Some(skill) = skills.iter().find(|s| s.name == name) {
        return Ok(skill);
    }
    let folded: Vec<&Skill> = skills
        .iter()
        .filter(|s| s.name.eq_ignore_ascii_case(name))
        .collect();
    match folded.as_slice() {
        [one] => Ok(*one),
        _ => bail!(
            "no skill named '{}' (see `yardmaster config --what skills`)",
            strip_control(name)
        ),
    }
}

/// Where its `SKILL.md` is: the canonical copy, else the first install.
fn skill_md_path(skill: &Skill) -> Option<PathBuf> {
    skill
        .canonical
        .as_deref()
        .or_else(|| skill.installs.first().map(|i| i.path.as_path()))
        .map(|dir| dir.join("SKILL.md"))
}

/// The first `lines` lines of a file, masked and without control characters. At most
/// 16 KiB is read.
fn read_head(path: &Path, lines: usize) -> Option<Vec<String>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(HEAD_BYTES)
        .read_to_end(&mut bytes)
        .ok()?;
    let text = String::from_utf8_lossy(&bytes);
    Some(
        text.lines()
            .take(lines)
            .map(|l| redact_text(&strip_control(l)))
            .collect(),
    )
}

fn describe(skill: &Skill, head: Option<&[String]>, home: Option<&Path>) -> String {
    use std::fmt::Write as _;
    let mut out = format!("{}\n", strip_control(&skill.name));
    if let Some(description) = skill.description.as_deref().filter(|d| !d.is_empty()) {
        let _ = writeln!(out, "  {}", truncate(&strip_control(description), 300));
    }
    match &skill.canonical {
        Some(path) => {
            let _ = writeln!(out, "canonical  {}", tilde(path, home));
        }
        None => out.push_str("canonical  none (not in ~/.agents/skills)\n"),
    }
    if skill.installs.is_empty() {
        out.push_str("installed  nowhere an agent loads it from\n");
    } else {
        out.push_str("installed\n");
        let width = skill
            .installs
            .iter()
            .map(|i| i.agent.label().chars().count())
            .max()
            .unwrap_or(0);
        for i in &skill.installs {
            let place = match (i.scope, i.project.as_deref()) {
                (Scope::User, _) | (_, None) => i.scope.label().to_owned(),
                (scope, Some(project)) => format!("{} {}", scope.label(), tilde(project, home)),
            };
            let _ = writeln!(
                out,
                "  {:<width$}  {:<11}  {place}  {}",
                i.agent.label(),
                link_label(i.link, i.in_sync),
                tilde(&i.path, home)
            );
        }
    }
    if !skill.problems.is_empty() {
        out.push_str("problems\n");
        for p in &skill.problems {
            let _ = writeln!(
                out,
                "  {}  {}",
                p.code.label(),
                truncate(&strip_control(&p.detail), 120)
            );
        }
    }
    if let Some(lines) = head {
        let _ = writeln!(out, "\nSKILL.md (first {} lines)", lines.len());
        for line in lines {
            let _ = writeln!(out, "  {}", truncate(line, 120));
        }
    }
    out
}

fn link_label(link: SkillLink, in_sync: Option<bool>) -> &'static str {
    match (link, in_sync) {
        (SkillLink::Link, _) => "link",
        (SkillLink::Copy, Some(false)) => "copy, stale",
        (SkillLink::Copy, _) => "copy",
        (SkillLink::Native, _) => "own",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yardmaster_agents::config::SkillInstall;
    use yardmaster_core::Agent;

    fn skill() -> Skill {
        Skill {
            name: "tdd".to_owned(),
            description: Some("Test\u{1b}[31m driven".to_owned()),
            canonical: Some(PathBuf::from("/home/me/.agents/skills/tdd")),
            installs: vec![
                SkillInstall {
                    agent: Agent::ClaudeCode,
                    scope: Scope::User,
                    project: None,
                    path: PathBuf::from("/home/me/.claude/skills/tdd"),
                    link: SkillLink::Link,
                    in_sync: None,
                },
                SkillInstall {
                    agent: Agent::Codex,
                    scope: Scope::User,
                    project: None,
                    path: PathBuf::from("/home/me/.codex/skills/tdd"),
                    link: SkillLink::Copy,
                    in_sync: Some(false),
                },
            ],
            problems: Vec::new(),
        }
    }

    #[test]
    fn describes_hosts_link_state_and_description() {
        let text = describe(
            &skill(),
            Some(&["---".to_owned(), "name: tdd".to_owned()]),
            Some(Path::new("/home/me")),
        );
        assert!(text.starts_with("tdd\n  Test[31m driven\n"), "{text}");
        assert!(text.contains("canonical  ~/.agents/skills/tdd"), "{text}");
        assert!(text.contains("Claude Code  link"), "{text}");
        assert!(text.contains("copy, stale"), "{text}");
        assert!(text.contains("~/.codex/skills/tdd"), "{text}");
        assert!(text.contains("SKILL.md (first 2 lines)"), "{text}");
        assert!(!text.contains('\u{1b}'), "{text:?}");
    }

    #[test]
    fn finds_by_name_then_by_case() {
        let list = vec![skill()];
        assert!(find(&list, "tdd").is_ok());
        assert!(find(&list, "TDD").is_ok());
        assert!(find(&list, "other").is_err());
        assert_eq!(
            skill_md_path(&list[0]).unwrap(),
            PathBuf::from("/home/me/.agents/skills/tdd/SKILL.md")
        );
    }

    #[test]
    fn the_head_is_short_and_masked() {
        let dir = std::env::temp_dir().join(format!("ym-cli-skillhead-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("SKILL.md");
        let mut body = String::new();
        for n in 1..=50 {
            use std::fmt::Write as _;
            writeln!(body, "line {n}\u{7}").unwrap();
        }
        std::fs::write(&file, body).unwrap();
        let head = read_head(&file, 3).unwrap();
        assert_eq!(head, ["line 1", "line 2", "line 3"]);
        assert!(read_head(&dir.join("missing.md"), 3).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn short_queries_and_sources_send_nothing() {
        assert!(search(true, &["a".to_owned()]).is_err());
        let err = search(true, &["owner/repo".to_owned()])
            .unwrap_err()
            .to_string();
        assert!(err.contains("skills add owner/repo"), "{err}");
    }

    #[test]
    fn the_result_table_strips_control_characters() {
        let repos = vec![SkillRepo {
            name: "a/skills".to_owned(),
            description: Some("good\u{1b}[2J skills".to_owned()),
            stars: 1200,
            stars_label: "1.2k".to_owned(),
            updated: Some("9 Nov 2026".to_owned()),
        }];
        let mut table = repo_table(&repos);
        table.force_no_tty();
        let text = table.to_string();
        assert!(
            text.contains("good[2J skills") && text.contains("1.2k"),
            "{text}"
        );
        assert!(!text.contains('\u{1b}'));
    }
}
