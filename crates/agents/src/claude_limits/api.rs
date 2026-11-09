//! The two HTTP sources, as CodexBar calls them (steipete/CodexBar, MIT,
//! `ClaudeOAuthUsageFetcher.swift`, `ClaudeWebAPIFetcher.swift`; ideas only):
//!
//! - OAuth: `GET https://api.anthropic.com/api/oauth/usage` with Claude Code's own
//!   bearer token and the `oauth-2025-04-20` beta header.
//! - Web: `GET https://claude.ai/api/organizations`, then
//!   `/api/organizations/<uuid>/usage`, with the `sessionKey` cookie the user pasted.
//!
//! Both answer the same JSON: `five_hour`, `seven_day`, `seven_day_sonnet`,
//! `seven_day_opus`, each `{utilization, resets_at}` (used percent, ISO-8601), `null`
//! on plans without that window. Nothing else in the answer is kept.

use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;

use super::http::{Http, Request, Response};
use crate::model::{RateLimits, RateWindow};

const OAUTH_USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
const WEB_BASE: &str = "https://claude.ai/api";
const OAUTH_TIMEOUT: Duration = Duration::from_secs(30);
const WEB_TIMEOUT: Duration = Duration::from_secs(15);
const FIVE_HOURS: u64 = 300;
const WEEK: u64 = 7 * 24 * 60;

/// Why a request gave no reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ApiError {
    /// The credential was refused (401/403): sign in again or paste a new cookie.
    Refused(String),
    /// Too many requests; wait this long (seconds) before asking again.
    RateLimited(Option<u64>),
    /// Anything else, as a sentence for the user.
    Other(String),
}

/// Ask the OAuth endpoint. `version` is Claude Code's, for the User-Agent it sends.
pub(crate) fn oauth_usage(
    http: &dyn Http,
    token: &str,
    version: &str,
    now_ms: u64,
) -> Result<RateLimits, ApiError> {
    let request = Request {
        url: OAUTH_USAGE_URL,
        headers: vec![
            ("Authorization", format!("Bearer {token}")),
            ("Accept", "application/json".to_owned()),
            ("Content-Type", "application/json".to_owned()),
            ("anthropic-beta", "oauth-2025-04-20".to_owned()),
            (
                "User-Agent",
                format!("claude-cli/{version} (external, cli)"),
            ),
        ],
        timeout: OAUTH_TIMEOUT,
    };
    let response = http.get(&request).map_err(ApiError::Other)?;
    match response.status {
        200 => parse_usage(&response.body, now_ms),
        401 => Err(ApiError::Refused(
            "Anthropic refused Claude Code's sign-in. Run `claude` in a terminal to sign in again."
                .to_owned(),
        )),
        403 if body_text(&response).contains("user:profile") => Err(ApiError::Refused(
            "Claude Code's sign-in cannot read usage (no user:profile scope). Run `claude` and sign in again."
                .to_owned(),
        )),
        403 => Err(ApiError::Refused(
            "Anthropic refused Claude Code's sign-in (403).".to_owned(),
        )),
        429 => Err(ApiError::RateLimited(response.retry_after_secs)),
        code => Err(ApiError::Other(format!(
            "Anthropic's usage endpoint answered HTTP {code}."
        ))),
    }
}

/// Ask claude.ai with the user's `sessionKey` cookie.
pub(crate) fn web_usage(
    http: &dyn Http,
    session_key: &str,
    now_ms: u64,
) -> Result<RateLimits, ApiError> {
    let cookie = format!("sessionKey={session_key}");
    let get = |url: &str| {
        http.get(&Request {
            url,
            headers: vec![
                ("Cookie", cookie.clone()),
                ("Accept", "application/json".to_owned()),
            ],
            timeout: WEB_TIMEOUT,
        })
        .map_err(ApiError::Other)
    };
    let orgs = get(&format!("{WEB_BASE}/organizations"))?;
    if orgs.status != 200 {
        return Err(web_error(&orgs));
    }
    let org = pick_organization(&orgs.body).ok_or_else(|| {
        ApiError::Other("claude.ai listed no organization for this session.".to_owned())
    })?;
    let usage = get(&format!("{WEB_BASE}/organizations/{org}/usage"))?;
    if usage.status != 200 {
        return Err(web_error(&usage));
    }
    parse_usage(&usage.body, now_ms)
}

fn web_error(response: &Response) -> ApiError {
    let challenge = response.cf_mitigated || body_text(response).contains("Just a moment");
    match response.status {
        403 if challenge => ApiError::Other(
            "claude.ai asked for a browser check (Cloudflare), often on a VPN. Try again later or pick another source."
                .to_owned(),
        ),
        401 | 403 => ApiError::Refused(
            "claude.ai refused the session key. Paste a fresh one in Settings.".to_owned(),
        ),
        429 => ApiError::RateLimited(response.retry_after_secs),
        code => ApiError::Other(format!("claude.ai answered HTTP {code}.")),
    }
}

