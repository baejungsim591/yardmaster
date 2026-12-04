//! The last scan on disk (`data_dir()/reclaim/last-scan.json`), so Reclaim opens with
//! what it measured last time instead of an empty page while a new scan runs.
//!
//! Only what a scan found is stored: target ids, their folders, items, and measures.
//! Everything the catalog says about a target (name, group, class, texts, hand-off) is
//! taken from the catalog again on load, and a target the catalog no longer has is
//! dropped. Owner-only on Unix, written atomically (temporary file, then rename).

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::{Disk, Item, Measure, SpaceReport, Target, TargetReport};

/// The file name inside the state folder.
pub const FILE: &str = "last-scan.json";

/// Bumped when the stored shape changes; an older file is ignored, never misread.
const VERSION: u32 = 1;

/// A larger file is not read (a scan of this machine is well under a megabyte).
const MAX_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Stored {
    version: u32,
    measured_at_ms: u64,
    took_ms: u64,
    disk: Option<Disk>,
    targets: Vec<StoredTarget>,
}

#[derive(Serialize, Deserialize)]
struct StoredTarget {
    id: String,
    roots: Vec<PathBuf>,
    items: Vec<Item>,
}

/// Writes `report` to `path`, replacing what was there.
///
/// # Errors
///
/// Returns the I/O error when the folder or file cannot be written.
pub fn save(path: &Path, report: &SpaceReport) -> io::Result<()> {
    let stored = Stored {
        version: VERSION,
        measured_at_ms: report.measured_at_ms,
        took_ms: report.took_ms,
        disk: report.disk.clone(),
        targets: report
            .targets
            .iter()
            .map(|t| StoredTarget {
                id: t.id.to_owned(),
                roots: t.roots.clone(),
                items: t.items.clone(),
            })
            .collect(),
    };
    let text = serde_json::to_vec(&stored).map_err(io::Error::other)?;
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no folder"))?;
    create_private_dir(dir)?;
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no file name"))?;
    let tmp = dir.join(format!(
        ".{}.{}.tmp",
        name.to_string_lossy(),
        std::process::id()
    ));
    let written = (|| {
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        file.write_all(&text)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

/// The report stored at `path`, its targets re-attached to `catalog` (in its order);
/// `None` when there is no file or it cannot be read as one.
#[must_use]
pub fn load(path: &Path, catalog: &[Target]) -> Option<SpaceReport> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    let stored: Stored = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    if stored.version != VERSION {
        return None;
    }
    let mut targets: Vec<(usize, TargetReport)> = stored
        .targets
        .into_iter()
        .filter_map(|s| {
            let (place, target) = catalog.iter().enumerate().find(|(_, t)| t.id == s.id)?;
            let mut total = Measure::default();
            for item in &s.items {
                total.add(&item.measure);
            }
            Some((
                place,
                TargetReport {
                    id: target.id,
                    group: target.group,
                    name: target.name,
                    about: target.about,
                    after: target.after,
                    class: target.class,
                    handoff: target.handoff.clone(),
                    roots: s.roots,
                    items: s.items,
                    total,
                },
            ))
        })
        .collect();
    targets.sort_by_key(|(place, _)| *place);
    targets.dedup_by_key(|(place, _)| *place);
    Some(SpaceReport {
        measured_at_ms: stored.measured_at_ms,
        took_ms: stored.took_ms,
        disk: stored.disk,
        targets: targets.into_iter().map(|(_, t)| t).collect(),
    })
}

fn create_private_dir(dir: &Path) -> io::Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::env::{Env, Os};
    use crate::model::{any_child, file_name, Class, Group, Unit};
    use crate::scan::{scan, ScanOptions};

    fn target(id: &'static str, name: &'static str, path: PathBuf) -> Target {
        Target {
            id,
            group: Group::PackageCaches,
            name,
            about: "a",
            after: "b",
            class: Class::Safe,
            unit: Unit::Children {
                only: any_child,
                label: file_name,
            },
            paths: vec![path],
            owners: &[],
            handoff: None,
        }
    }

    #[test]
    fn round_trips_and_follows_the_catalog() {
        let home = tempfile::tempdir().unwrap();
        let env = Env::new(home.path(), Os::Linux, &[]);
        for (dir, bytes) in [("a/x", 3_000), ("a/y", 9_000), ("b/z", 1_000)] {
            let file = home.path().join(dir).join("f");
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, vec![1u8; bytes]).unwrap();
        }
        let targets = vec![
            target("a", "A", home.path().join("a")),
            target("b", "B", home.path().join("b")),
        ];
        let report = scan(&targets, &env, &ScanOptions::default());
        let path = home.path().join("state/reclaim").join(FILE);
        save(&path, &report).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        assert_eq!(load(&path, &targets).unwrap(), report);

        // The catalog renamed `a` and dropped `b`: the name follows, `b` is gone.
        let now = vec![target("a", "A renamed", home.path().join("a"))];
        let loaded = load(&path, &now).unwrap();
        assert_eq!(loaded.targets.len(), 1);
        assert_eq!(loaded.targets[0].name, "A renamed");
        assert_eq!(loaded.targets[0].items, report.targets[0].items);
        assert_eq!(loaded.targets[0].total, report.targets[0].total);
    }

    #[test]
    fn missing_broken_or_old_files_load_as_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        assert!(load(&path, &[]).is_none());
        fs::write(&path, b"{not json").unwrap();
        assert!(load(&path, &[]).is_none());
        fs::write(
            &path,
            br#"{"version":0,"measured_at_ms":1,"took_ms":1,"disk":null,"targets":[]}"#,
        )
        .unwrap();
        assert!(load(&path, &[]).is_none());
    }
}
