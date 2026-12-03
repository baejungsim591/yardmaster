//! `yardmaster hygiene --since-last`: which groups of this scan are new compared with
//! the app's record of full scans (`data_dir()/hygiene/scans.json`).
//!
//! A pure read. The CLI never records a run: recording would move the app's baseline,
//! so a credential the CLI saw first would never be announced by the next scheduled
//! scan, and a partial scan (`--agent`, `--sessions-only`) would make every other
//! finding look new to the app afterwards.

use yardmaster_agents::hygiene::{ScanLog, SecretReport};
use yardmaster_agents::usage::ms_rfc3339;

use crate::plural;

/// The comparison of one report with the record.
pub(super) struct SinceLast {
    /// The latest run on record: when it finished and whether the schedule started it.
    /// `None` when nothing is on record.
    latest: Option<(u64, bool)>,
    /// Per group of the report, in order.
    marks: Vec<bool>,
}

impl SinceLast {
    /// Read the record under the app's data folder (empty when there is none).
    pub(super) fn load(report: &SecretReport) -> Self {
        let log = yardmaster_core::config::data_dir()
            .map(|d| ScanLog::load(&d))
            .unwrap_or_default();
        Self::new(&log, report)
    }

    pub(super) fn new(log: &ScanLog, report: &SecretReport) -> Self {
        Self {
            latest: log.latest().map(|r| (r.at_ms, r.scheduled)),
            marks: report
                .groups
                .iter()
                .map(|g| log.is_new_to_record(&g.fingerprint))
                .collect(),
        }
    }

    pub(super) fn is_new(&self, group: usize) -> bool {
        self.marks.get(group).copied().unwrap_or(false)
    }

    fn new_count(&self) -> usize {
        self.marks.iter().filter(|m| **m).count()
    }

    /// Whether group `group` decides the exit code: with a record, only a new one does;
    /// without one there is nothing to compare against, so every group does.
    pub(super) fn counts(&self, group: usize) -> bool {
        self.latest.is_none() || self.is_new(group)
    }

    /// The sentence under the summary line.
    pub(super) fn sentence(&self) -> String {
        match self.latest {
            None => "No earlier scan is on record, so nothing can be marked new. The \
                     Yardmaster app records a full scan when you scan in Hygiene or turn on \
                     the scheduled scan; this command only reads that record."
                .to_owned(),
            Some((at_ms, scheduled)) => format!(
                "{} new since the last recorded scan ({}{}).",
                plural(self.new_count(), "credential", "credentials"),
                minute_utc(at_ms),
                if scheduled { ", scheduled" } else { "" },
            ),
        }
    }

    /// `report` as JSON with `is_new` on every group and a top-level `since_last`.
    pub(super) fn json(&self, report: &SecretReport) -> serde_json::Result<serde_json::Value> {
        let mut value = serde_json::to_value(report)?;
        if let Some(groups) = value.get_mut("groups").and_then(|g| g.as_array_mut()) {
            for (i, group) in groups.iter_mut().enumerate() {
                if let Some(obj) = group.as_object_mut() {
                    obj.insert("is_new".into(), self.is_new(i).into());
                }
            }
        }
        if let Some(obj) = value.as_object_mut() {
            obj.insert(
                "since_last".into(),
                serde_json::json!({
                    "recorded": self.latest.is_some(),
                    "last_scan_at": self.latest.map(|(at, _)| ms_rfc3339(at)),
                    "last_scan_scheduled": self.latest.map(|(_, s)| s),
                    "new": self.new_count(),
                }),
            );
        }
        Ok(value)
    }
}

/// `2026-12-02 14:05 UTC` from milliseconds since the Unix epoch.
fn minute_utc(ms: u64) -> String {
    let text = ms_rfc3339(ms);
    match text.get(..16) {
        Some(minute) => format!("{} UTC", minute.replacen('T', " ", 1)),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use yardmaster_agents::hygiene::{Confidence, ScanRun, ScannedGroup, SecretGroup, SecretKind};

    use super::*;

    const HOUR: u64 = 3_600_000;
    const AT: u64 = 1_764_684_300_000; // 2025-12-02T14:05:00Z

    fn group(fp: &str) -> SecretGroup {
        SecretGroup {
            kind: SecretKind::KnownToken,
            confidence: Confidence::High,
            label: "GitHub token".into(),
            key: None,
            fingerprint: fp.into(),
            hits: Vec::new(),
            sessions: 0,
            files: 1,
        }
    }

    fn recorded(fp: &str) -> ScannedGroup {
        ScannedGroup {
            fingerprint: fp.into(),
            kind: SecretKind::KnownToken,
            confidence: Confidence::High,
            label: "GitHub token".into(),
        }
    }

    fn report() -> SecretReport {
        SecretReport {
            groups: vec![group("aaaaaaaaaaaa"), group("bbbbbbbbbbbb")],
            ..SecretReport::default()
        }
    }

    #[test]
    fn no_record_marks_nothing_and_every_group_counts() {
        let since = SinceLast::new(&ScanLog::default(), &report());
        assert!(!since.is_new(0) && !since.is_new(1));
        assert!(since.counts(0) && since.counts(1));
        assert!(since.sentence().starts_with("No earlier scan is on record"));
        let json = since.json(&report()).expect("json");
        assert_eq!(json["since_last"]["recorded"], false);
        assert_eq!(json["since_last"]["last_scan_at"], serde_json::Value::Null);
        assert_eq!(json["groups"][0]["is_new"], false);
    }

    #[test]
    fn a_record_marks_unseen_groups_and_only_they_count() {
        let mut log = ScanLog::default();
        log.record(ScanRun {
            at_ms: AT - HOUR,
            scheduled: false,
            groups: vec![recorded("aaaaaaaaaaaa")],
            ..ScanRun::default()
        });
        log.record(ScanRun {
            at_ms: AT,
            scheduled: true,
            groups: vec![recorded("aaaaaaaaaaaa")],
            ..ScanRun::default()
        });
        let since = SinceLast::new(&log, &report());
        assert!(!since.is_new(0) && since.is_new(1));
        assert!(!since.counts(0) && since.counts(1));
        assert_eq!(
            since.sentence(),
            "1 credential new since the last recorded scan (2025-12-02 14:05 UTC, scheduled)."
        );
        let json = since.json(&report()).expect("json");
        assert_eq!(json["groups"][1]["is_new"], true);
        assert_eq!(json["since_last"]["new"], 1);
        assert_eq!(json["since_last"]["last_scan_scheduled"], true);
        assert_eq!(
            json["since_last"]["last_scan_at"],
            "2025-12-02T14:05:00.000Z"
        );
    }
}
