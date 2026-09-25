//! Enumerate listening sockets and enrich them with process information.
//!
//! Socket enumeration uses the OS socket tables directly (via the `listeners` crate)
//! rather than shelling out to `lsof`/`netstat`, which keeps polling cheap enough to run
//! every couple of seconds in a tray app.

use std::collections::BTreeMap;
use std::net::IpAddr;

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use crate::error::{Error, Result};
use crate::model::{scope_of, PortEntry, Protocol, Snapshot};

/// Stateful discovery engine.
///
/// Keep one instance alive between polls: CPU usage is a delta between two refreshes,
/// so a fresh instance always reports `0.0` on its first snapshot.
pub struct Discovery {
    system: System,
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
        }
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

        // Merge (pid, port, protocol) so dual-stack binds become one entry.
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

        let pids: Vec<Pid> = grouped
            .keys()
            .map(|(_, _, pid)| Pid::from_u32(*pid))
            .collect();
        self.refresh_processes(&pids);

        let entries = grouped
            .into_iter()
            .map(|((port, protocol, pid), merged)| self.build_entry(port, protocol, pid, merged))
            .collect();

        Ok(Snapshot {
            taken_at_ms: unix_now_ms(),
            entries,
        })
    }

    fn refresh_processes(&mut self, pids: &[Pid]) {
        let kind = ProcessRefreshKind::nothing()
            .with_cpu()
            .with_memory()
            .with_cmd(UpdateKind::OnlyIfNotSet)
            .with_cwd(UpdateKind::OnlyIfNotSet)
            .with_exe(UpdateKind::OnlyIfNotSet);
        self.system
            .refresh_processes_specifics(ProcessesToUpdate::Some(pids), true, kind);
    }

    fn build_entry(&self, port: u16, protocol: Protocol, pid: u32, merged: Merged) -> PortEntry {
        let scope = scope_of(&merged.addrs);
        let process = self.system.process(Pid::from_u32(pid));

        let process_name = process
            .map(|p| p.name().to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or(merged.name);

        let exe = process
            .and_then(|p| p.exe().map(std::path::Path::to_path_buf))
            .or_else(|| (!merged.path.is_empty()).then(|| merged.path.into()));

        PortEntry {
            port,
            protocol,
            bind_addrs: merged.addrs,
            scope,
            pid,
            parent_pid: process.and_then(sysinfo::Process::parent).map(Pid::as_u32),
            process_name,
            exe,
            cmdline: process
                .map(|p| {
                    p.cmd()
                        .iter()
                        .map(|a| a.to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default(),
            cwd: process.and_then(|p| p.cwd().map(std::path::Path::to_path_buf)),
            started_at: process.map(sysinfo::Process::start_time).filter(|t| *t > 0),
            cpu_percent: process.map_or(0.0, sysinfo::Process::cpu_usage),
            memory_bytes: process.map_or(0, sysinfo::Process::memory),
        }
    }
}

#[allow(clippy::cast_possible_truncation)] // u64 ms will not overflow for ~584 million years
fn unix_now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

struct Merged {
    name: String,
    path: String,
    addrs: Vec<IpAddr>,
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
    #![allow(clippy::expect_used)] // tests may panic on setup failure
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
        assert!(!entry.process_name.is_empty());
    }
}
