//! Claude Code's own OAuth sign-in, read the way CodexBar does (steipete/CodexBar,
//! MIT, `ClaudeOAuthCredentials*.swift`; ideas only, no code copied): the
//! `.credentials.json` file in Claude Code's folder, or on macOS the Keychain item
//! `Claude Code-credentials` (with an `-xxxxxxxx` suffix when `CLAUDE_CONFIG_DIR` is
//! set), read through `/usr/bin/security`.
//!
//! Only the access token, its expiry, its scopes, and the plan are kept, in memory.
//! The refresh token is never parsed, and the token is never refreshed (that would
//! rotate Claude Code's own sign-in); an expired token asks the user to run `claude`.
//! Nothing here is logged; [`OAuthToken`]'s `Debug` hides the value.

use std::path::Path;
#[cfg(target_os = "macos")]
use std::time::Duration;

use serde::Deserialize;

/// The scope the usage endpoint needs.
const PROFILE_SCOPE: &str = "user:profile";
/// The most a credentials file may weigh.
const MAX_FILE: u64 = 64 * 1024;

/// An access token and what came with it.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct OAuthToken {
    pub access: String,
    pub expires_at_ms: Option<u64>,
    pub scopes: Vec<String>,
    /// `Pro`, `Max 5x`, … from `subscriptionType` and `rateLimitTier`.
    pub plan: Option<String>,
}

impl std::fmt::Debug for OAuthToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuthToken")
            .field("access", &"<hidden>")
            .field("expires_at_ms", &self.expires_at_ms)
            .field("scopes", &self.scopes)
            .field("plan", &self.plan)
            .finish()
    }
}

impl OAuthToken {
    /// True once the expiry has passed (a minute early, to be safe).
    pub fn expired(&self, now_ms: u64) -> bool {
        self.expires_at_ms
            .is_some_and(|at| at <= now_ms.saturating_add(60_000))
    }

    /// True when the scopes are known and lack `user:profile`.
    pub fn lacks_profile_scope(&self) -> bool {
        !self.scopes.is_empty() && !self.scopes.iter().any(|s| s == PROFILE_SCOPE)
    }
}

/// A token is a single opaque word: letters, digits, and `-._~+/=`. Anything else is
/// not something Yardmaster will put in a header.
pub(crate) fn token_ok(value: &str) -> bool {
    (16..=4096).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b))
}

/// The token in a credentials JSON (`{"claudeAiOauth": {...}}`), when it holds one.
pub(crate) fn parse(json: &[u8]) -> Option<OAuthToken> {
    #[derive(Deserialize)]
    struct File {
        #[serde(rename = "claudeAiOauth")]
        oauth: Option<OAuth>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct OAuth {
        access_token: Option<String>,
        expires_at: Option<f64>,
        #[serde(default)]
        scopes: Vec<String>,
        subscription_type: Option<String>,
        rate_limit_tier: Option<String>,
    }
    let file: File = serde_json::from_slice(json).ok()?;
    let oauth = file.oauth?;
    let access = oauth.access_token.filter(|t| token_ok(t))?;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // checked finite, ≥ 0
    let expires_at_ms = oauth
        .expires_at
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| v as u64);
    Some(OAuthToken {
        access,
        expires_at_ms,
        scopes: oauth.scopes,
        plan: plan_label(
            oauth.subscription_type.as_deref(),
            oauth.rate_limit_tier.as_deref(),
        ),
    })
}

/// `Pro`, `Max 5x`, `Max 20x`, `Team`, `Enterprise`, `Free` from Claude Code's
/// `subscriptionType` and `rateLimitTier` (`default_claude_max_5x`).
pub(crate) fn plan_label(subscription: Option<&str>, tier: Option<&str>) -> Option<String> {
    let sub = subscription?.trim().to_ascii_lowercase();
    let tier = tier.unwrap_or("").to_ascii_lowercase();
    let label = match sub.as_str() {
        "max" if tier.ends_with("_20x") => "Max 20x",
        "max" if tier.ends_with("_5x") => "Max 5x",
        "max" => "Max",
        "pro" => "Pro",
        "team" => "Team",
        "enterprise" => "Enterprise",
        "free" => "Free",
        _ => return None,
    };
    Some(label.to_owned())
}

/// The token in `<claude_root>/.credentials.json`, when that file holds one.
pub(crate) fn from_file(claude_root: &Path) -> Option<OAuthToken> {
    use std::io::Read;
    let file = std::fs::File::open(claude_root.join(".credentials.json")).ok()?;
    let mut buf = Vec::new();
    file.take(MAX_FILE + 1).read_to_end(&mut buf).ok()?;
    if buf.len() as u64 > MAX_FILE {
        return None;
    }
    parse(&buf)
}

