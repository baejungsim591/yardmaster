//! The CLI source: open Claude Code in a pseudo-terminal, type `/usage`, and read the
//! panel it draws. The approach follows CodexBar (steipete/CodexBar, MIT,
//! `ClaudeCLISession.swift`, `ClaudeStatusProbe.swift`; ideas only, no code copied):
//!
//! - `claude --allowed-tools "" --strict-mcp-config --settings
//!   '{"remoteControlAtStartup":false,"disableAllHooks":true}'`: no tools, no MCP
//!   servers, no hooks; no message is sent, so no tokens are used.
//! - It runs in Yardmaster's own probe folder (`<data_dir>/claude-probe`); a folder
//!   trust question is answered there and nowhere else.
//! - The terminal's cursor query (`ESC[6n`) is answered; `/usage` is typed once the
//!   prompt is up, Enter again while the command palette is open.
//! - It stops at "Failed to load usage data" or once "Current session" and a
//!   percentage are drawn; the panel is then parsed from the screen text.
//!
//! The pseudo-terminal comes from the system's `script` (macOS, Linux); there is no
//! such tool on Windows, where this source reports that and the others still work.
//! The child is Yardmaster's own and is ended by handle (`Child::kill`), never by pid.

use std::path::Path;
use std::time::Duration;
#[cfg(any(unix, test))]
use std::time::Instant;

use chrono::{Datelike, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};

use crate::model::{RateLimits, RateWindow};

const FIVE_HOURS: u64 = 300;
const WEEK: u64 = 7 * 24 * 60;

/// Why the probe gave no reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ProbeError {
    /// Claude Code is not signed in, or not on a plan with limits.
    NotSignedIn(String),
    /// Anything else, as a sentence for the user.
    Other(String),
    /// This `claude` is signed in for API billing: `/usage` shows cost, not limits.
    ApiBilling,
}

impl ProbeError {
    /// The sentence for the user.
    pub(crate) fn message(&self) -> String {
        match self {
            Self::NotSignedIn(m) | Self::Other(m) => m.clone(),
            Self::ApiBilling => {
                "Claude Code is signed in for API billing here, which has no plan limits."
                    .to_owned()
            }
        }
    }
}

/// True when the screen is the API-billing `/usage` panel (session cost, no limits).
fn api_billing(norm: &str) -> bool {
    norm.contains("apiusagebilling")
        && norm.contains("totalcost")
        && !norm.contains("currentsession")
}

/// The windows on a `/usage` screen, or why there are none.
pub(crate) fn parse_screen(screen: &str, now_ms: u64) -> Result<RateLimits, ProbeError> {
    let lines: Vec<&str> = screen.lines().map(str::trim).collect();
    let norm: Vec<String> = lines.iter().map(|l| normalize(l)).collect();
    let all = norm.join("");
    if all.contains("notloggedin")
        || all.contains("pleaserunlogin")
        || all.contains("invalidapikey")
    {
        return Err(ProbeError::NotSignedIn(
            "Claude Code is not signed in. Run `claude` in a terminal and sign in.".to_owned(),
        ));
    }
    if api_billing(&all) {
        return Err(ProbeError::ApiBilling);
    }
    if all.contains("failedtoloadusagedata") {
        return Err(ProbeError::Other(
            "Claude Code could not load its usage data.".to_owned(),
        ));
    }
    if all.contains("onlyavailableforsubscription")
        || all.contains("currentlyusingyoursubscription") && !all.contains("currentsession")
    {
        return Err(ProbeError::NotSignedIn(
            "Claude Code's account reports no plan limits (an API key or a Free plan).".to_owned(),
        ));
    }
    // The panel is redrawn as it loads: read from the last "Current session" on.
    let start = norm.iter().rposition(|l| l.contains("currentsession"));
    // "Current week (Fable only)" is CodexBar's name for Fable's own weekly limit; the
    // screen's wording for it is not confirmed, so both forms are accepted.
    let labels: [(&[&str], u64, Option<&str>); 5] = [
        (&["currentsession"], FIVE_HOURS, None),
        (&["currentweekallmodels"], WEEK, None),
        (
            &["currentweekfableonly", "currentweekfable"],
            WEEK,
            Some("Fable"),
        ),
        (
            &["currentweeksonnetonly", "currentweeksonnet"],
            WEEK,
            Some("Sonnet"),
        ),
        (&["currentweekopus"], WEEK, Some("Opus")),
    ];
    let from = start.unwrap_or(0);
    let mut windows = Vec::new();
    for (names, minutes, scope) in labels {
        let Some(at) = (from..lines.len())
            .rev()
            .find(|&i| names.iter().any(|n| norm[i].contains(n)))
        else {
            continue;
        };
        let mut used = None;
        let mut reset = None;
        for i in at..lines.len().min(at + 12) {
            if i > at && is_label(&norm[i]) {
                break;
            }
            if used.is_none() {
                used = percent_used(lines[i]);
            }
            if reset.is_none() {
                reset = reset_text(lines[i]).and_then(|t| reset_ms(&t, now_ms));
            }
        }
        if let Some(used) = used {
            windows.push(RateWindow {
                used_percent: used,
                window_minutes: Some(minutes),
                resets_at_ms: reset,
                scope: scope.map(str::to_owned),
            });
        }
    }
    if windows.is_empty() {
        return Err(ProbeError::Other(
            "Claude Code's /usage screen showed no limits Yardmaster could read.".to_owned(),
        ));
    }
    Ok(RateLimits {
        at_ms: now_ms,
        plan: None,
        windows,
        source: None,
        resets: None,
    })
}

