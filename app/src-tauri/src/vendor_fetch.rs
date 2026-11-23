//! Cursor's plan usage and ChatGPT's reset credits for Codex, each asked for only when
//! Settings → Limits turn it on (both off by default): one worker thread that owns
//! both fetchers (their 429 holds), wakes on the limits refresh cadence, a settings
//! change, or Refresh, and never blocks the poll loop. Readings land under
//! `data_dir()/limits`, where the poll loop's `all_limits` picks them up.
//!
//! Turning a source off removes its stored reading, so nothing asked for earlier
//! lingers in the popover.

use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use yardmaster_agents::codex_resets::{forget_resets, CodexResetsFetcher};
use yardmaster_agents::cursor_limits::{
    app_state_found, forget_reading, has_cookie, CursorLimitsFetcher, CursorRequest,
};
use yardmaster_core::config::CursorLimitsSource;

use crate::poller::{now_ms, Shared};

/// Cursor asks cursor.com at most this often in the background.
const CURSOR_FLOOR: Duration = Duration::from_secs(5 * 60);
/// Reset credits change rarely: at most every half hour in the background.
const RESETS_FLOOR: Duration = Duration::from_secs(30 * 60);
/// How often the worker checks whether a fetch is due.
const TICK: Duration = Duration::from_secs(5);

/// One optional fetch's state, for its row in the Limits tab and for Settings. Never
/// carries a token or a cookie.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SideFetch {
    /// Settings turn it on.
    pub enabled: bool,
    /// True while a fetch runs.
    pub refreshing: bool,
    /// Why the last fetch gave no reading.
    pub error: Option<String>,
    /// The fetch waits for a click (or the app being opened) to read the Keychain.
    pub needs_click: bool,
    /// When the last fetch finished, milliseconds since the Unix epoch.
    pub checked_ms: Option<u64>,
}

/// What the worker last did and what each fetch can use.
#[derive(Debug, Clone, Default, Serialize)]
#[allow(clippy::struct_excessive_bools)] // a status for the UI: each flag is an independent fact
pub struct VendorFetchStatus {
    /// Cursor's source setting in force.
    pub cursor_source: CursorLimitsSource,
    /// Cursor's state database exists (the App source can look for a sign-in).
    pub cursor_app_found: bool,
    /// A cursor.com cookie is saved (Cookie source).
    pub cursor_cookie_saved: bool,
    /// The App source may need the Keychain (macOS), so the Keychain setting applies.
    pub cursor_keychain: bool,
    /// Cursor's fetch.
    pub cursor: SideFetch,
    /// Codex keeps a sign-in file (`auth.json`) the reset credits can use.
    pub codex_signed_in: bool,
    /// The reset credits' fetch.
    pub codex_resets: SideFetch,
}

/// Wakes the worker: `true` for a user's Refresh.
#[derive(Debug, Default)]
pub struct VendorFetch {
    status: Mutex<VendorFetchStatus>,
    wake: Mutex<Option<bool>>,
    signal: Condvar,
}