/// True when a credentials file is there to read (no secret is read).
pub(crate) fn file_exists(claude_root: &Path) -> bool {
    claude_root.join(".credentials.json").is_file()
}

/// The freshest token among the Keychain items Claude Code keeps, reading each with
/// `/usr/bin/security`. macOS may ask the user first; `wait` is how long to give them.
#[cfg(target_os = "macos")]
pub(crate) fn from_keychain(wait: Duration, now_ms: u64) -> Result<Option<OAuthToken>, String> {
    let services = keychain_services()?;
    let mut best: Option<OAuthToken> = None;
    let mut refused = false;
    for service in services {
        match read_keychain_item(&service, wait) {
            Ok(Some(token)) => {
                if best
                    .as_ref()
                    .is_none_or(|b| rank(&token, now_ms) > rank(b, now_ms))
                {
                    best = Some(token);
                }
            }
            Ok(None) => {}
            Err(()) => refused = true,
        }
    }
    if best.is_none() && refused {
        return Err("macOS did not hand over Claude Code's sign-in from the Keychain".to_owned());
    }
    Ok(best)
}

#[cfg(any(target_os = "macos", test))]
/// Which of several sign-ins to use: one with plan limits (a subscription plan and the
/// `user:profile` scope) beats an API-billing one, then an unexpired one beats an
/// expired one, then the later expiry wins.
pub(crate) fn rank(token: &OAuthToken, now_ms: u64) -> (bool, bool, Option<u64>) {
    (
        token.plan.is_some() && !token.lacks_profile_scope(),
        !token.expired(now_ms),
        token.expires_at_ms,
    )
}

/// The Keychain service names Claude Code uses on this Mac, from the item list (names
/// only; `dump-keychain` without `-d` reads no secret and asks nothing).
#[cfg(target_os = "macos")]
fn keychain_services() -> Result<Vec<String>, String> {
    let out = run_security(&["dump-keychain"], Duration::from_secs(5))
        .map_err(|()| "could not list the Keychain".to_owned())?;
    let mut services = service_names(&String::from_utf8_lossy(&out));
    if services.is_empty() {
        services.push(KEYCHAIN_SERVICE.to_owned());
    }
    Ok(services)
}

#[cfg(any(target_os = "macos", test))]
const KEYCHAIN_SERVICE: &str = "Claude Code-credentials";

#[cfg(any(target_os = "macos", test))]
/// `Claude Code-credentials` and `Claude Code-credentials-<8 hex>` in `dump-keychain`
/// output, plain first.
pub(crate) fn service_names(dump: &str) -> Vec<String> {
    const MARK: &str = "\"svce\"<blob>=\"";
    let mut names: Vec<String> = dump
        .lines()
        .filter_map(|line| {
            let start = line.find(MARK)? + MARK.len();
            let rest = &line[start..];
            let name = &rest[..rest.find('"')?];
            let suffix = name.strip_prefix(KEYCHAIN_SERVICE)?;
            let ok = suffix.is_empty()
                || suffix.strip_prefix('-').is_some_and(|hex| {
                    hex.len() == 8 && hex.bytes().all(|b| b.is_ascii_hexdigit())
                });
            ok.then(|| name.to_owned())
        })
        .collect();
    names.sort_by_key(|n| (n.len(), n.clone()));
    names.dedup();
    names
}

/// One item's token; `Err` when macOS refused or the read timed out.
#[cfg(target_os = "macos")]
fn read_keychain_item(service: &str, wait: Duration) -> Result<Option<OAuthToken>, ()> {
    let out = run_security(&["find-generic-password", "-s", service, "-w"], wait)?;
    let text = String::from_utf8_lossy(&out);
    let text = text.trim();
    if let Some(token) = parse(text.as_bytes()) {
        return Ok(Some(token));
    }
    // `security -w` prints an item that is not plain text as hex.
    Ok(hex_decode(text).and_then(|bytes| parse(&bytes)))
}

/// Run `/usr/bin/security` with `args`, giving macOS `wait` to ask the user; the
/// output, or `Err` when it failed, was refused, or timed out (the child is ended by
/// handle). Also used for Cursor's safe-storage key (`crate::cursor_limits`).
#[cfg(target_os = "macos")]
pub(crate) fn run_security(args: &[&str], wait: Duration) -> Result<Vec<u8>, ()> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::time::Instant;
    let mut child = Command::new("/usr/bin/security")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| ())?;
    let stdout = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = stdout {
            let _ = pipe.take(8 * 1024 * 1024).read_to_end(&mut buf);
        }
        buf
    });
    let deadline = Instant::now() + wait;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            _ => {
                // Our own child, ended by handle.
                let _ = child.kill();
                let _ = child.wait();
                return Err(());
            }
        }
    };
    let out = reader.join().map_err(|_| ())?;
    status.success().then_some(out).ok_or(())
}

