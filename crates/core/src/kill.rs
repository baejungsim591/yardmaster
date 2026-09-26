//! The single process-termination path.
//!
//! Every client (CLI, MCP, app) terminates through [`kill_safely`], which refuses
//! dangerous targets, re-checks the process identity so a recycled PID is never
//! signalled, sends the graceful signal to the process and its descendants, polls with
//! exponential backoff, verifies against the socket table, and only then escalates.
//! Adapted from fkill (MIT, backoff), runhq `ports.rs` (MIT, verify by re-reading
//! listeners), PortNanny `ProcessKiller.swift` (MIT, identity check and no silent
//! escalation), and portiye `ports.rs` (MIT, tree ordering).

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

use crate::error::{Error, Result};
use crate::model::{PortEntry, Protocol};

/// Process names / executable substrings that need an explicit override to kill.
/// Union of portiye `risk.ts`, PortNanny `KnownEditors.swift`, and portman (all MIT).
pub const PROTECTED_SUBSTRINGS: &[&str] = &[
    "postgres",
    "mysqld",
    "mariadb",
    "mongod",
    "redis",
    "memcached",
    "elasticsearch",
    "rabbitmq",
    "clickhouse",
    "docker",
    "com.docker",
    "containerd",
    "colima",
    "podman",
    "qemu",
    "vboxheadless",
    "vmware",
    "launchd",
    "systemd",
    "kernel_task",
    "windowserver",
    "mdnsresponder",
    "rapportd",
    "sharingd",
    "airplay",
    "controlcenter",
    "sshd",
    "coreaudiod",
    "loginwindow",
    "svchost",
    "lsass",
    "csrss",
    "wininit",
    "winlogon",
    "code helper",
    "cursor",
    "windsurf",
    "zed",
    "fleet",
    "xcode",
    "intellij",
    "idea",
    "pycharm",
    "webstorm",
    "phpstorm",
    "goland",
    "rider",
    "clion",
    "android studio",
    "sublime text",
    "electron",
];

/// Supervisors that restart their child; killing the child alone is pointless.
const SUPERVISOR_HINTS: &[(&str, &str)] = &[
    (
        "nodemon",
        "nodemon restarts the child; stop nodemon instead",
    ),
    ("pm2", "managed by pm2; use `pm2 stop <name>`"),
    ("--reload", "dev server in reload mode; stop the parent"),
    ("--watch", "watch mode; stop the parent"),
    ("cargo-watch", "cargo watch restarts the child"),
    ("cargo watch", "cargo watch restarts the child"),
    ("watchexec", "watchexec restarts the child"),
    ("supervisord", "managed by supervisord"),
    ("forever", "managed by forever"),
];

/// Options for [`kill_safely`].
#[derive(Debug, Clone)]
pub struct KillOptions {
    /// Time allowed after the graceful signal before escalating.
    pub grace: Duration,
    /// Send the forceful signal when the grace period expires.
    pub force_after_grace: bool,
    /// Also terminate descendants found in one process-tree snapshot.
    pub kill_tree: bool,
    /// Override the protected list (self, PID ≤ 1, and other users are still refused).
    pub allow_protected: bool,
    /// Extra protected substrings from user configuration.
    pub protected: Vec<String>,
}

impl Default for KillOptions {
    fn default() -> Self {
        Self {
            grace: Duration::from_secs(3),
            force_after_grace: true,
            kill_tree: true,
            allow_protected: false,
            protected: Vec::new(),
        }
    }
}

/// Result state for one process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum KillOutcome {
    /// Nothing was signalled; the process had already exited.
    AlreadyGone,
    /// Refused before any signal was sent.
    Refused {
        /// Why.
        reason: RefuseReason,
    },
    /// Exited within the grace period after the graceful signal.
    Terminated,
    /// Needed the forceful signal.
    Forced,
    /// Still alive after every stage the caller allowed.
    StillRunning,
    /// The OS refused the signal (EPERM / access denied).
    PermissionDenied,
}

