//! Reclaim v2 as the window shows it: the disk, groups of dev data, one target's items,
//! the clean preview, and the system Trash. Pure functions from `yardmaster-space`
//! types to serde payloads; every size, age, and sentence is worded here so the
//! frontend only draws (`app/src/types.ts` mirrors these shapes).

use std::fmt::Write as _;
use std::path::Path;

use serde::Serialize;
use yardmaster_core::config::{AppSettings, AutoClean};
use yardmaster_space::history::{self, Point, Span};
use yardmaster_space::{
    Class, CleanPlan, CleanReport, Disk, Group, Item, ItemState, RestoreReport, SpaceReport,
    Target, TargetReport, TrashBatch,
};

use yardmaster_agents::owner::{OwnerCommand, OwnerOutcome, OwnerPlan, OwnerStatus};

use crate::reclaim::ReclaimResult;
use crate::reclaim_schedule::AutoRun;
use crate::sessions::{size_label, tilde};
use crate::view::human_age;

/// Items listed for one target.
const ITEM_CAP: usize = 500;
/// Rows listed in a clean preview, for moved and for refused items each.
const PREVIEW_CAP: usize = 50;
const DAY_MS: u64 = 86_400_000;

/// The volume holding the home folder.
#[derive(Debug, Clone, Serialize)]
pub struct DiskView {
    /// Volume name.
    pub name: String,
    /// Capacity in bytes.
    pub total: u64,
    /// Free bytes.
    pub available: u64,
    /// Free bytes alone: `71.2 GB`.
    pub free: String,
    /// `71.2 GB free`.
    pub free_label: String,
    /// `460.0 GB`.
    pub total_label: String,
    /// Used share, 0 to 1.
    pub used_share: f64,
    /// Less than 15 % free.
    pub low: bool,
}

/// One target in a list.
#[derive(Debug, Clone, Serialize)]
pub struct TargetRow {
    /// The target's id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Group slug.
    pub group: String,
    /// `safe`, `review`, or `elsewhere`.
    pub class: String,
    /// `Safe to remove`, …
    pub class_label: String,
    /// Bytes on disk.
    pub bytes: u64,
    /// `1.5 GB`.
    pub size: String,
    /// Bytes of its safe, not-kept items.
    pub safe_bytes: u64,
    /// Bytes that moving it out frees once the Trash is emptied.
    pub frees: u64,
    /// Item count.
    pub items: usize,
    /// `9 items · changed today`.
    pub meta: String,
    /// Bytes relative to the largest target, 0 to 1.
    pub share: f64,
}

/// The biggest safe win, with its reason.
#[derive(Debug, Clone, Serialize)]
pub struct StartHere {
    /// The target.
    pub target: TargetRow,
    /// Why it is safe, from the catalog.
    pub why: String,
}

/// One group of targets.
#[derive(Debug, Clone, Serialize)]
pub struct GroupView {
    /// Group slug.
    pub id: String,
    /// Section label.
    pub label: String,
    /// Bytes of its targets.
    pub bytes: u64,
    /// `3.2 GB`.
    pub size: String,
    /// Bytes of its safe targets' safe, not-kept items.
    pub safe: u64,
    /// `safe` as text.
    pub safe_label: String,
    /// Ids of its safe targets with something to move: the group's clean selection
    /// (`Selection::Safe` with these ids, previewed first like every clean).
    pub safe_targets: Vec<String>,
    /// Its targets, largest first.
    pub targets: Vec<TargetRow>,
}

/// One suggestion in the overview's ranked list.
#[derive(Debug, Clone, Serialize)]
pub struct Suggestion {
    /// The target.
    pub target: TargetRow,
    /// `clean`: its safe items, one preview away; `review`: pick items on its page;
    /// `elsewhere`: its owner's command, previewed on its page.
    pub action: String,
    /// `3.1 GB safe to remove`, `12.4 GB · changed 3 months ago`, …
    pub headline: String,
    /// Why, from the catalog.
    pub why: String,
}

/// One row behind an overview number.
#[derive(Debug, Clone, Serialize)]
pub struct DrillRow {
    /// The target it opens, when it is one.
    pub target: Option<String>,
    /// Opens the Trash page.
    pub trash: bool,
    /// Its safe items can be cleaned from here (through the preview).
    pub cleanable: bool,
    /// Name.
    pub label: String,
    /// `3 items · changed today`.
    pub meta: String,
    /// Bytes behind the number.
    pub bytes: u64,
    /// `bytes` as text.
    pub size: String,
    /// Bytes relative to the row list's largest (or the disk), 0 to 1.
    pub share: f64,
}

/// What stands behind the overview's numbers.
#[derive(Debug, Clone, Serialize)]
pub struct Drill {
    /// Safe to clean: safe targets with safe items, by bytes.
    pub safe: Vec<DrillRow>,
    /// Worth reviewing: targets with items to review, by bytes.
    pub review: Vec<DrillRow>,
    /// Free now: the disk split into free, the Trash, measured dev data, the rest.
    pub free: Vec<DrillRow>,
}

/// The Reclaim overview.
#[derive(Debug, Clone, Serialize)]
pub struct SpacePayload {
    /// When the scan started, Unix ms (0 before the first one).
    pub measured_at_ms: u64,
    /// `Measured 4 minutes ago · 2.1 s`.
    pub measured: String,
    /// A scan is running.
    pub scanning: bool,
    /// The disk, when the OS reports it.
    pub disk: Option<DiskView>,
    /// Bytes that moving the safe items frees once the Trash is emptied.
    pub safe: u64,
    /// Bytes that moving the items to review first frees once the Trash is emptied.
    pub review: u64,
    /// Bytes cleaned up elsewhere.
    pub elsewhere: u64,
    /// Bytes measured.
    pub total: u64,
    /// Bytes in the system Trash that Yardmaster put there.
    pub trash: u64,
    /// `safe` as text.
    pub safe_label: String,
    /// `review` as text.
    pub review_label: String,
    /// `elsewhere` as text.
    pub elsewhere_label: String,
    /// `total` as text.
    pub total_label: String,
    /// `trash` as text.
    pub trash_label: String,
    /// What Yardmaster moved still takes room until the Trash is emptied; `None` when
    /// its moves hold nothing there.
    pub trash_note: Option<String>,
    /// One sentence.
    pub summary: String,
    /// The Quick clean button's text.
    pub quick_clean: Option<String>,
    /// The target with the most safe bytes.
    pub start_here: Option<StartHere>,
    /// Ranked suggestions: safe wins first, then old items worth a review, then what
    /// an owner's command can clean; at most eight.
    pub suggestions: Vec<Suggestion>,
    /// The rows behind Safe to clean, Worth reviewing, and Free now.
    pub drill: Drill,
    /// Groups with targets.
    pub groups: Vec<GroupView>,
}

/// Where to clean a target up when Yardmaster does not.
#[derive(Debug, Clone, Serialize)]
pub struct HandoffView {
    /// The owner's own command.
    pub command: Option<String>,
    /// The app that manages it.
    pub app: Option<String>,
    /// How to do it there.
    pub how: String,
    /// Yardmaster can run the command after a preview (`simctl delete unavailable`,
    /// `pnpm store prune`).
    pub runnable: bool,
}

/// One item of a target.
#[derive(Debug, Clone, Serialize)]
pub struct ItemRow {
    /// The target's id.
    pub target: String,
    /// The item's main path; the UI sends it back as a pick.
    pub path: String,
    /// The item's name.
    pub label: String,
    /// The main path with `~`, plus `and N more`.
    pub detail: String,
    /// `safe`, `review`, or `elsewhere`.
    pub class: String,
    /// `Safe to remove`, …
    pub class_label: String,
    /// Why it is never offered.
    pub keep: Option<String>,
    /// Why it is what it is, one short phrase (`Older than iOS 18.2`).
    pub note: Option<String>,
    /// Can be picked.
    pub movable: bool,
    /// Bytes on disk.
    pub bytes: u64,
    /// `1.2 GB`.
    pub size: String,
    /// `frees 1.2 GB`, when less than its size.
    pub frees: Option<String>,
    /// `changed 3 days ago`; empty when unknown.
    pub age: String,
    /// Every path that moves with it, with `~`, the main one first.
    pub paths: Vec<String>,
}

/// One target opened up.
#[derive(Debug, Clone, Serialize)]
pub struct TargetDetail {
    /// The list row.
    pub row: TargetRow,
    /// What it is.
    pub about: String,
    /// What happens when it goes.
    pub after: String,
    /// Where to clean it up, for targets Yardmaster does not move.
    pub handoff: Option<HandoffView>,
    /// Its folders with `~`.
    pub roots: Vec<String>,
    /// Set while its app runs.
    pub busy: Option<String>,
    /// Items, largest first, up to 500.
    pub items: Vec<ItemRow>,
    /// Items left out of `items`.
    pub more: usize,
    /// Items that can be picked.
    pub movable: usize,
    /// Pickable items of class safe.
    pub safe_items: usize,
}

/// One row of a clean preview.
#[derive(Debug, Clone, Serialize)]
pub struct CleanRow {
    /// The target's name.
    pub target_name: String,
    /// The item's name.
    pub label: String,
    /// The main path with `~`.
    pub detail: String,
    /// `Safe to remove`, …
    pub class_label: String,
    /// `1.2 GB`.
    pub size: String,
}

/// One item the plan leaves in place.
#[derive(Debug, Clone, Serialize)]
pub struct RefusedRow {
    /// The target's name.
    pub target_name: String,
    /// The item's name.
    pub label: String,
    /// Short phrase: `its app is running`.
    pub reason: String,
    /// `1.2 GB`.
    pub size: String,
}

/// A clean dry run.
#[derive(Debug, Clone, Serialize)]
pub struct CleanPreview {
    /// Hand back to `run_clean`.
    pub plan_id: u64,
    /// Items that will move.
    pub count: usize,
    /// Their bytes.
    pub bytes: u64,
    /// `3.4 GB`.
    pub size: String,
    /// `frees 2.9 GB`, when less than `size`.
    pub frees: Option<String>,
    /// The first 50 items.
    pub items: Vec<CleanRow>,
    /// Items left out of `items`.
    pub more: usize,
    /// The first 50 items that stay.
    pub refused: Vec<RefusedRow>,
    /// Refused items left out of `refused`.
    pub refused_more: usize,
    /// The Trash folder with `~`; empty when unknown.
    pub trash_dir: String,
    /// What the Trash move means.
    pub note: String,
}

