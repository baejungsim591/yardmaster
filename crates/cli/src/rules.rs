//! `yardmaster rules fix`, `rules edit`, and `rules show`: change the instruction files
//! agents load (`CLAUDE.md`, `AGENTS.md`, `GEMINI.md`). The planning, the backup, and
//! the atomic write happen in `yardmaster_agents::write::rules`; this module finds the
//! file in the inventory, prints the diff, and asks for `--yes`.

use std::fmt::Write as _;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context};
use clap::Subcommand;
use yardmaster_agents::config::{inventory, Inventory, RuleKind, Scope};
use yardmaster_agents::usage::local_format;
use yardmaster_agents::write::rules::MAX_RULE_BYTES;
use yardmaster_agents::write::rules::{list_rule_backups, read_rule_backup, RuleBackup};
use yardmaster_agents::write::{
    apply_rule_edit, plan_drift_fix, plan_rule_edit, read_rule, rule_backup_dir, DiffLine, DiffTag,
    RuleChange, RuleEditPlan,
};
use yardmaster_core::redact::strip_control;
use yardmaster_core::Agent;

use super::config::tilde;
use super::plural;
use super::ui;
use super::write::{
    hints, not_applied, plan_footer, plan_table, report_summary, report_table, roots, Verb,
};

#[derive(Subcommand)]
pub(crate) enum RulesAction {
    /// Make a CLAUDE.md or GEMINI.md import the AGENTS.md next to it (dry run unless --yes)
    ///
    /// The file is replaced by one import line, so every agent loads the same text. The
    /// current file is backed up first; the diff shows what is dropped.
    Fix {
        /// The CLAUDE.md or GEMINI.md to fix (as `yardmaster config --what rules` shows
        /// it; a project's file is found when you run this inside that project)
        file: PathBuf,
        /// Actually write the file; without this flag only the diff is printed
        #[arg(long)]
        yes: bool,
    },
    /// Replace the text of a rule file with a file or standard input (dry run unless --yes)
    ///
    /// Works on CLAUDE.md, AGENTS.md, and GEMINI.md. The current file is backed up first;
    /// `rules show` prints the text to start from.
    Edit {
        /// The rule file to change
        file: PathBuf,
        /// The new text: a file, or `-` for standard input
        #[arg(long, value_name = "PATH|-")]
        from: PathBuf,
        /// Actually write the file; without this flag only the diff is printed
        #[arg(long)]
        yes: bool,
    },
    /// Print the text of a CLAUDE.md, AGENTS.md, or GEMINI.md, exactly as stored
    Show {
        /// The rule file to print
        file: PathBuf,
    },
    /// List the backups Yardmaster took before changing a rule file
    ///
    /// Without a file, every rule file that has backups. Each backup shows when it was
    /// taken, its size, and the lines restoring it would add and remove.
    Backups {
        /// The rule file (default: every rule file that has backups)
        file: Option<PathBuf>,
    },
    /// Put a rule file back to one of its backups (dry run unless --yes)
    ///
    /// A restore is an ordinary edit: the diff is shown first, and applying it backs up
    /// the current text, writes atomically, and reads the file back.
    Restore {
        /// The backup, as `rules backups` shows it (its full name, or its leading
        /// digits when they are unique)
        backup: String,
        /// Actually write the file; without this flag only the diff is printed
        #[arg(long)]
        yes: bool,
    },
}