/// Why a kill was refused without sending anything.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum RefuseReason {
    /// Matched the protected list.
    Protected {
        /// The substring that matched.
        matched: String,
    },
    /// The target is this very process.
    OwnProcess,
    /// PID 0 or 1.
    SystemPid,
    /// Owned by another user.
    OtherUser,
    /// The PID now belongs to a different process than the one in the snapshot.
    IdentityMismatch {
        /// Name recorded in the snapshot.
        expected: String,
        /// Name found now.
        actual: String,
    },
}

impl RefuseReason {
    /// Human-readable sentence fragment, e.g. `protected process matching 'postgres'`.
    #[must_use]
    pub fn describe(&self) -> String {
        match self {
            Self::Protected { matched } => format!("protected process matching '{matched}'"),
            Self::OwnProcess => "that is portkit itself".into(),
            Self::SystemPid => "system process".into(),
            Self::OtherUser => "owned by another user".into(),
            Self::IdentityMismatch { expected, actual } => {
                format!("pid now belongs to '{actual}', expected '{expected}'")
            }
        }
    }
}

/// Outcome for one descendant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChildOutcome {
    /// Child PID.
    pub pid: u32,
    /// Child process name.
    pub name: String,
    /// What happened to it.
    pub outcome: KillOutcome,
}

/// Full report of a [`kill_safely`] call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KillReport {
    /// Target port.
    pub port: u16,
    /// Target protocol.
    pub protocol: Protocol,
    /// Target PID.
    pub pid: u32,
    /// Target process name.
    pub process_name: String,
    /// Outcome for the main process.
    pub outcome: KillOutcome,
    /// Outcomes for descendants (empty when `kill_tree` is off).
    pub children: Vec<ChildOutcome>,
    /// The socket table no longer lists the port for any target PID.
    pub port_free: bool,
    /// A supervisor that may restart the process was detected in its ancestry.
    pub supervisor_hint: Option<String>,
    /// Wall-clock time spent.
    pub elapsed_ms: u64,
}

/// Which protected substring, if any, matches the target.
#[must_use]
pub fn protected_match(entry: &PortEntry, extra: &[String]) -> Option<String> {
    let name = entry.process_name.to_ascii_lowercase();
    let exe = entry
        .exe
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    PROTECTED_SUBSTRINGS
        .iter()
        .map(|s| (*s).to_owned())
        .chain(extra.iter().map(|s| s.to_ascii_lowercase()))
        .find(|s| name.contains(s.as_str()) || exe.contains(s.as_str()))
}

/// Detect a supervisor in the target's ancestry (hint only; nothing is killed upward).
#[must_use]
pub fn supervisor_hint(
    entry: &PortEntry,
    ancestors: &[&crate::process::ProcessFacts],
) -> Option<String> {
    let own = entry.cmdline.join(" ").to_ascii_lowercase();
    let chain = std::iter::once(own).chain(
        ancestors
            .iter()
            .take(4)
            .map(|a| a.cmdline.join(" ").to_ascii_lowercase()),
    );
    for (index, cmd) in chain.enumerate() {
        for (needle, hint) in SUPERVISOR_HINTS {
            if cmd.contains(needle) && (index > 0 || *needle == "--reload" || *needle == "--watch")
            {
                return Some((*hint).to_owned());
            }
        }
    }
    None
}

struct Target {
    pid: u32,
    name: String,
    started_at: Option<u64>,
}

