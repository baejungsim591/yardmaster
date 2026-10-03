//! Reclaim: the one path that removes agent data from vendor directories.
//!
//! Two steps, enforced by the types. [`plan_prune`] is the dry run: it picks sessions,
//! refuses the ones that must not be touched, and returns a [`PrunePlan`] that can only
//! be built here. [`prune_safely`] accepts nothing but such a plan, checks every item
//! again against a fresh live scan, and *moves* the session's files into the app-owned
//! [`Archive`], verifying that each source is gone and each copy has the same size.
//! Nothing is hard-deleted from a vendor directory. The only hard delete in the crate
//! is [`Archive::purge`], which works inside the archive and nowhere else.
//!
//! A session is refused when:
//!
//! - it is live: a running session of the same agent has its id (or the id of a
//!   subagent folded into it); a running session whose id is unknown protects that
//!   agent's sessions in its folder, or all of them when the folder is unknown too;
//! - any of its files was written in the last [`RECENT_WRITE_MS`];
//! - a path is not shaped like session data for its vendor (transcripts, sidecars,
//!   per-session checkpoints and logs; never memory, settings, credentials, skills,
//!   plugins, or anything else), leaves the vendor root, or is a link.
//!
//! Codex keeps a thread index in its own SQLite files; they are never touched, so a
//! pruned thread may stay listed there until Codex notices the rollout is gone.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use yardmaster_core::Agent;

use crate::claude::{is_plain_name, SESSION_DATA};
use crate::fsutil::{tree_bytes, tree_modified_ms};
use crate::live::{now_ms, LiveScan, LiveScanner};
use crate::model::Session;
use crate::{paths, Error, Result};

/// A session with a file written more recently than this is never pruned.
pub const RECENT_WRITE_MS: u64 = 10 * 60 * 1000;

/// File name of the manifest in every archive batch.
const MANIFEST: &str = "manifest.json";

/// Deepest directory level the cross-device copy descends to before giving up.
const COPY_DEPTH: usize = 64;

/// Path components that are never moved, wherever they appear below a vendor root.
const NEVER: [&str; 16] = [
    "memory",
    "memories",
    "CLAUDE.md",
    "AGENTS.md",
    "settings.json",
    "settings.local.json",
    ".credentials.json",
    "credentials.json",
    "auth.json",
    "config.toml",
    ".claude.json",
    "skills",
    "plugins",
    "commands",
    "hooks",
    "rules",
];

/// Vendor data directories a plan reads and a live scan checks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Roots {
    /// Claude Code's directory (`~/.claude`).
    pub claude: Option<PathBuf>,
    /// Codex's directory (`~/.codex`).
    pub codex: Option<PathBuf>,
}

impl Roots {
    /// The default locations, honouring `CLAUDE_CONFIG_DIR` and `CODEX_HOME`.
    #[must_use]
    pub fn default_locations() -> Self {
        Self {
            claude: paths::claude_root(),
            codex: paths::codex_root(),
        }
    }

    fn of(&self, agent: &Agent) -> Option<&Path> {
        match agent {
            Agent::ClaudeCode => self.claude.as_deref(),
            Agent::Codex => self.codex.as_deref(),
            _ => None,
        }
    }
}

/// Which sessions to prune. Filters combine; a selection with neither `ids` nor
/// `older_than_ms` picks nothing, so an empty filter never means "everything".
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    /// Only these session ids (exact).
    #[serde(default)]
    pub ids: Vec<String>,
    /// Only sessions whose newest file is older than this.
    #[serde(default)]
    pub older_than_ms: Option<u64>,
    /// Only this agent's sessions.
    #[serde(default)]
    pub agent: Option<Agent>,
    /// Only sessions whose working directory is this folder or below it.
    #[serde(default)]
    pub project: Option<PathBuf>,
}

impl Selection {
    fn picks(&self, session: &Session, now_ms: u64) -> bool {
        if self.ids.is_empty() && self.older_than_ms.is_none() {
            return false;
        }
        if !self.ids.is_empty() && !self.ids.contains(&session.id) {
            return false;
        }
        if let Some(age) = self.older_than_ms {
            // Unknown age is never old enough.
            let old = session
                .modified_ms
                .is_some_and(|m| now_ms.saturating_sub(m) > age);
            if !old {
                return false;
            }
        }
        if self.agent.as_ref().is_some_and(|a| *a != session.agent) {
            return false;
        }
        if let Some(project) = &self.project {
            if !session
                .cwd
                .as_deref()
                .is_some_and(|c| c.starts_with(project))
            {
                return false;
            }
        }
        true
    }
}

/// Why a session is left where it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PruneRefusal {
    /// A running session of the same agent owns it (or might).
    Live,
    /// A file of the session was written within [`RECENT_WRITE_MS`].
    RecentlyWritten {
        /// The newest modification time, milliseconds since the Unix epoch.
        modified_ms: u64,
    },
    /// A path is not session data of this vendor, or leaves its directory.
    NotSessionData {
        /// The offending path.
        path: PathBuf,
    },
    /// A path is a symbolic link.
    Link {
        /// The offending path.
        path: PathBuf,
    },
    /// The transcript is no longer there.
    Gone,
    /// No data directory is known for this agent.
    UnsupportedAgent,
}

impl PruneRefusal {
    /// One short phrase for lists: `running now`, `written 3 minutes ago`, …
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::Live => "running now",
            Self::RecentlyWritten { .. } => "written in the last 10 minutes",
            Self::NotSessionData { .. } => "not session data",
            Self::Link { .. } => "a link",
            Self::Gone => "already gone",
            Self::UnsupportedAgent => "agent not supported",
        }
    }
}

/// One session the plan will move, as it was when planned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PruneItem {
    /// Which agent wrote it.
    pub agent: Agent,
    /// Vendor session id.
    pub session_id: String,
    /// Session title, when recorded.
    pub title: Option<String>,
    /// Working directory, when recorded.
    pub cwd: Option<PathBuf>,
    /// Newest file, milliseconds since the Unix epoch.
    pub modified_ms: Option<u64>,
    /// Bytes on disk.
    pub bytes: u64,
    /// The vendor directory the paths live in.
    pub root: PathBuf,
    /// Files and directories to move, transcript first.
    pub paths: Vec<PathBuf>,
}

