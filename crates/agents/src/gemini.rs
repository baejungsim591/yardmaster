//! Gemini CLI: `~/.gemini/tmp/<project>/chats/session-<time>-<short id>.jsonl`.
//!
//! Checked 2026-10-31 against the gemini-cli sources (Apache-2.0):
//! `chatRecordingService.ts`, `chatRecordingTypes.ts`, `sessionOperations.ts`,
//! `storage.ts`, and `projectRegistry.ts`. The record rules below follow
//! `createJsonlRecordAccumulator`.
//!
//! - `<project>` is a short slug (`my-app`, `my-app-1`) registered in
//!   `~/.gemini/projects.json` (`projects`: folder → slug) and confirmed by a
//!   `.project_root` file inside it. Older versions named it by the SHA-256 of the
//!   folder, which cannot be turned back into a folder: those sessions have no `cwd`
//!   (Gemini CLI renames the folder to the slug the next time it runs there).
//! - A session file is JSONL. A metadata line (`sessionId`, `projectHash`,
//!   `startTime`, `lastUpdated`, `kind`) comes first, then message records (`id`,
//!   `timestamp`, `type` = `user` / `gemini` / `info` / `error` / `warning`, `content`,
//!   `displayContent`, and on `gemini` messages `toolCalls`, `thoughts`, `tokens`,
//!   `model`). A message is written again whole, same `id`, each time it changes: the
//!   later version wins and keeps its place. `{"$set": …}` updates the metadata
//!   (`summary` is the title; a `messages` array replaces the history),
//!   `{"$rewindTo": id}` drops that message and everything after it, and
//!   `{"$patch": …}` changes content, removes ids, or reorders. Files written before
//!   the JSONL format are one JSON object with a `messages` array.
//! - Subagents write `chats/<parent session id>/<agent id>.jsonl` (`kind` =
//!   `subagent`); they are folded into the parent.
//! - Beside the transcript, a session owns `logs/session-<id>.jsonl`,
//!   `tool-outputs/session-<id>/`, and `<id>/` (plans, tasks): the files Gemini CLI
//!   itself deletes with a session. A subagent's own files of that kind are not
//!   listed (Reclaim moves a session by its own id).
//!
//! Tokens: `input` is the prompt including cached tokens, `tool` the tool-use prompt
//! on top of it, `thoughts` the thinking on top of `output`; they are normalised to
//! [`TokenTotals`]. Tokens of rewound messages still count: they were used.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use yardmaster_core::Agent;

use crate::claude::note_skipped;
use crate::fsutil::{modified_ms, subdirs, tree_bytes};
use crate::live::LiveStatus;
use crate::model::{Scan, Session, SlotSink, TokenTotals};
use crate::transcript::{clean_prompt, one_line, tool_detail, Entry, Speaker, FIRST_PROMPT_CHARS};
use crate::usage::rfc3339_ms;
use crate::{Error, Result, Vendor};

/// Prefix of a main session's file name.
const SESSION_PREFIX: &str = "session-";

/// Folder names a session id must never stand for (Gemini CLI's own reserved names,
/// plus the other folders of a project directory).
const RESERVED: [&str; 9] = [
    "chats",
    "logs",
    "tool-outputs",
    "checkpoints",
    "memory",
    "plans",
    "tracker",
    "tasks",
    "shell_history",
];

/// Bytes read from each end of a live session's file.
const LIVE_PROBE_BYTES: u64 = 64 * 1024;

/// A session file written up to this long before its process started still counts
/// (clock skew; a resumed session keeps its file).
const START_SLACK_MS: u64 = 60_000;

/// Reader for a Gemini CLI directory.
#[derive(Debug, Clone)]
pub struct GeminiCli {
    root: PathBuf,
}

impl GeminiCli {
    /// Read the Gemini CLI directory at `root` (normally `~/.gemini`).
    #[must_use]
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

impl Vendor for GeminiCli {
    fn agent(&self) -> Agent {
        Agent::GeminiCli
    }

    fn root(&self) -> &Path {
        &self.root
    }

