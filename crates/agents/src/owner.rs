//! Reclaim's owner commands: two cleanups of data whose owner tracks it, so Yardmaster
//! never moves it itself, but whose own command is safe to run for the user after a
//! preview: `xcrun simctl delete unavailable` (simulators whose runtime is gone) and
//! `pnpm store prune` (packages no project links to).
//!
//! The app is the only client. A dry run ([`plan_owner`]) runs the owner's read-only
//! listing and shows what the command would remove; the user clicks Run; [`run_owner`]
//! checks the plan again (its age, the same binary, nothing new on the list, the owner
//! not running), runs the owner's binary as Yardmaster's own child (no shell, ended by
//! handle after [`RUN_TIMEOUT`]), and lists again to see what went. Nothing runs in the
//! background, from the CLI, or from the MCP server. What the owner removes does not go
//! to the Trash; the preview says so. Every other handoff (runtimes, models, Docker)
//! stays a command to copy.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::Value;
use yardmaster_space::busy::Busy;

use crate::write::cli::{self, Invocation};

/// A plan older than this is refused; the user reviews again.
pub const PLAN_TTL_MS: u64 = 10 * 60 * 1000;
/// How long the owner's command may run before Yardmaster ends its own child.
pub const RUN_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// How long a read-only listing may take.
const LIST_TIMEOUT: Duration = Duration::from_secs(30);

/// One owner command Yardmaster can run after a preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum OwnerCommand {
    /// `xcrun simctl delete unavailable`, for the `simulator-devices` target (macOS).
    SimctlDeleteUnavailable,
    /// `pnpm store prune`, for the `pnpm-store` target.
    PnpmStorePrune,
}

impl OwnerCommand {
    /// The command for a Reclaim target, when it has one that can run.
    #[must_use]
    pub fn for_target(id: &str) -> Option<Self> {
        match id {
            "simulator-devices" => Some(Self::SimctlDeleteUnavailable),
            "pnpm-store" => Some(Self::PnpmStorePrune),
            _ => None,
        }
    }

    /// The Reclaim target it cleans.
    #[must_use]
    pub fn target(self) -> &'static str {
        match self {
            Self::SimctlDeleteUnavailable => "simulator-devices",
            Self::PnpmStorePrune => "pnpm-store",
        }
    }

    /// The command as the catalog's handoff shows it.
    #[must_use]
    pub fn shown(self) -> &'static str {
        match self {
            Self::SimctlDeleteUnavailable => "xcrun simctl delete unavailable",
            Self::PnpmStorePrune => "pnpm store prune",
        }
    }

    /// What the preview tells the user before they click Run.
    #[must_use]
    pub fn note(self) -> &'static str {
        match self {
            Self::SimctlDeleteUnavailable => {
                "Xcode deletes only the simulators listed here, whose runtime is no longer \
                 installed, with their apps and data. They do not go to the Trash."
            }
            Self::PnpmStorePrune => {
                "pnpm removes only packages no project links to and does not list them in \
                 advance. They do not go to the Trash; a project that needs one downloads it \
                 again."
            }
        }
    }

    fn args(self) -> &'static [&'static str] {
        match self {
            Self::SimctlDeleteUnavailable => &["simctl", "delete", "unavailable"],
            Self::PnpmStorePrune => &["store", "prune"],
        }
    }

    /// Processes that must not be running while it runs (by name).
    fn owners(self) -> &'static [&'static str] {
        match self {
            Self::SimctlDeleteUnavailable => &[],
            Self::PnpmStorePrune => &["pnpm"],
        }
    }

    fn not_found(self) -> &'static str {
        match self {
            Self::SimctlDeleteUnavailable => {
                "xcrun is not at /usr/bin/xcrun; install Xcode to manage simulators."
            }
            Self::PnpmStorePrune => "pnpm was not found on PATH or in its usual folders.",
        }
    }
}

/// One thing the command will remove (a simulator).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OwnerItem {
    /// The owner's id for it (a simulator's UDID).
    pub id: String,
    /// `iPhone 14 (iOS 16.4)`.
    pub label: String,
    /// Its folder, when known.
    pub path: Option<PathBuf>,
    /// Bytes its folder holds now.
    pub bytes: u64,
}