/// `security -w` prints an item that is not plain text as hex.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn hex_decode(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 || text.is_empty() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "sk-ant-oat01-FAKEFAKEFAKEFAKEFAKE";

    fn json(extra: &str) -> String {
        format!(
            r#"{{"claudeAiOauth":{{"accessToken":"{TOKEN}","refreshToken":"sk-ant-ort01-NOPE","expiresAt":1700000000000,"scopes":["user:inference","user:profile"],"subscriptionType":"max","rateLimitTier":"default_claude_max_5x"{extra}}}}}"#
        )
    }

    #[test]
    fn a_subscription_sign_in_outranks_an_api_billing_one() {
        let sub = parse(json("").as_bytes()).unwrap();
        let mut api = sub.clone();
        api.plan = None;
        api.expires_at_ms = Some(1_900_000_000_000);
        // The subscription wins even though it expires sooner.
        assert!(rank(&sub, 1_600_000_000_000) > rank(&api, 1_600_000_000_000));
        let mut no_scope = sub.clone();
        no_scope.scopes = vec!["user:inference".to_owned()];
        assert!(rank(&sub, 0) > rank(&no_scope, 0));
        let mut later = sub.clone();
        later.expires_at_ms = Some(1_800_000_000_000);
        assert!(rank(&later, 0) > rank(&sub, 0));
        // An expired subscription still beats nothing usable, but a fresh one beats it.
        assert!(rank(&later, 1_750_000_000_000) > rank(&sub, 1_750_000_000_000));
    }

    #[test]
    fn parses_the_token_and_plan_but_not_the_refresh_token() {
        let t = parse(json("").as_bytes()).unwrap();
        assert_eq!(t.access, TOKEN);
        assert_eq!(t.expires_at_ms, Some(1_700_000_000_000));
        assert_eq!(t.plan.as_deref(), Some("Max 5x"));
        assert!(!t.lacks_profile_scope());
        assert!(t.expired(1_700_000_000_000));
        assert!(!t.expired(1_600_000_000_000));
        let debug = format!("{t:?}");
        assert!(!debug.contains(TOKEN) && debug.contains("<hidden>"));
        assert!(!debug.contains("NOPE"));
    }

    #[test]
    fn odd_tokens_and_shapes_are_refused() {
        assert!(parse(b"{}").is_none());
        assert!(parse(b"not json").is_none());
        let bad = json("").replace(TOKEN, "short");
        assert!(parse(bad.as_bytes()).is_none());
        let bad = json("").replace(TOKEN, "sk-ant-oat01-has space in it here");
        assert!(parse(bad.as_bytes()).is_none());
        assert!(token_ok(TOKEN));
        assert!(!token_ok("abc\"def-ghijklmnopq"));
    }

    #[test]
    fn plans_are_named_like_claude_does() {
        assert_eq!(plan_label(Some("pro"), None).as_deref(), Some("Pro"));
        assert_eq!(
            plan_label(Some("max"), Some("default_claude_max_20x")).as_deref(),
            Some("Max 20x")
        );
        assert_eq!(plan_label(Some("max"), None).as_deref(), Some("Max"));
        assert_eq!(plan_label(Some("other"), None), None);
        assert_eq!(plan_label(None, Some("x")), None);
    }

    #[test]
    fn keychain_services_are_found_by_name_only() {
        let dump = r#"
keychain: "/Users/x/Library/Keychains/login.keychain-db"
    "svce"<blob>="Claude Code-credentials-e1810ed1"
    "svce"<blob>="Claude Code-credentials"
    "svce"<blob>="Claude Code-credentials-nothex!!"
    "svce"<blob>="Something else"
    "svce"<blob>="Claude Code-credentials"
"#;
        assert_eq!(
            service_names(dump),
            vec![
                "Claude Code-credentials".to_owned(),
                "Claude Code-credentials-e1810ed1".to_owned()
            ]
        );
    }

    #[test]
    fn file_credentials_are_read() {
        let dir = std::env::temp_dir().join(format!("ym-cred-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!file_exists(&dir));
        std::fs::write(dir.join(".credentials.json"), json("")).unwrap();
        assert!(file_exists(&dir));
        assert_eq!(from_file(&dir).unwrap().access, TOKEN);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn hex_is_decoded() {
        assert_eq!(hex_decode("7b7d").unwrap(), b"{}");
        assert!(hex_decode("7b7").is_none());
        assert!(hex_decode("zz").is_none());
    }
}
