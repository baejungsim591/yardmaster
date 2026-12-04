//! Reclaim in the background, while the app runs: one growth point a day, the
//! low-space notice, and auto clean.
//!
//! One worker thread wakes every few minutes. It:
//! - checks free space on the home volume and, when it falls under
//!   `AppSettings::low_space_gb`, sends one notice (again only after it rose 2 GB above
//!   the limit), when the user allows it;
//! - runs auto clean when it is on and due (`Weekly`: a week after the last run;
//!   `LowSpace`: free space under the limit and no run in the last day). Auto clean is a
//!   Quick clean of the safe targets the user ticked: `plan_clean` with
//!   `Selection::Safe`, then `clean_safely`, the same dry run and checks as a click, so
//!   nothing outside the safe class, nothing in use, and nothing written in the last 10
//!   minutes moves, and everything goes to the Trash. The run is recorded in
//!   `data_dir()/reclaim/auto-clean.json` (time, counts, bytes; never a path); the
//!   notice carries a size and a count only;
//! - records today's growth point when there is none yet, from the cached scan or a
//!   background scan with two walker threads.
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
use yardmaster_core::config::{AppSettings, AutoClean};
use yardmaster_space::history::{History, Point};
use yardmaster_space::{catalog, clean_safely, plan_clean, Env, Selection, SpaceReport, Trash};

use crate::poller::{self, now_ms, Notice, Shared};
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
/// Walker threads for a background scan.
const BACKGROUND_THREADS: usize = 2;
/// The record of the last auto clean, in the Reclaim state folder.
const AUTO_FILE: &str = "auto-clean.json";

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

/// Start the worker. Returns immediately.
pub fn spawn(app: AppHandle, shared: Arc<Shared>, cache: SpaceCache) {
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
}

fn run(app: &AppHandle, shared: &Shared, cache: &SpaceCache) {
    thread::sleep(STARTUP_DELAY);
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
        let (notify, notified) = low_space(memory.low_notified, free, limit);
        memory.low_notified = notified;
        if notify && settings.notify_low_space {
            let safe = cache
                .cached()
                .map(|r| r.bytes_of(yardmaster_space::Class::Safe));
            poller::notify(app, &low_space_notice(free, safe));
        }
    }

    let last = load_last(&state).map(|r| r.at_ms).max(memory.attempted);
    if auto_due(&settings, last, free, limit, now_ms()) {
        memory.attempted = Some(now_ms());
        if let Some(run) = auto_clean(&settings, &env) {
            if let Err(e) = save_last(&state, &run) {
                eprintln!("yardmaster: auto clean record: {e}");
            }
            if run.moved > 0 {
                cache.invalidate();
                poller::notify(app, &auto_notice(&run));
                if let Err(e) = app.emit(EVENT_CHANGED, ()) {
                    eprintln!("yardmaster: emit {EVENT_CHANGED} failed: {e}");
                }
            }
        }
    }

    let today = local_day(now_ms());
    let history = History::new(&state);
    if history.load().last().is_none_or(|p| p.day != today) {
        let targets = catalog(&env);
        let report = cache.get_with(&env, &targets, false, now_ms(), BACKGROUND_THREADS);
        record_history(&report);
    }
}

/// Whether to notify now and the new "notified" flag: once when free space is under
/// `limit`, re-armed only after it rose [`REARM_BYTES`] above it.
fn low_space(notified: bool, free: u64, limit: u64) -> (bool, bool) {
    if free < limit {
        (!notified, true)
    } else if free >= limit.saturating_add(REARM_BYTES) {
        (false, false)
    } else {
        (false, notified)
    }
}

/// Whether auto clean should run at `now_ms`: never while off or with nothing ticked;
/// weekly a week after the last run (at once when none is on record); on low space
/// when free space is under `limit` and the last run is a day old. A last run dated in
/// the future (the clock moved back) counts as long ago.
fn auto_due(
    settings: &AppSettings,
    last_ms: Option<u64>,
    free: Option<u64>,
    limit: u64,
    now_ms: u64,
) -> bool {
    if settings.auto_clean_targets.is_empty() {
        return false;
    }
    let since = |gap: u64| last_ms.is_none_or(|l| l > now_ms || now_ms - l >= gap);
    match settings.auto_clean {
        AutoClean::Off => false,
        AutoClean::Weekly => since(WEEK_MS),
        AutoClean::LowSpace => free.is_some_and(|f| f < limit) && since(DAY_MS),
    }
}

