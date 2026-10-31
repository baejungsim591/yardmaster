//! Full-text search over what was said in agent sessions.
//!
//! Searches the prompts and replies of each session's own transcript (see
//! [`transcript`](crate::transcript); tool calls, tool output, reasoning, and
//! subagents are not searched). Case-insensitive; the query is one phrase.
//!
//! Transcripts are mostly tool output, so a line is first checked as raw bytes for the
//! longest plain-ASCII run of the query (ASCII case folded, JSON escaping cannot
//! change it), and only lines that pass are parsed. Files are spread over a few
//! threads. On the maintainer's Mac this searches ~650 MB in well under a second
//! once the files are in the OS cache.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;

use serde::Serialize;
use yardmaster_core::Agent;

use crate::jsonl::for_each_line;
use crate::model::Session;
use crate::transcript::{parse_line, Entry, Speaker};

/// Characters of context kept before a match.
const BEFORE_CHARS: usize = 60;
/// Characters of context kept after a match.
const AFTER_CHARS: usize = 120;
/// Upper bound on worker threads.
const MAX_THREADS: usize = 8;
/// Matches counted per session before counting stops.
const MAX_MATCHES: u32 = 999;

/// Limits for [`search`].
#[derive(Debug, Clone, Copy)]
pub struct SearchOptions {
    /// Most sessions returned (newest first); 0 means all.
    pub limit: usize,
    /// Most snippets kept per session.
    pub snippets: usize,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            limit: 50,
            snippets: 3,
        }
    }
}

/// One match with its surroundings, whitespace collapsed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Snippet {
    /// Who wrote the message.
    pub speaker: Speaker,
    /// RFC 3339 timestamp of the message, as written by the vendor.
    pub at: Option<String>,
    /// Text before the match, starting with `…` when cut.
    pub before: String,
    /// The matched text as written (original case).
    pub matched: String,
    /// Text after the match, ending with `…` when cut.
    pub after: String,
}

/// A session that matched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchHit {
    /// Index into the `sessions` slice given to [`search`].
    pub index: usize,
    /// Matches in the session (capped at 999).
    pub matches: u32,
    /// The first few matches, in transcript order.
    pub snippets: Vec<Snippet>,
}

/// What [`search`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SearchResult {
    /// Matching sessions in the order of the input (newest first for a scan).
    pub hits: Vec<SearchHit>,
    /// Sessions that matched in total, before the limit.
    pub total: usize,
    /// Transcript bytes read.
    pub bytes: u64,
    /// Transcripts that could not be read.
    pub unreadable: usize,
}

/// Search the transcripts of `sessions` for `query`. A query that is empty after
/// trimming finds nothing.
#[must_use]
pub fn search(sessions: &[Session], query: &str, options: SearchOptions) -> SearchResult {
    let Some(needle) = Needle::new(query) else {
        return SearchResult::default();
    };
    let next = AtomicUsize::new(0);
    let found = Mutex::new(Vec::new());
    let totals = Mutex::new((0u64, 0usize));
    let threads = thread::available_parallelism()
        .map_or(2, std::num::NonZeroUsize::get)
        .clamp(1, MAX_THREADS)
        .min(sessions.len().max(1));
    thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let mut local = Vec::new();
                let (mut bytes, mut unreadable) = (0u64, 0usize);
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(session) = sessions.get(i) else {
                        break;
                    };
                    match search_session(session, &needle, options.snippets) {
                        Some((read, hit)) => {
                            bytes = bytes.saturating_add(read);
                            if let Some((matches, snippets)) = hit {
                                local.push(SearchHit {
                                    index: i,
                                    matches,
                                    snippets,
                                });
                            }
                        }
                        None => unreadable += 1,
                    }
                }
                if let Ok(mut f) = found.lock() {
                    f.extend(local);
                }
                if let Ok(mut t) = totals.lock() {
                    t.0 = t.0.saturating_add(bytes);
                    t.1 += unreadable;
                }
            });
        }
    });
    let mut hits = found.into_inner().unwrap_or_default();
    let (bytes, unreadable) = totals.into_inner().unwrap_or_default();
    hits.sort_by_key(|h| h.index);
    let total = hits.len();
    if options.limit > 0 {
        hits.truncate(options.limit);
    }
    SearchResult {
        hits,
        total,
        bytes,
        unreadable,
    }
}