/// One item in a Trash batch.
#[derive(Debug, Clone, Serialize)]
pub struct TrashItemRow {
    /// Index inside the batch, for restore.
    pub index: u32,
    /// The item's name.
    pub label: String,
    /// The target's name, or `AI agent data`.
    pub what: String,
    /// `1.2 GB`.
    pub size: String,
    /// `in_trash`, `restored`, `gone`, or `unknown`.
    pub state: String,
    /// `In the Trash`, …
    pub state_label: String,
    /// Can be put back.
    pub restorable: bool,
}

/// One move into the Trash.
#[derive(Debug, Clone, Serialize)]
pub struct TrashBatchRow {
    /// Batch id.
    pub id: String,
    /// `2 days ago`.
    pub when: String,
    /// `12 items · 3.4 GB`.
    pub title: String,
    /// Bytes still in the Trash.
    pub in_trash: u64,
    /// Any item is still in the Trash.
    pub restorable: bool,
    /// Its items.
    pub items: Vec<TrashItemRow>,
}

/// What Yardmaster moved to the Trash.
#[derive(Debug, Clone, Serialize)]
pub struct TrashPayload {
    /// The Trash folder with `~`.
    pub bin: String,
    /// Bytes still in the Trash.
    pub total: u64,
    /// `total` as text.
    pub total_label: String,
    /// Batches, newest first.
    pub batches: Vec<TrashBatchRow>,
    /// Things the journal reader could not do.
    pub notes: Vec<String>,
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn group_slug(group: Group) -> &'static str {
    match group {
        Group::AgentData => "agent_data",
        Group::Xcode => "xcode",
        Group::Android => "android",
        Group::PackageCaches => "package_caches",
        Group::Toolchains => "toolchains",
        Group::TestBrowsers => "test_browsers",
        Group::Editors => "editors",
        Group::LocalAi => "local_ai",
        Group::Containers => "containers",
        Group::Projects => "projects",
        Group::Downloads => "downloads",
        Group::AppCaches => "app_caches",
    }
}

fn class_slug(class: Class) -> &'static str {
    match class {
        Class::Safe => "safe",
        Class::Review => "review",
        Class::Elsewhere => "elsewhere",
    }
}

/// `changed today`, `changed yesterday`, `changed 9 days ago`, `changed 3 months ago`,
/// `changed 3 years ago` (from two years on).
fn changed_text(newest_ms: Option<u64>, now_ms: u64) -> Option<String> {
    let days = now_ms.saturating_sub(newest_ms?) / DAY_MS;
    Some(match days {
        0 => "changed today".to_owned(),
        1 => "changed yesterday".to_owned(),
        2..=59 => format!("changed {days} days ago"),
        60..=729 => format!(
            "changed {} ago",
            plural((days / 30) as usize, "month", "months")
        ),
        _ => format!(
            "changed {} ago",
            plural((days / 365) as usize, "year", "years")
        ),
    })
}

fn target_row(t: &TargetReport, largest: u64, now_ms: u64) -> TargetRow {
    let safe_bytes = t
        .items
        .iter()
        .filter(|i| i.class == Class::Safe && i.keep.is_none())
        .map(|i| i.measure.bytes)
        .sum();
    let mut parts = vec![plural(t.items.len(), "item", "items")];
    parts.extend(changed_text(t.total.newest_ms, now_ms));
    if t.total.frees < t.total.bytes {
        parts.push(format!("frees {}", size_label(t.total.frees)));
    }
    #[allow(clippy::cast_precision_loss)] // a ratio for a bar
    let share = if largest == 0 {
        0.0
    } else {
        t.total.bytes as f64 / largest as f64
    };
    TargetRow {
        id: t.id.to_owned(),
        name: t.name.to_owned(),
        group: group_slug(t.group).to_owned(),
        class: class_slug(t.class).to_owned(),
        class_label: t.class.label().to_owned(),
        bytes: t.total.bytes,
        size: size_label(t.total.bytes),
        safe_bytes,
        frees: t.total.frees,
        items: t.items.len(),
        meta: parts.join(" · "),
        share,
    }
}

fn measured_text(report: &SpaceReport, now_ms: u64) -> String {
    if report.measured_at_ms == 0 {
        return "Measuring…".to_owned();
    }
    let took = if report.took_ms < 1000 {
        format!("{} ms", report.took_ms)
    } else {
        #[allow(clippy::cast_precision_loss)] // display only
        let secs = report.took_ms as f64 / 1000.0;
        format!("{secs:.1} s")
    };
    format!(
        "Measured {} · {took}",
        human_age(now_ms / 1000, report.measured_at_ms / 1000)
    )
}

/// The disk card for `d`.
#[must_use]
pub fn disk_view(d: &Disk) -> DiskView {
    #[allow(clippy::cast_precision_loss)] // a ratio for a bar
    let used_share = if d.total == 0 {
        0.0
    } else {
        (d.total.saturating_sub(d.available) as f64 / d.total as f64).clamp(0.0, 1.0)
    };
    DiskView {
        name: d.name.clone(),
        total: d.total,
        available: d.available,
        free: size_label(d.available),
        free_label: format!("{} free", size_label(d.available)),
        total_label: size_label(d.total),
        used_share,
        low: u128::from(d.available) * 100 < u128::from(d.total) * 15,
    }
}

/// Beside the free space: what Yardmaster moved still takes room until the Trash is
/// emptied. `None` when its moves hold nothing there.
fn trash_note(trash_bytes: u64) -> Option<String> {
    (trash_bytes > 0).then(|| {
        format!(
            "{} moved to the Trash comes free once the Trash is emptied.",
            size_label(trash_bytes)
        )
    })
}

/// The overview: disk, totals, the best first step, and every group.
#[must_use]
pub fn overview(
    report: &SpaceReport,
    trash_bytes: u64,
    scanning: bool,
    now_ms: u64,
) -> SpacePayload {
    // What would come free, not bytes: a hard link shared with another target must not
    // be promised twice.
    let safe = report.frees_of(Class::Safe);
    let review = report.frees_of(Class::Review);
    let elsewhere = report.bytes_of(Class::Elsewhere);
    let total = report.bytes();
    let largest = report
        .targets
        .iter()
        .map(|t| t.total.bytes)
        .max()
        .unwrap_or(0);

    let disk = report.disk.as_ref().map(disk_view);

    let safe_label = size_label(safe);
    let summary = if report.targets.is_empty() {
        "Nothing Yardmaster knows about was found on this disk.".to_owned()
    } else if safe > 0 {
        format!(
            "Quick clean moves {safe_label} of caches and build data to the Trash. \
             Emptying the Trash frees the space."
        )
    } else {
        "Nothing is safe to clean right now.".to_owned()
    };

    let mut best: Option<(&TargetReport, u64)> = None;
    for t in &report.targets {
        let row = target_row(t, largest, now_ms);
        if row.safe_bytes > 0 && best.is_none_or(|(_, b)| row.safe_bytes > b) {
            best = Some((t, row.safe_bytes));
        }
    }
    let start_here = best.map(|(t, _)| StartHere {
        target: target_row(t, largest, now_ms),
        why: t.after.to_owned(),
    });

    let groups = group_views(report, largest, now_ms);
    let suggestions = suggestions(report, largest, now_ms);
    let drill = drill(report, trash_bytes, now_ms);

    SpacePayload {
        measured_at_ms: report.measured_at_ms,
        measured: measured_text(report, now_ms),
        scanning,
        disk,
        safe,
        review,
        elsewhere,
        total,
        trash: trash_bytes,
        quick_clean: (safe > 0).then(|| format!("Quick clean · {safe_label}")),
        safe_label,
        review_label: size_label(review),
        elsewhere_label: size_label(elsewhere),
        total_label: size_label(total),
        trash_label: size_label(trash_bytes),
        trash_note: trash_note(trash_bytes),
        summary,
        start_here,
        suggestions,
        drill,
        groups,
    }
}

/// Every group with targets, largest group first, each with its targets largest first
/// (ties by name, so the order is stable between scans).
fn group_views(report: &SpaceReport, largest: u64, now_ms: u64) -> Vec<GroupView> {
    let mut groups: Vec<GroupView> = Group::ALL
        .iter()
        .filter_map(|&g| {
            let mut targets: Vec<&TargetReport> = report
                .targets
                .iter()
                // A folder that exists but holds nothing is noise in the list.
                .filter(|t| t.group == g && t.total.bytes > 0)
                .collect();
            if targets.is_empty() {
                return None;
            }
            targets.sort_by(|a, b| {
                b.total
                    .bytes
                    .cmp(&a.total.bytes)
                    .then_with(|| a.name.cmp(b.name))
            });
            let bytes = targets.iter().map(|t| t.total.bytes).sum();
            let rows: Vec<TargetRow> = targets
                .into_iter()
                .map(|t| target_row(t, largest, now_ms))
                .collect();
            let safe_rows = rows
                .iter()
                .filter(|r| r.class == "safe" && r.safe_bytes > 0);
            let safe = safe_rows.clone().map(|r| r.safe_bytes).sum();
            Some(GroupView {
                id: group_slug(g).to_owned(),
                label: g.label().to_owned(),
                bytes,
                size: size_label(bytes),
                safe,
                safe_label: size_label(safe),
                safe_targets: safe_rows.map(|r| r.id.clone()).collect(),
                targets: rows,
            })
        })
        .collect();
    groups.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.label.cmp(&b.label)));
    groups
}

/// Suggestions kept in the list.
const SUGGESTION_CAP: usize = 8;
/// Safe wins among them, at most.
const SUGGEST_SAFE: usize = 5;
/// Review items suggested only from this size …
const SUGGEST_REVIEW_BYTES: u64 = 1_000_000_000;
/// … and only when nothing in them changed for this long.
const SUGGEST_REVIEW_IDLE_MS: u64 = 30 * DAY_MS;

/// Bytes of a target's items of `class` that are offered (not kept).
fn offered_bytes(t: &TargetReport, class: Class) -> u64 {
    t.items
        .iter()
        .filter(|i| i.class == class && i.keep.is_none())
        .map(|i| i.measure.bytes)
        .sum()
}

/// Newest write among a target's offered items of `class`.
fn offered_newest(t: &TargetReport, class: Class) -> Option<u64> {
    t.items
        .iter()
        .filter(|i| i.class == class && i.keep.is_none())
        .filter_map(|i| i.measure.newest_ms)
        .max()
}

