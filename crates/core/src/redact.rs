//! Scrub secrets and control characters from text that leaves the core.
//!
//! Command lines routinely contain `--token=…`, `DATABASE_URL=postgres://u:p@…`, or
//! `Authorization: Bearer …`. Anything the CLI prints or the MCP server returns goes
//! through here first. Process names can also contain `\r` or ANSI escapes that would
//! spoof a table row, so control characters are stripped as well.
//!
//! Patterns adapted from PortNanny's `CommandRedaction.swift` (MIT).

const MASK: &str = "***";
/// Arguments longer than this are only inspected up to the limit (PortNanny found an
/// 800-character argument costing seconds per scan with unbounded regexes).
const MAX_INSPECT: usize = 512;

const SENSITIVE_KEY_PARTS: &[&str] = &[
    "token",
    "secret",
    "password",
    "passwd",
    "api_key",
    "apikey",
    "api-key",
    "auth",
    "credential",
    "private_key",
    "private-key",
    "access_key",
    "access-key",
];

/// Remove ASCII control characters and C1 escapes; keeps tabs as spaces.
#[must_use]
pub fn strip_control(text: &str) -> String {
    text.chars()
        .map(|c| if c == '\t' { ' ' } else { c })
        .filter(|c| !c.is_control())
        .collect()
}

fn key_is_sensitive(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    SENSITIVE_KEY_PARTS.iter().any(|part| lower.contains(part))
}

/// Mask `user:password@` inside URLs.
fn redact_url_credentials(arg: &str) -> Option<String> {
    let scheme_end = arg.find("://")?;
    let rest = &arg[scheme_end + 3..];
    let at = rest.find('@')?;
    let userinfo = &rest[..at];
    if userinfo.contains('/') {
        return None;
    }
    let colon = userinfo.find(':')?;
    let user = &userinfo[..colon];
    Some(format!(
        "{}://{}:{}@{}",
        &arg[..scheme_end],
        user,
        MASK,
        &rest[at + 1..]
    ))
}

/// Redact one argument in isolation (`KEY=value`, `--flag=value`, URL credentials).
#[must_use]
pub fn redact_arg(arg: &str) -> String {
    let inspect = if arg.len() > MAX_INSPECT {
        &arg[..MAX_INSPECT]
    } else {
        arg
    };

    if let Some(eq) = inspect.find('=') {
        let key = inspect[..eq].trim_start_matches('-');
        if !key.is_empty() && key_is_sensitive(key) {
            return format!("{}={}", &inspect[..eq], MASK);
        }
    }
    if let Some(stripped) = inspect.strip_prefix("Bearer ") {
        if !stripped.is_empty() {
            return format!("Bearer {MASK}");
        }
    }
    if let Some(redacted) = redact_url_credentials(inspect) {
        return redacted;
    }
    strip_control(arg)
}

/// Redact a whole command line, including `--token VALUE` (value in the next argument).
#[must_use]
pub fn redact_cmdline(args: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut mask_next = false;
    for arg in args {
        if mask_next {
            out.push(MASK.to_owned());
            mask_next = false;
            continue;
        }
        let is_flag = arg.starts_with('-') && !arg.contains('=');
        if is_flag && key_is_sensitive(arg.trim_start_matches('-')) || arg == "Bearer" {
            mask_next = true;
        }
        out.push(redact_arg(arg));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn masks_env_style_secrets() {
        assert_eq!(
            redact_arg("DATABASE_PASSWORD=hunter2"),
            "DATABASE_PASSWORD=***"
        );
        assert_eq!(redact_arg("API_KEY=abc"), "API_KEY=***");
        assert_eq!(redact_arg("PORT=3000"), "PORT=3000");
    }

    #[test]
    fn masks_flag_values_inline_and_next_arg() {
        assert_eq!(redact_arg("--token=abc"), "--token=***");
        let out = redact_cmdline(&args(&["cli", "--api-key", "abc", "--port", "3000"]));
        assert_eq!(out, args(&["cli", "--api-key", "***", "--port", "3000"]));
    }

    #[test]
    fn masks_url_credentials() {
        assert_eq!(
            redact_arg("postgres://user:pw@localhost:5432/db"),
            "postgres://user:***@localhost:5432/db"
        );
        assert_eq!(
            redact_arg("http://localhost:3000/a@b"),
            "http://localhost:3000/a@b"
        );
    }

    #[test]
    fn masks_bearer_tokens() {
        assert_eq!(redact_arg("Bearer eyJ"), "Bearer ***");
        let out = redact_cmdline(&args(&["curl", "-H", "Bearer", "eyJ"]));
        assert_eq!(out[3], "***");
    }

    #[test]
    fn strips_control_characters() {
        assert_eq!(strip_control("evil\r\nname\x1b[31m"), "evilname[31m");
    }
}
