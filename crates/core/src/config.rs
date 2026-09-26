//! User configuration shared by every client: extra protected processes, per-port
//! labels, pins, hidden ports, and tray-app settings.
//!
//! One JSON file in the OS config directory:
//!
//! | OS | Path |
//! |---|---|
//! | macOS | `~/Library/Application Support/portkit/config.json` |
//! | Linux | `$XDG_CONFIG_HOME/portkit/config.json` (default `~/.config/portkit/`) |
//! | Windows | `%APPDATA%\portkit\config.json` |
//!
//! Ports are keyed by [`port_key`] (`tcp:3000`) rather than by PID, because a pin or
//! label is about "whatever runs on 3000", which survives restarts.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::model::Protocol;

/// Directory name under the OS config root. Renamed together with the project.
const DIR_NAME: &str = "portkit";
const FILE_NAME: &str = "config.json";

/// Default global shortcut that toggles the popover. `Alt+Shift+P` avoids the common
/// editor command-palette binding (`Cmd/Ctrl+Shift+P`).
pub const DEFAULT_SHORTCUT: &str = "Alt+Shift+P";

/// Tray-app preferences. Stored in the shared file so a future CLI `config` command can
/// edit them too.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    /// Global shortcut that toggles the popover; `None` disables it.
    pub shortcut: Option<String>,
    /// Notify when a new dev port appears while the popover is hidden.
    pub notify_new_ports: bool,
    /// Notify when a listener becomes an orphan (agent session ended, cwd deleted).
    pub notify_orphans: bool,
    /// Show system and editor helper ports without toggling.
    pub show_hidden: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            shortcut: Some(DEFAULT_SHORTCUT.to_string()),
            notify_new_ports: true,
            notify_orphans: true,
            show_hidden: false,
        }
    }
}

/// Everything the user can persist.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Extra case-insensitive substrings that make a process protected, on top of the
    /// built-in list in [`crate::kill::PROTECTED_SUBSTRINGS`].
    pub protected: Vec<String>,
    /// `port_key` → user label shown instead of the detected title.
    pub labels: BTreeMap<String, String>,
    /// Ports pinned to the top of the list.
    pub pins: BTreeSet<String>,
    /// Ports the user hid explicitly.
    pub hidden: BTreeSet<String>,
    /// Tray-app settings.
    pub app: AppSettings,
}

/// Key used for labels, pins, and hidden entries, e.g. `tcp:3000`.
#[must_use]
pub fn port_key(protocol: Protocol, port: u16) -> String {
    let proto = match protocol {
        Protocol::Tcp => "tcp",
        Protocol::Udp => "udp",
    };
    format!("{proto}:{port}")
}

/// Location of the config file for this user, or `None` when no home directory is known.
#[must_use]
pub fn config_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join(FILE_NAME))
}

fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("PORTKIT_CONFIG_DIR") {
        return Some(PathBuf::from(dir));
    }
    #[cfg(target_os = "macos")]
    {
        home().map(|h| h.join("Library/Application Support").join(DIR_NAME))
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| home().map(|h| h.join("AppData/Roaming")))
            .map(|d| d.join(DIR_NAME))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| home().map(|h| h.join(".config")))
            .map(|d| d.join(DIR_NAME))
    }
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

impl Config {
    /// Load from the default path. A missing file yields the defaults.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Config`] when the file exists but cannot be read or parsed; a
    /// corrupt file is reported rather than silently replaced.
    pub fn load() -> Result<Self> {
        match config_path() {
            Some(path) => Self::load_from(&path),
            None => Ok(Self::default()),
        }
    }

    /// Load from an explicit path. A missing file yields the defaults.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Config`] when the file exists but cannot be read or parsed.
    pub fn load_from(path: &Path) -> Result<Self> {
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|e| Error::Config(format!("{}: {e}", path.display()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(Error::Config(format!("{}: {e}", path.display()))),
        }
    }

    /// Save to the default path, creating the directory if needed.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Config`] when no config directory is known or the write fails.
    pub fn save(&self) -> Result<()> {
        let path = config_path().ok_or_else(|| Error::Config("no config directory".into()))?;
        self.save_to(&path)
    }

    /// Save to an explicit path atomically (write a sibling temp file, then rename).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Config`] when the directory cannot be created or the write fails.
    pub fn save_to(&self, path: &Path) -> Result<()> {
        let dir = path
            .parent()
            .ok_or_else(|| Error::Config(format!("{}: no parent directory", path.display())))?;
        fs::create_dir_all(dir).map_err(|e| Error::Config(format!("{}: {e}", dir.display())))?;
        let json = serde_json::to_vec_pretty(self).map_err(|e| Error::Config(e.to_string()))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json).map_err(|e| Error::Config(format!("{}: {e}", tmp.display())))?;
        fs::rename(&tmp, path).map_err(|e| Error::Config(format!("{}: {e}", path.display())))
    }

