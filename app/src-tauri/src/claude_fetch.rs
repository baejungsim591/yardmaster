//! Claude Code's plan limits from the source the user picked (Settings → Limits): one
//! worker thread that owns the [`ClaudeLimitsFetcher`] (its in-memory token, 429 hold
//! and CLI throttle), wakes on the chosen cadence or on Refresh, and never blocks the
//! poll loop. The reading lands in the same file the status-line relay writes; the
//! poll loop picks it up and emits the limits.
//!
//! The source order and the on-click Keychain read follow CodexBar (MIT,
//! steipete/CodexBar), adapted; see `notes/reference-study-codexbar-claude.md`.

use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use yardmaster_agents::claude_limits::{
    claude_command_found, has_credentials_file, has_session_key, Attempt, ClaudeLimitsFetcher,
    ClaudeSetup, FetchRequest,
};
use yardmaster_agents::LimitSource;
use yardmaster_core::config::{ClaudeLimitsSource, KeychainAccess};

use crate::poller::{now_ms, Shared};

/// What the Claude limits worker last did, and what it can use. Sent with Claude
/// Code's limits and to Settings; it never carries a token or a key.
// Independent flags the UI reads one by one; an enum would not fit them.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Default, Serialize)]
pub struct ClaudeFetchStatus {
    /// The source setting in force.
    pub source: ClaudeLimitsSource,
    /// True while a fetch runs.
    pub refreshing: bool,
    /// Why the last fetch gave no reading.
    pub error: Option<String>,
    /// Each source the last fetch tried.
    pub attempts: Vec<Attempt>,
    /// True when OAuth waits for a click (or the app being opened) to read the Keychain.
    pub needs_click: bool,
    /// When the last fetch finished, milliseconds since the Unix epoch.
    pub checked_ms: Option<u64>,
    /// A claude.ai session key is saved (Web source).
    pub session_key_saved: bool,
    /// The `claude` command was found (CLI source).
    pub cli_found: bool,
    /// Claude Code keeps its sign-in in a file Yardmaster can read without asking.
    pub credentials_file: bool,
    /// The sign-in lives in the macOS Keychain, so the Keychain setting applies.
    pub keychain: bool,
    /// An OAuth token is held in memory (read after a click).
    pub token_held: bool,
    /// Set when no source answered and Claude Code needs the user to sign in.
    pub setup: Option<ClaudeSetup>,
}

/// Wakes the worker: `Some(true)` for a user's Refresh, `Some(false)` after a setting
/// changed.
#[derive(Debug, Default)]
pub struct ClaudeFetch {
    status: Mutex<ClaudeFetchStatus>,
    wake: Mutex<Option<bool>>,
    signal: Condvar,
}

