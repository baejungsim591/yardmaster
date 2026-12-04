//! Reclaim in the background, while the app runs: one growth point a day, the
//! Reclaim notices, and auto clean.
//!
//! One worker thread wakes every few minutes. It:
//! - checks free space on the home volume and, when it falls under
//!   `AppSettings::low_space_gb`, sends one notice (again only after it rose 2 GB above
//!   the limit), when the user allows it (off by default); a click opens Reclaim;
//! - runs auto clean when it is on and due (`Weekly`: a week after the last run, or a
//!   week after the mode was turned on when there is no run yet; `LowSpace`: free space
//!   under the limit, no run in the last day, and the last run's Trash batch emptied,
//!   because everything goes to the Trash and free space only rises once it is emptied).
//!   Auto clean is a Quick clean of the safe targets the user ticked:
//!   `plan_clean_with_threads` with `Selection::Safe` (two walker threads), then
//!   `clean_safely`, the same dry run and checks as a click, so
//!   nothing outside the safe class, nothing in use, and nothing written in the last 10
//!   minutes moves, and everything goes to the Trash. The run is recorded in
//!   `data_dir()/reclaim/auto-clean.json` (time, counts, bytes, the Trash batch id;
//!   never a path); the notice carries a size and a count only. The moment Weekly was
//!   turned on is kept in `auto-armed.json` beside it. The cached report drops what
//!   moved and its targets are measured again, as after a click;
//! - measures dev data in the background as `AppSettings::reclaim_scan` asks (`Launch`:
//!   once per run; `Daily` / `Every6Hours`: when the report on hand, saved by the last
//!   run or measured since, is that old), two walker threads; the first check comes 30 s
//!   after launch when a scan is due then, else after 2 minutes;
//! - records today's growth point when there is none yet, from a scan measured today
//!   (the cached one, or a background scan with two walker threads when the cache is
//!   from an earlier day; at most one such forced scan a day). Under `Off` it never
//!   scans for this: the point comes from the next scan the user starts;
//! - hands the cached report and the history to [`crate::reclaim_notify`] for the
//!   worth-cleaning and fast-growth notices (both off by default; neither scans).
//!
//! Every scan the app makes also records its day's point ([`record_history`]).

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use yardmaster_core::config::{AppSettings, AutoClean, ReclaimScan};
use yardmaster_space::history::{History, Point};
use yardmaster_space::{
    catalog, clean_safely, plan_clean_with_threads, Cleaned, Env, Selection, SpaceReport, Trash,
};

use crate::poller::{self, now_ms, Notice, Shared};
use crate::reclaim_notify;
use crate::sessions::size_label;
use crate::space_cache::SpaceCache;

/// Event sent after auto clean moved something; Reclaim reloads.
pub const EVENT_CHANGED: &str = "reclaim://changed";
/// A week, ms.
pub const WEEK_MS: u64 = 7 * DAY_MS;
const DAY_MS: u64 = 24 * 60 * 60 * 1000;
const GB: u64 = 1 << 30;
/// Free space must rise this far above the limit before the low-space notice re-arms.
const REARM_BYTES: u64 = 2 * GB;
/// How often the worker checks.
const TICK: Duration = Duration::from_secs(5 * 60);
/// Nothing runs this soon after launch: the app and the machine settle first.
const STARTUP_DELAY: Duration = Duration::from_secs(2 * 60);
/// The first check when a background scan is due at launch (the saved report is old).
const DUE_DELAY: Duration = Duration::from_secs(30);
/// `ReclaimScan::Every6Hours`, ms.
const SIX_HOURS_MS: u64 = 6 * 60 * 60 * 1000;
/// Walker threads for a background scan.
const BACKGROUND_THREADS: usize = 2;
/// The record of the last auto clean, in the Reclaim state folder.
const AUTO_FILE: &str = "auto-clean.json";
/// When Weekly auto clean was turned on, so its first run comes a week later.
const ARMED_FILE: &str = "auto-armed.json";

/// The last auto clean: when, and how much moved. No paths.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoRun {
    /// When it ran, Unix ms.
    pub at_ms: u64,
    /// Items moved to the Trash.
    pub moved: usize,
    /// Bytes moved.
    pub bytes: u64,
    /// Items that stayed (in use, written recently, gone, …).
    pub refused: usize,
    /// The Trash batch the run moved into (`<ms>-<pid>-<n>`, not a path); `None` when
    /// nothing moved or in a record from before this field.
    #[serde(default)]
    pub batch: Option<String>,
}

