//! A scan: the catalog's folders split into items and measured in parallel.

use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::disk::disk_for;
use crate::env::Env;
use crate::model::{Class, Item, ItemSpec, Measure, SpaceReport, Target, TargetReport, Unit};
use crate::size::measure_all;

/// What to scan.
#[derive(Debug, Clone, Default)]
pub struct ScanOptions {
    /// Only these target ids; all when `None`.
    pub only: Option<Vec<String>>,
    /// Walker threads; 0 picks a default from the CPU count (at most 8).
    pub threads: usize,
}

impl SpaceReport {
    /// Bytes that moving every item of `class` (not kept) would free once the Trash is
    /// emptied: the items' [`Measure::frees`], never `bytes`. Hard links shared between
    /// items or targets (Bun and uv caches linked into projects) are not counted, so
    /// this sum never claims more than the disk gets back.
    #[must_use]
    pub fn frees_of(&self, class: Class) -> u64 {
        self.targets
            .iter()
            .flat_map(|t| &t.items)
            .filter(|i| i.class == class && i.keep.is_none())
            .map(|i| i.measure.frees)
            .sum()
    }

    /// Drops the items that moved out (target id and the item's paths, as
    /// [`crate::Cleaned`] records them) and adds up each touched target's total again.
    /// A target left empty stays listed until it is measured again. Returns how many
    /// items were dropped.
    pub fn drop_moved<'a>(
        &mut self,
        moved: impl IntoIterator<Item = (&'a str, &'a [PathBuf])>,
    ) -> usize {
        let mut dropped = 0;
        for (id, paths) in moved {
            let Some(target) = self.targets.iter_mut().find(|t| t.id == id) else {
                continue;
            };
            let before = target.items.len();
            target.items.retain(|i| i.paths != paths);
            if target.items.len() != before {
                dropped += before - target.items.len();
                target.total = Measure::default();
                for item in &target.items {
                    target.total.add(&item.measure);
                }
            }
        }
        dropped
    }

    /// This report with the targets named in `ids` replaced by `fresh`'s (a scan of
    /// just those, [`ScanOptions::only`]): a target in `ids` that `fresh` lacks is gone
    /// from the disk, one `fresh` adds is new. Targets keep `catalog`'s order; the disk
    /// is `fresh`'s, the time and duration this report's (the rest was measured then).
    #[must_use]
    pub fn merged(&self, ids: &[String], fresh: SpaceReport, catalog: &[Target]) -> SpaceReport {
        let mut targets: Vec<TargetReport> = self
            .targets
            .iter()
            .filter(|t| !ids.iter().any(|id| id == t.id))
            .cloned()
            .chain(
                fresh
                    .targets
                    .into_iter()
                    .filter(|t| ids.iter().any(|id| id == t.id)),
            )
            .collect();
        let place = |id: &str| {
            catalog
                .iter()
                .position(|t| t.id == id)
                .unwrap_or(usize::MAX)
        };
        targets.sort_by_key(|t| place(t.id));
        SpaceReport {
            measured_at_ms: self.measured_at_ms,
            took_ms: self.took_ms,
            disk: fresh.disk.or_else(|| self.disk.clone()),
            targets,
        }
    }
}

/// Splits each target's existing folders into items, measures them in one parallel
/// walk, and reports the targets that exist on this machine (in catalog order), items
/// largest first. Reads only.
#[must_use]
pub fn scan(targets: &[Target], env: &Env, options: &ScanOptions) -> SpaceReport {
    let started = Instant::now();
    let measured_at_ms = now_ms();
    let wanted = |t: &&Target| {
        options
            .only
            .as_ref()
            .is_none_or(|ids| ids.iter().any(|id| id == t.id))
    };

    // Resolve every target's items first, so one walk measures them all. One project
    // discovery serves both project targets.
    let found: Vec<(&Target, Vec<PathBuf>, Vec<ItemSpec>)> =
        crate::projects::session(options.threads, || {
            targets
                .iter()
                .filter(wanted)
                .filter_map(|target| {
                    let (roots, specs) = resolve(target, env);
                    (!roots.is_empty()).then_some((target, roots, specs))
                })
                .collect()
        });

    let paths: Vec<Vec<PathBuf>> = found
        .iter()
        .flat_map(|(_, _, specs)| specs.iter().map(|s| s.paths.clone()))
        .collect();
    let mut measures = measure_all(&paths, options.threads).into_iter();

    let reports = found
        .into_iter()
        .map(|(target, roots, specs)| {
            let mut items: Vec<Item> = specs
                .into_iter()
                .map(|spec| Item {
                    class: spec.class_in(target),
                    paths: spec.paths,
                    label: spec.label,
                    keep: spec.keep,
                    note: spec.note,
                    measure: measures.next().unwrap_or_default(),
                })
                .collect();
            items.sort_by(|a, b| {
                b.measure
                    .bytes
                    .cmp(&a.measure.bytes)
                    .then_with(|| a.label.cmp(&b.label))
            });
            let mut total = Measure::default();
            for item in &items {
                total.add(&item.measure);
            }
            TargetReport {
                id: target.id,
                group: target.group,
                name: target.name,
                about: target.about,
                after: target.after,
                class: target.class,
                handoff: target.handoff.clone(),
                roots,
                items,
                total,
            }
        })
        .collect();

    SpaceReport {
        measured_at_ms,
        took_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        disk: disk_for(&env.home),
        targets: reports,
    }
}