/// Terminate the process holding `target.port`, safely.
///
/// # Errors
///
/// Returns [`Error::Discovery`] if the socket table cannot be re-read for
/// verification, or [`Error::Kill`] for OS-level failures other than permission
/// problems (those are reported inside the [`KillReport`]).
pub fn kill_safely(target: &PortEntry, options: &KillOptions) -> Result<KillReport> {
    let started = Instant::now();
    let mut report = KillReport {
        port: target.port,
        protocol: target.protocol,
        pid: target.pid,
        process_name: target.process_name.clone(),
        outcome: KillOutcome::AlreadyGone,
        children: Vec::new(),
        port_free: false,
        supervisor_hint: None,
        elapsed_ms: 0,
    };
    let finish = |mut r: KillReport| {
        r.elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        r
    };

    if let Some(reason) = refuse_reason(target, options) {
        report.outcome = KillOutcome::Refused { reason };
        return Ok(finish(report));
    }

    let mut system = System::new();
    let main = match identify(&mut system, target) {
        Identity::Gone => {
            report.port_free = port_free(target, &[target.pid])?;
            return Ok(finish(report));
        }
        Identity::Mismatch(actual) => {
            report.outcome = KillOutcome::Refused {
                reason: RefuseReason::IdentityMismatch {
                    expected: target.process_name.clone(),
                    actual,
                },
            };
            return Ok(finish(report));
        }
        Identity::Same(t) => t,
    };

    let children = if options.kill_tree {
        descendants(&mut system, target.pid)
    } else {
        Vec::new()
    };
    let mut all: Vec<Target> = Vec::with_capacity(children.len() + 1);
    all.push(main);
    all.extend(children);
    let pids: Vec<u32> = all.iter().map(|t| t.pid).collect();

    let graceful = signal_all(&mut system, &all, false, options.kill_tree);
    let mut survivors = wait_until_gone(&mut system, &all, target, options.grace)?;

    let forced = if !survivors.is_empty() && options.force_after_grace {
        signal_all(&mut system, &all, true, options.kill_tree);
        survivors = wait_until_gone(&mut system, &all, target, Duration::from_secs(1))?;
        true
    } else {
        false
    };

    let outcome_for = |pid: u32| -> KillOutcome {
        if survivors.contains(&pid) {
            if graceful.get(&pid) == Some(&false) && !forced {
                KillOutcome::PermissionDenied
            } else {
                KillOutcome::StillRunning
            }
        } else if forced {
            KillOutcome::Forced
        } else {
            KillOutcome::Terminated
        }
    };

    report.outcome = outcome_for(target.pid);
    report.children = all
        .iter()
        .skip(1)
        .map(|t| ChildOutcome {
            pid: t.pid,
            name: t.name.clone(),
            outcome: outcome_for(t.pid),
        })
        .collect();
    report.port_free = port_free(target, &pids)?;
    Ok(finish(report))
}

fn refuse_reason(target: &PortEntry, options: &KillOptions) -> Option<RefuseReason> {
    if target.pid <= 1 {
        return Some(RefuseReason::SystemPid);
    }
    if target.pid == std::process::id() {
        return Some(RefuseReason::OwnProcess);
    }
    if !target.same_user {
        return Some(RefuseReason::OtherUser);
    }
    if !options.allow_protected {
        if let Some(matched) = protected_match(target, &options.protected) {
            return Some(RefuseReason::Protected { matched });
        }
    }
    None
}

enum Identity {
    Gone,
    Mismatch(String),
    Same(Target),
}

fn refresh(system: &mut System, pids: &[u32]) {
    let pids: Vec<Pid> = pids.iter().map(|p| Pid::from_u32(*p)).collect();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&pids),
        true,
        ProcessRefreshKind::nothing(),
    );
}

fn identify(system: &mut System, target: &PortEntry) -> Identity {
    refresh(system, &[target.pid]);
    let Some(process) = system.process(Pid::from_u32(target.pid)) else {
        return Identity::Gone;
    };
    let name = process.name().to_string_lossy().into_owned();
    let started_at = Some(process.start_time()).filter(|t| *t > 0);
    let same_start = match (target.started_at, started_at) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    };
    if !same_start
        || (!name.is_empty() && !target.process_name.is_empty() && name != target.process_name)
    {
        return Identity::Mismatch(name);
    }
    Identity::Same(Target {
        pid: target.pid,
        name,
        started_at,
    })
}

/// One snapshot of the whole process tree, BFS from `root`, excluding ourselves and
/// PIDs ≤ 1 (a refused parent never expands into its tree).
fn descendants(system: &mut System, root: u32) -> Vec<Target> {
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let mut children: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (pid, process) in system.processes() {
        if let Some(parent) = process.parent() {
            children
                .entry(parent.as_u32())
                .or_default()
                .push(pid.as_u32());
        }
    }
    let me = std::process::id();
    let mut out = Vec::new();
    let mut seen = BTreeSet::from([root]);
    let mut queue = vec![root];
    while let Some(current) = queue.pop() {
        for child in children.get(&current).into_iter().flatten() {
            if *child <= 1 || *child == me || !seen.insert(*child) {
                continue;
            }
            if let Some(p) = system.process(Pid::from_u32(*child)) {
                out.push(Target {
                    pid: *child,
                    name: p.name().to_string_lossy().into_owned(),
                    started_at: Some(p.start_time()).filter(|t| *t > 0),
                });
            }
            queue.push(*child);
        }
    }
    out
}