pub(crate) fn run(json: bool, action: RulesAction) -> anyhow::Result<()> {
    let cwd = std::env::current_dir().ok();
    match action {
        RulesAction::Fix { file, yes } => {
            let inv = inventory_here(cwd.as_deref())?;
            let path = resolve(&file, cwd.as_deref(), |p| {
                inv.drift.iter().any(|d| d.left == p)
            });
            let plan = plan_drift_fix(&inv, &path)?;
            execute(json, yes, &plan, Verb::Fix)
        }
        RulesAction::Edit { file, from, yes } => {
            let text = read_new_text(&from)?;
            let inv = inventory_here(cwd.as_deref())?;
            let path = resolve(&file, cwd.as_deref(), |p| {
                inv.rules.iter().any(|r| r.path == p)
            });
            let plan = plan_rule_edit(&inv, &path, &text)?;
            execute(json, yes, &plan, Verb::Edit)
        }
        RulesAction::Show { file } => {
            let inv = inventory_here(cwd.as_deref())?;
            let path = resolve(&file, cwd.as_deref(), |p| {
                inv.rules.iter().any(|r| r.path == p)
            });
            print!("{}", read_rule(&inv, &path)?);
            Ok(())
        }
        RulesAction::Backups { file } => {
            let inv = inventory_here(cwd.as_deref())?;
            let file = file.map(|f| {
                resolve(&f, cwd.as_deref(), |p| {
                    inv.rules.iter().any(|r| r.path == p)
                })
            });
            backups(json, &inv, file.as_deref())
        }
        RulesAction::Restore { backup, yes } => {
            let inv = inventory_here(cwd.as_deref())?;
            restore(json, &inv, &backup, yes)
        }
    }
}

/// The backup folder, or why there is none.
fn backup_folder() -> anyhow::Result<PathBuf> {
    rule_backup_dir().context("no data folder known for the backups")
}

/// `rules backups`: the rule files that have backups, newest backup first.
fn backups(json: bool, inv: &Inventory, file: Option<&Path>) -> anyhow::Result<()> {
    let folder = backup_folder()?;
    let found = backups_of(inv, &folder, file)?;
    if json {
        let rows: Vec<_> = found
            .iter()
            .map(|(path, list)| serde_json::json!({ "file": path, "backups": list }))
            .collect();
        println!("{}", serde_json::to_string_pretty(&rows)?);
        return Ok(());
    }
    if found.is_empty() {
        println!(
            "{}",
            match file {
                Some(path) => format!("No backups of {}.", path.display()),
                None => "No rule file has backups yet.".to_owned(),
            }
        );
        return Ok(());
    }
    let home = yardmaster_agents::paths::home();
    println!("{}", backups_table(&found, home.as_deref()));
    println!(
        "{} in {}. `yardmaster rules restore <backup>` previews putting one back.",
        plural(
            found.iter().map(|(_, l)| l.len()).sum(),
            "backup",
            "backups"
        ),
        tilde(&folder, home.as_deref())
    );
    Ok(())
}

type Found = Vec<(PathBuf, Vec<RuleBackup>)>;

/// The backups of `file`, or of every rule file the inventory has that can be edited.
fn backups_of(inv: &Inventory, folder: &Path, file: Option<&Path>) -> anyhow::Result<Found> {
    if let Some(path) = file {
        let list = list_rule_backups(inv, path, folder)?;
        return Ok(if list.is_empty() {
            Vec::new()
        } else {
            vec![(path.to_path_buf(), list)]
        });
    }
    let mut out = Vec::new();
    for rule in &inv.rules {
        // A file that is not editable (a link, too large) has no backups to list.
        if let Ok(list) = list_rule_backups(inv, &rule.path, folder) {
            if !list.is_empty() {
                out.push((rule.path.clone(), list));
            }
        }
    }
    Ok(out)
}

fn backups_table(found: &Found, home: Option<&Path>) -> comfy_table::Table {
    let mut table = ui::table();
    table.set_header(["FILE", "BACKUP", "TAKEN", "SIZE", "RESTORE ADDS", "REMOVES"]);
    for column in 3..=5 {
        if let Some(c) = table.column_mut(column) {
            c.set_cell_alignment(comfy_table::CellAlignment::Right);
        }
    }
    for (path, list) in found {
        for b in list {
            table.add_row([
                tilde(path, home),
                b.name.clone(),
                local_format(b.taken_ms, "%Y-%m-%d %H:%M"),
                super::human_bytes(b.bytes),
                format!("+{}", b.added),
                format!("−{}", b.removed),
            ]);
        }
    }
    table
}

