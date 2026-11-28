//! `yardmaster limits relay --install` and `--uninstall`: set up (or undo) Claude Code's
//! status line so its plan limits reach Yardmaster. The plan, the backup, the atomic
//! write, and the read-back are `yardmaster_agents::write::statusline`; this module
//! prints the dry run and the diff and asks for `--yes`, as `rules fix` does. The relay
//! command points at this very binary (`std::env::current_exe`), as the app's setup
//! points at the app.

use std::fmt::Write as _;
use std::path::Path;

use anyhow::{bail, Context};
use yardmaster_agents::write::{
    apply_statusline, plan_statusline_relay, plan_statusline_unrelay, rule_backup_dir, DiffLine,
    StatusLineChange, StatusLinePlan, WriteReport,
};
use yardmaster_agents::ConfigRoots;
use yardmaster_core::redact::{redact_text, strip_control};

use super::config::tilde;
use super::rules::render_diff;
use super::ui;
use super::write::{not_applied, plan_footer, plan_table, report_summary, report_table, Verb};

/// Which way to change the status line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Direction {
    Install,
    Uninstall,
}

/// The dry run, or (with `yes` and something to write) the apply. Exits 1 when the
/// write was asked for and did not happen.
pub(crate) fn run(json: bool, direction: Direction, yes: bool) -> anyhow::Result<()> {
    let Some(claude) = ConfigRoots::detect().and_then(|r| r.claude) else {
        bail!("Claude Code's folder is not known");
    };
    let exe = std::env::current_exe().context("could not find this program's own path")?;
    let plan = plan(&claude, &exe, direction)?;
    let backups = rule_backup_dir();
    let report = print(json, yes, &plan, &exe, backups.as_deref())?;
    if report.as_ref().is_some_and(not_applied) {
        std::process::exit(1);
    }
    Ok(())
}

fn plan(claude: &Path, exe: &Path, direction: Direction) -> anyhow::Result<StatusLinePlan> {
    Ok(match direction {
        Direction::Install => plan_statusline_relay(claude, exe)?,
        Direction::Uninstall => plan_statusline_unrelay(claude)?,
    })
}

/// Print the dry run, or apply and print the result. Returns the report when applied.
fn print(
    json: bool,
    yes: bool,
    plan: &StatusLinePlan,
    exe: &Path,
    backups: Option<&Path>,
) -> anyhow::Result<Option<WriteReport>> {
    let home = yardmaster_agents::paths::home();
    let home = home.as_deref();
    if !(yes && plan.writes()) {
        if json {
            println!("{}", serde_json::to_string_pretty(plan)?);
            return Ok(None);
        }
        println!("{}", header(plan, exe, home));
        let diff = redacted(&plan.diff);
        if !diff.is_empty() {
            println!();
            println!("{}", render_diff(&diff, ui::color_enabled()));
        }
        println!("+{} −{}", plan.added, plan.removed);
        println!("{}", plan_table(&[safe_step(plan)], Verb::Edit));
        println!("{}", plan_footer(usize::from(plan.writes())));
        return Ok(None);
    }
    let Some(backups) = backups else {
        bail!("no data folder known to keep the backup in");
    };
    let report = apply_statusline(plan, backups);
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("{}", header(plan, exe, home));
        println!("{}", report_table(&report.results));
        println!("{}", report_summary(&report));
    }
    Ok(Some(report))
}

/// What the change is, in a sentence, then where.
fn headline(change: Option<&StatusLineChange>) -> String {
    match change {
        Some(StatusLineChange::Add) => {
            "Adds a status line that hands its input to Yardmaster and shows the limits".to_owned()
        }
        Some(StatusLineChange::Wrap { command }) => format!(
            "Your status line ({}) keeps running; its input goes to Yardmaster first",
            redact_text(&strip_control(command))
        ),
        Some(StatusLineChange::Unwrap { command }) => format!(
            "Your status line goes back to {}",
            redact_text(&strip_control(command))
        ),
        Some(StatusLineChange::Remove) => "Removes the status line Yardmaster added".to_owned(),
        None => "Claude Code's status line".to_owned(),
    }
}

fn header(plan: &StatusLinePlan, exe: &Path, home: Option<&Path>) -> String {
    let mut out = format!(
        "{} (Claude Code, user settings)\n{}",
        tilde(&plan.path, home),
        headline(plan.change.as_ref())
    );
    if matches!(
        plan.change,
        Some(StatusLineChange::Add | StatusLineChange::Wrap { .. })
    ) {
        let _ = write!(out, "\nThe relay runs {}", tilde(exe, home));
    }
    out
}