fn body_text(response: &Response) -> String {
    String::from_utf8_lossy(&response.body[..response.body.len().min(64 * 1024)]).into_owned()
}

/// The organization whose usage to read: one that can chat, else one that is not
/// API-only, else the first. Only a plain UUID is accepted (it goes into a URL).
fn pick_organization(json: &[u8]) -> Option<String> {
    #[derive(Deserialize)]
    struct Org {
        uuid: String,
        #[serde(default)]
        capabilities: Vec<String>,
    }
    let orgs: Vec<Org> = serde_json::from_slice(json).ok()?;
    let caps = |o: &Org| -> Vec<String> {
        o.capabilities
            .iter()
            .map(|c| c.to_ascii_lowercase())
            .collect()
    };
    let chosen = orgs
        .iter()
        .find(|o| caps(o).iter().any(|c| c == "chat"))
        .or_else(|| orgs.iter().find(|o| caps(o) != ["api"]))
        .or_else(|| orgs.first())?;
    let uuid = chosen.uuid.trim();
    let ok =
        (8..=64).contains(&uuid.len()) && uuid.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    ok.then(|| uuid.to_ascii_lowercase())
}

/// The windows in a usage answer. A plan without any window (Free, an API key) is an
/// error the user can read, not an empty reading.
pub(crate) fn parse_usage(json: &[u8], now_ms: u64) -> Result<RateLimits, ApiError> {
    let value: Value = serde_json::from_slice(json)
        .map_err(|_| ApiError::Other("The usage answer was not JSON.".to_owned()))?;
    let window = |key: &str, minutes: u64, scope: Option<&str>| -> Option<RateWindow> {
        let w = value.get(key)?;
        let used = w.get("utilization").and_then(Value::as_f64)?;
        if !used.is_finite() {
            return None;
        }
        Some(RateWindow {
            used_percent: used.clamp(0.0, 100.0),
            window_minutes: Some(minutes),
            resets_at_ms: w.get("resets_at").and_then(Value::as_str).and_then(iso_ms),
            scope: scope.map(str::to_owned),
        })
    };
    let weekly =
        window("seven_day", WEEK, None).or_else(|| window("seven_day_oauth_apps", WEEK, None));
    let windows: Vec<RateWindow> = [
        window("five_hour", FIVE_HOURS, None),
        weekly,
        window("seven_day_sonnet", WEEK, Some("Sonnet")),
        window("seven_day_opus", WEEK, Some("Opus")),
    ]
    .into_iter()
    .flatten()
    .collect();
    if windows.is_empty() {
        return Err(ApiError::Other(
            "This account reports no plan limits (a Free plan or an API key).".to_owned(),
        ));
    }
    Ok(RateLimits {
        at_ms: now_ms,
        plan: None,
        windows,
        source: None,
    })
}

