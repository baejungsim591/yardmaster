//! OpenCode: sessions in `opencode.db`, the SQLite database in OpenCode's data
//! directory ([`crate::paths::opencode_root`], normally `~/.local/share/opencode`).
//!
//! Two schemas live side by side (checked 2026-10-21 against OpenCode 1.1.25, 1.3.17,
//! 1.4.3, 1.4.6, and 2.0.32):
//!
//! - **v1** (1.x): `session` (`id`, `parent_id`, `directory`, `title`, `version`,
//!   `time_created` / `time_updated` / `time_archived` in epoch milliseconds),
//!   `message` (`data`: `role`, `time.created`, and for answers `modelID` and `tokens`),
//!   and `part` (`data`: `type` `text` (`synthetic` when injected), `reasoning`, `tool`
//!   (`tool`, `state.input`), `step-start`, `patch`, …).
//! - **v2** (2.x): `session_v2` (the same columns; `title` may be null) and
//!   `session_message` (`type` `user` / `assistant` / `system` / `synthetic` / `idle` /
//!   …, ordered by `seq`; `data`: `text` for prompts, and for answers `model.id`,
//!   `tokens`, and `content`, a list of `text`, `reasoning`, and `tool` (`name`,
//!   `state.input`) blocks).
//!
//! OpenCode 2 copies 1.x sessions into v2, so a session is read from v2 when it is
//! there and from v1 otherwise. Child sessions (`parent_id`, spawned by the `task`
//! tool) fold into their top-most parent. A title OpenCode has not generated yet
//! (`New session - …`, `Child session - …`) counts as no title.
//!
//! Tokens: OpenCode's `output` leaves reasoning out (a separate count) and its `input`
//! leaves cache reads and writes out, so [`TokenTotals::output`] is `output +
//! reasoning`. Each answer lands in the usage slot of its `time.created` under its
//! model.
//!
//! The database is opened read-only (`SQLITE_OPEN_READ_ONLY` and `PRAGMA query_only`).
//! Readers of a WAL database share its `-shm` index file, so SQLite may update that
//! file; no row is ever written. Credential tables (`account`, `credential`, …) are
//! never queried. Sessions have no files of their own: [`Session::paths`] is empty,
//! [`Session::store`] names the database, and [`Session::bytes`] is the size of the
//! session's rows. Reclaim leaves them alone.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::types::FromSql;
use rusqlite::{Connection, OpenFlags, Row};
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use yardmaster_core::Agent;

use crate::claude::note_skipped;
use crate::codex::fold_subagents;
use crate::hygiene::Where;
use crate::model::{Scan, Session, SlotSink, TokenTotals};
use crate::transcript::{clean_prompt, one_line, tool_detail, Entry, Speaker, FIRST_PROMPT_CHARS};
use crate::usage::ms_rfc3339;
use crate::{Error, Result, Vendor};

/// The database file inside the data directory.
const DB_FILE: &str = "opencode.db";

/// How long a query waits while OpenCode holds a write lock.
const BUSY_TIMEOUT: Duration = Duration::from_secs(2);

/// User messages tried, in order, for a session's first prompt (v1 keeps the text in
/// `part`, one query per message).
const PROMPT_CANDIDATES: usize = 5;

/// Reader for an OpenCode data directory.
#[derive(Debug, Clone)]
pub struct OpenCode {
    root: PathBuf,
}

impl OpenCode {
    /// Read the OpenCode data directory at `root` (normally `~/.local/share/opencode`).
    #[must_use]
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// The session database, `<root>/opencode.db`.
    #[must_use]
    pub fn database(&self) -> PathBuf {
        self.root.join(DB_FILE)
    }
}

impl Vendor for OpenCode {
    fn agent(&self) -> Agent {
        Agent::OpenCode
    }

    fn root(&self) -> &Path {
        &self.root
    }

    fn sessions(&self) -> Result<Scan> {
        let db = self.database();
        if !db.is_file() {
            return Ok(Scan::default());
        }
        let conn = open(&db)?;
        let sessions = read_sessions(&conn, &db).map_err(|e| db_error(&db, &e))?;
        let mut scan = Scan {
            sessions,
            notes: Vec::new(),
        };
        note_skipped(&mut scan, "OpenCode");
        scan.sort_newest_first();
        Ok(scan)
    }
}

/// Every entry of the OpenCode session `id` kept in `db`, in order.
///
/// # Errors
///
/// [`Error::Database`] when the database cannot be opened or queried.
pub(crate) fn entries(db: &Path, id: &str) -> Result<Vec<Entry>> {
    let conn = open(db)?;
    read_entries(&conn, id).map_err(|e| db_error(db, &e))
}

/// Open `db` read-only.
pub(crate) fn open(db: &Path) -> Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(db, flags).map_err(|e| db_error(db, &e))?;
    conn.busy_timeout(BUSY_TIMEOUT)
        .and_then(|()| conn.pragma_update(None, "query_only", true))
        .map_err(|e| db_error(db, &e))?;
    Ok(conn)
}

pub(crate) fn db_error(db: &Path, err: &rusqlite::Error) -> Error {
    Error::Database {
        path: db.to_path_buf(),
        message: err.to_string(),
    }
}

pub(crate) fn table_names(conn: &Connection) -> rusqlite::Result<HashSet<String>> {
    let mut stmt = conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?;
    let names = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<HashSet<_>>>()?;
    Ok(names)
}

/// Both schemas, v2 first; children folded into their parents.
fn read_sessions(conn: &Connection, db: &Path) -> rusqlite::Result<Vec<Session>> {
    let tables = table_names(conn)?;
    let mut read: Vec<(Session, Option<String>)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    if tables.contains("session_v2") && tables.contains("session_message") {
        let mut found = v2_messages(conn)?;
        for header in headers(conn, Schema::V2)? {
            let acc = found.remove(&header.id).unwrap_or_default();
            seen.insert(header.id.clone());
            read.push(header.into_session(db, acc));
        }
    }
    if tables.contains("session") && tables.contains("message") {
        let rest: Vec<Header> = headers(conn, Schema::V1)?
            .into_iter()
            .filter(|h| !seen.contains(&h.id))
            .collect();
        if !rest.is_empty() {
            let mut found = v1_messages(conn, tables.contains("part"))?;
            for header in rest {
                let acc = found.remove(&header.id).unwrap_or_default();
                read.push(header.into_session(db, acc));
            }
        }
    }
    Ok(fold_subagents(read))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Schema {
    V1,
    V2,
}

impl Schema {
    fn session_table(self) -> &'static str {
        match self {
            Self::V1 => "session",
            Self::V2 => "session_v2",
        }
    }
}

