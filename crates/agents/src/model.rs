//! Wire types shared by every vendor adapter.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use yardmaster_core::Agent;

/// Token counts summed over a session, normalised across vendors.
///
/// `input` never includes cached input (Codex reports cached tokens inside
/// `input_tokens`; the adapter subtracts them). `reasoning` is the part of `output`
/// spent on thinking, not an extra amount on top of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenTotals {
    /// Uncached input tokens.
    pub input: u64,
    /// Input tokens served from the prompt cache.
    pub cache_read: u64,
    /// Input tokens written to the prompt cache.
    pub cache_write: u64,
    /// Output tokens, reasoning included.
    pub output: u64,
    /// Of `output`, tokens spent on reasoning or thinking.
    pub reasoning: u64,
}

impl TokenTotals {
    /// Every token billed in some form: input, cache reads and writes, output.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.input
            .saturating_add(self.cache_read)
            .saturating_add(self.cache_write)
            .saturating_add(self.output)
    }

    /// Add `other` field by field.
    pub fn add(&mut self, other: &Self) {
        self.input = self.input.saturating_add(other.input);
        self.cache_read = self.cache_read.saturating_add(other.cache_read);
        self.cache_write = self.cache_write.saturating_add(other.cache_write);
        self.output = self.output.saturating_add(other.output);
        self.reasoning = self.reasoning.saturating_add(other.reasoning);
    }

    /// Field-by-field maximum. Used when a vendor repeats the usage of one message on
    /// several lines and later lines may carry larger (streamed) counts.
    #[must_use]
    pub fn max(self, other: Self) -> Self {
        Self {
            input: self.input.max(other.input),
            cache_read: self.cache_read.max(other.cache_read),
            cache_write: self.cache_write.max(other.cache_write),
            output: self.output.max(other.output),
            reasoning: self.reasoning.max(other.reasoning),
        }
    }
}

/// Length of a usage slot: 15 minutes, the smallest step of any UTC offset in use, so a
/// slot never straddles midnight in any time zone.
pub const USAGE_SLOT_MS: u64 = 15 * 60 * 1000;

/// Tokens one model used in one [`USAGE_SLOT_MS`] slot of a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageSlot {
    /// Start of the slot, milliseconds since the Unix epoch (a multiple of
    /// [`USAGE_SLOT_MS`]).
    pub start_ms: u64,
    /// The model that answered, when the vendor recorded it.
    pub model: Option<String>,
    /// Tokens used in the slot.
    pub tokens: TokenTotals,
}

/// Collects usage events into slots: one entry per slot and model, in time order.
#[derive(Debug, Default)]
pub(crate) struct SlotSink(BTreeMap<(u64, Option<String>), TokenTotals>);

impl SlotSink {
    /// Add `tokens` used at `at_ms` by `model`.
    pub(crate) fn add(&mut self, at_ms: u64, model: Option<&str>, tokens: &TokenTotals) {
        if tokens.total() == 0 {
            return;
        }
        let start = at_ms - at_ms % USAGE_SLOT_MS;
        self.0
            .entry((start, model.map(str::to_owned)))
            .or_default()
            .add(tokens);
    }

    /// Add every slot of `slots`.
    pub(crate) fn extend(&mut self, slots: Vec<UsageSlot>) {
        for slot in slots {
            self.0
                .entry((slot.start_ms, slot.model))
                .or_default()
                .add(&slot.tokens);
        }
    }

    pub(crate) fn into_slots(self) -> Vec<UsageSlot> {
        self.0
            .into_iter()
            .map(|((start_ms, model), tokens)| UsageSlot {
                start_ms,
                model,
                tokens,
            })
            .collect()
    }
}

/// A plan-limit snapshot: Codex's as last reported in a rollout, Claude Code's as last
/// read from one of [`LimitSource`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RateLimits {
    /// When it was reported, milliseconds since the Unix epoch.
    pub at_ms: u64,
    /// `plus`, `pro`, `Max 5x`, … when reported.
    pub plan: Option<String>,
    /// The limit windows, shortest first.
    pub windows: Vec<RateWindow>,
    /// Where Claude Code's reading came from; `None` for Codex (its own files).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<LimitSource>,
    /// Limit resets the vendor granted and the user has not spent, when it reports
    /// them (Claude's OAuth and web answers, ChatGPT's reset credits for Codex).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets: Option<ResetCredits>,
}