    fn sessions(&self) -> Result<Scan> {
        let tmp = self.root.join("tmp");
        let mut scan = Scan::default();
        if !tmp.is_dir() {
            return Ok(scan);
        }
        let projects = subdirs(&tmp).map_err(|source| Error::Io {
            path: tmp.clone(),
            source,
        })?;
        let registry = read_registry(&self.root);
        for project in projects {
            let cwd = project_folder(&project, &registry);
            read_project(&project, cwd.as_deref(), &mut scan);
        }
        note_skipped(&mut scan, "Gemini CLI");
        scan.sort_newest_first();
        Ok(scan)
    }
}

/// The sessions of one project folder (`tmp/<project>`), subagents folded in.
fn read_project(project: &Path, cwd: Option<&Path>, scan: &mut Scan) {
    let chats = project.join("chats");
    let mut sessions: Vec<Session> = Vec::new();
    for path in chat_files(&chats)
        .into_iter()
        .filter(|p| is_session_file(p))
    {
        match read_session(&path, Some(project), cwd) {
            Ok(session) => sessions.push(session),
            Err(err) => scan
                .notes
                .push(format!("Gemini CLI: cannot read {}: {err}", path.display())),
        }
    }
    for dir in subdirs(&chats).unwrap_or_default() {
        let Some(parent) = dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        for path in chat_files(&dir) {
            match read_session(&path, None, cwd) {
                Ok(mut child) => {
                    if let Some(owner) = sessions.iter_mut().find(|s| sanitize(&s.id) == parent) {
                        owner.absorb(child);
                    } else {
                        child.subagent = true;
                        scan.sessions.push(child);
                    }
                }
                Err(err) => scan
                    .notes
                    .push(format!("Gemini CLI: cannot read {}: {err}", path.display())),
            }
        }
    }
    scan.sessions.extend(sessions);
}

/// `.jsonl` and (older) `.json` files directly in `dir`, sorted; none when it is
/// missing.
fn chat_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl" || e == "json"))
        .collect();
    out.sort();
    out
}

fn is_session_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with(SESSION_PREFIX))
}

/// One session file. `project` is its project folder (`tmp/<project>`) for a main
/// session, whose per-session files are then listed too; `None` for a subagent.
fn read_session(
    path: &Path,
    project: Option<&Path>,
    cwd: Option<&Path>,
) -> std::io::Result<Session> {
    let conv = Conversation::parse(&fs::read(path)?);
    let Some(id) = conv.session_id.clone() else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "no session id",
        ));
    };
    let mut s = Session::new(Agent::GeminiCli, id, path.to_path_buf());
    s.title = conv
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned);
    s.cwd = cwd.map(Path::to_path_buf);
    s.subagent = conv.kind.as_deref() == Some("subagent") && project.is_some();
    if let Some(start) = &conv.start_time {
        s.saw_timestamp(start);
    }
    for m in conv.messages() {
        if let Some(at) = &m.timestamp {
            s.saw_timestamp(at);
        }
        if let Some(model) = m.model.as_ref().filter(|m| !m.is_empty()) {
            if !s.models.contains(model) {
                s.models.push(model.clone());
            }
        }
        if m.kind.as_deref() == Some("user") {
            if let Some(text) = user_text(m).filter(|t| counts_as_prompt(t)) {
                s.turns = s.turns.saturating_add(1);
                if s.first_prompt.is_none() {
                    s.first_prompt = Some(one_line(&text, FIRST_PROMPT_CHARS));
                }
            }
        }
    }
    if let Some(last) = &conv.last_updated {
        s.saw_timestamp(last);
    }
    s.modified_ms = modified_ms(path);
    let fallback_ms = s
        .last_activity_at
        .as_deref()
        .and_then(rfc3339_ms)
        .or(s.modified_ms)
        .unwrap_or(0);
    let mut sink = SlotSink::default();
    for used in conv.usage.values() {
        s.tokens.add(&used.tokens);
        let at = used
            .at
            .as_deref()
            .and_then(rfc3339_ms)
            .unwrap_or(fallback_ms);
        sink.add(at, used.model.as_deref(), &used.tokens);
        if let Some(model) = used.model.as_ref().filter(|m| !m.is_empty()) {
            if !s.models.contains(model) {
                s.models.push(model.clone());
            }
        }
    }
    s.models.sort();
    s.usage = sink.into_slots();
    if let Some(project) = project {
        s.paths.extend(session_files(project, &s.id));
    }
    s.bytes = s.paths.iter().map(|p| tree_bytes(p)).sum();
    s.skipped_lines = conv.skipped;
    Ok(s)
}