impl ClaudeFetch {
    /// The latest status.
    pub fn status(&self) -> ClaudeFetchStatus {
        self.status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Fetch now. `user_action` marks a click (it may read the Keychain and runs the
    /// CLI regardless of its 15-minute floor).
    pub fn request(&self, user_action: bool) {
        let mut wake = self.wake.lock().unwrap_or_else(PoisonError::into_inner);
        *wake = Some(wake.unwrap_or(false) || user_action);
        self.signal.notify_one();
    }

    /// The user opened Yardmaster: when OAuth waits on the Keychain, fetch as if they
    /// had clicked Refresh, so the "On click" read happens while they are looking.
    pub fn request_if_waiting(&self) {
        if self.status().needs_click {
            self.request(true);
        }
    }

    fn wait(&self, timeout: Duration) -> Option<bool> {
        let wake = self.wake.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut wake, _) = self
            .signal
            .wait_timeout_while(wake, timeout, |w| w.is_none())
            .unwrap_or_else(PoisonError::into_inner);
        wake.take()
    }

    fn update(&self, f: impl FnOnce(&mut ClaudeFetchStatus)) {
        f(&mut self.status.lock().unwrap_or_else(PoisonError::into_inner));
    }
}

/// While the status line keeps the reading fresh, an active source still runs this
/// often in the background (the CLI's own 15-minute floor matches it).
const ACTIVE_FLOOR: Duration =
    Duration::from_millis(yardmaster_agents::claude_limits::CLI_BACKGROUND_MS);
/// How often the worker checks whether a fetch is due.
const TICK: Duration = Duration::from_secs(5);

/// Start the worker. Returns immediately.
pub fn spawn(shared: Arc<Shared>) {
    let builder = thread::Builder::new().name("yardmaster-claude-limits".into());
    if let Err(e) = builder.spawn(move || run(&shared)) {
        eprintln!("yardmaster: could not start the Claude limits worker: {e}");
    }
}

fn run(shared: &Shared) {
    let fetch = shared.claude_fetch();
    let mut fetcher = ClaudeLimitsFetcher::new();
    let mut last: Option<Instant> = None;
    let mut last_active: Option<Instant> = None;
    let mut setting: Option<(ClaudeLimitsSource, KeychainAccess)> = None;
    loop {
        let app = shared.config().app;
        let now_setting = (app.claude_limits_source, app.keychain_access);
        if setting != Some(now_setting) {
            // A new source or Keychain policy starts from nothing held.
            fetcher.forget_token();
            if setting.is_some() {
                last = None;
            }
            setting = Some(now_setting);
        }
        refresh_setup(fetch, &fetcher, app.claude_limits_source);
        let wake = fetch.wait(TICK);
        let user_action = wake == Some(true);
        let due = wake.is_some()
            || app
                .limits_refresh
                .seconds()
                .is_some_and(|s| last.is_none_or(|t| t.elapsed() >= Duration::from_secs(s)));
        if !due {
            continue;
        }
        last = Some(Instant::now());
        if app.claude_limits_source == ClaudeLimitsSource::Off {
            fetch.update(|s| {
                s.error = None;
                s.attempts.clear();
                s.needs_click = false;
                s.setup = None;
            });
            shared.limits_changed();
            continue;
        }
        let Some(data_dir) = yardmaster_core::config::data_dir() else {
            fetch.update(|s| s.error = Some("No data folder to keep the reading in.".to_owned()));
            shared.limits_changed();
            continue;
        };
        // A fresh status-line reading spares the background a fetch, but not for long:
        // only an active source reads a model's own weekly limit and the free resets.
        if !user_action
            && relay_is_fresh(&data_dir, app.limits_refresh.seconds())
            && last_active.is_some_and(|t| t.elapsed() < ACTIVE_FLOOR)
        {
            continue;
        }
        last_active = Some(Instant::now());
        fetch.update(|s| s.refreshing = true);
        shared.limits_changed();
        let report = fetcher.fetch(&FetchRequest {
            source: app.claude_limits_source,
            keychain: app.keychain_access,
            user_action,
            data_dir,
            claude_root: yardmaster_agents::paths::claude_root(),
            claude_desktop_dir: yardmaster_agents::paths::claude_desktop_dir(),
            home: yardmaster_agents::paths::home(),
            config_dir_set: std::env::var_os("CLAUDE_CONFIG_DIR").is_some(),
            now_ms: now_ms(),
        });
        fetch.update(|s| {
            s.refreshing = false;
            // Waiting on the Keychain or showing a calm Sign-in guide is not a red failure.
            s.error =
                if (report.needs_click && report.attempts.is_empty()) || report.setup.is_some() {
                    None
                } else {
                    report.error()
                };
            s.needs_click = report.needs_click;
            s.setup = report.setup;
            s.attempts = report.attempts;
            s.checked_ms = Some(now_ms());
            s.token_held = fetcher.has_token();
        });
        shared.limits_changed();
    }
}

/// Sets `CLAUDE_CONFIG_DIR` from Settings → Limits when the process has none and the saved
/// folder exists (a leading `~` expands to the home folder). Must run before any thread
/// starts: `set_var` is only sound in a single-threaded process.
pub fn apply_config_dir_setting() {
    if std::env::var_os("CLAUDE_CONFIG_DIR").is_some_and(|v| !v.is_empty()) {
        return;
    }
    let Ok(config) = yardmaster_core::Config::load() else {
        return;
    };
    let saved = config.app.claude_config_dir.unwrap_or_default();
    if let Some(dir) = resolve_config_dir(
        &saved,
        yardmaster_agents::paths::home().as_deref(),
        std::path::Path::is_dir,
    ) {
        std::env::set_var("CLAUDE_CONFIG_DIR", dir);
    }
}

/// The folder a saved setting names: `~` expanded, and only when `exists` agrees.
fn resolve_config_dir(
    saved: &str,
    home: Option<&std::path::Path>,
    exists: impl Fn(&std::path::Path) -> bool,
) -> Option<std::path::PathBuf> {
    let saved = saved.trim();
    if saved.is_empty() {
        return None;
    }
    let path = match saved.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            home?.join(rest.trim_start_matches(['/', '\\']))
        }
        _ => std::path::PathBuf::from(saved),
    };
    // A relative folder would resolve against wherever the app was started from.
    (path.has_root() && exists(&path)).then_some(path)
}

/// What each source could use right now, for Settings and the hints.
fn refresh_setup(fetch: &ClaudeFetch, fetcher: &ClaudeLimitsFetcher, source: ClaudeLimitsSource) {
    let data_dir = yardmaster_core::config::data_dir();
    let home = yardmaster_agents::paths::home();
    let credentials_file = yardmaster_agents::paths::claude_root()
        .as_deref()
        .is_some_and(has_credentials_file);
    fetch.update(|s| {
        s.source = source;
        s.session_key_saved = data_dir.as_deref().is_some_and(has_session_key);
        s.cli_found = home.as_deref().is_some_and(claude_command_found);
        s.credentials_file = credentials_file;
        s.keychain = cfg!(target_os = "macos") && !credentials_file;
        s.token_held = fetcher.has_token();
    });
}

/// True when the status line handed over a reading within the refresh interval: no
/// need to ask anyone else in the background.
fn relay_is_fresh(data_dir: &std::path::Path, interval_secs: Option<u64>) -> bool {
    let Some(secs) = interval_secs else {
        return false;
    };
    yardmaster_agents::claude_limits(data_dir).is_some_and(|r| {
        r.source.unwrap_or(LimitSource::Relay) == LimitSource::Relay
            && now_ms().saturating_sub(r.at_ms) < secs * 1000
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_saved_folder_expands_tilde_and_must_exist() {
        let home = std::path::Path::new("/h");
        let yes = |_: &std::path::Path| true;
        assert_eq!(
            resolve_config_dir(" ~/.cl ", Some(home), yes),
            Some(home.join(".cl"))
        );
        assert_eq!(resolve_config_dir("relative/dir", Some(home), yes), None);
        assert_eq!(resolve_config_dir("/x/y", None, yes), Some("/x/y".into()));
        assert_eq!(resolve_config_dir("", Some(home), yes), None);
        assert_eq!(resolve_config_dir("~/a", None, yes), None);
        assert_eq!(resolve_config_dir("/x", Some(home), |_| false), None);
    }

    #[test]
    fn a_click_outranks_a_settings_wake() {
        let f = ClaudeFetch::default();
        f.request(false);
        f.request(true);
        f.request(false);
        assert_eq!(f.wait(Duration::from_millis(1)), Some(true));
        assert_eq!(f.wait(Duration::from_millis(1)), None);
    }
}
