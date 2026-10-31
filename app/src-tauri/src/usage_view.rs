//! Tokens for the main window's Usage view.
//!
//! The numbers come from `yardmaster_agents::usage` over the sessions of the last scan
//! (the same ones History and Reclaim show); every label is made here. Token counts
//! only: Yardmaster shows no prices. Plan limits are each tool's last reading (Codex's
//! newest rollout snapshot, Claude Code's last relayed statusLine input), which can be
//! old; the labels say how old and whether a window has reset since. A tool that keeps
//! no limits on disk is listed with a note, never with a made-up 0 %.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use yardmaster_agents::usage::{local_format, window_label};
use yardmaster_agents::{GroupUsage, RateLimits, Session, UsageOptions, UsageReport};
use yardmaster_core::Agent;

use crate::sessions::{self, count_label, percent, project_label, tilde};

/// Projects, models, and sessions listed before the rest is left out.
const TOP: usize = 8;

/// Short month names, `01` → `Jan`.
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// What the Usage view asks for.
#[derive(Debug, Clone, Deserialize)]
pub struct UsageRequest {
    /// Local days, today included; 0 is everything on disk.
    pub days: u32,
    /// `claude-code`, `codex`, `gemini-cli`, or `open-code`; all agents when absent.
    pub agent: Option<Agent>,
}

/// Everything the Usage view shows.
#[derive(Debug, Clone, Serialize)]
pub struct UsagePayload {
    /// `164.4M`.
    pub total: String,
    /// `tokens in 14 sessions · 27 Sep – 3 Oct`.
    pub summary: String,
    /// Input, output, cache reads, cache writes.
    pub split: Vec<Stat>,
    /// `Per day` or `Per month`; empty when there is nothing to chart (today only).
    pub chart_title: String,
    /// Oldest first.
    pub bars: Vec<Bar>,
    /// Largest first.
    pub agents: Vec<Share>,
    /// Largest first, at most a few.
    pub projects: Vec<Share>,
    /// Largest first, at most a few.
    pub models: Vec<Share>,
    /// Largest first, at most a few.
    pub sessions: Vec<Share>,
    /// Plan limits per tool: Claude Code and Codex first, then every other agent with
    /// sessions on disk (with a note instead of windows); only the agent asked for.
    pub limits: Vec<Limits>,
}

/// One number with a name.
#[derive(Debug, Clone, Serialize)]
pub struct Stat {
    /// `Cache reads`.
    pub label: String,
    /// `157.0M`.
    pub value: String,
    /// What the number means.
    pub title: String,
}

/// One day or month of the chart.
#[derive(Debug, Clone, Serialize)]
pub struct Bar {
    /// `Sat`, `Sep`.
    pub label: String,
    /// `3 Oct`, `2026`.
    pub sub: String,
    /// `64.0M`; empty for no use.
    pub value: String,
    /// Height relative to the largest bar, 0–100.
    pub percent: u8,
    /// `Sat 3 Oct · 64.0M tokens in 1 session`.
    pub title: String,
    /// The bar for today or this month.
    pub current: bool,
}

/// One agent, project, model, or session and its share of the period.
#[derive(Debug, Clone, Serialize)]
pub struct Share {
    /// Stable React key.
    pub key: String,
    /// `yardmaster`, `claude-opus-5`, a session title.
    pub label: String,
    /// Folder, agent, or project, for a second line.
    pub detail: Option<String>,
    /// `64.0M`.
    pub value: String,
    /// `9 sessions`, or the agent for a session row.
    pub note: String,
    /// Share of the period's total, 0–100.
    pub percent: u8,
}

/// One tool's last reported plan limits.
#[derive(Debug, Clone, Serialize)]
pub struct Limits {
    /// Whose limits.
    pub agent: Agent,
    /// `Codex · Plus plan`, `Claude Code`.
    pub title: String,
    /// `As of Tue 22 Sep 17:53`; empty without a reading.
    pub as_of: String,
    /// A hint when the reading is older than a day: tools only report while used.
    pub stale: Option<String>,
    /// Shortest window first; empty without a reading.
    pub windows: Vec<Meter>,
    /// Why there is no reading: `Keeps no limit data on disk`, or how to get one.
    pub missing: Option<String>,
}

