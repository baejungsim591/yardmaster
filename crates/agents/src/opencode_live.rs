//! Which OpenCode session a running `opencode` process is in, and what it is doing,
//! read from `opencode.db` (read-only, through [`crate::opencode::open`]).
//!
//! The session is the newest top-level, non-archived one in the process's working
//! directory that was touched no more than a minute before the process started. The
//! state comes from the newest rows of that one session only:
//!
//! - **OpenCode 2** (`session_v2`, `session_message`): the newest `idle` row means the
//!   turn ended; a newer `user` or `assistant` row means one is running. `system`,
//!   `synthetic`, and `model-switched` rows are looked past.
//! - **OpenCode 1** (`session`, `message`): the newest message decides: a user message
//!   or an assistant message without `time.completed` is a turn in progress; a completed
//!   assistant message is idle.
//!
//! OpenCode keeps pending permission prompts in memory, not in the database, so
//! [`LiveStatus::Waiting`] cannot be read here and is never returned. Any database
//! problem yields `None`: the live scan never fails because of OpenCode's files.

use std::collections::HashSet;
use std::path::Path;

use rusqlite::Connection;
use serde_json::Value;

use crate::live::LiveStatus;
use crate::opencode::{col, col_ms, is_real_title, open, table_names};

/// A session updated up to this long before its process started is still plausible
/// (clock skew), in milliseconds; same slack as [`crate::live`] uses for Claude Code.
const START_SLACK_MS: u64 = 60_000;

/// Session rows looked at per schema, newest first (children and archived ones are
/// skipped after reading).
const SESSION_CANDIDATES: u32 = 50;

/// Newest rows read to decide the state.
const STATUS_ROWS: u32 = 20;

/// The OpenCode session a live process is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpenCodeLive {
    /// Vendor session id.
    pub id: String,
    /// Title, when OpenCode has generated one (not a placeholder).
    pub title: Option<String>,
    /// Current state; never [`LiveStatus::Waiting`].
    pub status: LiveStatus,
    /// When the state last changed, milliseconds since the Unix epoch.
    pub since_ms: Option<u64>,
}

/// Which table family a session came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Schema {
    V1,
    V2,
}

struct Candidate {
    id: String,
    title: Option<String>,
    updated_ms: u64,
    schema: Schema,
}

/// The top-level, non-archived session in `cwd` with the newest `time_updated`,
/// ignoring any last updated more than a minute before the process started
/// (`started_ms`), with its state. `None` when there is none or on any SQLite error.
pub(crate) fn newest_in(db: &Path, cwd: &Path, started_ms: Option<u64>) -> Option<OpenCodeLive> {
    let conn = open(db).ok()?;
    let tables = table_names(&conn).ok()?;
    let dir = cwd.to_str()?;
    let floor = started_ms.map(|s| s.saturating_sub(START_SLACK_MS));

    let v2 = tables
        .contains("session_v2")
        .then(|| candidates(&conn, Schema::V2, dir, floor, &HashSet::new()))
        .transpose()
        .ok()?
        .unwrap_or_default();
    let v2_ids: HashSet<String> = if tables.contains("session_v2") {
        all_ids(&conn, "session_v2").ok()?
    } else {
        HashSet::new()
    };
    let v1 = tables
        .contains("session")
        .then(|| candidates(&conn, Schema::V1, dir, floor, &v2_ids))
        .transpose()
        .ok()?
        .unwrap_or_default();

    let best = v2
        .into_iter()
        .chain(v1)
        .max_by_key(|c| (c.updated_ms, c.schema == Schema::V2))?;
    let (status, since_ms) = match best.schema {
        Schema::V2 => v2_rows(&conn, &best.id).map(|r| v2_status(&r)),
        Schema::V1 => v1_latest(&conn, &best.id).map(|m| v1_status(&m)),
    }
    .unwrap_or((LiveStatus::Unknown, None));
    Some(OpenCodeLive {
        id: best.id,
        title: best.title,
        status,
        since_ms,
    })
}