/// A session left in place, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Refused {
    /// Which agent wrote it.
    pub agent: Agent,
    /// Vendor session id.
    pub session_id: String,
    /// Session title, when recorded.
    pub title: Option<String>,
    /// Working directory, when recorded.
    pub cwd: Option<PathBuf>,
    /// Bytes on disk.
    pub bytes: u64,
    /// Why it stays.
    pub reason: PruneRefusal,
}

/// The dry run. Built only by [`plan_prune`]; executed only by [`prune_safely`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PrunePlan {
    items: Vec<PruneItem>,
    refused: Vec<Refused>,
    bytes: u64,
    planned_at_ms: u64,
    #[serde(skip)]
    roots: Roots,
}

impl PrunePlan {
    /// Sessions that will be moved to the archive.
    #[must_use]
    pub fn items(&self) -> &[PruneItem] {
        &self.items
    }

    /// Sessions the selection picked that stay where they are.
    #[must_use]
    pub fn refused(&self) -> &[Refused] {
        &self.refused
    }

    /// Bytes the items occupy.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// When the plan was made, milliseconds since the Unix epoch.
    #[must_use]
    pub fn planned_at_ms(&self) -> u64 {
        self.planned_at_ms
    }

    /// Nothing to move.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// One session moved to the archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Pruned {
    /// Which agent wrote it.
    pub agent: Agent,
    /// Vendor session id.
    pub session_id: String,
    /// Session title, when recorded.
    pub title: Option<String>,
    /// Bytes moved.
    pub bytes: u64,
}

/// One session that could not be moved; whatever was moved went back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PruneFailure {
    /// Which agent wrote it.
    pub agent: Agent,
    /// Vendor session id.
    pub session_id: String,
    /// Session title, when recorded.
    pub title: Option<String>,
    /// What went wrong.
    pub error: String,
}

/// What [`prune_safely`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PruneReport {
    /// The archive batch the sessions went to, when any did.
    pub batch: Option<String>,
    /// Sessions now in the archive.
    pub archived: Vec<Pruned>,
    /// Sessions refused when checked again just before moving.
    pub refused: Vec<Refused>,
    /// Sessions that could not be moved.
    pub failed: Vec<PruneFailure>,
    /// Bytes moved.
    pub bytes: u64,
    /// Problems that concern the batch rather than one session.
    pub notes: Vec<String>,
}

/// The dry run: pick sessions with `selection`, refuse what must stay, and return the
/// plan. Reads the file system and runs one live scan; changes nothing.
#[must_use]
pub fn plan_prune(roots: &Roots, sessions: &[Session], selection: &Selection) -> PrunePlan {
    let guard = Guard::scan(roots);
    build_plan(roots, sessions, selection, &guard)
}

/// Move every item of `plan` into `archive`, after checking each one again against a
/// fresh live scan. A session moves completely or not at all.
#[must_use]
pub fn prune_safely(plan: &PrunePlan, archive: &Archive) -> PruneReport {
    let guard = Guard::scan(&plan.roots);
    execute(plan, archive, &guard)
}

/// Sessions running now, as far as pruning is concerned.
#[derive(Debug, Clone, Default)]
struct Guard {
    /// `(agent, session id)` of running sessions.
    ids: HashSet<(Agent, String)>,
    /// Running sessions whose id is unknown: agent and folder.
    unknown: Vec<(Agent, Option<PathBuf>)>,
    now_ms: u64,
}

impl Guard {
    fn scan(roots: &Roots) -> Self {
        let live = LiveScanner::with_roots(roots.claude.clone(), roots.codex.clone()).scan(None);
        Self::from_live(&live, now_ms())
    }

    fn from_live(live: &LiveScan, now_ms: u64) -> Self {
        let mut guard = Self {
            now_ms,
            ..Self::default()
        };
        for s in &live.sessions {
            if !matches!(s.agent, Agent::ClaudeCode | Agent::Codex) {
                continue;
            }
            match s.session_id.as_deref().filter(|id| !id.is_empty()) {
                Some(id) => {
                    guard.ids.insert((s.agent.clone(), id.to_owned()));
                }
                None => guard.unknown.push((s.agent.clone(), s.cwd.clone())),
            }
        }
        guard
    }

    fn is_live(&self, agent: &Agent, id: &str, cwd: Option<&Path>, paths: &[PathBuf]) -> bool {
        let by_id = self.ids.iter().any(|(a, live)| {
            a == agent
                && (live == id
                    || paths.iter().any(|p| {
                        p.file_name()
                            .is_some_and(|n| n.to_string_lossy().contains(live.as_str()))
                    }))
        });
        by_id
            || self
                .unknown
                .iter()
                .any(|(a, folder)| a == agent && (folder.is_none() || folder.as_deref() == cwd))
    }

    fn is_recent(&self, modified_ms: u64) -> bool {
        modified_ms.saturating_add(RECENT_WRITE_MS) > self.now_ms
    }
}

fn build_plan(
    roots: &Roots,
    sessions: &[Session],
    selection: &Selection,
    guard: &Guard,
) -> PrunePlan {
    let mut plan = PrunePlan {
        items: Vec::new(),
        refused: Vec::new(),
        bytes: 0,
        planned_at_ms: guard.now_ms,
        roots: roots.clone(),
    };
    for s in sessions.iter().filter(|s| selection.picks(s, guard.now_ms)) {
        let root = roots.of(&s.agent);
        match vet(&s.agent, &s.id, s.cwd.as_deref(), root, &s.paths, guard) {
            Ok(paths) => {
                plan.bytes = plan.bytes.saturating_add(s.bytes);
                plan.items.push(PruneItem {
                    agent: s.agent.clone(),
                    session_id: s.id.clone(),
                    title: s.title.clone(),
                    cwd: s.cwd.clone(),
                    modified_ms: s.modified_ms,
                    bytes: s.bytes,
                    root: root.map(Path::to_path_buf).unwrap_or_default(),
                    paths,
                });
            }
            Err(reason) => plan.refused.push(Refused {
                agent: s.agent.clone(),
                session_id: s.id.clone(),
                title: s.title.clone(),
                cwd: s.cwd.clone(),
                bytes: s.bytes,
                reason,
            }),
        }
    }
    plan
}

