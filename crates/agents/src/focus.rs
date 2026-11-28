//! Bring the terminal a live session runs in to the front: the exact tab when the
//! emulator can be asked for it, else the emulator's window.
//!
//! | Platform | Exact tab | Fallback |
//! |---|---|---|
//! | macOS | iTerm2 by session UUID, Terminal.app by the agent's tty (AppleScript via `osascript`; macOS asks once for Automation permission) | `open -a <app>` for a known emulator or editor, else the app bundle of the emulator process |
//! | Linux | — | `xdotool search --pid … windowactivate` on the emulator's (else the agent's) pid; needs `xdotool` |
//! | Windows | — | `WScript.Shell.AppActivate(pid)` through PowerShell |
//!
//! Inside tmux the pane is selected first (`tmux select-window` / `select-pane`),
//! then the emulator is brought to the front. Only a user's click runs this: it
//! spawns `osascript`, `ps`, `tmux`, `xdotool`, or `powershell`, never in a poll.

use std::process::Command;

use serde::Serialize;
use thiserror::Error;

use crate::live::LiveSession;
use crate::terminal::Terminal;
#[cfg(target_os = "macos")]
use crate::terminal::TerminalKind;

/// What was brought to the front.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Focused {
    /// `the iTerm2 tab`, `the Terminal tab`, `VS Code`, `the terminal window`.
    pub what: String,
    /// The exact tab or pane, not just the application.
    pub exact: bool,
}

/// Why the terminal could not be brought to the front.
#[derive(Debug, Error)]
pub enum FocusError {
    /// The session does not run in a terminal this crate can see.
    #[error("no terminal found for this session")]
    NoTerminal,
    /// This platform or emulator has no way to do it.
    #[error("{0}")]
    Unsupported(String),
    /// A helper program failed.
    #[error("{program} failed: {message}")]
    Command {
        /// `osascript`, `xdotool`, `powershell`, …
        program: String,
        /// Its error output, one line.
        message: String,
    },
}

/// Bring the session's terminal to the front.
///
/// # Errors
///
/// [`FocusError::NoTerminal`] when the session has no [`LiveSession::terminal`],
/// [`FocusError::Unsupported`] when the platform cannot do it, and
/// [`FocusError::Command`] when a helper program fails.
pub fn focus_session(session: &LiveSession) -> Result<Focused, FocusError> {
    let terminal = session.terminal.as_ref().ok_or(FocusError::NoTerminal)?;
    if let Some(pane) = &terminal.tmux_pane {
        // Best effort: a missing tmux client or server is not an error here.
        let _ = run("tmux", &["select-window", "-t", pane]);
        let _ = run("tmux", &["select-pane", "-t", pane]);
    }
    focus_platform(session, terminal)
}

#[cfg(target_os = "macos")]
fn focus_platform(session: &LiveSession, terminal: &Terminal) -> Result<Focused, FocusError> {
    match terminal.kind {
        TerminalKind::ITerm => {
            if let Some(uuid) = terminal.session.as_deref().filter(|s| is_plain(s)) {
                if run("osascript", &["-e", &iterm_script(uuid)])?.trim() == "found" {
                    return Ok(exact("the iTerm2 tab"));
                }
            }
        }
        TerminalKind::AppleTerminal => {
            if let Some(tty) = tty_of(session.pid) {
                if run("osascript", &["-e", &terminal_script(&tty)])?.trim() == "found" {
                    return Ok(exact("the Terminal tab"));
                }
            }
        }
        _ => {}
    }
    if let Some(app) = terminal.kind.mac_app() {
        run("open", &["-a", app])?;
        return Ok(window(terminal.kind.label()));
    }
    if let Some(bundle) = terminal.pid.and_then(app_bundle_of) {
        run("open", &[bundle.as_str()])?;
        return Ok(window(&terminal.label));
    }
    Err(FocusError::Unsupported(format!(
        "{} cannot be brought to the front from here",
        terminal.label
    )))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn focus_platform(session: &LiveSession, terminal: &Terminal) -> Result<Focused, FocusError> {
    let pid = terminal.pid.unwrap_or(session.pid).to_string();
    match run(
        "xdotool",
        &[
            "search",
            "--onlyvisible",
            "--pid",
            &pid,
            "windowactivate",
            "--sync",
        ],
    ) {
        Ok(_) => Ok(window(&terminal.label)),
        Err(FocusError::Command { message, .. }) if message.contains("not found") => Err(
            FocusError::Unsupported("install xdotool to bring the terminal to the front".into()),
        ),
        Err(e) => Err(e),
    }
}

#[cfg(windows)]
fn focus_platform(session: &LiveSession, terminal: &Terminal) -> Result<Focused, FocusError> {
    let pid = terminal.pid.unwrap_or(session.pid);
    let script = format!("(New-Object -ComObject WScript.Shell).AppActivate({pid})");
    let out = run(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", &script],
    )?;
    if out.trim().eq_ignore_ascii_case("true") {
        Ok(window(&terminal.label))
    } else {
        Err(FocusError::Unsupported(format!(
            "Windows did not let {} come to the front",
            terminal.label
        )))
    }
}

#[cfg(any(target_os = "macos", test))]
fn exact(what: &str) -> Focused {
    Focused {
        what: what.to_owned(),
        exact: true,
    }
}

fn window(label: &str) -> Focused {
    Focused {
        what: format!("the {label} window"),
        exact: false,
    }
}

/// Run a helper and return its stdout; a non-zero exit is a [`FocusError::Command`].
fn run(program: &str, args: &[&str]) -> Result<String, FocusError> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    yardmaster_core::no_console_window(&mut cmd);
    let output = cmd.output().map_err(|e| FocusError::Command {
        program: program.to_owned(),
        message: if e.kind() == std::io::ErrorKind::NotFound {
            "not found".to_owned()
        } else {
            e.to_string()
        },
    })?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&output.stderr);
        Err(FocusError::Command {
            program: program.to_owned(),
            message: err.lines().next().unwrap_or("exit status").to_owned(),
        })
    }
}

