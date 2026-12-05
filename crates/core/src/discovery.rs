//! Enumerate listening sockets and enrich them with everything the core knows.
//!
//! Socket enumeration uses the OS socket tables directly (via the `listeners` crate)
//! rather than shelling out to `lsof`/`netstat`, which keeps polling cheap enough to run
//! every couple of seconds in a tray app.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};

use sysinfo::System;

use crate::agent;
use crate::classify::{self, ClassifyInput};
use crate::error::{Error, Result};
use crate::model::{scope_of, PortEntry, Protocol, Snapshot};
use crate::process::{ProcessFacts, ProcessTable};
use crate::project::{self, ProjectInput};

/// Stateful discovery engine.
///
/// Keep one instance alive between polls: CPU usage is a delta between two refreshes,
/// so a fresh instance always reports `0.0` on its first snapshot.
pub struct Discovery {
    system: System,
    home: Option<PathBuf>,
}

impl Default for Discovery {
    fn default() -> Self {
        Self::new()
    }
}

impl Discovery {
    /// Create an engine with an empty process cache.
    #[must_use]
    pub fn new() -> Self {
        Self {
            system: System::new(),
            home: home_dir(),
        }
    }

    /// The processes listening on TCP `port` on this machine, from the OS socket table.
    /// Used to check that a local server is the process a file says it is before
    /// anything is sent to it.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnsupportedPlatform`] where socket enumeration is not supported
    /// and [`Error::Discovery`] when the OS refuses the socket table.
    pub fn tcp_listener_pids(port: u16) -> Result<Vec<u32>> {
        if !listeners::IS_OS_SUPPORTED {
            return Err(Error::UnsupportedPlatform);
        }
        let raw = listeners::get_all().map_err(|e| Error::Discovery(e.to_string()))?;
        let mut pids: Vec<u32> = raw
            .into_iter()
            .filter(|l| {
                l.protocol == listeners::Protocol::TCP
                    && l.state == listeners::SocketState::Listen
                    && l.socket.port() == port
            })
            .map(|l| l.process.pid)
            .collect();
        pids.sort_unstable();
        pids.dedup();
        Ok(pids)
    }

    /// Take a snapshot of every TCP listener and bound UDP socket on the machine.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnsupportedPlatform`] on operating systems the socket
    /// enumeration does not support, and [`Error::Discovery`] if the OS refuses to
    /// provide the socket table.
    pub fn snapshot(&mut self) -> Result<Snapshot> {
        if !listeners::IS_OS_SUPPORTED {
            return Err(Error::UnsupportedPlatform);
        }
        let raw = listeners::get_all().map_err(|e| Error::Discovery(e.to_string()))?;
        let grouped = group(raw);

        let roots: Vec<u32> = grouped.keys().map(|(_, _, pid)| *pid).collect();
        let mut table = ProcessTable::collect(&mut self.system, &roots);
        let referenced: Vec<u32> = roots
            .iter()
            .flat_map(|pid| agent::referenced_pids(&table, *pid))
            .collect();
        table.ensure(&mut self.system, &referenced);

        let entries: Vec<PortEntry> = grouped
            .into_iter()
            .map(|((port, protocol, pid), merged)| {
                self.build_entry(&table, port, protocol, pid, merged)
            })
            .collect();

        Ok(Snapshot {
            taken_at_ms: unix_now_ms(),
            notes: platform_notes(&entries),
            entries,
        })
    }

    /// Which agent session (if any) started *this* process.
    ///
    /// Used by the MCP server to tell "my own dev server" from another agent's, so an
    /// agent can stop what it started but not what a colleague's session is using.
    pub fn self_owner(&mut self) -> Option<agent::AgentOwner> {
        let me = std::process::id();
        let mut table = ProcessTable::collect(&mut self.system, &[me]);
        let referenced = agent::referenced_pids(&table, me);
        table.ensure(&mut self.system, &referenced);
        agent::attribute(&table, me)
    }

