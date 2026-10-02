//! Error types for the agents crate.

use std::path::PathBuf;

/// Errors produced by vendor adapters.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A vendor directory exists but could not be read.
    #[error("cannot read {path}: {source}")]
    Io {
        /// The file or directory that failed.
        path: PathBuf,
        /// The underlying OS error.
        source: std::io::Error,
    },
}

/// Convenience alias used throughout the crate.
pub type Result<T> = std::result::Result<T, Error>;