/// A dry run of an owner command. Only [`plan_owner`] builds one; [`run_owner`] runs
/// exactly this command.
#[derive(Debug, Clone)]
pub struct OwnerPlan {
    command: OwnerCommand,
    invocation: Invocation,
    items: Vec<OwnerItem>,
    store: Option<PathBuf>,
    bytes: u64,
    planned_at_ms: u64,
}

impl OwnerPlan {
    /// Which command.
    #[must_use]
    pub fn command(&self) -> OwnerCommand {
        self.command
    }

    /// The exact command line that will run, with the resolved binary.
    #[must_use]
    pub fn command_line(&self) -> String {
        self.invocation.display()
    }

    /// What it will remove, when the owner lists that in advance (simulators).
    #[must_use]
    pub fn items(&self) -> &[OwnerItem] {
        &self.items
    }

    /// The pnpm store the command prunes.
    #[must_use]
    pub fn store(&self) -> Option<&Path> {
        self.store.as_deref()
    }

    /// Bytes the listed items hold (simulators) or the whole store holds now (pnpm).
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// When the dry run was made, Unix ms; also the plan's id in the app.
    #[must_use]
    pub fn planned_at_ms(&self) -> u64 {
        self.planned_at_ms
    }

    /// Whether there is anything for the command to do.
    #[must_use]
    pub fn ready(&self) -> bool {
        match self.command {
            OwnerCommand::SimctlDeleteUnavailable => !self.items.is_empty(),
            OwnerCommand::PnpmStorePrune => self.store.is_some(),
        }
    }
}

/// How a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OwnerStatus {
    /// It ran and the listing confirms it.
    Done,
    /// It ran, but some listed items are still there.
    Partial,
    /// Nothing ran: the plan no longer holds.
    Refused,
    /// It ran and failed, or the result could not be read.
    Failed,
}

/// What a run did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OwnerOutcome {
    /// How it ended.
    pub status: OwnerStatus,
    /// Why it was refused or failed.
    pub reason: Option<String>,
    /// Listed items now gone (simulators).
    pub removed: usize,
    /// Labels of listed items still there.
    pub remaining: Vec<String>,
    /// Bytes freed: the folders of removed items, or how much the store shrank.
    pub freed: u64,
    /// The end of the command's output, redacted.
    pub output: String,
}

impl OwnerOutcome {
    fn refused(reason: impl Into<String>) -> Self {
        Self {
            status: OwnerStatus::Refused,
            reason: Some(reason.into()),
            removed: 0,
            remaining: Vec::new(),
            freed: 0,
            output: String::new(),
        }
    }
}

/// The dry run: find the owner's binary, run its read-only listing, and measure.
///
/// # Errors
///
/// A message when the binary is missing, the owner is running, or the listing fails.
pub fn plan_owner(command: OwnerCommand, home: &Path) -> Result<OwnerPlan, String> {
    let program = locate(command, home).ok_or(command.not_found())?;
    plan_with(command, program, home, &Busy::scan(), now_ms())
}

/// Run a plan the user saw, after checking it again, and read the result back.
#[must_use]
pub fn run_owner(plan: &OwnerPlan, home: &Path) -> OwnerOutcome {
    run_with(
        plan,
        locate(plan.command, home).as_deref(),
        home,
        &Busy::scan(),
        now_ms(),
    )
}

fn plan_with(
    command: OwnerCommand,
    program: PathBuf,
    home: &Path,
    busy: &Busy,
    now: u64,
) -> Result<OwnerPlan, String> {
    if let Some(why) = owner_busy(command, busy) {
        return Err(why);
    }
    let invocation = invocation(command, program, home, command.args());
    let (items, store, bytes) = match command {
        OwnerCommand::SimctlDeleteUnavailable => {
            let items = unavailable(&invocation, home)?;
            let bytes = items.iter().map(|i| i.bytes).sum();
            (items, None, bytes)
        }
        OwnerCommand::PnpmStorePrune => {
            let store = store_path(&invocation)?;
            let bytes = yardmaster_space::size::measure(&store).bytes;
            (Vec::new(), Some(store), bytes)
        }
    };
    Ok(OwnerPlan {
        command,
        invocation,
        items,
        store,
        bytes,
        planned_at_ms: now,
    })
}

