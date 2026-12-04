//! `yardmaster reclaim`: what development left on this disk, read-only. Everything is
//! measured by `yardmaster_space`; this module filters, orders, and prints. Nothing is
//! moved or deleted here.

use anyhow::{bail, Context};
use comfy_table::{Cell, CellAlignment};
use yardmaster_space::{
    catalog, scan, Class, Env, Group, Item, ScanOptions, SpaceReport, Target, TargetReport,
};

use super::{human_bytes, ui};

/// Items printed per target with `--items` before folding the rest.
const SHOWN: usize = 20;

const DAY_MS: u64 = 86_400_000;

/// The snake_case name of a group, as `--group` and the JSON output spell it.
pub(crate) fn group_name(group: Group) -> &'static str {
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

/// Parses `--group`; the error lists the valid names.
pub(crate) fn parse_group(text: &str) -> Result<Group, String> {
    let wanted = text.trim().to_ascii_lowercase().replace('-', "_");
    Group::ALL
        .into_iter()
        .find(|g| group_name(*g) == wanted)
        .ok_or_else(|| {
            let names: Vec<&str> = Group::ALL.into_iter().map(group_name).collect();
            format!("unknown group `{text}`; valid groups: {}", names.join(", "))
        })
}

/// `today`, `3 days ago`, `4 months ago`, `2 years ago`; empty when unknown.
pub(crate) fn age_text(newest_ms: Option<u64>, now_ms: u64) -> String {
    let Some(ms) = newest_ms else {
        return String::new();
    };
    let days = now_ms.saturating_sub(ms) / DAY_MS;
    let unit = |n: u64, one: &str| {
        if n == 1 {
            format!("1 {one} ago")
        } else {
            format!("{n} {one}s ago")
        }
    };
    match days {
        0 => "today".to_owned(),
        1..=59 => unit(days, "day"),
        60..=729 => unit(days / 30, "month"),
        _ => unit(days / 365, "year"),
    }
}

/// The Frees column: only when freeing differs from the size by more than 5 %.
pub(crate) fn frees_text(bytes: u64, frees: u64) -> String {
    if bytes.abs_diff(frees).saturating_mul(20) > bytes {
        human_bytes(frees)
    } else {
        String::new()
    }
}

/// The report's targets in print order: `Group::ALL` order, largest first inside a group.
pub(crate) fn ordered(report: &SpaceReport) -> Vec<&TargetReport> {
    let mut targets: Vec<&TargetReport> = report.targets.iter().collect();
    targets.sort_by_key(|t| {
        let group = Group::ALL
            .iter()
            .position(|g| *g == t.group)
            .unwrap_or(usize::MAX);
        (group, std::cmp::Reverse(t.total.bytes))
    });
    targets
}

fn right(text: &str) -> Cell {
    Cell::new(text).set_alignment(CellAlignment::Right)
}