/// Every check a session must pass, at planning time and again before moving. Returns
/// the paths that exist (the transcript must; the rest may have gone).
fn vet(
    agent: &Agent,
    id: &str,
    cwd: Option<&Path>,
    root: Option<&Path>,
    paths: &[PathBuf],
    guard: &Guard,
) -> std::result::Result<Vec<PathBuf>, PruneRefusal> {
    let Some(root) = root else {
        return Err(PruneRefusal::UnsupportedAgent);
    };
    if guard.is_live(agent, id, cwd, paths) {
        return Err(PruneRefusal::Live);
    }
    let mut present = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        match check_path(agent, root, path, id) {
            Ok(()) => present.push(path.clone()),
            Err(PruneRefusal::Gone) if i > 0 => {}
            Err(reason) => return Err(reason),
        }
    }
    if present.is_empty() {
        return Err(PruneRefusal::Gone);
    }
    if let Some(modified_ms) = present.iter().filter_map(|p| tree_modified_ms(p)).max() {
        if guard.is_recent(modified_ms) {
            return Err(PruneRefusal::RecentlyWritten { modified_ms });
        }
    }
    Ok(present)
}

/// A path may be moved when it has the shape of this vendor's session data, exists, is
/// not a link, and really lives under `root` once links in its parents are resolved.
fn check_path(
    agent: &Agent,
    root: &Path,
    path: &Path,
    id: &str,
) -> std::result::Result<(), PruneRefusal> {
    let not_data = || PruneRefusal::NotSessionData {
        path: path.to_path_buf(),
    };
    let rel = path.strip_prefix(root).map_err(|_| not_data())?;
    if !is_session_shape(agent, rel, id) {
        return Err(not_data());
    }
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Err(PruneRefusal::Gone),
        Err(_) => return Err(not_data()),
    };
    if meta.file_type().is_symlink() {
        return Err(PruneRefusal::Link {
            path: path.to_path_buf(),
        });
    }
    let inside = match (fs::canonicalize(path), fs::canonicalize(root)) {
        (Ok(resolved), Ok(resolved_root)) => resolved.starts_with(resolved_root),
        _ => false,
    };
    if inside {
        Ok(())
    } else {
        Err(not_data())
    }
}

/// The places vendors keep per-session data, relative to their root. Pure, so restore
/// can apply the same rule to paths read from a manifest.
fn is_session_shape(agent: &Agent, rel: &Path, id: &str) -> bool {
    let mut parts = Vec::new();
    for component in rel.components() {
        match component {
            Component::Normal(part) => match part.to_str() {
                Some(s) if !NEVER.contains(&s) => parts.push(s),
                _ => return false,
            },
            _ => return false,
        }
    }
    match agent {
        Agent::ClaudeCode => {
            if !is_plain_name(id) {
                return false;
            }
            let transcript = format!("{id}.jsonl");
            match parts.as_slice() {
                ["projects", dir, name] => {
                    is_plain_name(dir) && (*name == transcript || *name == id)
                }
                [dir, name] => SESSION_DATA
                    .iter()
                    .filter_map(|p| p.split_once('/'))
                    .any(|(d, n)| d == *dir && n.replace("{}", id) == *name),
                _ => false,
            }
        }
        Agent::Codex => match parts.as_slice() {
            [top, middle @ .., name] if *top == "sessions" || *top == "archived_sessions" => {
                let max_dirs = if *top == "sessions" { 4 } else { 0 };
                middle.len() <= max_dirs
                    && middle.iter().all(|d| is_plain_name(d))
                    && name.starts_with("rollout-")
                    && Path::new(name).extension().is_some_and(|e| e == "jsonl")
                    && is_plain_name(name)
            }
            _ => false,
        },
        _ => false,
    }
}

fn execute(plan: &PrunePlan, archive: &Archive, guard: &Guard) -> PruneReport {
    let mut report = PruneReport::default();
    let mut ready = Vec::new();
    for item in &plan.items {
        let root = Some(item.root.as_path()).filter(|r| !r.as_os_str().is_empty());
        match vet(
            &item.agent,
            &item.session_id,
            item.cwd.as_deref(),
            root,
            &item.paths,
            guard,
        ) {
            Ok(paths) => ready.push((item, paths)),
            Err(reason) => report.refused.push(Refused {
                agent: item.agent.clone(),
                session_id: item.session_id.clone(),
                title: item.title.clone(),
                cwd: item.cwd.clone(),
                bytes: item.bytes,
                reason,
            }),
        }
    }
    if ready.is_empty() {
        return report;
    }

    let fail_all = |report: &mut PruneReport, ready: &[(&PruneItem, Vec<PathBuf>)], err: &str| {
        for (item, _) in ready {
            report.failed.push(failure(item, err.to_owned()));
        }
    };
    let (id, dir) = match archive.new_batch(guard.now_ms) {
        Ok(batch) => batch,
        Err(err) => {
            fail_all(
                &mut report,
                &ready,
                &format!("cannot create the archive: {err}"),
            );
            return report;
        }
    };
    // The manifest is written before anything moves, so a crash mid-way still leaves
    // enough to restore by hand or with `Archive::restore`.
    let mut manifest = Batch {
        id: id.clone(),
        created_at_ms: guard.now_ms,
        bytes: 0,
        sessions: ready
            .iter()
            .map(|(item, paths)| ArchivedSession::planned(item, paths))
            .collect(),
    };
    if let Err(err) = write_manifest(&dir, &manifest) {
        let _ = fs::remove_dir_all(&dir);
        fail_all(
            &mut report,
            &ready,
            &format!("cannot write the manifest: {err}"),
        );
        return report;
    }

    let mut kept = Vec::new();
    for ((item, paths), mut archived) in ready.iter().zip(manifest.sessions) {
        let store = dir.join(agent_dir(&item.agent));
        match move_session(&item.root, paths, &store) {
            Ok(sizes) => {
                let bytes = sizes.iter().fold(0u64, |a, b| a.saturating_add(*b));
                for (entry, size) in archived.entries.iter_mut().zip(sizes) {
                    entry.bytes = size;
                }
                report.bytes = report.bytes.saturating_add(bytes);
                report.archived.push(Pruned {
                    agent: item.agent.clone(),
                    session_id: item.session_id.clone(),
                    title: item.title.clone(),
                    bytes,
                });
                kept.push(archived);
            }
            Err(err) => report.failed.push(failure(item, err)),
        }
    }
    manifest.sessions = kept;
    manifest.bytes = report.bytes;
    if manifest.sessions.is_empty() {
        // Our own directory, holding nothing but the manifest.
        let _ = fs::remove_dir_all(&dir);
        return report;
    }
    if let Err(err) = write_manifest(&dir, &manifest) {
        // The up-front manifest is still there and lists a superset; restore copes.
        report.notes.push(format!(
            "archived, but the manifest could not be updated ({err}); it lists sessions that did not move"
        ));
    }
    report.batch = Some(id);
    report
}