/// Free limit resets on hand: "Reset for free" in Claude's settings, reset credits in
/// ChatGPT's. Counts and dates only; a grant's or credit's id is a redemption handle
/// and is never read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResetCredits {
    /// Resets that can be used now.
    pub available: u32,
    /// When the soonest of them expires, milliseconds since the Unix epoch; `None`
    /// when none expires.
    pub next_expiry_ms: Option<u64>,
    /// How many expire at that soonest time.
    pub expiring: u32,
}

impl ResetCredits {
    /// The inventory from each available reset's expiry (`None`: never expires), or
    /// `None` when there are none.
    #[must_use]
    pub fn from_expiries(expiries: &[Option<u64>]) -> Option<Self> {
        if expiries.is_empty() {
            return None;
        }
        let next = expiries.iter().flatten().min().copied();
        let expiring = next.map_or(0, |n| {
            u32::try_from(expiries.iter().filter(|e| **e == Some(n)).count()).unwrap_or(u32::MAX)
        });
        Some(Self {
            available: u32::try_from(expiries.len()).unwrap_or(u32::MAX),
            next_expiry_ms: next,
            expiring,
        })
    }
}

/// Where a Claude Code limits reading came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LimitSource {
    /// Claude Code's statusLine command handed it over (`limits relay`).
    Relay,
    /// Anthropic's OAuth usage endpoint, with Claude Code's sign-in.
    Oauth,
    /// claude.ai's (or cursor.com's) usage endpoint, with the user's session cookie.
    Web,
    /// Claude Code's `/usage` screen. Percentages and reset times only.
    Cli,
}

impl LimitSource {
    /// `Status line`, `OAuth`, `Web`, `CLI`.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Relay => "Status line",
            Self::Oauth => "OAuth",
            Self::Web => "Web",
            Self::Cli => "CLI",
        }
    }
}

/// One rate-limit window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RateWindow {
    /// Percent of the window used, 0–100.
    pub used_percent: f64,
    /// Window length in minutes (300 = five hours, 10080 = a week), when reported.
    pub window_minutes: Option<u64>,
    /// When the window resets, milliseconds since the Unix epoch, when reported.
    pub resets_at_ms: Option<u64>,
    /// The models a weekly window is limited to (`Sonnet`, `Opus`); `None` for a window
    /// over every model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
}

impl RateWindow {
    /// The window's use at `now_ms`: 0 once its reset time has passed, since any use
    /// after the reset would have brought a newer reading.
    #[must_use]
    pub fn used_at(&self, now_ms: u64) -> f64 {
        if self.resets_at_ms.is_some_and(|at| at <= now_ms) {
            0.0
        } else {
            self.used_percent
        }
    }
}

/// One conversation with an agent, including the subagents it spawned.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Session {
    /// Which agent wrote it.
    pub agent: Agent,
    /// The vendor's session id (a UUID for both Claude Code and Codex).
    pub id: String,
    /// User-set title, else the vendor's generated title.
    pub title: Option<String>,
    /// The first thing the user typed, injected context removed, on one line and cut
    /// to [`crate::transcript::FIRST_PROMPT_CHARS`].
    #[serde(default)]
    pub first_prompt: Option<String>,
    /// Working directory the session ran in (the latest one if it moved).
    pub cwd: Option<PathBuf>,
    /// Git branch recorded by the agent (the latest one).
    pub git_branch: Option<String>,
    /// Agent version that last wrote the transcript.
    pub agent_version: Option<String>,
    /// Models that answered, sorted, without vendor placeholders.
    pub models: Vec<String>,
    /// First timestamp in the transcript, RFC 3339 as written by the vendor.
    pub started_at: Option<String>,
    /// Latest timestamp in the transcript, RFC 3339 as written by the vendor.
    pub last_activity_at: Option<String>,
    /// Transcript modification time, milliseconds since the Unix epoch.
    pub modified_ms: Option<u64>,
    /// Prompts the user sent (Claude Code) or turns started (Codex).
    pub turns: u32,
    /// Tokens consumed by the session and its subagents.
    pub tokens: TokenTotals,
    /// Subagent transcripts folded into this session.
    pub subagents: u32,
    /// True for a standalone subagent transcript whose parent is unknown.
    pub subagent: bool,
    /// Moved to the vendor's archive (Codex `archived_sessions`).
    pub archived: bool,
    /// Every file or directory on disk that belongs to this session, transcript first.
    pub paths: Vec<PathBuf>,
    /// Total size of [`Session::paths`] in bytes; for a session kept in a database
    /// ([`Session::store`]), the size of its rows.
    pub bytes: u64,
    /// The database that holds the session when it has no files of its own (OpenCode's
    /// `opencode.db`). [`Session::paths`] is then empty, and Reclaim leaves it alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub store: Option<PathBuf>,
    /// Lines that could not be parsed (usually a line still being written).
    pub skipped_lines: u32,
    /// Tokens per 15-minute slot and model, in time order; they add up to
    /// [`Session::tokens`]. Not serialised: [`crate::usage`] reports them.
    #[serde(skip)]
    pub usage: Vec<UsageSlot>,
    /// The newest Codex rate-limit snapshot in this transcript. Not serialised.
    #[serde(skip)]
    pub rate_limits: Option<RateLimits>,
}