/// `None` when the transcript cannot be read; otherwise bytes read and, if it
/// matched, the match count and snippets.
#[allow(clippy::type_complexity)] // a private helper's tuple, named at the call site
fn search_session(
    session: &Session,
    needle: &Needle,
    max_snippets: usize,
) -> Option<(u64, Option<(u32, Vec<Snippet>)>)> {
    let mut matches = 0u32;
    let mut snippets = Vec::new();
    let bytes = if session.store.is_some() {
        // A session kept in a database (OpenCode): no lines to pre-filter.
        let entries = crate::transcript::read(session).ok()?;
        match_entries(&entries, needle, max_snippets, &mut matches, &mut snippets);
        session.bytes
    } else if session.agent == Agent::GeminiCli {
        // Later records replace and rewind earlier ones: the file is read whole, and
        // parsed only when its bytes can hold the query.
        let raw = std::fs::read(session.transcript()?).ok()?;
        let mut lowered = Vec::new();
        if needle.may_match(&raw, &mut lowered) {
            let entries = crate::gemini::entries_from(&raw);
            match_entries(&entries, needle, max_snippets, &mut matches, &mut snippets);
        }
        raw.len() as u64
    } else {
        let path = session.transcript()?;
        let mut bytes = 0u64;
        let mut lowered = Vec::new();
        let mut entries = Vec::new();
        for_each_line(path, |line| {
            bytes = bytes.saturating_add(line.len() as u64 + 1);
            if matches >= MAX_MATCHES || !needle.may_match(line, &mut lowered) {
                return true;
            }
            entries.clear();
            parse_line(&session.agent, line, &mut entries);
            match_entries(&entries, needle, max_snippets, &mut matches, &mut snippets);
            true
        })
        .ok()?;
        bytes
    };
    Some((
        bytes,
        (matches > 0).then_some((matches.min(MAX_MATCHES), snippets)),
    ))
}

/// Count `needle` in the messages of `entries`, keeping up to `max_snippets` snippets.
fn match_entries(
    entries: &[Entry],
    needle: &Needle,
    max_snippets: usize,
    matches: &mut u32,
    snippets: &mut Vec<Snippet>,
) {
    for entry in entries {
        if *matches >= MAX_MATCHES {
            return;
        }
        let Entry::Message { speaker, text, at } = entry else {
            continue;
        };
        for (start, end) in needle.find_all(text) {
            *matches = matches.saturating_add(1);
            if snippets.len() < max_snippets {
                snippets.push(snippet(*speaker, at.clone(), text, start, end));
            }
        }
    }
}

/// A prepared query.
struct Needle {
    /// The query in lower case.
    lower: String,
    /// Longest run of plain printable ASCII in `lower` (no `"` or `\`, which JSON
    /// escapes), used to reject lines before parsing them. Empty: parse every line.
    key: Vec<u8>,
}

impl Needle {
    fn new(query: &str) -> Option<Self> {
        let mut lower = String::new();
        for c in query
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
        {
            fold(c, &mut lower);
        }
        if lower.is_empty() {
            return None;
        }
        let plain = |c: char| c.is_ascii() && !c.is_ascii_control() && c != '"' && c != '\\';
        let key = lower
            .split(|c: char| !plain(c))
            .max_by_key(|run| run.len())
            .unwrap_or("")
            .as_bytes()
            .to_vec();
        Some(Self { lower, key })
    }

