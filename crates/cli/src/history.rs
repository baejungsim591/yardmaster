//! `yardmaster search` and `yardmaster export`: find a past conversation and take it with you.

use std::fs::OpenOptions;
use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::time::Instant;

use anyhow::{bail, Context};
use yardmaster_agents::export::ExportOptions;
use yardmaster_agents::transcript::{self, Entry};
use yardmaster_agents::{search as search_sessions, SearchOptions, Session, Snippet, Speaker};
use yardmaster_core::redact::{redact_text, strip_control};

use super::{human_bytes, human_uptime, plural, reclaim::resolve_ids, truncate, AgentFilter};

/// Snippet text is masked like an export: a search result is easy to screen-share.
fn redact_snippet(s: &Snippet) -> Snippet {
    Snippet {
        speaker: s.speaker,
        at: s.at.clone(),
        before: redact_text(&s.before),
        matched: redact_text(&s.matched),
        after: redact_text(&s.after),
    }
}

pub(crate) fn search(
    json: bool,
    query: &[String],
    agent: Option<AgentFilter>,
    limit: usize,
) -> anyhow::Result<()> {
    let query = query.join(" ");
    if query.trim().chars().count() < 2 {
        bail!("give at least 2 characters to search for");
    }
    let mut scan = yardmaster_agents::scan_all();
    if let Some(filter) = agent {
        scan.sessions.retain(|s| filter.matches(&s.agent));
    }
    let started = Instant::now();
    let result = search_sessions(&scan.sessions, &query, SearchOptions { limit, snippets: 3 });
    let elapsed = started.elapsed();

    if json {
        let hits: Vec<serde_json::Value> = result
            .hits
            .iter()
            .map(|h| {
                let s = &scan.sessions[h.index];
                let snippets: Vec<Snippet> = h.snippets.iter().map(redact_snippet).collect();
                serde_json::json!({
                    "agent": s.agent,
                    "id": s.id,
                    "title": s.title,
                    "first_prompt": s.first_prompt,
                    "cwd": s.cwd,
                    "modified_ms": s.modified_ms,
                    "matches": h.matches,
                    "snippets": snippets,
                })
            })
            .collect();
        let out = serde_json::json!({
            "query": query,
            "total": result.total,
            "bytes_searched": result.bytes,
            "unreadable": result.unreadable,
            "hits": hits,
        });
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }

    let searched = format!(
        "searched {} in {:.2} s",
        human_bytes(result.bytes),
        elapsed.as_secs_f64()
    );
    if result.total == 0 {
        println!(
            "No conversation mentions \"{}\" ({searched}).",
            strip_control(&query)
        );
    } else {
        println!(
            "{} {} \"{}\" ({searched}){}",
            plural(result.total, "session", "sessions"),
            if result.total == 1 {
                "mentions"
            } else {
                "mention"
            },
            strip_control(&query),
            if result.hits.len() < result.total {
                format!(", newest {} shown", result.hits.len())
            } else {
                String::new()
            }
        );
        let bold = std::io::stdout().is_terminal();
        for hit in &result.hits {
            let s = &scan.sessions[hit.index];
            println!();
            println!("{}", heading(s, hit.matches));
            for snippet in &hit.snippets {
                println!("  {}", snippet_line(s, &redact_snippet(snippet), bold));
            }
        }
        println!();
        println!("Open one with `yardmaster export <id>`.");
    }
    if result.unreadable > 0 {
        eprintln!(
            "note: {} could not be read",
            plural(result.unreadable, "transcript", "transcripts")
        );
    }
    Ok(())
}

/// `Claude Code · yardmaster · Health endpoint · 3 days ago · 4 matches · 1a2b3c4d`
fn heading(s: &Session, matches: u32) -> String {
    let mut parts = vec![s.agent.label()];
    if let Some(project) = s.cwd.as_deref().and_then(std::path::Path::file_name) {
        parts.push(project.to_string_lossy().into_owned());
    }
    let title = s
        .title
        .as_deref()
        .map(str::to_owned)
        .or_else(|| s.first_prompt.as_deref().map(|p| format!("\"{p}\"")))
        .unwrap_or_else(|| "Untitled".to_owned());
    parts.push(truncate(&strip_control(&title), 60));
    if let Some(ms) = s.modified_ms {
        parts.push(format!("{} ago", human_uptime(ms / 1000)));
    }
    parts.push(plural(matches as usize, "match", "matches"));
    parts.push(s.id.chars().take(8).collect());
    parts.join(" · ")
}

fn snippet_line(s: &Session, snippet: &Snippet, bold: bool) -> String {
    let who = match snippet.speaker {
        Speaker::User => "You".to_owned(),
        Speaker::Assistant => s.agent.label(),
    };
    let matched = strip_control(&snippet.matched);
    let matched = if bold {
        format!("\x1b[1m{matched}\x1b[0m")
    } else {
        format!("[{matched}]")
    };
    format!(
        "{who}: {}{matched}{}",
        strip_control(&snippet.before),
        strip_control(&snippet.after)
    )
}

pub(crate) fn export(
    json: bool,
    session: &str,
    output: Option<PathBuf>,
    no_redact: bool,
) -> anyhow::Result<()> {
    let scan = yardmaster_agents::scan_all();
    let ids = resolve_ids(&scan.sessions, &[session.to_owned()])?;
    let Some(session) = scan.sessions.iter().find(|s| Some(&s.id) == ids.first()) else {
        bail!("no stored session matches '{session}'");
    };
    let options = ExportOptions { redact: !no_redact };
    let text = if json {
        let mut entries = transcript::read(session)?;
        if options.redact {
            for entry in &mut entries {
                match entry {
                    Entry::Message { text, .. } => *text = redact_text(text),
                    Entry::Tool { detail, .. } => {
                        *detail = detail.as_deref().map(redact_text);
                    }
                }
            }
        }
        let mut out = serde_json::to_string_pretty(&serde_json::json!({
            "session": session,
            "redacted": options.redact,
            "entries": entries,
        }))?;
        out.push('\n');
        out
    } else {
        yardmaster_agents::session_markdown(session, options)?
    };

    match output {
        None => {
            std::io::stdout().write_all(text.as_bytes())?;
        }
        Some(path) => {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .with_context(|| {
                    format!("cannot create {} (it is never overwritten)", path.display())
                })?;
            file.write_all(text.as_bytes())?;
            eprintln!(
                "Wrote {} to {}{}",
                human_bytes(text.len() as u64),
                path.display(),
                if options.redact {
                    ". Secrets in common formats are masked; check before sharing."
                } else {
                    ". Not redacted: it may contain secrets."
                }
            );
        }
    }
    Ok(())
}
