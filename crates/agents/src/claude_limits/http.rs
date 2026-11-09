//! One HTTPS GET through the system's `curl`, with every header (the token or cookie
//! among them) handed over on stdin as a curl config, never on the command line, so no
//! other process can read it from the process list. `-q` comes first so the user's
//! `~/.curlrc` is not read; only `https` is allowed and redirects are not followed.
//!
//! `curl` ships with macOS, Windows 10 and later, and nearly every Linux; without it the
//! network sources report that and the CLI source still works.

use std::fmt::Write as _;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The most a response body may weigh.
const MAX_BODY: u64 = 1024 * 1024;
/// Marks the status line curl appends after the body.
const STATUS_MARK: &str = "\n@@yardmaster-status@@ ";

/// One GET request.
pub(crate) struct Request<'a> {
    pub url: &'a str,
    /// Name and value; values are checked by [`header_ok`] before they reach curl.
    pub headers: Vec<(&'static str, String)>,
    pub timeout: Duration,
}

/// What came back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Response {
    pub status: u16,
    /// `Retry-After` in seconds, when sent as a number.
    pub retry_after_secs: Option<u64>,
    /// `cf-mitigated`, Cloudflare's challenge marker.
    pub cf_mitigated: bool,
    pub body: Vec<u8>,
}

/// Something that can send a GET. Tests use canned responses.
pub(crate) trait Http {
    /// The response, or why there is none (no curl, timeout, network error).
    fn get(&self, request: &Request<'_>) -> Result<Response, String>;
}

/// The system's `curl`.
pub(crate) struct Curl;

impl Http for Curl {
    fn get(&self, request: &Request<'_>) -> Result<Response, String> {
        let program = curl_path().ok_or_else(|| "curl is not installed".to_owned())?;
        let config = config_text(request)?;
        run(&program, &config, request.timeout)
    }
}

/// A header value curl's config syntax can carry without escaping: printable ASCII
/// without quotes or backslashes. Tokens and cookies are checked before this too.
pub(crate) fn header_ok(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| (0x20..0x7f).contains(&b) && b != b'"' && b != b'\\')
}

fn config_text(request: &Request<'_>) -> Result<String, String> {
    if !request.url.starts_with("https://") || !header_ok(request.url) {
        return Err("refused an unexpected address".to_owned());
    }
    let mut text = String::new();
    let _ = writeln!(text, "url = \"{}\"", request.url);
    text.push_str("silent\nshow-error\n");
    text.push_str("proto = \"=https\"\n");
    let _ = writeln!(text, "max-time = {}", request.timeout.as_secs().max(1));
    let _ = writeln!(text, "max-filesize = {MAX_BODY}");
    for (name, value) in &request.headers {
        if !header_ok(value) {
            return Err(format!("refused an unexpected {name} value"));
        }
        let _ = writeln!(text, "header = \"{name}: {value}\"");
    }
    // The status, Retry-After, and Cloudflare's marker after the body. `%header{}`
    // needs curl 7.84; an older curl leaves it empty or literal, which parses as none.
    let _ = writeln!(
        text,
        "write-out = \"{}%{{http_code}} %header{{retry-after}} %header{{cf-mitigated}}\"",
        STATUS_MARK.replace('\n', "\\n")
    );
    Ok(text)
}

fn run(program: &Path, config: &str, timeout: Duration) -> Result<Response, String> {
    let mut child = Command::new(program)
        .args(["-q", "--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not start curl ({e})"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(config.as_bytes())
            .map_err(|e| format!("could not talk to curl ({e})"))?;
    }
    let out = read_pipe(child.stdout.take(), MAX_BODY + 4096);
    let err = read_pipe(child.stderr.take(), 4096);
    // curl stops itself at max-time; this only catches a curl that hangs past it.
    let deadline = Instant::now() + timeout + Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                // Our own child, ended by handle (CLAUDE.md: the one exception to kill).
                let _ = child.kill();
                let _ = child.wait();
                return Err("the request timed out".to_owned());
            }
        }
    }
    let stdout = out.join().unwrap_or_default();
    let stderr = err.join().unwrap_or_default();
    parse_output(&stdout).ok_or_else(|| {
        let message = String::from_utf8_lossy(&stderr);
        let line = message.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
        if line.is_empty() {
            "no answer".to_owned()
        } else {
            // curl's own message (`Could not resolve host: …`); it never echoes headers.
            line.trim()
                .trim_start_matches("curl: ")
                .chars()
                .take(160)
                .collect()
        }
    })
}