impl VendorFetch {
    /// The latest status.
    pub fn status(&self) -> VendorFetchStatus {
        self.status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Fetch whatever is turned on now; `user_action` marks a click.
    pub fn request(&self, user_action: bool) {
        let mut wake = self.wake.lock().unwrap_or_else(PoisonError::into_inner);
        *wake = Some(wake.unwrap_or(false) || user_action);
        self.signal.notify_one();
    }

    /// The user opened Yardmaster: when Cursor waits on the Keychain, fetch as if they
    /// had clicked Refresh, so the "On click" read happens while they are looking.
    pub fn request_if_waiting(&self) {
        if self.status().cursor.needs_click {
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

    fn update(&self, f: impl FnOnce(&mut VendorFetchStatus)) {
        f(&mut self.status.lock().unwrap_or_else(PoisonError::into_inner));
    }
}

/// Start the worker. Returns immediately.
pub fn spawn(shared: Arc<Shared>) {
    let builder = thread::Builder::new().name("yardmaster-vendor-limits".into());
    if let Err(e) = builder.spawn(move || run(&shared)) {
        eprintln!("yardmaster: could not start the Cursor and Codex limits worker: {e}");
    }
}

/// True when a background fetch is due: never under Manual, else once the cadence
/// (but at least `floor`) has passed since the last one.
fn due(last: Option<Instant>, interval_secs: Option<u64>, floor: Duration) -> bool {
    interval_secs
        .is_some_and(|s| last.is_none_or(|t| t.elapsed() >= Duration::from_secs(s).max(floor)))
}

/// One Cursor fetch, with the card marked as refreshing while it runs.
fn fetch_cursor(shared: &Shared, cursor: &mut CursorLimitsFetcher, request: &CursorRequest) {
    let fetch = shared.vendor_fetch();
    fetch.update(|s| s.cursor.refreshing = true);
    shared.limits_changed();
    let report = cursor.fetch(request);
    fetch.update(|s| {
        s.cursor.refreshing = false;
        s.cursor.needs_click = report.needs_click();
        // Waiting on the Keychain is not a failure; the card says so without an error.
        s.cursor.error = if s.cursor.needs_click {
            None
        } else {
            report.error
        };
        s.cursor.checked_ms = Some(now_ms());
    });
    shared.limits_changed();
}

fn run(shared: &Shared) {
    let fetch = shared.vendor_fetch();
    let mut cursor = CursorLimitsFetcher::new();
    let mut resets = CodexResetsFetcher::new();
    let mut last_cursor: Option<Instant> = None;
    let mut last_resets: Option<Instant> = None;
    let mut setting: Option<(CursorLimitsSource, bool)> = None;
    loop {
        let app = shared.config().app;
        let data_dir = yardmaster_core::config::data_dir();
        let codex_root = yardmaster_agents::paths::codex_root();
        let user_dir = yardmaster_agents::paths::cursor_user_dir();
        let now_setting = (app.cursor_limits_source, app.codex_resets);
        // A changed setting fetches at once (even under Manual); one turned off drops
        // its stored reading.
        let mut force_cursor = false;
        let mut force_resets = false;
        if setting != Some(now_setting) {
            let (old_cursor, old_resets) =
                setting.map_or((None, None), |(c, r)| (Some(c), Some(r)));
            if old_cursor != Some(app.cursor_limits_source) {
                last_cursor = None;
                force_cursor = app.cursor_limits_source != CursorLimitsSource::Off;
                if app.cursor_limits_source == CursorLimitsSource::Off {
                    if let Some(d) = data_dir.as_deref() {
                        let _ = forget_reading(d);
                    }
                    fetch.update(|s| s.cursor = SideFetch::default());
                }
            }
            if old_resets != Some(app.codex_resets) {
                last_resets = None;
                force_resets = app.codex_resets;
                if !app.codex_resets {
                    if let Some(d) = data_dir.as_deref() {
                        let _ = forget_resets(d);
                    }
                    fetch.update(|s| s.codex_resets = SideFetch::default());
                }
            }
            setting = Some(now_setting);
            shared.limits_changed();
        }
        fetch.update(|s| {
            s.cursor_source = app.cursor_limits_source;
            s.cursor.enabled = app.cursor_limits_source != CursorLimitsSource::Off;
            s.cursor_app_found = user_dir.as_deref().is_some_and(app_state_found);
            s.cursor_cookie_saved = data_dir.as_deref().is_some_and(has_cookie);
            s.cursor_keychain =
                cfg!(target_os = "macos") && app.cursor_limits_source == CursorLimitsSource::App;
            s.codex_resets.enabled = app.codex_resets;
            s.codex_signed_in = codex_root
                .as_deref()
                .is_some_and(|r| r.join("auth.json").is_file());
        });
        let wake = if force_cursor || force_resets {
            None
        } else {
            fetch.wait(TICK)
        };
        let interval = app.limits_refresh.seconds();
        let Some(data_dir) = data_dir else {
            continue;
        };
        if app.cursor_limits_source != CursorLimitsSource::Off
            && (force_cursor || wake.is_some() || due(last_cursor, interval, CURSOR_FLOOR))
        {
            last_cursor = Some(Instant::now());
            fetch_cursor(
                shared,
                &mut cursor,
                &CursorRequest {
                    source: app.cursor_limits_source,
                    data_dir: data_dir.clone(),
                    user_dir: user_dir.clone(),
                    now_ms: now_ms(),
                    keychain: app.keychain_access,
                    // Picking the source in Settings is a click too.
                    user_action: force_cursor || wake == Some(true),
                },
            );
        }
        if app.codex_resets
            && (force_resets || wake.is_some() || due(last_resets, interval, RESETS_FLOOR))
        {
            last_resets = Some(Instant::now());
            let Some(root) = codex_root else {
                fetch.update(|s| {
                    s.codex_resets.error = Some("Codex's folder was not found.".to_owned());
                });
                continue;
            };
            fetch.update(|s| s.codex_resets.refreshing = true);
            shared.limits_changed();
            let report = resets.fetch(&root, &data_dir, now_ms());
            fetch.update(|s| {
                s.codex_resets.refreshing = false;
                s.codex_resets.error = report.error;
                s.codex_resets.checked_ms = Some(now_ms());
            });
            shared.limits_changed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_fetches_keep_their_floor_and_manual_never_runs() {
        assert!(!due(None, None, CURSOR_FLOOR));
        assert!(due(None, Some(60), CURSOR_FLOOR));
        // A one-minute cadence still waits five minutes between Cursor fetches.
        assert!(!due(Some(Instant::now()), Some(60), CURSOR_FLOOR));
    }

    #[test]
    fn a_click_outranks_a_settings_wake() {
        let f = VendorFetch::default();
        f.request(false);
        f.request(true);
        assert_eq!(f.wait(Duration::from_millis(1)), Some(true));
        assert_eq!(f.wait(Duration::from_millis(1)), None);
    }
}