fn run_with(
    plan: &OwnerPlan,
    program: Option<&Path>,
    home: &Path,
    busy: &Busy,
    now: u64,
) -> OwnerOutcome {
    if now.saturating_sub(plan.planned_at_ms) > PLAN_TTL_MS {
        return OwnerOutcome::refused("That preview is more than 10 minutes old. Review it again.");
    }
    if program != Some(plan.invocation.program.as_path()) {
        return OwnerOutcome::refused(format!(
            "{} is no longer at {}. Review it again.",
            plan.invocation.name(),
            plan.invocation.program.display()
        ));
    }
    if let Some(why) = owner_busy(plan.command, busy) {
        return OwnerOutcome::refused(why);
    }
    if !plan.ready() {
        return OwnerOutcome::refused("There is nothing for it to do.");
    }
    match plan.command {
        OwnerCommand::SimctlDeleteUnavailable => run_simctl(plan, home),
        OwnerCommand::PnpmStorePrune => run_pnpm(plan),
    }
}

fn run_simctl(plan: &OwnerPlan, home: &Path) -> OwnerOutcome {
    // `delete unavailable` takes every unavailable simulator: refuse when one appeared
    // that the user was not shown.
    let now = match unavailable(&plan.invocation, home) {
        Ok(now) => now,
        Err(e) => return OwnerOutcome::refused(e),
    };
    if now.iter().any(|d| !plan.items.iter().any(|p| p.id == d.id)) {
        return OwnerOutcome::refused(
            "Another simulator became unavailable since the preview. Review it again.",
        );
    }
    if now.is_empty() {
        return OwnerOutcome::refused("Those simulators are already gone.");
    }
    let ran = plan.invocation.run_for(RUN_TIMEOUT);
    let after = unavailable(&plan.invocation, home);
    let (output, error) = match ran {
        Ok(out) => (out, None),
        Err(e) => (String::new(), Some(e)),
    };
    let after = match after {
        Ok(after) => after,
        Err(e) => {
            return OwnerOutcome {
                status: OwnerStatus::Failed,
                reason: Some(error.unwrap_or(e)),
                removed: 0,
                remaining: Vec::new(),
                freed: 0,
                output,
            }
        }
    };
    let (gone, left): (Vec<&OwnerItem>, Vec<&OwnerItem>) = now
        .iter()
        .partition(|d| !after.iter().any(|a| a.id == d.id));
    let freed = gone
        .iter()
        .filter(|d| d.path.as_deref().is_none_or(|p| !p.exists()))
        .map(|d| d.bytes)
        .sum();
    let status = match (left.is_empty(), gone.is_empty()) {
        (true, _) => OwnerStatus::Done,
        (false, false) => OwnerStatus::Partial,
        (false, true) => OwnerStatus::Failed,
    };
    OwnerOutcome {
        status,
        reason: error,
        removed: gone.len(),
        remaining: left.iter().map(|d| d.label.clone()).collect(),
        freed,
        output,
    }
}

fn run_pnpm(plan: &OwnerPlan) -> OwnerOutcome {
    let Some(store) = plan.store.as_deref() else {
        return OwnerOutcome::refused("There is nothing for it to do.");
    };
    let path = invocation(
        plan.command,
        plan.invocation.program.clone(),
        &plan.invocation.cwd,
        &["store", "path"],
    );
    match store_path(&path) {
        Ok(now) if now == store => {}
        Ok(now) => {
            return OwnerOutcome::refused(format!(
                "pnpm now uses the store at {}. Review it again.",
                now.display()
            ))
        }
        Err(e) => return OwnerOutcome::refused(e),
    }
    let before = yardmaster_space::size::measure(store).bytes;
    let ran = plan.invocation.run_for(RUN_TIMEOUT);
    let after = yardmaster_space::size::measure(store).bytes;
    let freed = before.saturating_sub(after);
    match ran {
        Ok(output) => OwnerOutcome {
            status: OwnerStatus::Done,
            reason: None,
            removed: 0,
            remaining: Vec::new(),
            freed,
            output,
        },
        Err(e) => OwnerOutcome {
            status: OwnerStatus::Failed,
            reason: Some(e),
            removed: 0,
            remaining: Vec::new(),
            freed,
            output: String::new(),
        },
    }
}

