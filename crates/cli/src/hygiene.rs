//! `yardmaster hygiene` and `yardmaster audit`: credentials agents left behind, and what
//! one session did.

use std::time::Instant;

use anyhow::bail;
use clap::ValueEnum;
use comfy_table::{Cell, CellAlignment};
use yardmaster_agents::hygiene::{
    audit as audit_session, scan_secrets, Audit, Confidence, SecretGroup, SecretOptions,
    SecretReport,
};

use super::ui::{self, Tone};
use super::{config::tilde, plural, reclaim::resolve_ids, truncate, AgentFilter};

/// What `yardmaster hygiene` scans.
#[derive(Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub(crate) enum Scope {
    /// Sessions and the agents' config files.
    #[default]
    All,
    /// Only the stored sessions.
    SessionsOnly,
    /// Only the config files.
    ConfigOnly,
}

impl Scope {
    pub(crate) fn from_flags(sessions_only: bool, config_only: bool) -> Self {
        if sessions_only {
            Self::SessionsOnly
        } else if config_only {
            Self::ConfigOnly
        } else {
            Self::All
        }
    }
}

pub(crate) fn secrets(
    json: bool,
    agent: Option<AgentFilter>,
    what: Scope,
    limit: usize,
    all: bool,
) -> anyhow::Result<()> {
    let mut scan = yardmaster_agents::scan_all();
    if let Some(filter) = agent {
        scan.sessions.retain(|s| filter.matches(&s.agent));
    }
    let files = if what == Scope::SessionsOnly {
        Vec::new()
    } else {
        yardmaster_agents::inventory_for(&scan.sessions)
            .map(|inv| inv.sources.iter().map(|s| s.path.clone()).collect())
            .unwrap_or_default()
    };
    let sessions: &[_] = if what == Scope::ConfigOnly {
        &[]
    } else {
        &scan.sessions
    };
    let started = Instant::now();
    let report = scan_secrets(sessions, &SecretOptions { files });
    let elapsed = started.elapsed();
    let found_high = report
        .groups
        .iter()
        .any(|g| g.confidence == Confidence::High);

    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print_report(&report, elapsed.as_secs_f64(), limit, all);
        for note in scan.notes.iter().chain(&report.notes) {
            eprintln!("note: {note}");
        }
    }
    if found_high {
        std::process::exit(2);
    }
    Ok(())
}

fn print_report(report: &SecretReport, seconds: f64, limit: usize, all: bool) {
    let home = yardmaster_agents::paths::home();
    let home = home.as_deref();
    println!(
        "{} in {} · {} in {} · {seconds:.1} s",
        plural(report.groups.len(), "credential", "credentials"),
        plural(report.hit_count(), "place", "places"),
        super::human_bytes(report.bytes),
        plural(report.files_scanned, "file", "files"),
    );
    if report.groups.is_empty() {
        println!("Nothing that looks like a credential was found.");
        return;
    }
    let mut table = ui::table();
    table.set_header([
        "KIND",
        "WHAT",
        "SURE",
        "PLACES",
        "SESSIONS",
        "FILES",
        "FIRST SEEN",
    ]);
    for g in &report.groups {
        let first = g.hits.first().map_or_else(String::new, |h| {
            truncate(
                &format!(
                    "{} · {}:{}",
                    h.location.r#where.label(),
                    tilde(&h.location.file, home),
                    h.location.line
                ),
                60,
            )
        });
        table.add_row(vec![
            Cell::new(g.kind.label()),
            Cell::new(truncate(&what_label(g), 40)),
            ui::cell(
                confidence_label(g.confidence),
                Some(confidence_tone(g.confidence)),
            ),
            Cell::new(g.hits.len()).set_alignment(CellAlignment::Right),
            Cell::new(g.sessions).set_alignment(CellAlignment::Right),
            Cell::new(g.files).set_alignment(CellAlignment::Right),
            Cell::new(first),
        ]);
    }
    println!("{table}");

    let shown = if all || limit == 0 {
        report.groups.len()
    } else {
        limit
    };
    for g in report.groups.iter().take(shown) {
        println!();
        println!("{}", g.label);
        for h in g.hits.iter().take(5) {
            println!(
                "  {}  {}:{}  {}",
                h.location.r#where.label(),
                tilde(&h.location.file, home),
                h.location.line,
                truncate(&h.preview, 100)
            );
        }
        if g.hits.len() > 5 {
            println!("  {}", ui::more(g.hits.len() - 5, "", ""));
        }
    }
    if report.groups.len() > shown {
        println!(
            "\n{}",
            ui::more(report.groups.len() - shown, "", "--all shows every one")
        );
    }
    println!("\nPreviews mask the credential; nothing here is the value itself.");
}