/// The ranked list: the biggest safe wins (what Quick clean would move, target by
/// target), then review targets of 1 GB or more untouched for 30 days, then targets
/// whose owner's command Yardmaster can run after a preview. Each list is ordered by
/// bytes; the whole is capped at eight.
fn suggestions(report: &SpaceReport, largest: u64, now_ms: u64) -> Vec<Suggestion> {
    let mut safe: Vec<(&TargetReport, u64)> = report
        .targets
        .iter()
        .filter(|t| t.class == Class::Safe)
        .map(|t| (t, offered_bytes(t, Class::Safe)))
        .filter(|&(_, b)| b > 0)
        .collect();
    safe.sort_by_key(|&(t, b)| (std::cmp::Reverse(b), t.id));

    let mut review: Vec<(&TargetReport, u64)> = report
        .targets
        .iter()
        .filter(|t| t.class == Class::Review)
        .filter(|t| {
            offered_newest(t, Class::Review)
                .is_some_and(|n| now_ms.saturating_sub(n) >= SUGGEST_REVIEW_IDLE_MS)
        })
        .map(|t| (t, offered_bytes(t, Class::Review)))
        .filter(|&(_, b)| b >= SUGGEST_REVIEW_BYTES)
        .collect();
    review.sort_by_key(|&(t, b)| (std::cmp::Reverse(b), t.id));

    let mut owner: Vec<&TargetReport> = report
        .targets
        .iter()
        .filter(|t| {
            t.total.bytes > 0 && t.handoff.is_some() && OwnerCommand::for_target(t.id).is_some()
        })
        .collect();
    owner.sort_by_key(|t| (std::cmp::Reverse(t.total.bytes), t.id));

    let mut out: Vec<Suggestion> = safe
        .iter()
        .take(SUGGEST_SAFE)
        .map(|&(t, b)| Suggestion {
            target: target_row(t, largest, now_ms),
            action: "clean".to_owned(),
            headline: format!("{} safe to remove", size_label(b)),
            why: t.after.to_owned(),
        })
        .collect();
    out.extend(review.iter().map(|&(t, b)| {
        let mut headline = size_label(b);
        if let Some(changed) = changed_text(offered_newest(t, Class::Review), now_ms) {
            let _ = write!(headline, " · {changed}");
        }
        Suggestion {
            target: target_row(t, largest, now_ms),
            action: "review".to_owned(),
            headline,
            why: t.about.to_owned(),
        }
    }));
    out.extend(owner.iter().map(|t| {
        Suggestion {
            target: target_row(t, largest, now_ms),
            action: "elsewhere".to_owned(),
            headline: format!(
                "{} · its owner's command cleans it",
                size_label(t.total.bytes)
            ),
            why: t
                .handoff
                .as_ref()
                .map_or_else(|| t.after.to_owned(), |h| h.how.to_owned()),
        }
    }));
    // Leftover safe wins fill the rest.
    out.extend(safe.iter().skip(SUGGEST_SAFE).map(|&(t, b)| Suggestion {
        target: target_row(t, largest, now_ms),
        action: "clean".to_owned(),
        headline: format!("{} safe to remove", size_label(b)),
        why: t.after.to_owned(),
    }));
    out.truncate(SUGGESTION_CAP);
    out
}

#[allow(clippy::cast_precision_loss)] // a ratio for a bar
fn ratio(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64).clamp(0.0, 1.0)
    }
}

/// Rows for one class: each target with offered items of it, largest first.
fn drill_rows(report: &SpaceReport, class: Class, now_ms: u64) -> Vec<DrillRow> {
    let mut rows: Vec<(&TargetReport, u64, usize)> = report
        .targets
        .iter()
        .filter(|t| t.class == class)
        .map(|t| {
            let n = t
                .items
                .iter()
                .filter(|i| i.class == class && i.keep.is_none())
                .count();
            (t, offered_bytes(t, class), n)
        })
        .filter(|&(_, b, _)| b > 0)
        .collect();
    rows.sort_by_key(|&(t, b, _)| (std::cmp::Reverse(b), t.id));
    let largest = rows.first().map_or(0, |&(_, b, _)| b);
    rows.into_iter()
        .map(|(t, bytes, n)| {
            let mut meta = vec![t.group.label().to_owned(), plural(n, "item", "items")];
            meta.extend(changed_text(offered_newest(t, class), now_ms));
            DrillRow {
                target: Some(t.id.to_owned()),
                trash: false,
                cleanable: class == Class::Safe,
                label: t.name.to_owned(),
                meta: meta.join(" · "),
                bytes,
                size: size_label(bytes),
                share: ratio(bytes, largest),
            }
        })
        .collect()
}

/// The rows behind the three overview numbers.
fn drill(report: &SpaceReport, trash_bytes: u64, now_ms: u64) -> Drill {
    let total = report.bytes();
    let row = |label: &str, meta: String, bytes: u64, whole: u64| DrillRow {
        target: None,
        trash: false,
        cleanable: false,
        label: label.to_owned(),
        meta,
        bytes,
        size: size_label(bytes),
        share: ratio(bytes, whole),
    };
    let whole = report
        .disk
        .as_ref()
        .map_or(total.max(trash_bytes), |d| d.total);
    let mut free = Vec::new();
    if let Some(d) = &report.disk {
        free.push(row(
            "Free",
            format!("of {} on {}", size_label(d.total), d.name),
            d.available,
            whole,
        ));
    }
    if trash_bytes > 0 {
        free.push(DrillRow {
            trash: true,
            ..row(
                "In the Trash",
                "Moved by Yardmaster; frees when you empty the Trash".to_owned(),
                trash_bytes,
                whole,
            )
        });
    }
    free.push(row(
        "Dev data Yardmaster measured",
        format!(
            "{} safe · {} to review · {} cleaned elsewhere",
            size_label(report.frees_of(Class::Safe)),
            size_label(report.frees_of(Class::Review)),
            size_label(report.bytes_of(Class::Elsewhere)),
        ),
        total,
        whole,
    ));
    if let Some(d) = &report.disk {
        let used = d.total.saturating_sub(d.available);
        free.push(row(
            "Everything else",
            "Apps, documents, the system, and data Yardmaster does not know".to_owned(),
            used.saturating_sub(total).saturating_sub(trash_bytes),
            whole,
        ));
    }
    Drill {
        safe: drill_rows(report, Class::Safe, now_ms),
        review: drill_rows(report, Class::Review, now_ms),
        free,
    }
}

fn item_row(target: &str, item: &Item, now_ms: u64) -> ItemRow {
    let main = item.paths.first();
    let path = main.map_or_else(String::new, |p| p.to_string_lossy().into_owned());
    ItemRow {
        target: target.to_owned(),
        path,
        label: item.label.clone(),
        detail: String::new(),
        class: class_slug(item.class).to_owned(),
        class_label: item.class.label().to_owned(),
        keep: item.keep.clone(),
        note: item.note.clone(),
        movable: item.class != Class::Elsewhere && item.keep.is_none(),
        bytes: item.measure.bytes,
        size: size_label(item.measure.bytes),
        frees: (item.measure.frees < item.measure.bytes)
            .then(|| format!("frees {}", size_label(item.measure.frees))),
        age: changed_text(item.measure.newest_ms, now_ms).unwrap_or_default(),
        paths: Vec::new(),
    }
}

fn detail_text(paths: &[std::path::PathBuf], home: Option<&Path>) -> String {
    let Some(first) = paths.first() else {
        return String::new();
    };
    let mut text = tilde(first, home);
    if paths.len() > 1 {
        let _ = write!(text, " and {} more", paths.len() - 1);
    }
    text
}

/// One target with its items, or `None` for an unknown id. `owner_running` names the
/// owning program when it runs.
#[must_use]
pub fn target_detail(
    report: &SpaceReport,
    id: &str,
    owner_running: Option<&str>,
    now_ms: u64,
    home: Option<&Path>,
) -> Option<TargetDetail> {
    let t = report.targets.iter().find(|t| t.id == id)?;
    let largest = report
        .targets
        .iter()
        .map(|t| t.total.bytes)
        .max()
        .unwrap_or(0);
    let rows: Vec<ItemRow> = t
        .items
        .iter()
        .map(|i| {
            let mut row = item_row(t.id, i, now_ms);
            row.detail = detail_text(&i.paths, home);
            row.paths = i.paths.iter().map(|p| tilde(p, home)).collect();
            row
        })
        .collect();
    let movable = rows.iter().filter(|r| r.movable).count();
    let safe_items = rows
        .iter()
        .filter(|r| r.movable && r.class == "safe")
        .count();
    let more = rows.len().saturating_sub(ITEM_CAP);
    Some(TargetDetail {
        row: target_row(t, largest, now_ms),
        about: t.about.to_owned(),
        after: t.after.to_owned(),
        handoff: t.handoff.as_ref().map(|h| HandoffView {
            command: h.command.map(str::to_owned),
            app: h.app.map(str::to_owned),
            how: h.how.to_owned(),
            runnable: yardmaster_agents::owner::OwnerCommand::for_target(t.id).is_some(),
        }),
        roots: t.roots.iter().map(|r| tilde(r, home)).collect(),
        busy: owner_running
            .map(|name| format!("{name} is running. Nothing here moves until it quits.")),
        items: rows.into_iter().take(ITEM_CAP).collect(),
        more,
        movable,
        safe_items,
    })
}

/// The dry run as the window lists it.
#[must_use]
pub fn clean_preview(
    plan: &CleanPlan,
    plan_id: u64,
    trash_dir: &Path,
    home: Option<&Path>,
) -> CleanPreview {
    let items = plan.items();
    let refused = plan.refused();
    CleanPreview {
        plan_id,
        count: items.len(),
        bytes: plan.bytes(),
        size: size_label(plan.bytes()),
        frees: (plan.frees() < plan.bytes()).then(|| format!("frees {}", size_label(plan.frees()))),
        items: items
            .iter()
            .take(PREVIEW_CAP)
            .map(|i| CleanRow {
                target_name: i.target_name.clone(),
                label: i.label.clone(),
                detail: detail_text(&i.paths, home),
                class_label: i.class.label().to_owned(),
                size: size_label(i.measure.bytes),
            })
            .collect(),
        more: items.len().saturating_sub(PREVIEW_CAP),
        refused: refused
            .iter()
            .take(PREVIEW_CAP)
            .map(|r| RefusedRow {
                target_name: r.target_name.clone(),
                label: r.label.clone(),
                reason: r.reason.label().to_owned(),
                size: size_label(r.bytes),
            })
            .collect(),
        refused_more: refused.len().saturating_sub(PREVIEW_CAP),
        trash_dir: if trash_dir.as_os_str().is_empty() {
            String::new()
        } else {
            tilde(trash_dir, home)
        },
        note: "Moved to the Trash, not deleted. Emptying the Trash frees the space.".to_owned(),
    }
}