/// A target's existing folders and the items they hold now, catalog-checked (every
/// item inside its folder). The scan and the cleaner both resolve items only here, so
/// nothing is offered or moved that the catalog would not list.
pub(crate) fn resolve(target: &Target, env: &Env) -> (Vec<PathBuf>, Vec<ItemSpec>) {
    let roots: Vec<PathBuf> = target.paths.iter().filter(|p| exists(p)).cloned().collect();
    let mut specs = Vec::new();
    for root in &roots {
        specs.extend(
            items_of(target, root, env)
                .into_iter()
                .filter(|s| inside(s, root, target))
                .map(|s| excluded(s, env)),
        );
    }
    (roots, specs)
}

/// The reason an item the user excluded is kept.
pub const EXCLUDED: &str = "You excluded this folder";

/// An item inside a folder the user excluded, or holding one, is kept (a catalog keep
/// reason wins: it says more).
fn excluded(mut spec: ItemSpec, env: &Env) -> ItemSpec {
    if spec.keep.is_none() && spec.paths.iter().any(|p| env.is_excluded(p)) {
        spec.keep = Some(EXCLUDED.to_owned());
    }
    spec
}

/// The items of one existing folder of a target.
fn items_of(target: &Target, root: &Path, env: &Env) -> Vec<ItemSpec> {
    match target.unit {
        Unit::Whole => vec![ItemSpec::one(
            root.to_path_buf(),
            whole_label(target, root, env),
        )],
        Unit::Children { only, label } => {
            let Ok(entries) = std::fs::read_dir(root) else {
                return Vec::new();
            };
            let mut out: Vec<ItemSpec> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| only(p))
                .map(|p| {
                    let name = label(&p);
                    ItemSpec::one(p, name)
                })
                .collect();
            out.sort_by(|a, b| a.label.cmp(&b.label));
            out
        }
        Unit::Custom(list) => list(root, env),
    }
}

/// A whole-folder item is named after its target; a target with several folders names
/// each by its place (`~/miniconda3/pkgs`).
fn whole_label(target: &Target, root: &Path, env: &Env) -> String {
    if target.paths.len() == 1 {
        return target.name.to_owned();
    }
    match root.strip_prefix(&env.home) {
        Ok(rel) => format!("~/{}", rel.display()),
        Err(_) => root.display().to_string(),
    }
}

/// Whether an item stays inside its target's folder: a whole-folder item is the folder
/// itself, every other item lies strictly below it. Anything else is a catalog bug and
/// is dropped rather than measured or offered.
fn inside(spec: &ItemSpec, root: &Path, target: &Target) -> bool {
    !spec.paths.is_empty()
        && spec.paths.iter().all(|p| match target.unit {
            Unit::Whole => p == root,
            _ => p != root && p.starts_with(root) && no_parent_steps(p),
        })
}

fn no_parent_steps(p: &Path) -> bool {
    !p.components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
}

