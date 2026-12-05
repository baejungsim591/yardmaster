//! Find skill repositories on GitHub while the user types in Config → Skills → Add a
//! skill.
//!
//! One unauthenticated GET to
//! `https://api.github.com/search/repositories?q=<query> in:name,description,topics skill&per_page=8`
//! through the same system `curl` helper the limits sources use (`https` only, no
//! redirects, URL and headers on stdin, `-q`). The query is the user's own text,
//! percent-encoded; nothing else leaves the machine, and no token or cookie is sent.
//!
//! Why this query: `in:name,description,topics` plus the word `skill` finds
//! repositories that call themselves skills anywhere GitHub looks (a name such as
//! `skills`, a description, a topic such as `agent-skills` or `claude-skills`), without
//! requiring one particular topic, which would hide the repositories that use another.
//! Results stay in GitHub's own best-match order. A pick only fills the install field;
//! fetching and writing a skill is [`crate::write::install`], after its own preview.
//!
//! Called only from the user's typing (the view waits 400 ms and 2 characters). A
//! rate-limited answer (403 or 429; 10 searches a minute without a token) is reported
//! in a sentence, never retried.

use std::fmt::Write as _;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::claude_limits::http::{Curl, Http, Request};
use crate::write::parse_skill_source;

const ENDPOINT: &str = "https://api.github.com/search/repositories";
const PER_PAGE: u32 = 8;
const TIMEOUT: Duration = Duration::from_secs(10);
/// Fewest characters of a query that is sent.
pub const MIN_QUERY_CHARS: usize = 2;
/// Most characters of a query that is sent; the rest is dropped.
const MAX_QUERY_CHARS: usize = 80;
/// Longest description kept, in characters.
const MAX_DESCRIPTION_CHARS: usize = 160;

/// One repository GitHub found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkillRepo {
    /// `owner/repo`, in a form the install field accepts.
    pub name: String,
    /// The repository description, cut to 160 characters; `None` when it has none.
    pub description: Option<String>,
    /// Stars.
    pub stars: u64,
    /// `1.2k`, `87`.
    pub stars_label: String,
    /// When the repository last changed, `9 Nov 2026`; `None` when GitHub gave no date.
    pub updated: Option<String>,
}

#[derive(Deserialize)]
struct Reply {
    #[serde(default)]
    items: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    full_name: String,
    description: Option<String>,
    #[serde(default)]
    stargazers_count: u64,
    pushed_at: Option<String>,
    updated_at: Option<String>,
}

/// Search GitHub for skill repositories matching `query`: at most eight, in GitHub's
/// best-match order. A query shorter than two characters asks nothing and returns none.
///
/// # Errors
///
/// A sentence for the view: no `curl`, no network, a timeout, GitHub's rate limit,
/// a refused query, or an answer that is not a search result.
pub fn search_skills(query: &str) -> Result<Vec<SkillRepo>, String> {
    search_with(&Curl, query)
}

fn search_with(http: &dyn Http, query: &str) -> Result<Vec<SkillRepo>, String> {
    let Some(url) = search_url(query) else {
        return Ok(Vec::new());
    };
    let request = Request {
        url: &url,
        headers: vec![
            ("Accept", "application/vnd.github+json".to_owned()),
            ("User-Agent", "Yardmaster".to_owned()),
        ],
        timeout: TIMEOUT,
    };
    let response = http
        .get(&request)
        .map_err(|e| format!("Could not reach GitHub ({e})."))?;
    match response.status {
        200 => {}
        403 | 429 => {
            let wait = response
                .retry_after_secs
                .map(|s| format!(" Try again in {} s.", s.clamp(1, 3600)))
                .unwrap_or_default();
            return Err(format!(
                "GitHub's search limit was reached (it allows 10 searches a minute without signing in).{wait}"
            ));
        }
        422 => return Err("GitHub could not read that search.".to_owned()),
        other => return Err(format!("GitHub answered {other}.")),
    }
    let reply: Reply = serde_json::from_slice(&response.body)
        .map_err(|_| "GitHub's answer was not a list of repositories.".to_owned())?;
    Ok(reply
        .items
        .into_iter()
        .filter(|item| parse_skill_source(&item.full_name).is_ok())
        .take(PER_PAGE as usize)
        .map(repo)
        .collect())
}

