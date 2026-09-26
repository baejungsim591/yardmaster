//! Background poll loop.
//!
//! One thread owns one [`Discovery`] for the lifetime of the app (CPU percentages are a
//! delta between two refreshes, so the engine must persist). It scans on a cadence that
//! depends on whether the popover is visible, backs off while nothing changes, and emits
//! only diffs to the WebView.
//!
//! Cadence ideas: foreground/background intervals and sliced sleeps so a tray click takes
//! effect at once (`portsy`, ideas only), adaptive backoff after unchanged ticks
//! (`port-killer`, MIT), first-scan suppression (`portiye`, MIT).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use portkit_core::{Discovery, PortEntry};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::tray;
use crate::view::{self, PortRow, RowKey, SnapshotPayload};

/// Event carrying a full row list.
pub const EVENT_SNAPSHOT: &str = "ports://snapshot";
/// Event carrying a [`Diff`].
pub const EVENT_CHANGED: &str = "ports://changed";
/// Event carrying an error message when a scan failed.
pub const EVENT_ERROR: &str = "ports://error";

/// Poll interval while the popover is visible.
pub const VISIBLE_INTERVAL: Duration = Duration::from_secs(2);
/// Poll interval while the popover is hidden.
pub const HIDDEN_INTERVAL: Duration = Duration::from_secs(10);
/// Upper bound after backoff.
pub const MAX_INTERVAL: Duration = Duration::from_secs(30);
/// Sleep granularity; mode changes and rescan requests are noticed within one slice.
const SLICE: Duration = Duration::from_millis(100);

/// State shared between the poll thread, the tray, and IPC commands.
#[derive(Debug)]
pub struct Shared {
    rows: Mutex<Vec<PortRow>>,
    taken_at_ms: AtomicU64,
    visible: AtomicBool,
    scan_now: AtomicBool,
    full_next: AtomicBool,
    pinned: AtomicBool,
}

impl Default for Shared {
    fn default() -> Self {
        Self::new()
    }
}

impl Shared {
    /// Empty state; nothing scanned yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            rows: Mutex::new(Vec::new()),
            taken_at_ms: AtomicU64::new(0),
            visible: AtomicBool::new(false),
            scan_now: AtomicBool::new(false),
            full_next: AtomicBool::new(true),
            pinned: AtomicBool::new(false),
        }
    }

    /// Latest rows.
    pub fn rows(&self) -> Vec<PortRow> {
        self.rows
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Latest snapshot as an event payload.
    pub fn snapshot(&self) -> SnapshotPayload {
        SnapshotPayload {
            taken_at_ms: self.taken_at_ms.load(Ordering::Relaxed),
            rows: self.rows(),
        }
    }

    /// Entry for a key, if it is still in the latest snapshot.
    pub fn find(&self, key: RowKey) -> Option<PortEntry> {
        self.rows
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|r| r.key == key)
            .map(|r| r.entry.clone())
    }

    /// Ask the loop to scan on its next slice.
    pub fn request_scan(&self) {
        self.scan_now.store(true, Ordering::Relaxed);
    }

    /// Record whether the popover is visible; showing it triggers an immediate full scan.
    pub fn set_visible(&self, visible: bool) {
        let was = self.visible.swap(visible, Ordering::Relaxed);
        if visible && !was {
            self.full_next.store(true, Ordering::Relaxed);
            self.request_scan();
        }
    }

    /// Whether the popover is visible.
    pub fn is_visible(&self) -> bool {
        self.visible.load(Ordering::Relaxed)
    }

    /// Keep the popover open when it loses focus.
    pub fn set_pinned(&self, pinned: bool) {
        self.pinned.store(pinned, Ordering::Relaxed);
    }

    /// Whether the popover stays open on blur.
    pub fn is_pinned(&self) -> bool {
        self.pinned.load(Ordering::Relaxed)
    }

    fn replace(&self, rows: Vec<PortRow>, taken_at_ms: u64) {
        *self.rows.lock().unwrap_or_else(PoisonError::into_inner) = rows;
        self.taken_at_ms.store(taken_at_ms, Ordering::Relaxed);
    }
}