/// An ISO-8601 time (`2026-11-09T15:00:00.123+00:00`) in Unix milliseconds.
fn iso_ms(text: &str) -> Option<u64> {
    let t = chrono::DateTime::parse_from_rfc3339(text.trim()).ok()?;
    u64::try_from(t.timestamp_millis()).ok()
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    type Seen = Vec<(String, Vec<(&'static str, String)>)>;

    /// Canned answers, in order, and the requests seen.
    struct Canned {
        answers: RefCell<Vec<Result<Response, String>>>,
        seen: RefCell<Seen>,
    }

    impl Canned {
        fn new(answers: Vec<Result<Response, String>>) -> Self {
            Self {
                answers: RefCell::new(answers),
                seen: RefCell::new(Vec::new()),
            }
        }
    }

    impl Http for Canned {
        fn get(&self, request: &Request<'_>) -> Result<Response, String> {
            self.seen
                .borrow_mut()
                .push((request.url.to_owned(), request.headers.clone()));
            self.answers.borrow_mut().remove(0)
        }
    }

    #[allow(clippy::unnecessary_wraps)] // reads as one canned answer in the lists below
    fn ok(status: u16, body: &str) -> Result<Response, String> {
        Ok(Response {
            status,
            retry_after_secs: None,
            cf_mitigated: false,
            body: body.as_bytes().to_vec(),
        })
    }

    const USAGE: &str = r#"{
        "five_hour": {"utilization": 13.0, "resets_at": "2026-11-09T15:00:00.000000+00:00"},
        "seven_day": {"utilization": 41.5, "resets_at": "2026-11-12T09:00:00+00:00"},
        "seven_day_sonnet": {"utilization": 120, "resets_at": null},
        "seven_day_opus": null,
        "extra_usage": {"is_enabled": true, "used_credits": 5}
    }"#;

    #[test]
    fn usage_windows_are_read_and_clamped() {
        let r = parse_usage(USAGE.as_bytes(), 7).unwrap();
        assert_eq!(r.at_ms, 7);
        assert_eq!(r.windows.len(), 3);
        assert_eq!(r.windows[0].window_minutes, Some(300));
        assert_eq!(r.windows[0].resets_at_ms, Some(1_794_236_400_000));
        assert!((r.windows[1].used_percent - 41.5).abs() < 1e-9);
        assert_eq!(r.windows[2].scope.as_deref(), Some("Sonnet"));
        assert!((r.windows[2].used_percent - 100.0).abs() < 1e-9);
        assert_eq!(r.windows[2].resets_at_ms, None);
    }

    #[test]
    fn a_plan_without_windows_says_so() {
        let free = r#"{"five_hour": null, "seven_day": null}"#;
        assert!(
            matches!(parse_usage(free.as_bytes(), 0), Err(ApiError::Other(m)) if m.contains("no plan limits"))
        );
        assert!(parse_usage(b"<html>", 0).is_err());
        let apps = r#"{"seven_day_oauth_apps": {"utilization": 3, "resets_at": null}}"#;
        assert_eq!(
            parse_usage(apps.as_bytes(), 0).unwrap().windows[0].window_minutes,
            Some(WEEK)
        );
    }

    #[test]
    fn oauth_sends_the_beta_header_and_maps_errors() {
        let http = Canned::new(vec![ok(200, USAGE)]);
        let r = oauth_usage(&http, "tok", "2.1.30", 1).unwrap();
        assert_eq!(r.windows.len(), 3);
        let seen = http.seen.borrow();
        assert_eq!(seen[0].0, OAUTH_USAGE_URL);
        assert!(seen[0]
            .1
            .contains(&("Authorization", "Bearer tok".to_owned())));
        assert!(seen[0]
            .1
            .contains(&("anthropic-beta", "oauth-2025-04-20".to_owned())));
        assert!(seen[0]
            .1
            .contains(&("User-Agent", "claude-cli/2.1.30 (external, cli)".to_owned())));

        let http = Canned::new(vec![ok(401, "")]);
        assert!(matches!(
            oauth_usage(&http, "t", "1", 0),
            Err(ApiError::Refused(_))
        ));
        let http = Canned::new(vec![Ok(Response {
            status: 429,
            retry_after_secs: Some(90),
            cf_mitigated: false,
            body: Vec::new(),
        })]);
        assert_eq!(
            oauth_usage(&http, "t", "1", 0),
            Err(ApiError::RateLimited(Some(90)))
        );
        let http = Canned::new(vec![ok(500, "")]);
        assert!(
            matches!(oauth_usage(&http, "t", "1", 0), Err(ApiError::Other(m)) if m.contains("500"))
        );
        let http = Canned::new(vec![Err("Could not resolve host".to_owned())]);
        assert_eq!(
            oauth_usage(&http, "t", "1", 0),
            Err(ApiError::Other("Could not resolve host".to_owned()))
        );
    }

    #[test]
    fn web_picks_the_chat_organization_then_reads_its_usage() {
        let orgs = r#"[
            {"uuid": "11111111-aaaa-bbbb-cccc-000000000001", "capabilities": ["api"]},
            {"uuid": "22222222-aaaa-bbbb-cccc-000000000002", "capabilities": ["chat", "claude_pro"]}
        ]"#;
        let http = Canned::new(vec![ok(200, orgs), ok(200, USAGE)]);
        let r = web_usage(&http, "sk-ant-sid01-abc", 3).unwrap();
        assert_eq!(r.windows.len(), 3);
        let seen = http.seen.borrow();
        assert_eq!(seen[0].0, "https://claude.ai/api/organizations");
        assert_eq!(
            seen[1].0,
            "https://claude.ai/api/organizations/22222222-aaaa-bbbb-cccc-000000000002/usage"
        );
        assert!(seen[1]
            .1
            .contains(&("Cookie", "sessionKey=sk-ant-sid01-abc".to_owned())));
    }

    #[test]
    fn web_errors_name_the_cause() {
        let http = Canned::new(vec![ok(401, "")]);
        assert!(matches!(
            web_usage(&http, "k", 0),
            Err(ApiError::Refused(_))
        ));
        let http = Canned::new(vec![ok(403, "<title>Just a moment...</title>")]);
        assert!(
            matches!(web_usage(&http, "k", 0), Err(ApiError::Other(m)) if m.contains("Cloudflare"))
        );
        let http = Canned::new(vec![ok(200, r#"[{"uuid": "../../evil"}]"#)]);
        assert!(
            matches!(web_usage(&http, "k", 0), Err(ApiError::Other(m)) if m.contains("no organization"))
        );
    }
}