fn repo(item: Item) -> SkillRepo {
    SkillRepo {
        name: item.full_name,
        description: item
            .description
            .map(|d| cut(&d, MAX_DESCRIPTION_CHARS))
            .filter(|d| !d.is_empty()),
        stars: item.stargazers_count,
        stars_label: stars_label(item.stargazers_count),
        updated: item
            .pushed_at
            .or(item.updated_at)
            .and_then(|t| chrono::DateTime::parse_from_rfc3339(&t).ok())
            .map(|t| t.format("%-d %b %Y").to_string()),
    }
}

/// The request address for `query`, or `None` when it is too short to ask.
fn search_url(query: &str) -> Option<String> {
    let clean: String = query
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_QUERY_CHARS)
        .collect();
    let clean = clean.trim();
    if clean.chars().count() < MIN_QUERY_CHARS {
        return None;
    }
    Some(format!(
        "{ENDPOINT}?q={}+in:name,description,topics+skill&per_page={PER_PAGE}",
        percent_encode(clean)
    ))
}

/// Everything but the unreserved characters becomes `%XX`, so a space is `%20`, and a
/// `+` the user typed stays a plus rather than a separator.
fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// `text` on one line, at most `max` characters, with an ellipsis when cut.
fn cut(text: &str, max: usize) -> String {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= max {
        return one_line;
    }
    let mut head: String = one_line.chars().take(max.saturating_sub(1)).collect();
    head.truncate(head.trim_end().len());
    head.push('…');
    head
}

