//! Codex's plan limits as they stand now, cheaply, and when to say something.
//!
//! Codex writes its `rate_limits` (the 5-hour and weekly windows, with `used_percent`
//! and `resets_at`) into every `token_count` event of the rollout it is working on.
//! [`codex_limits`] reads the last such event from the tail of the newest rollout
//! under the last two day folders, so a poll costs one small read, not a session
//! scan. [`alerts`] turns two consecutive readings into the notices worth showing:
//! a window crossing 80 % or 95 %, once per window until it resets.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use crate::fsutil::{files_with_ext, modified_ms, subdirs};
use crate::model::RateLimits;
use crate::usage::{rfc3339_ms, window_label};

/// Bytes read from the end of the rollout.
const TAIL_BYTES: u64 = 64 * 1024;
/// Day folders under `sessions/` looked at, newest first.
const DAYS: usize = 2;
/// The thresholds a window is announced at, in percent, lowest first.
pub const THRESHOLDS: [u8; 2] = [80, 95];

/// Rollouts tried, newest first, before giving up (a session that ended before its
/// first `token_count` carries no limits).
const CANDIDATES: usize = 5;

/// Codex's newest plan limits under `root` (`~/.codex`): the last `token_count`
/// event in the tail of the most recently modified rollout, looking at the last two
/// day folders under `sessions/` and at `archived_sessions/` (where Codex moves a
/// thread once it is archived). `None` when no recent rollout carries limits.
#[must_use]
pub fn codex_limits(root: &Path) -> Option<RateLimits> {
    newest_rollouts(root)
        .into_iter()
        .take(CANDIDATES)
        .find_map(|path| limits_from_tail(&tail_of(&path)?))
}

fn tail_of(path: &Path) -> Option<Vec<u8>> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(TAIL_BYTES)))
        .ok()?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail).ok()?;
    Some(tail)
}

/// `rollout-*.jsonl` files under the last [`DAYS`] day folders and
/// `archived_sessions/`, most recently modified first.
fn newest_rollouts(root: &Path) -> Vec<PathBuf> {
    let mut days: Vec<PathBuf> = Vec::new();
    for year in subdirs(&root.join("sessions")).unwrap_or_default() {
        for month in subdirs(&year).unwrap_or_default() {
            days.extend(subdirs(&month).unwrap_or_default());
        }
    }
    days.sort();
    let mut found: Vec<(u64, PathBuf)> = days
        .iter()
        .rev()
        .take(DAYS)
        .chain(std::iter::once(&root.join("archived_sessions")))
        .flat_map(|dir| files_with_ext(dir, "jsonl").unwrap_or_default())
        .filter_map(|file| Some((modified_ms(&file)?, file)))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    found.into_iter().map(|(_, p)| p).collect()
}

/// The last `token_count` event with `rate_limits` in a rollout tail.
#[must_use]
pub fn limits_from_tail(tail: &[u8]) -> Option<RateLimits> {
    #[derive(Deserialize)]
    struct Line<'a> {
        timestamp: Option<String>,
        #[serde(rename = "type")]
        kind: Option<String>,
        #[serde(borrow)]
        payload: Option<Payload<'a>>,
    }
    #[derive(Deserialize)]
    struct Payload<'a> {
        #[serde(rename = "type")]
        kind: Option<String>,
        #[serde(borrow)]
        rate_limits: Option<&'a RawValue>,
    }
    for raw in tail.split(|b| *b == b'\n').rev() {
        let Ok(line) = serde_json::from_slice::<Line>(raw.trim_ascii()) else {
            continue; // the first piece of the tail is usually a partial line
        };
        if line.kind.as_deref() != Some("event_msg") {
            continue;
        }
        let Some(payload) = line.payload else {
            continue;
        };
        if payload.kind.as_deref() != Some("token_count") {
            continue;
        }
        let Some(limits) = payload.rate_limits else {
            continue;
        };
        let at_ms = line.timestamp.as_deref().and_then(rfc3339_ms).unwrap_or(0);
        if let Some(parsed) = crate::codex::parse_rate_limits(limits.get(), at_ms) {
            return Some(parsed);
        }
    }
    None
}

/// A plan-limit window that just crossed a threshold.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct QuotaAlert {
    /// `5-hour`, `weekly`.
    pub window: String,
    /// The threshold crossed, in percent.
    pub threshold: u8,
    /// The window's use now, in percent.
    pub used_percent: f64,
    /// When the window resets, milliseconds since the Unix epoch, when known.
    pub resets_at_ms: Option<u64>,
    /// `Codex 5-hour limit at 82 %`.
    pub title: String,
    /// `Resets at 17:30` or `Window resets later`.
    pub body: String,
}