/// The owner's binary. `xcrun` only from `/usr/bin` (never a lookalike earlier on
/// `PATH`); pnpm from `PATH`, the vendors' folders, or pnpm's own install folders.
fn locate(command: OwnerCommand, home: &Path) -> Option<PathBuf> {
    match command {
        OwnerCommand::SimctlDeleteUnavailable => {
            let xcrun = PathBuf::from("/usr/bin/xcrun");
            (cfg!(target_os = "macos") && cli::is_program(&xcrun)).then_some(xcrun)
        }
        OwnerCommand::PnpmStorePrune => cli::find("pnpm", home).or_else(|| {
            let names: &[&str] = if cfg!(windows) {
                &["pnpm.exe", "pnpm.cmd"]
            } else {
                &["pnpm"]
            };
            pnpm_dirs(home)
                .into_iter()
                .flat_map(|d| names.iter().map(move |n| d.join(n)))
                .find(|p| cli::is_program(p))
        }),
    }
}

/// Where pnpm's own installer puts it.
fn pnpm_dirs(home: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PNPM_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .into_iter()
        .collect();
    if cfg!(windows) {
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            dirs.push(local.join("pnpm"));
        }
    } else {
        dirs.push(home.join("Library").join("pnpm"));
        dirs.push(home.join(".local").join("share").join("pnpm"));
    }
    dirs
}

/// The command with the environment that keeps the owner offline and quiet: no pnpm
/// update check, and no Corepack download of another pnpm.
fn invocation(command: OwnerCommand, program: PathBuf, home: &Path, args: &[&str]) -> Invocation {
    let env = match command {
        OwnerCommand::SimctlDeleteUnavailable => Vec::new(),
        OwnerCommand::PnpmStorePrune => vec![
            (
                "npm_config_update_notifier".to_owned(),
                Some(PathBuf::from("false")),
            ),
            (
                "COREPACK_ENABLE_NETWORK".to_owned(),
                Some(PathBuf::from("0")),
            ),
        ],
    };
    Invocation {
        program,
        args: args.iter().map(|a| (*a).to_owned()).collect(),
        env,
        cwd: home.to_path_buf(),
    }
}

/// The simulators Xcode lists as unavailable, from `simctl list devices unavailable
/// --json` (read-only), each measured.
fn unavailable(simctl: &Invocation, home: &Path) -> Result<Vec<OwnerItem>, String> {
    let list = Invocation {
        args: ["simctl", "list", "devices", "unavailable", "--json"]
            .iter()
            .map(|a| (*a).to_owned())
            .collect(),
        ..simctl.clone()
    };
    let out = list.capture(LIST_TIMEOUT)?;
    if !out.status.success() {
        let detail = last_line(&out.stderr);
        return Err(if detail.is_empty() {
            format!("simctl could not list simulators ({})", out.status)
        } else {
            format!("simctl could not list simulators: {detail}")
        });
    }
    let devices_dir = home
        .join("Library")
        .join("Developer")
        .join("CoreSimulator")
        .join("Devices");
    let mut items = parse_unavailable(&out.stdout, &devices_dir)?;
    let paths: Vec<Vec<PathBuf>> = items
        .iter()
        .map(|i| i.path.iter().cloned().collect())
        .collect();
    let sizes = yardmaster_space::size::measure_all(&paths, 0);
    for (item, size) in items.iter_mut().zip(sizes) {
        item.bytes = size.bytes;
    }
    Ok(items)
}