fn stars_label(stars: u64) -> String {
    if stars < 1000 {
        return stars.to_string();
    }
    let tenths = (stars + 50) / 100;
    if tenths >= 100 || tenths % 10 == 0 {
        format!("{}k", tenths / 10)
    } else {
        format!("{}.{}k", tenths / 10, tenths % 10)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::claude_limits::http::Response;

    struct FakeHttp {
        answer: Result<Response, String>,
        seen: RefCell<Vec<Seen>>,
    }

    type Seen = (String, Vec<(&'static str, String)>);

    impl FakeHttp {
        fn ok(answer: Response) -> Self {
            Self::new(Ok(answer))
        }

        fn new(answer: Result<Response, String>) -> Self {
            Self {
                answer,
                seen: RefCell::new(Vec::new()),
            }
        }
    }

    impl Http for FakeHttp {
        fn get(&self, request: &Request<'_>) -> Result<Response, String> {
            self.seen
                .borrow_mut()
                .push((request.url.to_owned(), request.headers.clone()));
            self.answer.clone()
        }
    }

    fn answer(status: u16, body: &str) -> Response {
        Response {
            status,
            retry_after_secs: None,
            cf_mitigated: false,
            body: body.as_bytes().to_vec(),
        }
    }

    /// Hand-written, in the shape of GitHub's search answer.
    const REPLY: &str = r#"{"total_count":3,"incomplete_results":false,"items":[
        {"id":1,"full_name":"example-org/pdf-skills","description":"PDF   skills\nfor agents","stargazers_count":1234,"pushed_at":"2026-11-09T10:00:00Z","updated_at":"2026-11-10T10:00:00Z"},
        {"id":2,"full_name":"someone/notes","description":null,"stargazers_count":87,"pushed_at":null,"updated_at":"2026-01-02T00:00:00Z"},
        {"id":3,"full_name":"not a repo name","description":"skipped","stargazers_count":5,"pushed_at":null,"updated_at":null}
    ]}"#;

    #[test]
    fn parses_repositories_and_skips_names_install_would_refuse() {
        let http = FakeHttp::ok(answer(200, REPLY));
        let found = search_with(&http, "pdf").unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "example-org/pdf-skills");
        assert_eq!(
            found[0].description.as_deref(),
            Some("PDF skills for agents")
        );
        assert_eq!(found[0].stars_label, "1.2k");
        assert_eq!(found[0].updated.as_deref(), Some("9 Nov 2026"));
        assert_eq!(found[1].description, None);
        assert_eq!(found[1].stars, 87);
        assert_eq!(found[1].updated.as_deref(), Some("2 Jan 2026"));
    }

    #[test]
    fn one_get_with_the_documented_url_and_headers_and_no_token() {
        let http = FakeHttp::ok(answer(200, r#"{"items":[]}"#));
        search_with(&http, "  claude   skills & more+ ").unwrap();
        let seen = http.seen.borrow();
        assert_eq!(seen.len(), 1);
        assert_eq!(
            seen[0].0,
            "https://api.github.com/search/repositories?q=claude%20skills%20%26%20more%2B+in:name,description,topics+skill&per_page=8"
        );
        let names: Vec<&str> = seen[0].1.iter().map(|(n, _)| *n).collect();
        assert_eq!(names, vec!["Accept", "User-Agent"]);
        assert_eq!(seen[0].1[0].1, "application/vnd.github+json");
        assert_eq!(seen[0].1[1].1, "Yardmaster");
    }

    #[test]
    fn a_short_query_asks_nothing() {
        let http = FakeHttp::new(Err("must not be called".to_owned()));
        let got = search_with(&http, "").unwrap();
        assert!(got.is_empty(), "{got:?}");
        let got = search_with(&http, " a ").unwrap();
        assert!(got.is_empty(), "{got:?}");
        assert!(http.seen.borrow().is_empty(), "{:?}", http.seen.borrow());
    }

    #[test]
    fn the_query_is_capped_and_controls_dropped() {
        let url = search_url(&format!("a\u{0}b{}", "x".repeat(200))).unwrap();
        assert!(!url.contains("%00"));
        let q = url.split("q=").nth(1).unwrap().split('+').next().unwrap();
        assert_eq!(q.chars().count(), MAX_QUERY_CHARS);
    }

    #[test]
    fn rate_limits_and_errors_are_sentences() {
        let limited = search_with(&FakeHttp::ok(answer(403, "{}")), "pdf").unwrap_err();
        assert!(limited.contains("search limit"), "{limited}");
        let mut with_wait = answer(429, "{}");
        with_wait.retry_after_secs = Some(42);
        let limited = search_with(&FakeHttp::ok(with_wait), "pdf").unwrap_err();
        assert!(limited.contains("Try again in 42 s"), "{limited}");
        assert!(search_with(&FakeHttp::ok(answer(422, "{}")), "pdf")
            .unwrap_err()
            .contains("could not read"));
        assert_eq!(
            search_with(&FakeHttp::ok(answer(502, "")), "pdf").unwrap_err(),
            "GitHub answered 502."
        );
        assert!(search_with(&FakeHttp::ok(answer(200, "<html>")), "pdf")
            .unwrap_err()
            .contains("not a list"));
        assert!(search_with(
            &FakeHttp::new(Err("curl is not installed".to_owned())),
            "pdf"
        )
        .unwrap_err()
        .contains("curl is not installed"));
    }

    #[test]
    fn long_descriptions_are_cut() {
        let long = "word ".repeat(100);
        let cut = cut(&long, MAX_DESCRIPTION_CHARS);
        assert!(cut.chars().count() <= MAX_DESCRIPTION_CHARS);
        assert!(cut.ends_with('…'));
        assert_eq!(stars_label(999), "999");
        assert_eq!(stars_label(1000), "1k");
        assert_eq!(stars_label(15_400), "15k");
    }
}