/// `rules restore <backup>`: find which rule file the backup belongs to, then plan it
/// as an edit with the backup's text.
fn restore(json: bool, inv: &Inventory, wanted: &str, yes: bool) -> anyhow::Result<()> {
    let folder = backup_folder()?;
    let (path, name) = find_backup(inv, &folder, wanted)?;
    let text = read_rule_backup(inv, &path, &folder, &name)?;
    let plan = plan_rule_edit(inv, &path, &text)?;
    if !json {
        let taken = name
            .split_once('-')
            .and_then(|(ms, _)| ms.parse::<u64>().ok())
            .map_or_else(String::new, |ms| {
                format!(" taken {}", local_format(ms, "%Y-%m-%d %H:%M"))
            });
        println!("Restoring from the backup{taken}");
    }
    execute(json, yes, &plan, Verb::Edit)
}

/// The rule file and the full backup name `wanted` means: a full name, or leading
/// digits (at least 6) that only one backup starts with.
fn find_backup(inv: &Inventory, folder: &Path, wanted: &str) -> anyhow::Result<(PathBuf, String)> {
    let wanted = wanted.trim();
    let mut matches: Vec<(PathBuf, String)> = Vec::new();
    for (path, list) in backups_of(inv, folder, None)? {
        for b in list {
            if b.name == wanted || (wanted.len() >= 6 && b.name.starts_with(wanted)) {
                matches.push((path.clone(), b.name));
            }
        }
    }
    match matches.as_slice() {
        [one] => Ok(one.clone()),
        [] => {
            // The listing keeps the newest 20 per file; an exact older name still works.
            for rule in &inv.rules {
                if read_rule_backup(inv, &rule.path, folder, wanted).is_ok() {
                    return Ok((rule.path.clone(), wanted.to_owned()));
                }
            }
            bail!(
                "no backup matches '{}' (see `yardmaster rules backups`)",
                strip_control(wanted)
            )
        }
        _ => bail!(
            "'{}' matches several backups; give more of its name",
            strip_control(wanted)
        ),
    }
}

/// The inventory with the folders sessions ran in and the current folder (as given and
/// resolved) as project hints, so a project's rule files are found.
pub(crate) fn inventory_here(cwd: Option<&Path>) -> anyhow::Result<Inventory> {
    let roots = roots()?;
    let scan = yardmaster_agents::scan_all();
    let canonical = cwd.and_then(|c| c.canonicalize().ok());
    let hints = hints(
        scan.sessions.iter().filter_map(|s| s.cwd.clone()),
        cwd.map(Path::to_path_buf),
    );
    let hints = hints_with(hints, canonical);
    Ok(inventory(&roots, &hints))
}

/// `hints` plus one more folder, unless it is already there.
fn hints_with(mut hints: Vec<PathBuf>, extra: Option<PathBuf>) -> Vec<PathBuf> {
    if let Some(extra) = extra {
        if !hints.contains(&extra) {
            hints.push(extra);
        }
    }
    hints
}

/// The new text, from a file or (`-`) standard input. At most one byte more than the
/// library accepts is read, so a huge input is refused by the library, not slurped.
fn read_new_text(from: &Path) -> anyhow::Result<String> {
    let limit = MAX_RULE_BYTES as u64 + 1;
    let mut bytes = Vec::new();
    if from.as_os_str() == "-" {
        std::io::stdin()
            .lock()
            .take(limit)
            .read_to_end(&mut bytes)
            .context("could not read standard input")?;
    } else {
        std::fs::File::open(from)
            .with_context(|| format!("could not open {}", from.display()))?
            .take(limit)
            .read_to_end(&mut bytes)
            .with_context(|| format!("could not read {}", from.display()))?;
    }
    String::from_utf8(bytes).map_err(|_| anyhow::anyhow!("the new text is not UTF-8"))
}