fn item_rows(target: &TargetReport, now_ms: u64) -> Vec<Vec<Cell>> {
    let mut items: Vec<&Item> = target.items.iter().collect();
    items.sort_by_key(|i| std::cmp::Reverse(i.measure.bytes));
    let mut rows: Vec<Vec<Cell>> = items
        .iter()
        .take(SHOWN)
        .map(|item| {
            let note = match (&item.keep, item.class == target.class) {
                (Some(reason), _) => reason.clone(),
                (None, false) => item.class.label().to_owned(),
                (None, true) => String::new(),
            };
            vec![
                Cell::new(""),
                Cell::new(format!("  {}", super::truncate(&item.label, 60))),
                Cell::new(note),
                Cell::new(""),
                right(&human_bytes(item.measure.bytes)),
                right(&frees_text(item.measure.bytes, item.measure.frees)),
                Cell::new(age_text(item.measure.newest_ms, now_ms)),
            ]
        })
        .collect();
    if items.len() > SHOWN {
        rows.push(vec![
            Cell::new(""),
            Cell::new(format!("  {}", ui::more(items.len() - SHOWN, "", ""))),
        ]);
    }
    rows
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn print_handoff(target: &TargetReport) {
    let Some(handoff) = &target.handoff else {
        return;
    };
    println!("{}: {}", target.name, handoff.how);
    if let Some(app) = handoff.app {
        println!("  in {app}");
    }
    if let Some(command) = handoff.command {
        println!("  run:  {command}");
    }
}

fn print_text(report: &SpaceReport, items: bool, handoffs: bool) {
    let now = now_ms();
    if let Some(disk) = &report.disk {
        println!(
            "{} · {} free of {}",
            disk.name,
            human_bytes(disk.available),
            human_bytes(disk.total)
        );
    }
    let targets = ordered(report);
    if targets.is_empty() {
        println!("Nothing found.");
    } else {
        let mut table = ui::table();
        table.set_header(vec![
            "GROUP",
            "TARGET",
            "CLASS",
            "ITEMS",
            "SIZE",
            "FREES",
            "LAST CHANGE",
        ]);
        let mut last_group = None;
        for t in &targets {
            let group = if last_group == Some(t.group) {
                String::new()
            } else {
                t.group.label().to_owned()
            };
            last_group = Some(t.group);
            let elsewhere = t.class == Class::Elsewhere;
            table.add_row(vec![
                Cell::new(group),
                Cell::new(t.name),
                Cell::new(t.class.label()),
                right(&t.items.len().to_string()),
                right(&human_bytes(t.total.bytes)),
                right(&if elsewhere {
                    String::new()
                } else {
                    frees_text(t.total.bytes, t.total.frees)
                }),
                Cell::new(age_text(t.total.newest_ms, now)),
            ]);
            if items {
                for row in item_rows(t, now) {
                    table.add_row(row);
                }
            }
        }
        println!("{table}");
    }
    println!(
        "{} {} · {} {} · {} {} · measured in {:.1} s",
        Class::Safe.label(),
        human_bytes(report.bytes_of(Class::Safe)),
        Class::Review.label(),
        human_bytes(report.bytes_of(Class::Review)),
        Class::Elsewhere.label(),
        human_bytes(report.bytes_of(Class::Elsewhere)),
        f64::from(u32::try_from(report.took_ms / 100).unwrap_or(u32::MAX)) / 10.0
    );
    if items || handoffs {
        for t in targets.iter().filter(|t| t.class == Class::Elsewhere) {
            println!();
            print_handoff(t);
        }
    }
    println!();
    println!("Nothing was moved. Cleaning comes from the app's Reclaim tab.");
}

/// Ids the scan should cover: `--target` (checked against the catalog) and/or `--group`.
fn selection(
    catalog: &[Target],
    group: Option<Group>,
    target: Option<&str>,
) -> anyhow::Result<Option<Vec<String>>> {
    if let Some(id) = target {
        let Some(found) = catalog.iter().find(|t| t.id == id) else {
            let ids: Vec<&str> = catalog.iter().map(|t| t.id).collect();
            bail!("unknown target `{id}`; valid targets: {}", ids.join(", "));
        };
        if group.is_some_and(|g| g != found.group) {
            bail!(
                "target `{id}` is in group {}, not the one given by --group",
                group_name(found.group)
            );
        }
        return Ok(Some(vec![id.to_owned()]));
    }
    Ok(group.map(|g| {
        catalog
            .iter()
            .filter(|t| t.group == g)
            .map(|t| t.id.to_owned())
            .collect()
    }))
}

pub(crate) fn reclaim(
    json: bool,
    group: Option<Group>,
    target: Option<&str>,
    items: bool,
    threads: usize,
) -> anyhow::Result<()> {
    let env = Env::current().context("cannot find the home folder")?;
    let targets = catalog(&env);
    let only = selection(&targets, group, target)?;
    let report = scan(&targets, &env, &ScanOptions { only, threads });
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print_text(&report, items, target.is_some());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use yardmaster_space::Measure;

    fn target(id: &'static str, group: Group, bytes: u64) -> TargetReport {
        TargetReport {
            id,
            group,
            name: id,
            about: "",
            after: "",
            class: Class::Safe,
            handoff: None,
            roots: vec![],
            items: vec![],
            total: Measure {
                bytes,
                ..Measure::default()
            },
        }
    }

    #[test]
    fn ages_read_plainly() {
        let now = 1_000 * DAY_MS;
        assert_eq!(age_text(None, now), "");
        assert_eq!(age_text(Some(now - 1000), now), "today");
        assert_eq!(age_text(Some(now - DAY_MS), now), "1 day ago");
        assert_eq!(age_text(Some(now - 3 * DAY_MS), now), "3 days ago");
        assert_eq!(age_text(Some(now - 90 * DAY_MS), now), "3 months ago");
        assert_eq!(age_text(Some(now - 800 * DAY_MS), now), "2 years ago");
        assert_eq!(age_text(Some(now + DAY_MS), now), "today");
    }

    #[test]
    fn frees_shows_only_beyond_five_percent() {
        assert_eq!(frees_text(1000, 1000), "");
        assert_eq!(frees_text(1000, 960), "");
        assert_eq!(frees_text(1000, 940), human_bytes(940));
        assert_eq!(frees_text(0, 0), "");
    }

    #[test]
    fn groups_parse_and_errors_list_names() {
        for g in Group::ALL {
            assert_eq!(parse_group(group_name(g)), Ok(g));
        }
        assert_eq!(parse_group("Local-AI"), Ok(Group::LocalAi));
        let err = parse_group("nope").unwrap_err();
        assert!(err.contains("agent_data") && err.contains("app_caches"));
    }

    #[test]
    fn rows_follow_group_order_then_size() {
        let report = SpaceReport {
            measured_at_ms: 0,
            took_ms: 0,
            disk: None,
            targets: vec![
                target("a", Group::AppCaches, 9),
                target("b", Group::Xcode, 1),
                target("c", Group::Xcode, 5),
                target("d", Group::AgentData, 2),
            ],
        };
        let ids: Vec<&str> = ordered(&report).iter().map(|t| t.id).collect();
        assert_eq!(ids, ["d", "c", "b", "a"]);
    }
}