fn all_ids(conn: &Connection, table: &str) -> rusqlite::Result<HashSet<String>> {
    // `table` is one of two constants, never input.
    let mut stmt = conn.prepare(&format!("SELECT id FROM {table}"))?;
    let ids = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .filter_map(std::result::Result::ok)
        .collect();
    Ok(ids)
}

/// Plausible sessions of `schema` in `dir`, skipping children, archived ones, ids in
/// `skip`, and those not updated since `floor`.
fn candidates(
    conn: &Connection,
    schema: Schema,
    dir: &str,
    floor: Option<u64>,
    skip: &HashSet<String>,
) -> rusqlite::Result<Vec<Candidate>> {
    let table = match schema {
        Schema::V1 => "session",
        Schema::V2 => "session_v2",
    };
    let mut stmt = conn.prepare(&format!(
        "SELECT * FROM {table} WHERE directory = ?1 ORDER BY time_updated DESC LIMIT {SESSION_CANDIDATES}"
    ))?;
    let mut rows = stmt.query([dir])?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        let Some(id) = col::<String>(row, "id").filter(|id| !id.is_empty()) else {
            continue;
        };
        let child = col::<String>(row, "parent_id").is_some_and(|p| !p.is_empty());
        let archived = col_ms(row, "time_archived").is_some();
        let Some(updated_ms) = col_ms(row, "time_updated") else {
            continue;
        };
        if child || archived || skip.contains(&id) || floor.is_some_and(|f| updated_ms < f) {
            continue;
        }
        out.push(Candidate {
            title: col::<String>(row, "title").filter(|t| is_real_title(t)),
            id,
            updated_ms,
            schema,
        });
    }
    Ok(out)
}

/// `(type, time_created)` of the newest v2 messages of a session, newest first.
fn v2_rows(conn: &Connection, id: &str) -> Option<Vec<(String, Option<u64>)>> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT * FROM session_message WHERE session_id = ?1 ORDER BY seq DESC LIMIT {STATUS_ROWS}"
        ))
        .ok()?;
    let mut rows = stmt.query([id]).ok()?;
    let mut out = Vec::new();
    while let Ok(Some(row)) = rows.next() {
        out.push((col::<String>(row, "type")?, col_ms(row, "time_created")));
    }
    Some(out)
}

/// State from a session's newest v2 messages, newest first: the first `idle`, `user`,
/// or `assistant` row decides (`idle` ends a turn, the others mean one is running).
fn v2_status(rows: &[(String, Option<u64>)]) -> (LiveStatus, Option<u64>) {
    for (kind, ms) in rows {
        match kind.as_str() {
            "idle" => return (LiveStatus::Idle, *ms),
            "user" | "assistant" => return (LiveStatus::Working, *ms),
            _ => {}
        }
    }
    (LiveStatus::Unknown, None)
}

/// What the newest v1 message says.
#[derive(Debug, Default, PartialEq, Eq)]
struct V1Message {
    role: Option<String>,
    created_ms: Option<u64>,
    completed_ms: Option<u64>,
}

/// The newest message of a v1 session.
fn v1_latest(conn: &Connection, id: &str) -> Option<V1Message> {
    let mut stmt = conn
        .prepare(
            "SELECT * FROM message WHERE session_id = ?1 ORDER BY time_created DESC, id DESC LIMIT 1",
        )
        .ok()?;
    let mut rows = stmt.query([id]).ok()?;
    let row = rows.next().ok()??;
    let text = col::<String>(row, "data").or_else(|| {
        col::<Vec<u8>>(row, "data").map(|b| String::from_utf8_lossy(&b).into_owned())
    })?;
    let mut msg = parse_v1(&text)?;
    msg.created_ms = msg.created_ms.or_else(|| col_ms(row, "time_created"));
    Some(msg)
}

fn parse_v1(data: &str) -> Option<V1Message> {
    let v: Value = serde_json::from_str(data).ok()?;
    let ms = |key: &str| {
        let t = v.get("time")?.get(key)?;
        t.as_u64().or_else(|| t.as_f64().map(f64_ms))
    };
    Some(V1Message {
        role: v.get("role").and_then(Value::as_str).map(str::to_owned),
        created_ms: ms("created"),
        completed_ms: ms("completed"),
    })
}