/// The paths `arg` can mean: as given (relative ones against `cwd`), then the
/// canonical form when that differs.
fn candidates(arg: &Path, cwd: Option<&Path>) -> Vec<PathBuf> {
    let absolute = match cwd {
        Some(cwd) if arg.is_relative() => cwd.join(arg),
        _ => arg.to_path_buf(),
    };
    // Collecting the components drops the `.` in `./CLAUDE.md`.
    let absolute: PathBuf = absolute.components().collect();
    let mut out = vec![absolute.clone()];
    if let Ok(canonical) = absolute.canonicalize() {
        if canonical != absolute {
            out.push(canonical);
        }
    }
    out
}

/// The first candidate the inventory knows, else the first (the library then explains
/// that it is not a rule file it found).
fn resolve(arg: &Path, cwd: Option<&Path>, known: impl Fn(&Path) -> bool) -> PathBuf {
    let all = candidates(arg, cwd);
    all.iter()
        .find(|p| known(p))
        .or_else(|| all.first())
        .cloned()
        .unwrap_or_else(|| arg.to_path_buf())
}

/// The dry run, or (with `yes` and something to write) the apply. Exits 1 when the
/// write was asked for and did not happen.
fn execute(json: bool, yes: bool, plan: &RuleEditPlan, verb: Verb) -> anyhow::Result<()> {
    if !(yes && plan.writes()) {
        if json {
            println!("{}", serde_json::to_string_pretty(plan)?);
        } else {
            let home = yardmaster_agents::paths::home();
            println!("{}", header(plan, home.as_deref()));
            if !plan.diff.is_empty() {
                println!();
                println!("{}", render_diff(&plan.diff, ui::color_enabled()));
            }
            println!("{}", counts(plan));
            println!("{}", plan_table(std::slice::from_ref(&plan.step), verb));
            println!("{}", plan_footer(usize::from(plan.writes())));
        }
        return Ok(());
    }
    let Some(backups) = rule_backup_dir() else {
        bail!("no data folder known to keep the backup in");
    };
    let report = apply_rule_edit(plan, &backups);
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        let home = yardmaster_agents::paths::home();
        println!("{}", header(plan, home.as_deref()));
        println!("{}", report_table(&report.results));
        println!("{}", report_summary(&report));
    }
    if not_applied(&report) {
        std::process::exit(1);
    }
    Ok(())
}

/// The file, what it is, who reads it, and for a drift fix what it becomes and what
/// stops loading.
fn header(plan: &RuleEditPlan, home: Option<&Path>) -> String {
    header_of(
        &plan.path,
        plan.kind,
        (plan.scope, plan.project.as_deref()),
        &plan.readers,
        &plan.change,
        home,
    )
}

fn header_of(
    path: &Path,
    kind: RuleKind,
    place: (Scope, Option<&Path>),
    readers: &[Agent],
    change: &RuleChange,
    home: Option<&Path>,
) -> String {
    let readers: Vec<String> = readers.iter().map(Agent::label).collect();
    let scope = match place {
        (Scope::User, _) | (_, None) => place.0.label().to_owned(),
        (scope, Some(project)) => format!("{} {}", scope.label(), tilde(project, home)),
    };
    let mut out = format!(
        "{} ({}, {scope}, read by {})",
        tilde(path, home),
        kind.label(),
        readers.join(", ")
    );
    if let RuleChange::DriftFix {
        import,
        lines_only_here,
        ..
    } = change
    {
        let _ = write!(out, "\n  becomes `{}`", strip_control(import));
        if *lines_only_here > 0 {
            let _ = write!(
                out,
                "\nwarning: {} only in this file will no longer load (kept in the backup)",
                super::plural(*lines_only_here, "line", "lines")
            );
        }
    }
    out
}