/// One rate-limit window.
#[derive(Debug, Clone, Serialize)]
pub struct Meter {
    /// `5-hour`, `Weekly`.
    pub label: String,
    /// `43% used`.
    pub used: String,
    /// 0–100.
    pub percent: u8,
    /// `Resets 16:00`, `Resets Thu 22 Oct`; once past, `Reset at 16:00` / `Reset Thu 22 Oct`.
    pub reset: String,
    /// True when the window has reset since the snapshot; `used` is then 0 %.
    pub reset_since: bool,
}

/// The options for `yardmaster_agents::usage`.
#[must_use]
pub fn options(request: &UsageRequest) -> UsageOptions {
    UsageOptions {
        days: request.days,
        agent: request.agent.clone(),
        project: None,
    }
}

/// Labels for a report over `sessions` (the slice it was computed from). `claude` is
/// Claude Code's last relayed reading; Codex's comes with the report.
#[must_use]
pub fn payload(
    report: &UsageReport,
    sessions: &[Session],
    request: &UsageRequest,
    now_ms: u64,
    home: Option<&Path>,
    claude: Option<&RateLimits>,
) -> UsagePayload {
    let days = request.days;
    let total = report.total.total();
    let t = &report.total;
    let stat = |label: &str, value: u64, title: &str| Stat {
        label: label.to_owned(),
        value: count_label(value),
        title: title.to_owned(),
    };
    let range = match (report.from.as_deref(), days) {
        (_, 1) => "today".to_owned(),
        (Some(from), _) if from != report.to => {
            format!("{} – {}", short_date(from), short_date(&report.to))
        }
        _ => short_date(&report.to),
    };
    let summary = if report.session_count == 0 {
        format!("tokens · {range}")
    } else {
        format!(
            "tokens in {} {} · {range}",
            report.session_count,
            if report.session_count == 1 {
                "session"
            } else {
                "sessions"
            }
        )
    };
    let (chart_title, bars) = match days {
        1 => (String::new(), Vec::new()),
        0 => ("Per month".to_owned(), month_bars(report)),
        _ => ("Per day".to_owned(), day_bars(report)),
    };
    UsagePayload {
        total: count_label(total),
        summary,
        split: vec![
            stat("Input", t.input, "Uncached input tokens"),
            stat("Output", t.output, "Output tokens, reasoning included"),
            stat(
                "Cache reads",
                t.cache_read,
                "Input tokens served from the prompt cache",
            ),
            stat(
                "Cache writes",
                t.cache_write,
                "Input tokens written to the prompt cache",
            ),
        ],
        chart_title,
        bars,
        agents: shares(&report.agents, total, usize::MAX, |g| (g.key.clone(), None)),
        projects: shares(&report.projects, total, TOP, |g| {
            if g.key.is_empty() {
                (project_label(None), None)
            } else {
                let path = Path::new(&g.key);
                (project_label(Some(path)), Some(tilde(path, home)))
            }
        }),
        models: shares(&report.models, total, TOP, |g| {
            if g.key.is_empty() {
                ("Model not recorded".to_owned(), None)
            } else {
                (g.key.clone(), None)
            }
        }),
        sessions: report
            .sessions
            .iter()
            .take(TOP)
            .map(|u| {
                let s = sessions.get(u.index);
                let title = s
                    .and_then(|s| s.title.as_deref().or(s.first_prompt.as_deref()))
                    .map(yardmaster_core::redact::strip_control)
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| "Untitled".to_owned());
                Share {
                    key: s.map_or_else(|| u.id.clone(), sessions::key),
                    label: title,
                    detail: Some(project_label(u.cwd.as_deref())),
                    value: count_label(u.tokens.total()),
                    note: u.agent.label(),
                    percent: percent(u.tokens.total(), total),
                }
            })
            .collect(),
        limits: all_limits(
            sessions,
            request.agent.as_ref(),
            claude,
            report.rate_limits.as_ref(),
            now_ms,
        ),
    }
}

