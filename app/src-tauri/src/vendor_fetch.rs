//! Cursor's plan usage, ChatGPT's reset credits for Codex, and Gemini's quota (from the
//! Gemini app while it is open, from its bundled `agy` CLI while it is closed, one
//! switch for both, and from gemini.google.com), each asked for only when Settings →
//! Limits turn it on (all off by default): one worker thread that owns the fetchers (their 429
//! holds), wakes on the limits refresh cadence, a settings change, or Refresh, and
//! never blocks the poll loop. Readings land under
//! `data_dir()/limits`, where the poll loop's `all_limits` picks them up.
//!
//! Turning a source off removes its stored reading, so nothing asked for earlier
//! lingers in the popover.

use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use yardmaster_agents::codex_resets::{forget_resets, CodexResetsFetcher};
use yardmaster_agents::cursor_limits::{
    app_state_found, forget_reading, has_cookie, CursorLimitsFetcher, CursorRequest,
};
use yardmaster_agents::gemini_agy::find_agy;
use yardmaster_agents::gemini_limits::{
    self, app_running, hub_dir, CliSetup, GeminiLimitsFetcher, GeminiRequest,
};
use yardmaster_core::config::{AppSettings, CursorLimitsSource};

use crate::poller::{now_ms, Shared};

/// Cursor asks cursor.com at most this often in the background.
const CURSOR_FLOOR: Duration = Duration::from_secs(5 * 60);
/// Reset credits change rarely: at most every half hour in the background.
const RESETS_FLOOR: Duration = Duration::from_secs(30 * 60);
/// The open Gemini app answers on this machine: at most every five minutes.
const GEMINI_LOCAL_FLOOR: Duration = Duration::from_secs(5 * 60);
/// gemini.google.com at most every quarter hour in the background.
const GEMINI_WEB_FLOOR: Duration = Duration::from_secs(15 * 60);
/// `agy` starts a whole agent for one answer: at most every quarter hour in the
/// background, and only while the Gemini app is closed.
const GEMINI_CLI_FLOOR: Duration = Duration::from_secs(15 * 60);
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
    /// Google's Gemini app (Antigravity) has its folder here.
    pub gemini_app_found: bool,
    /// The Gemini app's agent server is running (its hub file is there).
    pub gemini_app_running: bool,
    /// A gemini.google.com cookie is saved.
    pub gemini_cookie_saved: bool,
    /// The Gemini app source's fetch.
    pub gemini_local: SideFetch,
    /// The gemini.google.com source's fetch.
    pub gemini_web: SideFetch,
    /// The `agy` CLI that ships with the Gemini app was found.
    pub gemini_cli_found: bool,
    /// The agy source's fetch.
    pub gemini_cli: SideFetch,
    /// Where `agy` was found, for the Connect CLI steps.
    pub gemini_agy_path: Option<String>,
    /// Why the last agy run could not read the quota and the user can fix it; cleared
    /// when agy or the app answers, or the source is turned off.
    pub gemini_cli_setup: Option<CliSetup>,
}

/// Which vendor a Refresh is for: a card's own button asks only its vendor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vendor {
    /// Cursor's plan usage (and its token counts).
    Cursor,
    /// Gemini's quota (app, agy, web).
    Gemini,
    /// ChatGPT's reset credits for Codex.
    CodexResets,
}

impl Vendor {
    /// The vendor a limits card's agent id stands for (`cursor`, `gemini-cli`,
    /// `antigravity`, `codex`); `None` for any other id.
    #[must_use]
    pub fn of_agent(id: &str) -> Option<Self> {
        match id {
            "cursor" => Some(Self::Cursor),
            "gemini-cli" | "gemini" | "antigravity" => Some(Self::Gemini),
            "codex" => Some(Self::CodexResets),
            _ => None,
        }
    }
}

/// A pending wake per vendor: `Some(true)` for a user's Refresh, `Some(false)` for any
/// other wake (a settings change, opening the app).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Wake {
    cursor: Option<bool>,
    gemini: Option<bool>,
    resets: Option<bool>,
}

impl Wake {
    fn is_empty(self) -> bool {
        self == Self::default()
    }

    fn add(&mut self, vendor: Option<Vendor>, user_action: bool) {
        let mark = |slot: &mut Option<bool>| *slot = Some(slot.unwrap_or(false) || user_action);
        match vendor {
            Some(Vendor::Cursor) => mark(&mut self.cursor),
            Some(Vendor::Gemini) => mark(&mut self.gemini),
            Some(Vendor::CodexResets) => mark(&mut self.resets),
            None => {
                mark(&mut self.cursor);
                mark(&mut self.gemini);
                mark(&mut self.resets);
            }
        }
    }
}

