//! Claude Code's plan limits reach Yardmaster only through the user's statusLine
//! command: Claude Code hands them to that command on stdin and writes them nowhere.
//! The app binary therefore doubles as the relay (`<app> limits relay`), so a user
//! without the CLI can pipe the statusLine input to it. Yardmaster never edits Claude
//! Code's settings here: Settings shows the line to add and whether a reading has
//! arrived; the one-click setup goes through `yardmaster_agents::write::statusline`.

use std::ffi::OsString;
use std::path::Path;

use serde::Serialize;
use yardmaster_agents::usage::local_format;

use crate::poller::now_ms;

/// What `limits relay --help` prints; the same text as `yardmaster limits relay --help`
/// (the app binary has no `--json`).
const RELAY_HELP: &str = "Keep Claude Code's plan limits from the JSON its statusLine command gets on stdin. Add `printf '%s' \"$input\" | yardmaster-app limits relay` to your statusLine script (after `input=$(cat)`); Yardmaster never edits Claude Code's settings. Only the limit numbers are kept; prints nothing unless --print

Usage: yardmaster-app limits relay [OPTIONS]

Options:
      --print  Print a short line (`5h 13% · 7d 12%`) for a statusLine with nothing else
  -h, --help   Print help
";

/// Run `limits relay [--print]` when those are the arguments, before any window or
/// tray exists. `--help` / `-h` print the help and never read stdin. Returns the exit code, or `None` to start the app as usual. Silent
/// unless `--print` (on Windows the release app has no console, so it prints nothing).
#[must_use]
pub fn from_args(args: impl IntoIterator<Item = OsString>) -> Option<i32> {
    let args: Vec<OsString> = args.into_iter().collect();
    let print = match args.as_slice() {
        [a, b, c] if a == "limits" && b == "relay" && (c == "--help" || c == "-h") => {
            print!("{RELAY_HELP}");
            return Some(0);
        }
        [a, b] if a == "limits" && b == "relay" => false,
        [a, b, c] if a == "limits" && b == "relay" && c == "--print" => true,
        _ => return None,
    };
    let Some(dir) = yardmaster_core::config::data_dir() else {
        return Some(1);
    };
    let Ok(fresh) = yardmaster_agents::relay_claude(std::io::stdin().lock(), &dir, now_ms()) else {
        return Some(1);
    };
    if print {
        if let Some(limits) = fresh.or_else(|| yardmaster_agents::claude_limits(&dir)) {
            println!(
                "{}",
                yardmaster_agents::quota::short_line(&limits, now_ms())
            );
        }
    }
    Some(0)
}

/// What Settings shows about the relay.
#[derive(Debug, Clone, Serialize)]
pub struct RelayStatus {
    /// The line to add to an existing statusLine script, after `input=$(cat)`.
    pub script_line: String,
    /// A statusLine command for users who have none yet (prints `5h 13% · 7d 12%`).
    pub command: String,
    /// `Last reading 14:23 · 5h 13% · 7d 12%` or `No reading yet`.
    pub last: String,
    /// Whether any reading has arrived.
    pub connected: bool,
    /// Whether Claude Code's status line already hands its input to a relay.
    pub installed: bool,
}

/// The relay lines for this app binary and the state of the last reading.
#[must_use]
pub fn status(
    exe: &Path,
    data_dir: Option<&Path>,
    claude_dir: Option<&Path>,
    now_ms: u64,
) -> RelayStatus {
    let command = yardmaster_agents::write::relay_command(&exe.to_string_lossy());
    let exe = shell_quote(&exe.to_string_lossy());
    let reading = data_dir.and_then(yardmaster_agents::claude_limits);
    RelayStatus {
        script_line: format!("printf '%s' \"$input\" | {exe} limits relay || true"),
        command,
        last: reading.as_ref().map_or_else(
            || "No reading yet".to_owned(),
            |r| {
                let format = if now_ms.saturating_sub(r.at_ms) < 24 * 3_600_000 {
                    "%H:%M"
                } else {
                    "%a %-d %b %H:%M"
                };
                format!(
                    "Last reading {} · {}",
                    local_format(r.at_ms, format),
                    yardmaster_agents::quota::short_line(r, now_ms)
                )
            },
        ),
        connected: reading.is_some(),
        installed: claude_dir.is_some_and(yardmaster_agents::write::statusline_relayed),
    }
}

/// `'/Applications/Yardmaster.app/Contents/MacOS/yardmaster-app'`, safe for a POSIX
/// shell whatever the path holds.
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn only_the_relay_arguments_are_taken() {
        assert_eq!(from_args(args(&[])), None);
        assert_eq!(from_args(args(&["limits"])), None);
        assert_eq!(from_args(args(&["limits", "relay", "--other"])), None);
        assert_eq!(from_args(args(&["--minimized"])), None);
    }

    #[test]
    fn help_exits_without_reading_stdin() {
        // Would block on stdin if it fell through to the relay.
        assert_eq!(from_args(args(&["limits", "relay", "--help"])), Some(0));
        assert_eq!(from_args(args(&["limits", "relay", "-h"])), Some(0));
        assert!(RELAY_HELP.contains("Usage: yardmaster-app limits relay"));
        assert!(RELAY_HELP.contains("--print"));
    }

    #[test]
    fn status_quotes_the_path() {
        let s = status(Path::new("/Apps/It's Here/app"), None, None, 0);
        assert_eq!(
            s.script_line,
            r#"printf '%s' "$input" | '/Apps/It'\''s Here/app' limits relay || true"#
        );
        assert_eq!(s.command, r"'/Apps/It'\''s Here/app' limits relay --print");
        assert_eq!(s.last, "No reading yet");
        assert!(!s.connected);
    }
}