/// The alerts a new reading deserves, given the previous one. A window is announced
/// when it is at or above a threshold the previous reading was below (or the
/// previous reading was for an earlier window, by `resets_at_ms`, or there was
/// none). Only the highest threshold crossed is reported per window.
#[must_use]
pub fn alerts(previous: Option<&RateLimits>, now: &RateLimits) -> Vec<QuotaAlert> {
    let mut out = Vec::new();
    for window in &now.windows {
        let before = previous.and_then(|p| {
            p.windows
                .iter()
                .find(|w| w.window_minutes == window.window_minutes)
        });
        let same_window = before
            .is_some_and(|b| b.resets_at_ms.is_none() || b.resets_at_ms == window.resets_at_ms);
        let before_percent = if same_window {
            before.map_or(0.0, |b| b.used_percent)
        } else {
            0.0
        };
        let crossed = THRESHOLDS
            .iter()
            .rev()
            .find(|t| window.used_percent >= f64::from(**t) && before_percent < f64::from(**t));
        if let Some(&threshold) = crossed {
            let label = window_label(window.window_minutes);
            let used = window.used_percent.round();
            out.push(QuotaAlert {
                window: label.clone(),
                threshold,
                used_percent: window.used_percent,
                resets_at_ms: window.resets_at_ms,
                title: format!("Codex {label} limit at {used} %"),
                body: match window.resets_at_ms {
                    Some(at) => format!("Resets {}", crate::usage::local_format(at, "%a %H:%M")),
                    None => "The window resets later".to_owned(),
                },
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::RateWindow;

    fn limits(at_ms: u64, five: f64, five_reset: Option<u64>, week: f64) -> RateLimits {
        RateLimits {
            at_ms,
            plan: Some("plus".into()),
            windows: vec![
                RateWindow {
                    used_percent: five,
                    window_minutes: Some(300),
                    resets_at_ms: five_reset,
                },
                RateWindow {
                    used_percent: week,
                    window_minutes: Some(10080),
                    resets_at_ms: Some(2_000_000),
                },
            ],
        }
    }

    #[test]
    fn announces_each_threshold_once_per_window() {
        let a = limits(1, 50.0, Some(1_000_000), 10.0);
        assert!(alerts(None, &a).is_empty());
        let b = limits(2, 83.0, Some(1_000_000), 10.0);
        let got = alerts(Some(&a), &b);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].window, "5-hour");
        assert_eq!(got[0].threshold, 80);
        assert_eq!(got[0].title, "Codex 5-hour limit at 83 %");
        // Still above 80, nothing new.
        assert!(alerts(Some(&b), &limits(3, 90.0, Some(1_000_000), 10.0)).is_empty());
        // Jumping over both thresholds reports the higher one only.
        let c = limits(4, 97.0, Some(1_000_000), 96.0);
        let got = alerts(Some(&b), &c);
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].threshold, got[1].threshold), (95, 95));
        assert_eq!(got[1].window, "weekly");
        // A new window (different reset) starts over.
        let d = limits(5, 85.0, Some(1_500_000), 96.0);
        let got = alerts(Some(&c), &d);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].threshold, 80);
        // The very first reading above a threshold is announced.
        assert_eq!(alerts(None, &d).len(), 2);
    }

    #[test]
    fn reads_the_last_token_count_in_a_tail() {
        let tail = br#"{"timestamp":"2026-10-10T10:00:00.000Z","type":"event_msg","payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":40.0,"window_minutes":300,"resets_at":1700000000},"secondary":{"used_percent":12.5,"window_minutes":10080},"plan_type":"plus"}}}
{"timestamp":"2026-10-10T10:05:00.000Z","type":"event_msg","payload":{"type":"agent_message","message":"hi"}}
{"timestamp":"2026-10-10T10:06:00.000Z","type":"event_msg","payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":44.0,"window_minutes":300,"resets_at":1700000000},"plan_type":"plus"}}}
{"timestamp":"2026-10-10T10:07:00.000Z","type":"response_item","payload":{"type":"message"}}"#;
        let limits = limits_from_tail(tail).unwrap();
        assert_eq!(limits.windows.len(), 1);
        assert!((limits.windows[0].used_percent - 44.0).abs() < f64::EPSILON);
        assert_eq!(limits.plan.as_deref(), Some("plus"));
        assert_eq!(
            limits.at_ms,
            rfc3339_ms("2026-10-10T10:06:00.000Z").unwrap()
        );
        assert!(limits_from_tail(b"{\"type\":\"session_meta\"}\n").is_none());
        assert!(limits_from_tail(b"garbage").is_none());
    }

    #[test]
    fn finds_the_newest_rollout() {
        let dir = std::env::temp_dir().join(format!("yardmaster-quota-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let old = dir.join("sessions/2026/10/08");
        let new = dir.join("sessions/2026/10/10");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(old.join("rollout-a.jsonl"), "x").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(new.join("rollout-b.jsonl"), r#"{"timestamp":"2026-10-10T10:06:00.000Z","type":"event_msg","payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":81.0,"window_minutes":300}}}}"#).unwrap();
        let archived = dir.join("archived_sessions");
        std::fs::create_dir_all(&archived).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(archived.join("rollout-c.jsonl"), "no limits here").unwrap();
        assert_eq!(
            newest_rollouts(&dir),
            vec![
                archived.join("rollout-c.jsonl"),
                new.join("rollout-b.jsonl"),
                old.join("rollout-a.jsonl")
            ]
        );
        assert!((codex_limits(&dir).unwrap().windows[0].used_percent - 81.0).abs() < f64::EPSILON);
        assert!(codex_limits(Path::new("/nonexistent/yardmaster")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