/// Wakes the worker, for every vendor or for one.
#[derive(Debug, Default)]
pub struct VendorFetch {
    status: Mutex<VendorFetchStatus>,
    wake: Mutex<Wake>,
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
        self.request_for(None, user_action);
    }

    /// Fetch `vendor` (every vendor when `None`) if it is turned on; `user_action`
    /// marks a click.
    pub fn request_for(&self, vendor: Option<Vendor>, user_action: bool) {
        let mut wake = self.wake.lock().unwrap_or_else(PoisonError::into_inner);
        wake.add(vendor, user_action);
        self.signal.notify_one();
    }

    /// The user opened Yardmaster: when Cursor waits on the Keychain, fetch as if they
    /// had clicked Refresh, so the "On click" read happens while they are looking.
    pub fn request_if_waiting(&self) {
        if self.status().cursor.needs_click {
            self.request_for(Some(Vendor::Cursor), true);
        }
    }

    fn wait(&self, timeout: Duration) -> Wake {
        let wake = self.wake.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut wake, _) = self
            .signal
            .wait_timeout_while(wake, timeout, |w| w.is_empty())
            .unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut *wake)
    }

    fn update(&self, f: impl FnOnce(&mut VendorFetchStatus)) {
        f(&mut self.status.lock().unwrap_or_else(PoisonError::into_inner));
    }
}