/// Letters, digits, `-`, `_`, `.`, `:`, `/`: safe inside an AppleScript string.
#[cfg(any(target_os = "macos", test))]
fn is_plain(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':' | b'/'))
}

/// `/dev/ttys003` for a process, from `ps`; `None` for a process without a terminal.
#[cfg(target_os = "macos")]
fn tty_of(pid: u32) -> Option<String> {
    let out = run("ps", &["-o", "tty=", "-p", &pid.to_string()]).ok()?;
    let tty = out.trim();
    if tty.is_empty() || tty == "??" || tty == "?" || !is_plain(tty) {
        return None;
    }
    Some(format!("/dev/{tty}"))
}

/// The `.app` bundle a process runs from (`/Applications/Foo.app/Contents/MacOS/foo`
/// → `/Applications/Foo.app`).
#[cfg(target_os = "macos")]
fn app_bundle_of(pid: u32) -> Option<String> {
    let out = run("ps", &["-o", "comm=", "-p", &pid.to_string()]).ok()?;
    bundle_in_path(out.trim())
}

#[cfg(any(target_os = "macos", test))]
fn bundle_in_path(exe: &str) -> Option<String> {
    let end = exe.find(".app/")?;
    Some(exe[..end + 4].to_owned())
}

#[cfg(any(target_os = "macos", test))]
fn iterm_script(uuid: &str) -> String {
    format!(
        r#"tell application "iTerm2"
  repeat with w in windows
    repeat with t in tabs of w
      repeat with s in sessions of t
        if (id of s) ends with "{uuid}" then
          select s
          select t
          select w
          activate
          return "found"
        end if
      end repeat
    end repeat
  end repeat
end tell
return "missing""#
    )
}

#[cfg(any(target_os = "macos", test))]
fn terminal_script(tty: &str) -> String {
    format!(
        r#"tell application "Terminal"
  repeat with w in windows
    repeat with t in tabs of w
      if tty of t is "{tty}" then
        set selected tab of w to t
        set index of w to 1
        activate
        return "found"
      end if
    end repeat
  end repeat
end tell
return "missing""#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_and_helpers() {
        assert!(iterm_script("ABC-123").contains("ends with \"ABC-123\""));
        assert!(terminal_script("/dev/ttys003").contains("tty of t is \"/dev/ttys003\""));
        assert!(is_plain("w0t1p0:ABC-123"));
        assert!(!is_plain("a\"b"));
        assert!(!is_plain(""));
        assert_eq!(
            bundle_in_path("/Applications/iTerm.app/Contents/MacOS/iTerm2"),
            Some("/Applications/iTerm.app".into())
        );
        assert_eq!(bundle_in_path("/usr/bin/zsh"), None);
        assert_eq!(window("iTerm2").what, "the iTerm2 window");
        assert!(exact("the Terminal tab").exact);
    }
}