/// Claude Code and Codex (with a reading, or with sessions), then every other agent
/// that has sessions, each with its reading or a note; only `only` when given.
fn all_limits(
    sessions: &[Session],
    only: Option<&Agent>,
    claude: Option<&RateLimits>,
    codex: Option<&RateLimits>,
    now_ms: u64,
) -> Vec<Limits> {
    let mut agents: Vec<Agent> = vec![Agent::ClaudeCode, Agent::Codex];
    for s in sessions {
        if !agents.contains(&s.agent) {
            agents.push(s.agent.clone());
        }
    }
    agents
        .into_iter()
        .filter(|a| only.is_none_or(|o| o == a))
        .filter_map(|agent| {
            let reading = match agent {
                Agent::ClaudeCode => claude,
                Agent::Codex => codex,
                _ => None,
            };
            if let Some(r) = reading {
                return Some(limits(&agent, r, now_ms));
            }
            if !sessions.iter().any(|s| s.agent == agent) {
                return None;
            }
            let missing = match agent {
                Agent::ClaudeCode => {
                    "No reading yet. Claude Code hands its limits only to the statusLine; add the relay line from Settings."
                }
                Agent::Codex => "No reading yet. Codex records its limits while you use it.",
                _ => "Keeps no limit data on disk.",
            };
            Some(Limits {
                title: agent.label(),
                agent,
                as_of: String::new(),
                stale: None,
                windows: Vec::new(),
                missing: Some(missing.to_owned()),
            })
        })
        .collect()
}

fn shares(
    groups: &[GroupUsage],
    total: u64,
    limit: usize,
    label: impl Fn(&GroupUsage) -> (String, Option<String>),
) -> Vec<Share> {
    groups
        .iter()
        .take(limit)
        .map(|g| {
            let (text, detail) = label(g);
            Share {
                key: g.key.clone(),
                label: text,
                detail,
                value: count_label(g.tokens.total()),
                note: sessions_label(g.sessions),
                percent: percent(g.tokens.total(), total),
            }
        })
        .collect()
}

fn day_bars(report: &UsageReport) -> Vec<Bar> {
    let max = report
        .days
        .iter()
        .map(|d| d.tokens.total())
        .max()
        .unwrap_or(0);
    report
        .days
        .iter()
        .map(|d| {
            let tokens = d.tokens.total();
            let date = short_date(&d.date);
            bar(
                d.weekday.clone(),
                date.clone(),
                tokens,
                max,
                &format!("{} {date}", d.weekday),
                d.sessions,
                d.date == report.to,
            )
        })
        .collect()
}

fn month_bars(report: &UsageReport) -> Vec<Bar> {
    let mut months: BTreeMap<&str, (u64, usize)> = BTreeMap::new();
    for d in &report.days {
        let entry = months.entry(d.date.get(..7).unwrap_or("")).or_default();
        entry.0 = entry.0.saturating_add(d.tokens.total());
        // A session active on several days counts once per day here; the tooltip says
        // "session-days" to be honest about it.
        entry.1 += d.sessions;
    }
    let max = months.values().map(|(t, _)| *t).max().unwrap_or(0);
    let current = report.to.get(..7).unwrap_or("");
    months
        .into_iter()
        .map(|(month, (tokens, session_days))| {
            let name = month_name(month);
            let year = month.get(..4).unwrap_or("").to_owned();
            let mut b = bar(
                name.clone(),
                year.clone(),
                tokens,
                max,
                &format!("{name} {year}"),
                0,
                month == current,
            );
            if tokens > 0 {
                b.title = format!(
                    "{name} {year} · {} tokens on {session_days} session-days",
                    count_label(tokens)
                );
            }
            b
        })
        .collect()
}

fn bar(
    label: String,
    sub: String,
    tokens: u64,
    max: u64,
    when: &str,
    sessions: usize,
    current: bool,
) -> Bar {
    Bar {
        label,
        sub,
        value: if tokens == 0 {
            String::new()
        } else {
            count_label(tokens)
        },
        percent: percent(tokens, max),
        title: if tokens == 0 {
            format!("{when} · no use")
        } else {
            format!(
                "{when} · {} tokens in {}",
                count_label(tokens),
                sessions_label(sessions)
            )
        },
        current,
    }
}