fn failure(item: &PruneItem, error: String) -> PruneFailure {
    PruneFailure {
        agent: item.agent.clone(),
        session_id: item.session_id.clone(),
        title: item.title.clone(),
        error,
    }
}

/// Move each path under `store`, keeping its place relative to `root`. On any error,
/// move back what already moved and report the error. Returns the size of each path.
fn move_session(
    root: &Path,
    paths: &[PathBuf],
    store: &Path,
) -> std::result::Result<Vec<u64>, String> {
    let mut moved: Vec<(&Path, PathBuf, u64)> = Vec::new();
    for src in paths {
        let result = src
            .strip_prefix(root)
            .map_err(|_| io::Error::other("outside the vendor directory"))
            .and_then(|rel| {
                let dst = store.join(rel);
                move_path(src, &dst).map(|bytes| (dst, bytes))
            });
        match result {
            Ok((dst, bytes)) => moved.push((src, dst, bytes)),
            Err(err) => {
                let mut message = format!("{}: {err}", src.display());
                for (back_to, from, _) in moved.iter().rev() {
                    if let Err(back) = move_path(from, back_to) {
                        let _ = write!(
                            message,
                            "; {} stays in the archive at {}: {back}",
                            back_to.display(),
                            from.display()
                        );
                    }
                }
                return Err(message);
            }
        }
    }
    Ok(moved.into_iter().map(|(_, _, bytes)| bytes).collect())
}

/// Move a file or directory to `dst`, which must not exist. A rename when both sides
/// share a file system, else copy, verify, then remove the source. Verified either
/// way: the source is gone and the destination holds the same number of bytes.
fn move_path(src: &Path, dst: &Path) -> io::Result<u64> {
    if fs::symlink_metadata(dst).is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} already exists", dst.display()),
        ));
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    let before = tree_bytes(src);
    if fs::rename(src, dst).is_err() {
        copy_then_remove(src, dst)?;
    }
    let src_gone = matches!(
        fs::symlink_metadata(src),
        Err(err) if err.kind() == io::ErrorKind::NotFound
    );
    let after = tree_bytes(dst);
    if !src_gone || after != before {
        return Err(io::Error::other(format!(
            "verification failed ({before} bytes before, {after} after)"
        )));
    }
    Ok(before)
}

/// Copy `src` to `dst` (another file system), check the byte counts, then remove the
/// source. A partial copy is removed again; the source is untouched on any error.
fn copy_then_remove(src: &Path, dst: &Path) -> io::Result<()> {
    let copied = match copy_tree(src, dst, 0) {
        Ok(copied) => copied,
        Err(err) => {
            let _ = remove_tree(dst);
            return Err(err);
        }
    };
    let expected = count_bytes(src, 0)?;
    if copied != expected || count_bytes(dst, 0)? != expected {
        let _ = remove_tree(dst);
        return Err(io::Error::other("the copy does not match the source"));
    }
    remove_tree(src)
}

fn copy_tree(src: &Path, dst: &Path, depth: usize) -> io::Result<u64> {
    let meta = fs::symlink_metadata(src)?;
    let kind = meta.file_type();
    if kind.is_file() {
        return fs::copy(src, dst);
    }
    if !kind.is_dir() {
        return Err(io::Error::other(format!(
            "{} is a link or a special file",
            src.display()
        )));
    }
    if depth >= COPY_DEPTH {
        return Err(io::Error::other("directory nesting too deep"));
    }
    fs::create_dir(dst)?;
    let mut total = 0u64;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        total = total.saturating_add(copy_tree(
            &entry.path(),
            &dst.join(entry.file_name()),
            depth + 1,
        )?);
    }
    Ok(total)
}

fn count_bytes(path: &Path, depth: usize) -> io::Result<u64> {
    let meta = fs::symlink_metadata(path)?;
    if meta.is_file() {
        return Ok(meta.len());
    }
    if !meta.is_dir() || depth >= COPY_DEPTH {
        return Ok(0);
    }
    let mut total = 0u64;
    for entry in fs::read_dir(path)? {
        total = total.saturating_add(count_bytes(&entry?.path(), depth + 1)?);
    }
    Ok(total)
}

fn remove_tree(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Directory name per agent inside a batch.
fn agent_dir(agent: &Agent) -> &'static str {
    match agent {
        Agent::ClaudeCode => "claude-code",
        Agent::Codex => "codex",
        _ => "other",
    }
}

/// The app-owned place pruned sessions go to, one directory per prune ("batch") with
/// a `manifest.json` that says where every file came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Archive {
    root: PathBuf,
}

/// One prune, as recorded in its manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Batch {
    /// Directory name inside the archive (milliseconds since the Unix epoch).
    pub id: String,
    /// When the prune ran, milliseconds since the Unix epoch.
    pub created_at_ms: u64,
    /// Bytes in the batch.
    pub bytes: u64,
    /// Sessions in the batch.
    pub sessions: Vec<ArchivedSession>,
}