/// One thing an owner command will remove.
#[derive(Debug, Clone, Serialize)]
pub struct OwnerItemRow {
    /// `iPhone 14 (iOS 16.4)`.
    pub label: String,
    /// Its folder, home shortened.
    pub path: Option<String>,
    /// `1.2 GB`.
    pub size: String,
}

/// The dry run of an owner command, as the target page shows it before Run.
#[derive(Debug, Clone, Serialize)]
pub struct OwnerPreview {
    /// Sent back to run exactly this plan.
    pub plan_id: u64,
    /// The target id.
    pub target: String,
    /// The command line that will run, with the resolved binary.
    pub command: String,
    /// What it removes, when the owner lists that (simulators).
    pub items: Vec<OwnerItemRow>,
    /// The pnpm store, home shortened.
    pub store: Option<String>,
    /// Size of the listed items, or of the whole store now.
    pub total: String,
    /// What the command does and that it bypasses the Trash.
    pub note: String,
    /// Whether there is anything to run.
    pub ready: bool,
}

/// The finished run of an owner command.
#[derive(Debug, Clone, Serialize)]
pub struct OwnerResult {
    /// `done`, `partial`, `refused`, or `failed`.
    pub result: &'static str,
    /// One or two sentences.
    pub message: String,
    /// The end of the command's output, redacted; empty when it printed nothing.
    pub output: String,
}

/// The preview for `plan`.
#[must_use]
pub fn owner_preview(plan: &OwnerPlan, home: Option<&Path>) -> OwnerPreview {
    let command = plan.command();
    let ready = plan.ready();
    let note = if ready {
        command.note().to_owned()
    } else {
        "No simulator is unavailable; there is nothing for the command to delete.".to_owned()
    };
    OwnerPreview {
        plan_id: plan.planned_at_ms(),
        target: command.target().to_owned(),
        command: plan.command_line(),
        items: plan
            .items()
            .iter()
            .map(|i| OwnerItemRow {
                label: i.label.clone(),
                path: i.path.as_deref().map(|p| tilde(p, home)),
                size: size_label(i.bytes),
            })
            .collect(),
        store: plan.store().map(|p| tilde(p, home)),
        total: size_label(plan.bytes()),
        note,
        ready,
    }
}

/// One or two sentences for a finished owner command.
#[must_use]
pub fn owner_result(command: OwnerCommand, out: &OwnerOutcome) -> OwnerResult {
    let reason = out.reason.clone().unwrap_or_default();
    let (result, message) = match (out.status, command) {
        (OwnerStatus::Refused, _) => ("refused", format!("Nothing ran. {reason}")),
        (OwnerStatus::Done, OwnerCommand::SimctlDeleteUnavailable) => (
            "done",
            format!(
                "Xcode deleted {}, freeing {}.",
                plural(out.removed, "simulator", "simulators"),
                size_label(out.freed)
            ),
        ),
        (OwnerStatus::Done, OwnerCommand::PnpmStorePrune) => (
            "done",
            if out.freed > 0 {
                format!("pnpm pruned its store, freeing {}.", size_label(out.freed))
            } else {
                "pnpm pruned its store; every package left is in use.".to_owned()
            },
        ),
        (OwnerStatus::Partial, _) => (
            "partial",
            format!(
                "Xcode deleted {} ({}); still listed: {}.",
                plural(out.removed, "simulator", "simulators"),
                size_label(out.freed),
                out.remaining.join(", ")
            ),
        ),
        (OwnerStatus::Failed, _) => (
            "failed",
            if reason.is_empty() {
                "The command did not finish its work.".to_owned()
            } else {
                format!("The command failed: {reason}")
            },
        ),
    };
    // The listing decides done or partial; an error the command still printed (it
    // timed out after its work, say) is shown, never dropped.
    let message =
        if matches!(out.status, OwnerStatus::Done | OwnerStatus::Partial) && !reason.is_empty() {
            format!("{message} The command also reported: {reason}")
        } else {
            message
        };
    OwnerResult {
        result,
        message,
        output: out.output.clone(),
    }
}

/// One sentence for a finished clean.
#[must_use]
pub fn clean_result(report: &CleanReport) -> ReclaimResult {
    let moved = report.moved.len();
    let refused = report.refused.len();
    let failed = report.failed.len();
    if moved == 0 && refused == 0 && failed == 0 {
        return ReclaimResult {
            result: "nothing",
            message: "Nothing to move.".to_owned(),
        };
    }
    let mut message = if moved > 0 {
        format!(
            "Moved {} ({}) to the Trash.",
            plural(moved, "item", "items"),
            size_label(report.bytes)
        )
    } else {
        "Nothing moved.".to_owned()
    };
    if refused > 0 {
        let _ = write!(message, " {refused} left in place.");
    }
    if let Some(first) = report.failed.first() {
        let _ = write!(
            message,
            " {failed} could not move: {}: {}.",
            first.label, first.error
        );
    }
    let result = if moved == 0 {
        "nothing"
    } else if refused == 0 && failed == 0 {
        "done"
    } else {
        "partial"
    };
    ReclaimResult { result, message }
}

/// The Trash journal as batches, newest first. `name_of` maps a target id to its name.
#[must_use]
pub fn trash_payload(
    batches: &[TrashBatch],
    notes: Vec<String>,
    bin: &Path,
    name_of: &dyn Fn(&str) -> Option<String>,
    now_ms: u64,
    home: Option<&Path>,
) -> TrashPayload {
    let mut sorted: Vec<&TrashBatch> = batches.iter().collect();
    sorted.sort_by_key(|a| std::cmp::Reverse(a.at_ms));
    let total: u64 = batches.iter().map(|b| b.bytes_in_trash).sum();
    let batches = sorted
        .into_iter()
        .map(|b| {
            let bytes: u64 = b.items.iter().map(|i| i.bytes).sum();
            TrashBatchRow {
                id: b.id.clone(),
                when: human_age(now_ms / 1000, b.at_ms / 1000),
                title: format!(
                    "{} · {}",
                    plural(b.items.len(), "item", "items"),
                    size_label(bytes)
                ),
                in_trash: b.bytes_in_trash,
                restorable: b.items.iter().any(|i| i.state == ItemState::InTrash),
                items: b
                    .items
                    .iter()
                    .map(|i| {
                        let (state, state_label) = match i.state {
                            ItemState::InTrash => ("in_trash", "In the Trash".to_owned()),
                            ItemState::Restored { at_ms } => (
                                "restored",
                                format!("Put back {}", human_age(now_ms / 1000, at_ms / 1000)),
                            ),
                            ItemState::Gone => ("gone", "No longer in the Trash".to_owned()),
                            ItemState::Unknown => ("unknown", "Unknown".to_owned()),
                        };
                        TrashItemRow {
                            index: i.item,
                            label: i.label.clone(),
                            what: name_of(&i.what).unwrap_or_else(|| {
                                if i.what.starts_with("agent-") {
                                    "AI agent data".to_owned()
                                } else {
                                    i.what.clone()
                                }
                            }),
                            size: size_label(i.bytes),
                            state: state.to_owned(),
                            state_label,
                            restorable: i.state == ItemState::InTrash,
                        }
                    })
                    .collect(),
            }
        })
        .collect();
    TrashPayload {
        bin: tilde(bin, home),
        total,
        total_label: size_label(total),
        batches,
        notes,
    }
}

/// One sentence for a finished restore.
#[must_use]
pub fn restore_result(report: &RestoreReport) -> ReclaimResult {
    let n = report.restored.len();
    let failed = report.failed.len();
    let mut message = if n > 0 {
        let bytes: u64 = report.restored.iter().map(|(_, b)| b).sum();
        format!(
            "Put back {} ({}).",
            plural(n, "item", "items"),
            size_label(bytes)
        )
    } else if failed > 0 {
        "Nothing put back.".to_owned()
    } else {
        "Nothing to put back.".to_owned()
    };
    if let Some((name, why)) = report.failed.first() {
        let _ = write!(message, " {failed} could not be put back: {name}: {why}.");
    }
    if n == 0 && failed == 0 {
        if let Some((name, why)) = report.skipped.first() {
            let _ = write!(message, " {name}: {why}.");
        }
    }
    let result = if n == 0 {
        "nothing"
    } else if failed == 0 {
        "done"
    } else {
        "partial"
    };
    ReclaimResult { result, message }
}

/// One bar of the growth chart: bytes per class on the newest measured day of its
/// days.
#[derive(Debug, Clone, Serialize)]
pub struct GrowthBar {
    /// First day of the bar, `2026-12-04`.
    pub key: String,
    /// Under the bar: `Fri`, `Dec`.
    pub label: String,
    /// Under the bar when the chart is dense: `4 Dec`.
    pub sub: String,
    /// The hover readout: `Fri 4 Dec · 61.2 GB`, `Fri 4 Dec · not measured`.
    pub title: String,
    /// Bytes of safe targets.
    pub safe: u64,
    /// Bytes of review targets.
    pub review: u64,
    /// Bytes of targets cleaned up elsewhere.
    pub elsewhere: u64,
    /// The three sizes as text, in the same order.
    pub value_labels: Vec<String>,
    /// The total as text, empty when not measured.
    pub value: String,
    /// The newest bar.
    pub current: bool,
}

/// A target whose size moved over the span.
#[derive(Debug, Clone, Serialize)]
pub struct GrowthRow {
    /// Target id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// `safe`, `review`, or `elsewhere`.
    pub class: String,
    /// `Safe to remove`, …
    pub class_label: String,
    /// `+3.1 GB` or `−1.2 GB`.
    pub delta: String,
    /// It grew.
    pub grew: bool,
    /// Its size at the newest point.
    pub size: String,
    /// Its page exists in the current scan.
    pub on_disk: bool,
}

