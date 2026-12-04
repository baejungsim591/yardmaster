//! Reclaim v2 state the commands share: the last dev-data scan and the last clean dry
//! run. A scan walks gigabytes, so it runs once and is reused until it is an hour old,
//! the user asks again, or a clean or restore changed what is on disk. One scan runs at
//! a time; a caller that waited for a running scan gets its result instead of starting
//! another. Every move happens in `yardmaster_space::clean_safely`; this module only
//! keeps the plan so "Move to the Trash" runs exactly what was shown.
//!
//! A view that got `scanning: true` (a background scan was running) learns that the
//! scan ended through [`EVENT_MEASURED`], which the app sends from the hook set with
//! [`SpaceCache::on_measured`]; nothing polls.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use yardmaster_agents::owner::{OwnerCommand, OwnerPlan};
use yardmaster_space::{scan, CleanPlan, Env, ScanOptions, SpaceReport, Target};

/// A report older than this is measured again when the view asks for it.
pub const MAX_AGE_MS: u64 = 60 * 60 * 1000;

/// Event sent after every scan, finished or not; Reclaim's readouts reload (the cached
/// report is fresh then, so the reload does not scan).
pub const EVENT_MEASURED: &str = "reclaim://measured";

type Hook = Box<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Inner {
    report: Mutex<Option<Arc<SpaceReport>>>,
    /// Held for the length of a scan, so scans never overlap.
    scan_lock: Mutex<()>,
    scanning: AtomicBool,
    /// When the running (or last) scan started, Unix ms.
    started_ms: AtomicU64,
    /// Set after a clean or restore: the cached report no longer matches the disk.
    stale: AtomicBool,
    /// Called after every scan.
    measured: OnceLock<Hook>,
}

/// Clears the scanning flag and calls the hook when a scan ends, also when it
/// panicked, so a view never waits for a scan that is gone.
struct Scanning<'a>(&'a Inner);

impl Drop for Scanning<'_> {
    fn drop(&mut self) {
        self.0.scanning.store(false, Ordering::SeqCst);
        if let Some(hook) = self.0.measured.get() {
            hook();
        }
    }
}

/// The cached scan. Managed Tauri state; cheap to clone into a blocking task.
#[derive(Clone, Default)]
pub struct SpaceCache(Arc<Inner>);

impl SpaceCache {
    /// The last report, however old.
    #[must_use]
    pub fn cached(&self) -> Option<Arc<SpaceReport>> {
        lock(&self.0.report).clone()
    }

    /// The last report while it still matches the disk (no clean or restore since it
    /// was measured, no scan replacing it now), however old. Background notices read
    /// this, never scan.
    #[must_use]
    pub fn current(&self) -> Option<Arc<SpaceReport>> {
        if self.0.stale.load(Ordering::SeqCst) || self.is_scanning() {
            None
        } else {
            self.cached()
        }
    }

    /// Whether a scan is running now.
    #[must_use]
    pub fn is_scanning(&self) -> bool {
        self.0.scanning.load(Ordering::SeqCst)
    }

    /// Calls `hook` after every scan from now on (once set, it stays).
    pub fn on_measured(&self, hook: impl Fn() + Send + Sync + 'static) {
        let _ = self.0.measured.set(Box::new(hook));
    }

    /// Marks the cached report out of date; the next [`Self::get`] scans again.
    pub fn invalidate(&self) {
        self.0.stale.store(true, Ordering::SeqCst);
    }

    /// The cached report when it is fresh and `force` is off; otherwise a new scan of
    /// `targets` (blocking). `now_ms` is when the caller asked: a scan that started
    /// after that, finished while this call waited for the lock, is returned as is, and
    /// so is a scan that was already running when the caller asked (Measure again while
    /// the background scan runs waits for it instead of measuring twice).
    pub fn get(&self, env: &Env, targets: &[Target], force: bool, now_ms: u64) -> Arc<SpaceReport> {
        self.get_with(env, targets, force, now_ms, 0)
    }

    /// [`Self::get`] with at most `threads` walker threads for a new scan (0: the
    /// default for this machine). The background worker scans with few.
    pub fn get_with(
        &self,
        env: &Env,
        targets: &[Target],
        force: bool,
        now_ms: u64,
        threads: usize,
    ) -> Arc<SpaceReport> {
        if !force {
            if let Some(report) = self.fresh(now_ms) {
                return report;
            }
        }
        let since = if self.is_scanning() {
            self.0.started_ms.load(Ordering::SeqCst).min(now_ms)
        } else {
            now_ms
        };
        let _scan = lock(&self.0.scan_lock);
        if let Some(report) = self.cached() {
            let stale = self.0.stale.load(Ordering::SeqCst);
            if !stale && report.measured_at_ms >= since {
                return report;
            }
        }
        self.0
            .started_ms
            .store(crate::poller::now_ms(), Ordering::SeqCst);
        self.0.scanning.store(true, Ordering::SeqCst);
        let _done = Scanning(&self.0);
        self.0.stale.store(false, Ordering::SeqCst);
        let options = ScanOptions {
            only: None,
            threads,
        };
        let report = Arc::new(scan(targets, env, &options));
        *lock(&self.0.report) = Some(Arc::clone(&report));
        report
    }