impl Session {
    /// An empty session for `agent` stored at `transcript`.
    #[must_use]
    pub fn new(agent: Agent, id: String, transcript: PathBuf) -> Self {
        Self {
            agent,
            id,
            title: None,
            first_prompt: None,
            cwd: None,
            git_branch: None,
            agent_version: None,
            models: Vec::new(),
            started_at: None,
            last_activity_at: None,
            modified_ms: None,
            turns: 0,
            tokens: TokenTotals::default(),
            subagents: 0,
            subagent: false,
            archived: false,
            paths: vec![transcript],
            bytes: 0,
            store: None,
            skipped_lines: 0,
            usage: Vec::new(),
            rate_limits: None,
        }
    }

    /// An empty session for `agent` kept in the database `store` rather than in files
    /// of its own: no [`Session::paths`], so no transcript file.
    #[must_use]
    pub fn in_store(agent: Agent, id: String, store: PathBuf) -> Self {
        let mut session = Self::new(agent, id, PathBuf::new());
        session.paths.clear();
        session.store = Some(store);
        session
    }

    /// The transcript file (always the first entry of [`Session::paths`]).
    #[must_use]
    pub fn transcript(&self) -> Option<&PathBuf> {
        self.paths.first()
    }

    /// Record a timestamp: the first one seen starts the session, the greatest one is
    /// the last activity. RFC 3339 strings in UTC compare correctly as text.
    pub fn saw_timestamp(&mut self, ts: &str) {
        if ts.is_empty() {
            return;
        }
        if self.started_at.is_none() {
            self.started_at = Some(ts.to_owned());
        }
        if self
            .last_activity_at
            .as_deref()
            .is_none_or(|last| ts > last)
        {
            self.last_activity_at = Some(ts.to_owned());
        }
    }

    /// Fold a subagent's transcript into this session.
    pub fn absorb(&mut self, child: Session) {
        self.subagents = self.subagents.saturating_add(1 + child.subagents);
        self.tokens.add(&child.tokens);
        if !child.usage.is_empty() {
            let mut sink = SlotSink::default();
            sink.extend(std::mem::take(&mut self.usage));
            sink.extend(child.usage);
            self.usage = sink.into_slots();
        }
        if child.rate_limits.as_ref().map(|r| r.at_ms) > self.rate_limits.as_ref().map(|r| r.at_ms)
        {
            self.rate_limits = child.rate_limits;
        }
        self.bytes = self.bytes.saturating_add(child.bytes);
        self.skipped_lines = self.skipped_lines.saturating_add(child.skipped_lines);
        self.paths.extend(child.paths);
        for model in child.models {
            if !self.models.contains(&model) {
                self.models.push(model);
            }
        }
        self.models.sort();
        if child.last_activity_at > self.last_activity_at {
            self.last_activity_at = child.last_activity_at;
        }
        if child.modified_ms > self.modified_ms {
            self.modified_ms = child.modified_ms;
        }
    }
}

/// The result of scanning one or more vendors.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Scan {
    /// Sessions found, newest first.
    pub sessions: Vec<Session>,
    /// Problems worth telling the user about (unreadable files, skipped lines).
    pub notes: Vec<String>,
}

impl Scan {
    /// Append another scan's sessions and notes.
    pub fn extend(&mut self, other: Scan) {
        self.sessions.extend(other.sessions);
        self.notes.extend(other.notes);
    }