    fn build_entry(
        &self,
        table: &ProcessTable,
        port: u16,
        protocol: Protocol,
        pid: u32,
        merged: Merged,
    ) -> PortEntry {
        let scope = scope_of(&merged.addrs);
        let facts = table.get(pid);
        let ancestors = table.ancestors(pid);
        let parent = ancestors.first().copied();

        let process_name = facts
            .map(|f| f.name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or(merged.name);
        let exe = facts
            .and_then(|f| f.exe.clone())
            .or_else(|| (!merged.path.is_empty()).then(|| PathBuf::from(&merged.path)));
        let cwd = facts.and_then(|f| f.cwd.clone());
        let cwd_exists = cwd.as_deref().is_none_or(Path::exists);
        let empty: &[String] = &[];

        let project = project::infer(&ProjectInput {
            cwd: cwd.as_deref(),
            exe: exe.as_deref(),
            parent_cwd: parent.and_then(|p| p.cwd.as_deref()),
            cmdline: facts.map_or(empty, |f| f.cmdline.as_slice()),
            parent_cmdline: parent.map_or(empty, |p| p.cmdline.as_slice()),
            process_name: &process_name,
            home: self.home.as_deref(),
        });

        let owner = agent::attribute(table, pid);
        let same_user = table.is_current_user(facts.and_then(|f| f.user.as_deref()));
        let parent_pid = facts.and_then(|f| f.parent_pid);
        let parent_is_init = parent.is_some_and(is_init);

        let mut classify_input = ClassifyInput {
            process_name: &process_name,
            exe: exe.as_deref(),
            port,
            same_user,
            has_project: project.as_ref().is_some_and(|p| p.manifest.is_some()),
            is_orphan: false,
        };
        let provisional = classify::classify(&classify_input);
        let is_dev_runtime = classify::is_dev_runtime(&process_name, exe.as_deref());
        let orphan = agent::orphan_reason(
            cwd_exists,
            owner.as_ref(),
            parent_pid,
            parent_is_init,
            is_dev_runtime,
        );
        classify_input.is_orphan = orphan.is_some();
        let classification = if orphan.is_some() {
            classify::classify(&classify_input)
        } else {
            provisional
        };

        PortEntry {
            port,
            protocol,
            bind_addrs: merged.addrs,
            scope,
            pid,
            parent_pid,
            process_name,
            exe,
            cmdline: facts.map_or_else(Vec::new, |f| crate::redact::redact_cmdline(&f.cmdline)),
            cwd,
            cwd_exists,
            started_at: facts.and_then(|f| f.started_at),
            cpu_percent: facts.map_or(0.0, |f| f.cpu_percent),
            memory_bytes: facts.map_or(0, |f| f.memory_bytes),
            user: facts.and_then(|f| f.user.clone()),
            same_user,
            project,
            agent: owner,
            orphan,
            classification,
        }
    }
}

fn is_init(facts: &ProcessFacts) -> bool {
    facts.pid == 1
        || matches!(
            facts.exe_basename().as_str(),
            "launchd" | "systemd" | "init"
        )
}

struct Merged {
    name: String,
    path: String,
    addrs: Vec<IpAddr>,
}

/// Merge `(port, protocol, pid)` so dual-stack binds become one entry; keep only
/// TCP listeners and UDP sockets with a real port.
fn group(
    raw: std::collections::HashSet<listeners::Listener>,
) -> BTreeMap<(u16, Protocol, u32), Merged> {
    let mut grouped: BTreeMap<(u16, Protocol, u32), Merged> = BTreeMap::new();
    for listener in raw {
        let protocol = match listener.protocol {
            listeners::Protocol::TCP => Protocol::Tcp,
            listeners::Protocol::UDP => Protocol::Udp,
        };
        if protocol == Protocol::Tcp && listener.state != listeners::SocketState::Listen {
            continue;
        }
        let port = listener.socket.port();
        if port == 0 {
            continue;
        }
        let entry = grouped
            .entry((port, protocol, listener.process.pid))
            .or_insert_with(|| Merged {
                name: listener.process.name.clone(),
                path: listener.process.path.clone(),
                addrs: Vec::new(),
            });
        let addr = listener.socket.ip();
        if !entry.addrs.contains(&addr) {
            entry.addrs.push(addr);
        }
    }
    grouped
}

/// Caveats the OS imposes on an unprivileged scan.
///
/// Linux: `/proc/net/tcp*` lists every listening socket, but mapping a socket to its
/// process needs read access to that process's `/proc/<pid>/fd`, which other users'
/// processes deny. The `listeners` crate silently drops those, so count them here and say
/// so instead of pretending the port is free.
fn platform_notes(entries: &[PortEntry]) -> Vec<String> {
    #[cfg(target_os = "linux")]
    {
        // One /proc/net/tcp* row per bound address; a dual-stack `::` bind is one row.
        let visible: usize = entries
            .iter()
            .filter(|e| e.protocol == Protocol::Tcp)
            .map(|e| e.bind_addrs.len().max(1))
            .sum();
        let total = linux_listening_tcp_sockets();
        if total > visible {
            let missing = total - visible;
            return vec![format!(
                "{missing} listening TCP socket{} belong{} to processes you cannot inspect \
                 (another user or a system service); run as root to see them",
                if missing == 1 { "" } else { "s" },
                if missing == 1 { "s" } else { "" }
            )];
        }
        Vec::new()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = entries;
        Vec::new()
    }
}

/// Count LISTEN (state `0A`) rows in `/proc/net/tcp` and `/proc/net/tcp6`.
#[cfg(target_os = "linux")]
fn linux_listening_tcp_sockets() -> usize {
    ["/proc/net/tcp", "/proc/net/tcp6"]
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .map(|text| {
            text.lines()
                .skip(1)
                .filter(|line| line.split_whitespace().nth(3) == Some("0A"))
                .count()
        })
        .sum()
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

#[allow(clippy::cast_possible_truncation)] // u64 ms will not overflow for ~584 million years
fn unix_now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// One-shot convenience wrapper around [`Discovery::snapshot`].
///
/// CPU usage is always `0.0` here; use a long-lived [`Discovery`] for real numbers.
///
/// # Errors
///
/// See [`Discovery::snapshot`].
pub fn snapshot() -> Result<Snapshot> {
    Discovery::new().snapshot()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn finds_a_socket_this_test_opened() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
        let port = listener.local_addr().expect("local addr").port();

        let snap = snapshot().expect("snapshot");
        let entry = snap
            .tcp(port)
            .expect("our own listener should be discovered");

        assert_eq!(entry.pid, std::process::id());
        assert_eq!(entry.scope, crate::BindScope::Loopback);
        assert!(!entry.process_name.is_empty(), "{entry:?}");
        assert!(
            entry.same_user,
            "the test process must be recognised as ours"
        );
        assert!(entry.cwd_exists);
        // The test binary runs from the workspace, so the project should be this crate.
        let project = entry.project.as_ref().expect("project for the test binary");
        assert_eq!(project.kind, crate::ProjectKind::Rust);
    }
}