/// Parse simctl's JSON: `{"devices": {"<runtime id>": [{"udid", "name",
/// "isAvailable"}]}}`. Sizes are filled in later.
fn parse_unavailable(json: &str, devices_dir: &Path) -> Result<Vec<OwnerItem>, String> {
    let value: Value = serde_json::from_str(json)
        .map_err(|e| format!("simctl printed something unexpected: {e}"))?;
    let runtimes = value
        .get("devices")
        .and_then(Value::as_object)
        .ok_or("simctl printed no device list")?;
    let mut items = Vec::new();
    for (runtime, devices) in runtimes {
        for device in devices.as_array().into_iter().flatten() {
            if device.get("isAvailable").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let Some(udid) = device.get("udid").and_then(Value::as_str) else {
                continue;
            };
            let name = device
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("Simulator");
            items.push(OwnerItem {
                id: udid.to_owned(),
                label: format!(
                    "{name} ({})",
                    yardmaster_space::catalog::runtime_label(runtime)
                ),
                path: is_udid(udid).then(|| devices_dir.join(udid)),
                bytes: 0,
            });
        }
    }
    items.sort_by(|a, b| a.label.cmp(&b.label).then_with(|| a.id.cmp(&b.id)));
    Ok(items)
}

/// A simulator UDID (`8-4-4-4-12` hex), so it is safe as a folder name.
fn is_udid(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.len() == 5
        && parts
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(p, n)| p.len() == n && p.chars().all(|c| c.is_ascii_hexdigit()))
}

/// pnpm's store folder, from `pnpm store path` (read-only).
fn store_path(pnpm: &Invocation) -> Result<PathBuf, String> {
    let ask = Invocation {
        args: vec!["store".to_owned(), "path".to_owned()],
        ..pnpm.clone()
    };
    let out = ask.capture(LIST_TIMEOUT)?;
    let line = out
        .stdout
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .unwrap_or_default();
    let path = PathBuf::from(line);
    if !out.status.success() || !path.is_absolute() {
        let detail = last_line(if out.stderr.trim().is_empty() {
            &out.stdout
        } else {
            &out.stderr
        });
        return Err(if detail.is_empty() {
            "pnpm did not say where its store is.".to_owned()
        } else {
            format!("pnpm did not say where its store is: {detail}")
        });
    }
    if !path.is_dir() {
        return Err(format!(
            "pnpm's store at {} does not exist yet.",
            path.display()
        ));
    }
    Ok(path)
}

/// The last line a failing listing printed (simctl logs a page before its error),
/// redacted and at most 300 characters.
fn last_line(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .unwrap_or_default();
    let line = cli::tail(line);
    if line.chars().count() > 300 {
        format!("{}…", line.chars().take(300).collect::<String>())
    } else {
        line
    }
}

/// Why the owner's command may not run now: the owner runs, or the process list could
/// not be read (then it is not known whether the owner runs).
fn owner_busy(command: OwnerCommand, busy: &Busy) -> Option<String> {
    if command.owners().is_empty() {
        return None;
    }
    if !busy.known() {
        return Some(
            "Yardmaster could not read which programs are running. Try again in a moment."
                .to_owned(),
        );
    }
    busy.owner(command.owners())
        .map(|p| running(&p.name, p.pid))
}