    /// Keep one session per agent and id: the newest after [`Self::sort_newest_first`].
    /// One vendor can read several folders (Antigravity's app, CLI, and IDE), and a
    /// conversation copied between them must not count twice.
    pub fn dedup_sessions(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.sessions
            .retain(|s| seen.insert((s.agent.clone(), s.id.clone())));
    }

    /// Sort by modification time, newest first; ties broken by id for stable output.
    pub fn sort_newest_first(&mut self) {
        self.sessions.sort_by(|a, b| {
            b.modified_ms
                .cmp(&a.modified_ms)
                .then_with(|| a.id.cmp(&b.id))
        });
    }

    /// Total bytes on disk across all sessions.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.sessions
            .iter()
            .fold(0u64, |acc, s| acc.saturating_add(s.bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_track_first_and_latest() {
        let mut s = Session::new(Agent::Codex, "a".into(), PathBuf::from("x"));
        s.saw_timestamp("2026-01-02T00:00:00.000Z");
        s.saw_timestamp("2026-01-01T00:00:00.000Z");
        s.saw_timestamp("2026-01-03T00:00:00.000Z");
        s.saw_timestamp("");
        assert_eq!(s.started_at.as_deref(), Some("2026-01-02T00:00:00.000Z"));
        assert_eq!(
            s.last_activity_at.as_deref(),
            Some("2026-01-03T00:00:00.000Z")
        );
    }

    #[test]
    fn absorb_folds_child_into_parent() {
        let mut parent = Session::new(Agent::Codex, "p".into(), PathBuf::from("p"));
        parent.bytes = 10;
        parent.models = vec!["b".into()];
        parent.tokens.input = 5;
        let mut child = Session::new(Agent::Codex, "c".into(), PathBuf::from("c"));
        child.bytes = 3;
        child.models = vec!["a".into(), "b".into()];
        child.tokens.input = 2;
        child.modified_ms = Some(9);
        let mut sink = SlotSink::default();
        sink.add(USAGE_SLOT_MS + 5, Some("m"), &child.tokens);
        child.usage = sink.into_slots();
        let mut sink = SlotSink::default();
        sink.add(USAGE_SLOT_MS + 9, Some("m"), &parent.tokens);
        sink.add(1, None, &parent.tokens);
        parent.usage = sink.into_slots();
        parent.absorb(child);
        assert_eq!(parent.bytes, 13);
        assert_eq!(parent.subagents, 1);
        assert_eq!(parent.models, vec!["a".to_owned(), "b".to_owned()]);
        assert_eq!(parent.tokens.input, 7);
        assert_eq!(parent.paths.len(), 2);
        assert_eq!(parent.modified_ms, Some(9));
        assert_eq!(parent.usage.len(), 2);
        assert_eq!(parent.usage[0].start_ms, 0);
        assert_eq!(parent.usage[1].start_ms, USAGE_SLOT_MS);
        assert_eq!(parent.usage[1].tokens.input, 7);
    }

    #[test]
    fn dedup_keeps_the_newest_per_agent_and_id() {
        let at = |agent: Agent, id: &str, ms: u64| {
            let mut s = Session::new(agent, id.into(), PathBuf::from(format!("{id}-{ms}")));
            s.modified_ms = Some(ms);
            s
        };
        let mut scan = Scan {
            sessions: vec![
                at(Agent::Antigravity, "x", 1),
                at(Agent::Antigravity, "x", 5),
                at(Agent::Codex, "x", 2),
            ],
            notes: Vec::new(),
        };
        scan.sort_newest_first();
        scan.dedup_sessions();
        let kept: Vec<_> = scan
            .sessions
            .iter()
            .map(|s| (s.agent.clone(), s.modified_ms))
            .collect();
        assert_eq!(
            kept,
            vec![(Agent::Antigravity, Some(5)), (Agent::Codex, Some(2))]
        );
    }

    #[test]
    fn token_total_and_max() {
        let a = TokenTotals {
            input: 1,
            cache_read: 2,
            cache_write: 3,
            output: 4,
            reasoning: 1,
        };
        assert_eq!(a.total(), 10);
        let b = TokenTotals {
            output: 9,
            ..TokenTotals::default()
        };
        assert_eq!(a.max(b).output, 9);
        assert_eq!(a.max(b).input, 1);
    }
}
