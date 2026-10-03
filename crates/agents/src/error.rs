//! Error types for the agents crate.

use std::path::PathBuf;

/// Errors produced by vendor adapters and the Reclaim archive.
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
    /// No archive batch has this id (or the id is not a batch id at all).
    #[error("no archived batch named {0:?}")]
    UnknownBatch(String),
    /// An archive manifest could not be parsed.
    #[error("archive manifest {path} is unreadable: {message}")]
    Manifest {
        /// The manifest file.
        path: PathBuf,
        /// What went wrong.
        message: String,
    },
}

/// Convenience alias used throughout the crate.
pub type Result<T> = std::result::Result<T, Error>;