/// One row of `session` or `session_v2`.
struct Header {
    id: String,
    parent: Option<String>,
    directory: Option<String>,
    title: Option<String>,
    version: Option<String>,
    created_ms: Option<u64>,
    updated_ms: Option<u64>,
    archived: bool,
}

/// A column by name, `None` when it is missing (another OpenCode version), NULL, or of
/// another type.
pub(crate) fn col<T: FromSql>(row: &Row<'_>, name: &str) -> Option<T> {
    row.get::<_, Option<T>>(name).ok().flatten()
}

pub(crate) fn col_ms(row: &Row<'_>, name: &str) -> Option<u64> {
    col::<i64>(row, name).and_then(|v| u64::try_from(v).ok())
}

/// Every session row of `schema`. Columns are read by name, so a column added or
/// dropped by another OpenCode version does not matter.
fn headers(conn: &Connection, schema: Schema) -> rusqlite::Result<Vec<Header>> {
    // The table name is one of two constants, never input.
    let mut stmt = conn.prepare(&format!("SELECT * FROM {}", schema.session_table()))?;
    let mut rows = stmt.query([])?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        let Some(id) = col::<String>(row, "id").filter(|id| !id.is_empty()) else {
            continue;
        };
        out.push(Header {
            id,
            parent: col::<String>(row, "parent_id").filter(|p| !p.is_empty()),
            directory: col::<String>(row, "directory").filter(|d| !d.is_empty()),
            title: col::<String>(row, "title").filter(|t| is_real_title(t)),
            version: col::<String>(row, "version").filter(|v| !v.is_empty()),
            created_ms: col_ms(row, "time_created"),
            updated_ms: col_ms(row, "time_updated"),
            archived: col_ms(row, "time_archived").is_some(),
        });
    }
    Ok(out)
}

/// False for the placeholder titles OpenCode uses until it has generated one.
pub(crate) fn is_real_title(title: &str) -> bool {
    let title = title.trim();
    !(title.is_empty()
        || title.starts_with("New session - ")
        || title.starts_with("Child session - "))
}

impl Header {
    /// The session and its parent id.
    fn into_session(self, db: &Path, acc: Acc) -> (Session, Option<String>) {
        let mut s = Session::in_store(Agent::OpenCode, self.id, db.to_path_buf());
        s.title = self.title;
        s.cwd = self.directory.map(PathBuf::from);
        s.agent_version = self.version;
        s.archived = self.archived;
        s.subagent = self.parent.is_some();
        s.first_prompt = acc.first_prompt;
        s.models = acc.models.into_iter().collect();
        if let Some(ms) = acc.first_ms.or(self.created_ms) {
            s.saw_timestamp(&ms_rfc3339(ms));
        }
        if let Some(ms) = acc.last_ms.or(self.updated_ms) {
            s.saw_timestamp(&ms_rfc3339(ms));
        }
        s.modified_ms = self.updated_ms.max(acc.last_ms);
        s.turns = acc.turns;
        s.tokens = acc.tokens;
        s.usage = acc.sink.into_slots();
        s.bytes = acc.bytes;
        s.skipped_lines = acc.skipped;
        (s, self.parent)
    }
}

/// What the messages of one session add up to.
#[derive(Default)]
struct Acc {
    sink: SlotSink,
    tokens: TokenTotals,
    models: BTreeSet<String>,
    turns: u32,
    first_ms: Option<u64>,
    last_ms: Option<u64>,
    first_prompt: Option<String>,
    /// v1: the first user messages, whose text parts hold the first prompt.
    user_ids: Vec<String>,
    bytes: u64,
    skipped: u32,
}

impl Acc {
    fn saw(&mut self, ms: u64) {
        if ms == 0 {
            return;
        }
        self.first_ms = Some(self.first_ms.map_or(ms, |f| f.min(ms)));
        self.last_ms = Some(self.last_ms.map_or(ms, |l| l.max(ms)));
    }

    fn answer(&mut self, at_ms: u64, model: Option<&str>, tokens: &Tokens) {
        let model = model.filter(|m| !m.is_empty());
        if let Some(m) = model {
            self.models.insert(m.to_owned());
        }
        let totals = tokens.totals();
        self.tokens.add(&totals);
        self.sink.add(at_ms, model, &totals);
    }

    fn prompt(&mut self, text: &str) {
        if self.first_prompt.is_none() {
            self.first_prompt = clean_prompt(text).map(|t| one_line(&t, FIRST_PROMPT_CHARS));
        }
    }

    fn add_bytes(&mut self, n: usize) {
        self.bytes = self.bytes.saturating_add(n as u64);
    }
}

/// The `data` column of the current row as raw bytes (TEXT or BLOB).
fn data<'r>(row: &'r Row<'_>, idx: usize) -> Option<&'r [u8]> {
    row.get_ref(idx).ok().and_then(|v| v.as_bytes().ok())
}

/// The message's own time, else the row's `time_created`.
fn when(own: u64, row_ms: Option<u64>) -> u64 {
    if own > 0 {
        own
    } else {
        row_ms.unwrap_or(0)
    }
}