/// One session inside a batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchivedSession {
    /// Which agent wrote it.
    pub agent: Agent,
    /// Vendor session id.
    pub session_id: String,
    /// Session title, when recorded.
    pub title: Option<String>,
    /// Working directory, when recorded.
    pub cwd: Option<PathBuf>,
    /// Newest file when it was archived, milliseconds since the Unix epoch.
    pub modified_ms: Option<u64>,
    /// The vendor directory the files came from.
    pub root: PathBuf,
    /// Files and directories, relative to `root` (and to the batch's agent folder).
    pub entries: Vec<ArchivedPath>,
}

impl ArchivedSession {
    fn planned(item: &PruneItem, paths: &[PathBuf]) -> Self {
        Self {
            agent: item.agent.clone(),
            session_id: item.session_id.clone(),
            title: item.title.clone(),
            cwd: item.cwd.clone(),
            modified_ms: item.modified_ms,
            root: item.root.clone(),
            entries: paths
                .iter()
                .filter_map(|p| p.strip_prefix(&item.root).ok())
                .map(|rel| ArchivedPath {
                    rel: rel.to_path_buf(),
                    bytes: 0,
                })
                .collect(),
        }
    }
}

/// One file or directory inside a batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchivedPath {
    /// Path relative to the vendor root.
    pub rel: PathBuf,
    /// Bytes.
    pub bytes: u64,
}

/// What [`Archive::restore`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RestoreReport {
    /// Sessions moved back.
    pub restored: Vec<String>,
    /// Sessions left in the archive, with the reason.
    pub skipped: Vec<(String, String)>,
    /// Bytes moved back.
    pub bytes: u64,
}

impl Archive {
    /// The archive at `root` (created on the first prune).
    #[must_use]
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// `archive/` in the app's data directory ([`yardmaster_core::config::data_dir`]).
    #[must_use]
    pub fn default_location() -> Option<Self> {
        yardmaster_core::config::data_dir().map(|d| Self::at(d.join("archive")))
    }

    /// The archive directory.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Every batch, newest first, with `bytes` measured on disk. Directories without a
    /// readable manifest are skipped and named in the notes.
    #[must_use]
    pub fn batches(&self) -> (Vec<Batch>, Vec<String>) {
        let mut batches = Vec::new();
        let mut notes = Vec::new();
        let Ok(entries) = fs::read_dir(&self.root) else {
            return (batches, notes);
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !is_batch_id(&name) || !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            match self.read(&name) {
                Ok(mut batch) => {
                    batch.bytes = tree_bytes(&entry.path());
                    batches.push(batch);
                }
                Err(err) => notes.push(err.to_string()),
            }
        }
        batches.sort_by(|a, b| b.created_at_ms.cmp(&a.created_at_ms).then(b.id.cmp(&a.id)));
        (batches, notes)
    }

    /// Bytes the archive occupies.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        tree_bytes(&self.root)
    }

    /// Move a batch's sessions back where they came from. A session whose files exist
    /// again at the original place is left in the archive (nothing is overwritten), as
    /// is one whose recorded paths are not session data. The batch directory is removed
    /// once it is empty.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownBatch`] for an unknown id, [`Error::Manifest`] for an unreadable
    /// manifest, [`Error::Io`] when the updated manifest cannot be written.
    pub fn restore(&self, id: &str) -> Result<RestoreReport> {
        let mut batch = self.read(id)?;
        let dir = self.root.join(id);
        let mut report = RestoreReport::default();
        let mut remaining = Vec::new();
        for session in batch.sessions {
            match restore_session(&dir, &session) {
                Ok(bytes) => {
                    report.bytes = report.bytes.saturating_add(bytes);
                    report.restored.push(session.session_id.clone());
                }
                Err(reason) => {
                    report.skipped.push((session.session_id.clone(), reason));
                    remaining.push(session);
                }
            }
        }
        if remaining.is_empty() {
            fs::remove_dir_all(&dir).map_err(|source| Error::Io {
                path: dir.clone(),
                source,
            })?;
        } else {
            batch.sessions = remaining;
            write_manifest(&dir, &batch).map_err(|source| Error::Io {
                path: dir.join(MANIFEST),
                source,
            })?;
        }
        Ok(report)
    }

    /// Delete a batch for good. This is the only hard delete of agent data, and it only
    /// ever removes a batch directory inside the archive. Returns the bytes freed.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownBatch`] when `id` is not a batch in this archive (including any
    /// id that is not a plain batch name), [`Error::Io`] when removal fails or leaves
    /// something behind.
    pub fn purge(&self, id: &str) -> Result<u64> {
        let dir = self.batch_dir(id)?;
        let bytes = tree_bytes(&dir);
        fs::remove_dir_all(&dir).map_err(|source| Error::Io {
            path: dir.clone(),
            source,
        })?;
        if fs::symlink_metadata(&dir).is_ok() {
            return Err(Error::Io {
                path: dir,
                source: io::Error::other("still present after removal"),
            });
        }
        Ok(bytes)
    }

    /// A batch directory that exists, is not a link, and holds a manifest.
    fn batch_dir(&self, id: &str) -> Result<PathBuf> {
        let unknown = || Error::UnknownBatch(id.to_owned());
        if !is_batch_id(id) {
            return Err(unknown());
        }
        let dir = self.root.join(id);
        let is_dir = fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir());
        if !is_dir || !dir.join(MANIFEST).is_file() {
            return Err(unknown());
        }
        Ok(dir)
    }

    fn read(&self, id: &str) -> Result<Batch> {
        let path = self.batch_dir(id)?.join(MANIFEST);
        let bad = |message: String| Error::Manifest {
            path: path.clone(),
            message,
        };
        let text = fs::read_to_string(&path).map_err(|e| bad(e.to_string()))?;
        let batch: Batch = serde_json::from_str(&text).map_err(|e| bad(e.to_string()))?;
        if batch.id != id {
            return Err(bad(format!("names batch {:?}", batch.id)));
        }
        Ok(batch)
    }

    /// Claim a fresh batch directory named after `now_ms`.
    fn new_batch(&self, now_ms: u64) -> io::Result<(String, PathBuf)> {
        fs::create_dir_all(&self.root)?;
        for n in 0..100u32 {
            let id = if n == 0 {
                now_ms.to_string()
            } else {
                format!("{now_ms}-{n}")
            };
            let dir = self.root.join(&id);
            match fs::create_dir(&dir) {
                Ok(()) => return Ok((id, dir)),
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
                Err(err) => return Err(err),
            }
        }
        Err(io::Error::other("no free batch name"))
    }
}

