//! Find a port nobody is listening on, and probe a single port by binding it.

use std::net::{Ipv4Addr, SocketAddrV4, TcpListener};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::model::{Protocol, Snapshot};

/// What binding `127.0.0.1:<port>` told us.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum PortProbe {
    /// The bind succeeded (and was released immediately).
    Free,
    /// The bind failed although no listener is visible to this user.
    Bound {
        /// OS error text.
        error: String,
        /// Likely explanation for this platform.
        hint: String,
    },
}

/// Try to bind `127.0.0.1:<port>` on TCP and report the result.
///
/// Use it when the socket table shows nothing on a port that still refuses to bind:
/// another user's process (macOS and Linux hide those from unprivileged scans) or, on
/// Windows, a port range reserved by Hyper-V / WSL.
#[must_use]
pub fn probe(port: u16) -> PortProbe {
    match TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)) {
        Ok(_) => PortProbe::Free,
        Err(e) => PortProbe::Bound {
            error: e.to_string(),
            hint: bound_hint(e.kind()).to_string(),
        },
    }
}

fn bound_hint(kind: std::io::ErrorKind) -> &'static str {
    if cfg!(windows) && kind == std::io::ErrorKind::PermissionDenied {
        return "on Windows a PermissionDenied bind with no listener usually means the port \
                is inside a reserved range (Hyper-V / WSL); see `netsh int ipv4 show \
                excludedportrange protocol=tcp`";
    }
    if cfg!(windows) {
        return "a process you cannot inspect owns it; run the command as Administrator";
    }
    "a process owned by another user (or a system service) owns it; run as root to see it"
}

/// Default search range for `free-port`.
pub const DEFAULT_RANGE: (u16, u16) = (3000, 3999);

/// First port in `from..=to` that is absent from `snapshot` and can be bound on
/// `127.0.0.1` right now.
///
/// # Errors
///
/// Returns [`Error::NoFreePort`] when the whole range is busy.
pub fn find(snapshot: &Snapshot, from: u16, to: u16) -> Result<u16> {
    for port in from..=to {
        if snapshot.is_in_use(port, Protocol::Tcp) {
            continue;
        }
        let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        if TcpListener::bind(addr).is_ok() {
            return Ok(port);
        }
    }
    Err(Error::NoFreePort(from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_ports_held_by_this_test() {
        let held = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = held.local_addr().expect("addr").port();
        let empty = Snapshot {
            taken_at_ms: 0,
            entries: Vec::new(),
            notes: Vec::new(),
        };
        let found = find(&empty, port, port.saturating_add(20)).expect("free port");
        assert_ne!(found, port);
    }

    #[test]
    fn probe_distinguishes_free_from_bound() {
        let held = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = held.local_addr().expect("addr").port();
        assert!(matches!(probe(port), PortProbe::Bound { .. }));
        drop(held);
        assert_eq!(probe(port), PortProbe::Free);
    }
}