#[cfg(any(unix, test))]
/// True once the panel is drawn far enough to parse.
pub(crate) fn screen_complete(screen: &str) -> bool {
    let norm = normalize(screen);
    if norm.contains("failedtoloadusagedata") || api_billing(&norm) {
        return true;
    }
    let Some(at) = norm.rfind("currentsession") else {
        return false;
    };
    !norm[at..].contains("loadingusage") && tail(screen, 4096).contains('%')
}

fn is_label(norm: &str) -> bool {
    norm.starts_with("currentsession") || norm.starts_with("currentweek")
}

/// Lowercase letters and digits only, so a redrawn or wrapped label still matches.
fn normalize(text: &str) -> String {
    text.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// The used percentage on a meter line (`███▌   9% used`, `91% left`). A line from the
/// status bar (`Opus | 0%`) is not a meter.
fn percent_used(line: &str) -> Option<f64> {
    let lower = line.to_ascii_lowercase();
    if lower.contains('|')
        && ["opus", "sonnet", "haiku", "default"]
            .iter()
            .any(|m| lower.contains(m))
    {
        return None;
    }
    let pct = lower.find('%')?;
    let head = lower[..pct].trim_end();
    let digits: String = head
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let value: f64 = digits.parse().ok().filter(|v: &f64| v.is_finite())?;
    let value = value.clamp(0.0, 100.0);
    if ["left", "remaining", "available"]
        .iter()
        .any(|k| lower.contains(k))
    {
        Some(100.0 - value)
    } else {
        Some(value)
    }
}

/// `Resets 3pm (Europe/Istanbul)` from a line, from the word "Resets" on.
fn reset_text(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let at = lower.find("reset")?;
    Some(line[at..].trim().to_owned())
}

#[cfg(any(unix, test))]
/// The last `max` bytes of `text`, cut at a character boundary.
fn tail(text: &str, max: usize) -> &str {
    let mut start = text.len().saturating_sub(max);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}

/// When a reset text means, in Unix milliseconds: `Resets 3pm`, `Resets 3:30pm`,
/// `Resets 15:00`, `Resets Nov 14, 10am`, `Resets Nov 14 at 10am`,
/// `Resets Jan 2, 2027, 9am`, each with an optional `(Time/Zone)` that is taken to be
/// this machine's (Claude Code writes the local zone). The next such time from `now_ms`.
pub(crate) fn reset_ms(text: &str, now_ms: u64) -> Option<u64> {
    let mut s = text.to_ascii_lowercase();
    if let Some(open) = s.find('(') {
        s.truncate(open);
    }
    let s = s
        .trim_start_matches("resets")
        .trim_start_matches("reset")
        .replace(',', " ")
        .replace(" at ", " ");
    let words: Vec<&str> = s.split_whitespace().collect();
    let now = Local
        .timestamp_millis_opt(i64::try_from(now_ms).ok()?)
        .single()?;
    let (date, rest) = match words.first().and_then(|w| month(w)) {
        Some(m) => {
            let day: u32 = words.get(1)?.parse().ok()?;
            match words
                .get(2)
                .and_then(|w| w.parse::<i32>().ok())
                .filter(|y| *y > 1999)
            {
                Some(year) => (Some((Some(year), m, day)), &words[3..]),
                None => (Some((None, m, day)), &words[2..]),
            }
        }
        None => (None, &words[..]),
    };
    let time = parse_time(&rest.join(""))?;
    let at = |d: NaiveDate| -> Option<u64> {
        let local = Local
            .from_local_datetime(&NaiveDateTime::new(d, time))
            .earliest()?;
        u64::try_from(local.timestamp_millis()).ok()
    };
    let today = now.date_naive();
    match date {
        None => {
            let first = at(today)?;
            if first >= now_ms {
                Some(first)
            } else {
                at(today.succ_opt()?)
            }
        }
        Some((Some(year), m, d)) => at(NaiveDate::from_ymd_opt(year, m, d)?),
        Some((None, m, d)) => {
            let this = NaiveDate::from_ymd_opt(today.year(), m, d).and_then(at);
            match this {
                Some(t) if t + 86_400_000 >= now_ms => Some(t),
                _ => at(NaiveDate::from_ymd_opt(today.year() + 1, m, d)?),
            }
        }
    }
}

fn month(word: &str) -> Option<u32> {
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let w = word.get(..3)?;
    MONTHS
        .iter()
        .position(|m| *m == w)
        .and_then(|i| u32::try_from(i + 1).ok())
}

/// `3pm`, `3:30pm`, `12am`, `15:00`, `9.30am` (spaces already removed).
fn parse_time(text: &str) -> Option<NaiveTime> {
    let (body, meridiem) = if let Some(b) = text.strip_suffix("am") {
        (b, Some(false))
    } else if let Some(b) = text.strip_suffix("pm") {
        (b, Some(true))
    } else {
        (text, None)
    };
    let mut parts = body.splitn(2, [':', '.']);
    let hour: u32 = parts.next()?.parse().ok()?;
    let minute: u32 = match parts.next() {
        Some(m) => m.parse().ok()?,
        None if meridiem.is_some() => 0,
        None => return None,
    };
    let hour = match meridiem {
        Some(pm) if (1..=12).contains(&hour) => hour % 12 + if pm { 12 } else { 0 },
        Some(_) => return None,
        None => hour,
    };
    NaiveTime::from_hms_opt(hour, minute, 0)
}

#[cfg(any(unix, test))]
/// Terminal output as plain lines: escape sequences dropped, cursor moves turned into
/// line breaks (or spaces, for a move right), so the labels and numbers the panel
/// draws end up on lines of their own.
pub(crate) fn screen_text(raw: &[u8]) -> String {
    let text = String::from_utf8_lossy(raw);
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                Some('[') => {
                    let mut params = String::new();
                    let mut last = None;
                    for p in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&p) {
                            last = Some(p);
                            break;
                        }
                        params.push(p);
                    }
                    match last {
                        Some('H' | 'f' | 'A' | 'B' | 'E' | 'F' | 'J' | 'd') => out.push('\n'),
                        Some('C') => {
                            let n: usize = params.parse().unwrap_or(1);
                            out.extend(std::iter::repeat_n(' ', n.min(200)));
                        }
                        _ => {}
                    }
                }
                Some(']') => {
                    // OSC: up to BEL or ESC \.
                    while let Some(p) = chars.next() {
                        if p == '\u{7}' {
                            break;
                        }
                        if p == '\u{1b}' {
                            chars.next();
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\r' | '\n' => out.push('\n'),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(any(unix, test))]
/// Count of cursor-position queries (`ESC[6n`) in the output so far.
fn cursor_queries(raw: &[u8]) -> usize {
    raw.windows(4).filter(|w| w == b"\x1b[6n").count()
}

#[cfg(any(unix, test))]
/// What the driver wants next.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    /// Nothing yet.
    Wait,
    /// Type these keys, then pause this long.
    Type(&'static [u8], Duration),
    /// Stop: the screen is ready, or why not.
    Done(Result<(), ProbeError>),
}

#[cfg(any(unix, test))]
/// The keystrokes of one `/usage` capture, decided from the screen so far.
struct Driver {
    started: Instant,
    timeout: Duration,
    trusted: u8,
    typed: bool,
    sent_at: Option<Instant>,
    enters: u8,
    last_enter: Option<Instant>,
    done_at: Option<Instant>,
}

#[cfg(any(unix, test))]
impl Driver {
    fn new(started: Instant, timeout: Duration) -> Self {
        Self {
            started,
            timeout,
            trusted: 0,
            typed: false,
            sent_at: None,
            enters: 0,
            last_enter: None,
            done_at: None,
        }
    }

    fn next(&mut self, screen: &str, exited: bool, now: Instant) -> Next {
        let complete = screen_complete(screen);
        if exited || now.duration_since(self.started) >= self.timeout {
            return Next::Done(if complete {
                Ok(())
            } else if exited {
                Err(ProbeError::Other(
                    "Claude Code closed before showing its usage.".to_owned(),
                ))
            } else {
                Err(ProbeError::Other(
                    "Claude Code did not show its usage in time.".to_owned(),
                ))
            });
        }
        if let Some(at) = self.done_at {
            // Let the panel finish drawing.
            return if now.duration_since(at) >= Duration::from_millis(1500) {
                Next::Done(Ok(()))
            } else {
                Next::Wait
            };
        }
        if self.sent_at.is_some() && complete {
            self.done_at = Some(now);
            return Next::Wait;
        }
        let recent = normalize(tail(screen, 4000));
        // Folder trust, only ever asked in our own probe folder: the first choice is yes.
        if self.sent_at.is_none()
            && self.trusted < 2
            && (recent.contains("trustthefilesinthisfolder") || recent.contains("trustthisfolder"))
        {
            self.trusted += 1;
            return Next::Type(b"\r", Duration::from_millis(1200));
        }
        match self.sent_at {
            None if !self.typed
                && now.duration_since(self.started) >= Duration::from_millis(2500) =>
            {
                self.typed = true;
                Next::Type(b"/usage", Duration::from_millis(300))
            }
            None if self.typed => {
                self.sent_at = Some(now);
                self.last_enter = Some(now);
                Next::Type(b"\r", Duration::ZERO)
            }
            Some(_)
                if self.enters < 5
                    && self
                        .last_enter
                        .is_some_and(|t| now.duration_since(t) >= Duration::from_millis(800)) =>
            {
                self.last_enter = Some(now);
                if recent.contains("currentsession") {
                    Next::Wait
                } else {
                    // The command palette can take the first Enter.
                    self.enters += 1;
                    Next::Type(b"\r", Duration::ZERO)
                }
            }
            _ => Next::Wait,
        }
    }
}

/// Run `claude` in a pseudo-terminal in `probe_dir` and return the `/usage` screen.
/// `config_dir` sets `CLAUDE_CONFIG_DIR` for it (another sign-in on the same Mac).
#[cfg(unix)]
pub(crate) fn capture_usage(
    claude: &Path,
    probe_dir: &Path,
    config_dir: Option<&Path>,
    timeout: Duration,
) -> Result<String, ProbeError> {
    use std::io::Write;
    use std::sync::PoisonError;

    let (mut child, mut stdin, captured) = spawn_in_terminal(claude, probe_dir, config_dir)?;
    let mut send = |bytes: &[u8]| {
        let _ = stdin.write_all(bytes);
        let _ = stdin.flush();
    };
    let mut driver = Driver::new(Instant::now(), timeout);
    let mut answered = 0usize;
    let result = loop {
        std::thread::sleep(Duration::from_millis(100));
        let raw = captured
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let queries = cursor_queries(&raw);
        for _ in answered..queries {
            send(b"\x1b[1;1R");
        }
        answered = answered.max(queries);
        let screen = screen_text(&raw);
        let exited = matches!(child.try_wait(), Ok(Some(_)));
        match driver.next(&screen, exited, Instant::now()) {
            Next::Wait => {}
            Next::Type(keys, pause) => {
                send(keys);
                std::thread::sleep(pause);
            }
            Next::Done(outcome) => break outcome.map(|()| screen),
        }
    };
    send(b"\x1b");
    std::thread::sleep(Duration::from_millis(200));
    send(b"/exit\r");
    std::thread::sleep(Duration::from_millis(400));
    // Our own child (the `script` process), ended by handle; closing its terminal ends
    // Claude Code under it.
    let _ = child.kill();
    let _ = child.wait();
    result
}

/// The shared output buffer a reader thread fills.
#[cfg(unix)]
type Captured = std::sync::Arc<std::sync::Mutex<Vec<u8>>>;

/// `claude` under `script`, in a 160-column terminal, with its output collected.
#[cfg(unix)]
fn spawn_in_terminal(
    claude: &Path,
    probe_dir: &Path,
    config_dir: Option<&Path>,
) -> Result<(std::process::Child, std::process::ChildStdin, Captured), ProbeError> {
    use std::io::Read;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::sync::{Arc, Mutex, PoisonError};

    const SCRIPT: &str = "stty cols 160 rows 50 2>/dev/null; exec \"$YARDMASTER_CLAUDE\" \
--allowed-tools '' --strict-mcp-config \
--settings '{\"remoteControlAtStartup\":false,\"disableAllHooks\":true}'";
    const MAX_CAPTURE: usize = 2 * 1024 * 1024;

    std::fs::create_dir_all(probe_dir)
        .map_err(|e| ProbeError::Other(format!("could not create the probe folder ({e})")))?;
    let mut cmd = if cfg!(target_os = "macos") {
        let mut c = Command::new("/usr/bin/script");
        c.args(["-q", "/dev/null", "/bin/sh", "-c", SCRIPT]);
        c
    } else {
        let mut c = Command::new("script");
        c.args(["-q", "-e", "-c", SCRIPT, "/dev/null"]);
        c.env("SHELL", "/bin/sh");
        c
    };
    cmd.current_dir(probe_dir)
        .env("YARDMASTER_CLAUDE", claude)
        .env("PATH", crate::write::cli::child_path(claude))
        .env("TERM", "xterm-256color")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0);
    if let Some(dir) = config_dir {
        cmd.env("CLAUDE_CONFIG_DIR", dir);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| ProbeError::Other(spawn_error_message(e.kind(), &e.to_string())))?;
    let Some(stdin) = child.stdin.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(ProbeError::Other("no terminal input".to_owned()));
    };
    let captured: Captured = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&captured);
    let stdout = child.stdout.take();
    std::thread::spawn(move || {
        let Some(mut pipe) = stdout else { return };
        let mut buf = [0u8; 8192];
        while let Ok(n) = pipe.read(&mut buf) {
            if n == 0 {
                break;
            }
            let mut all = sink.lock().unwrap_or_else(PoisonError::into_inner);
            all.extend_from_slice(&buf[..n]);
            if all.len() > MAX_CAPTURE {
                let cut = all.len() - MAX_CAPTURE;
                all.drain(..cut);
            }
        }
    });
    Ok((child, stdin, captured))
}