fn read_pipe<R: Read + Send + 'static>(
    pipe: Option<R>,
    limit: u64,
) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = pipe {
            let _ = pipe.take(limit).read_to_end(&mut buf);
        }
        buf
    })
}

/// Body and status from curl's output; `None` when the status is missing or `000`
/// (no response at all).
fn parse_output(stdout: &[u8]) -> Option<Response> {
    let mark = STATUS_MARK.as_bytes();
    let at = stdout.windows(mark.len()).rposition(|w| w == mark)?;
    let tail = String::from_utf8_lossy(&stdout[at + mark.len()..]).into_owned();
    let mut words = tail.split_whitespace();
    let status: u16 = words.next()?.parse().ok()?;
    if status == 0 {
        return None;
    }
    let rest: Vec<&str> = words.collect();
    let retry_after_secs = rest.iter().find_map(|w| w.parse::<u64>().ok());
    let cf_mitigated = rest.iter().any(|w| w.eq_ignore_ascii_case("challenge"));
    Some(Response {
        status,
        retry_after_secs,
        cf_mitigated,
        body: stdout[..at].to_vec(),
    })
}

/// The system curl: its fixed install path first (a `PATH` entry could shadow it),
/// then `PATH`.
fn curl_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let system = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join("System32")
            .join("curl.exe");
        if system.is_file() {
            return Some(system);
        }
    }
    #[cfg(unix)]
    {
        let system = PathBuf::from("/usr/bin/curl");
        if system.is_file() {
            return Some(system);
        }
    }
    let home = crate::paths::home().unwrap_or_default();
    crate::write::cli::find("curl", &home)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_with_quotes_or_newlines_are_refused() {
        assert!(header_ok("Bearer abc.DEF-123_~+/="));
        assert!(!header_ok("a\"b"));
        assert!(!header_ok("a\nheader = \"x\""));
        assert!(!header_ok("a\\b"));
        assert!(!header_ok(""));
        let request = Request {
            url: "https://example.com/x",
            headers: vec![(
                "Authorization",
                "Bearer a\"\nurl = \"http://evil".to_owned(),
            )],
            timeout: Duration::from_secs(5),
        };
        assert!(config_text(&request).is_err());
        let plain = Request {
            url: "http://example.com/x",
            headers: Vec::new(),
            timeout: Duration::from_secs(5),
        };
        assert!(config_text(&plain).is_err());
    }

    #[test]
    fn config_puts_headers_in_the_text_not_on_argv() {
        let request = Request {
            url: "https://api.example.com/usage",
            headers: vec![("Authorization", "Bearer t0k3n".to_owned())],
            timeout: Duration::from_secs(30),
        };
        let text = config_text(&request).unwrap();
        assert!(text.contains("url = \"https://api.example.com/usage\"\n"));
        assert!(text.contains("header = \"Authorization: Bearer t0k3n\"\n"));
        assert!(text.contains("proto = \"=https\"\n"));
        assert!(text.contains("max-time = 30\n"));
        assert!(text.contains("write-out = \"\\n@@yardmaster-status@@ %{http_code}"));
    }

    #[test]
    fn output_splits_into_body_and_status() {
        let out = b"{\"a\":1}\n@@yardmaster-status@@ 429 120 ";
        let r = parse_output(out).unwrap();
        assert_eq!(r.status, 429);
        assert_eq!(r.retry_after_secs, Some(120));
        assert!(!r.cf_mitigated);
        assert_eq!(r.body, b"{\"a\":1}");
        let r = parse_output(b"<html>\n@@yardmaster-status@@ 403  challenge").unwrap();
        assert!(r.cf_mitigated);
        assert_eq!(r.retry_after_secs, None);
        // An old curl prints the unknown variable literally: no Retry-After.
        let r = parse_output(b"x\n@@yardmaster-status@@ 200 %header{retry-after}").unwrap();
        assert_eq!((r.status, r.retry_after_secs), (200, None));
        assert!(parse_output(b"\n@@yardmaster-status@@ 000 ").is_none());
        assert!(parse_output(b"nothing").is_none());
    }
}
