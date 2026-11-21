//! Chats the agents archived themselves, summarised read-only.
//!
//! Codex moves an archived thread's rollout into `archived_sessions/`; OpenCode marks
//! a session with `time_archived`. Both stay where the vendor keeps them: this module
//! only counts them (file sizes and times, or the adapter's session rows) so Reclaim
//! can show them next to Yardmaster's own archive. It moves and deletes nothing.
//! Claude Code and Gemini CLI have no archived state on disk, so they never appear.

use std::path::{Path, PathBuf};

use yardmaster_core::Agent;

use crate::fsutil::files_with_ext;
use crate::opencode::OpenCode;
use crate::prune::Roots;
use crate::Vendor;

/// What one agent has archived on its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VendorArchive {
    /// The agent that archived the chats.
    pub agent: Agent,
    /// How many archived chats.
    pub sessions: usize,
    /// Their size on disk (OpenCode: the size of their rows).
    pub bytes: u64,
    /// Where they live: the archive folder, or OpenCode's database file.
    pub dir: PathBuf,
    /// Newest modification or activity time, milliseconds since the Unix epoch.
    pub newest_ms: Option<u64>,
}

/// The agents' own archives, largest first; agents with none are left out. `opencode`
/// is OpenCode's data folder (`paths::opencode_root()`), which [`Roots`] does not carry.
#[must_use]
pub fn vendor_archives(roots: &Roots, opencode: Option<&Path>) -> Vec<VendorArchive> {
    let mut out: Vec<VendorArchive> = roots
        .codex
        .as_deref()
        .and_then(codex_archive)
        .into_iter()
        .chain(opencode.and_then(opencode_archive))
        .collect();
    out.sort_by_key(|a| std::cmp::Reverse(a.bytes));
    out
}

fn codex_archive(root: &Path) -> Option<VendorArchive> {
    let dir = root.join("archived_sessions");
    let files = files_with_ext(&dir, "jsonl").ok()?;
    let mut sessions = 0;
    let mut bytes = 0u64;
    let mut newest: Option<u64> = None;
    for path in files {
        let is_rollout = path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("rollout-"));
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !is_rollout || !meta.is_file() {
            continue;
        }
        sessions += 1;
        bytes = bytes.saturating_add(meta.len());
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|d| u64::try_from(d.as_millis()).ok());
        newest = newest.max(modified);
    }
    (sessions > 0).then_some(VendorArchive {
        agent: Agent::Codex,
        sessions,
        bytes,
        dir,
        newest_ms: newest,
    })
}

fn opencode_archive(root: &Path) -> Option<VendorArchive> {
    let adapter = OpenCode::at(root);
    let scan = adapter.sessions().ok()?;
    let mut sessions = 0;
    let mut bytes = 0u64;
    let mut newest: Option<u64> = None;
    for s in scan.sessions.iter().filter(|s| s.archived) {
        sessions += 1;
        bytes = bytes.saturating_add(s.bytes);
        newest = newest.max(s.modified_ms);
    }
    (sessions > 0).then(|| VendorArchive {
        agent: Agent::OpenCode,
        sessions,
        bytes,
        dir: adapter.database(),
        newest_ms: newest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("ym-vendor-archive-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn counts_codex_archived_rollouts_only() {
        let home = temp("codex");
        let archived = home.join("archived_sessions");
        std::fs::create_dir_all(&archived).unwrap();
        std::fs::write(archived.join("rollout-a.jsonl"), "12345").unwrap();
        std::fs::write(archived.join("rollout-b.jsonl"), "123").unwrap();
        std::fs::write(archived.join("notes.jsonl"), "ignored").unwrap();
        std::fs::write(archived.join("rollout-c.txt"), "ignored").unwrap();
        let roots = Roots {
            codex: Some(home.clone()),
            ..Roots::default()
        };
        let found = vendor_archives(&roots, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].agent, Agent::Codex);
        assert_eq!(found[0].sessions, 2);
        assert_eq!(found[0].bytes, 8);
        assert_eq!(found[0].dir, archived);
        assert!(found[0].newest_ms.is_some());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn empty_or_missing_archives_are_omitted() {
        let home = temp("empty");
        std::fs::create_dir_all(home.join("archived_sessions")).unwrap();
        let roots = Roots {
            codex: Some(home.clone()),
            ..Roots::default()
        };
        let got = vendor_archives(&roots, Some(&home.join("nope")));
        assert!(got.is_empty(), "{got:?}");
        let got = vendor_archives(&Roots::default(), None);
        assert!(got.is_empty(), "{got:?}");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn counts_opencode_archived_sessions() {
        let home = temp("opencode");
        let conn = Connection::open(home.join("opencode.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE session (id TEXT PRIMARY KEY, project_id TEXT NOT NULL, parent_id TEXT,
                slug TEXT NOT NULL, directory TEXT NOT NULL, title TEXT NOT NULL,
                version TEXT NOT NULL, time_created INTEGER NOT NULL,
                time_updated INTEGER NOT NULL, time_archived INTEGER);
             CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT NOT NULL,
                time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL);
             INSERT INTO session VALUES ('ses_a', 'p', NULL, 'a', '/w/app', 'Old chat',
                '1.4.6', 1000, 2000, 3000);
             INSERT INTO session VALUES ('ses_b', 'p', NULL, 'b', '/w/app', 'Current chat',
                '1.4.6', 1000, 2000, NULL);
             INSERT INTO message VALUES ('m1', 'ses_a', 1000, 1000, '{\"role\":\"user\"}');",
        )
        .unwrap();
        drop(conn);
        let found = vendor_archives(&Roots::default(), Some(&home));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].agent, Agent::OpenCode);
        assert_eq!(found[0].sessions, 1);
        assert_eq!(found[0].dir, home.join("opencode.db"));
        assert_eq!(found[0].newest_ms, Some(2000));
        let _ = std::fs::remove_dir_all(&home);
    }
}