/// The message for a failed start of `script`. A missing command (Linux minimal installs)
/// names the package that ships it.
#[cfg(unix)]
fn spawn_error_message(kind: std::io::ErrorKind, detail: &str) -> String {
    if kind == std::io::ErrorKind::NotFound {
        "could not open a terminal for Claude Code: the `script` command is missing (install util-linux or bsdutils)."
            .to_owned()
    } else {
        format!("could not open a terminal for Claude Code ({detail})")
    }
}

/// No pseudo-terminal tool on this platform.
#[cfg(not(unix))]
pub(crate) fn capture_usage(
    _claude: &Path,
    _probe_dir: &Path,
    _config_dir: Option<&Path>,
    _timeout: Duration,
) -> Result<String, ProbeError> {
    Err(ProbeError::Other(
        "The CLI source needs macOS or Linux; pick OAuth or Web.".to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_missing_script_command_is_named() {
        let m = spawn_error_message(std::io::ErrorKind::NotFound, "No such file or directory");
        assert!(m.contains("`script`") && m.contains("util-linux"), "{m}");
        let m = spawn_error_message(std::io::ErrorKind::PermissionDenied, "denied");
        assert!(m.contains("denied"), "{m}");
    }

    /// A hand-written `/usage` capture in the shape Claude Code draws it.
    const PANEL: &[u8] = b"\x1b[?25l\x1b[2J\x1b[H> /usage\x1b[2;1H\x1b[2K Opus 4.1 | 0%\r\n\
\x1b[3;1H Settings:  Status   Config   \x1b[7mUsage\x1b[0m\r\n\
\x1b[5;1H Current session\r\n\
\x1b[6;1H \x1b[38;5;75m\xe2\x96\x88\xe2\x96\x88\xe2\x96\x88\x1b[39m\x1b[40C9% used\r\n\
\x1b[7;1H Resets 3pm (Europe/Istanbul)\r\n\
\x1b[9;1H Current week (all models)\r\n\
\x1b[10;1H \xe2\x96\x88\xe2\x96\x88\x1b[30C41% used\r\n\
\x1b[11;1H Resets Nov 14, 10am (Europe/Istanbul)\r\n\
\x1b[13;1H Current week (Sonnet only)\r\n\
\x1b[14;1H 3% used\r\n\
\x1b]0;claude\x07\x1b[16;1H Esc to cancel";

    fn local_ms(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> u64 {
        let date = NaiveDate::from_ymd_opt(year, month, day).unwrap();
        let time = Local
            .from_local_datetime(&date.and_hms_opt(hour, minute, 0).unwrap())
            .earliest()
            .unwrap();
        u64::try_from(time.timestamp_millis()).unwrap()
    }

    #[test]
    fn the_usage_panel_is_parsed_from_terminal_output() {
        let now = local_ms(2026, 11, 9, 13, 0);
        let screen = screen_text(PANEL);
        assert!(screen_complete(&screen));
        let r = parse_screen(&screen, now).unwrap();
        assert_eq!(r.windows.len(), 3);
        let five = &r.windows[0];
        assert_eq!(five.window_minutes, Some(300));
        assert!((five.used_percent - 9.0).abs() < 1e-9);
        assert_eq!(five.resets_at_ms, Some(local_ms(2026, 11, 9, 15, 0)));
        let week = &r.windows[1];
        assert!((week.used_percent - 41.0).abs() < 1e-9);
        assert_eq!(week.resets_at_ms, Some(local_ms(2026, 11, 14, 10, 0)));
        assert_eq!(week.scope, None);
        assert_eq!(r.windows[2].scope.as_deref(), Some("Sonnet"));
        assert_eq!(r.windows[2].resets_at_ms, None);
    }

    #[test]
    fn left_percentages_and_status_lines_are_handled() {
        assert_eq!(percent_used("████ 91% left"), Some(9.0));
        assert_eq!(percent_used("12.5 % used"), Some(12.5));
        assert_eq!(percent_used("Opus 4.1 | 0%"), None);
        assert_eq!(percent_used("no number"), None);
    }

    #[test]
    fn errors_and_loading_are_recognised() {
        assert!(matches!(
            parse_screen("Failed to load usage data", 0),
            Err(ProbeError::Other(m)) if m.contains("could not load")
        ));
        assert!(matches!(
            parse_screen("Not logged in · Please run /login", 0),
            Err(ProbeError::NotSignedIn(_))
        ));
        assert!(!screen_complete("Current session\nLoading usage…"));
        assert!(!screen_complete("Welcome to Claude Code"));
        assert!(parse_screen("Welcome", 0).is_err());
    }

    #[test]
    fn reset_texts_become_the_next_such_time() {
        let now = local_ms(2026, 11, 9, 16, 0);
        assert_eq!(
            reset_ms("Resets 3pm", now),
            Some(local_ms(2026, 11, 10, 15, 0))
        );
        assert_eq!(
            reset_ms("Resets 5:30pm (Europe/Istanbul)", now),
            Some(local_ms(2026, 11, 9, 17, 30))
        );
        assert_eq!(
            reset_ms("Resets 17:45", now),
            Some(local_ms(2026, 11, 9, 17, 45))
        );
        assert_eq!(
            reset_ms("Resets 12am", now),
            Some(local_ms(2026, 11, 10, 0, 0))
        );
        assert_eq!(
            reset_ms("Resets Nov 14 at 10am", now),
            Some(local_ms(2026, 11, 14, 10, 0))
        );
        assert_eq!(
            reset_ms("Resets Jan 2, 9am", now),
            Some(local_ms(2027, 1, 2, 9, 0))
        );
        assert_eq!(
            reset_ms("Resets Jan 2, 2027, 9:15am", now),
            Some(local_ms(2027, 1, 2, 9, 15))
        );
        assert_eq!(reset_ms("Resets soon", now), None);
        assert_eq!(reset_ms("Resets 13pm", now), None);
    }

    #[test]
    fn an_api_billing_panel_is_complete_and_says_so() {
        let screen = "Opus 5.5 with high effort · API Usage Billing\n> /usage\n Settings  Status  Usage\nSession\nTotal cost:   $0.0000\nEsc to cancel";
        assert!(screen_complete(screen));
        assert_eq!(parse_screen(screen, 0), Err(ProbeError::ApiBilling));
        assert!(ProbeError::ApiBilling.message().contains("API billing"));
    }

    #[test]
    fn signed_out_text_beats_api_billing_header() {
        let screen =
            "API Usage Billing\n> /usage\nTotal cost:   $0.0000\nNot logged in · Please run /login";
        assert!(matches!(
            parse_screen(screen, 0),
            Err(ProbeError::NotSignedIn(_))
        ));
    }

    #[test]
    fn the_driver_types_usage_then_waits_for_the_panel() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let mut d = Driver::new(t0, Duration::from_secs(25));
        assert_eq!(d.next("Welcome", false, ms(100)), Next::Wait);
        assert_eq!(
            d.next("Do you trust the files in this folder?", false, ms(200)),
            Next::Type(b"\r", Duration::from_millis(1200))
        );
        assert_eq!(
            d.next("> ", false, ms(2600)),
            Next::Type(b"/usage", Duration::from_millis(300))
        );
        assert_eq!(
            d.next("> /usage", false, ms(2900)),
            Next::Type(b"\r", Duration::ZERO)
        );
        // The palette took the Enter: press it again.
        assert_eq!(
            d.next("/usage  Show plan usage", false, ms(3800)),
            Next::Type(b"\r", Duration::ZERO)
        );
        let panel = "Current session\n 9% used\n";
        assert_eq!(d.next(panel, false, ms(4000)), Next::Wait);
        assert_eq!(d.next(panel, false, ms(5000)), Next::Wait);
        assert_eq!(d.next(panel, false, ms(5600)), Next::Done(Ok(())));
        let mut d = Driver::new(t0, Duration::from_secs(25));
        assert!(matches!(d.next("x", true, ms(100)), Next::Done(Err(_))));
        let mut d = Driver::new(t0, Duration::from_secs(1));
        assert!(
            matches!(d.next("x", false, ms(1000)), Next::Done(Err(ProbeError::Other(m))) if m.contains("in time"))
        );
    }

    #[test]
    fn cursor_queries_are_counted() {
        assert_eq!(cursor_queries(b"a\x1b[6nb\x1b[6n"), 2);
        assert_eq!(cursor_queries(b"\x1b[6"), 0);
    }
}