/// `+3 −1`
fn counts(plan: &RuleEditPlan) -> String {
    format!("+{} −{}", plan.added, plan.removed)
}

const RED: &str = "\u{1b}[31m";
const GREEN: &str = "\u{1b}[32m";
const DIM: &str = "\u{1b}[2m";
const RESET: &str = "\u{1b}[0m";

/// A unified-style diff: both line numbers, a `-`, `+`, or space, then the line; `…`
/// where unchanged lines were left out. Colored only when asked to.
pub(crate) fn render_diff(diff: &[DiffLine], color: bool) -> String {
    let width = diff
        .iter()
        .flat_map(|l| [l.old, l.new])
        .flatten()
        .max()
        .map_or(1, |n| n.to_string().len());
    let number = |n: Option<u32>| n.map_or_else(|| " ".repeat(width), |n| format!("{n:>width$}"));
    let mut lines = Vec::with_capacity(diff.len());
    for line in diff {
        let text = strip_control(&line.text);
        let (prefix, paint) = match line.tag {
            DiffTag::Context => (' ', None),
            DiffTag::Add => ('+', Some(GREEN)),
            DiffTag::Remove => ('-', Some(RED)),
            DiffTag::Gap => {
                lines.push(if color {
                    format!("{DIM}…{RESET}")
                } else {
                    "…".to_owned()
                });
                continue;
            }
        };
        let row = format!("{} {} {prefix} {text}", number(line.old), number(line.new));
        lines.push(match paint {
            Some(code) if color => format!("{code}{row}{RESET}"),
            _ => row,
        });
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct Rules {
        #[command(subcommand)]
        action: RulesAction,
    }

    fn line(tag: DiffTag, old: Option<u32>, new: Option<u32>, text: &str) -> DiffLine {
        DiffLine {
            tag,
            old,
            new,
            text: text.to_owned(),
        }
    }

    fn sample() -> Vec<DiffLine> {
        vec![
            line(DiffTag::Context, Some(1), Some(1), "# Rules"),
            line(DiffTag::Remove, Some(2), None, "old"),
            line(DiffTag::Add, None, Some(2), "new"),
            line(DiffTag::Gap, None, None, ""),
            line(DiffTag::Context, Some(10), Some(10), "end"),
        ]
    }

    #[test]
    fn the_header_names_the_file_its_readers_and_what_a_fix_costs() {
        let home = Path::new("/home/me");
        let project = PathBuf::from("/home/me/app");
        let path = PathBuf::from("/home/me/app/CLAUDE.md");
        let fix = RuleChange::DriftFix {
            agents_md: PathBuf::from("/home/me/app/AGENTS.md"),
            import: "@AGENTS.md".to_owned(),
            lines_only_here: 3,
        };
        let out = header_of(
            &path,
            RuleKind::ClaudeMd,
            (Scope::Project, Some(&project)),
            &[Agent::ClaudeCode],
            &fix,
            Some(home),
        );
        assert_eq!(
            out,
            "~/app/CLAUDE.md (CLAUDE.md, project ~/app, read by Claude Code)\n  becomes `@AGENTS.md`\nwarning: 3 lines only in this file will no longer load (kept in the backup)"
        );
        let clean = RuleChange::DriftFix {
            agents_md: PathBuf::from("/home/me/app/AGENTS.md"),
            import: "@AGENTS.md".to_owned(),
            lines_only_here: 0,
        };
        let out = header_of(
            &path,
            RuleKind::ClaudeMd,
            (Scope::User, None),
            &[Agent::ClaudeCode, Agent::OpenCode],
            &clean,
            None,
        );
        assert!(out.contains("user, read by Claude Code, OpenCode"), "{out}");
        assert!(!out.contains("warning"), "{out}");
        let edit = header_of(
            &path,
            RuleKind::AgentsMd,
            (Scope::Project, None),
            &[Agent::Codex],
            &RuleChange::Edit,
            None,
        );
        assert!(!edit.contains("becomes"), "{edit}");
    }

    #[test]
    fn a_diff_without_color_has_numbers_prefixes_and_a_gap() {
        let out = render_diff(&sample(), false);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[0], " 1  1   # Rules");
        assert_eq!(lines[1], " 2    - old");
        assert_eq!(lines[2], "    2 + new");
        assert_eq!(lines[3], "…");
        assert_eq!(lines[4], "10 10   end");
        assert!(!out.contains('\u{1b}'));
    }

    #[test]
    fn a_diff_with_color_paints_only_changes_and_gaps() {
        let out = render_diff(&sample(), true);
        let lines: Vec<&str> = out.lines().collect();
        assert!(lines[0].starts_with(' ') && !lines[0].contains('\u{1b}'));
        assert!(lines[1].starts_with(RED) && lines[1].ends_with(RESET));
        assert!(lines[2].starts_with(GREEN) && lines[2].ends_with(RESET));
        assert!(lines[3].starts_with(DIM));
    }

    #[test]
    fn a_diff_never_passes_terminal_escapes_through() {
        let out = render_diff(
            &[line(DiffTag::Add, None, Some(1), "\u{1b}[31mx\u{1b}[0m")],
            false,
        );
        assert!(!out.contains('\u{1b}'), "{out:?}");
    }

    #[test]
    fn relative_paths_resolve_against_the_current_folder() {
        let cwd = Path::new("/work/app");
        let got = candidates(Path::new("CLAUDE.md"), Some(cwd));
        assert_eq!(got[0], PathBuf::from("/work/app/CLAUDE.md"));
        let abs = candidates(Path::new("/x/CLAUDE.md"), Some(cwd));
        assert_eq!(abs[0], PathBuf::from("/x/CLAUDE.md"));
        assert_eq!(
            candidates(Path::new("a.md"), None)[0],
            PathBuf::from("a.md")
        );
    }

    #[test]
    fn the_canonical_path_is_tried_after_the_given_one() {
        let dir = std::env::temp_dir().join(format!("ym-rules-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("real")).expect("dir");
        std::fs::write(dir.join("real/CLAUDE.md"), "x").expect("file");
        let given = dir.join("real/../real/CLAUDE.md");
        let got = candidates(&given, None);
        let canonical = given.canonicalize().expect("canonical");
        assert_eq!(got.last(), Some(&canonical));
        // The inventory knows the canonical form only: it is picked.
        let picked = resolve(&given, None, |p| p == canonical);
        assert_eq!(picked, canonical);
        // It knows the given form: that wins.
        let picked = resolve(&given, None, |p| p == given);
        assert_eq!(picked, given);
        // It knows neither: the first, so the library names it in its error.
        assert_eq!(resolve(&given, None, |_| false), given);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn extra_hints_are_added_once() {
        let base = vec![PathBuf::from("/a")];
        assert_eq!(hints_with(base.clone(), None), base);
        assert_eq!(hints_with(base.clone(), Some(PathBuf::from("/a"))), base);
        assert_eq!(
            hints_with(base, Some(PathBuf::from("/b"))),
            vec![PathBuf::from("/a"), PathBuf::from("/b")]
        );
    }

    #[test]
    fn edit_needs_a_source_and_fix_a_file() {
        assert!(Rules::try_parse_from(["t", "edit", "CLAUDE.md"]).is_err());
        assert!(Rules::try_parse_from(["t", "fix"]).is_err());
        assert!(Rules::try_parse_from(["t", "show"]).is_err());
        let parsed =
            Rules::try_parse_from(["t", "edit", "CLAUDE.md", "--from", "-", "--yes"]).expect("ok");
        let RulesAction::Edit { file, from, yes } = parsed.action else {
            panic!("expected edit");
        };
        assert_eq!(file, PathBuf::from("CLAUDE.md"));
        assert_eq!(from.as_os_str(), "-");
        assert!(yes);
    }
}