/// Start the worker. Returns immediately.
pub fn spawn(shared: Arc<Shared>) {
    let builder = thread::Builder::new().name("yardmaster-vendor-limits".into());
    if let Err(e) = builder.spawn(move || run(&shared)) {
        eprintln!("yardmaster: could not start the vendor limits worker: {e}");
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

/// Which Gemini sources to ask on this pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct GeminiAsk {
    local: bool,
    web: bool,
    cli: bool,
}

/// One Gemini fetch of the sources `request` asks, each one's row marked as refreshing.
fn fetch_gemini(shared: &Shared, gemini: &mut GeminiLimitsFetcher, request: &GeminiRequest) {
    let fetch = shared.vendor_fetch();
    fetch.update(|s| {
        s.gemini_local.refreshing = request.local;
        s.gemini_web.refreshing = request.web;
        s.gemini_cli.refreshing = request.cli;
    });
    shared.limits_changed();
    let report = gemini.fetch(request);
    let now = now_ms();
    fetch.update(|s| {
        if request.local {
            s.gemini_local.refreshing = false;
            if !request.cli && report.local_error.is_none() {
                // The app answered: nothing is left to set up.
                s.gemini_cli_setup = None;
            }
            s.gemini_local.error = report.local_error;
            s.gemini_local.checked_ms = Some(now);
        }
        if request.web {
            s.gemini_web.refreshing = false;
            s.gemini_web.error = report.web_error;
            s.gemini_web.checked_ms = Some(now);
        }
        if request.cli {
            s.gemini_cli.refreshing = false;
            s.gemini_cli.error = report.cli_error;
            s.gemini_cli_setup = report.cli_setup;
            s.gemini_cli.checked_ms = Some(now);
        }
    });
    shared.limits_changed();
}

/// After the Gemini settings change: drop the windows of a source turned off and
/// reset its row. Returns the sources just turned on, to ask at once. The app's server
/// and agy share one switch (`old` and the result are `(agent, web)`).
fn gemini_setting_changed(
    shared: &Shared,
    old: Option<(bool, bool)>,
    app: &AppSettings,
    data_dir: Option<&Path>,
) -> GeminiAsk {
    let (agent, web) = gemini_setting(app);
    if old == Some((agent, web)) {
        return GeminiAsk::default();
    }
    if let Some(d) = data_dir {
        let _ = gemini_limits::keep_sources(d, agent, web);
    }
    shared.vendor_fetch().update(|s| {
        if !agent {
            s.gemini_local = SideFetch::default();
            s.gemini_cli = SideFetch::default();
            s.gemini_cli_setup = None;
        }
        if !web {
            s.gemini_web = SideFetch::default();
        }
    });
    let (old_agent, old_web) = old.unwrap_or((false, false));
    // Which of the two agent routes runs is `gemini_ask`'s call (open or closed).
    GeminiAsk {
        local: agent && !old_agent,
        web: web && !old_web,
        cli: agent && !old_agent,
    }
}

/// What Settings and the Gemini row need to know about Gemini's sources.
fn gemini_flags(
    s: &mut VendorFetchStatus,
    app: &AppSettings,
    antigravity: Option<&Path>,
    data_dir: Option<&Path>,
    agy: Option<&Path>,
) {
    let agent = app.gemini_local_limits || app.gemini_cli_limits;
    s.gemini_cli_found = agy.is_some();
    s.gemini_agy_path = agy.map(|p| p.display().to_string());
    s.gemini_cli.enabled = agent;
    s.gemini_app_found = antigravity.is_some_and(Path::is_dir);
    s.gemini_app_running = antigravity.is_some_and(|r| app_running(&hub_dir(r)));
    s.gemini_cookie_saved = data_dir.is_some_and(gemini_limits::has_cookie);
    s.gemini_local.enabled = agent;
    s.gemini_web.enabled = app.gemini_web_limits;
}

/// One fetch of Codex's reset credits, with the row marked as refreshing.
fn fetch_resets(
    shared: &Shared,
    resets: &mut CodexResetsFetcher,
    codex_root: Option<&Path>,
    data_dir: &Path,
) {
    let fetch = shared.vendor_fetch();
    let Some(root) = codex_root else {
        fetch.update(|s| {
            s.codex_resets.error = Some("Codex's folder was not found.".to_owned());
        });
        return;
    };
    fetch.update(|s| s.codex_resets.refreshing = true);
    shared.limits_changed();
    let report = resets.fetch(root, data_dir, now_ms());
    fetch.update(|s| {
        s.codex_resets.refreshing = false;
        s.codex_resets.error = report.error;
        s.codex_resets.checked_ms = Some(now_ms());
    });
    shared.limits_changed();
}

/// Which Gemini switches are on (the agent quota covers the app and agy).
#[derive(Debug, Clone, Copy)]
struct GeminiOn {
    agent: bool,
    web: bool,
}

/// Whether each source's background cadence (and floor) has come round.
#[derive(Debug, Clone, Copy)]
struct GeminiDue {
    local: bool,
    web: bool,
    cli: bool,
}

/// Which Gemini sources to ask on this pass. The app's server only while the app is
/// open (a timer, any wake, or a forced ask); `agy` only while it is closed (its
/// floor, a click, or a forced ask). The app being closed is a normal state.
fn gemini_ask(
    on: GeminiOn,
    app_open: bool,
    wake: Option<bool>,
    force: GeminiAsk,
    due: GeminiDue,
) -> GeminiAsk {
    GeminiAsk {
        local: on.agent && app_open && (force.local || wake.is_some() || due.local),
        web: on.web && (force.web || wake.is_some() || due.web),
        cli: on.agent && !app_open && (force.cli || wake == Some(true) || due.cli),
    }
}

/// Gemini's fetcher and when each source was last asked.
#[derive(Default)]
struct GeminiWorker {
    fetcher: GeminiLimitsFetcher,
    last_local: Option<Instant>,
    last_web: Option<Instant>,
    last_cli: Option<Instant>,
}

impl GeminiWorker {
    /// Ask whichever source is on and due (or forced, or woken), once.
    #[allow(clippy::too_many_arguments)] // the worker's per-pass facts, passed as they are
    fn tick(
        &mut self,
        shared: &Shared,
        app: &AppSettings,
        data_dir: &Path,
        hub: Option<&Path>,
        agy: Option<&Path>,
        wake: Option<bool>,
        force: GeminiAsk,
    ) {
        let interval = app.limits_refresh.seconds();
        let ask = gemini_ask(
            GeminiOn {
                agent: app.gemini_local_limits || app.gemini_cli_limits,
                web: app.gemini_web_limits,
            },
            hub.is_some_and(app_running),
            wake,
            force,
            GeminiDue {
                local: due(self.last_local, interval, GEMINI_LOCAL_FLOOR),
                web: due(self.last_web, interval, GEMINI_WEB_FLOOR),
                cli: due(self.last_cli, interval, GEMINI_CLI_FLOOR),
            },
        );
        if ask == GeminiAsk::default() {
            return;
        }
        if ask.local {
            self.last_local = Some(Instant::now());
        }
        if ask.web {
            self.last_web = Some(Instant::now());
        }
        if ask.cli {
            self.last_cli = Some(Instant::now());
        }
        fetch_gemini(
            shared,
            &mut self.fetcher,
            &GeminiRequest {
                local: ask.local,
                web: ask.web,
                cli: ask.cli,
                agy: agy.map(Path::to_path_buf),
                data_dir: data_dir.to_path_buf(),
                hub_dir: hub.map(Path::to_path_buf),
                now_ms: now_ms(),
            },
        );
    }
}

/// Gemini's two switches: the agent quota (the app's server and agy share it) and web.
fn gemini_setting(app: &AppSettings) -> (bool, bool) {
    (
        app.gemini_local_limits || app.gemini_cli_limits,
        app.gemini_web_limits,
    )
}

/// A fetch turned off: its stored reading and its row go.
fn turned_off<R>(
    fetch: &VendorFetch,
    data_dir: Option<&Path>,
    forget: impl FnOnce(&Path) -> R,
    row: impl FnOnce(&mut VendorFetchStatus) -> &mut SideFetch,
) {
    if let Some(d) = data_dir {
        let _ = forget(d);
    }
    fetch.update(|s| *row(s) = SideFetch::default());
}

/// Where each fetch's files are on this pass.
struct Places<'a> {
    data_dir: Option<&'a Path>,
    codex_root: Option<&'a Path>,
    user_dir: Option<&'a Path>,
    antigravity: Option<&'a Path>,
    agy: Option<&'a Path>,
}