/// One auto clean: the dry run of the ticked safe targets, then the move, checked
/// item by item like a click. `None` when no Trash is known.
fn auto_clean(settings: &AppSettings, env: &Env) -> Option<AutoRun> {
    let trash = Trash::default_location()?;
    let targets = catalog(env);
    let selection = Selection::Safe {
        targets: Some(settings.auto_clean_targets.clone()),
    };
    let plan = plan_clean(&targets, env, &selection);
    let at_ms = now_ms();
    if plan.items().is_empty() {
        return Some(AutoRun {
            at_ms,
            refused: plan.refused().len(),
            ..AutoRun::default()
        });
    }
    let report = clean_safely(&plan, &trash);
    Some(AutoRun {
        at_ms,
        moved: report.moved.len(),
        bytes: report.bytes,
        refused: plan.refused().len() + report.refused.len() + report.failed.len(),
    })
}

fn auto_notice(run: &AutoRun) -> Notice {
    Notice {
        title: format!("Auto clean moved {} to the Trash", size_label(run.bytes)),
        body: format!(
            "{} from safe caches. Put anything back from Reclaim → Moved to the Trash.",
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

    fn settings(mode: AutoClean, targets: &[&str]) -> AppSettings {
        AppSettings {
            auto_clean: mode,
            auto_clean_targets: targets.iter().map(|t| (*t).to_owned()).collect(),
            ..AppSettings::default()
        }
    }

    #[test]
    fn auto_clean_never_runs_while_off_or_with_nothing_ticked() {
        let now = 100 * WEEK_MS;
        assert!(!auto_due(
            &settings(AutoClean::Off, &["npm"]),
            None,
            Some(0),
            GB,
            now
        ));
        assert!(!auto_due(
            &settings(AutoClean::Weekly, &[]),
            None,
            Some(0),
            GB,
            now
        ));
        assert!(!auto_due(
            &settings(AutoClean::LowSpace, &[]),
            None,
            Some(0),
            GB,
            now
        ));
    }

    #[test]
    fn weekly_runs_a_week_after_the_last_run() {
        let s = settings(AutoClean::Weekly, &["npm"]);
        let last = 100 * WEEK_MS;
        assert!(auto_due(&s, None, None, GB, last), "first run at once");
        assert!(!auto_due(&s, Some(last), None, GB, last + WEEK_MS - 1));
        assert!(auto_due(&s, Some(last), None, GB, last + WEEK_MS));
        assert!(
            auto_due(&s, Some(last), None, GB, last - DAY_MS),
            "clock moved back"
        );
    }

    #[test]
    fn low_space_runs_under_the_limit_at_most_once_a_day() {
        let s = settings(AutoClean::LowSpace, &["npm"]);
        let now = 100 * WEEK_MS;
        let limit = 15 * GB;
        assert!(
            !auto_due(&s, None, Some(20 * GB), limit, now),
            "enough space"
        );
        assert!(!auto_due(&s, None, None, limit, now), "free space unknown");
        assert!(auto_due(&s, None, Some(10 * GB), limit, now));
        assert!(!auto_due(
            &s,
            Some(now - DAY_MS + 1),
            Some(10 * GB),
            limit,
            now
        ));
        assert!(auto_due(&s, Some(now - DAY_MS), Some(10 * GB), limit, now));
    }

    #[test]
    fn the_low_space_notice_goes_once_and_re_arms_above_the_limit() {
        let limit = 15 * GB;
        let (notify, flag) = low_space(false, 10 * GB, limit);
        assert!(notify && flag);
        let (notify, flag) = low_space(flag, 9 * GB, limit);
        assert!(!notify && flag, "still low: no second notice");
        let (notify, flag) = low_space(flag, 16 * GB, limit);
        assert!(!notify && flag, "just above the limit: not re-armed yet");
        let (notify, flag) = low_space(flag, 17 * GB, limit);
        assert!(!notify && !flag, "re-armed");
        assert!(low_space(flag, 14 * GB, limit).0);
    }

    #[test]
    fn notices_carry_sizes_and_counts_only() {
        let run = AutoRun {
            at_ms: 1,
            moved: 12,
            bytes: 3 * GB,
            refused: 2,
        };
        let n = auto_notice(&run);
        assert_eq!(n.title, "Auto clean moved 3.0 GB to the Trash");
        assert!(n.body.starts_with("12 items from safe caches."));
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
        assert!(none.items().is_empty());
        fs::remove_dir_all(&root).unwrap();
    }
}
