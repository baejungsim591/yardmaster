//! Find a port nobody is listening on.

use std::net::{Ipv4Addr, SocketAddrV4, TcpListener};

use crate::error::{Error, Result};
use crate::model::{Protocol, Snapshot};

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
        };
        let found = find(&empty, port, port.saturating_add(20)).expect("free port");
        assert_ne!(found, port);
    }
}