    /// Cheap check on a raw line: can it contain the query at all?
    fn may_match(&self, line: &[u8], scratch: &mut Vec<u8>) -> bool {
        if self.key.is_empty() {
            return true;
        }
        scratch.clear();
        scratch.extend(line.iter().map(u8::to_ascii_lowercase));
        if contains(scratch, &self.key) {
            return true;
        }
        // `İ` and the Kelvin sign fold to ASCII `i` and `k`; redo the check with them
        // folded, only for lines that can hold them.
        let can_fold = self.key.iter().any(|&b| b == b'i' || b == b'k')
            && line.iter().any(|&b| b == 0xC4 || b == 0xE2);
        if !can_fold {
            return false;
        }
        scratch.clear();
        let mut i = 0;
        while i < line.len() {
            match line[i..] {
                [0xC4, 0xB0, ..] => {
                    scratch.push(b'i');
                    i += 2;
                }
                [0xE2, 0x84, 0xAA, ..] => {
                    scratch.push(b'k');
                    i += 3;
                }
                [b, ..] => {
                    scratch.push(b.to_ascii_lowercase());
                    i += 1;
                }
                [] => break,
            }
        }
        contains(scratch, &self.key)
    }

    /// Byte ranges in `text` (original, not lowered) where the query occurs.
    fn find_all(&self, text: &str) -> Vec<(usize, usize)> {
        // Lower-casing can change byte lengths, so keep a map from each byte of the
        // lowered text back to the start of its character in `text`.
        let mut lowered = String::with_capacity(text.len());
        let mut origin = Vec::with_capacity(text.len());
        for (i, c) in text.char_indices() {
            let before = lowered.len();
            fold(c, &mut lowered);
            origin.extend(std::iter::repeat_n(i, lowered.len() - before));
        }
        lowered
            .match_indices(&self.lower)
            .map(|(start, m)| {
                let end = start + m.len();
                let from = origin[start];
                let to = origin.get(end).copied().unwrap_or(text.len());
                (from, to.max(from))
            })
            .collect()
    }
}

/// Lower-case `c` into `out` for comparison. `İ` becomes a plain `i` (Unicode would
/// add a combining dot, so `şirket` would never find `ŞİRKET`).
fn fold(c: char, out: &mut String) {
    if c == 'İ' {
        out.push('i');
    } else {
        out.extend(c.to_lowercase());
    }
}

/// Plain substring search on bytes (`std` has none for `[u8]`). The first byte is
/// located with `iter().position`, which the compiler vectorises.
fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    let Some((&first, rest)) = needle.split_first() else {
        return true;
    };
    let mut from = 0;
    while from + needle.len() <= haystack.len() {
        let Some(pos) = haystack[from..=haystack.len() - needle.len()]
            .iter()
            .position(|&b| b == first)
        else {
            return false;
        };
        let at = from + pos;
        if haystack[at + 1..at + needle.len()] == *rest {
            return true;
        }
        from = at + 1;
    }
    false
}

fn snippet(speaker: Speaker, at: Option<String>, text: &str, start: usize, end: usize) -> Snippet {
    let before_text = &text[..start];
    let after_text = &text[end..];
    let before_chars = before_text.chars().count();
    let before = if before_chars > BEFORE_CHARS {
        let cut: String = before_text
            .chars()
            .skip(before_chars - BEFORE_CHARS)
            .collect();
        format!("…{}", collapse(&cut).trim_start())
    } else {
        collapse(before_text)
    };
    let after = if after_text.chars().count() > AFTER_CHARS {
        let cut: String = after_text.chars().take(AFTER_CHARS).collect();
        format!("{}…", collapse(&cut).trim_end())
    } else {
        collapse(after_text)
    };
    Snippet {
        speaker,
        at,
        before: before.trim_start().to_owned(),
        matched: collapse(&text[start..end]),
        after: after.trim_end().to_owned(),
    }
}

