//! `yardmaster usage`: tokens per day, project, model, or session, and Codex's limits.

use std::path::PathBuf;

use clap::ValueEnum;
use comfy_table::{presets::UTF8_FULL_CONDENSED, Cell, CellAlignment, ContentArrangement, Table};
use yardmaster_agents::usage::{local_format, window_label};
use yardmaster_agents::{usage, RateLimits, TokenTotals, UsageOptions, UsageReport};

use super::{human_count, plural, truncate, AgentFilter};

/// How `yardmaster usage` breaks the period down.
#[derive(Clone, Copy, Default, ValueEnum)]
pub(crate) enum By {
    #[default]
    Day,
    Agent,
    Project,
    Model,
    Session,
}

pub(crate) fn run(
    json: bool,
    days: u32,
    by: By,
    agent: Option<AgentFilter>,
    project: Option<PathBuf>,
    limit: usize,
) -> anyhow::Result<()> {
    let scan = yardmaster_agents::scan_all();
    let options = UsageOptions {
        days,
        agent: agent.map(AgentFilter::agent),
        project,
    };
    let report = usage(&scan.sessions, &options);
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }

    println!("{}", heading(&report, days));
    if report.session_count > 0 {
        let mut table = Table::new();
        table
            .load_preset(UTF8_FULL_CONDENSED)
            .set_content_arrangement(ContentArrangement::Dynamic);
        let first = match by {
            By::Day => "DAY",
            By::Agent => "AGENT",
            By::Project => "PROJECT",
            By::Model => "MODEL",
            By::Session => "SESSION",
        };
        table.set_header([
            first,
            "TOTAL",
            "INPUT",
            "OUTPUT",
            "CACHE READ",
            "CACHE WRITE",
            "SESSIONS",
        ]);
        let rows = rows(&report, &scan.sessions, by);
        let shown = if limit == 0 { rows.len() } else { limit };
        for (label, tokens, sessions) in rows.iter().take(shown) {
            table.add_row(token_row(label.clone(), tokens, sessions));
        }
        right_align(&mut table);
        println!("{table}");
        if rows.len() > shown {
            println!("… and {} more, smaller", rows.len() - shown);
        }
        if report.agents.len() > 1 {
            let split = report
                .agents
                .iter()
                .map(|a| format!("{} {}", a.key, human_count(a.tokens.total())))
                .collect::<Vec<_>>()
                .join(" · ");
            println!("{split}");
        }
    }
    if let Some(limits) = &report.rate_limits {
        println!("{}", limits_line(limits, now_ms()));
    }
    for note in &scan.notes {
        eprintln!("note: {note}");
    }
    Ok(())
}

fn heading(report: &UsageReport, days: u32) -> String {
    let period = match (days, report.from.as_deref()) {
        (1, _) => format!("Today ({})", report.to),
        (0, Some(from)) => format!("Since {from}"),
        (0, None) => "All time".to_owned(),
        (n, Some(from)) => format!("Last {n} days ({from} – {})", report.to),
        (n, None) => format!("Last {n} days"),
    };
    if report.session_count == 0 {
        return format!("{period}: no token use recorded.");
    }
    format!(
        "{period}: {} tokens in {}",
        human_count(report.total.total()),
        plural(report.session_count, "session", "sessions"),
    )
}

type Row = (String, TokenTotals, String);

fn rows(report: &UsageReport, sessions: &[yardmaster_agents::Session], by: By) -> Vec<Row> {
    let groups = |list: &[yardmaster_agents::GroupUsage], empty: &str| -> Vec<Row> {
        list.iter()
            .map(|g| {
                let key = if g.key.is_empty() {
                    empty.to_owned()
                } else {
                    g.key.clone()
                };
                (key, g.tokens, g.sessions.to_string())
            })
            .collect()
    };
    match by {
        By::Day => report
            .days
            .iter()
            .rev()
            .map(|d| {
                let count = if d.sessions == 0 {
                    String::new()
                } else {
                    d.sessions.to_string()
                };
                (format!("{} {}", d.weekday, d.date), d.tokens, count)
            })
            .collect(),
        By::Agent => groups(&report.agents, "unknown"),
        By::Project => groups(&report.projects, "(no folder)"),
        By::Model => groups(&report.models, "(not recorded)"),
        By::Session => report
            .sessions
            .iter()
            .map(|u| {
                let s = sessions.get(u.index);
                let project = s
                    .and_then(|s| s.cwd.as_deref())
                    .and_then(std::path::Path::file_name)
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let title = s
                    .and_then(|s| s.title.as_deref().or(s.first_prompt.as_deref()))
                    .map(|t| truncate(&yardmaster_core::redact::strip_control(t), 40))
                    .unwrap_or_default();
                let short: String = u.id.chars().take(8).collect();
                let label = [short, project, title]
                    .into_iter()
                    .filter(|p| !p.is_empty())
                    .collect::<Vec<_>>()
                    .join("  ");
                (label, u.tokens, u.agent.label())
            })
            .collect(),
    }
}

fn token_row(label: String, t: &TokenTotals, sessions: &str) -> Vec<Cell> {
    let count = |n: u64| {
        if n == 0 {
            String::new()
        } else {
            human_count(n)
        }
    };
    vec![
        Cell::new(label),
        Cell::new(count(t.total())),
        Cell::new(count(t.input)),
        Cell::new(count(t.output)),
        Cell::new(count(t.cache_read)),
        Cell::new(count(t.cache_write)),
        Cell::new(sessions),
    ]
}

fn right_align(table: &mut Table) {
    for i in 1..=6 {
        if let Some(column) = table.column_mut(i) {
            column.set_cell_alignment(CellAlignment::Right);
        }
    }
}

/// `Codex limits (Plus, as of Sat 3 Oct 14:05): 5-hour 12% used, resets 16:00 · …`
pub(crate) fn limits_line(limits: &RateLimits, now_ms: u64) -> String {
    let plan = limits
        .plan
        .as_deref()
        .map(|p| format!("{p} plan, "))
        .unwrap_or_default();
    let windows = limits
        .windows
        .iter()
        .map(|w| {
            let reset = match w.resets_at_ms {
                Some(at) if at <= now_ms => ", reset since".to_owned(),
                Some(at) if at - now_ms < 24 * 3_600_000 => {
                    format!(", resets {}", local_format(at, "%H:%M"))
                }
                Some(at) => format!(", resets {}", local_format(at, "%a %-d %b")),
                None => String::new(),
            };
            format!(
                "{} {:.0}% used{reset}",
                window_label(w.window_minutes),
                w.used_percent
            )
        })
        .collect::<Vec<_>>()
        .join(" · ");
    format!(
        "Codex limits ({plan}as of {}): {windows}",
        local_format(limits.at_ms, "%a %-d %b %H:%M")
    )
}

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// `yardmaster limits`: Codex's newest plan limits from the tail of its latest
/// rollout, without a session scan.
pub fn limits(json: bool) -> anyhow::Result<()> {
    let root = yardmaster_agents::ConfigRoots::detect().and_then(|r| r.codex);
    let limits = root.as_deref().and_then(yardmaster_agents::codex_limits);
    if json {
        println!("{}", serde_json::to_string_pretty(&limits)?);
        return Ok(());
    }
    match limits {
        Some(l) => println!("{}", limits_line(&l, now_ms())),
        None => println!("No Codex limits found (no recent rollout under ~/.codex/sessions)."),
    }
    Ok(())
}
