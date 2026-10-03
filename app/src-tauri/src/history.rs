//! Full-text search and Markdown export for the History view.
//!
//! The last `list_sessions` scan is kept in [`SessionCache`] so a search or an export
//! works on exactly the sessions the window shows, keyed like its rows. Snippets are
//! redacted here, before they reach the WebView. Exports are written to the Downloads
//! folder with a fresh name: an existing file is never overwritten.

use std::fmt::Write as _;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use yardmaster_agents::export::ExportOptions;
use yardmaster_agents::{SearchOptions, Session, Snippet, Speaker};
use yardmaster_core::redact::{redact_text, strip_control};

use crate::sessions::{self, project_label, size_label};

/// Sessions from the latest scan, shared by search and export.
#[derive(Default)]
pub struct SessionCache(Mutex<Arc<Vec<Session>>>);

impl SessionCache {
    /// Replace the cached sessions.
    pub fn store(&self, sessions: Vec<Session>) {
        if let Ok(mut guard) = self.0.lock() {
            *guard = Arc::new(sessions);
        }
    }

    /// The cached sessions; scans once when nothing is cached yet.
    pub fn get(&self) -> Arc<Vec<Session>> {
        let cached = self.0.lock().map(|g| Arc::clone(&g)).unwrap_or_default();
        if !cached.is_empty() {
            return cached;
        }
        let sessions = yardmaster_agents::scan_all().sessions;
        self.store(sessions.clone());
        Arc::new(sessions)
    }
}

/// Snippets shown under each matching row.
const SNIPPETS_PER_SESSION: usize = 2;

/// Lead-in kept before a match, so the match stays inside the narrow row.
const LEAD_CHARS: usize = 28;

/// Result of a content search, keyed like the History rows.
#[derive(Debug, Clone, Serialize)]
pub struct SearchPayload {
    /// The query as searched.
    pub query: String,
    /// Matching sessions, newest first.
    pub hits: Vec<SearchRow>,
    /// `Searched 484.6 MB in 0.12 s`.
    pub summary: String,
}

/// One matching session.
#[derive(Debug, Clone, Serialize)]
pub struct SearchRow {
    /// Row key (`agent:id`).
    pub key: String,
    /// `3 matches`.
    pub matches: String,
    /// The first few matches, redacted.
    pub snippets: Vec<SnippetLine>,
}

/// One match with a little context.
#[derive(Debug, Clone, Serialize)]
pub struct SnippetLine {
    /// `You`, `Claude Code`.
    pub who: String,
    /// Text before the match.
    pub before: String,
    /// The matched text, as written.
    pub matched: String,
    /// Text after the match.
    pub after: String,
}

/// Search prompts and replies of every cached session.
#[must_use]
pub fn search(sessions: &[Session], query: &str) -> SearchPayload {
    let started = std::time::Instant::now();
    let result = yardmaster_agents::search(
        sessions,
        query,
        SearchOptions {
            limit: 0,
            snippets: SNIPPETS_PER_SESSION,
        },
    );
    let elapsed = started.elapsed().as_secs_f64();
    let hits = result
        .hits
        .iter()
        .map(|hit| {
            let session = &sessions[hit.index];
            SearchRow {
                key: sessions::key(session),
                matches: match hit.matches {
                    1 => "1 match".to_owned(),
                    n => format!("{n} matches"),
                },
                snippets: hit
                    .snippets
                    .iter()
                    .map(|s| snippet_line(session, s))
                    .collect(),
            }
        })
        .collect();
    let mut summary = format!("Searched {} in {elapsed:.2} s", size_label(result.bytes));
    if result.unreadable > 0 {
        let _ = write!(summary, " · {} unreadable", result.unreadable);
    }
    SearchPayload {
        query: query.to_owned(),
        hits,
        summary,
    }
}