/// Runs of whitespace become one space; leading and trailing spaces are kept as one.
fn collapse(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if c.is_whitespace() {
            space = true;
        } else {
            if space {
                out.push(' ');
                space = false;
            }
            out.push(c);
        }
    }
    if space {
        out.push(' ');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use yardmaster_core::Agent;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("yardmaster-search-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn session(agent: Agent, path: PathBuf) -> Session {
        Session::new(
            agent,
            path.file_stem().unwrap().to_string_lossy().into_owned(),
            path,
        )
    }

    #[test]
    fn finds_prompts_and_replies_not_tool_output() {
        let dir = temp_dir("basic");
        let claude = dir.join("c.jsonl");
        fs::write(
            &claude,
            [
                r#"{"type":"user","message":{"content":"Please add a Health Check endpoint"},"timestamp":"t1"}"#,
                r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"health check output"}]}}"#,
                r#"{"type":"assistant","message":{"content":[{"type":"text","text":"The health\ncheck is at /healthz."},{"type":"tool_use","name":"Bash","input":{"command":"curl health check"}}]},"timestamp":"t2"}"#,
            ]
            .join("\n"),
        )
        .unwrap();
        let codex = dir.join("x.jsonl");
        fs::write(
            &codex,
            r#"{"timestamp":"t3","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"nothing relevant"}]}}"#,
        )
        .unwrap();
        let sessions = vec![
            session(Agent::ClaudeCode, claude),
            session(Agent::Codex, codex),
            session(Agent::Codex, dir.join("missing.jsonl")),
        ];
        let result = search(&sessions, "  HEALTH   check ", SearchOptions::default());
        assert_eq!(result.total, 1);
        assert_eq!(result.unreadable, 1);
        let hit = &result.hits[0];
        assert_eq!(hit.index, 0);
        // The prompt matches; the reply has a newline between the words, tool output
        // and tool calls are not searched.
        assert_eq!(hit.matches, 1);
        assert_eq!(
            hit.snippets[0],
            Snippet {
                speaker: Speaker::User,
                at: Some("t1".into()),
                before: "Please add a ".into(),
                matched: "Health Check".into(),
                after: " endpoint".into(),
            }
        );
        assert_eq!(search(&sessions, "   ", SearchOptions::default()).total, 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn non_ascii_and_escaped_queries() {
        let dir = temp_dir("unicode");
        let path = dir.join("c.jsonl");
        fs::write(
            &path,
            r#"{"type":"user","message":{"content":"ŞİRKET ayarlarını \"hızlı\" yap"}}"#,
        )
        .unwrap();
        let sessions = vec![session(Agent::ClaudeCode, path)];
        let r = search(&sessions, "şirket", SearchOptions::default());
        assert_eq!(r.total, 1);
        assert_eq!(r.hits[0].snippets[0].matched, "ŞİRKET");
        assert_eq!(
            search(&sessions, "\"hızlı\"", SearchOptions::default()).total,
            1
        );
        assert_eq!(search(&sessions, "ğ", SearchOptions::default()).total, 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn limit_keeps_input_order() {
        let dir = temp_dir("limit");
        let mut sessions = Vec::new();
        for i in 0..5 {
            let path = dir.join(format!("{i}.jsonl"));
            fs::write(
                &path,
                r#"{"type":"user","message":{"content":"deploy it"}}"#,
            )
            .unwrap();
            sessions.push(session(Agent::ClaudeCode, path));
        }
        let r = search(
            &sessions,
            "deploy",
            SearchOptions {
                limit: 2,
                snippets: 1,
            },
        );
        assert_eq!(r.total, 5);
        assert_eq!(
            r.hits.iter().map(|h| h.index).collect::<Vec<_>>(),
            vec![0, 1]
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn snippets_are_cut_and_collapsed() {
        let text = format!("{} needle {}", "a ".repeat(80), "b\n".repeat(100));
        let start = text.find("needle").unwrap();
        let s = snippet(Speaker::Assistant, None, &text, start, start + 6);
        assert!(s.before.starts_with('…'));
        assert!(s.after.ends_with('…'));
        assert!(!s.after.contains('\n'));
        assert!(s.before.chars().count() <= BEFORE_CHARS + 1);
    }

    #[test]
    fn byte_contains() {
        assert!(contains(b"hello world", b"o w"));
        assert!(!contains(b"hello", b"hello!"));
        assert!(contains(b"aab", b"ab"));
        assert!(contains(b"x", b""));
    }
}