/// Send the graceful or forceful signal to every target, parent first. Returns
/// pid → "signal delivered".
#[cfg(unix)]
fn signal_all(
    system: &mut System,
    targets: &[Target],
    force: bool,
    _tree: bool,
) -> BTreeMap<u32, bool> {
    use sysinfo::Signal;
    let pids: Vec<u32> = targets.iter().map(|t| t.pid).collect();
    refresh(system, &pids);
    let signal = if force { Signal::Kill } else { Signal::Term };
    targets
        .iter()
        .map(|t| {
            let delivered = system
                .process(Pid::from_u32(t.pid))
                .and_then(|p| p.kill_with(signal))
                .unwrap_or(false);
            (t.pid, delivered)
        })
        .collect()
}

/// Windows has no SIGTERM: `taskkill` asks politely, `/F` terminates. `/T` covers the
/// tree in one call, so only the root is signalled when `tree` is on.
#[cfg(windows)]
fn signal_all(
    _system: &mut System,
    targets: &[Target],
    force: bool,
    tree: bool,
) -> BTreeMap<u32, bool> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut out = BTreeMap::new();
    let roots: Vec<&Target> = if tree {
        targets.iter().take(1).collect()
    } else {
        targets.iter().collect()
    };
    for t in roots {
        let mut cmd = std::process::Command::new("taskkill");
        cmd.arg("/PID").arg(t.pid.to_string());
        if tree {
            cmd.arg("/T");
        }
        if force {
            cmd.arg("/F");
        }
        cmd.creation_flags(CREATE_NO_WINDOW);
        let delivered = match cmd.output() {
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
                output.status.success() || !stderr.contains("access is denied")
            }
            Err(_) => false,
        };
        out.insert(t.pid, delivered);
    }
    for t in targets {
        out.entry(t.pid).or_insert(true);
    }
    out
}

fn alive(system: &mut System, targets: &[Target]) -> BTreeSet<u32> {
    let pids: Vec<u32> = targets.iter().map(|t| t.pid).collect();
    refresh(system, &pids);
    targets
        .iter()
        .filter(|t| {
            system.process(Pid::from_u32(t.pid)).is_some_and(|p| {
                let start = Some(p.start_time()).filter(|s| *s > 0);
                match (t.started_at, start) {
                    (Some(a), Some(b)) => a == b,
                    _ => true,
                }
            })
        })
        .map(|t| t.pid)
        .collect()
}

fn port_free(target: &PortEntry, pids: &[u32]) -> Result<bool> {
    let listeners = listeners::get_all().map_err(|e| Error::Discovery(e.to_string()))?;
    let wanted = match target.protocol {
        Protocol::Tcp => listeners::Protocol::TCP,
        Protocol::Udp => listeners::Protocol::UDP,
    };
    Ok(!listeners.iter().any(|l| {
        l.socket.port() == target.port && l.protocol == wanted && pids.contains(&l.process.pid)
    }))
}

