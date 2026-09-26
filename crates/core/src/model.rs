//! Plain data types describing what is listening on the machine.
//!
//! These types are serialisable so that every client (CLI `--json`, MCP, desktop app)
//! shares one wire format.

use std::net::IpAddr;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::agent::{AgentOwner, OrphanReason};
use crate::classify::Classification;
use crate::project::ProjectInfo;

/// Transport protocol of a listening socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    /// TCP listener (`LISTEN` state).
    Tcp,
    /// UDP socket bound to a port.
    Udp,
}

impl std::fmt::Display for Protocol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Tcp => f.write_str("tcp"),
            Self::Udp => f.write_str("udp"),
        }
    }
}

/// Whether a listener is reachable only from this machine or from the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BindScope {
    /// Bound to a loopback address only (`127.0.0.1`, `::1`).
    Loopback,
    /// Bound to a wildcard or a specific non-loopback interface; reachable from the LAN.
    Network,
}

/// One process listening on one port, enriched with everything the core knows about it.
///
/// If a process binds the same port on several addresses (for example `0.0.0.0:3000`
/// and `[::]:3000`), those are merged into a single entry with multiple `bind_addrs`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortEntry {
    /// Local port number.
    pub port: u16,
    /// Transport protocol.
    pub protocol: Protocol,
    /// Every local address this port is bound on for this process.
    pub bind_addrs: Vec<IpAddr>,
    /// Loopback-only or network-reachable.
    pub scope: BindScope,
    /// Process ID that owns the socket.
    pub pid: u32,
    /// Parent process ID, when known.
    pub parent_pid: Option<u32>,
    /// Short process name as reported by the OS (for example `node`).
    pub process_name: String,
    /// Full path of the executable, when readable.
    pub exe: Option<PathBuf>,
    /// Command line arguments, including argv[0], with secrets redacted.
    pub cmdline: Vec<String>,
    /// Current working directory of the process, when readable.
    pub cwd: Option<PathBuf>,
    /// `false` when the working directory has been deleted since the process started
    /// (the strongest "stale worktree" signal).
    pub cwd_exists: bool,
    /// Unix timestamp (seconds) when the process started, when known.
    pub started_at: Option<u64>,
    /// CPU usage in percent of one core since the previous snapshot.
    ///
    /// Zero on the first snapshot of a [`crate::Discovery`] instance because CPU usage
    /// is a delta between two refreshes.
    pub cpu_percent: f32,
    /// Resident memory in bytes.
    pub memory_bytes: u64,
    /// Owning user as an opaque identifier (uid on Unix, SID on Windows), when known.
    pub user: Option<String>,
    /// `true` when the process belongs to the user running this tool.
    pub same_user: bool,
    /// Project the process appears to belong to, inferred from its working directory.
    pub project: Option<ProjectInfo>,
    /// AI coding agent or editor that started the process, when detectable.
    pub agent: Option<AgentOwner>,
    /// Why this process looks abandoned, if it does.
    pub orphan: Option<OrphanReason>,
    /// Coarse category used for default filtering and kill protection.
    pub classification: Classification,
}

impl PortEntry {
    /// `true` when any bind address is reachable from other machines.
    #[must_use]
    pub fn is_network_reachable(&self) -> bool {
        self.scope == BindScope::Network
    }

    /// Display title: project name when known, otherwise the process name.
    #[must_use]
    pub fn title(&self) -> &str {
        self.project
            .as_ref()
            .map_or(self.process_name.as_str(), |p| p.name.as_str())
    }
}

/// The set of listening ports observed at one point in time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// When the snapshot was taken, as Unix time in milliseconds.
    pub taken_at_ms: u64,
    /// Entries sorted by port, then protocol, then PID.
    pub entries: Vec<PortEntry>,
    /// Human-readable caveats about this snapshot, e.g. listeners that exist but could
    /// not be attributed to a process without elevated rights. Empty when complete.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

impl Snapshot {
    /// Find the entry for a TCP port, if any process is listening on it.
    #[must_use]
    pub fn tcp(&self, port: u16) -> Option<&PortEntry> {
        self.entries
            .iter()
            .find(|e| e.port == port && e.protocol == Protocol::Tcp)
    }

    /// `true` when some process listens on `port` with `protocol`.
    #[must_use]
    pub fn is_in_use(&self, port: u16, protocol: Protocol) -> bool {
        self.entries
            .iter()
            .any(|e| e.port == port && e.protocol == protocol)
    }
}

/// Classify an address as loopback or network-facing.
#[must_use]
pub fn scope_of(addrs: &[IpAddr]) -> BindScope {
    if addrs.iter().all(IpAddr::is_loopback) {
        BindScope::Loopback
    } else {
        BindScope::Network
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    #[test]
    fn loopback_only_is_loopback_scope() {
        let addrs = [
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(Ipv6Addr::LOCALHOST),
        ];
        assert_eq!(scope_of(&addrs), BindScope::Loopback);
    }

    #[test]
    fn wildcard_is_network_scope() {
        let addrs = [IpAddr::V4(Ipv4Addr::UNSPECIFIED)];
        assert_eq!(scope_of(&addrs), BindScope::Network);
    }

    #[test]
    fn mixed_addresses_are_network_scope() {
        let addrs = [
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(Ipv6Addr::UNSPECIFIED),
        ];
        assert_eq!(scope_of(&addrs), BindScope::Network);
    }

    #[test]
    fn protocol_serialises_lowercase() {
        assert_eq!(
            serde_json::to_string(&Protocol::Tcp).ok().as_deref(),
            Some("\"tcp\"")
        );
    }
}
