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
    /// A vendor database (OpenCode's `opencode.db`) could not be opened or queried.
    #[error("cannot read database {path}: {message}")]
    Database {
        /// The database file.
        path: PathBuf,
        /// What SQLite reported.
        message: String,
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
    /// No agent has an MCP server by this name (or not the agent asked for).
    #[error("no MCP server named {name:?}{}", .agent.as_ref().map(|a| format!(" in {a}")).unwrap_or_default())]
    NoServer {
        /// The name asked for.
        name: String,
        /// The agent asked for, when one was.
        agent: Option<String>,
    },
    /// Several agents use the name for different servers, and none was picked.
    #[error("{name:?} names different servers: {}; pick the agent to copy from", .choices.join(", "))]
    AmbiguousServer {
        /// The name asked for.
        name: String,
        /// Each entry, as `Agent (scope in project)`.
        choices: Vec<String>,
    },
    /// The canonical skills folder has no skill by this name.
    #[error("no skill named {0:?} in ~/.agents/skills")]
    UnknownSkill(String),
    /// A skill source could not be read, fetched, or narrowed to one skill.
    #[error("{0}")]
    SkillSource(String),
    /// A rule file cannot be changed (not one Yardmaster edits, a link, not text).
    #[error("{0}")]
    RuleFile(String),
    /// Claude Code's `settings.json` cannot be changed for the status line (a link, too
    /// large, unreadable, or no Claude Code folder).
    #[error("{0}")]
    Settings(String),
    /// A value the user typed is not what was asked for (a session key).
    #[error("{0}")]
    Invalid(String),
}

/// Convenience alias used throughout the crate.
pub type Result<T> = std::result::Result<T, Error>;