    fn fresh(&self, now_ms: u64) -> Option<Arc<SpaceReport>> {
        if self.0.stale.load(Ordering::SeqCst) {
            return None;
        }
        self.cached()
            .filter(|r| now_ms.saturating_sub(r.measured_at_ms) < MAX_AGE_MS)
    }
}

/// The last clean dry run and its id, kept until it is run or replaced. Managed Tauri
/// state.
#[derive(Default)]
pub struct PendingClean(Mutex<Option<(u64, CleanPlan)>>);

impl PendingClean {
    /// Keeps `plan` as the one `take(id)` returns.
    pub fn put(&self, id: u64, plan: CleanPlan) {
        *lock(&self.0) = Some((id, plan));
    }

    /// The kept plan when its id is `id`; it is then gone. Any other id leaves it.
    pub fn take(&self, id: u64) -> Option<CleanPlan> {
        let mut slot = lock(&self.0);
        match slot.take() {
            Some((kept, plan)) if kept == id => Some(plan),
            other => {
                *slot = other;
                None
            }
        }
    }
}

/// The last dry run of each owner command, kept until it is run or replaced, so Run
/// runs the command and list the user saw. One slot per command: previewing pnpm does
/// not drop the simulator preview. Managed Tauri state.
#[derive(Default)]
pub struct PendingOwner(Mutex<HashMap<OwnerCommand, OwnerPlan>>);

impl PendingOwner {
    /// Keeps `plan` as its command's preview, replacing an older one.
    pub fn put(&self, plan: OwnerPlan) {
        lock(&self.0).insert(plan.command(), plan);
    }

    /// The kept plan whose id is `id`; it is then gone (a second click finds nothing
    /// while it runs). Any other id leaves every plan.
    pub fn take(&self, id: u64) -> Option<OwnerPlan> {
        let mut slots = lock(&self.0);
        let command = slots
            .iter()
            .find(|(_, p)| p.planned_at_ms() == id)
            .map(|(c, _)| *c)?;
        slots.remove(&command)
    }

    /// Keeps a plan that was refused without running, so Run works again once the
    /// reason is gone; a newer preview of the same command wins.
    pub fn put_back(&self, plan: OwnerPlan) {
        lock(&self.0).entry(plan.command()).or_insert(plan);
    }
}

/// A poisoned lock still holds a usable value (a scan that panicked left nothing half
/// written: the report is replaced whole).
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use yardmaster_space::Os;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("ym-space-cache-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reuses_a_fresh_report_and_scans_again_when_forced_or_stale() {
        let home = temp("reuse");
        let env = Env::new(&home, Os::Mac, &[]);
        let targets = yardmaster_space::catalog(&env);
        let cache = SpaceCache::default();
        assert!(cache.cached().is_none());

        let first = cache.get(&env, &targets, false, 0);
        let again = cache.get(&env, &targets, false, first.measured_at_ms + 1000);
        assert!(Arc::ptr_eq(&first, &again), "fresh report reused");

        let later = first.measured_at_ms + MAX_AGE_MS + 1;
        let old = cache.get(&env, &targets, false, later);
        assert!(
            !Arc::ptr_eq(&first, &old),
            "an hour-old report is measured again"
        );

        cache.invalidate();
        let after_clean = cache.get(&env, &targets, false, 0);
        assert!(!Arc::ptr_eq(&old, &after_clean), "stale after a clean");
        assert!(!cache.is_scanning());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn measure_again_during_a_running_scan_takes_that_scan() {
        let home = temp("running");
        let env = Env::new(&home, Os::Mac, &[]);
        let targets = yardmaster_space::catalog(&env);
        let cache = SpaceCache::default();
        let calls = Arc::new(AtomicU64::new(0));
        let seen = Arc::clone(&calls);
        cache.on_measured(move || {
            seen.fetch_add(1, Ordering::SeqCst);
        });

        let first = cache.get(&env, &targets, false, 0);
        assert!(!cache.is_scanning(), "the flag clears when the scan ends");
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "the hook runs after a scan"
        );

        // As if `first` were still running when Measure again was clicked: the click
        // waits for it and takes its result instead of measuring twice.
        cache.0.scanning.store(true, Ordering::SeqCst);
        cache
            .0
            .started_ms
            .store(first.measured_at_ms, Ordering::SeqCst);
        let clicked = cache.get(&env, &targets, true, first.measured_at_ms + 5000);
        assert!(Arc::ptr_eq(&first, &clicked));
        assert_eq!(calls.load(Ordering::SeqCst), 1, "no second scan");

        // Not running: a forced call measures again.
        cache.0.scanning.store(false, Ordering::SeqCst);
        let again = cache.get(&env, &targets, true, first.measured_at_ms + 5000);
        assert!(!Arc::ptr_eq(&first, &again));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_pending_plan_is_taken_once_and_only_by_its_id() {
        let home = temp("pending");
        let env = Env::new(&home, Os::Mac, &[]);
        let targets = yardmaster_space::catalog(&env);
        let plan = yardmaster_space::plan_clean(
            &targets,
            &env,
            &yardmaster_space::Selection::Safe { targets: None },
        );
        let pending = PendingClean::default();
        pending.put(7, plan);
        assert!(pending.take(8).is_none());
        assert!(pending.take(7).is_some());
        assert!(pending.take(7).is_none());
        std::fs::remove_dir_all(&home).unwrap();
    }
}