/// A fractional millisecond timestamp as whole milliseconds (negative or NaN → 0).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // timestamps are far below 2^53
fn f64_ms(f: f64) -> u64 {
    f.max(0.0) as u64
}

/// State from a session's newest v1 message.
fn v1_status(msg: &V1Message) -> (LiveStatus, Option<u64>) {
    match msg.role.as_deref() {
        Some("user") => (LiveStatus::Working, msg.created_ms),
        Some("assistant") => match msg.completed_ms {
            Some(done) => (LiveStatus::Idle, Some(done)),
            None => (LiveStatus::Working, msg.created_ms),
        },
        _ => (LiveStatus::Unknown, None),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A throwaway data directory with a hand-written `opencode.db`.
    struct Fixture {
        dir: PathBuf,
    }

    impl Fixture {
        fn new(name: &str, sql: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "ym-opencode-live-{name}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            let conn = Connection::open(dir.join("opencode.db")).unwrap();
            conn.execute_batch(sql).unwrap();
            Self { dir }
        }

        fn db(&self) -> PathBuf {
            self.dir.join("opencode.db")
        }

        fn find(&self, cwd: &str, started_ms: Option<u64>) -> Option<OpenCodeLive> {
            newest_in(&self.db(), Path::new(cwd), started_ms)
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
    const T0: u64 = 1_792_490_400_000;

    fn v2_session(id: &str, parent: &str, dir: &str, title: &str, updated: u64) -> String {
        format!(
            "INSERT INTO session_v2 VALUES ('{id}', 'p', {parent}, 's', '{dir}', {title}, '2.0.0',
                {T0}, {updated}, NULL, NULL);"
        )
    }

    fn v2_message(id: &str, session: &str, kind: &str, seq: u32, at: u64) -> String {
        format!(
            "INSERT INTO session_message VALUES ('{id}', '{session}', '{kind}', {seq}, {at}, {at},
                '{{}}');"
        )
    }

    fn v1_session(id: &str, parent: &str, dir: &str, updated: u64) -> String {
        format!(
            "INSERT INTO session VALUES ('{id}', 'p', {parent}, 's', '{dir}', 'Fix the login bug',
                '1.4.6', {T0}, {updated}, NULL);"
        )
    }

    fn v1_message(
        id: &str,
        session: &str,
        role: &str,
        created: u64,
        completed: Option<u64>,
    ) -> String {
        let time = completed.map_or(format!("{{\"created\":{created}}}"), |c| {
            format!("{{\"created\":{created},\"completed\":{c}}}")
        });
        format!(
            "INSERT INTO message VALUES ('{id}', '{session}', {created}, {created},
                '{{\"role\":\"{role}\",\"time\":{time}}}');"
        )
    }

    fn rows(kinds: &[(&str, u64)]) -> Vec<(String, Option<u64>)> {
        kinds
            .iter()
            .map(|(k, t)| ((*k).to_owned(), Some(*t)))
            .collect()
    }

    #[test]
    fn v2_status_idle_row_means_idle() {
        let r = rows(&[("idle", 9), ("assistant", 8), ("user", 7)]);
        assert_eq!(v2_status(&r), (LiveStatus::Idle, Some(9)));
    }

    #[test]
    fn v2_status_message_after_idle_means_working() {
        let r = rows(&[("assistant", 12), ("user", 11), ("idle", 9)]);
        assert_eq!(v2_status(&r), (LiveStatus::Working, Some(12)));
        let r = rows(&[("user", 5)]);
        assert_eq!(v2_status(&r), (LiveStatus::Working, Some(5)));
    }

    #[test]
    fn v2_status_looks_past_bookkeeping_rows() {
        let r = rows(&[
            ("model-switched", 14),
            ("system", 13),
            ("synthetic", 12),
            ("idle", 9),
        ]);
        assert_eq!(v2_status(&r), (LiveStatus::Idle, Some(9)));
        let r = rows(&[("system", 3), ("synthetic", 2)]);
        assert_eq!(v2_status(&r), (LiveStatus::Unknown, None));
        assert_eq!(v2_status(&[]), (LiveStatus::Unknown, None));
    }

    #[test]
    fn v1_status_follows_the_newest_message() {
        let user = V1Message {
            role: Some("user".into()),
            created_ms: Some(4),
            completed_ms: None,
        };
        assert_eq!(v1_status(&user), (LiveStatus::Working, Some(4)));
        let running = V1Message {
            role: Some("assistant".into()),
            created_ms: Some(5),
            completed_ms: None,
        };
        assert_eq!(v1_status(&running), (LiveStatus::Working, Some(5)));
        let done = V1Message {
            completed_ms: Some(8),
            ..running
        };
        assert_eq!(v1_status(&done), (LiveStatus::Idle, Some(8)));
        assert_eq!(
            v1_status(&V1Message::default()),
            (LiveStatus::Unknown, None)
        );
    }

    #[test]
    fn parse_v1_reads_role_and_times() {
        let m = parse_v1(r#"{"role":"assistant","time":{"created":10.0,"completed":25}}"#).unwrap();
        assert_eq!(m.role.as_deref(), Some("assistant"));
        assert_eq!((m.created_ms, m.completed_ms), (Some(10), Some(25)));
        assert!(parse_v1("not json").is_none());
    }

    #[test]
    fn v2_idle_session_is_idle() {
        let sql = format!(
            "{V2_SCHEMA}{}{}{}{}",
            v2_session("ses_a", "NULL", "/w/app", "'Fix the login bug'", T0 + 9000),
            v2_message("m1", "ses_a", "user", 1, T0 + 1000),
            v2_message("m2", "ses_a", "assistant", 2, T0 + 2000),
            v2_message("m3", "ses_a", "idle", 3, T0 + 9000),
        );
        let f = Fixture::new("v2idle", &sql);
        let live = f.find("/w/app", Some(T0)).unwrap();
        assert_eq!(live.id, "ses_a");
        assert_eq!(live.title.as_deref(), Some("Fix the login bug"));
        assert_eq!(live.status, LiveStatus::Idle);
        assert_eq!(live.since_ms, Some(T0 + 9000));
    }

    #[test]
    fn v2_user_row_after_idle_is_working() {
        let sql = format!(
            "{V2_SCHEMA}{}{}{}{}",
            v2_session("ses_a", "NULL", "/w/app", "NULL", T0 + 12_000),
            v2_message("m1", "ses_a", "idle", 1, T0 + 2000),
            v2_message("m2", "ses_a", "user", 2, T0 + 12_000),
            v2_message("m3", "ses_a", "model-switched", 3, T0 + 12_500),
        );
        let f = Fixture::new("v2work", &sql);
        let live = f.find("/w/app", None).unwrap();
        assert_eq!(live.status, LiveStatus::Working);
        assert_eq!(live.since_ms, Some(T0 + 12_000));
        assert_eq!(live.title, None);
    }

    #[test]
    fn child_sessions_other_directories_and_placeholders() {
        let sql = format!(
            "{V2_SCHEMA}{}{}{}{}",
            v2_session(
                "ses_parent",
                "NULL",
                "/w/app",
                "'New session - 2026-10-20'",
                T0 + 1000
            ),
            v2_session("ses_child", "'ses_parent'", "/w/app", "'Child'", T0 + 5000),
            v2_session("ses_other", "NULL", "/w/other", "'Other'", T0 + 6000),
            v2_message("m1", "ses_parent", "idle", 1, T0 + 1000),
        );
        let f = Fixture::new("v2skip", &sql);
        let live = f.find("/w/app", Some(T0)).unwrap();
        assert_eq!(live.id, "ses_parent");
        assert_eq!(live.title, None, "placeholder titles are dropped");
        assert!(f.find("/w/missing", Some(T0)).is_none());
    }

    #[test]
    fn archived_sessions_are_ignored() {
        let sql = format!(
            "{V2_SCHEMA}INSERT INTO session_v2 VALUES ('ses_a', 'p', NULL, 's', '/w/app', 'Old',
                '2.0.0', {T0}, {T0}, {T0}, NULL);"
        );
        let f = Fixture::new("archived", &sql);
        assert!(f.find("/w/app", None).is_none());
    }

    #[test]
    fn session_updated_long_before_the_process_started_is_ignored() {
        let sql = format!(
            "{V2_SCHEMA}{}{}",
            v2_session("ses_a", "NULL", "/w/app", "'Old'", T0),
            v2_message("m1", "ses_a", "idle", 1, T0),
        );
        let f = Fixture::new("stale", &sql);
        // Process started an hour after the last update.
        assert!(f.find("/w/app", Some(T0 + 3_600_000)).is_none());
        // Within the slack it still counts.
        assert!(f.find("/w/app", Some(T0 + 30_000)).is_some());
    }

    #[test]
    fn v1_assistant_completed_is_idle() {
        let sql = format!(
            "{V1_SCHEMA}{}{}{}",
            v1_session("ses_a", "NULL", "/w/app", T0 + 9000),
            v1_message("msg_1", "ses_a", "user", T0 + 1000, None),
            v1_message("msg_2", "ses_a", "assistant", T0 + 2000, Some(T0 + 9000)),
        );
        let f = Fixture::new("v1idle", &sql);
        let live = f.find("/w/app", Some(T0)).unwrap();
        assert_eq!(live.status, LiveStatus::Idle);
        assert_eq!(live.since_ms, Some(T0 + 9000));
        assert_eq!(live.title.as_deref(), Some("Fix the login bug"));
    }

    #[test]
    fn v1_user_last_is_working() {
        let sql = format!(
            "{V1_SCHEMA}{}{}{}",
            v1_session("ses_a", "NULL", "/w/app", T0 + 9000),
            v1_message("msg_1", "ses_a", "assistant", T0 + 2000, Some(T0 + 3000)),
            v1_message("msg_2", "ses_a", "user", T0 + 9000, None),
        );
        let f = Fixture::new("v1work", &sql);
        let live = f.find("/w/app", None).unwrap();
        assert_eq!(live.status, LiveStatus::Working);
        assert_eq!(live.since_ms, Some(T0 + 9000));
    }

    #[test]
    fn v2_wins_when_both_schemas_hold_the_session() {
        let sql = format!(
            "{V1_SCHEMA}{V2_SCHEMA}{}{}{}{}{}",
            v1_session("ses_a", "NULL", "/w/app", T0 + 9000),
            v1_message("msg_1", "ses_a", "user", T0 + 9000, None),
            v2_session("ses_a", "NULL", "/w/app", "'Fix the login bug'", T0 + 9000),
            v2_message("m1", "ses_a", "user", 1, T0 + 1000),
            v2_message("m2", "ses_a", "idle", 2, T0 + 9000),
        );
        let f = Fixture::new("both", &sql);
        let live = f.find("/w/app", None).unwrap();
        assert_eq!(live.id, "ses_a");
        assert_eq!(live.status, LiveStatus::Idle, "the v1 copy says working");
    }

    #[test]
    fn newer_v1_only_session_beats_an_older_v2_one() {
        let sql = format!(
            "{V1_SCHEMA}{V2_SCHEMA}{}{}{}",
            v2_session("ses_new2", "NULL", "/w/app", "'Old'", T0 + 1000),
            v1_session("ses_v1", "NULL", "/w/app", T0 + 9000),
            v1_message("msg_1", "ses_v1", "user", T0 + 9000, None),
        );
        let f = Fixture::new("mixed", &sql);
        assert_eq!(f.find("/w/app", None).unwrap().id, "ses_v1");
    }

    #[test]
    fn missing_database_and_foreign_files_give_none() {
        let dir = std::env::temp_dir().join("ym-opencode-live-nothing");
        assert!(newest_in(&dir.join("opencode.db"), Path::new("/w/app"), None).is_none());
        let f = Fixture::new("empty", "CREATE TABLE other (x INTEGER);");
        assert!(f.find("/w/app", None).is_none());
    }
}