/// One bar per bucket of `span`, split by class; unmeasured buckets are empty.
/// The bars of `span` from the bucket holding the first recorded day on: days before
/// the history began are left out rather than drawn as empty bars (nothing was
/// measured then because nothing was recording), so with no point there are none.
fn growth_bars(
    points: &[Point],
    span: Span,
    today: i64,
    class_of: &dyn Fn(&str) -> Option<Class>,
) -> Vec<GrowthBar> {
    let Some(first) = points
        .iter()
        .filter_map(|p| history::day_number(&p.day))
        .min()
    else {
        return Vec::new();
    };
    let buckets: Vec<_> = history::buckets(points, span, today)
        .into_iter()
        .filter(|b| b.last >= first)
        .collect();
    let last = buckets.len().saturating_sub(1);
    buckets
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let (mut safe, mut review, mut elsewhere) = (0, 0, 0);
            if let Some(p) = b.point.and_then(|i| points.get(i)) {
                for (id, bytes) in &p.targets {
                    match class_of(id) {
                        Some(Class::Safe) => safe += bytes,
                        Some(Class::Review) => review += bytes,
                        Some(Class::Elsewhere) => elsewhere += bytes,
                        None => {}
                    }
                }
            }
            let measured = b.point.is_some();
            let total = safe + review + elsewhere;
            let (y, m, _) = history::civil(b.first);
            let (label, sub, when) = match span {
                Span::Month => (
                    WEEKDAYS[history::weekday(b.first) as usize].to_owned(),
                    day_label(b.first),
                    format!(
                        "{} {}",
                        WEEKDAYS[history::weekday(b.first) as usize],
                        day_label(b.first)
                    ),
                ),
                Span::Quarter => (
                    day_label(b.last),
                    day_label(b.last),
                    format!("{} \u{2013} {}", day_label(b.first), day_label(b.last)),
                ),
                Span::Year => (
                    MONTHS[month_index(m)].to_owned(),
                    MONTHS[month_index(m)].to_owned(),
                    format!("{} {y}", MONTH_NAMES[month_index(m)]),
                ),
            };
            GrowthBar {
                key: history::day_string(b.first),
                label,
                sub,
                title: if measured {
                    format!("{when} · {}", size_label(total))
                } else {
                    format!("{when} · not measured")
                },
                safe,
                review,
                elsewhere,
                value_labels: [safe, review, elsewhere].map(size_label).to_vec(),
                value: if measured {
                    size_label(total)
                } else {
                    String::new()
                },
                current: i == last,
            }
        })
        .collect()
}

/// The growth chart and what moved, for one span.
#[derive(Debug, Clone, Serialize)]
pub struct GrowthPayload {
    /// The span shown.
    pub span: Span,
    /// Bars, oldest first, from the first recorded day on (none before it).
    pub bars: Vec<GrowthBar>,
    /// Bars the whole span has (30, 13, or 12): the chart keeps that spacing and
    /// leaves the days before the history began blank.
    pub slots: usize,
    /// `History starts on 4 Dec`, when the history began inside the span; `History
    /// starts with the next scan` when there is none.
    pub starts: Option<String>,
    /// `Dev data grew 4.2 GB since 4 Nov.`; `None` with fewer than two measured days.
    pub summary: Option<String>,
    /// Shown while the history is short.
    pub note: Option<String>,
    /// Largest growth first (then the largest shrinking), at most five.
    pub fastest: Vec<GrowthRow>,
}

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
/// Changes smaller than this are not listed.
const GROWTH_FLOOR: u64 = 1 << 20;
const GROWTH_ROWS: usize = 5;

fn month_index(m: u32) -> usize {
    (m.clamp(1, 12) - 1) as usize
}

/// `4 Dec`.
fn day_label(n: i64) -> String {
    let (_, m, d) = history::civil(n);
    format!("{d} {}", MONTHS[month_index(m)])
}

/// `+3.1 GB`, `−1.2 GB`.
fn delta_label(delta: i128) -> String {
    let bytes = u64::try_from(delta.unsigned_abs()).unwrap_or(u64::MAX);
    format!(
        "{}{}",
        if delta < 0 { '\u{2212}' } else { '+' },
        size_label(bytes)
    )
}

/// The growth chart of `span` ending on day number `today`, from `points` (oldest
/// first). Classes and names come from the catalog (`targets`); ids it no longer has
/// are left out. `report` is the current scan, for which rows link to a page.
#[must_use]
pub fn growth(
    points: &[Point],
    span: Span,
    today: i64,
    targets: &[Target],
    report: Option<&SpaceReport>,
) -> GrowthPayload {
    let class_of = |id: &str| targets.iter().find(|t| t.id == id).map(|t| t.class);
    let bars = growth_bars(points, span, today, &class_of);

    let first_day = span.first_day(today);
    let in_span = points
        .iter()
        .filter(|p| history::day_number(&p.day).is_some_and(|d| d >= first_day && d <= today))
        .count();
    let slots = history::buckets(&[], span, today).len();
    let first_point = points
        .iter()
        .filter_map(|p| history::day_number(&p.day))
        .min();
    let starts = match first_point {
        None => Some("History starts with the next scan".to_owned()),
        Some(d) if bars.len() < slots => Some(format!("History starts on {}", day_label(d))),
        Some(_) => None,
    };
    let note = (in_span < 2).then(|| {
        "Yardmaster records one point a day while it runs; growth shows from the second day."
            .to_owned()
    });

    let mut summary = None;
    let mut fastest = Vec::new();
    if let Some((from, changes)) = history::changes(points, first_day) {
        let (a, b) = (&points[from], &points[points.len() - 1]);
        let known = |p: &Point| -> u64 {
            p.targets
                .iter()
                .filter(|(id, _)| class_of(id).is_some())
                .map(|(_, v)| v)
                .sum()
        };
        let delta = i128::from(known(b)) - i128::from(known(a));
        let since = history::day_number(&a.day).map_or_else(|| a.day.clone(), day_label);
        summary = Some(match delta {
            d if d.unsigned_abs() < u128::from(GROWTH_FLOOR) => {
                format!("Dev data has not changed since {since}.")
            }
            d if d > 0 => format!(
                "Dev data grew {} since {since}.",
                size_label(u64::try_from(d).unwrap_or(u64::MAX))
            ),
            d => format!(
                "Dev data shrank {} since {since}.",
                size_label(u64::try_from(d.unsigned_abs()).unwrap_or(u64::MAX))
            ),
        });
        let listed = |grew: bool| {
            changes.iter().filter(move |c| {
                c.delta().unsigned_abs() >= u128::from(GROWTH_FLOOR) && (c.delta() > 0) == grew
            })
        };
        let mut shrank: Vec<_> = listed(false).collect();
        shrank.sort_by_key(|c| c.delta());
        for c in listed(true).chain(shrank).take(GROWTH_ROWS) {
            let Some(t) = targets.iter().find(|t| t.id == c.id) else {
                continue;
            };
            fastest.push(GrowthRow {
                id: c.id.clone(),
                name: t.name.to_owned(),
                class: class_slug(t.class).to_owned(),
                class_label: t.class.label().to_owned(),
                delta: delta_label(c.delta()),
                grew: c.delta() > 0,
                size: size_label(c.after),
                on_disk: report
                    .is_some_and(|r| r.targets.iter().any(|x| x.id == c.id && x.total.bytes > 0)),
            });
        }
    }

    GrowthPayload {
        span,
        bars,
        slots,
        starts,
        summary,
        note,
        fastest,
    }
}

/// A safe target auto clean may move.
#[derive(Debug, Clone, Serialize)]
pub struct AutoTarget {
    /// Target id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Its group's label.
    pub group: String,
    /// Its size in the last scan; `None` when it is not on this machine.
    pub size: Option<String>,
    /// The user ticked it.
    pub ticked: bool,
}

/// One target of the pending preview.
#[derive(Debug, Clone, Serialize)]
pub struct AutoPreviewTarget {
    /// Target id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// What the next run would move from it: `1.2 GB`.
    pub size: String,
}

/// What the first run found instead of moving it: the plan the next run executes.
#[derive(Debug, Clone, Serialize)]
pub struct AutoPreview {
    /// `Next run moves about 3.1 GB`.
    pub summary: String,
    /// Per target, biggest first.
    pub targets: Vec<AutoPreviewTarget>,
}

/// A target auto clean skips because the user put one of its items back.
#[derive(Debug, Clone, Serialize)]
pub struct AutoSkipped {
    /// Target id.
    pub id: String,
    /// Its name.
    pub name: String,
}

/// Auto clean for Settings: the last run, the next, the preview, what is skipped, and
/// the targets to tick.
#[derive(Debug, Clone, Serialize)]
pub struct AutoCleanStatus {
    /// `Last ran 3 days ago: moved 12 items (2.1 GB) to the Trash.`
    pub last: Option<String>,
    /// `Next run in about 4 days.`; `None` while off.
    pub next: Option<String>,
    /// The preview the next run follows; `None` while off or when it held nothing.
    pub preview: Option<AutoPreview>,
    /// Targets auto clean skips after a restore, in the order it learned them.
    pub skipped: Vec<AutoSkipped>,
    /// Every safe target in the catalog, in list order.
    pub targets: Vec<AutoTarget>,
}

/// `Next run in about 4 days.` for `left_ms` to go.
fn next_run_in(left_ms: u64) -> String {
    match left_ms / 3_600_000 {
        0 => "Next run in a few minutes.".to_owned(),
        h @ 1..=47 => format!(
            "Next run in about {}.",
            plural(usize::try_from(h).unwrap_or(usize::MAX), "hour", "hours")
        ),
        h => format!(
            "Next run in about {}.",
            plural(usize::try_from(h / 24).unwrap_or(usize::MAX), "day", "days")
        ),
    }
}

/// The pending preview of `state` for Settings; `None` when it held nothing to move.
fn auto_preview_view(state: &crate::reclaim_schedule::AutoState) -> Option<AutoPreview> {
    let p = state.preview.as_ref().filter(|p| p.items > 0)?;
    Some(AutoPreview {
        summary: format!("Next run moves about {}", size_label(p.bytes)),
        targets: p
            .targets
            .iter()
            .map(|t| AutoPreviewTarget {
                id: t.id.clone(),
                name: t.name.clone(),
                size: size_label(t.bytes),
            })
            .collect(),
    })
}

/// The targets `state` skips, named from the catalog (the id when it is gone).
fn auto_skipped_view(
    state: &crate::reclaim_schedule::AutoState,
    targets: &[Target],
) -> Vec<AutoSkipped> {
    state
        .skipped
        .iter()
        .map(|id| AutoSkipped {
            id: id.clone(),
            name: targets
                .iter()
                .find(|t| t.id == id)
                .map_or_else(|| id.clone(), |t| t.name.to_owned()),
        })
        .collect()
}