/// What Settings and the rows need to know about each fetch, refreshed every pass.
fn update_flags(fetch: &VendorFetch, app: &AppSettings, at: &Places<'_>) {
    fetch.update(|s| {
        s.cursor_source = app.cursor_limits_source;
        s.cursor.enabled = app.cursor_limits_source != CursorLimitsSource::Off;
        s.cursor_app_found = at.user_dir.is_some_and(app_state_found);
        s.cursor_cookie_saved = at.data_dir.is_some_and(has_cookie);
        s.cursor_keychain =
            cfg!(target_os = "macos") && app.cursor_limits_source == CursorLimitsSource::App;
        s.codex_resets.enabled = app.codex_resets;
        s.codex_signed_in = at.codex_root.is_some_and(|r| r.join("auth.json").is_file());
        gemini_flags(s, app, at.antigravity, at.data_dir, at.agy);
    });
}

fn run(shared: &Shared) {
    let fetch = shared.vendor_fetch();
    let mut cursor = CursorLimitsFetcher::new();
    let mut resets = CodexResetsFetcher::new();
    let mut gemini = GeminiWorker::default();
    let mut last_cursor: Option<Instant> = None;
    let mut last_resets: Option<Instant> = None;
    let mut setting: Option<(CursorLimitsSource, bool, (bool, bool))> = None;
    loop {
        let app = shared.config().app;
        let data_dir = yardmaster_core::config::data_dir();
        let codex_root = yardmaster_agents::paths::codex_root();
        let user_dir = yardmaster_agents::paths::cursor_user_dir();
        let antigravity = yardmaster_agents::paths::antigravity_root();
        let agy = yardmaster_agents::paths::home().and_then(|h| find_agy(&h));
        let now_setting = (
            app.cursor_limits_source,
            app.codex_resets,
            gemini_setting(&app),
        );
        // A changed setting fetches at once (even under Manual); one turned off drops
        // its stored reading.
        let mut force_cursor = false;
        let mut force_resets = false;
        let mut force_gemini = GeminiAsk::default();
        if setting != Some(now_setting) {
            let (old_cursor, old_resets, old_gemini) =
                setting.map_or((None, None, None), |(c, r, g)| (Some(c), Some(r), Some(g)));
            force_gemini = gemini_setting_changed(shared, old_gemini, &app, data_dir.as_deref());
            if old_cursor != Some(app.cursor_limits_source) {
                last_cursor = None;
                force_cursor = app.cursor_limits_source != CursorLimitsSource::Off;
                if app.cursor_limits_source == CursorLimitsSource::Off {
                    turned_off(fetch, data_dir.as_deref(), forget_reading, |s| {
                        &mut s.cursor
                    });
                }
            }
            if old_resets != Some(app.codex_resets) {
                last_resets = None;
                force_resets = app.codex_resets;
                if !app.codex_resets {
                    turned_off(fetch, data_dir.as_deref(), forget_resets, |s| {
                        &mut s.codex_resets
                    });
                }
            }
            setting = Some(now_setting);
            shared.limits_changed();
        }
        update_flags(
            fetch,
            &app,
            &Places {
                data_dir: data_dir.as_deref(),
                codex_root: codex_root.as_deref(),
                user_dir: user_dir.as_deref(),
                antigravity: antigravity.as_deref(),
                agy: agy.as_deref(),
            },
        );
        let wake = if force_cursor || force_resets || force_gemini != GeminiAsk::default() {
            Wake::default()
        } else {
            fetch.wait(TICK)
        };
        let interval = app.limits_refresh.seconds();
        let Some(data_dir) = data_dir else {
            continue;
        };
        if app.cursor_limits_source != CursorLimitsSource::Off
            && (force_cursor || wake.cursor.is_some() || due(last_cursor, interval, CURSOR_FLOOR))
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
                    user_action: force_cursor || wake.cursor == Some(true),
                },
            );
        }
        gemini.tick(
            shared,
            &app,
            &data_dir,
            antigravity.as_deref().map(hub_dir).as_deref(),
            agy.as_deref(),
            wake.gemini,
            force_gemini,
        );
        if app.codex_resets
            && (force_resets || wake.resets.is_some() || due(last_resets, interval, RESETS_FLOOR))
        {
            last_resets = Some(Instant::now());
            fetch_resets(shared, &mut resets, codex_root.as_deref(), &data_dir);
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
    fn gemini_asks_the_app_only_while_open_and_agy_only_while_closed() {
        let on = GeminiOn {
            agent: true,
            web: false,
        };
        let none = GeminiAsk::default();
        let due = GeminiDue {
            local: true,
            web: true,
            cli: true,
        };
        let idle = GeminiDue {
            local: false,
            web: false,
            cli: false,
        };
        // Open: the timer asks the app, never agy.
        let open = gemini_ask(on, true, None, none, due);
        assert_eq!((open.local, open.cli), (true, false));
        // Closed: the timer runs agy, never the app.
        let closed = gemini_ask(on, false, None, none, due);
        assert_eq!((closed.local, closed.cli), (false, true));
        // Nothing due and no wake: nothing.
        assert_eq!(gemini_ask(on, false, None, none, idle), none);
        assert_eq!(gemini_ask(on, true, None, none, idle), none);
        // A click asks whichever applies.
        let click_open = gemini_ask(on, true, Some(true), none, idle);
        assert_eq!((click_open.local, click_open.cli), (true, false));
        let click_closed = gemini_ask(on, false, Some(true), none, idle);
        assert_eq!((click_closed.local, click_closed.cli), (false, true));
        // A plain wake while closed does not start agy.
        assert_eq!(gemini_ask(on, false, Some(false), none, idle), none);
        // A forced ask (switch just turned on) works on either side.
        let force = GeminiAsk {
            local: true,
            web: false,
            cli: true,
        };
        assert!(gemini_ask(on, false, None, force, idle).cli);
        assert!(gemini_ask(on, true, None, force, idle).local);
        // Off: nothing at all.
        let off = GeminiOn {
            agent: false,
            web: false,
        };
        assert_eq!(gemini_ask(off, false, Some(true), force, due), none);
    }

    #[test]
    fn either_old_gemini_switch_turns_the_agent_quota_on() {
        let mut app = AppSettings::default();
        assert_eq!(gemini_setting(&app), (false, false));
        app.gemini_cli_limits = true;
        assert_eq!(gemini_setting(&app), (true, false));
        app.gemini_cli_limits = false;
        app.gemini_local_limits = true;
        assert_eq!(gemini_setting(&app), (true, false));
    }

    #[test]
    fn a_click_outranks_a_settings_wake() {
        let f = VendorFetch::default();
        f.request(false);
        f.request(true);
        let all = Wake {
            cursor: Some(true),
            gemini: Some(true),
            resets: Some(true),
        };
        assert_eq!(f.wait(Duration::from_millis(1)), all);
        assert!(f.wait(Duration::from_millis(1)).is_empty());
    }

    /// A card's Refresh asks only its own vendor; a click stays a click only there.
    #[test]
    fn a_card_refresh_wakes_only_its_vendor() {
        let f = VendorFetch::default();
        f.request_for(Some(Vendor::Cursor), true);
        let w = f.wait(Duration::from_millis(1));
        assert_eq!(w.cursor, Some(true));
        assert_eq!(w.gemini, None);
        assert_eq!(w.resets, None);
        f.request_for(Some(Vendor::Gemini), false);
        f.request_for(Some(Vendor::Cursor), true);
        let w = f.wait(Duration::from_millis(1));
        assert_eq!(
            (w.cursor, w.gemini, w.resets),
            (Some(true), Some(false), None)
        );
        assert_eq!(Vendor::of_agent("antigravity"), Some(Vendor::Gemini));
        assert_eq!(Vendor::of_agent("gemini-cli"), Some(Vendor::Gemini));
        assert_eq!(Vendor::of_agent("cursor"), Some(Vendor::Cursor));
        assert_eq!(Vendor::of_agent("codex"), Some(Vendor::CodexResets));
        assert_eq!(Vendor::of_agent("claude-code"), None);
    }
}
