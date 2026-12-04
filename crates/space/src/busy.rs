//! What keeps an item where it is: its owner running, a process working inside it, or
//! a write in the last [`RECENT_WRITE_MS`].
//!
//! Open files are not checked (that needs `lsof`-style tables the project does not
//! shell out for); the owner list and the recent-write window cover the usual case of
//! a tool writing into its cache while it runs.
//!
//! An empty process list means the list could not be read, never that nothing runs:
//! [`Busy::known`] is then `false` and the planners refuse every item.

use std::path::PathBuf;

use yardmaster_core::ProcessScanner;

use crate::scan::now_ms;

/// An item with anything written more recently than this stays where it is.
pub const RECENT_WRITE_MS: u64 = 10 * 60 * 1000;

/// One running process, as far as the busy check cares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proc {
    /// Process id.
    pub pid: u32,
    /// Kernel process name.
    pub name: String,
    /// Executable path, when readable.
    pub exe: Option<PathBuf>,
    /// Working folder, when readable.
    pub cwd: Option<PathBuf>,
}

/// The processes running at one moment, and that moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Busy {
    procs: Vec<Proc>,
    now_ms: u64,
    known: bool,
}

impl Busy {
    /// Every process now, except this one.
    #[must_use]
    pub fn scan() -> Self {
        let table = ProcessScanner::new().all();
        let me = table.current_pid();
        let procs = table
            .iter()
            .filter(|p| p.pid != me)
            .map(|p| Proc {
                pid: p.pid,
                name: p.name.clone(),
                exe: p.exe.clone(),
                cwd: p.cwd.clone(),
            })
            .collect::<Vec<_>>();
        Self {
            known: !procs.is_empty(),
            procs,
            now_ms: now_ms(),
        }
    }

    /// A made-up moment, for tests: these processes and nothing else run.
    #[must_use]
    pub fn from_processes(procs: Vec<Proc>, now_ms: u64) -> Self {
        Self {
            procs,
            now_ms,
            known: true,
        }
    }

    /// A moment whose process list could not be read, for tests.
    #[must_use]
    pub fn unknown(now_ms: u64) -> Self {
        Self {
            procs: Vec::new(),
            now_ms,
            known: false,
        }
    }

    /// Whether the process list was read. When it was not, nothing may be called idle.
    #[must_use]
    pub fn known(&self) -> bool {
        self.known
    }

    /// When the processes were read, Unix ms.
    #[must_use]
    pub fn now_ms(&self) -> u64 {
        self.now_ms
    }

    /// The first running process that is one of `owners`: its name or executable name
    /// equals an owner (case-insensitive, `.exe` ignored), or on macOS its executable
    /// lies inside `<owner>.app`.
    #[must_use]
    pub fn owner(&self, owners: &[&str]) -> Option<&Proc> {
        if owners.is_empty() {
            return None;
        }
        let wanted: Vec<String> = owners.iter().map(|o| o.to_lowercase()).collect();
        self.procs.iter().find(|p| {
            let name = plain(&p.name);
            let exe = p
                .exe
                .as_ref()
                .and_then(|e| e.file_name())
                .map(|n| plain(&n.to_string_lossy()));
            let bundle = p.exe.as_ref().map(|e| e.to_string_lossy().to_lowercase());
            wanted.iter().any(|w| {
                name == *w
                    || exe.as_deref() == Some(w.as_str())
                    || bundle
                        .as_deref()
                        .is_some_and(|b| b.contains(&format!("/{w}.app/")))
            })
        })
    }

    /// The first process whose working folder or executable is one of `paths` or
    /// inside one. Each path is compared as given and with its links resolved (the
    /// system reports a process's folder resolved, `/private/var/…` on macOS).
    #[must_use]
    pub fn working_inside(&self, paths: &[PathBuf]) -> Option<&Proc> {
        let mut all: Vec<PathBuf> = paths.to_vec();
        all.extend(paths.iter().filter_map(|p| std::fs::canonicalize(p).ok()));
        self.procs.iter().find(|p| {
            [p.cwd.as_deref(), p.exe.as_deref()]
                .into_iter()
                .flatten()
                .any(|at| all.iter().any(|path| at.starts_with(path)))
        })
    }

