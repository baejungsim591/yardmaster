//! Error types shared across the core crate.

/// Errors produced by the core crate.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The operating system socket table could not be read.
    #[error("failed to enumerate listening sockets: {0}")]
    Discovery(String),

    /// The current operating system is not supported for socket discovery.
    #[error("socket discovery is not supported on this operating system")]
    UnsupportedPlatform,

    /// An OS-level failure while terminating a process (not a permission problem;
    /// those are reported inside [`crate::KillReport`]).
    #[error("failed to terminate process: {0}")]
    Kill(String),

    /// No free port could be found in the requested range.
    #[error("no free port in range {0}-{1}")]
    NoFreePort(u16, u16),

    /// The config file could not be read, parsed, or written.
    #[error("config error: {0}")]
    Config(String),
}

/// Convenience alias used throughout the crate.
pub type Result<T> = std::result::Result<T, Error>;