fn snippet_line(session: &Session, s: &Snippet) -> SnippetLine {
    let clean = |text: &str| strip_control(&redact_text(text));
    SnippetLine {
        who: match s.speaker {
            Speaker::User => "You".to_owned(),
            Speaker::Assistant => session.agent.label(),
        },
        before: lead_in(&clean(&s.before)),
        matched: clean(&s.matched),
        after: clean(&s.after),
    }
}

/// The last [`LEAD_CHARS`] of `before`, starting at a word when one starts nearby.
fn lead_in(before: &str) -> String {
    let body = before.strip_prefix('…').unwrap_or(before);
    let count = body.chars().count();
    if count <= LEAD_CHARS {
        return before.to_owned();
    }
    let tail: String = body.chars().skip(count - LEAD_CHARS).collect();
    let tail = match tail
        .char_indices()
        .take(10)
        .find(|(_, c)| c.is_whitespace())
    {
        Some((i, _)) => tail[i..].trim_start().to_owned(),
        None => tail,
    };
    format!("…{tail}")
}

/// Where an export went.
#[derive(Debug, Clone, Serialize)]
pub struct ExportResult {
    /// Full path of the written file.
    pub path: String,
    /// `Saved claude-code-yardmaster-1a2b3c4d.md to Downloads`.
    pub message: String,
}

/// Render `session` as Markdown and write it into `dir` under a fresh name.
///
/// # Errors
///
/// Returns a message when the transcript cannot be read or no file can be created.
pub fn export(session: &Session, redact: bool, dir: &Path) -> Result<PathBuf, String> {
    let text = yardmaster_agents::session_markdown(session, ExportOptions { redact })
        .map_err(|e| e.to_string())?;
    let stem = file_stem(session);
    for n in 1..=99 {
        let name = if n == 1 {
            format!("{stem}.md")
        } else {
            format!("{stem}-{n}.md")
        };
        let path = dir.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(text.as_bytes())
                    .map_err(|e| format!("could not write {}: {e}", path.display()))?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("could not create {}: {e}", path.display())),
        }
    }
    Err(format!(
        "{} already holds 99 exports of this session",
        dir.display()
    ))
}

/// `claude-code-yardmaster-1a2b3c4d`: agent, project, and the start of the id, reduced to
/// characters every file system accepts.
fn file_stem(session: &Session) -> String {
    let project = session
        .cwd
        .as_deref()
        .map(|c| project_label(Some(c)))
        .unwrap_or_default();
    let id: String = session.id.chars().take(8).collect();
    let raw = format!("{}-{project}-{id}", session.agent.label());
    let mut out = String::new();
    for c in raw.chars() {
        if c.is_alphanumeric() || c == '.' || c == '_' {
            out.extend(c.to_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches(['-', '.']).to_owned();
    if out.is_empty() {
        "session".to_owned()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yardmaster_core::Agent;

    #[test]
    fn lead_in_keeps_the_end_from_a_word() {
        assert_eq!(lead_in("short "), "short ");
        assert_eq!(
            lead_in("…the checkout e2e test fails one run in five, find "),
            "…one run in five, find "
        );
    }

    #[test]
    fn stems_are_safe_file_names() {
        let mut s = Session::new(Agent::ClaudeCode, "1a2b3c4d-5e".into(), PathBuf::from("x"));
        s.cwd = Some(PathBuf::from("/Users/me/My App: v2"));
        assert_eq!(file_stem(&s), "claude-code-my-app-v2-1a2b3c4d");
        s.cwd = None;
        s.id = String::new();
        assert_eq!(file_stem(&s), "claude-code");
    }

    #[test]
    fn export_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("yardmaster-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let transcript = dir.join("t.jsonl");
        std::fs::write(&transcript, "").unwrap();
        let s = Session::new(Agent::Codex, "abcd1234".into(), transcript);
        let first = export(&s, true, &dir).unwrap();
        let second = export(&s, true, &dir).unwrap();
        assert_eq!(first.file_name().unwrap(), "codex-abcd1234.md");
        assert_eq!(second.file_name().unwrap(), "codex-abcd1234-2.md");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