fn running(name: &str, pid: u32) -> String {
    format!("{name} is running (pid {pid}). Try again when it has finished.")
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use yardmaster_space::busy::Proc;

    const A: &str = "AAAAAAAA-1111-2222-3333-444444444444";
    const B: &str = "BBBBBBBB-1111-2222-3333-444444444444";

    fn script(path: &Path, body: &str) {
        std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// A temporary home, removed when dropped.
    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("yardmaster-owner-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn idle() -> Busy {
        Busy::from_processes(Vec::new(), 1_000)
    }

    fn list_json(udids: &[&str]) -> String {
        let devices: Vec<String> = udids
            .iter()
            .map(|u| {
                format!(
                    r#"{{"udid":"{u}","name":"iPhone 14","isAvailable":false,"state":"Shutdown"}}"#
                )
            })
            .collect();
        format!(
            r#"{{"devices":{{"com.apple.CoreSimulator.SimRuntime.iOS-16-4":[{}]}}}}"#,
            devices.join(",")
        )
    }

    /// A fake `xcrun` that lists from `list.json` and, on `delete unavailable`, removes
    /// the device folders listed there and empties the list.
    fn fake_xcrun(home: &Path, udids: &[&str]) -> PathBuf {
        fake_xcrun_then(home, udids, ":")
    }

    /// As [`fake_xcrun`], running `after` once `delete unavailable` has done its work.
    fn fake_xcrun_then(home: &Path, udids: &[&str], after: &str) -> PathBuf {
        let devices = home.join("Library/Developer/CoreSimulator/Devices");
        for u in udids {
            std::fs::create_dir_all(devices.join(u).join("data")).unwrap();
            std::fs::write(devices.join(u).join("data/app.bin"), vec![0u8; 8192]).unwrap();
        }
        let list = home.join("list.json");
        std::fs::write(&list, list_json(udids)).unwrap();
        let xcrun = home.join("xcrun");
        script(
            &xcrun,
            &format!(
                r#"case "$*" in
  "simctl list devices unavailable --json") cat "{list}" ;;
  "simctl delete unavailable") for u in {udids}; do rm -rf "{devices}/$u"; done; printf '{{"devices":{{}}}}' > "{list}"; {after} ;;
  *) echo "unexpected: $*" >&2; exit 2 ;;
esac"#,
                list = list.display(),
                devices = devices.display(),
                udids = udids.join(" "),
            ),
        );
        xcrun
    }

    #[test]
    fn simctl_preview_lists_and_measures_without_deleting() {
        let home = Temp::new("t1");
        let xcrun = fake_xcrun(home.path(), &[A, B]);
        let plan = plan_with(
            OwnerCommand::SimctlDeleteUnavailable,
            xcrun,
            home.path(),
            &idle(),
            1_000,
        )
        .unwrap();
        assert!(plan.ready());
        assert_eq!(plan.items().len(), 2);
        assert_eq!(plan.items()[0].label, "iPhone 14 (iOS 16.4)");
        assert!(plan.items().iter().all(|i| i.bytes >= 8192));
        assert_eq!(
            plan.bytes(),
            plan.items().iter().map(|i| i.bytes).sum::<u64>()
        );
        assert!(plan
            .command_line()
            .ends_with("xcrun simctl delete unavailable"));
        let devices = home.path().join("Library/Developer/CoreSimulator/Devices");
        assert!(devices.join(A).exists() && devices.join(B).exists());
    }

    #[test]
    fn simctl_run_deletes_what_was_shown_and_reads_back() {
        let home = Temp::new("t2");
        let xcrun = fake_xcrun(home.path(), &[A]);
        let plan = plan_with(
            OwnerCommand::SimctlDeleteUnavailable,
            xcrun.clone(),
            home.path(),
            &idle(),
            1_000,
        )
        .unwrap();
        let out = run_with(&plan, Some(xcrun.as_path()), home.path(), &idle(), 2_000);
        assert_eq!(out.status, OwnerStatus::Done, "{out:?}");
        assert_eq!(out.removed, 1);
        assert!(out.freed >= 8192);
        assert!(!home
            .path()
            .join("Library/Developer/CoreSimulator/Devices")
            .join(A)
            .exists());
    }

    #[test]
    fn simctl_run_refuses_a_simulator_not_shown() {
        let home = Temp::new("t3");
        let xcrun = fake_xcrun(home.path(), &[A]);
        let plan = plan_with(
            OwnerCommand::SimctlDeleteUnavailable,
            xcrun.clone(),
            home.path(),
            &idle(),
            1_000,
        )
        .unwrap();
        std::fs::write(home.path().join("list.json"), list_json(&[A, B])).unwrap();
        let out = run_with(&plan, Some(xcrun.as_path()), home.path(), &idle(), 2_000);
        assert_eq!(out.status, OwnerStatus::Refused);
        assert!(home
            .path()
            .join("Library/Developer/CoreSimulator/Devices")
            .join(A)
            .exists());
    }

    #[test]
    fn stale_plans_other_binaries_and_empty_lists_are_refused() {
        let home = Temp::new("t4");
        let xcrun = fake_xcrun(home.path(), &[A]);
        let plan = plan_with(
            OwnerCommand::SimctlDeleteUnavailable,
            xcrun.clone(),
            home.path(),
            &idle(),
            1_000,
        )
        .unwrap();
        let late = run_with(
            &plan,
            Some(xcrun.as_path()),
            home.path(),
            &idle(),
            1_000 + PLAN_TTL_MS + 1,
        );
        assert_eq!(late.status, OwnerStatus::Refused);
        let moved = run_with(
            &plan,
            Some(home.path().join("other").as_path()),
            home.path(),
            &idle(),
            2_000,
        );
        assert_eq!(moved.status, OwnerStatus::Refused);
        assert!(home
            .path()
            .join("Library/Developer/CoreSimulator/Devices")
            .join(A)
            .exists());

        let empty_home = Temp::new("t5");
        let none = fake_xcrun(empty_home.path(), &[]);
        let plan = plan_with(
            OwnerCommand::SimctlDeleteUnavailable,
            none.clone(),
            empty_home.path(),
            &idle(),
            1_000,
        )
        .unwrap();
        assert!(!plan.ready());
        let out = run_with(
            &plan,
            Some(none.as_path()),
            empty_home.path(),
            &idle(),
            2_000,
        );
        assert_eq!(out.status, OwnerStatus::Refused);
    }

    /// A fake pnpm whose store holds `keep` and `orphan`; prune removes `orphan`.
    fn fake_pnpm(home: &Path) -> (PathBuf, PathBuf) {
        let store = home.join("store/v10");
        std::fs::create_dir_all(&store).unwrap();
        std::fs::write(store.join("keep"), vec![0u8; 8192]).unwrap();
        std::fs::write(store.join("orphan"), vec![0u8; 16384]).unwrap();
        let pnpm = home.join("pnpm");
        script(
            &pnpm,
            &format!(
                r#"[ "$npm_config_update_notifier" = false ] || {{ echo "notifier on" >&2; exit 4; }}
case "$*" in
  "store path") echo "{store}" ;;
  "store prune") rm -f "{store}/orphan"; echo "Removed 1 package" ;;
  *) echo "unexpected: $*" >&2; exit 2 ;;
