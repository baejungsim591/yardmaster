//! Default data directories per vendor.
//!
//! Claude Code, Codex, and Gemini CLI document an override variable:
//! `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, and `GEMINI_CLI_HOME`; OpenCode follows
//! `XDG_DATA_HOME` / `XDG_CONFIG_HOME`. An empty value is treated as unset.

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

/// Gemini CLI's directory: `$GEMINI_CLI_HOME/.gemini`, else `~/.gemini`
/// (`GEMINI_CLI_HOME` stands in for the home folder, so `.gemini` is still appended).
#[must_use]
pub fn gemini_root() -> Option<PathBuf> {
    non_empty("GEMINI_CLI_HOME")
        .map(PathBuf::from)
        .or_else(home)
        .map(|h| h.join(".gemini"))
}

/// OpenCode's data directory (sessions in `opencode.db`). OpenCode uses
/// `xdg-basedir` on every OS, so this is `$XDG_DATA_HOME/opencode`, else
/// `~/.local/share/opencode`, on macOS and Windows too.
#[must_use]
pub fn opencode_root() -> Option<PathBuf> {
    non_empty("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".local").join("share")))
        .map(|d| d.join("opencode"))
}

/// OpenCode's user configuration directory (`opencode.json`, `AGENTS.md`, skills):
/// `$XDG_CONFIG_HOME/opencode`, else `~/.config/opencode`, on every OS.
#[must_use]
pub fn opencode_config_dir() -> Option<PathBuf> {
    non_empty("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".config")))
        .map(|d| d.join("opencode"))
}

/// Claude Code's cache folder (`env-paths` for `claude-cli`): MCP server logs per
/// project. `~/Library/Caches/claude-cli-nodejs` on macOS,
/// `%LOCALAPPDATA%\claude-cli-nodejs\Cache` on Windows, and
/// `$XDG_CACHE_HOME/claude-cli-nodejs` (default `~/.cache/…`) elsewhere.
#[must_use]
pub fn claude_cache_root() -> Option<PathBuf> {
    const NAME: &str = "claude-cli-nodejs";
    if cfg!(target_os = "macos") {
        home().map(|h| h.join("Library/Caches").join(NAME))
    } else if cfg!(windows) {
        non_empty("LOCALAPPDATA").map(|d| PathBuf::from(d).join(NAME).join("Cache"))
    } else {
        non_empty("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| home().map(|h| h.join(".cache")))
            .map(|d| d.join(NAME))
    }
}

fn non_empty(key: &str) -> Option<OsString> {
    std::env::var_os(key).filter(|v| !v.is_empty())
}