    /// User label for a port, if any.
    #[must_use]
    pub fn label(&self, protocol: Protocol, port: u16) -> Option<&str> {
        self.labels
            .get(&port_key(protocol, port))
            .map(String::as_str)
    }

    /// Whether the port is pinned.
    #[must_use]
    pub fn is_pinned(&self, protocol: Protocol, port: u16) -> bool {
        self.pins.contains(&port_key(protocol, port))
    }

    /// Whether the user hid the port.
    #[must_use]
    pub fn is_hidden(&self, protocol: Protocol, port: u16) -> bool {
        self.hidden.contains(&port_key(protocol, port))
    }

    /// Set or clear (empty / whitespace) a label. Returns whether anything changed.
    pub fn set_label(&mut self, protocol: Protocol, port: u16, label: Option<&str>) -> bool {
        let key = port_key(protocol, port);
        match label.map(str::trim).filter(|l| !l.is_empty()) {
            Some(l) => self.labels.insert(key, l.to_string()).as_deref() != Some(l),
            None => self.labels.remove(&key).is_some(),
        }
    }

    /// Toggle a pin. Returns the new state.
    pub fn toggle_pin(&mut self, protocol: Protocol, port: u16) -> bool {
        toggle(&mut self.pins, port_key(protocol, port))
    }

    /// Toggle user-hidden. Returns the new state.
    pub fn toggle_hidden(&mut self, protocol: Protocol, port: u16) -> bool {
        toggle(&mut self.hidden, port_key(protocol, port))
    }
}

fn toggle(set: &mut BTreeSet<String>, key: String) -> bool {
    if set.remove(&key) {
        false
    } else {
        set.insert(key);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_yields_defaults() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cfg = Config::load_from(&dir.path().join("nope.json")).expect("load");
        assert_eq!(cfg, Config::default());
        assert_eq!(cfg.app.shortcut.as_deref(), Some(DEFAULT_SHORTCUT));
    }

    #[test]
    fn corrupt_file_is_an_error_not_a_reset() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("config.json");
        fs::write(&path, b"{ not json").expect("write");
        assert!(matches!(Config::load_from(&path), Err(Error::Config(_))));
    }

    #[test]
    fn round_trip_and_partial_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("nested").join("config.json");
        let mut cfg = Config::default();
        assert!(cfg.set_label(Protocol::Tcp, 3000, Some("  Blog  ")));
        assert!(!cfg.set_label(Protocol::Tcp, 3000, Some("Blog")));
        assert!(cfg.toggle_pin(Protocol::Tcp, 3000));
        assert!(cfg.toggle_hidden(Protocol::Udp, 5353));
        cfg.protected.push("my-daemon".into());
        cfg.save_to(&path).expect("save");

        let back = Config::load_from(&path).expect("load");
        assert_eq!(back, cfg);
        assert_eq!(back.label(Protocol::Tcp, 3000), Some("Blog"));
        assert!(back.is_pinned(Protocol::Tcp, 3000));
        assert!(back.is_hidden(Protocol::Udp, 5353));
        assert!(!path.with_extension("json.tmp").exists());

        // Old or hand-edited files with missing keys still load.
        fs::write(&path, br#"{"labels":{"tcp:80":"nginx"}}"#).expect("write");
        let partial = Config::load_from(&path).expect("load partial");
        assert_eq!(partial.label(Protocol::Tcp, 80), Some("nginx"));
        assert!(partial.app.notify_new_ports);
    }

    #[test]
    fn clearing_a_label_removes_it() {
        let mut cfg = Config::default();
        cfg.set_label(Protocol::Tcp, 1, Some("x"));
        assert!(cfg.set_label(Protocol::Tcp, 1, Some("   ")));
        assert!(cfg.labels.is_empty());
        assert!(!cfg.set_label(Protocol::Tcp, 1, None));
    }

    #[test]
    fn toggles_flip() {
        let mut cfg = Config::default();
        assert!(cfg.toggle_pin(Protocol::Tcp, 1));
        assert!(!cfg.toggle_pin(Protocol::Tcp, 1));
        assert!(!cfg.is_pinned(Protocol::Tcp, 1));
    }

    #[test]
    fn config_dir_override() {
        // Only checks the override branch; the platform branches need a real HOME.
        std::env::set_var("PORTKIT_CONFIG_DIR", "/tmp/portkit-test-cfg");
        assert_eq!(
            config_path(),
            Some(PathBuf::from("/tmp/portkit-test-cfg/config.json"))
        );
        std::env::remove_var("PORTKIT_CONFIG_DIR");
    }
}