/// Batch ids are digits with an optional `-n` suffix; anything else (`..`, separators)
/// never names a batch.
fn is_batch_id(id: &str) -> bool {
    let (ms, n) = id.split_once('-').unwrap_or((id, "0"));
    !ms.is_empty()
        && !n.is_empty()
        && ms.bytes().all(|b| b.is_ascii_digit())
        && n.bytes().all(|b| b.is_ascii_digit())
}

/// Move one session back. All or nothing: the targets must all be free first.
fn restore_session(dir: &Path, session: &ArchivedSession) -> std::result::Result<u64, String> {
    if !session.root.is_absolute() {
        return Err("the recorded folder is not absolute".into());
    }
    let store = dir.join(agent_dir(&session.agent));
    let mut moves = Vec::new();
    for entry in &session.entries {
        if !is_session_shape(&session.agent, &entry.rel, &session.session_id) {
            return Err(format!("{} is not session data", entry.rel.display()));
        }
        let from = store.join(&entry.rel);
        let to = session.root.join(&entry.rel);
        if fs::symlink_metadata(&from).is_err() {
            // Never archived (the prune stopped early); nothing to bring back.
            continue;
        }
        if fs::symlink_metadata(&to).is_ok() {
            return Err(format!("{} exists again", to.display()));
        }
        moves.push((from, to));
    }
    if moves.is_empty() {
        return Err("nothing of it is in the archive".into());
    }
    let mut done: Vec<(&Path, &Path, u64)> = Vec::new();
    for (from, to) in &moves {
        match move_path(from, to) {
            Ok(bytes) => done.push((from, to, bytes)),
            Err(err) => {
                for (back_to, back_from, _) in done.iter().rev() {
                    let _ = move_path(back_from, back_to);
                }
                return Err(format!("{}: {err}", to.display()));
            }
        }
    }
    Ok(done.iter().fold(0u64, |a, (_, _, b)| a.saturating_add(*b)))
}