fn what_label(g: &SecretGroup) -> String {
    match &g.key {
        Some(key) if *key != g.label => format!("{} ({key})", g.label),
        _ => g.label.clone(),
    }
}

fn confidence_tone(c: Confidence) -> Tone {
    match c {
        Confidence::High => Tone::Bad,
        Confidence::Medium => Tone::Warn,
    }
}

fn confidence_label(c: Confidence) -> &'static str {
    match c {
        Confidence::High => "high",
        Confidence::Medium => "medium",
    }
}

pub(crate) fn audit(json: bool, session: &str, risky_only: bool) -> anyhow::Result<()> {
    let scan = yardmaster_agents::scan_all();
    let ids = resolve_ids(&scan.sessions, &[session.to_owned()])?;
    let Some(found) = scan.sessions.iter().find(|s| Some(&s.id) == ids.first()) else {
        bail!("no stored session matches '{session}'");
    };
    let audit = audit_session(found)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&audit)?);
        return Ok(());
    }
    let home = yardmaster_agents::paths::home();
    let home = home.as_deref();

    let mut header = vec![found.agent.label()];
    if let Some(cwd) = &found.cwd {
        header.push(tilde(cwd, home));
    }
    if let Some(text) = found.title.as_ref().or(found.first_prompt.as_ref()) {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !text.is_empty() {
            header.push(format!("\"{}\"", truncate(&text, 60)));
        }
    }
    header.push(plural(audit.turns as usize, "turn", "turns"));
    println!("{}", header.join(" · "));
    println!("{}", counts_line(&audit));
    if let Some(resume) = yardmaster_agents::resume_command(found) {
        println!(
            "resume: {}",
            yardmaster_core::redact::strip_control(&resume)
        );
    }

    let risky: Vec<_> = audit
        .risky
        .iter()
        .filter_map(|i| audit.actions.iter().find(|a| a.index == *i))
        .collect();
    if !risky.is_empty() {
        println!("\nWORTH A LOOK");
        for a in risky {
            let why = a
                .risks
                .iter()
                .map(|r| r.label())
                .collect::<Vec<_>>()
                .join(", ");
            println!(
                "  #{}  {}  {}  — {why}",
                a.index,
                a.kind.label(),
                truncate(a.detail.as_deref().unwrap_or(&a.tool), 80)
            );
        }
    }
    if risky_only {
        return Ok(());
    }

    if !audit.commands.is_empty() {
        println!("\nCOMMANDS");
        let mut table = ui::table();
        table.set_header(["COUNT", "COMMAND"]);
        for c in &audit.commands {
            table.add_row(vec![
                Cell::new(c.count).set_alignment(CellAlignment::Right),
                Cell::new(truncate(&c.text, 90)),
            ]);
        }
        println!("{table}");
    }
    list("FILES WRITTEN", &audit.files_written);
    list("FILES READ", &audit.files_read);
    list("URLS", &audit.urls);

    if !audit.actions.is_empty() {
        println!("\nALL ACTIONS");
        for a in &audit.actions {
            let line = format!(
                "#{}  {}  {}  {}  {}",
                a.index,
                a.at.as_deref().and_then(clock).unwrap_or_default(),
                a.kind.label(),
                a.tool,
                a.detail.as_deref().unwrap_or("")
            );
            println!("{}", truncate(line.trim_end(), 100));
        }
    }
    for note in &scan.notes {
        eprintln!("note: {note}");
    }
    Ok(())
}

fn counts_line(audit: &Audit) -> String {
    let c = &audit.counts;
    [
        plural(c.commands as usize, "command", "commands"),
        plural(c.writes as usize, "write", "writes"),
        plural(c.reads as usize, "read", "reads"),
        plural(c.fetches as usize, "fetch", "fetches"),
        plural(c.searches as usize, "search", "searches"),
        format!("{} other", c.other),
        format!("{} risky", c.risky),
    ]
    .join(" · ")
}

fn list(title: &str, items: &[String]) {
    if items.is_empty() {
        return;
    }
    println!("\n{title}");
    for item in items {
        println!("  {item}");
    }
}

/// `HH:MM` from an RFC 3339 timestamp (as written, no time zone conversion).
fn clock(at: &str) -> Option<String> {
    let time = at.split(['T', ' ']).nth(1)?;
    let hm = time.get(..5)?;
    let bytes = hm.as_bytes();
    (bytes[2] == b':' && bytes[..2].iter().chain(&bytes[3..]).all(u8::is_ascii_digit))
        .then(|| hm.to_owned())
}

#[cfg(test)]
mod tests {
    use super::clock;

    #[test]
    fn clock_reads_rfc3339() {
        assert_eq!(clock("2026-10-10T14:05:09Z").as_deref(), Some("14:05"));
        assert_eq!(clock("nonsense"), None);
        assert_eq!(clock("2026-10-10T1"), None);
    }
}