/// v2: sum `session_message` per session.
fn v2_messages(conn: &Connection) -> rusqlite::Result<HashMap<String, Acc>> {
    let mut out: HashMap<String, Acc> = HashMap::new();
    let mut stmt = conn.prepare(
        "SELECT session_id, type, time_created, data FROM session_message \
         ORDER BY session_id, seq",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let Some(session) = row.get::<_, Option<String>>(0)? else {
            continue;
        };
        let kind = row.get::<_, Option<String>>(1)?.unwrap_or_default();
        let row_ms = row
            .get::<_, Option<i64>>(2)?
            .and_then(|v| u64::try_from(v).ok());
        let acc = out.entry(session).or_default();
        let Some(bytes) = data(row, 3) else {
            continue;
        };
        acc.add_bytes(bytes.len());
        if kind != "user" && kind != "assistant" {
            continue;
        }
        let Ok(msg) = serde_json::from_slice::<V2Summary>(bytes) else {
            acc.skipped = acc.skipped.saturating_add(1);
            continue;
        };
        let at = when(msg.time.created, row_ms);
        acc.saw(at);
        if kind == "user" {
            acc.turns = acc.turns.saturating_add(1);
            if let Some(text) = &msg.text {
                acc.prompt(text);
            }
        } else if let Some(tokens) = &msg.tokens {
            acc.answer(at, msg.model.as_ref().and_then(ModelRef::id), tokens);
        }
    }
    Ok(out)
}

/// v1: sum `message` per session, then size the parts and find the first prompt.
fn v1_messages(conn: &Connection, parts: bool) -> rusqlite::Result<HashMap<String, Acc>> {
    let mut out: HashMap<String, Acc> = HashMap::new();
    let mut stmt = conn.prepare(
        "SELECT session_id, id, time_created, data FROM message \
         ORDER BY session_id, time_created, id",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let Some(session) = row.get::<_, Option<String>>(0)? else {
            continue;
        };
        let id = row.get::<_, Option<String>>(1)?.unwrap_or_default();
        let row_ms = row
            .get::<_, Option<i64>>(2)?
            .and_then(|v| u64::try_from(v).ok());
        let acc = out.entry(session).or_default();
        let Some(bytes) = data(row, 3) else {
            continue;
        };
        acc.add_bytes(bytes.len());
        let Ok(msg) = serde_json::from_slice::<V1Message>(bytes) else {
            acc.skipped = acc.skipped.saturating_add(1);
            continue;
        };
        let at = when(msg.time.created, row_ms);
        acc.saw(at);
        match msg.role.as_deref() {
            Some("user") => {
                acc.turns = acc.turns.saturating_add(1);
                if acc.user_ids.len() < PROMPT_CANDIDATES && !id.is_empty() {
                    acc.user_ids.push(id);
                }
            }
            Some("assistant") => {
                if let Some(tokens) = &msg.tokens {
                    acc.answer(at, msg.model_id.as_deref(), tokens);
                }
            }
            _ => {}
        }
    }
    if parts {
        let mut sizes = conn.prepare(
            "SELECT session_id, SUM(LENGTH(CAST(data AS BLOB))) FROM part GROUP BY session_id",
        )?;
        let mut rows = sizes.query([])?;
        while let Some(row) = rows.next()? {
            let (Some(session), Some(n)) = (
                row.get::<_, Option<String>>(0)?,
                row.get::<_, Option<i64>>(1)?,
            ) else {
                continue;
            };
            if let Some(acc) = out.get_mut(&session) {
                acc.bytes = acc.bytes.saturating_add(u64::try_from(n).unwrap_or(0));
            }
        }
        let mut texts = conn.prepare("SELECT data FROM part WHERE message_id = ?1 ORDER BY id")?;
        for acc in out.values_mut() {
            for id in std::mem::take(&mut acc.user_ids) {
                let mut rows = texts.query([&id])?;
                while let Some(row) = rows.next()? {
                    let part = data(row, 0).and_then(|b| serde_json::from_slice::<V1Part>(b).ok());
                    if let Some(text) = part.as_ref().and_then(V1Part::typed_text) {
                        acc.prompt(text);
                    }
                }
                if acc.first_prompt.is_some() {
                    break;
                }
            }
        }
    }
    Ok(out)
}

/// The entries of session `id`: from v2 when the session is there, else from v1.
fn read_entries(conn: &Connection, id: &str) -> rusqlite::Result<Vec<Entry>> {
    let tables = table_names(conn)?;
    if tables.contains("session_v2") && tables.contains("session_message") {
        let in_v2: bool = conn
            .prepare("SELECT EXISTS(SELECT 1 FROM session_v2 WHERE id = ?1)")?
            .query_row([id], |row| row.get(0))?;
        if in_v2 {
            return v2_entries(conn, id);
        }
    }
    if tables.contains("message") && tables.contains("part") {
        return v1_entries(conn, id);
    }
    Ok(Vec::new())
}

fn v2_entries(conn: &Connection, id: &str) -> rusqlite::Result<Vec<Entry>> {
    let mut stmt = conn.prepare(
        "SELECT type, time_created, data FROM session_message \
         WHERE session_id = ?1 ORDER BY seq",
    )?;
    let mut rows = stmt.query([id])?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        let kind = row.get::<_, Option<String>>(0)?.unwrap_or_default();
        if kind != "user" && kind != "assistant" {
            continue;
        }
        let row_ms = row
            .get::<_, Option<i64>>(1)?
            .and_then(|v| u64::try_from(v).ok());
        let Some(msg) = data(row, 2).and_then(|b| serde_json::from_slice::<V2Full>(b).ok()) else {
            continue;
        };
        let at = Some(when(msg.time.created, row_ms))
            .filter(|ms| *ms > 0)
            .map(ms_rfc3339);
        if kind == "user" {
            if let Some(text) = msg.text.as_deref().and_then(clean_prompt) {
                out.push(Entry::Message {
                    speaker: Speaker::User,
                    text,
                    at,
                });
            }
            continue;
        }
        for block in msg.content {
            match block.kind.as_deref() {
                Some("text") => push_reply(&mut out, block.text.as_deref(), at.as_ref()),
                Some("tool") => out.push(Entry::Tool {
                    name: block.name.unwrap_or_default(),
                    detail: block
                        .state
                        .and_then(|s| s.input)
                        .as_ref()
                        .and_then(tool_detail),
                    at: at.clone(),
                }),
                _ => {}
            }
        }
    }
    Ok(out)
}