/// Interval for the next sleep given visibility and how many ticks saw no change.
#[must_use]
pub fn interval(visible: bool, unchanged_ticks: u32) -> Duration {
    let base = if visible {
        VISIBLE_INTERVAL
    } else {
        HIDDEN_INTERVAL
    };
    let scaled = match unchanged_ticks {
        0..=5 => base,
        6..=11 => base.mul_f32(1.5),
        _ => base * 2,
    };
    scaled.min(MAX_INTERVAL)
}

#[derive(Debug, Clone, Serialize)]
struct ErrorPayload {
    message: String,
}

/// Start the poll thread. Returns immediately.
pub fn spawn(app: AppHandle, shared: Arc<Shared>) {
    let builder = thread::Builder::new().name("portkit-poller".into());
    let spawned = builder.spawn(move || run(&app, &shared));
    if let Err(e) = spawned {
        eprintln!("portkit: could not start poll thread: {e}");
    }
}

fn run(app: &AppHandle, shared: &Shared) {
    let mut discovery = Discovery::new();
    let mut unchanged: u32 = 0;

    loop {
        match discovery.snapshot() {
            Ok(snapshot) => {
                let next = view::rows(&snapshot);
                let prev = shared.rows();
                let diff = view::diff(&prev, &next);
                let count = view::visible_count(&next);
                shared.replace(next, snapshot.taken_at_ms);

                if shared.full_next.swap(false, Ordering::Relaxed) {
                    emit(app, EVENT_SNAPSHOT, &shared.snapshot());
                    unchanged = 0;
                } else if diff.is_empty() {
                    unchanged = unchanged.saturating_add(1);
                } else {
                    emit(app, EVENT_CHANGED, &diff);
                    unchanged = 0;
                }
                tray::set_count(app, count);
            }
            Err(e) => {
                emit(
                    app,
                    EVENT_ERROR,
                    &ErrorPayload {
                        message: e.to_string(),
                    },
                );
                unchanged = 0;
            }
        }

        sleep_until_due(shared, unchanged);
    }
}

/// Sleep for the computed interval in slices, waking early on a rescan request or when
/// the popover becomes visible.
fn sleep_until_due(shared: &Shared, unchanged: u32) {
    let started = Instant::now();
    let mut visible = shared.is_visible();
    let mut target = interval(visible, unchanged);
    while started.elapsed() < target {
        if shared.scan_now.swap(false, Ordering::Relaxed) {
            return;
        }
        let now_visible = shared.is_visible();
        if now_visible != visible {
            visible = now_visible;
            target = interval(visible, unchanged);
        }
        thread::sleep(SLICE);
    }
}

fn emit<T: Serialize + Clone>(app: &AppHandle, event: &str, payload: &T) {
    if let Err(e) = app.emit(event, payload.clone()) {
        eprintln!("portkit: emit {event} failed: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interval_backs_off_and_caps() {
        assert_eq!(interval(true, 0), Duration::from_secs(2));
        assert_eq!(interval(true, 6), Duration::from_secs(3));
        assert_eq!(interval(true, 12), Duration::from_secs(4));
        assert_eq!(interval(false, 0), Duration::from_secs(10));
        assert_eq!(interval(false, 6), Duration::from_secs(15));
        assert_eq!(interval(false, 40), Duration::from_secs(20));
        assert!(interval(false, 100) <= MAX_INTERVAL);
    }

    #[test]
    fn showing_the_popover_requests_a_full_scan() {
        let s = Shared::new();
        s.full_next.store(false, Ordering::Relaxed);
        s.set_visible(true);
        assert!(s.scan_now.load(Ordering::Relaxed));
        assert!(s.full_next.load(Ordering::Relaxed));
        // Staying visible does not re-request.
        s.scan_now.store(false, Ordering::Relaxed);
        s.set_visible(true);
        assert!(!s.scan_now.load(Ordering::Relaxed));
    }

    #[test]
    fn rescan_request_wakes_the_sleep_early() {
        let s = Shared::new();
        s.request_scan();
        let t = Instant::now();
        sleep_until_due(&s, 0);
        assert!(t.elapsed() < Duration::from_secs(1));
    }
}