    /// Whether `newest_ms` (an item's newest modification) is within
    /// [`RECENT_WRITE_MS`] of now. A time in the future counts as recent.
    #[must_use]
    pub fn recent(&self, newest_ms: Option<u64>) -> bool {
        newest_ms.is_some_and(|t| t.saturating_add(RECENT_WRITE_MS) > self.now_ms)
    }
}

/// Lower case without a trailing `.exe`.
fn plain(name: &str) -> String {
    let lower = name.to_lowercase();
    lower
        .strip_suffix(".exe")
        .map_or_else(|| lower.clone(), str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc(pid: u32, name: &str, exe: Option<&str>, cwd: Option<&str>) -> Proc {
        Proc {
            pid,
            name: name.to_owned(),
            exe: exe.map(PathBuf::from),
            cwd: cwd.map(PathBuf::from),
        }
    }

    #[test]
    fn owners_match_name_exe_and_bundle() {
        let busy = Busy::from_processes(
            vec![
                proc(1, "launchd", None, None),
                proc(2, "STUDIO64.EXE", None, None),
                proc(
                    3,
                    "Electron",
                    Some("/Applications/Visual Studio Code.app/Contents/MacOS/Electron"),
                    None,
                ),
                proc(4, "x", Some("/usr/local/bin/qemu-system-aarch64"), None),
            ],
            0,
        );
        assert_eq!(busy.owner(&["studio64"]).map(|p| p.pid), Some(2));
        assert_eq!(busy.owner(&["Visual Studio Code"]).map(|p| p.pid), Some(3));
        assert_eq!(busy.owner(&["qemu-system-aarch64"]).map(|p| p.pid), Some(4));
        assert!(busy.owner(&["Xcode"]).is_none());
        assert!(busy.owner(&[]).is_none());
        // A prefix is not a match.
        assert!(busy.owner(&["studio"]).is_none());
    }

    #[test]
    fn working_inside_is_component_wise() {
        let busy = Busy::from_processes(
            vec![
                proc(1, "zsh", None, Some("/h/.gradle-other")),
                proc(2, "java", None, Some("/h/.gradle/caches/8.5")),
            ],
            0,
        );
        let hit = busy.working_inside(&[PathBuf::from("/h/.gradle/caches")]);
        assert_eq!(hit.map(|p| p.pid), Some(2));
        assert!(busy
            .working_inside(&[PathBuf::from("/h/.gradle")])
            .is_some_and(|p| p.pid == 2));
        assert!(busy.working_inside(&[PathBuf::from("/h/.npm")]).is_none());
    }

    #[test]
    fn executables_and_linked_folders_count_as_inside() {
        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().join("real");
        std::fs::create_dir_all(real.join("proj/.venv/bin")).unwrap();
        let real = std::fs::canonicalize(&real).unwrap();
        #[cfg(unix)]
        {
            let link = tmp.path().join("link");
            std::os::unix::fs::symlink(&real, &link).unwrap();
            // The process reports the resolved folder; the item is named through a link.
            let busy = Busy::from_processes(
                vec![proc(
                    5,
                    "node",
                    None,
                    Some(real.join("proj").to_str().unwrap()),
                )],
                0,
            );
            assert!(busy.working_inside(&[link.join("proj")]).is_some());
        }
        let busy = Busy::from_processes(
            vec![proc(
                6,
                "python3",
                Some(real.join("proj/.venv/bin/python3").to_str().unwrap()),
                Some("/"),
            )],
            0,
        );
        assert_eq!(
            busy.working_inside(&[real.join("proj/.venv")])
                .map(|p| p.pid),
            Some(6)
        );
    }

    #[test]
    fn an_unread_process_list_is_not_an_idle_machine() {
        assert!(!Busy::unknown(0).known());
        assert!(Busy::from_processes(Vec::new(), 0).known());
        assert!(!Busy::default().known());
    }

    #[test]
    fn recent_writes() {
        let now = 100 * 60 * 1000;
        let busy = Busy::from_processes(Vec::new(), now);
        assert!(busy.recent(Some(now - 60_000)));
        assert!(busy.recent(Some(now + 5_000)));
        assert!(!busy.recent(Some(now - RECENT_WRITE_MS - 1)));
        assert!(!busy.recent(None));
    }
}