/// Write the manifest atomically (temp file, then rename).
fn write_manifest(dir: &Path, batch: &Batch) -> io::Result<()> {
    let json = serde_json::to_vec_pretty(batch).map_err(io::Error::other)?;
    let tmp = dir.join(format!("{MANIFEST}.tmp"));
    fs::write(&tmp, json)?;
    fs::rename(&tmp, dir.join(MANIFEST))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ClaudeCode, Codex, Vendor};

    const ID: &str = "11111111-1111-4111-8111-111111111111";
    const HOUR: u64 = 60 * 60 * 1000;

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "yardmaster-prune-{name}-{}-{}",
                std::process::id(),
                now_ms()
            ));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn copy_dir(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let target = to.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_dir(&entry.path(), &target);
            } else {
                fs::copy(entry.path(), target).unwrap();
            }
        }
    }

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    /// A guard with no live sessions, an hour from now so fresh files look old.
    fn later() -> Guard {
        Guard {
            now_ms: now_ms() + HOUR,
            ..Guard::default()
        }
    }

    fn all() -> Selection {
        Selection {
            older_than_ms: Some(0),
            ..Selection::default()
        }
    }

    #[test]
    fn only_session_data_has_the_right_shape() {
        let claude = |rel: &str| is_session_shape(&Agent::ClaudeCode, Path::new(rel), ID);
        assert!(claude(&format!("projects/-tmp-demo/{ID}.jsonl")));
        assert!(claude(&format!("projects/-tmp-demo/{ID}")));
        assert!(claude(&format!("file-history/{ID}")));
        assert!(claude(&format!("session-env/{ID}")));
        assert!(claude(&format!("debug/{ID}.txt")));
        assert!(!claude("projects/-tmp-demo/memory"));
        assert!(!claude("projects/-tmp-demo/memory/MEMORY.md"));
        assert!(!claude("settings.json"));
        assert!(!claude(".credentials.json"));
        assert!(!claude("projects/-tmp-demo/22222222.jsonl"), "another id");
        assert!(!claude(&format!("projects/../{ID}.jsonl")));
        assert!(!claude(&format!("projects/-tmp-demo/{ID}/subagents")));
        assert!(!claude(&format!("debug/{ID}")));
        assert!(!claude(&format!("plugins/{ID}")));
        assert!(!is_session_shape(
            &Agent::ClaudeCode,
            Path::new("projects/x/...jsonl"),
            ".."
        ));

        let codex = |rel: &str| is_session_shape(&Agent::Codex, Path::new(rel), "any");
        assert!(codex(
            "sessions/2026/09/30/rollout-2026-09-30T10-00-00-a.jsonl"
        ));
        assert!(codex("archived_sessions/rollout-2025-09-06-d.jsonl"));
        assert!(!codex("archived_sessions/2025/rollout-x.jsonl"));
        assert!(!codex("sessions/2026/09/30/notes.jsonl"));
        assert!(!codex("auth.json"));
        assert!(!codex("sqlite/state_5.sqlite"));
        assert!(!codex("memories/rollout-x.jsonl"));
        assert!(!is_session_shape(
            &Agent::GeminiCli,
            Path::new("sessions/rollout-x.jsonl"),
            "x"
        ));
    }

    #[test]
    fn selection_needs_ids_or_an_age() {
        let mut s = Session::new(Agent::Codex, "abc".into(), PathBuf::from("/x"));
        s.modified_ms = Some(1_000);
        s.cwd = Some(PathBuf::from("/work/app/sub"));
        let now = 1_000 + 5 * HOUR;
        assert!(!Selection::default().picks(&s, now), "empty picks nothing");
        let old = |ms| Selection {
            older_than_ms: Some(ms),
            ..Selection::default()
        };
        assert!(old(HOUR).picks(&s, now));
        assert!(!old(6 * HOUR).picks(&s, now));
        let by_id = Selection {
            ids: vec!["abc".into()],
            ..Selection::default()
        };
        assert!(by_id.picks(&s, now));
        assert!(!Selection {
            ids: vec!["abd".into()],
            ..Selection::default()
        }
        .picks(&s, now));
        assert!(Selection {
            project: Some(PathBuf::from("/work/app")),
            ..old(0)
        }
        .picks(&s, now));
        assert!(!Selection {
            project: Some(PathBuf::from("/work/other")),
            ..old(0)
        }
        .picks(&s, now));
        assert!(!Selection {
            agent: Some(Agent::ClaudeCode),
            ..old(0)
        }
        .picks(&s, now));
        s.modified_ms = None;
        assert!(!old(0).picks(&s, now), "unknown age is never old");
    }

    #[test]
    fn plan_refuses_live_recent_and_linked_sessions() {
        let tmp = Temp::new("plan");
        let root = tmp.0.join("claude");
        copy_dir(&fixture("claude"), &root);
        let scan = ClaudeCode::at(&root).sessions().unwrap();
        let roots = Roots {
            claude: Some(root.clone()),
            codex: None,
        };

        let plan = build_plan(&roots, &scan.sessions, &all(), &later());
        assert_eq!(plan.items().len(), 2, "{:?}", plan.refused());
        assert_eq!(plan.bytes(), scan.bytes());

        // Files written within the window are refused. (`fs::copy` keeps mtimes on
        // some systems, so "now" is placed just after the oldest file.)
        let oldest = scan
            .sessions
            .iter()
            .flat_map(|s| s.paths.iter().filter_map(|p| tree_modified_ms(p)))
            .min()
            .unwrap();
        let now = Guard {
            now_ms: oldest + 60_000,
            ..Guard::default()
        };
        let plan = build_plan(&roots, &scan.sessions, &all(), &now);
        assert!(plan.is_empty());
        assert!(plan
            .refused()
            .iter()
            .all(|r| matches!(r.reason, PruneRefusal::RecentlyWritten { .. })));

        // A running session with that id, or an unknown one in the same folder.
        let mut live = later();
        live.ids.insert((Agent::ClaudeCode, ID.into()));
        let plan = build_plan(&roots, &scan.sessions, &all(), &live);
        assert_eq!(plan.items().len(), 1);
        assert_eq!(plan.refused()[0].session_id, ID);
        assert_eq!(plan.refused()[0].reason, PruneRefusal::Live);
        let mut live = later();
        live.unknown
            .push((Agent::ClaudeCode, Some(PathBuf::from("/tmp/demo"))));
        let plan = build_plan(&roots, &scan.sessions, &all(), &live);
        assert_eq!(plan.refused().len(), 1);
        let mut live = later();
        live.unknown.push((Agent::ClaudeCode, None));
        assert!(build_plan(&roots, &scan.sessions, &all(), &live).is_empty());

        // A path outside the vendor directory, however it got into the list.
        let mut forged = scan.sessions.clone();
        forged[0].paths.push(tmp.0.join("elsewhere.txt"));
        fs::write(tmp.0.join("elsewhere.txt"), b"x").unwrap();
        let plan = build_plan(&roots, &forged, &all(), &later());
        assert!(plan
            .refused()
            .iter()
            .any(|r| matches!(r.reason, PruneRefusal::NotSessionData { .. })));
    }

    #[cfg(unix)]
    #[test]
    fn links_are_refused() {
        let tmp = Temp::new("link");
        let root = tmp.0.join("claude");
        let dir = root.join("projects/-tmp-x");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("{ID}.jsonl")), b"{}\n").unwrap();
        fs::create_dir_all(tmp.0.join("outside")).unwrap();
        std::os::unix::fs::symlink(tmp.0.join("outside"), dir.join(ID)).unwrap();
        let scan = ClaudeCode::at(&root).sessions().unwrap();
        let roots = Roots {
            claude: Some(root),
            codex: None,
        };
        let plan = build_plan(&roots, &scan.sessions, &all(), &later());
        assert!(plan.is_empty());
        assert!(matches!(
            plan.refused()[0].reason,
            PruneRefusal::Link { .. }
        ));
    }

    #[test]
    fn prune_archives_and_restore_puts_everything_back() {
        let tmp = Temp::new("roundtrip");
        let claude = tmp.0.join("claude");
        let codex = tmp.0.join("codex");
        copy_dir(&fixture("claude"), &claude);
        copy_dir(&fixture("codex"), &codex);
        let mut sessions = ClaudeCode::at(&claude).sessions().unwrap().sessions;
        sessions.extend(Codex::at(&codex).sessions().unwrap().sessions);
        let roots = Roots {
            claude: Some(claude.clone()),
            codex: Some(codex.clone()),
        };
        let archive = Archive::at(tmp.0.join("archive"));
        let transcript = claude.join(format!("projects/-tmp-demo/{ID}.jsonl"));
        let original = fs::read(&transcript).unwrap();

        let plan = build_plan(&roots, &sessions, &all(), &later());
        assert_eq!(plan.items().len(), sessions.len());
        let report = execute(&plan, &archive, &later());
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert!(report.refused.is_empty());
        assert_eq!(report.archived.len(), sessions.len());
        assert_eq!(report.bytes, plan.bytes());

        // Session data moved; memory, notes, and the index stayed.
        assert!(!transcript.exists());
        assert!(!claude.join(format!("file-history/{ID}")).exists());
        assert!(claude.join("projects/-tmp-demo/memory/MEMORY.md").is_file());
        assert!(codex.join("session_index.jsonl").is_file());
        assert!(codex.join("sessions/2026/09/30/notes.jsonl").is_file());

        let (batches, notes) = archive.batches();
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(batches.len(), 1);
        let batch = &batches[0];
        assert_eq!(Some(&batch.id), report.batch.as_ref());
        assert_eq!(batch.sessions.len(), sessions.len());
        assert!(batch.bytes >= report.bytes, "manifest included");
        let stored = archive
            .root()
            .join(&batch.id)
            .join(format!("claude-code/projects/-tmp-demo/{ID}.jsonl"));
        assert_eq!(fs::read(&stored).unwrap(), original);

        // Restore never overwrites: a session that came back stays archived.
        fs::write(&transcript, b"new").unwrap();
        let restored = archive.restore(&batch.id).unwrap();
        assert_eq!(restored.skipped.len(), 1);
        assert_eq!(restored.skipped[0].0, ID);
        assert_eq!(restored.restored.len(), sessions.len() - 1);
        assert_eq!(fs::read(&transcript).unwrap(), b"new");

        fs::remove_file(&transcript).unwrap();
        let restored = archive.restore(&batch.id).unwrap();
        assert_eq!(restored.restored, vec![ID.to_owned()]);
        assert_eq!(fs::read(&transcript).unwrap(), original);
        assert!(claude.join(format!("file-history/{ID}")).is_dir());
        assert!(archive.batches().0.is_empty(), "empty batch removed");
        assert_eq!(
            ClaudeCode::at(&claude).sessions().unwrap().sessions.len(),
            2
        );
    }

    #[test]
    fn execute_checks_again_before_moving() {
        let tmp = Temp::new("recheck");
        let root = tmp.0.join("claude");
        copy_dir(&fixture("claude"), &root);
        let scan = ClaudeCode::at(&root).sessions().unwrap();
        let roots = Roots {
            claude: Some(root.clone()),
            codex: None,
        };
        let plan = build_plan(&roots, &scan.sessions, &all(), &later());
        assert_eq!(plan.items().len(), 2);

        // Between the dry run and the move, one session started running again.
        let mut live = later();
        live.ids.insert((Agent::ClaudeCode, ID.into()));
        let archive = Archive::at(tmp.0.join("archive"));
        let report = execute(&plan, &archive, &live);
        assert_eq!(report.archived.len(), 1);
        assert_eq!(report.refused.len(), 1);
        assert_eq!(report.refused[0].reason, PruneRefusal::Live);
        assert!(root
            .join(format!("projects/-tmp-demo/{ID}.jsonl"))
            .is_file());
    }

    #[test]
    fn purge_only_removes_batches_inside_the_archive() {
        let tmp = Temp::new("purge");
        let archive = Archive::at(tmp.0.join("archive"));
        fs::create_dir_all(tmp.0.join("victim")).unwrap();
        for bad in ["", "..", "../victim", "1/2", "abc", "12-", "-1"] {
            assert!(
                matches!(archive.purge(bad), Err(Error::UnknownBatch(_))),
                "{bad:?}"
            );
        }
        // A batch-shaped directory without a manifest is not ours to delete.
        fs::create_dir_all(archive.root().join("123")).unwrap();
        assert!(archive.purge("123").is_err());
        assert!(archive.root().join("123").is_dir());

        let (id, dir) = archive.new_batch(456).unwrap();
        assert_eq!(id, "456");
        assert_eq!(archive.new_batch(456).unwrap().0, "456-1");
        write_manifest(
            &dir,
            &Batch {
                id: id.clone(),
                created_at_ms: 456,
                bytes: 0,
                sessions: Vec::new(),
            },
        )
        .unwrap();
        fs::write(dir.join("data"), b"12345").unwrap();
        assert!(archive.purge(&id).unwrap() >= 5);
        assert!(!dir.exists());
        assert!(tmp.0.join("victim").is_dir());
    }

    #[test]
    fn cross_device_copy_is_verified_and_removes_the_source() {
        let tmp = Temp::new("copy");
        let src = tmp.0.join("src");
        fs::create_dir_all(src.join("a/b")).unwrap();
        fs::write(src.join("a/b/f.txt"), b"hello").unwrap();
        fs::write(src.join("g.txt"), b"!").unwrap();
        let dst = tmp.0.join("dst");
        copy_then_remove(&src, &dst).unwrap();
        assert!(!src.exists());
        assert_eq!(fs::read(dst.join("a/b/f.txt")).unwrap(), b"hello");
        assert_eq!(count_bytes(&dst, 0).unwrap(), 6);

        // An existing destination is never replaced.
        fs::write(tmp.0.join("x"), b"x").unwrap();
        let err = move_path(&tmp.0.join("x"), &dst).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert!(tmp.0.join("x").is_file());
    }

    #[test]
    fn guard_reads_live_sessions() {
        let session = |agent: Agent, id: Option<&str>, cwd: Option<&str>| crate::LiveSession {
            agent,
            pid: 1,
            session_id: id.map(str::to_owned),
            title: None,
            cwd: cwd.map(PathBuf::from),
            status: crate::LiveStatus::Idle,
            status_since_ms: None,
            started_at_ms: None,
            entrypoint: None,
            transcript: None,
            process: yardmaster_core::ProcessTarget::default(),
            detached: Vec::new(),
            footprint: crate::Footprint::default(),
        };
        let live = LiveScan {
            sessions: vec![
                session(Agent::Codex, Some("child-thread"), None),
                session(Agent::ClaudeCode, None, Some("/work")),
                session(Agent::GeminiCli, None, None),
            ],
            ..LiveScan::default()
        };
        let guard = Guard::from_live(&live, 0);
        let rollout = [PathBuf::from("/c/rollout-2026-child-thread.jsonl")];
        assert!(
            guard.is_live(&Agent::Codex, "parent", None, &rollout),
            "folded child"
        );
        assert!(!guard.is_live(&Agent::Codex, "other", None, &[]));
        assert!(guard.is_live(&Agent::ClaudeCode, "x", Some(Path::new("/work")), &[]));
        assert!(!guard.is_live(&Agent::ClaudeCode, "x", Some(Path::new("/else")), &[]));
        assert!(guard.unknown.len() == 1, "other agents are not pruned");
    }
}
