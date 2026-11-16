//! Hygiene: what agents leaked and what they did.
//!
//! Two read-only questions over the files agents keep:
//!
//! - [`secrets`]: which credentials ended up in transcripts, tool output, edit
//!   snapshots, configuration files, and OpenCode's session database, where exactly
//!   (file and line, or database and message), and in how many places the same one
//!   appears. The value itself is never copied out: a hit
//!   carries a fingerprint for grouping, the key name when there is one, and a
//!   preview with the credential masked.
//! - [`audit`]: what one session did, from its tool calls: the commands it ran, the
//!   files it wrote and read, the URLs it fetched, and which of those deserve a look
//!   (deleting recursively, `sudo`, piping a download into a shell, touching `.env`
//!   or keys, working outside the project folder, force-pushing).
//!
//! Nothing here writes, purges, or redacts a file on disk, and nothing will:
//! transcripts are vendor files and are never edited.

use std::path::PathBuf;

use serde::Serialize;

pub mod audit;
pub mod secrets;

pub use audit::{audit, Action, ActionKind, Audit, Counted, Counts, Risk};
pub use secrets::{
    mask_secrets, scan_secrets, SecretGroup, SecretHit, SecretKind, SecretOptions, SecretReport,
    Where,
};

/// How sure a detector is that a hit is a real credential.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    /// A well-known credential shape (`ghp_…`, `AKIA…`, a private-key block, a JWT).
    High,
    /// A sensitive key name with a value that could be a credential
    /// (`API_KEY=…`, `"password": "…"`, `Bearer …`).
    Medium,
}

/// One place in a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Location {
    /// The file.
    pub file: PathBuf,
    /// 1-based line; in a database (OpenCode's `opencode.db`), the 1-based position
    /// of the message in its session.
    pub line: u32,
    /// The session the file belongs to, as an index into the scanned sessions.
    pub session: Option<usize>,
    /// What kind of text the line is.
    pub r#where: Where,
}
