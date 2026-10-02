//! Default data directories per vendor.
//!
//! Both vendors document an override variable: `CLAUDE_CONFIG_DIR` for Claude Code and
//! `CODEX_HOME` for Codex. An empty value is treated as unset.

use std::ffi::OsString;
use std::path::PathBuf;

/// The current user's home directory (`HOME`, then `USERPROFILE` on Windows).
#[must_use]
pub fn home() -> Option<PathBuf> {
    non_empty("HOME")
        .or_else(|| non_empty("USERPROFILE"))
        .map(PathBuf::from)
}

/// Claude Code's data directory: `$CLAUDE_CONFIG_DIR`, else `~/.claude`.
#[must_use]
pub fn claude_root() -> Option<PathBuf> {
    non_empty("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".claude")))
}

/// Codex's data directory: `$CODEX_HOME`, else `~/.codex`.
#[must_use]
pub fn codex_root() -> Option<PathBuf> {
    non_empty("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".codex")))
}

fn non_empty(key: &str) -> Option<OsString> {
    std::env::var_os(key).filter(|v| !v.is_empty())
}