fn limits(agent: &Agent, r: &RateLimits, now_ms: u64) -> Limits {
    const DAY_MS: u64 = 24 * 3_600_000;
    let name = agent.label();
    let title = match r.plan.as_deref().filter(|p| !p.is_empty()) {
        Some(plan) => format!("{name} · {} plan", capitalize(plan)),
        None => name.clone(),
    };
    let stale = match agent {
        Agent::ClaudeCode => "Claude Code reports this only while a session is open.".to_owned(),
        _ => format!("{name} records this only while you use it."),
    };
    Limits {
        agent: agent.clone(),
        title,
        as_of: format!("As of {}", local_format(r.at_ms, "%a %-d %b %H:%M")),
        stale: (now_ms.saturating_sub(r.at_ms) > DAY_MS).then_some(stale),
        missing: None,
        windows: r
            .windows
            .iter()
            .map(|w| {
                let reset_since = w.resets_at_ms.is_some_and(|at| at <= now_ms);
                let reset = match w.resets_at_ms {
                    Some(at) if reset_since && now_ms - at < DAY_MS => {
                        format!("Reset at {}", local_format(at, "%H:%M"))
                    }
                    Some(at) if reset_since => format!("Reset {}", local_format(at, "%a %-d %b")),
                    Some(at) if at - now_ms < DAY_MS => {
                        format!("Resets {}", local_format(at, "%H:%M"))
                    }
                    Some(at) => format!("Resets {}", local_format(at, "%a %-d %b")),
                    None => String::new(),
                };
                // A window that reset after the newest snapshot is unused: any use since
                // would have written a newer snapshot.
                let used = w.used_at(now_ms).clamp(0.0, 100.0);
                Meter {
                    label: capitalize(&window_label(w.window_minutes)),
                    used: format!("{used:.0}% used"),
                    // In 0..=100 after the clamp; rounding cannot leave the range.
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    percent: used.round() as u8,
                    reset,
                    reset_since,
                }
            })
            .collect(),
    }
}

fn sessions_label(n: usize) -> String {
    format!("{n} {}", if n == 1 { "session" } else { "sessions" })
}

/// `2026-10-03` → `3 Oct`.
fn short_date(date: &str) -> String {
    let day = date.get(8..10).unwrap_or("").trim_start_matches('0');
    format!("{day} {}", month_name(date))
}

