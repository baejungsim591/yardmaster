//! Core library for discovering, identifying, and safely stopping processes that
//! listen on local ports.
//!
//! This crate has no UI or framework dependencies. The CLI, the MCP server, and the
//! desktop app are all thin clients over the types and functions exposed here.
//!
//! # Example
//!
//! ```no_run
//! let snapshot = portkit_core::snapshot()?;
//! for entry in &snapshot.entries {
//!     println!("{} {} (pid {})", entry.port, entry.process_name, entry.pid);
//! }
//! # Ok::<(), portkit_core::Error>(())
//! ```

pub mod discovery;
pub mod error;
pub mod model;

pub use discovery::{snapshot, Discovery};
pub use error::{Error, Result};
pub use model::{BindScope, PortEntry, Protocol, Snapshot};