/// Auto clean's status from the settings, the last run on record, the schedule state
/// on disk, the catalog, the last scan, and the free bytes now.
#[must_use]
pub fn auto_status(
    settings: &AppSettings,
    last: Option<&AutoRun>,
    targets: &[Target],
    report: Option<&SpaceReport>,
    free: Option<u64>,
    now_ms: u64,
) -> AutoCleanStatus {
    auto_status_with(
        settings,
        last,
        &crate::reclaim_schedule::current_state(),
        targets,
        report,
        free,
        now_ms,
    )
}

/// [`auto_status`] with the schedule `state` given.
#[must_use]
pub fn auto_status_with(
    settings: &AppSettings,
    last: Option<&AutoRun>,
    state: &crate::reclaim_schedule::AutoState,
    targets: &[Target],
    report: Option<&SpaceReport>,
    free: Option<u64>,
    now_ms: u64,
) -> AutoCleanStatus {
    let last_text = last.map(|run| {
        let when = human_age(now_ms / 1000, run.at_ms / 1000);
        let mut text = if run.moved == 0 {
            format!("Last ran {when}: nothing to move.")
        } else {
            format!(
                "Last ran {when}: moved {} ({}) to the Trash.",
                plural(run.moved, "item", "items"),
                size_label(run.bytes)
            )
        };
        if run.refused > 0 {
            let _ = write!(text, " {} stayed in place.", run.refused);
        }
        text
    });
    let ticked = |id: &str| settings.auto_clean_targets.iter().any(|t| t == id);
    let any_ticked = targets.iter().any(|t| {
        t.class == Class::Safe && ticked(t.id) && !state.skipped.iter().any(|s| s == t.id)
    });
    let off = settings.auto_clean == AutoClean::Off;
    // The last run or preview starts the interval; else the moment it was turned on.
    let from = last
        .map(|r| r.at_ms)
        .max(state.preview.as_ref().map(|p| p.at_ms))
        .or(state.armed_ms);
    let next = match settings.auto_clean {
        AutoClean::Off => None,
        _ if !any_ticked => Some("Tick at least one cache below.".to_owned()),
        mode @ (AutoClean::Daily | AutoClean::Weekly | AutoClean::Monthly) => {
            let gap = match mode {
                AutoClean::Daily => crate::reclaim_schedule::DAY_MS,
                AutoClean::Weekly => crate::reclaim_schedule::WEEK_MS,
                _ => crate::reclaim_schedule::MONTH_MS,
            };
            Some(match from {
                None => format!(
                    "First run {} after it was turned on.",
                    match mode {
                        AutoClean::Daily => "a day",
                        AutoClean::Weekly => "a week",
                        _ => "a month",
                    }
                ),
                Some(at) => next_run_in(at.saturating_add(gap).saturating_sub(now_ms)),
            })
        }
        AutoClean::LowSpace => {
            let limit = format!("{} GB", settings.low_space_gb);
            Some(match free {
                Some(f) => format!(
                    "Runs when free space falls under {limit} ({} free now), at most once a day.",
                    size_label(f)
                ),
                None => format!("Runs when free space falls under {limit}, at most once a day."),
            })
        }
    };
    let size_of = |id: &str| {
        report
            .and_then(|r| r.targets.iter().find(|t| t.id == id))
            .filter(|t| t.total.bytes > 0)
            .map(|t| size_label(t.total.bytes))
    };
    AutoCleanStatus {
        last: last_text,
        next,
        preview: auto_preview_view(state).filter(|_| !off),
        skipped: auto_skipped_view(state, targets),
        targets: targets
            .iter()
            .filter(|t| t.class == Class::Safe)
            .map(|t| AutoTarget {
                id: t.id.to_owned(),
                name: t.name.to_owned(),
                group: t.group.label().to_owned(),
                size: size_of(t.id),
                ticked: ticked(t.id),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use yardmaster_space::{CleanFailure, Cleaned, Disk, Handoff, Measure, TrashedItem};

    const NOW: u64 = 1_800_000_000_000;
    const GB: u64 = 1024 * 1024 * 1024;

    fn measure(bytes: u64, newest_days: Option<u64>) -> Measure {
        Measure {
            bytes,
            frees: bytes,
            files: 3,
            newest_ms: newest_days.map(|d| NOW - d * DAY_MS),
            unreadable: 0,
        }
    }

    fn item(label: &str, class: Class, bytes: u64) -> Item {
        Item {
            paths: vec![PathBuf::from(format!("/home/u/cache/{label}"))],
            label: label.to_owned(),
            class,
            keep: None,
            note: None,
            measure: measure(bytes, Some(0)),
        }
    }

    fn target(id: &'static str, group: Group, class: Class, items: Vec<Item>) -> TargetReport {
        let mut total = Measure::default();
        for i in &items {
            total.add(&i.measure);
        }
        TargetReport {
            id,
            group,
            name: id,
            about: "About it.",
            after: "It comes back.",
            class,
            handoff: None,
            roots: vec![PathBuf::from("/home/u/cache")],
            items,
            total,
        }
    }

    fn report(targets: Vec<TargetReport>) -> SpaceReport {
        SpaceReport {
            measured_at_ms: NOW - 4 * 60_000,
            took_ms: 2100,
            disk: Some(Disk {
                name: "Macintosh HD".to_owned(),
                mount: PathBuf::from("/"),
                total: 460 * GB,
                available: 71 * GB,
            }),
            targets,
        }
    }

    fn sample() -> SpaceReport {
        report(vec![
            target(
                "npm",
                Group::PackageCaches,
                Class::Safe,
                vec![item("a", Class::Safe, GB)],
            ),
            target(
                "derived",
                Group::Xcode,
                Class::Safe,
                vec![item("p1", Class::Safe, 3 * GB), item("p2", Class::Safe, GB)],
            ),
            target(
                "avd",
                Group::Android,
                Class::Review,
                vec![item("pixel", Class::Review, 10 * GB)],
            ),
            target(
                "gradle",
                Group::PackageCaches,
                Class::Safe,
                vec![item("g", Class::Safe, 2 * GB)],
            ),
        ])
    }

    #[test]
    fn totals_summary_and_quick_clean() {
        let p = overview(&sample(), 5 * GB, false, NOW);
        assert_eq!(p.safe, 7 * GB);
        assert_eq!(p.review, 10 * GB);
        assert_eq!(p.elsewhere, 0);
        assert_eq!(p.total, 17 * GB);
        assert_eq!(p.safe_label, "7.0 GB");
        assert_eq!(p.trash_label, "5.0 GB");
        assert_eq!(
            p.trash_note.as_deref(),
            Some("5.0 GB moved to the Trash comes free once the Trash is emptied.")
        );
        assert!(overview(&sample(), 0, false, NOW).trash_note.is_none());
        assert_eq!(
            p.summary,
            "Quick clean moves 7.0 GB of caches and build data to the Trash. \
             Emptying the Trash frees the space."
        );
        assert_eq!(p.quick_clean.as_deref(), Some("Quick clean · 7.0 GB"));
        assert_eq!(p.measured, "Measured 4 minutes ago · 2.1 s");
        let d = p.disk.expect("disk");
        assert_eq!(d.free_label, "71.0 GB free");
        assert!(!d.low);
        assert!((d.used_share - (389.0 / 460.0)).abs() < 1e-9);
    }

    #[test]
    fn totals_sum_what_would_come_free_not_bytes() {
        let mut shared = item("linked", Class::Safe, 4 * GB);
        shared.measure.frees = GB; // hard-linked from another target
        let mut review = item("models", Class::Review, 6 * GB);
        review.measure.frees = 2 * GB;
        let r = report(vec![
            target("bun", Group::PackageCaches, Class::Safe, vec![shared]),
            target("m", Group::LocalAi, Class::Review, vec![review]),
        ]);
        let p = overview(&r, 0, false, NOW);
        assert_eq!(p.safe, GB);
        assert_eq!(p.review, 2 * GB);
        assert_eq!(p.total, 10 * GB, "the on-disk total stays bytes");
    }

    #[test]
    fn nothing_safe_and_empty_reports() {
        let r = report(vec![target(
            "avd",
            Group::Android,
            Class::Review,
            vec![item("pixel", Class::Review, GB)],
        )]);
        let p = overview(&r, 0, false, NOW);
        assert_eq!(p.summary, "Nothing is safe to clean right now.");
        assert!(p.quick_clean.is_none());
        assert!(p.start_here.is_none());

        let mut empty = report(vec![]);
        empty.measured_at_ms = 0;
        empty.disk.as_mut().expect("disk").available = 10 * GB;
        let p = overview(&empty, 0, true, NOW);
        assert_eq!(
            p.summary,
            "Nothing Yardmaster knows about was found on this disk."
        );
        assert_eq!(p.measured, "Measuring…");
        assert!(p.scanning);
        assert!(p.disk.expect("disk").low);
        assert!(p.groups.is_empty(), "{:?}", p.groups);
    }

    #[test]
    fn groups_and_targets_are_ordered() {
        let p = overview(&sample(), 0, false, NOW);
        let ids: Vec<&str> = p.groups.iter().map(|g| g.id.as_str()).collect();
        // Largest group first: android 10 GB, xcode 4 GB, package caches 3 GB.
        assert_eq!(ids, ["android", "xcode", "package_caches"]);
        let pkg = &p.groups[2];
        assert_eq!(pkg.label, "Package caches");
        assert_eq!(pkg.bytes, 3 * GB);
        let names: Vec<&str> = pkg.targets.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["gradle", "npm"]);
        // Largest target is avd (10 GB).
        assert!((p.groups[0].targets[0].share - 1.0).abs() < 1e-9);
        assert!((pkg.targets[1].share - 0.1).abs() < 1e-9);
        assert_eq!(pkg.targets[0].group, "package_caches");
        assert_eq!(p.groups[0].targets[0].class, "review");
        assert_eq!(p.groups[0].targets[0].class_label, "Review first");
    }

    #[test]
    fn equal_sizes_are_ordered_by_name() {
        let r = report(vec![
            target(
                "yarn",
                Group::PackageCaches,
                Class::Safe,
                vec![item("y", Class::Safe, GB)],
            ),
            target(
                "bun",
                Group::PackageCaches,
                Class::Safe,
                vec![item("b", Class::Safe, GB)],
            ),
            target(
                "derived",
                Group::Xcode,
                Class::Safe,
                vec![item("d", Class::Safe, 2 * GB)],
            ),
        ]);
        let p = overview(&r, 0, false, NOW);
        let ids: Vec<&str> = p.groups.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, ["package_caches", "xcode"], "ties by label");
        let names: Vec<&str> = p.groups[0]
            .targets
            .iter()
            .map(|t| t.name.as_str())
            .collect();
        assert_eq!(names, ["bun", "yarn"]);
    }

    #[test]
    fn start_here_is_the_biggest_safe_target() {
        let p = overview(&sample(), 0, false, NOW);
        let s = p.start_here.expect("start here");
        assert_eq!(s.target.id, "derived");
        assert_eq!(s.target.safe_bytes, 4 * GB);
        assert_eq!(s.why, "It comes back.");
    }

    #[test]
    fn groups_carry_their_safe_selection() {
        let p = overview(&sample(), 0, false, NOW);
        let caches = p
            .groups
            .iter()
            .find(|g| g.id == "package_caches")
            .expect("caches");
        assert_eq!(caches.safe, 3 * GB);
        assert_eq!(caches.safe_targets, ["gradle", "npm"]);
        let android = p
            .groups
            .iter()
            .find(|g| g.id == "android")
            .expect("android");
        assert_eq!(android.safe, 0);
        assert!(
            android.safe_targets.is_empty(),
            "{:?}",
            android.safe_targets
        );
    }

    #[test]
    fn suggestions_rank_safe_then_old_review_then_owner() {
        let mut old = item("old", Class::Review, 4 * GB);
        old.measure = measure(4 * GB, Some(90));
        let mut fresh = item("fresh", Class::Review, 9 * GB);
        fresh.measure = measure(9 * GB, Some(3));
        let mut kept = item("kept", Class::Safe, 40 * GB);
        kept.keep = Some("In use".to_owned());
        let mut store = target(
            "pnpm-store",
            Group::PackageCaches,
            Class::Elsewhere,
            vec![item("store", Class::Elsewhere, 6 * GB)],
        );
        store.handoff = Some(Handoff {
            command: Some("pnpm store prune"),
            app: None,
            how: "Run pnpm store prune.",
        });
        let r = report(vec![
            target(
                "npm",
                Group::PackageCaches,
                Class::Safe,
                vec![item("a", Class::Safe, GB)],
            ),
            target(
                "derived",
                Group::Xcode,
                Class::Safe,
                vec![item("d", Class::Safe, 3 * GB)],
            ),
            target("kept", Group::Toolchains, Class::Safe, vec![kept]),
            target("archives", Group::Xcode, Class::Review, vec![old]),
            target("avd", Group::Android, Class::Review, vec![fresh]),
            store,
        ]);
        let p = overview(&r, 0, false, NOW);
        let ids: Vec<(&str, &str)> = p
            .suggestions
            .iter()
            .map(|s| (s.target.id.as_str(), s.action.as_str()))
            .collect();
        assert_eq!(
            ids,
            [
                ("derived", "clean"),
                ("npm", "clean"),
                ("archives", "review"),
                ("pnpm-store", "elsewhere"),
            ]
        );
        assert_eq!(p.suggestions[0].headline, "3.0 GB safe to remove");
        assert_eq!(p.suggestions[2].headline, "4.0 GB · changed 3 months ago");
        assert_eq!(p.suggestions[3].why, "Run pnpm store prune.");
        assert_eq!(
            p.start_here.map(|s| s.target.id),
            Some(p.suggestions[0].target.id.clone())
        );
    }

    #[test]
    fn drill_lists_what_stands_behind_each_number() {
        let p = overview(&sample(), 5 * GB, false, NOW);
        let safe: Vec<(&str, u64, bool)> = p
            .drill
            .safe
            .iter()
            .map(|r| (r.target.as_deref().unwrap_or(""), r.bytes, r.cleanable))
            .collect();
        assert_eq!(
            safe,
            [
                ("derived", 4 * GB, true),
                ("gradle", 2 * GB, true),
                ("npm", GB, true)
            ]
        );
        assert_eq!(
            p.drill.safe[0].meta,
            "Xcode and simulators · 2 items · changed today"
        );
        assert!((p.drill.safe[1].share - 0.5).abs() < 1e-9);
        assert_eq!(p.drill.review.len(), 1);
        assert!(!p.drill.review[0].cleanable);

        let free: Vec<(&str, u64, bool)> = p
            .drill
            .free
            .iter()
            .map(|r| (r.label.as_str(), r.bytes, r.trash))
            .collect();
        assert_eq!(
            free,
            [
                ("Free", 71 * GB, false),
                ("In the Trash", 5 * GB, true),
                ("Dev data Yardmaster measured", 17 * GB, false),
                ("Everything else", (389 - 17 - 5) * GB, false),
            ]
        );
    }

    #[test]
    fn start_here_ignores_kept_items() {
        let mut kept = item("k", Class::Safe, 50 * GB);
        kept.keep = Some("The default toolchain".to_owned());
        let r = report(vec![
            target("big", Group::Toolchains, Class::Safe, vec![kept]),
            target(
                "small",
                Group::Editors,
                Class::Safe,
                vec![item("s", Class::Safe, GB)],
            ),
        ]);
        let p = overview(&r, 0, false, NOW);
        assert_eq!(p.start_here.expect("start").target.id, "small");
    }

    #[test]
    fn meta_wording() {
        let t = |days: Option<u64>, n: usize| {
            let items: Vec<Item> = (0..n)
                .map(|i| {
                    let mut it = item(&format!("i{i}"), Class::Safe, GB);
                    it.measure.newest_ms = days.map(|d| NOW - d * DAY_MS - 1000);
                    it
                })
                .collect();
            target("t", Group::Editors, Class::Safe, items)
        };
        let meta = |tr: &TargetReport| target_row(tr, tr.total.bytes, NOW).meta;
        assert_eq!(meta(&t(Some(0), 1)), "1 item · changed today");
        assert_eq!(meta(&t(Some(1), 2)), "2 items · changed yesterday");
        assert_eq!(meta(&t(Some(9), 2)), "2 items · changed 9 days ago");
        assert_eq!(meta(&t(Some(59), 2)), "2 items · changed 59 days ago");
        assert_eq!(meta(&t(Some(60), 2)), "2 items · changed 2 months ago");
        assert_eq!(
            meta(&t(Some(30 * 13), 2)),
            "2 items · changed 13 months ago"
        );
        assert_eq!(
            meta(&t(Some(365 * 3 + 100), 2)),
            "2 items · changed 3 years ago"
        );
        assert_eq!(meta(&t(None, 1)), "1 item");

        let mut shared = t(Some(0), 1);
        shared.total.frees = GB / 2;
        assert_eq!(meta(&shared), "1 item · changed today · frees 512.0 MB");
    }

    #[test]
    fn detail_busy_movable_keep_and_elsewhere() {
        let mut kept = item("stable", Class::Review, GB);
        kept.keep = Some("The default toolchain".to_owned());
        let mut multi = item("pixel", Class::Review, 2 * GB);
        multi.paths.push(PathBuf::from("/home/u/cache/pixel.ini"));
        let mut t = target(
            "tool",
            Group::Toolchains,
            Class::Review,
            vec![multi, kept, item("old", Class::Safe, GB)],
        );
        t.handoff = Some(Handoff {
            command: Some("xcrun simctl delete unavailable"),
            app: Some("Xcode"),
            how: "Delete them in Xcode.",
        });
        let r = report(vec![t]);
        let d = target_detail(&r, "tool", Some("Xcode"), NOW, Some(Path::new("/home/u")))
            .expect("detail");
        assert_eq!(
            d.busy.as_deref(),
            Some("Xcode is running. Nothing here moves until it quits.")
        );
        assert_eq!(d.movable, 2);
        assert_eq!(d.safe_items, 1);
        assert_eq!(d.items[0].detail, "~/cache/pixel and 1 more");
        assert_eq!(d.items[0].path, "/home/u/cache/pixel");
        assert!(d.items[0].movable);
        assert!(!d.items[1].movable);
        assert_eq!(d.items[1].keep.as_deref(), Some("The default toolchain"));
        assert_eq!(d.roots, ["~/cache"]);
        assert_eq!(d.handoff.expect("handoff").app.as_deref(), Some("Xcode"));
        assert_eq!(d.items[0].age, "changed today");
        assert!(target_detail(&r, "nope", None, NOW, None).is_none());

        let elsewhere = report(vec![target(
            "sims",
            Group::Xcode,
            Class::Elsewhere,
            vec![item("s", Class::Elsewhere, GB)],
        )]);
        let d = target_detail(&elsewhere, "sims", None, NOW, None).expect("detail");
        assert_eq!(d.movable, 0);
        assert!(d.busy.is_none());
        assert!(!d.items[0].movable);
    }

    #[test]
    fn detail_caps_items() {
        let items: Vec<Item> = (0..503)
            .map(|i| item(&format!("i{i}"), Class::Safe, 1024))
            .collect();
        let r = report(vec![target("many", Group::Editors, Class::Safe, items)]);
        let d = target_detail(&r, "many", None, NOW, None).expect("detail");
        assert_eq!(d.items.len(), 500);
        assert_eq!(d.more, 3);
        assert_eq!(d.movable, 503);
    }

    fn trashed(item: u32, what: &str, state: ItemState) -> TrashedItem {
        TrashedItem {
            batch: "b1".to_owned(),
            item,
            what: what.to_owned(),
            label: format!("thing{item}"),
            bytes: GB,
            paths: vec![],
            state,
        }
    }

    #[test]
    fn trash_states_and_names() {
        let old = TrashBatch {
            id: "b0".to_owned(),
            at_ms: NOW - 10 * DAY_MS,
            bytes_in_trash: 0,
            items: vec![trashed(0, "npm", ItemState::Gone)],
        };
        let new = TrashBatch {
            id: "b1".to_owned(),
            at_ms: NOW - 2 * DAY_MS,
            bytes_in_trash: GB,
            items: vec![
                trashed(0, "npm", ItemState::InTrash),
                trashed(
                    1,
                    "agent-claude-code",
                    ItemState::Restored {
                        at_ms: NOW - 3 * DAY_MS,
                    },
                ),
                trashed(2, "weird", ItemState::Unknown),
            ],
        };
        let names = |id: &str| (id == "npm").then(|| "npm cache".to_owned());
        let p = trash_payload(
            &[old, new],
            vec!["a note".to_owned()],
            Path::new("/home/u/.Trash"),
            &names,
            NOW,
            Some(Path::new("/home/u")),
        );
        assert_eq!(p.bin, "~/.Trash");
        assert_eq!(p.total, GB);
        assert_eq!(p.total_label, "1.0 GB");
        assert_eq!(p.batches[0].id, "b1");
        assert_eq!(p.batches[0].when, "2 days ago");
        assert_eq!(p.batches[0].title, "3 items · 3.0 GB");
        assert!(p.batches[0].restorable);
        assert!(!p.batches[1].restorable);
        let it = &p.batches[0].items;
        assert_eq!(it[0].what, "npm cache");
        assert_eq!(it[0].state, "in_trash");
        assert_eq!(it[0].state_label, "In the Trash");
        assert!(it[0].restorable);
        assert_eq!(it[1].what, "AI agent data");
        assert_eq!(it[1].state, "restored");
        assert_eq!(it[1].state_label, "Put back 3 days ago");
        assert!(!it[1].restorable);
        assert_eq!(it[2].what, "weird");
        assert_eq!(it[2].state_label, "Unknown");
        assert_eq!(p.batches[1].items[0].state_label, "No longer in the Trash");
        assert_eq!(p.notes, ["a note"]);
    }

    fn cleaned(n: usize) -> Vec<Cleaned> {
        (0..n)
            .map(|i| Cleaned {
                target: "npm".to_owned(),
                label: format!("l{i}"),
                paths: vec![PathBuf::from(format!("/home/u/.npm/l{i}"))],
                bytes: GB,
            })
            .collect()
    }

    #[test]
    fn owner_result_wording() {
        let outcome =
            |status, removed, remaining: &[&str], freed, reason: Option<&str>| OwnerOutcome {
                status,
                reason: reason.map(str::to_owned),
                removed,
                remaining: remaining.iter().map(|s| (*s).to_owned()).collect(),
                freed,
                output: String::new(),
            };
        let sim = OwnerCommand::SimctlDeleteUnavailable;
        let done = owner_result(sim, &outcome(OwnerStatus::Done, 2, &[], 3 * GB, None));
        assert_eq!(done.result, "done");
        assert_eq!(done.message, "Xcode deleted 2 simulators, freeing 3.0 GB.");
        let partial = owner_result(
            sim,
            &outcome(OwnerStatus::Partial, 1, &["iPhone 14 (iOS 16.4)"], GB, None),
        );
        assert_eq!(
            partial.message,
            "Xcode deleted 1 simulator (1.0 GB); still listed: iPhone 14 (iOS 16.4)."
        );
        let refused = owner_result(
            OwnerCommand::PnpmStorePrune,
            &outcome(
                OwnerStatus::Refused,
                0,
                &[],
                0,
                Some("pnpm is running (pid 4)."),
            ),
        );
        assert_eq!(refused.result, "refused");
        assert_eq!(refused.message, "Nothing ran. pnpm is running (pid 4).");
        let pruned = owner_result(
            OwnerCommand::PnpmStorePrune,
            &outcome(OwnerStatus::Done, 0, &[], 0, None),
        );
        assert_eq!(
            pruned.message,
            "pnpm pruned its store; every package left is in use."
        );
        let late = owner_result(
            sim,
            &outcome(
                OwnerStatus::Done,
                1,
                &[],
                GB,
                Some("xcrun did not finish within 300 s and was stopped"),
            ),
        );
        assert_eq!(
            late.message,
            "Xcode deleted 1 simulator, freeing 1.0 GB. The command also reported: xcrun did \
             not finish within 300 s and was stopped"
        );
    }

    #[test]
    fn clean_result_wording() {
        let none = clean_result(&CleanReport::default());
        assert_eq!(none.result, "nothing");
        assert_eq!(none.message, "Nothing to move.");

        let done = clean_result(&CleanReport {
            moved: cleaned(2),
            bytes: 2 * GB,
            ..CleanReport::default()
        });
        assert_eq!(done.result, "done");
        assert_eq!(done.message, "Moved 2 items (2.0 GB) to the Trash.");

        let refused = yardmaster_space::CleanRefused {
            target: "npm".to_owned(),
            target_name: "npm".to_owned(),
            label: "x".to_owned(),
            paths: vec![],
            bytes: 1,
            reason: yardmaster_space::CleanRefusal::Gone,
        };
        let failure = CleanFailure {
            target: "npm".to_owned(),
            label: "bad".to_owned(),
            error: "denied".to_owned(),
        };
        let partial = clean_result(&CleanReport {
            moved: cleaned(1),
            refused: vec![refused.clone()],
            failed: vec![failure.clone()],
            bytes: GB,
            ..CleanReport::default()
        });
        assert_eq!(partial.result, "partial");
        assert_eq!(
            partial.message,
            "Moved 1 item (1.0 GB) to the Trash. 1 left in place. 1 could not move: bad: denied."
        );

        let stuck = clean_result(&CleanReport {
            refused: vec![refused],
            failed: vec![failure],
            ..CleanReport::default()
        });
        assert_eq!(stuck.result, "nothing");
        assert_eq!(
            stuck.message,
            "Nothing moved. 1 left in place. 1 could not move: bad: denied."
        );
    }

    #[test]
    fn restore_result_wording() {
        let done = restore_result(&RestoreReport {
            restored: vec![("a".to_owned(), GB), ("b".to_owned(), GB)],
            ..RestoreReport::default()
        });
        assert_eq!(done.result, "done");
        assert_eq!(done.message, "Put back 2 items (2.0 GB).");

        let partial = restore_result(&RestoreReport {
            restored: vec![("a".to_owned(), GB)],
            failed: vec![("b".to_owned(), "exists".to_owned())],
            ..RestoreReport::default()
        });
        assert_eq!(partial.result, "partial");
        assert_eq!(
            partial.message,
            "Put back 1 item (1.0 GB). 1 could not be put back: b: exists."
        );

        let nothing = restore_result(&RestoreReport {
            skipped: vec![("c".to_owned(), "already restored".to_owned())],
            ..RestoreReport::default()
        });
        assert_eq!(nothing.result, "nothing");
        assert_eq!(nothing.message, "Nothing to put back. c: already restored.");

        let failed = restore_result(&RestoreReport {
            failed: vec![("b".to_owned(), "exists".to_owned())],
            ..RestoreReport::default()
        });
        assert_eq!(failed.result, "nothing");
        assert_eq!(
            failed.message,
            "Nothing put back. 1 could not be put back: b: exists."
        );
    }

    #[test]
    fn clean_preview_from_a_real_plan() {
        use std::fs;
        use std::time::{Duration, SystemTime};
        use yardmaster_space::{Env, Os, Selection, Target, Unit};

        let root = std::env::temp_dir().join(format!("ym-space-view-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let home = root.join("home");
        let cache = home.join(".npm/_cacache");
        fs::create_dir_all(&cache).expect("mkdir");
        fs::write(cache.join("a"), "aaaa").expect("write");
        let hour_ago = SystemTime::now() - Duration::from_secs(3600);
        for p in [cache.join("a"), cache.clone()] {
            // Windows sets times only through a handle that may write attributes, and
            // opens a folder only with backup semantics.
            let mut options = fs::OpenOptions::new();
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                // FILE_WRITE_ATTRIBUTES, FILE_FLAG_BACKUP_SEMANTICS
                options.access_mode(0x100).custom_flags(0x0200_0000);
            }
            #[cfg(not(windows))]
            options.read(true);
            options
                .open(&p)
                .expect("open")
                .set_modified(hour_ago)
                .expect("age");
        }
        let target = Target {
            id: "npm",
            group: Group::PackageCaches,
            name: "npm cache",
            about: "",
            after: "",
            class: Class::Safe,
            unit: Unit::Whole,
            paths: vec![cache.clone()],
            owners: &[],
            handoff: None,
        };
        let env = Env::new(&home, Os::Mac, &[]);
        let plan =
            yardmaster_space::plan_clean(&[target], &env, &Selection::Safe { targets: None });
        let preview = clean_preview(&plan, 7, &home.join(".Trash"), Some(&home));
        assert_eq!(preview.plan_id, 7);
        assert_eq!(preview.count + preview.refused.len(), 1);
        assert_eq!(preview.trash_dir, "~/.Trash");
        assert!(preview.note.starts_with("Moved to the Trash"));
        if let Some(row) = preview.items.first() {
            assert_eq!(row.target_name, "npm cache");
            assert_eq!(row.detail, "~/.npm/_cacache");
        }
        let empty = clean_preview(&plan, 8, Path::new(""), None);
        assert_eq!(empty.trash_dir, "");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn growth_starts_at_the_first_recorded_day() {
        let today = history::day_number("2026-12-06").unwrap();
        let point = |day: &str| Point {
            day: day.to_owned(),
            at_ms: 0,
            disk_total: None,
            disk_free: None,
            targets: std::collections::BTreeMap::new(),
        };

        let none = growth(&[], Span::Month, today, &[], None);
        assert!(none.bars.is_empty(), "{:?}", none.bars);
        assert_eq!(none.slots, 30);
        assert_eq!(
            none.starts.as_deref(),
            Some("History starts with the next scan")
        );

        // Recording began on 4 Dec: 4, 5 (not measured), and 6 Dec, nothing before.
        let points = [point("2026-12-04"), point("2026-12-06")];
        let month = growth(&points, Span::Month, today, &[], None);
        assert_eq!(month.bars.len(), 3);
        assert_eq!(month.bars[0].key, "2026-12-04");
        assert!(month.bars[1].value.is_empty(), "a day the app did not run");
        assert!(month.bars[2].current);
        assert_eq!(month.starts.as_deref(), Some("History starts on 4 Dec"));
        assert!(month.note.is_none(), "two points in the span");

        // Weeks: the week holding 4 Dec is the first bar.
        let quarter = growth(&points[..1], Span::Quarter, today, &[], None);
        assert_eq!(quarter.slots, 13);
        assert_eq!(quarter.bars.len(), 1);
        assert!(quarter.note.is_some(), "one point says growth comes later");

        // A history longer than the span fills it and needs no start line.
        let old = [point("2026-01-02"), point("2026-12-06")];
        let full = growth(&old, Span::Month, today, &[], None);
        assert_eq!(full.bars.len(), 30);
        assert!(full.starts.is_none());
    }
}