/// `2026-10…` → `Oct`.
fn month_name(date: &str) -> String {
    date.get(5..7)
        .and_then(|m| m.parse::<usize>().ok())
        .and_then(|m| MONTHS.get(m.wrapping_sub(1)))
        .map_or_else(String::new, |m| (*m).to_owned())
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use yardmaster_agents::{DayUsage, RateWindow, SessionUsage, TokenTotals};

    use super::*;

    fn tokens(input: u64) -> TokenTotals {
        TokenTotals {
            input,
            ..TokenTotals::default()
        }
    }

    fn day(date: &str, weekday: &str, n: u64, sessions: usize) -> DayUsage {
        DayUsage {
            date: date.into(),
            weekday: weekday.into(),
            tokens: tokens(n),
            sessions,
        }
    }

    fn request(days: u32) -> UsageRequest {
        UsageRequest { days, agent: None }
    }

    #[test]
    fn every_tool_gets_limits_or_a_note() {
        let claude = RateLimits {
            at_ms: 0,
            plan: None,
            windows: vec![RateWindow {
                used_percent: 13.4,
                window_minutes: Some(300),
                resets_at_ms: None,
            }],
        };
        let sessions = [
            Session::new(Agent::GeminiCli, "g".into(), PathBuf::from("g")),
            Session::new(Agent::Codex, "c".into(), PathBuf::from("c")),
        ];
        let all = all_limits(&sessions, None, Some(&claude), None, 0);
        let names: Vec<_> = all.iter().map(|l| l.title.as_str()).collect();
        assert_eq!(names, ["Claude Code", "Codex", "Gemini CLI"]);
        assert_eq!(all[0].windows[0].used, "13% used");
        assert!(all[0].missing.is_none());
        assert!(all[1].windows.is_empty());
        assert!(all[1]
            .missing
            .as_deref()
            .unwrap()
            .starts_with("No reading yet"));
        assert_eq!(
            all[2].missing.as_deref(),
            Some("Keeps no limit data on disk.")
        );
        // No Claude sessions and no reading: not listed; a filter keeps one tool.
        assert!(all_limits(&sessions, None, None, None, 0)
            .iter()
            .all(|l| l.agent != Agent::ClaudeCode));
        let only = all_limits(&sessions, Some(&Agent::GeminiCli), Some(&claude), None, 0);
        assert_eq!(only.len(), 1);
        assert_eq!(only[0].agent, Agent::GeminiCli);
    }

    fn report() -> UsageReport {
        UsageReport {
            from: Some("2026-09-30".into()),
            to: "2026-10-01".into(),
            total: tokens(3_000),
            session_count: 2,
            days: vec![
                day("2026-09-30", "Wed", 0, 0),
                day("2026-10-01", "Thu", 3_000, 2),
            ],
            agents: vec![GroupUsage {
                key: "Codex".into(),
                tokens: tokens(3_000),
                sessions: 2,
            }],
            projects: vec![
                GroupUsage {
                    key: "/home/me/app".into(),
                    tokens: tokens(2_000),
                    sessions: 1,
                },
                GroupUsage {
                    key: String::new(),
                    tokens: tokens(1_000),
                    sessions: 1,
                },
            ],
            models: vec![GroupUsage {
                key: String::new(),
                tokens: tokens(3_000),
                sessions: 2,
            }],
            sessions: vec![SessionUsage {
                index: 0,
                agent: Agent::Codex,
                id: "abc".into(),
                cwd: Some(PathBuf::from("/home/me/app")),
                tokens: tokens(2_000),
                last_ms: 0,
            }],
            rate_limits: None,
        }
    }

    #[test]
    fn labels() {
        let mut s = Session::new(Agent::Codex, "abc".into(), PathBuf::from("abc"));
        s.first_prompt = Some("fix the build".into());
        let home = PathBuf::from("/home/me");
        let p = payload(&report(), &[s], &request(2), 0, Some(&home), None);
        assert_eq!(p.total, "3.0k");
        assert_eq!(p.summary, "tokens in 2 sessions · 30 Sep – 1 Oct");
        assert_eq!(p.chart_title, "Per day");
        assert_eq!(p.bars[0].value, "");
        assert_eq!(p.bars[0].title, "Wed 30 Sep · no use");
        assert_eq!(p.bars[1].percent, 100);
        assert!(p.bars[1].current);
        assert_eq!(p.projects[0].label, "app");
        assert_eq!(p.projects[0].detail.as_deref(), Some("~/app"));
        assert_eq!(p.projects[0].percent, 67);
        assert_eq!(p.projects[1].label, "No folder recorded");
        assert_eq!(p.models[0].label, "Model not recorded");
        assert_eq!(p.sessions[0].label, "fix the build");
        assert_eq!(p.sessions[0].key, "codex:abc");
        assert_eq!(p.sessions[0].note, "Codex");

        let today = payload(&report(), &[], &request(1), 0, None, None);
        assert!(today.bars.is_empty());
        assert_eq!(today.summary, "tokens in 2 sessions · today");

        let all = payload(&report(), &[], &request(0), 0, None, None);
        assert_eq!(all.chart_title, "Per month");
        assert_eq!(
            all.bars
                .iter()
                .map(|b| b.label.as_str())
                .collect::<Vec<_>>(),
            ["Sep", "Oct"]
        );
        assert!(all.bars[1].current);
    }

    #[test]
    fn limits_say_how_old_they_are() {
        const HOUR: u64 = 3_600_000;
        let now = 1_000 * HOUR;
        let r = RateLimits {
            at_ms: now - 30 * HOUR,
            plan: Some("plus".into()),
            windows: vec![
                RateWindow {
                    used_percent: 42.6,
                    window_minutes: Some(300),
                    resets_at_ms: Some(now - HOUR),
                },
                RateWindow {
                    used_percent: 120.0,
                    window_minutes: Some(10_080),
                    resets_at_ms: None,
                },
            ],
        };
        let l = limits(&Agent::Codex, &r, now);
        assert_eq!(l.title, "Codex · Plus plan");
        assert!(l.as_of.starts_with("As of "));
        assert!(l.stale.is_some());
        assert_eq!(l.windows[0].label, "5-hour");
        assert_eq!(l.windows[0].used, "0% used");
        assert_eq!(l.windows[0].percent, 0);
        assert!(l.windows[0].reset.starts_with("Reset at "));
        assert!(l.windows[0].reset_since);
        assert_eq!(l.windows[1].label, "Weekly");
        assert_eq!(l.windows[1].percent, 100);
        assert_eq!(l.windows[1].reset, "");

        let fresh = limits(&Agent::Codex, &RateLimits { at_ms: now, ..r }, now);
        assert!(fresh.stale.is_none());
    }

    #[test]
    fn dates() {
        assert_eq!(short_date("2026-10-03"), "3 Oct");
        assert_eq!(short_date("2026-12-25"), "25 Dec");
        assert_eq!(month_name("2026-13"), "");
        assert_eq!(capitalize("weekly"), "Weekly");
    }
}