fn exists(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() || m.is_file())
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::env::Os;
    use crate::model::{any_child, file_name, Class, Group};
    use std::fs;

    fn write(path: &Path, bytes: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![1u8; bytes]).unwrap();
    }

    fn target(id: &'static str, unit: Unit, paths: Vec<PathBuf>) -> Target {
        Target {
            id,
            group: Group::PackageCaches,
            name: "Test",
            about: "a",
            after: "b",
            class: Class::Safe,
            unit,
            paths,
            owners: &[],
            handoff: None,
        }
    }

    #[test]
    fn whole_and_children_units() {
        let home = tempfile::tempdir().unwrap();
        let env = Env::new(home.path(), Os::Linux, &[]);
        write(&home.path().join("cache/a.bin"), 4_000);
        write(&home.path().join("versions/1.0/x.bin"), 1_000);
        write(&home.path().join("versions/2.0/x.bin"), 9_000);
        write(&home.path().join("versions/.hidden/x.bin"), 9_000);
        let targets = vec![
            target("whole", Unit::Whole, vec![home.path().join("cache")]),
            target(
                "kids",
                Unit::Children {
                    only: any_child,
                    label: file_name,
                },
                vec![home.path().join("versions")],
            ),
            target("missing", Unit::Whole, vec![home.path().join("nope")]),
        ];
        let report = scan(&targets, &env, &ScanOptions::default());
        let ids: Vec<&str> = report.targets.iter().map(|t| t.id).collect();
        assert_eq!(ids, ["whole", "kids"]);
        assert_eq!(report.targets[0].items.len(), 1);
        assert_eq!(report.targets[0].items[0].label, "Test");
        let kids = &report.targets[1];
        let labels: Vec<&str> = kids.items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["2.0", "1.0"], "largest first, hidden left out");
        assert_eq!(kids.total.files, 2);
        assert!(report.bytes_of(Class::Safe) > 0);
    }

    #[test]
    fn excluded_folders_keep_what_is_inside_or_holds_them() {
        let home = tempfile::tempdir().unwrap();
        let h = home.path();
        write(&h.join("versions/1.0/x.bin"), 1_000);
        write(&h.join("versions/2.0/keepme/x.bin"), 1_000);
        write(&h.join("versions/3.0/x.bin"), 1_000);
        write(&h.join("cache/a.bin"), 1_000);
        let env = Env::new(h, Os::Linux, &[]).with_excluded([
            h.join("versions/1.0"),         // the item itself
            h.join("versions/2.0/keepme"),  // inside an item
            h.to_path_buf(),                // home: ignored
            PathBuf::from("relative/path"), // not absolute: ignored
        ]);
        assert_eq!(env.excluded().len(), 2);
        let targets = vec![
            target(
                "kids",
                Unit::Children {
                    only: any_child,
                    label: file_name,
                },
                vec![h.join("versions")],
            ),
            target("whole", Unit::Whole, vec![h.join("cache")]),
        ];
        let report = scan(&targets, &env, &ScanOptions::default());
        let kids = report.targets.iter().find(|t| t.id == "kids").unwrap();
        let kept: Vec<(&str, Option<&str>)> = {
            let mut v: Vec<_> = kids
                .items
                .iter()
                .map(|i| (i.label.as_str(), i.keep.as_deref()))
                .collect();
            v.sort_unstable();
            v
        };
        assert_eq!(
            kept,
            [
                ("1.0", Some(EXCLUDED)),
                ("2.0", Some(EXCLUDED)),
                ("3.0", None)
            ]
        );
        let whole = report.targets.iter().find(|t| t.id == "whole").unwrap();
        assert_eq!(whole.items[0].keep, None);
    }

    #[test]
    fn only_filters_targets() {
        let home = tempfile::tempdir().unwrap();
        let env = Env::new(home.path(), Os::Linux, &[]);
        write(&home.path().join("a/f"), 10);
        write(&home.path().join("b/f"), 10);
        let targets = vec![
            target("a", Unit::Whole, vec![home.path().join("a")]),
            target("b", Unit::Whole, vec![home.path().join("b")]),
        ];
        let options = ScanOptions {
            only: Some(vec!["b".into()]),
            threads: 2,
        };
        let report = scan(&targets, &env, &options);
        assert_eq!(report.targets.len(), 1);
        assert_eq!(report.targets[0].id, "b");
    }

    fn escape(root: &Path, _env: &Env) -> Vec<ItemSpec> {
        vec![
            ItemSpec::one(root.join("ok"), "ok"),
            ItemSpec::one(root.join("../outside"), "dotdot"),
            ItemSpec::one(PathBuf::from("/etc"), "etc"),
            ItemSpec::one(root.to_path_buf(), "root itself"),
        ]
    }

    #[test]
    fn custom_items_outside_the_folder_are_dropped() {
        let home = tempfile::tempdir().unwrap();
        let env = Env::new(home.path(), Os::Linux, &[]);
        write(&home.path().join("t/ok/f"), 10);
        let targets = vec![target(
            "t",
            Unit::Custom(escape),
            vec![home.path().join("t")],
        )];
        let report = scan(&targets, &env, &ScanOptions::default());
        let labels: Vec<&str> = report.targets[0]
            .items
            .iter()
            .map(|i| i.label.as_str())
            .collect();
        assert_eq!(labels, ["ok"]);
    }

    #[test]
    fn several_folders_are_named_by_place() {
        let home = tempfile::tempdir().unwrap();
        let env = Env::new(home.path(), Os::Linux, &[]);
        write(&home.path().join("x/pkgs/f"), 10);
        write(&home.path().join("y/pkgs/f"), 10);
        let targets = vec![target(
            "t",
            Unit::Whole,
            vec![home.path().join("x/pkgs"), home.path().join("y/pkgs")],
        )];
        let report = scan(&targets, &env, &ScanOptions::default());
        let mut labels: Vec<&str> = report.targets[0]
            .items
            .iter()
            .map(|i| i.label.as_str())
            .collect();
        labels.sort_unstable();
        assert_eq!(labels, ["~/x/pkgs", "~/y/pkgs"]);
    }

    #[test]
    fn drop_moved_and_merge_keep_the_report_in_step_with_the_disk() {
        let home = tempfile::tempdir().unwrap();
        let env = Env::new(home.path(), Os::Linux, &[]);
        write(&home.path().join("a/1/f"), 4_000);
        write(&home.path().join("a/2/f"), 8_000);
        write(&home.path().join("b/f"), 1_000);
        let kids = Unit::Children {
            only: any_child,
            label: file_name,
        };
        let targets = vec![
            target("a", kids, vec![home.path().join("a")]),
            target("b", Unit::Whole, vec![home.path().join("b")]),
            target("c", Unit::Whole, vec![home.path().join("c")]),
        ];
        let mut report = scan(&targets, &env, &ScanOptions::default());
        let gone = vec![home.path().join("a/2")];
        assert_eq!(report.drop_moved([("a", gone.as_slice())]), 1);
        assert_eq!(report.drop_moved([("a", gone.as_slice())]), 0, "only once");
        let a = &report.targets[0];
        assert_eq!(a.items.len(), 1);
        assert_eq!(a.total.bytes, a.items[0].measure.bytes);

        // `b` goes, `c` appears: a scan of just those two is merged in catalog order.
        fs::remove_dir_all(home.path().join("b")).unwrap();
        write(&home.path().join("c/f"), 1_000);
        let ids = vec!["b".to_owned(), "c".to_owned()];
        let fresh = scan(
            &targets,
            &env,
            &ScanOptions {
                only: Some(ids.clone()),
                threads: 1,
            },
        );
        let merged = report.merged(&ids, fresh, &targets);
        let order: Vec<&str> = merged.targets.iter().map(|t| t.id).collect();
        assert_eq!(order, ["a", "c"]);
        assert_eq!(merged.measured_at_ms, report.measured_at_ms);
        assert_eq!(
            merged.targets[0], report.targets[0],
            "untouched target kept"
        );
    }

    #[cfg(unix)]
    #[test]
    fn freed_sums_do_not_count_a_link_shared_between_targets() {
        let home = tempfile::tempdir().unwrap();
        let env = Env::new(home.path(), Os::Linux, &[]);
        write(&home.path().join("a/blob"), 64_000);
        fs::create_dir_all(home.path().join("b")).unwrap();
        fs::hard_link(home.path().join("a/blob"), home.path().join("b/blob")).unwrap();
        let targets = vec![
            target("a", Unit::Whole, vec![home.path().join("a")]),
            target("b", Unit::Whole, vec![home.path().join("b")]),
        ];
        let report = scan(&targets, &env, &ScanOptions::default());
        let claimed: u64 = report.bytes_of(Class::Safe);
        let freed = report.frees_of(Class::Safe);
        assert!(claimed >= 128_000, "each target counts the blob: {claimed}");
        assert!(
            freed < claimed - 100_000,
            "never promised twice: {freed} vs {claimed}"
        );
    }
}
