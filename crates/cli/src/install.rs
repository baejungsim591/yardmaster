//! `yardmaster skills add`: install a skill from GitHub into `~/.agents/skills`. The
//! fetching, reading, and writing happen in `yardmaster_agents::write::install`; this
//! module prints the dry run (what would be written, and the `SKILL.md` text) and asks
//! for `--yes`.
//!
//! Everything printed comes from a repository the user does not control, so control
//! characters are stripped from it before it reaches the terminal.

use std::fmt::Write as _;
use std::path::Path;

use yardmaster_agents::write::{
    apply_skill_install, parse_skill_source, plan_skill_install, SkillFile, SkillInstallPlan,
};
use yardmaster_core::redact::strip_control;

use super::config::tilde;
use super::write::{
    grid, not_applied, plan_footer, plan_table, report_summary, report_table, roots, Verb,
};
use super::{human_bytes, plural};

/// Lines of `SKILL.md` shown in the dry run.
const PREVIEW_LINES: usize = 40;
/// Commit characters shown.
const SHORT_COMMIT: usize = 12;

pub(crate) fn run(json: bool, spec: &str, yes: bool) -> anyhow::Result<()> {
    let roots = roots()?;
    // A spec that cannot be right is refused before anything is fetched.
    parse_skill_source(spec)?;
    if !json {
        eprintln!("Fetching {spec} from GitHub (git clone --depth 1)…");
    }
    let plan = plan_skill_install(&roots, spec)?;
    if !(yes && plan.writes()) {
        if json {
            println!("{}", serde_json::to_string_pretty(&plan)?);
        } else {
            let home = yardmaster_agents::paths::home();
            print!("{}", describe(&plan, home.as_deref()));
            println!(
                "{}",
                plan_table(std::slice::from_ref(&plan.step), Verb::Add)
            );
            println!("{}", plan_footer(usize::from(plan.writes())));
        }
        // Asked to install and the plan refuses: say so in the exit code too.
        if yes {
            std::process::exit(1);
        }
        return Ok(());
    }
    let report = apply_skill_install(&plan);
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("{}", report_table(&report.results));
        println!("{}", report_summary(&report));
        if report.done() > 0 {
            println!(
                "Share it with your agents: yardmaster skills link {}",
                strip_control(&plan.name)
            );
        }
    }
    if not_applied(&report) {
        std::process::exit(1);
    }
    Ok(())
}

/// Everything above the step table: where the skill is from, what it is, its files,
/// the problems and sibling skills, and the start of `SKILL.md`.
fn describe(plan: &SkillInstallPlan, home: Option<&Path>) -> String {
    let mut out = String::new();
    let commit: String = plan.commit.chars().take(SHORT_COMMIT).collect();
    let _ = writeln!(
        out,
        "Skill {} from {} @ {}",
        strip_control(&plan.name),
        strip_control(&plan.source),
        strip_control(&commit)
    );
    let folder = if plan.folder.is_empty() {
        "(repository root)"
    } else {
        &plan.folder
    };
    let _ = writeln!(out, "  folder  {}", strip_control(folder));
    if let Some(about) = plan.description.as_deref().filter(|d| !d.is_empty()) {
        let _ = writeln!(out, "  about   {}", strip_control(about));
    }
    if !plan.target.as_os_str().is_empty() {
        let _ = writeln!(out, "  target  {}", tilde(&plan.target, home));
    }
    if !plan.files.is_empty() {
        out.push('\n');
        let _ = writeln!(out, "{}", files_table(&plan.files));
        let _ = writeln!(
            out,
            "{}, {}",
            plural(plan.files.len(), "file", "files"),
            human_bytes(plan.total_bytes)
        );
    }
    if !plan.problems.is_empty() {
        out.push_str("\nProblems:\n");
        for problem in &plan.problems {
            let _ = writeln!(out, "  - {}", strip_control(problem));
        }
    }
    if !plan.others.is_empty() {
        let _ = writeln!(out, "\nOther skills in this repository (pick one with `yardmaster skills add {}/<folder>`):",
            repo_of(&plan.source)
        );
        for other in &plan.others {
            let _ = writeln!(out, "  {}", strip_control(other));
        }
    }
    if !plan.skill_md.is_empty() {
        out.push_str("\nSKILL.md:\n");
        out.push_str(&preview(&plan.skill_md, plan.skill_md_truncated));
    }
    out.push('\n');
    out
}

/// `owner/repo` of a source written `owner/repo[/path][@ref]`.
fn repo_of(source: &str) -> String {
    source
        .split('@')
        .next()
        .unwrap_or(source)
        .splitn(3, '/')
        .take(2)
        .collect::<Vec<_>>()
        .join("/")
}

fn files_table(files: &[SkillFile]) -> comfy_table::Table {
    let mut table = grid(["PATH", "SIZE", "EXEC"]);
    for file in files {
        table.add_row([
            strip_control(&file.path),
            human_bytes(file.bytes),
            if file.executable { "yes" } else { "" }.to_owned(),
        ]);
    }
    table
}

/// The first lines of `SKILL.md`, indented, with a note when there are more.
fn preview(text: &str, cut: bool) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = String::new();
    for line in lines.iter().take(PREVIEW_LINES) {
        out.push_str("  ");
        out.push_str(&strip_control(line));
        out.push('\n');
    }
    let hidden = lines.len().saturating_sub(PREVIEW_LINES);
    if hidden > 0 {
        let _ = writeln!(
            out,
            "  … {hidden} more {}, full text with --json",
            if hidden == 1 { "line" } else { "lines" }
        );
    } else if cut {
        out.push_str("  … cut here, full text with --json\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_repo_comes_from_any_source_form() {
        for spec in ["a/b", "a/b/skills/x", "a/b@main", "a/b/skills/x@v1"] {
            let source = parse_skill_source(spec).expect("parses");
            assert_eq!(repo_of(&source.display()), "a/b", "{spec}");
        }
    }

    #[test]
    fn the_preview_cuts_at_forty_lines_and_says_how_many_are_left() {
        let short = "a\nb\n";
        assert_eq!(preview(short, false), "  a\n  b\n");
        let long = (0..45).fold(String::new(), |mut acc, i| {
            let _ = writeln!(acc, "line {i}");
            acc
        });
        let out = preview(&long, false);
        assert!(out.contains("line 39") && !out.contains("line 40"), "{out}");
        assert!(
            out.ends_with("  … 5 more lines, full text with --json\n"),
            "{out}"
        );
        assert!(preview("x\n", true).contains("cut here"));
    }

    #[test]
    fn the_preview_strips_terminal_escapes() {
        let out = preview("\u{1b}[31mred\u{1b}[0m\n", false);
        assert!(!out.contains('\u{1b}'), "{out:?}");
    }

    #[test]
    fn the_file_table_marks_executables() {
        let files = vec![
            SkillFile {
                path: "SKILL.md".to_owned(),
                bytes: 120,
                executable: false,
            },
            SkillFile {
                path: "run.sh".to_owned(),
                bytes: 2048,
                executable: true,
            },
        ];
        let mut table = files_table(&files);
        table.force_no_tty();
        let out = table.to_string();
        let script = out.lines().find(|l| l.contains("run.sh")).expect("row");
        assert!(
            script.contains("2.0 KB") && script.contains("yes"),
            "{script}"
        );
        let md = out.lines().find(|l| l.contains("SKILL.md")).expect("row");
        assert!(!md.contains("yes"), "{md}");
        assert!(out.contains("PATH") && out.contains("SIZE") && out.contains("EXEC"));
    }
}