/// The per-session files of `id` in `project` that exist (see the module docs).
fn session_files(project: &Path, id: &str) -> Vec<PathBuf> {
    if !is_safe_id(id) {
        return Vec::new();
    }
    [
        project.join("logs").join(format!("session-{id}.jsonl")),
        project.join("tool-outputs").join(format!("session-{id}")),
        project.join(id),
    ]
    .into_iter()
    .filter(|p| fs::symlink_metadata(p).is_ok_and(|m| !m.file_type().is_symlink()))
    .collect()
}

/// A session id that can name files: Gemini CLI's own sanitised alphabet, at least
/// eight characters (it derives a short id from the first eight), and none of the
/// folder names a project directory uses for other things.
pub(crate) fn is_safe_id(id: &str) -> bool {
    id.len() >= 8
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && !RESERVED.iter().any(|r| r.eq_ignore_ascii_case(id))
}

/// Gemini CLI's `sanitizeFilenamePart`: anything but ASCII letters, digits, `_`, `-`
/// becomes `_`.
fn sanitize(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Project slug → folder, from `projects.json` (`{"projects": {folder: slug}}`).
fn read_registry(root: &Path) -> HashMap<String, PathBuf> {
    let Ok(bytes) = fs::read(root.join("projects.json")) else {
        return HashMap::new();
    };
    let Ok(json) = serde_json::from_slice::<Value>(&bytes) else {
        return HashMap::new();
    };
    json.get("projects")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter_map(|(folder, slug)| {
                    Some((slug.as_str()?.to_owned(), PathBuf::from(folder)))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The folder a project directory belongs to: its `.project_root` marker, else the
/// registry entry for its name.
fn project_folder(project: &Path, registry: &HashMap<String, PathBuf>) -> Option<PathBuf> {
    let marker = fs::read_to_string(project.join(".project_root")).ok();
    if let Some(folder) = marker.as_deref().map(str::trim).filter(|f| !f.is_empty()) {
        return Some(PathBuf::from(folder));
    }
    let name = project.file_name()?.to_str()?;
    registry.get(name).cloned()
}

/// Gemini CLI lowercases folders on Windows before registering them.
fn same_folder(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    } else {
        a == b
    }
}

/* --- Records ----------------------------------------------------------------------- */

/// One message as last written.
#[derive(Debug, Clone, Default)]
struct Message {
    id: String,
    timestamp: Option<String>,
    kind: Option<String>,
    content: Option<Value>,
    display_content: Option<Value>,
    tool_calls: Vec<ToolCall>,
    model: Option<String>,
    tokens: Option<TokenTotals>,
}

#[derive(Debug, Clone, Default)]
struct ToolCall {
    name: String,
    args: Option<Value>,
    status: Option<String>,
    timestamp: Option<String>,
}

/// Tokens one `gemini` message used.
#[derive(Debug, Clone)]
struct Used {
    at: Option<String>,
    model: Option<String>,
    tokens: TokenTotals,
}

/// A session file replayed the way Gemini CLI loads it.
#[derive(Debug, Default)]
struct Conversation {
    session_id: Option<String>,
    start_time: Option<String>,
    last_updated: Option<String>,
    summary: Option<String>,
    kind: Option<String>,
    /// Message ids in order.
    order: Vec<String>,
    messages: HashMap<String, Message>,
    /// Tokens by message id, latest version, rewound messages included.
    usage: HashMap<String, Used>,
    /// Lines that are not JSON.
    skipped: u32,
}

impl Conversation {
    fn parse(bytes: &[u8]) -> Self {
        let mut conv = Self::default();
        for line in bytes.split(|b| *b == b'\n') {
            let line = line.trim_ascii();
            if line.is_empty() {
                continue;
            }
            match serde_json::from_slice::<Value>(line) {
                Ok(Value::Object(record)) => conv.apply(&record),
                Ok(_) => {}
                Err(_) => conv.skipped = conv.skipped.saturating_add(1),
            }
        }
        if conv.session_id.is_none() {
            // Before JSONL: one (usually pretty-printed) JSON object.
            if let Ok(Value::Object(record)) = serde_json::from_slice::<Value>(bytes) {
                if record.get("sessionId").is_some_and(Value::is_string) {
                    let mut legacy = Self::default();
                    legacy.merge_meta(&record, false);
                    return legacy;
                }
            }
        }
        conv
    }

    fn apply(&mut self, record: &Map<String, Value>) {
        if let Some(to) = record.get("$rewindTo").and_then(Value::as_str) {
            self.rewind(to);
        } else if let Some(Value::Object(patch)) = record.get("$patch") {
            self.patch(patch);
        } else if record.get("id").is_some_and(Value::is_string) {
            if let Some(m) = message(record) {
                self.put(m);
            }
        } else if let Some(Value::Object(set)) = record.get("$set") {
            self.merge_meta(set, true);
        } else if record.get("sessionId").is_some_and(Value::is_string)
            && record.get("projectHash").is_some_and(Value::is_string)
        {
            self.merge_meta(record, false);
        }
    }

    /// Take the metadata fields of `record`; its `messages` replace the history when
    /// `replace` (a `$set`), else are added.
    fn merge_meta(&mut self, record: &Map<String, Value>, replace: bool) {
        let text = |key: &str| record.get(key).map(|v| v.as_str().map(str::to_owned));
        if let Some(v) = text("sessionId") {
            self.session_id = v;
        }
        if let Some(v) = text("startTime") {
            self.start_time = v;
        }
        if let Some(v) = text("lastUpdated") {
            self.last_updated = v;
        }
        if let Some(v) = text("summary") {
            self.summary = v;
        }
        if let Some(v) = text("kind") {
            self.kind = v;
        }
        if let Some(Value::Array(messages)) = record.get("messages") {
            if replace {
                self.order.clear();
                self.messages.clear();
            }
            for m in messages {
                if let Some(m) = m.as_object().and_then(message) {
                    self.put(m);
                }
            }
        }
    }

    fn put(&mut self, m: Message) {
        if m.kind.as_deref() == Some("gemini") {
            if let Some(tokens) = m.tokens {
                self.usage.insert(
                    m.id.clone(),
                    Used {
                        at: m.timestamp.clone(),
                        model: m.model.clone(),
                        tokens,
                    },
                );
            }
        }
        if !self.messages.contains_key(&m.id) {
            self.order.push(m.id.clone());
        }
        self.messages.insert(m.id.clone(), m);
    }

    fn rewind(&mut self, to: &str) {
        if let Some(at) = self.order.iter().position(|id| id == to) {
            for id in self.order.drain(at..) {
                self.messages.remove(&id);
            }
        } else {
            self.order.clear();
            self.messages.clear();
        }
    }

    fn patch(&mut self, patch: &Map<String, Value>) {
        if patch.get("id").is_some_and(Value::is_string) {
            self.patch_one(patch);
        }
        if let Some(Value::Array(updates)) = patch.get("updates") {
            for update in updates.iter().filter_map(Value::as_object) {
                if update.get("id").is_some_and(Value::is_string) {
                    self.patch_one(update);
                }
            }
        }
        if let Some(Value::Array(ids)) = patch.get("removeIds") {
            for id in ids.iter().filter_map(Value::as_str) {
                self.order.retain(|o| o != id);
                self.messages.remove(id);
            }
        }
        if let Some(Value::Array(ids)) = patch.get("orderIds") {
            let mut moved: Vec<String> = Vec::new();
            for id in ids.iter().filter_map(Value::as_str) {
                if self.messages.contains_key(id) && !moved.iter().any(|m| m == id) {
                    moved.push(id.to_owned());
                }
            }
            self.order.retain(|id| !moved.contains(id));
            self.order.extend(moved);
        }
    }

    /// Only content is kept from a patch; tool results are not read.
    fn patch_one(&mut self, patch: &Map<String, Value>) {
        let Some(id) = patch.get("id").and_then(Value::as_str) else {
            return;
        };
        if let (Some(m), Some(content)) = (self.messages.get_mut(id), patch.get("content")) {
            m.content = Some(content.clone());
        }
    }

    fn messages(&self) -> impl Iterator<Item = &Message> {
        self.order.iter().filter_map(|id| self.messages.get(id))
    }
}

/// A message record, or `None` when it has no string `id`.
fn message(record: &Map<String, Value>) -> Option<Message> {
    let text = |key: &str| record.get(key).and_then(Value::as_str).map(str::to_owned);
    let tool_calls = record
        .get("toolCalls")
        .and_then(Value::as_array)
        .map(|calls| {
            calls
                .iter()
                .filter_map(Value::as_object)
                .map(|c| ToolCall {
                    name: c
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    args: c.get("args").cloned(),
                    status: c.get("status").and_then(Value::as_str).map(str::to_owned),
                    timestamp: c
                        .get("timestamp")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Message {
        id: text("id")?,
        timestamp: text("timestamp"),
        kind: text("type"),
        content: record.get("content").cloned(),
        display_content: record.get("displayContent").cloned(),
        tool_calls,
        model: text("model"),
        tokens: record.get("tokens").and_then(tokens),
    })
}

/// `TokensSummary` → [`TokenTotals`]. `None` when nothing was used.
fn tokens(v: &Value) -> Option<TokenTotals> {
    let n = |key: &str| v.get(key).and_then(Value::as_u64).unwrap_or(0);
    let cached = n("cached");
    let thoughts = n("thoughts");
    let tokens = TokenTotals {
        input: n("input").saturating_add(n("tool")).saturating_sub(cached),
        cache_read: cached,
        cache_write: 0,
        output: n("output").saturating_add(thoughts),
        reasoning: thoughts,
    };
    (tokens.total() > 0).then_some(tokens)
}

/* --- Text -------------------------------------------------------------------------- */

/// The text of a `PartListUnion`: a string, a part, or a list of either. Thought parts
/// are left out.
fn parts_text(v: &Value) -> String {
    fn part(p: &Value) -> &str {
        match p {
            Value::String(s) => s,
            Value::Object(o) if o.get("thought").and_then(Value::as_bool) != Some(true) => {
                o.get("text").and_then(Value::as_str).unwrap_or("")
            }
            _ => "",
        }
    }
    match v {
        Value::Array(parts) => parts
            .iter()
            .map(part)
            .filter(|t| !t.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        other => part(other).to_owned(),
    }
}

/// What the user typed: `displayContent` (without expanded `@file` contents) when
/// recorded, else `content`; context Gemini CLI injected is dropped.
fn user_text(m: &Message) -> Option<String> {
    let raw = parts_text(m.display_content.as_ref().or(m.content.as_ref())?);
    let raw = raw.trim();
    if raw.starts_with("<session_context>") || raw.starts_with("<hook_context>") {
        return None;
    }
    clean_prompt(raw)
}

/// Gemini CLI's rule for a prompt that makes a session worth resuming: not a slash
/// command and not a `?` help request.
fn counts_as_prompt(text: &str) -> bool {
    !text.starts_with('/') && !text.starts_with('?')
}

/// Every entry of the session file at `path`, in order.
///
/// # Errors
///
/// [`Error::Io`] when the file cannot be read.
pub(crate) fn entries(path: &Path) -> Result<Vec<Entry>> {
    let bytes = fs::read(path).map_err(|source| Error::Io {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(entries_from(&bytes))
}

/// Every entry of a session file's bytes, in order.
pub(crate) fn entries_from(bytes: &[u8]) -> Vec<Entry> {
    conversation_entries(&Conversation::parse(bytes))
}

fn conversation_entries(conv: &Conversation) -> Vec<Entry> {
    let mut out = Vec::new();
    for m in conv.messages() {
        match m.kind.as_deref() {
            Some("user") => {
                if let Some(text) = user_text(m) {
                    out.push(Entry::Message {
                        speaker: Speaker::User,
                        text,
                        at: m.timestamp.clone(),
                    });
                }
            }
            Some("gemini") => {
                let text = m.content.as_ref().map(parts_text).unwrap_or_default();
                let text = text.trim();
                if !text.is_empty() {
                    out.push(Entry::Message {
                        speaker: Speaker::Assistant,
                        text: text.to_owned(),
                        at: m.timestamp.clone(),
                    });
                }
                for call in m.tool_calls.iter().filter(|c| !c.name.is_empty()) {
                    out.push(Entry::Tool {
                        name: call.name.clone(),
                        detail: call.args.as_ref().and_then(tool_detail),
                        at: call.timestamp.clone().or_else(|| m.timestamp.clone()),
                    });
                }
            }
            _ => {}
        }
    }
    out
}

/* --- Live -------------------------------------------------------------------------- */

/// The session a running Gemini CLI process works on, as far as its files tell.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LiveFound {
    pub id: String,
    pub title: Option<String>,
    pub status: LiveStatus,
    pub since_ms: Option<u64>,
    pub transcript: PathBuf,
}

/// The newest main session file of the project in `cwd` written since `started_ms`
/// (less a minute of slack). Reads the file's first and last 64 KiB only, so a long
/// session costs the same as a short one.
pub(crate) fn newest_in(root: &Path, cwd: &Path, started_ms: Option<u64>) -> Option<LiveFound> {
    let registry = read_registry(root);
    let mut best: Option<(u64, PathBuf)> = None;
    for project in subdirs(&root.join("tmp")).ok()? {
        if !project_folder(&project, &registry).is_some_and(|f| same_folder(&f, cwd)) {
            continue;
        }
        for file in chat_files(&project.join("chats")) {
            if !is_session_file(&file) {
                continue;
            }
            let Some(modified) = modified_ms(&file) else {
                continue;
            };
            if started_ms.is_some_and(|s| modified.saturating_add(START_SLACK_MS) < s) {
                continue;
            }
            if best.as_ref().is_none_or(|(m, _)| modified > *m) {
                best = Some((modified, file));
            }
        }
    }
    let (_, path) = best?;
    let (head, tail) = ends(&path)?;
    let mut found = live_from(&head, &tail)?;
    found.transcript = path;
    Some(found)
}

/// The first and last [`LIVE_PROBE_BYTES`] of a file (the same bytes twice when it
/// is short).
fn ends(path: &Path) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let mut head = Vec::new();
    (&mut file)
        .take(LIVE_PROBE_BYTES)
        .read_to_end(&mut head)
        .ok()?;
    if len <= LIVE_PROBE_BYTES {
        return Some((head.clone(), head));
    }
    file.seek(SeekFrom::Start(len - LIVE_PROBE_BYTES)).ok()?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail).ok()?;
    Some((head, tail))
}

/// Session id from the metadata line at the head; title and state from the newest
/// records in the tail. The first piece of a tail is usually a partial line and is
/// skipped as unparsable.
fn live_from(head: &[u8], tail: &[u8]) -> Option<LiveFound> {
    let id = head
        .split(|b| *b == b'\n')
        .filter_map(|l| serde_json::from_slice::<Value>(l.trim_ascii()).ok())
        .find_map(|v| {
            v.get("sessionId")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })?;
    let mut title = None;
    let mut last: Option<Message> = None;
    for line in tail.split(|b| *b == b'\n').rev() {
        let Ok(Value::Object(record)) = serde_json::from_slice::<Value>(line.trim_ascii()) else {
            continue;
        };
        if title.is_none() {
            title = record
                .get("$set")
                .and_then(|s| s.get("summary"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_owned);
        }
        if last.is_none() && !record.contains_key("$patch") {
            last = message(&record)
                .filter(|m| matches!(m.kind.as_deref(), Some("user" | "gemini" | "error")));
        }
        if title.is_some() && last.is_some() {
            break;
        }
    }
    Some(LiveFound {
        id,
        title,
        status: last.as_ref().map_or(LiveStatus::Unknown, status_of),
        since_ms: last
            .as_ref()
            .and_then(|m| m.timestamp.as_deref())
            .and_then(rfc3339_ms),
        transcript: PathBuf::new(),
    })
}

/// The state the latest message implies. A tool call is recorded with its status;
/// whether a pending approval is written before the user answers depends on the
/// Gemini CLI version, so `Waiting` may never show.
fn status_of(m: &Message) -> LiveStatus {
    match m.kind.as_deref() {
        Some("user") => LiveStatus::Working,
        Some("gemini") => {
            let status =
                |c: &ToolCall, any: &[&str]| any.contains(&c.status.as_deref().unwrap_or(""));
            let pending = ["scheduled", "validating", "executing"];
            if m.tool_calls.iter().any(|c| {
                status(c, &["awaiting_approval"]) || (c.name == "ask_user" && status(c, &pending))
            }) {
                LiveStatus::Waiting
            } else if m.tool_calls.iter().any(|c| status(c, &pending)) {
                LiveStatus::Working
            } else if m.tool_calls.iter().any(|c| status(c, &["cancelled"])) {
                LiveStatus::Idle
            } else if !m.tool_calls.is_empty()
                && m.content
                    .as_ref()
                    .map(parts_text)
                    .unwrap_or_default()
                    .trim()
                    .is_empty()
            {
                // Tools ran; the model answers next.
                LiveStatus::Working
            } else {
                LiveStatus::Idle
            }
        }
        Some("error") => LiveStatus::Idle,
        _ => LiveStatus::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conv(lines: &[&str]) -> Conversation {
        Conversation::parse(lines.join("\n").as_bytes())
    }

    fn texts(c: &Conversation) -> Vec<String> {
        conversation_entries(c)
            .iter()
            .map(|e| match e {
                Entry::Message { text, .. } => text.clone(),
                Entry::Tool { name, detail, .. } => {
                    format!("{name}: {}", detail.as_deref().unwrap_or(""))
                }
            })
            .collect()
    }

    const META: &str = r#"{"sessionId":"0b5e7f1c-1111-4222-8333-944455556666","projectHash":"h","startTime":"2026-10-30T09:00:00.000Z","lastUpdated":"2026-10-30T09:00:00.000Z","kind":"main"}"#;

    #[test]
    fn later_versions_win_and_keep_their_place() {
        let c = conv(&[
            META,
            r#"{"id":"u1","timestamp":"2026-10-30T09:00:01.000Z","type":"user","content":[{"text":"fix the build"}]}"#,
            r#"{"id":"g1","timestamp":"2026-10-30T09:00:02.000Z","type":"gemini","content":"","model":"gemini-3-pro"}"#,
            r#"{"id":"g1","timestamp":"2026-10-30T09:00:02.000Z","type":"gemini","content":"Done.","model":"gemini-3-pro","tokens":{"input":100,"output":10,"cached":40,"thoughts":5,"tool":2,"total":117}}"#,
            r#"{"$set":{"lastUpdated":"2026-10-30T09:00:03.000Z","summary":"Fix the build"}}"#,
        ]);
        assert_eq!(
            c.session_id.as_deref(),
            Some("0b5e7f1c-1111-4222-8333-944455556666")
        );
        assert_eq!(c.summary.as_deref(), Some("Fix the build"));
        assert_eq!(texts(&c), vec!["fix the build", "Done."]);
        let used = &c.usage["g1"];
        assert_eq!(used.tokens.input, 62);
        assert_eq!(used.tokens.cache_read, 40);
        assert_eq!(used.tokens.output, 15);
        assert_eq!(used.tokens.reasoning, 5);
        assert_eq!(used.tokens.total(), 117);
    }

    #[test]
    fn rewind_patch_remove_and_order() {
        let c = conv(&[
            META,
            r#"{"id":"a","type":"user","content":"one"}"#,
            r#"{"id":"b","type":"gemini","content":"two","tokens":{"input":5,"output":1,"cached":0,"total":6}}"#,
            r#"{"id":"c","type":"user","content":"three"}"#,
            r#"{"$rewindTo":"b"}"#,
            r#"{"id":"d","type":"user","content":"four"}"#,
            r#"{"id":"e","type":"gemini","content":"five"}"#,
            r#"{"$patch":{"id":"a","content":"one, edited"}}"#,
            r#"{"$patch":{"orderIds":["a"]}}"#,
            r#"{"$patch":{"removeIds":["e"]}}"#,
            "not json",
        ]);
        assert_eq!(texts(&c), vec!["four", "one, edited"]);
        assert_eq!(c.skipped, 1);
        // The rewound reply's tokens were used all the same.
        assert_eq!(c.usage["b"].tokens.total(), 6);
        let rewound_all = conv(&[
            META,
            r#"{"id":"a","type":"user","content":"x"}"#,
            r#"{"$rewindTo":"zzz"}"#,
        ]);
        assert!(texts(&rewound_all).is_empty());
    }

    #[test]
    fn set_messages_replace_the_history_and_legacy_files_load() {
        let c = conv(&[
            META,
            r#"{"id":"a","type":"user","content":"old"}"#,
            r#"{"$set":{"messages":[{"id":"x","type":"user","content":"new"}]}}"#,
        ]);
        assert_eq!(texts(&c), vec!["new"]);

        let legacy = r#"{
  "sessionId": "legacy-session-0001",
  "projectHash": "abc",
  "startTime": "2025-08-01T10:00:00.000Z",
  "lastUpdated": "2025-08-01T10:05:00.000Z",
  "messages": [
    { "id": "1", "timestamp": "2025-08-01T10:00:00.000Z", "type": "user", "content": "hello" },
    { "id": "2", "timestamp": "2025-08-01T10:00:05.000Z", "type": "gemini", "content": "hi",
      "tokens": { "input": 3, "output": 2, "cached": 0, "total": 5 }, "model": "gemini-2.5-pro" }
  ]
}"#;
        let c = Conversation::parse(legacy.as_bytes());
        assert_eq!(c.session_id.as_deref(), Some("legacy-session-0001"));
        assert_eq!(c.skipped, 0);
        assert_eq!(texts(&c), vec!["hello", "hi"]);
        assert_eq!(c.usage["2"].tokens.total(), 5);
    }

    #[test]
    fn prompts_skip_injected_context_and_prefer_what_was_typed() {
        let c = conv(&[
            META,
            r#"{"id":"s","type":"user","content":"<session_context>cwd: /w</session_context>"}"#,
            r#"{"id":"u","type":"user","content":[{"text":"explain @src/a.rs"},{"text":"--- Content from referenced files ---"}],"displayContent":"explain @src/a.rs"}"#,
            r#"{"id":"g","type":"gemini","content":[{"text":"thinking","thought":true},{"text":"It parses."}],"toolCalls":[{"id":"t1","name":"run_shell_command","args":{"command":"cargo test","description":"run tests"},"status":"success","timestamp":"2026-10-30T09:01:00.000Z"},{"id":"t2","name":"read_file","args":{"absolute_path":"/w/src/a.rs"},"status":"success"}]}"#,
            r#"{"id":"i","type":"info","content":"Request cancelled."}"#,
        ]);
        assert_eq!(
            texts(&c),
            vec![
                "explain @src/a.rs",
                "It parses.",
                "run_shell_command: cargo test",
                "read_file: /w/src/a.rs",
            ]
        );
    }

    #[test]
    fn live_state_from_the_tail() {
        let head = format!("{META}\n");
        let found = |tail: &str| live_from(head.as_bytes(), tail.as_bytes()).unwrap();
        let user =
            r#"{"id":"u","timestamp":"2026-10-30T09:00:01.000Z","type":"user","content":"go"}"#;
        assert_eq!(found(user).status, LiveStatus::Working);
        assert_eq!(found(user).since_ms, rfc3339_ms("2026-10-30T09:00:01.000Z"));
        assert_eq!(found(user).id, "0b5e7f1c-1111-4222-8333-944455556666");
        let call = |status: &str, name: &str, text: &str| {
            format!(
                r#"{{"id":"g","type":"gemini","content":"{text}","toolCalls":[{{"id":"t","name":"{name}","args":{{}},"status":"{status}"}}]}}"#
            )
        };
        assert_eq!(
            found(&call("awaiting_approval", "replace", "")).status,
            LiveStatus::Waiting
        );
        assert_eq!(
            found(&call("executing", "ask_user", "")).status,
            LiveStatus::Waiting
        );
        assert_eq!(
            found(&call("executing", "run_shell_command", "")).status,
            LiveStatus::Working
        );
        assert_eq!(
            found(&call("success", "glob", "")).status,
            LiveStatus::Working
        );
        assert_eq!(
            found(&call("cancelled", "glob", "")).status,
            LiveStatus::Idle
        );
        let done = r#"{"id":"g","type":"gemini","content":"All set."}"#;
        let with_title =
            format!("partial line\n{user}\n{done}\n{{\"$set\":{{\"summary\":\"Ship it\"}}}}\n");
        let f = found(&with_title);
        assert_eq!(f.status, LiveStatus::Idle);
        assert_eq!(f.title.as_deref(), Some("Ship it"));
    }

    #[test]
    fn ids_that_can_name_files() {
        assert!(is_safe_id("0b5e7f1c-1111-4222-8333-944455556666"));
        assert!(!is_safe_id("short"));
        assert!(!is_safe_id("../../etc"));
        assert!(!is_safe_id("Checkpoints"));
        assert!(!is_safe_id("tool-outputs"));
        assert_eq!(sanitize("a.b/c"), "a_b_c");
    }
}