fn v1_entries(conn: &Connection, id: &str) -> rusqlite::Result<Vec<Entry>> {
    let mut parts: HashMap<String, Vec<V1Part>> = HashMap::new();
    let mut stmt = conn.prepare(
        "SELECT message_id, data FROM part WHERE session_id = ?1 ORDER BY message_id, id",
    )?;
    let mut rows = stmt.query([id])?;
    while let Some(row) = rows.next()? {
        let Some(message) = row.get::<_, Option<String>>(0)? else {
            continue;
        };
        if let Some(part) = data(row, 1).and_then(|b| serde_json::from_slice::<V1Part>(b).ok()) {
            parts.entry(message).or_default().push(part);
        }
    }
    let mut stmt = conn.prepare(
        "SELECT id, time_created, data FROM message WHERE session_id = ?1 \
         ORDER BY time_created, id",
    )?;
    let mut rows = stmt.query([id])?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        let message = row.get::<_, Option<String>>(0)?.unwrap_or_default();
        let row_ms = row
            .get::<_, Option<i64>>(1)?
            .and_then(|v| u64::try_from(v).ok());
        let Some(msg) = data(row, 2).and_then(|b| serde_json::from_slice::<V1Message>(b).ok())
        else {
            continue;
        };
        let at = Some(when(msg.time.created, row_ms))
            .filter(|ms| *ms > 0)
            .map(ms_rfc3339);
        let user = msg.role.as_deref() == Some("user");
        for part in parts.remove(&message).unwrap_or_default() {
            if let Some(text) = part.typed_text() {
                if user {
                    if let Some(text) = clean_prompt(text) {
                        out.push(Entry::Message {
                            speaker: Speaker::User,
                            text,
                            at: at.clone(),
                        });
                    }
                } else {
                    push_reply(&mut out, Some(text), at.as_ref());
                }
            } else if part.kind.as_deref() == Some("tool") && !user {
                out.push(Entry::Tool {
                    name: part.tool.unwrap_or_default(),
                    detail: part
                        .state
                        .and_then(|s| s.input)
                        .as_ref()
                        .and_then(tool_detail),
                    at: at.clone(),
                });
            }
        }
    }
    Ok(out)
}

fn push_reply(out: &mut Vec<Entry>, text: Option<&str>, at: Option<&String>) {
    let Some(text) = text.map(str::trim).filter(|t| !t.is_empty()) else {
        return;
    };
    out.push(Entry::Message {
        speaker: Speaker::Assistant,
        text: text.to_owned(),
        at: at.cloned(),
    });
}

/* --- rows for the credential scan --------------------------------------------------- */

/// One stored piece of a session, as the credential scan sees it.
pub(crate) struct ScanRow<'a> {
    /// The top-level session it belongs to (children resolve to their root).
    pub root: &'a str,
    /// 1-based position of its message in its own session (0 for a v1 part whose
    /// message is missing).
    pub message: u32,
    /// What kind of text it is.
    pub place: Where,
    /// The JSON text, one line (JSON escapes newlines).
    pub text: &'a [u8],
}

