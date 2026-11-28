//! `yardmaster usage`: tokens per day, project, model, or session; `yardmaster limits`:
//! each tool's plan limits, and the relay that keeps Claude Code's.

use std::path::PathBuf;

use clap::{Subcommand, ValueEnum};
use comfy_table::{presets::UTF8_FULL_CONDENSED, Cell, CellAlignment, ContentArrangement, Table};
use yardmaster_agents::usage::{local_format, window_label};
use yardmaster_agents::{usage, AgentLimits, RateLimits, TokenTotals, UsageOptions, UsageReport};
use yardmaster_core::Agent;

use super::{human_count, plural, truncate, AgentFilter};

/// How `yardmaster usage` breaks the period down.
#[derive(Clone, Copy, Default, ValueEnum)]
pub(crate) enum By {
    #[default]
    Day,
    Agent,
    Project,
    Model,
    /// The company behind the model (Anthropic, DeepSeek, Moonshot AI, …)
    Provider,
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
            By::Provider => "PROVIDER",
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
    for u in &report.untracked {
        let noun = if u.sessions == 1 {
            "session"
        } else {
            "sessions"
        };
        println!(
            "Not counted: {} {} {noun} ({} keeps no token counts on disk)",
            u.sessions, u.label, u.label
        );
    }
    let claude = yardmaster_core::config::data_dir()
        .as_deref()
        .and_then(yardmaster_agents::claude_limits);
    for (agent, limits) in [
        (Agent::ClaudeCode, claude.as_ref()),
        (Agent::Codex, report.rate_limits.as_ref()),
    ] {
        if let Some(limits) = limits {
            println!("{}", limits_line(&agent.label(), limits, now_ms()));
        }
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
        By::Provider => groups(&report.providers, "(unknown)"),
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

/// `Codex limits (plus plan, as of Sat 3 Oct 14:05): 5-hour 12% used, resets 16:00 · …`.
/// A window past its reset reads 0 %: any use since would have brought a newer reading.
pub(crate) fn limits_line(agent: &str, limits: &RateLimits, now_ms: u64) -> String {
    let plan = limits
        .plan
        .as_deref()
        .map(|p| format!("{p} plan, "))
        .unwrap_or_default();
    let windows = limits
        .windows
        .iter()
        .map(|w| {
            let (used, reset) = match w.resets_at_ms {
                Some(at) if at <= now_ms => (0.0, format!(", reset {}", when(at, now_ms))),
                Some(at) => (w.used_percent, format!(", resets {}", when(at, now_ms))),
                None => (w.used_percent, String::new()),
            };
            let scope = w
                .scope
                .as_deref()
                .map(|s| format!(" ({s})"))
                .unwrap_or_default();
            format!(
                "{}{scope} {used:.0}% used{reset}",
                window_label(w.window_minutes)
            )
        })
        .collect::<Vec<_>>()
        .join(" · ");
    let resets = limits
        .resets
        .as_ref()
        .map(|r| {
            let expiry = r
                .next_expiry_ms
                .map(|at| format!(", soonest expires {}", when(at, now_ms)))
                .unwrap_or_default();
            format!(" · {} free reset(s){expiry}", r.available)
        })
        .unwrap_or_default();
    format!(
        "{agent} limits ({plan}as of {}): {windows}{resets}",
        local_format(limits.at_ms, "%a %-d %b %H:%M")
    )
}

/// `16:00` within a day of now, else `Thu 5 Nov`.
fn when(at_ms: u64, now_ms: u64) -> String {
    if at_ms.abs_diff(now_ms) < 24 * 3_600_000 {
        local_format(at_ms, "%H:%M")
    } else {
        local_format(at_ms, "%a %-d %b")
    }
}

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// `yardmaster limits relay`.
#[derive(Subcommand)]
pub(crate) enum LimitsAction {
    /// Keep Claude Code's plan limits from the JSON its statusLine command gets on
    /// stdin. Add `printf '%s' "$input" | yardmaster limits relay` to your statusLine
    /// script (after `input=$(cat)`); Yardmaster never edits Claude Code's settings.
    /// Only the limit numbers are kept; prints nothing unless --print
    Relay {
        /// Print a short line (`5h 13% · 7d 12%`) for a statusLine with nothing else
        #[arg(long)]
        print: bool,
    },
    /// Ask for Gemini's quota now: the Gemini app's local agent server (on
    /// 127.0.0.1, while the app runs) and, with --web, gemini.google.com with the
    /// cookie saved in the app's Settings. The reading is kept for `limits` and the app
    Gemini {
        /// Also ask gemini.google.com (needs a cookie saved in Settings → Limits)
        #[arg(long)]
        web: bool,
        /// Only ask gemini.google.com, not the local app
        #[arg(long, conflicts_with = "web")]
        web_only: bool,
    },
}

/// `yardmaster limits`: every tool's plan limits kept on this machine, without a
/// session scan.
pub fn limits(json: bool) -> anyhow::Result<()> {
    let codex = yardmaster_agents::ConfigRoots::detect().and_then(|r| r.codex);
    let data = yardmaster_core::config::data_dir();
    let all = yardmaster_agents::all_limits(codex.as_deref(), data.as_deref());
    if json {
        println!("{}", serde_json::to_string_pretty(&all)?);
        return Ok(());
    }
    let now = now_ms();
    for agent in [Agent::ClaudeCode, Agent::Codex] {
        match all.iter().find(|l| l.agent == agent) {
            Some(AgentLimits { limits, .. }) => println!("{}", limits_line(&agent.label(), limits, now)),
            None if agent == Agent::ClaudeCode => println!(
                "Claude Code: no reading yet. Pipe your statusLine input to `yardmaster limits relay` (see its --help)."
            ),
            None => println!("Codex: no limits found (no recent rollout under ~/.codex/sessions)."),
        }
    }
    if let Some(cursor) = all.iter().find(|l| l.agent == Agent::Cursor) {
        // Asked of cursor.com only when the app's Settings turn it on.
        println!("{}", limits_line("Cursor", &cursor.limits, now));
    }
    match all.iter().find(|l| l.agent == Agent::GeminiCli) {
        Some(gemini) => println!("{}", limits_line("Gemini", &gemini.limits, now)),
        None => println!(
            "Gemini: no reading yet. Run `yardmaster limits gemini` while the Gemini app is open, or turn it on in the app's Settings."
        ),
    }
    println!("OpenCode, Pi, Qwen Code, Kimi Code, and Copilot CLI keep no limits on disk.");
    Ok(())
}

/// `yardmaster limits gemini`: ask the sources now and print the reading, or why
/// there is none.
pub fn gemini(json: bool, web: bool, web_only: bool) -> anyhow::Result<()> {
    use yardmaster_agents::gemini_limits::{hub_dir, GeminiLimitsFetcher, GeminiRequest};
    let data_dir =
        yardmaster_core::config::data_dir().ok_or_else(|| anyhow::anyhow!("no data directory"))?;
    let request = GeminiRequest {
        local: !web_only,
        web: web || web_only,
        data_dir,
        hub_dir: yardmaster_agents::paths::antigravity_root().map(|r| hub_dir(&r)),
        now_ms: now_ms(),
    };
    let report = GeminiLimitsFetcher::new().fetch(&request);
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    for (name, error) in [
        ("Gemini app", &report.local_error),
        ("gemini.google.com", &report.web_error),
    ] {
        if let Some(why) = error {
            eprintln!("{name}: {why}");
        }
    }
    match &report.reading {
        Some(limits) => println!("{}", limits_line("Gemini", limits, now_ms())),
        None => println!("Gemini: no reading."),
    }
    Ok(())
}

/// `yardmaster limits relay`: silent unless `print`, so it can sit in a statusLine
/// pipeline; with `print`, the short line even when this input held no limits (the
/// last reading, when there is one).
pub fn relay(print: bool) -> anyhow::Result<()> {
    let dir =
        yardmaster_core::config::data_dir().ok_or_else(|| anyhow::anyhow!("no data directory"))?;
    let fresh = yardmaster_agents::relay_claude(std::io::stdin().lock(), &dir, now_ms())?;
    if print {
        if let Some(limits) = fresh.or_else(|| yardmaster_agents::claude_limits(&dir)) {
            println!(
                "{}",
                yardmaster_agents::quota::short_line(&limits, now_ms())
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use yardmaster_agents::RateWindow;

    fn reading() -> RateLimits {
        RateLimits {
            at_ms: 1_000,
            plan: None,
            windows: vec![
                RateWindow {
                    used_percent: 13.4,
                    window_minutes: Some(300),
                    resets_at_ms: Some(5_000),
                    scope: None,
                },
                RateWindow {
                    used_percent: 12.0,
                    window_minutes: Some(10080),
                    resets_at_ms: Some(9_000_000_000),
                    scope: None,
                },
            ],
            source: None,
            resets: None,
        }
    }

    #[test]
    fn limits_line_names_the_tool() {
        let line = limits_line("Claude Code", &reading(), 6_000);
        assert!(line.starts_with("Claude Code limits (as of "), "{line}");
        assert!(line.contains("5-hour 0% used, reset "), "{line}");
        assert!(line.contains("weekly 12% used, resets "), "{line}");
    }
}