/// Poll with exponential backoff (10 ms → 250 ms) until every target is gone and the
/// port is free, or `timeout` elapses. Returns surviving PIDs.
fn wait_until_gone(
    system: &mut System,
    targets: &[Target],
    target: &PortEntry,
    timeout: Duration,
) -> Result<BTreeSet<u32>> {
    let deadline = Instant::now() + timeout;
    let mut delay = Duration::from_millis(10);
    let pids: Vec<u32> = targets.iter().map(|t| t.pid).collect();
    loop {
        let survivors = alive(system, targets);
        if survivors.is_empty() && port_free(target, &pids)? {
            return Ok(survivors);
        }
        if Instant::now() >= deadline {
            return Ok(survivors);
        }
        std::thread::sleep(delay.min(deadline.saturating_duration_since(Instant::now())));
        delay = (delay * 2).min(Duration::from_millis(250));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classify::{Category, Classification};
    use crate::model::BindScope;
    use std::net::TcpListener;

    fn entry(pid: u32, name: &str, port: u16) -> PortEntry {
        PortEntry {
            port,
            protocol: Protocol::Tcp,
            bind_addrs: vec![std::net::Ipv4Addr::LOCALHOST.into()],
            scope: BindScope::Loopback,
            pid,
            parent_pid: None,
            process_name: name.to_owned(),
            exe: None,
            cmdline: vec![name.to_owned()],
            cwd: None,
            cwd_exists: true,
            started_at: None,
            cpu_percent: 0.0,
            memory_bytes: 0,
            user: None,
            same_user: true,
            project: None,
            agent: None,
            orphan: None,
            classification: Classification {
                category: Category::Dev,
                hidden_by_default: false,
                helper_port: false,
                protected_by_default: false,
            },
        }
    }

    #[test]
    fn refuses_protected_system_and_self() {
        let opts = KillOptions::default();
        let postgres = kill_safely(&entry(4242, "postgres", 5432), &opts).expect("report");
        assert!(matches!(
            postgres.outcome,
            KillOutcome::Refused {
                reason: RefuseReason::Protected { .. }
            }
        ));
        let init = kill_safely(&entry(1, "launchd", 1), &opts).expect("report");
        assert_eq!(
            init.outcome,
            KillOutcome::Refused {
                reason: RefuseReason::SystemPid
            }
        );
        let me = kill_safely(&entry(std::process::id(), "test", 1), &opts).expect("report");
        assert_eq!(
            me.outcome,
            KillOutcome::Refused {
                reason: RefuseReason::OwnProcess
            }
        );
        let mut other = entry(4242, "node", 3000);
        other.same_user = false;
        let r = kill_safely(&other, &opts).expect("report");
        assert_eq!(
            r.outcome,
            KillOutcome::Refused {
                reason: RefuseReason::OtherUser
            }
        );
    }

    #[test]
    fn missing_pid_is_already_gone() {
        let r = kill_safely(
            &entry(u32::MAX - 7, "ghost", 65000),
            &KillOptions::default(),
        )
        .expect("report");
        assert_eq!(r.outcome, KillOutcome::AlreadyGone);
        assert!(r.port_free);
    }

    #[test]
    fn terminates_a_child_process_and_frees_its_port() {
        let probe = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = probe.local_addr().expect("addr").port();
        drop(probe);

        // A child that listens on the port and sleeps; python3 is available on CI images.
        let script = format!(
            "import socket,time\ns=socket.socket()\ns.bind(('127.0.0.1',{port}))\ns.listen()\ntime.sleep(60)"
        );
        let Ok(mut child) = std::process::Command::new("python3")
            .arg("-c")
            .arg(&script)
            .spawn()
        else {
            eprintln!("python3 unavailable; skipping");
            return;
        };
        let pid = child.id();
        // Give it a moment to bind.
        let mut bound = false;
        for _ in 0..50 {
            if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
                bound = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(bound, "child never bound the port");

        let mut target = entry(pid, "python3", port);
        target.process_name = String::new(); // name differs per platform; skip the name check
        let report = kill_safely(&target, &KillOptions::default()).expect("report");
        let _ = child.wait();
        assert!(
            matches!(
                report.outcome,
                KillOutcome::Terminated | KillOutcome::Forced
            ),
            "{report:?}"
        );
        assert!(report.port_free, "{report:?}");
    }

    #[test]
    fn supervisor_hint_from_parent_cmdline() {
        let e = entry(5, "node", 3000);
        let parent = crate::process::ProcessFacts {
            pid: 4,
            parent_pid: Some(1),
            name: "node".into(),
            exe: None,
            cmdline: vec!["node".into(), "/x/nodemon/bin/nodemon.js".into()],
            cwd: None,
            started_at: None,
            user: None,
            cpu_percent: 0.0,
            memory_bytes: 0,
            markers: BTreeMap::new(),
        };
        assert!(supervisor_hint(&e, &[&parent])
            .expect("hint")
            .contains("nodemon"));
        assert!(supervisor_hint(&e, &[]).is_none());
    }
}
