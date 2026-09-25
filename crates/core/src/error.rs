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
}

/// Convenience alias used throughout the crate.
pub type Result<T> = std::result::Result<T, Error>;