/// The diff with credentials masked: its context lines come from `settings.json`.
fn redacted(diff: &[DiffLine]) -> Vec<DiffLine> {
    diff.iter()
        .map(|line| DiffLine {
            text: redact_text(&line.text),
            ..line.clone()
        })
        .collect()
}

/// The plan's one step with its detail masked.
fn safe_step(plan: &StatusLinePlan) -> yardmaster_agents::write::Planned {
    let mut step = plan.step.clone();
    step.detail = redact_text(&strip_control(&step.detail));
    step
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use yardmaster_agents::write::Outcome;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ym-cli-relay-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_dry_run_changes_nothing_and_apply_installs_then_undoes() {
        let claude = temp("claude");
        let backups = temp("backups");
        let settings = claude.join("settings.json");
        std::fs::write(&settings, "{\n  \"theme\": \"dark\"\n}\n").unwrap();
        let before = std::fs::read(&settings).unwrap();
        let exe = Path::new("/opt/yardmaster/bin/yardmaster");

        let plan = plan(&claude, exe, Direction::Install).unwrap();
        assert!(plan.writes());
        assert!(print(false, false, &plan, exe, Some(&backups))
            .unwrap()
            .is_none());
        assert_eq!(std::fs::read(&settings).unwrap(), before, "dry run wrote");
        assert!(header(&plan, exe, None).contains("The relay runs /opt/yardmaster/bin/yardmaster"));

        let report = print(false, true, &plan, exe, Some(&backups))
            .unwrap()
            .unwrap();
        assert_eq!(report.results[0].outcome, Outcome::Done, "{report:?}");
        let text = std::fs::read_to_string(&settings).unwrap();
        assert!(
            text.contains("/opt/yardmaster/bin/yardmaster' limits relay --print"),
            "{text}"
        );
        assert!(text.contains("\"theme\": \"dark\""), "{text}");

        // Undo restores the file byte for byte.
        let undo = plan_statusline_unrelay(&claude).unwrap();
        let report = print(false, true, &undo, exe, Some(&backups))
            .unwrap()
            .unwrap();
        assert_eq!(report.results[0].outcome, Outcome::Done, "{report:?}");
        assert!(!std::fs::read_to_string(&settings)
            .unwrap()
            .contains("statusLine"));
        let _ = std::fs::remove_dir_all(&claude);
        let _ = std::fs::remove_dir_all(&backups);
    }

    #[test]
    fn an_existing_status_line_is_wrapped_and_a_second_install_is_skipped() {
        let claude = temp("wrap");
        let backups = temp("wrap-backups");
        let settings = claude.join("settings.json");
        std::fs::write(
            &settings,
            "{\n  \"statusLine\": { \"type\": \"command\", \"command\": \"echo hi\" }\n}\n",
        )
        .unwrap();
        let exe = Path::new("/usr/local/bin/yardmaster");
        let plan1 = plan(&claude, exe, Direction::Install).unwrap();
        assert!(matches!(plan1.change, Some(StatusLineChange::Wrap { .. })));
        assert!(headline(plan1.change.as_ref()).contains("echo hi"));
        print(false, true, &plan1, exe, Some(&backups)).unwrap();
        let again = plan(&claude, exe, Direction::Install).unwrap();
        assert!(!again.writes(), "already installed");
        // `--yes` with nothing to write applies nothing.
        assert!(print(false, true, &again, exe, Some(&backups))
            .unwrap()
            .is_none());
        let undo = plan(&claude, exe, Direction::Uninstall).unwrap();
        print(false, true, &undo, exe, Some(&backups)).unwrap();
        let text = std::fs::read_to_string(&settings).unwrap();
        assert!(text.contains("\"command\": \"echo hi\""), "{text}");
        let _ = std::fs::remove_dir_all(&claude);
        let _ = std::fs::remove_dir_all(&backups);
    }

    #[test]
    fn diff_text_is_masked() {
        let diff = [DiffLine {
            tag: yardmaster_agents::write::DiffTag::Context,
            old: Some(1),
            new: Some(1),
            text:
                "  \"env\": { \"API_KEY\": \"sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789\" }"
                    .to_owned(),
        }];
        let shown = &redacted(&diff)[0].text;
        assert!(
            !shown.contains("abcdefghijklmnopqrstuvwxyz0123456789"),
            "{shown}"
        );
    }
}