/// Visit every message of every session in `db` for the credential scan: v2
/// `session_message` rows (an answer split into its content blocks), and for sessions
/// only in v1, `message` and `part` rows. Only the session and message tables are
/// read; credential tables never are. `visit` returns `false` to stop.
///
/// # Errors
///
/// [`Error::Database`] when the database cannot be opened or queried.
pub(crate) fn for_each_scan_row(db: &Path, visit: impl FnMut(ScanRow<'_>) -> bool) -> Result<()> {
    let conn = open(db)?;
    scan_rows(&conn, visit).map_err(|e| db_error(db, &e))
}

fn scan_rows(
    conn: &Connection,
    mut visit: impl FnMut(ScanRow<'_>) -> bool,
) -> rusqlite::Result<()> {
    let tables = table_names(conn)?;
    let has_v2 = tables.contains("session_v2") && tables.contains("session_message");
    let has_v1 = tables.contains("session") && tables.contains("message");
    let mut parents: HashMap<String, Option<String>> = HashMap::new();
    let mut in_v2: HashSet<String> = HashSet::new();
    for (schema, present) in [(Schema::V2, has_v2), (Schema::V1, has_v1)] {
        if !present {
            continue;
        }
        for h in headers(conn, schema)? {
            if schema == Schema::V2 {
                in_v2.insert(h.id.clone());
            }
            parents.entry(h.id).or_insert(h.parent);
        }
    }
    let roots = roots_of(&parents);
    let mut positions = Positions::default();
    if has_v2 && !scan_v2(conn, &roots, &mut positions, &mut visit)? {
        return Ok(());
    }
    if has_v1 {
        let parts = tables.contains("part");
        scan_v1(conn, &roots, &in_v2, parts, &mut positions, &mut visit)?;
    }
    Ok(())
}

/// 1-based message positions, counted per session.
#[derive(Default)]
struct Positions(HashMap<String, u32>);

impl Positions {
    fn next(&mut self, session: &str) -> u32 {
        let n = self.0.entry(session.to_owned()).or_insert(0);
        *n = n.saturating_add(1);
        *n
    }
}

/// The v2 `session_message` rows; `false` when `visit` asked to stop.
fn scan_v2(
    conn: &Connection,
    roots: &HashMap<String, String>,
    positions: &mut Positions,
    visit: &mut impl FnMut(ScanRow<'_>) -> bool,
) -> rusqlite::Result<bool> {
    let mut stmt = conn
        .prepare("SELECT session_id, type, data FROM session_message ORDER BY session_id, seq")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let Some(session) = row.get::<_, Option<String>>(0)? else {
            continue;
        };
        let kind = row.get::<_, Option<String>>(1)?.unwrap_or_default();
        let (Some(root), Some(text)) = (roots.get(&session), data(row, 2)) else {
            continue;
        };
        let message = positions.next(&session);
        for (place, piece) in v2_pieces(&kind, text) {
            let go = visit(ScanRow {
                root,
                message,
                place,
                text: &piece,
            });
            if !go {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// The v1 `message` rows, then (when the table exists) the `part` rows, numbered by
/// their message, for sessions not in `in_v2`. Message rows come first because they
/// hold errors and metadata of their own. Roles are read here, not with
/// `json_extract`, which fails the whole query on one malformed row.
fn scan_v1(
    conn: &Connection,
    roots: &HashMap<String, String>,
    in_v2: &HashSet<String>,
    parts: bool,
    positions: &mut Positions,
    visit: &mut impl FnMut(ScanRow<'_>) -> bool,
) -> rusqlite::Result<()> {
    let mut numbered: HashMap<String, (u32, Option<String>)> = HashMap::new();
    let mut stmt = conn.prepare(
        "SELECT session_id, id, data FROM message ORDER BY session_id, time_created, id",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let Some(session) = row.get::<_, Option<String>>(0)? else {
            continue;
        };
        if in_v2.contains(&session) {
            continue; // OpenCode 2 copied it; read once, from v2
        }
        let (Some(root), Some(text)) = (roots.get(&session), data(row, 2)) else {
            continue;
        };
        let message = positions.next(&session);
        if let Some(id) = row.get::<_, Option<String>>(1)? {
            let role = serde_json::from_slice::<V1Message>(text)
                .ok()
                .and_then(|m| m.role);
            numbered.insert(id, (message, role));
        }
        if !visit(ScanRow {
            root,
            message,
            place: Where::Other,
            text,
        }) {
            return Ok(());
        }
    }
    if !parts {
        return Ok(());
    }
    let mut stmt = conn.prepare(
        "SELECT session_id, message_id, data FROM part ORDER BY session_id, message_id, id",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let Some(session) = row.get::<_, Option<String>>(0)? else {
            continue;
        };
        if in_v2.contains(&session) {
            continue;
        }
        let message_id = row.get::<_, Option<String>>(1)?.unwrap_or_default();
        let (Some(root), Some(text)) = (roots.get(&session), data(row, 2)) else {
            continue;
        };
        let (message, role) = numbered
            .get(&message_id)
            .map_or((0, None), |(n, r)| (*n, r.as_deref()));
        if !visit(ScanRow {
            root,
            message,
            place: v1_place(text, role),
            text,
        }) {
            return Ok(());
        }
    }
    Ok(())
}

/// Each session's top-most ancestor (itself when it has none); a cycle or a missing
/// parent stops the walk where it is.
fn roots_of(parents: &HashMap<String, Option<String>>) -> HashMap<String, String> {
    const MAX_HOPS: usize = 32;
    parents
        .keys()
        .map(|id| {
            let mut root = id;
            for _ in 0..MAX_HOPS {
                match parents.get(root).and_then(Option::as_ref) {
                    Some(p) if parents.contains_key(p) && p != id => root = p,
                    _ => break,
                }
            }
            (id.clone(), root.clone())
        })
        .collect()
}

/// A v2 row as scan pieces: a prompt whole, an answer one piece per content block
/// (tool blocks as tool output, text and reasoning as the reply), anything else whole.
fn v2_pieces(kind: &str, data: &[u8]) -> Vec<(Where, Vec<u8>)> {
    match kind {
        "user" => vec![(Where::Prompt, data.to_vec())],
        "assistant" => {
            let Ok(Value::Object(mut map)) = serde_json::from_slice::<Value>(data) else {
                return vec![(Where::Reply, data.to_vec())];
            };
            let content = match map.remove("content") {
                Some(Value::Array(blocks)) => blocks,
                Some(other) => vec![other],
                None => Vec::new(),
            };
            let mut out = vec![(Where::Other, json_bytes(&Value::Object(map)))];
            for block in content {
                let place = if block.get("type").and_then(Value::as_str) == Some("tool") {
                    Where::ToolOutput
                } else {
                    Where::Reply
                };
                out.push((place, json_bytes(&block)));
            }
            out
        }
        _ => vec![(Where::Other, data.to_vec())],
    }
}

fn json_bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap_or_default()
}

/// A v1 part: tool calls and their output as tool output, text as the prompt or the
/// reply by its message's role, anything else (steps, patches) as other.
fn v1_place(data: &[u8], role: Option<&str>) -> Where {
    #[derive(Deserialize)]
    struct Kind {
        #[serde(rename = "type")]
        kind: Option<String>,
    }
    let kind = serde_json::from_slice::<Kind>(data)
        .ok()
        .and_then(|k| k.kind);
    match (kind.as_deref(), role) {
        (Some("tool"), _) => Where::ToolOutput,
        (Some("text"), Some("user")) => Where::Prompt,
        (Some("text" | "reasoning"), _) => Where::Reply,
        _ => Where::Other,
    }
}

/* --- `data` shapes ------------------------------------------------------------------ */

/// A count that may be written as an integer or a float; anything negative or not
/// finite is 0.
fn lenient<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<u64, D::Error> {
    let n = Option::<serde_json::Number>::deserialize(d)?;
    Ok(n.and_then(|n| {
        n.as_u64().or_else(|| {
            n.as_f64()
                .filter(|f| f.is_finite() && *f >= 0.0)
                .map(f64_to_u64)
        })
    })
    .unwrap_or(0))
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // finite and ≥ 0; `as` saturates
fn f64_to_u64(f: f64) -> u64 {
    f as u64
}

#[derive(Deserialize, Default)]
struct Time {
    #[serde(default, deserialize_with = "lenient")]
    created: u64,
}

#[derive(Deserialize, Default)]
struct Tokens {
    #[serde(default, deserialize_with = "lenient")]
    input: u64,
    #[serde(default, deserialize_with = "lenient")]
    output: u64,
    #[serde(default, deserialize_with = "lenient")]
    reasoning: u64,
    #[serde(default)]
    cache: CacheTokens,
}

#[derive(Deserialize, Default)]
struct CacheTokens {
    #[serde(default, deserialize_with = "lenient")]
    read: u64,
    #[serde(default, deserialize_with = "lenient")]
    write: u64,
}

impl Tokens {
    fn totals(&self) -> TokenTotals {
        TokenTotals {
            input: self.input,
            cache_read: self.cache.read,
            cache_write: self.cache.write,
            output: self.output.saturating_add(self.reasoning),
            reasoning: self.reasoning,
        }
    }
}

/// v1 `message.data`.
#[derive(Deserialize)]
struct V1Message {
    role: Option<String>,
    #[serde(default)]
    time: Time,
    #[serde(rename = "modelID")]
    model_id: Option<String>,
    tokens: Option<Tokens>,
}

/// v1 `part.data`. Tool output is not read.
#[derive(Deserialize)]
struct V1Part {
    #[serde(rename = "type")]
    kind: Option<String>,
    text: Option<String>,
    #[serde(default)]
    synthetic: bool,
    #[serde(default)]
    ignored: bool,
    tool: Option<String>,
    state: Option<ToolState>,
}

impl V1Part {
    /// The text of a `text` part the person or the agent wrote (not injected).
    fn typed_text(&self) -> Option<&str> {
        (self.kind.as_deref() == Some("text") && !self.synthetic && !self.ignored)
            .then_some(self.text.as_deref())
            .flatten()
    }
}

/// A tool call's state; only its input is read.
#[derive(Deserialize)]
struct ToolState {
    input: Option<Value>,
}

/// v2 `session_message.data` for the scan; `content` is skipped unread.
#[derive(Deserialize)]
struct V2Summary {
    #[serde(default)]
    time: Time,
    text: Option<String>,
    model: Option<ModelRef>,
    tokens: Option<Tokens>,
}

/// v2 `session_message.data` for the transcript.
#[derive(Deserialize)]
struct V2Full {
    #[serde(default)]
    time: Time,
    text: Option<String>,
    #[serde(default)]
    content: Vec<V2Block>,
}

#[derive(Deserialize)]
struct V2Block {
    #[serde(rename = "type")]
    kind: Option<String>,
    text: Option<String>,
    name: Option<String>,
    state: Option<ToolState>,
}

/// `model` is `{id, providerID, …}` in v2; a bare name is accepted too.
#[derive(Deserialize)]
#[serde(untagged)]
enum ModelRef {
    Object { id: Option<String> },
    Name(String),
}

impl ModelRef {
    fn id(&self) -> Option<&str> {
        match self {
            Self::Object { id } => id.as_deref(),
            Self::Name(name) => Some(name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript;

    /// A throwaway data directory with a hand-written `opencode.db`.
    struct Fixture {
        dir: PathBuf,
    }

    impl Fixture {
        fn new(name: &str, sql: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "ym-opencode-{name}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            let conn = Connection::open(dir.join(DB_FILE)).unwrap();
            conn.execute_batch(sql).unwrap();
            Self { dir }
        }

        fn scan(&self) -> Scan {
            OpenCode::at(&self.dir).sessions().unwrap()
        }

        fn db(&self) -> PathBuf {
            self.dir.join(DB_FILE)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    const V1_SCHEMA: &str = "
        CREATE TABLE session (id TEXT PRIMARY KEY, project_id TEXT NOT NULL, parent_id TEXT,
            slug TEXT NOT NULL, directory TEXT NOT NULL, title TEXT NOT NULL,
            version TEXT NOT NULL, time_created INTEGER NOT NULL,
            time_updated INTEGER NOT NULL, time_archived INTEGER);
        CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT NOT NULL,
            time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL);
        CREATE TABLE part (id TEXT PRIMARY KEY, message_id TEXT NOT NULL,
            session_id TEXT NOT NULL, time_created INTEGER NOT NULL,
            time_updated INTEGER NOT NULL, data TEXT NOT NULL);
        CREATE TABLE credential (id TEXT PRIMARY KEY, data TEXT);
        INSERT INTO credential VALUES ('c', '{\"key\":\"fake-value\"}');
    ";

    const V2_SCHEMA: &str = "
        CREATE TABLE session_v2 (id TEXT PRIMARY KEY, project_id TEXT NOT NULL,
            parent_id TEXT, slug TEXT NOT NULL, directory TEXT NOT NULL, title TEXT,
            version TEXT NOT NULL, time_created INTEGER NOT NULL,
            time_updated INTEGER NOT NULL, time_archived INTEGER, time_idle INTEGER);
        CREATE TABLE session_message (id TEXT PRIMARY KEY, session_id TEXT NOT NULL,
            type TEXT NOT NULL, seq INTEGER NOT NULL, time_created INTEGER NOT NULL,
            time_updated INTEGER NOT NULL, data TEXT NOT NULL);
    ";

    // 2026-10-20T10:00:00Z and later.
    const T0: i64 = 1_792_490_400_000;

    fn v1_session() -> String {
        format!(
            "{V1_SCHEMA}
            INSERT INTO session VALUES ('ses_a', 'p', NULL, 'a', '/w/app', 'Fix the login bug',
                '1.4.6', {T0}, {t9}, NULL);
            INSERT INTO session VALUES ('ses_child', 'p', 'ses_a', 'c', '/w/app',
                'Child session - 2026-10-20', '1.4.6', {t2}, {t3}, NULL);
            INSERT INTO session VALUES ('ses_new', 'p', NULL, 'n', '/w/other',
                'New session - 2026-10-20T10:00:00.000Z', '1.4.6', {T0}, {T0}, {T0});
            INSERT INTO message VALUES ('msg_1', 'ses_a', {T0}, {T0},
                '{{\"role\":\"user\",\"time\":{{\"created\":{T0}}},\"agent\":\"build\"}}');
            INSERT INTO part VALUES ('prt_1', 'msg_1', 'ses_a', {T0}, {T0},
                '{{\"type\":\"text\",\"text\":\"<file>injected</file>\",\"synthetic\":true}}');
            INSERT INTO part VALUES ('prt_2', 'msg_1', 'ses_a', {T0}, {T0},
                '{{\"type\":\"text\",\"text\":\"Why does   login fail?\"}}');
            INSERT INTO message VALUES ('msg_2', 'ses_a', {t1}, {t1},
                '{{\"role\":\"assistant\",\"time\":{{\"created\":{t1}}},\"modelID\":\"deepseek-chat\",
                  \"providerID\":\"deepseek\",\"tokens\":{{\"input\":94,\"output\":142,
                  \"reasoning\":20,\"cache\":{{\"read\":13952,\"write\":0}},\"total\":14208}}}}');
            INSERT INTO part VALUES ('prt_3', 'msg_2', 'ses_a', {t1}, {t1},
                '{{\"type\":\"reasoning\",\"text\":\"thinking\"}}');
            INSERT INTO part VALUES ('prt_4', 'msg_2', 'ses_a', {t1}, {t1},
                '{{\"type\":\"tool\",\"tool\":\"edit\",\"callID\":\"x\",
                  \"state\":{{\"status\":\"completed\",\"input\":{{\"filePath\":\"/w/app/login.ts\"}},
                  \"output\":\"big output\"}}}}');
            INSERT INTO part VALUES ('prt_5', 'msg_2', 'ses_a', {t1}, {t1},
                '{{\"type\":\"text\",\"text\":\"Fixed the redirect.\"}}');
            INSERT INTO message VALUES ('msg_3', 'ses_child', {t2}, {t2},
                '{{\"role\":\"assistant\",\"time\":{{\"created\":{t2}}},\"modelID\":\"deepseek-reasoner\",
                  \"tokens\":{{\"input\":10,\"output\":5.0,\"reasoning\":0,\"cache\":{{\"read\":0,\"write\":7}}}}}}');
            INSERT INTO message VALUES ('msg_bad', 'ses_a', {t1}, {t1}, 'not json');
            ",
            t1 = T0 + 60_000,
            t2 = T0 + 120_000,
            t3 = T0 + 180_000,
            t9 = T0 + 600_000,
        )
    }

    #[test]
    fn reads_v1_sessions_tokens_and_children() {
        let fx = Fixture::new("v1", &v1_session());
        let scan = fx.scan();
        assert_eq!(scan.sessions.len(), 2, "child folded into its parent");
        let a = scan.sessions.iter().find(|s| s.id == "ses_a").unwrap();
        assert_eq!(a.agent, Agent::OpenCode);
        assert!(a.paths.is_empty(), "{:?}", a.paths);
        assert_eq!(a.store.as_deref(), Some(fx.db().as_path()));
        assert_eq!(a.title.as_deref(), Some("Fix the login bug"));
        assert_eq!(a.first_prompt.as_deref(), Some("Why does login fail?"));
        assert_eq!(a.cwd.as_deref(), Some(Path::new("/w/app")));
        assert_eq!(a.agent_version.as_deref(), Some("1.4.6"));
        assert_eq!(a.turns, 1);
        assert_eq!(a.subagents, 1);
        assert_eq!(a.skipped_lines, 1);
        assert_eq!(a.models, vec!["deepseek-chat", "deepseek-reasoner"]);
        // Reasoning is outside OpenCode's `output`; ours includes it.
        assert_eq!(a.tokens.output, 142 + 20 + 5);
        assert_eq!(a.tokens.reasoning, 20);
        assert_eq!(a.tokens.input, 94 + 10);
        assert_eq!(a.tokens.cache_read, 13_952);
        assert_eq!(a.tokens.cache_write, 7);
        let slots = a.usage.iter().fold(TokenTotals::default(), |mut t, s| {
            t.add(&s.tokens);
            t
        });
        assert_eq!(slots, a.tokens);
        assert!(a.bytes > 0);
        assert_eq!(a.started_at.as_deref(), Some("2026-10-20T10:00:00.000Z"));
        assert_eq!(a.modified_ms, Some(u64::try_from(T0 + 600_000).unwrap()));

        let placeholder = scan.sessions.iter().find(|s| s.id == "ses_new").unwrap();
        assert_eq!(placeholder.title, None);
        assert!(placeholder.archived);
        assert_eq!(placeholder.turns, 0);
    }

    #[test]
    fn v1_transcript_has_prompts_replies_and_tools() {
        let fx = Fixture::new("v1t", &v1_session());
        let scan = fx.scan();
        let a = scan.sessions.iter().find(|s| s.id == "ses_a").unwrap();
        let entries = transcript::read(a).unwrap();
        assert_eq!(entries.len(), 3, "{entries:?}");
        assert!(matches!(
            &entries[0],
            Entry::Message { speaker: Speaker::User, text, at: Some(at) }
                if text == "Why does   login fail?" && at == "2026-10-20T10:00:00.000Z"
        ));
        assert!(matches!(
            &entries[1],
            Entry::Tool { name, detail: Some(d), .. } if name == "edit" && d == "/w/app/login.ts"
        ));
        assert_eq!(entries[2].text(), Some("Fixed the redirect."));
    }

    fn v2_session() -> String {
        format!(
            "{V1_SCHEMA}{V2_SCHEMA}
            INSERT INTO session VALUES ('ses_old', 'p', NULL, 'o', '/w/app', 'Old title',
                '1.4.6', {T0}, {T0}, NULL);
            INSERT INTO message VALUES ('msg_o', 'ses_old', {T0}, {T0},
                '{{\"role\":\"user\",\"time\":{{\"created\":{T0}}}}}');
            INSERT INTO session_v2 VALUES ('ses_old', 'p', NULL, 'o', '/w/app', 'Old title',
                '1.4.6', {T0}, {t5}, NULL, NULL);
            INSERT INTO session_v2 VALUES ('ses_v2', 'p', NULL, 'v', '/w/api', NULL,
                '2.0.32', {t1}, {t5}, NULL, {t5});
            INSERT INTO session_message VALUES ('m1', 'ses_v2', 'system', 0, {t1}, {t1},
                '{{\"text\":\"You are OpenCode\",\"time\":{{\"created\":{t1}}}}}');
            INSERT INTO session_message VALUES ('m2', 'ses_v2', 'user', 1, {t1}, {t1},
                '{{\"text\":\"Add a health check\",\"time\":{{\"created\":{t1}}}}}');
            INSERT INTO session_message VALUES ('m3', 'ses_v2', 'assistant', 2, {t2}, {t2},
                '{{\"model\":{{\"id\":\"gpt-5\",\"providerID\":\"openai\"}},
                  \"time\":{{\"created\":{t2},\"completed\":{t2}}},
                  \"tokens\":{{\"input\":100,\"output\":50,\"reasoning\":25,\"cache\":{{\"read\":1000,\"write\":3}}}},
                  \"content\":[{{\"type\":\"reasoning\",\"text\":\"hmm\"}},
                    {{\"type\":\"tool\",\"id\":\"t1\",\"name\":\"bash\",
                      \"state\":{{\"status\":\"completed\",\"input\":{{\"command\":\"cargo test\"}},\"output\":\"ok\"}}}},
                    {{\"type\":\"text\",\"text\":\"Added /health.\"}}]}}');
            INSERT INTO session_message VALUES ('m4', 'ses_v2', 'idle', 3, {t5}, {t5},
                '{{\"time\":{{\"created\":{t5}}},\"outcome\":\"done\"}}');
            INSERT INTO session_message VALUES ('m5', 'ses_old', 'user', 0, {T0}, {T0},
                '{{\"text\":\"Old prompt\",\"time\":{{\"created\":{T0}}}}}');
            ",
            t1 = T0 + 60_000,
            t2 = T0 + 120_000,
            t5 = T0 + 300_000,
        )
    }

    #[test]
    fn v2_wins_over_v1_and_reads_content_blocks() {
        let fx = Fixture::new("v2", &v2_session());
        let scan = fx.scan();
        assert_eq!(scan.sessions.len(), 2, "ses_old is read once, from v2");
        let old = scan.sessions.iter().find(|s| s.id == "ses_old").unwrap();
        assert_eq!(old.first_prompt.as_deref(), Some("Old prompt"));
        let s = scan.sessions.iter().find(|s| s.id == "ses_v2").unwrap();
        assert_eq!(s.title, None);
        assert_eq!(s.first_prompt.as_deref(), Some("Add a health check"));
        assert_eq!(s.turns, 1);
        assert_eq!(s.models, vec!["gpt-5"]);
        assert_eq!(s.tokens.output, 75);
        assert_eq!(s.tokens.reasoning, 25);
        assert_eq!(s.tokens.cache_read, 1000);
        assert_eq!(s.usage.len(), 1);
        assert_eq!(s.agent_version.as_deref(), Some("2.0.32"));

        let entries = transcript::read(s).unwrap();
        assert_eq!(entries.len(), 3, "{entries:?}");
        assert_eq!(entries[0].text(), Some("Add a health check"));
        assert!(matches!(
            &entries[1],
            Entry::Tool { name, detail: Some(d), .. } if name == "bash" && d == "cargo test"
        ));
        assert_eq!(entries[2].text(), Some("Added /health."));
    }

    /// (root, message, place, text) of every scan row.
    fn scan_rows_of(db: &Path) -> Vec<(String, u32, Where, String)> {
        let mut out = Vec::new();
        for_each_scan_row(db, |row| {
            out.push((
                row.root.to_owned(),
                row.message,
                row.place,
                String::from_utf8_lossy(row.text).into_owned(),
            ));
            true
        })
        .unwrap();
        out
    }

    #[test]
    fn scan_rows_v1_children_resolve_to_their_root() {
        let fx = Fixture::new("scan1", &v1_session());
        let rows = scan_rows_of(&fx.db());
        assert!(rows
            .iter()
            .all(|(root, ..)| root == "ses_a" || root == "ses_new"));
        assert!(
            rows.iter().all(|(.., text)| !text.contains("fake-value")),
            "credential table read"
        );
        let place_of = |needle: &str| {
            rows.iter()
                .find(|(.., t)| t.contains(needle))
                .map(|(_, m, p, _)| (*m, *p))
                .unwrap()
        };
        assert_eq!(place_of("Why does"), (1, Where::Prompt));
        assert_eq!(place_of("big output"), (2, Where::ToolOutput));
        assert_eq!(place_of("thinking"), (2, Where::Reply));
        assert_eq!(place_of("Fixed the redirect"), (2, Where::Reply));
        assert_eq!(place_of("deepseek-chat"), (2, Where::Other));
        // The child's own message is its first, counted in its own session.
        assert_eq!(place_of("deepseek-reasoner"), (1, Where::Other));
        let child = rows
            .iter()
            .find(|(.., t)| t.contains("deepseek-reasoner"))
            .unwrap();
        assert_eq!(child.0, "ses_a");
    }

    #[test]
    fn scan_rows_v2_split_answers_and_skip_copied_v1() {
        let fx = Fixture::new("scan2", &v2_session());
        let rows = scan_rows_of(&fx.db());
        assert!(
            !rows.iter().any(|(.., t)| t.contains("\"role\":\"user\"")),
            "v1 copy read"
        );
        let ses: Vec<(u32, Where)> = rows
            .iter()
            .filter(|(r, ..)| r == "ses_v2")
            .map(|(_, m, p, _)| (*m, *p))
            .collect();
        assert_eq!(
            ses,
            vec![
                (1, Where::Other),
                (2, Where::Prompt),
                (3, Where::Other),
                (3, Where::Reply),
                (3, Where::ToolOutput),
                (3, Where::Reply),
                (4, Where::Other),
            ]
        );
        let tool = rows
            .iter()
            .find(|(_, _, p, _)| *p == Where::ToolOutput)
            .unwrap();
        assert!(tool.3.contains("cargo test") && !tool.3.contains("Added /health"));
        let old: Vec<&String> = rows
            .iter()
            .filter(|(r, ..)| r == "ses_old")
            .map(|r| &r.3)
            .collect();
        assert_eq!(old.len(), 1);
        assert!(old[0].contains("Old prompt"));
    }

    #[test]
    fn roots_stop_at_cycles_and_missing_parents() {
        let parents: HashMap<String, Option<String>> = [
            ("a", None),
            ("b", Some("a")),
            ("c", Some("b")),
            ("x", Some("y")),
            ("y", Some("x")),
            ("orphan", Some("gone")),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.map(str::to_owned)))
        .collect();
        let roots = roots_of(&parents);
        assert_eq!(roots["c"], "a");
        assert_eq!(roots["b"], "a");
        assert_eq!(roots["orphan"], "orphan");
        assert!(roots["x"] == "x" || roots["x"] == "y");
    }

    #[test]
    fn missing_database_is_an_empty_scan() {
        let dir = std::env::temp_dir().join(format!("ym-opencode-none-{}", std::process::id()));
        let got = OpenCode::at(&dir).sessions().unwrap().sessions;
        assert!(got.is_empty(), "{got:?}");
    }

    #[test]
    fn opening_never_writes_rows() {
        let fx = Fixture::new("ro", &v1_session());
        let conn = open(&fx.db()).unwrap();
        assert!(conn.execute("DELETE FROM session", []).is_err());
    }
}