/// When Weekly was turned on with no run on record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Armed {
    armed_ms: u64,
}

fn load_armed(state: &Path) -> Option<u64> {
    let text = fs::read_to_string(state.join(ARMED_FILE)).ok()?;
    serde_json::from_str::<Armed>(&text)
        .ok()
        .map(|a| a.armed_ms)
}

fn save_armed(state: &Path, armed_ms: u64) -> io::Result<()> {
    fs::create_dir_all(state)?;
    let text = serde_json::to_string(&Armed { armed_ms }).map_err(io::Error::other)?;
    let tmp = state.join(format!(".{ARMED_FILE}.{}.tmp", std::process::id()));
    fs::write(&tmp, text)?;
    fs::rename(&tmp, state.join(ARMED_FILE)).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// Forget the armed time (Yardmaster's own state file), so turning Weekly on again
/// starts a new week.
fn clear_armed(state: &Path) {
    let _ = fs::remove_file(state.join(ARMED_FILE));
}

/// The Reclaim state folder, `data_dir()/reclaim`.
fn state_dir() -> Option<PathBuf> {
    Some(yardmaster_core::config::data_dir()?.join("reclaim"))
}

/// The last auto clean on record in `state`.
#[must_use]
pub fn load_last(state: &Path) -> Option<AutoRun> {
    let text = fs::read_to_string(state.join(AUTO_FILE)).ok()?;
    serde_json::from_str(&text).ok()
}

/// The last auto clean on record, from the default location.
#[must_use]
pub fn last_run() -> Option<AutoRun> {
    load_last(&state_dir()?)
}

fn save_last(state: &Path, run: &AutoRun) -> io::Result<()> {
    fs::create_dir_all(state)?;
    let text = serde_json::to_string(run).map_err(io::Error::other)?;
    let tmp = state.join(format!(".{AUTO_FILE}.{}.tmp", std::process::id()));
    let mut file = fs::File::create(&tmp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, state.join(AUTO_FILE)).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// The local day of `ms`, `YYYY-MM-DD`.
fn local_day(ms: u64) -> String {
    yardmaster_agents::usage::local_format(ms, "%Y-%m-%d")
}

/// Keep `report` as its day's growth point. Errors are logged, never shown: history is
/// a picture, not a duty.
pub fn record_history(report: &SpaceReport) {
    let Some(history) = History::default_location() else {
        return;
    };
    let point = Point::of(report, &local_day(report.measured_at_ms));
    if let Err(e) = history.record(point) {
        eprintln!("yardmaster: reclaim history: {e}");
    }
}

/// Start the worker. Returns immediately. First the cache takes the last run's scan
/// (`data_dir()/reclaim/last-scan.json`) and saves every new one there.
pub fn spawn(app: AppHandle, shared: Arc<Shared>, cache: SpaceCache) {
    if let Some(path) = state_dir().map(|s| s.join(yardmaster_space::snapshot::FILE)) {
        let settings = shared.config().app;
        if let Some(env) = yardmaster_agents::reclaim::reclaim_env(&settings) {
            cache.load_saved(&path, &catalog(&env));
        }
        cache.save_to(path);
    }
    let builder = thread::Builder::new().name("yardmaster-reclaim".into());
    if let Err(e) = builder.spawn(move || run(&app, &shared, &cache)) {
        eprintln!("yardmaster: could not start the reclaim worker: {e}");
    }
}

/// What the worker remembers between ticks.
#[derive(Debug, Default)]
struct Memory {
    /// The low-space notice went out and has not re-armed.
    low_notified: bool,
    /// The last auto clean attempt, so a record that cannot be written does not make
    /// it run every tick.
    attempted: Option<u64>,
    /// The day a scan was forced for the growth point, so a point that cannot be
    /// recorded does not start a scan every tick.
    forced_day: Option<String>,
    /// A scheduled background scan ran in this run (`ReclaimScan::Launch` runs one).
    scanned: bool,
}

fn run(app: &AppHandle, shared: &Shared, cache: &SpaceCache) {
    let mode = shared.config().app.reclaim_scan;
    let due = scan_due(mode, cache.measured_at_ms(), false, now_ms());
    thread::sleep(if due { DUE_DELAY } else { STARTUP_DELAY });
    let mut memory = Memory::default();
    loop {
        tick(app, shared, cache, &mut memory);
        thread::sleep(TICK);
    }
}

fn tick(app: &AppHandle, shared: &Shared, cache: &SpaceCache, memory: &mut Memory) {
    let settings = shared.config().app;
    let (Some(env), Some(state)) = (
        yardmaster_agents::reclaim::reclaim_env(&settings),
        state_dir(),
    ) else {
        return;
    };
    let free = yardmaster_space::disk::disk_for(&env.home).map(|d| d.available);
    let limit = u64::from(settings.low_space_gb) * GB;

    if let Some(free) = free {
        let (send, notified) =
            low_space(memory.low_notified, free, limit, settings.notify_low_space);
        memory.low_notified = notified;
        if send {
            let safe = cache
                .cached()
                .map(|r| r.frees_of(yardmaster_space::Class::Safe));
            let overview = crate::dashboard::reclaim_request(None, &[]);
            reclaim_notify::send(app, &low_space_notice(free, safe), overview);
        }
    }

    let last_run = load_last(&state);
    let last = last_run.as_ref().map(|r| r.at_ms).max(memory.attempted);
    let armed = if settings.auto_clean == AutoClean::Weekly {
        match (last, load_armed(&state)) {
            (None, None) => {
                // Turned on just now: the first run comes a week from here.
                if let Err(e) = save_armed(&state, now_ms()) {
                    eprintln!("yardmaster: auto clean armed time: {e}");
                }
                Some(now_ms())
            }
            (_, armed) => armed,
        }
    } else {
        clear_armed(&state);
        None
    };
    let trash_pending = settings.auto_clean == AutoClean::LowSpace
        && last_run
            .as_ref()
            .and_then(|r| r.batch.as_deref())
            .is_some_and(|id| {
                Trash::default_location().is_some_and(|t| batch_in_trash(&t.batches().0, id))
            });
    if auto_due(&settings, last, armed, free, limit, trash_pending, now_ms()) {
        memory.attempted = Some(now_ms());
        if let Some((run, moved)) = auto_clean(&settings, &env) {
            if let Err(e) = save_last(&state, &run) {
                eprintln!("yardmaster: auto clean record: {e}");
            }
            if run.moved > 0 {
                cache.patch(&moved, yardmaster_space::disk::disk_for(&env.home).as_ref());
                poller::notify(app, &auto_notice(&run));
                if let Err(e) = app.emit(EVENT_CHANGED, ()) {
                    eprintln!("yardmaster: emit {EVENT_CHANGED} failed: {e}");
                }
                cache.refresh(&env, &catalog(&env), BACKGROUND_THREADS);
            }
        }
    }

    if scan_due(
        settings.reclaim_scan,
        cache.measured_at_ms(),
        memory.scanned,
        now_ms(),
    ) {
        memory.scanned = true;
        let targets = catalog(&env);
        let report = cache.get_with(&env, &targets, true, now_ms(), BACKGROUND_THREADS);
        record_history(&report);
    }

    let today = local_day(now_ms());
    let history = History::new(&state);
    let cached_day = cache.cached().map(|r| local_day(r.measured_at_ms));
    let points = history.load();
    let scan = history_scan(
        &today,
        points.last().map(|p| p.day.as_str()),
        cached_day.as_deref(),
        memory.forced_day.as_deref(),
    );
    if scan != HistoryScan::No && settings.reclaim_scan != ReclaimScan::Off {
        let force = scan == HistoryScan::Fresh;
        if force {
            memory.forced_day = Some(today);
        }
        let targets = catalog(&env);
        let report = cache.get_with(&env, &targets, force, now_ms(), BACKGROUND_THREADS);
        record_history(&report);
    }

    // The settings may have changed during a scan; the toggles in force now decide.
    let settings = shared.config().app;
    let report = cache.current();
    reclaim_notify::check(
        app,
        report.as_deref(),
        &settings,
        &env,
        &state,
        &local_day(now_ms()),
    );
}

/// Whether the scheduled background scan is due at `now_ms`: never under `Off`; once per
/// run under `Launch`; under `Daily` and `Every6Hours` when nothing is measured or the
/// report on hand (`measured_ms`) is that old. A time in the future (the clock moved
/// back) counts as long ago.
fn scan_due(mode: ReclaimScan, measured_ms: Option<u64>, scanned: bool, now_ms: u64) -> bool {
    let older = |gap: u64| measured_ms.is_none_or(|m| m > now_ms || now_ms - m >= gap);
    match mode {
        ReclaimScan::Off => false,
        ReclaimScan::Launch => !scanned,
        ReclaimScan::Daily => older(DAY_MS),
        ReclaimScan::Every6Hours => older(SIX_HOURS_MS),
    }
}

/// What the worker does for today's growth point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HistoryScan {
    /// Today already has a point.
    No,
    /// Take the cached report (or a scan when it is old): it was measured today.
    Cached,
    /// The cached report is from an earlier day: measure again.
    Fresh,
}

/// Whether today needs a point and where it comes from. A report measured on an
/// earlier day would stamp the point with that day and leave today empty until the
/// cache expires, so it forces one scan, at most once a day (`forced_day`).
fn history_scan(
    today: &str,
    last_point_day: Option<&str>,
    cached_day: Option<&str>,
    forced_day: Option<&str>,
) -> HistoryScan {
    if last_point_day == Some(today) {
        HistoryScan::No
    } else if cached_day.is_some_and(|d| d != today) && forced_day != Some(today) {
        HistoryScan::Fresh
    } else {
        HistoryScan::Cached
    }
}

/// Whether the Trash batch `id` still holds anything.
fn batch_in_trash(batches: &[yardmaster_space::TrashBatch], id: &str) -> bool {
    batches.iter().any(|b| b.id == id && b.bytes_in_trash > 0)
}

/// Whether to send the notice now and the new "notified" flag: once when free space is
/// under `limit`, re-armed only after it rose [`REARM_BYTES`] above it. The flag is set
/// only when a notice goes out (`enabled`), so turning notices on while space is low
/// still notifies once.
fn low_space(notified: bool, free: u64, limit: u64, enabled: bool) -> (bool, bool) {
    if free < limit {
        if enabled && !notified {
            (true, true)
        } else {
            (false, notified)
        }
    } else if free >= limit.saturating_add(REARM_BYTES) {
        (false, false)
    } else {
        (false, notified)
    }
}

/// Whether auto clean should run at `now_ms`: never while off or with nothing ticked;
/// weekly a week after the last run, or after `armed_ms` (when Weekly was turned on)
/// when there is no run yet, never with neither; on low space when free space is under
/// `limit`, the last run is a day old, and its Trash batch is no longer in the Trash
/// (`trash_pending`: space only comes free once the Trash is emptied, so cleaning again
/// would only move what was rebuilt meanwhile). A time in the future (the clock moved
/// back) counts as long ago.
fn auto_due(
    settings: &AppSettings,
    last_ms: Option<u64>,
    armed_ms: Option<u64>,
    free: Option<u64>,
    limit: u64,
    trash_pending: bool,
    now_ms: u64,
) -> bool {
    if settings.auto_clean_targets.is_empty() {
        return false;
    }
    let since = |from: Option<u64>, gap: u64| from.is_none_or(|l| l > now_ms || now_ms - l >= gap);
    match settings.auto_clean {
        AutoClean::Off => false,
        AutoClean::Weekly => {
            let from = last_ms.or(armed_ms);
            from.is_some() && since(from, WEEK_MS)
        }
        AutoClean::LowSpace => {
            free.is_some_and(|f| f < limit) && since(last_ms, DAY_MS) && !trash_pending
        }
    }
}

/// One auto clean: the dry run of the ticked safe targets, then the move, checked
/// item by item like a click, with the items that moved. `None` when no Trash is known.
fn auto_clean(settings: &AppSettings, env: &Env) -> Option<(AutoRun, Vec<Cleaned>)> {
    let trash = Trash::default_location()?;
    let targets = catalog(env);
    let selection = Selection::Safe {
        targets: Some(settings.auto_clean_targets.clone()),
    };
    let plan = plan_clean_with_threads(&targets, env, &selection, BACKGROUND_THREADS);
    let at_ms = now_ms();
    if plan.items().is_empty() {
        let run = AutoRun {
            at_ms,
            refused: plan.refused().len(),
            ..AutoRun::default()
        };
        return Some((run, Vec::new()));
    }
    let report = clean_safely(&plan, &trash);
    let run = AutoRun {
        at_ms,
        moved: report.moved.len(),
        bytes: report.bytes,
        refused: plan.refused().len() + report.refused.len() + report.failed.len(),
        batch: report.batch,
    };
    Some((run, report.moved))
}

fn auto_notice(run: &AutoRun) -> Notice {
    Notice {
        title: format!("Auto clean moved {} to the Trash", size_label(run.bytes)),
        body: format!(
            "{} from safe caches. Empty the Trash to free the space; put anything back from \
             Reclaim → Moved to the Trash.",
            if run.moved == 1 {
                "1 item".to_owned()
            } else {
                format!("{} items", run.moved)
            }
        ),
    }
}

fn low_space_notice(free: u64, safe: Option<u64>) -> Notice {
    Notice {
        title: format!("Disk space is low: {} free", size_label(free)),
        body: match safe {
            Some(b) if b > 0 => format!(
                "Reclaim can move {} of safe caches to the Trash.",
                size_label(b)
            ),
            _ => "Open Reclaim to see what development data can go.".to_owned(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yardmaster_space::plan_clean;

    fn settings(mode: AutoClean, targets: &[&str]) -> AppSettings {
        AppSettings {
            auto_clean: mode,
            auto_clean_targets: targets.iter().map(|t| (*t).to_owned()).collect(),
            ..AppSettings::default()
        }
    }

    #[test]
    fn scheduled_scans_follow_the_setting() {
        let now = 10 * DAY_MS;
        let hour = 60 * 60 * 1000;
        assert!(!scan_due(ReclaimScan::Off, None, false, now));
        assert!(scan_due(ReclaimScan::Launch, Some(now), false, now));
        assert!(
            !scan_due(ReclaimScan::Launch, None, true, now),
            "once per run"
        );
        assert!(
            scan_due(ReclaimScan::Daily, None, true, now),
            "nothing measured"
        );
        assert!(!scan_due(
            ReclaimScan::Daily,
            Some(now - 23 * hour),
            true,
            now
        ));
        assert!(scan_due(ReclaimScan::Daily, Some(now - DAY_MS), true, now));
        assert!(!scan_due(
            ReclaimScan::Every6Hours,
            Some(now - 5 * hour),
            true,
            now
        ));
        assert!(scan_due(
            ReclaimScan::Every6Hours,
            Some(now - 6 * hour),
            true,
            now
        ));
        assert!(
            scan_due(ReclaimScan::Daily, Some(now + hour), true, now),
            "a time in the future counts as long ago"
        );
    }

    /// `auto_due` with the common defaults: no armed time, Trash empty.
    fn due(s: &AppSettings, last: Option<u64>, free: Option<u64>, limit: u64, now: u64) -> bool {
        auto_due(s, last, None, free, limit, false, now)
    }

    #[test]
    fn auto_clean_never_runs_while_off_or_with_nothing_ticked() {
        let now = 100 * WEEK_MS;
        let off = settings(AutoClean::Off, &["npm"]);
        let weekly = settings(AutoClean::Weekly, &[]);
        let low = settings(AutoClean::LowSpace, &[]);
        assert!(!due(&off, None, Some(0), GB, now));
        assert!(!due(&weekly, Some(0), Some(0), GB, now));
        assert!(!due(&low, None, Some(0), GB, now));
    }

    #[test]
    fn weekly_runs_a_week_after_the_last_run() {
        let s = settings(AutoClean::Weekly, &["npm"]);
        let last = 100 * WEEK_MS;
        assert!(!due(&s, Some(last), None, GB, last + WEEK_MS - 1));
        assert!(due(&s, Some(last), None, GB, last + WEEK_MS));
        assert!(
            due(&s, Some(last), None, GB, last - DAY_MS),
            "clock moved back"
        );
    }

    #[test]
    fn weekly_with_no_record_waits_a_week_from_when_it_was_armed() {
        let s = settings(AutoClean::Weekly, &["npm"]);
        let armed = 100 * WEEK_MS;
        let go = |armed, now| auto_due(&s, None, armed, None, GB, false, now);
        assert!(!go(None, armed), "nothing to count from: not at once");
        assert!(
            !go(Some(armed), armed + 5 * 60_000),
            "minutes after turning on"
        );
        assert!(!go(Some(armed), armed + WEEK_MS - 1));
        assert!(go(Some(armed), armed + WEEK_MS));
        // A real run wins over the armed time.
        assert!(!auto_due(
            &s,
            Some(armed + WEEK_MS),
            Some(armed),
            None,
            GB,
            false,
            armed + WEEK_MS + DAY_MS
        ));
    }

    #[test]
    fn the_armed_time_round_trips_and_clears() {
        let state = std::env::temp_dir().join(format!("ym-armed-{}", std::process::id()));
        let _ = fs::remove_dir_all(&state);
        assert_eq!(load_armed(&state), None);
        save_armed(&state, 77).unwrap();
        assert_eq!(load_armed(&state), Some(77));
        clear_armed(&state);
        assert_eq!(load_armed(&state), None);
        fs::remove_dir_all(&state).unwrap();
    }

    #[test]
    fn low_space_runs_under_the_limit_at_most_once_a_day() {
        let s = settings(AutoClean::LowSpace, &["npm"]);
        let now = 100 * WEEK_MS;
        let limit = 15 * GB;
        assert!(!due(&s, None, Some(20 * GB), limit, now), "enough space");
        assert!(!due(&s, None, None, limit, now), "free space unknown");
        assert!(due(&s, None, Some(10 * GB), limit, now));
        assert!(!due(&s, Some(now - DAY_MS + 1), Some(10 * GB), limit, now));
        assert!(due(&s, Some(now - DAY_MS), Some(10 * GB), limit, now));
    }

    #[test]
    fn low_space_waits_while_the_last_batch_is_still_in_the_trash() {
        let s = settings(AutoClean::LowSpace, &["npm"]);
        let now = 100 * WEEK_MS;
        let low = Some(10 * GB);
        assert!(!auto_due(
            &s,
            Some(now - 3 * DAY_MS),
            None,
            low,
            15 * GB,
            true,
            now
        ));
        assert!(auto_due(
            &s,
            Some(now - 3 * DAY_MS),
            None,
            low,
            15 * GB,
            false,
            now
        ));
    }

    #[test]
    fn a_batch_counts_as_pending_only_while_bytes_are_in_the_trash() {
        let batch = |id: &str, bytes| yardmaster_space::TrashBatch {
            id: id.to_owned(),
            at_ms: 1,
            bytes_in_trash: bytes,
            items: Vec::new(),
        };
        let batches = [batch("1-2-0", 5), batch("3-4-0", 0)];
        assert!(batch_in_trash(&batches, "1-2-0"));
        assert!(!batch_in_trash(&batches, "3-4-0"), "emptied");
        assert!(!batch_in_trash(&batches, "9-9-9"), "unknown");
    }

    #[test]
    fn the_last_run_reads_old_records_without_a_batch() {
        let run: AutoRun =
            serde_json::from_str(r#"{"at_ms":1,"moved":2,"bytes":3,"refused":0}"#).unwrap();
        assert_eq!(run.batch, None);
    }

    #[test]
    fn the_low_space_notice_goes_once_and_re_arms_above_the_limit() {
        let limit = 15 * GB;
        let (notify, flag) = low_space(false, 10 * GB, limit, true);
        assert!(notify && flag);
        let (notify, flag) = low_space(flag, 9 * GB, limit, true);
        assert!(!notify && flag, "still low: no second notice");
        let (notify, flag) = low_space(flag, 16 * GB, limit, true);
        assert!(!notify && flag, "just above the limit: not re-armed yet");
        let (notify, flag) = low_space(flag, 17 * GB, limit, true);
        assert!(!notify && !flag, "re-armed");
        assert!(low_space(flag, 14 * GB, limit, true).0);
    }

    #[test]
    fn turning_notices_on_while_space_is_low_still_notifies() {
        let limit = 15 * GB;
        let (send, flag) = low_space(false, 10 * GB, limit, false);
        assert!(!send && !flag, "off: nothing sent, nothing remembered");
        let (send, flag) = low_space(flag, 10 * GB, limit, true);
        assert!(send && flag, "turned on while low: one notice");
    }

    #[test]
    fn the_growth_point_comes_from_a_report_measured_today() {
        use HistoryScan::{Cached, Fresh, No};
        let today = "2026-12-05";
        assert_eq!(
            history_scan(today, Some(today), Some("2026-12-04"), None),
            No
        );
        assert_eq!(history_scan(today, Some("2026-12-04"), None, None), Cached);
        assert_eq!(
            history_scan(today, Some("2026-12-04"), Some(today), None),
            Cached,
            "cached report is from today"
        );
        assert_eq!(
            history_scan(today, Some("2026-12-04"), Some("2026-12-04"), None),
            Fresh,
            "yesterday's report would stamp yesterday"
        );
        assert_eq!(
            history_scan(today, Some("2026-12-04"), Some("2026-12-04"), Some(today)),
            Cached,
            "one forced scan a day"
        );
    }

    #[test]
    fn notices_carry_sizes_and_counts_only() {
        let run = AutoRun {
            at_ms: 1,
            moved: 12,
            bytes: 3 * GB,
            refused: 2,
            batch: None,
        };
        let n = auto_notice(&run);
        assert_eq!(n.title, "Auto clean moved 3.0 GB to the Trash");
        assert!(n.body.starts_with("12 items from safe caches."));
        assert!(n.body.contains("Empty the Trash to free"), "{}", n.body);
        assert!(!n.body.contains('/'));
        let low = low_space_notice(9 * GB, Some(12 * GB));
        assert_eq!(low.title, "Disk space is low: 9.0 GB free");
        assert!(low.body.contains("12.0 GB"));
        assert!(low_space_notice(9 * GB, None)
            .body
            .starts_with("Open Reclaim"));
    }

    #[test]
    fn the_last_run_round_trips_through_its_file() {
        let dir = std::env::temp_dir().join(format!("ym-auto-clean-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        assert!(load_last(&dir).is_none());
        let run = AutoRun {
            at_ms: 42,
            moved: 3,
            bytes: 900,
            refused: 1,
            batch: Some("1-2-3".to_owned()),
        };
        save_last(&dir, &run).unwrap();
        assert_eq!(load_last(&dir), Some(run));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn auto_clean_moves_only_ticked_safe_targets_in_a_temporary_home() {
        let root = std::env::temp_dir().join(format!("ym-auto-run-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let home = root.join("home");
        let env = Env::new(&home, yardmaster_space::Os::Mac, &[]);
        // Two safe caches; only npm is ticked. Old enough not to count as recent.
        let npm = home.join(".npm/_cacache");
        let go = home.join("Library/Caches/go-build");
        for dir in [&npm, &go] {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join("blob"), vec![7u8; 8192]).unwrap();
            let old = std::time::SystemTime::now() - Duration::from_secs(3600);
            fs::File::options()
                .write(true)
                .open(dir.join("blob"))
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
        let targets = catalog(&env);
        let ids: Vec<&str> = targets
            .iter()
            .filter(|t| t.paths.iter().any(|p| p == &npm || npm.starts_with(p)))
            .map(|t| t.id)
            .collect();
        assert!(!ids.is_empty(), "the catalog knows the npm cache");
        let plan = plan_clean(
            &targets,
            &env,
            &Selection::Safe {
                targets: Some(ids.iter().map(|s| (*s).to_owned()).collect()),
            },
        );
        assert!(plan
            .items()
            .iter()
            .all(|i| ids.contains(&i.target.as_str())));
        assert!(
            plan.items()
                .iter()
                .all(|i| !i.paths.iter().any(|p| p.starts_with(&go))),
            "an unticked cache is never planned"
        );
        // A ticked id that is not safe is ignored by Selection::Safe.
        let review: Vec<String> = targets
            .iter()
            .filter(|t| t.class != yardmaster_space::Class::Safe)
            .map(|t| t.id.to_owned())
            .collect();
        let none = plan_clean(
            &targets,
            &env,
            &Selection::Safe {
                targets: Some(review),
            },
        );
        let found = none.items();
        assert!(found.is_empty(), "{found:?}");
        fs::remove_dir_all(&root).unwrap();
    }
}