esac"#,
                store = store.display()
            ),
        );
        (pnpm, store)
    }

    #[test]
    fn pnpm_prune_runs_after_a_preview_and_reports_what_it_freed() {
        let home = Temp::new("t6");
        let (pnpm, store) = fake_pnpm(home.path());
        let plan = plan_with(
            OwnerCommand::PnpmStorePrune,
            pnpm.clone(),
            home.path(),
            &idle(),
            1_000,
        )
        .unwrap();
        assert_eq!(plan.store(), Some(store.as_path()));
        assert!(plan.bytes() >= 8192 + 16384);
        assert!(store.join("orphan").exists(), "the preview removes nothing");
        let out = run_with(&plan, Some(pnpm.as_path()), home.path(), &idle(), 2_000);
        assert_eq!(out.status, OwnerStatus::Done, "{out:?}");
        assert!(out.freed >= 16384);
        assert_eq!(out.output, "Removed 1 package");
        assert!(store.join("keep").exists() && !store.join("orphan").exists());
    }

    #[test]
    fn pnpm_is_refused_while_pnpm_runs() {
        let home = Temp::new("t7");
        let (pnpm, store) = fake_pnpm(home.path());
        let busy = Busy::from_processes(
            vec![Proc {
                script: None,
                pid: 42,
                name: "pnpm".into(),
                exe: None,
                cwd: None,
            }],
            1_000,
        );
        let err = plan_with(
            OwnerCommand::PnpmStorePrune,
            pnpm.clone(),
            home.path(),
            &busy,
            1_000,
        )
        .unwrap_err();
        assert!(err.contains("pid 42"), "{err}");
        let plan = plan_with(
            OwnerCommand::PnpmStorePrune,
            pnpm.clone(),
            home.path(),
            &idle(),
            1_000,
        )
        .unwrap();
        let out = run_with(&plan, Some(pnpm.as_path()), home.path(), &busy, 2_000);
        assert_eq!(out.status, OwnerStatus::Refused);
        assert!(store.join("orphan").exists());
    }

    #[test]
    fn only_two_targets_have_a_command_and_udids_are_checked() {
        assert_eq!(
            OwnerCommand::for_target("simulator-devices"),
            Some(OwnerCommand::SimctlDeleteUnavailable)
        );
        assert_eq!(
            OwnerCommand::for_target("pnpm-store"),
            Some(OwnerCommand::PnpmStorePrune)
        );
        for id in ["simulator-runtimes", "docker-desktop-disk", "ollama-models"] {
            assert_eq!(OwnerCommand::for_target(id), None);
        }
        assert_eq!(
            last_line("log one\nlog two\nUnable to locate device set\n\n"),
            "Unable to locate device set"
        );
        assert!(last_line(&"x".repeat(500)).chars().count() <= 301);
        assert!(is_udid(A));
        assert!(!is_udid("../../etc"));
        let items = parse_unavailable(
            r#"{"devices":{"com.apple.CoreSimulator.SimRuntime.iOS-17-0":[
                {"udid":"../x","name":"Bad","isAvailable":false},
                {"udid":"CCCCCCCC-1111-2222-3333-444444444444","name":"Fine","isAvailable":true}]}}"#,
            Path::new("/d"),
        )
        .unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].path, None);
    }

    #[test]
    fn an_unread_process_list_holds_pnpm_but_not_simctl() {
        let home = Temp::new("t8");
        let (pnpm, store) = fake_pnpm(home.path());
        let unknown = Busy::unknown(1_000);
        let err = plan_with(
            OwnerCommand::PnpmStorePrune,
            pnpm.clone(),
            home.path(),
            &unknown,
            1_000,
        )
        .unwrap_err();
        assert!(err.contains("could not read"), "{err}");
        let plan = plan_with(
            OwnerCommand::PnpmStorePrune,
            pnpm.clone(),
            home.path(),
            &idle(),
            1_000,
        )
        .unwrap();
        let out = run_with(&plan, Some(pnpm.as_path()), home.path(), &unknown, 2_000);
        assert_eq!(out.status, OwnerStatus::Refused);
        assert!(store.join("orphan").exists());
        // simctl has no owner process to wait for.
        let xcrun = fake_xcrun(home.path(), &[A]);
        assert!(plan_with(
            OwnerCommand::SimctlDeleteUnavailable,
            xcrun,
            home.path(),
            &unknown,
            1_000
        )
        .is_ok());
    }

    #[test]
    fn pnpm_run_by_node_holds_the_prune() {
        let home = Temp::new("t9");
        let (pnpm, _store) = fake_pnpm(home.path());
        let busy = Busy::from_processes(
            vec![Proc {
                script: Some("pnpm.cjs".into()),
                pid: 77,
                name: "node".into(),
                exe: Some(PathBuf::from("/usr/local/bin/node")),
                cwd: None,
            }],
            1_000,
        );
        let err = plan_with(
            OwnerCommand::PnpmStorePrune,
            pnpm,
            home.path(),
            &busy,
            1_000,
        )
        .unwrap_err();
        assert!(err.contains("pid 77"), "{err}");
    }

    #[test]
    fn an_error_after_simctl_did_its_work_is_reported() {
        let home = Temp::new("t10");
        let xcrun = fake_xcrun_then(home.path(), &[A], "echo 'lost the service' >&2; exit 3");
        let plan = plan_with(
            OwnerCommand::SimctlDeleteUnavailable,
            xcrun.clone(),
            home.path(),
            &idle(),
            1_000,
        )
        .unwrap();
        let out = run_with(&plan, Some(xcrun.as_path()), home.path(), &idle(), 2_000);
        // The listing confirms the work, so it is done, and the error stays with it.
        assert_eq!(out.status, OwnerStatus::Done, "{out:?}");
        assert_eq!(out.removed, 1);
        let reason = out.reason.unwrap_or_default();
        assert!(reason.contains("lost the service"), "{reason}");
    }
}
