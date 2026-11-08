//! Helpers shared by the per-agent readers: tolerant file reading, the JSON shapes
//! several agents share (`mcpServers` maps and Claude-style `hooks`), and the one
//! place that decides whether a value looks like a credential.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use yardmaster_core::redact::redact_text;
use yardmaster_core::Agent;

use super::{Hook, Inventory, McpServer, Scope, Source, Transport};
use crate::fsutil::modified_ms;

/// Where a parsed entry comes from: the agent, scope, project, and file.
#[derive(Debug, Clone)]
pub(super) struct Place {
    pub agent: Agent,
    pub scope: Scope,
    pub project: Option<PathBuf>,
    pub source: PathBuf,
}

impl Place {
    pub fn new(agent: Agent, scope: Scope, project: Option<&Path>, source: PathBuf) -> Self {
        Self {
            agent,
            scope,
            project: project.map(Path::to_path_buf),
            source,
        }
    }
}

/// Record that `place.source` was read (or failed to), with its size and mtime.
pub(super) fn record_source(inv: &mut Inventory, place: &Place, problem: Option<String>) {
    let bytes = fs::metadata(&place.source).map_or(0, |m| m.len());
    inv.sources.push(Source {
        agent: place.agent.clone(),
        scope: place.scope,
        project: place.project.clone(),
        path: place.source.clone(),
        bytes,
        modified_ms: modified_ms(&place.source),
        problem,
    });
}

/// The file's text, or why it could not be read. A missing file is `Ok(None)`.
pub(super) fn read_text(path: &Path) -> Result<Option<String>, String> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot read: {e}")),
    }
}

/// The file parsed as JSON, or why not. A missing file is `Ok(None)`.
pub(super) fn read_json(path: &Path) -> Result<Option<Value>, String> {
    let Some(text) = read_text(path)? else {
        return Ok(None);
    };
    serde_json::from_str::<Value>(&text)
        .map(Some)
        .map_err(|e| format!("not valid JSON: {e}"))
}

/// Read an `mcpServers` JSON file (`mcp.json`, `mcp_config.json`) for `agent` into the
/// inventory: records the source (or its problem) and adds every server. A missing file
/// contributes nothing, not even a source.
pub(super) fn read_mcp_servers_file(
    path: &Path,
    agent: &Agent,
    scope: Scope,
    project: Option<&Path>,
    inv: &mut Inventory,
) {
    let place = Place::new(agent.clone(), scope, project, path.to_path_buf());
    match read_json(path) {
        Ok(None) => {}
        Ok(Some(json)) => {
            record_source(inv, &place, None);
            if let Some(map) = json.get("mcpServers").and_then(Value::as_object) {
                inv.mcp.extend(mcp_from_json(map, &place, &[]));
            }
        }
        Err(problem) => record_source(inv, &place, Some(problem)),
    }
}

/// The file parsed as JSON with comments and trailing commas (JSONC, what OpenCode's
/// `opencode.jsonc` allows), or why not. A missing file is `Ok(None)`.
pub(super) fn read_jsonc(path: &Path) -> Result<Option<Value>, String> {
    let Some(text) = read_text(path)? else {
        return Ok(None);
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    serde_json::from_str::<Value>(&strip_jsonc(text))
        .map(Some)
        .map_err(|e| format!("not valid JSON: {e}"))
}

/// `text` as plain JSON: `//` and `/* */` comments outside strings removed (a block
/// comment keeps its line breaks, so parse errors still name the right line), and a comma
/// followed only by whitespace and a closing `}` or `]` dropped. Strings are copied as
/// they are, escapes honoured, so `"https://example.com"` and `"/* not a comment */"`
/// survive. An unterminated block comment swallows the rest of the text.
pub(super) fn strip_jsonc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if c == '\\' {
                if let Some(escaped) = chars.next() {
                    out.push(escaped);
                }
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                in_string = true;
                out.push(c);
            }
            ('/', Some('/')) => {
                // Up to, not including, the line break.
                while chars.next_if(|n| *n != '\n').is_some() {}
            }
            ('/', Some('*')) => {
                chars.next();
                out.push(' ');
                let mut previous = '\0';
                for n in chars.by_ref() {
                    if n == '\n' {
                        out.push('\n');
                    }
                    if previous == '*' && n == '/' {
                        break;
                    }
                    previous = n;
                }
            }
            _ => out.push(c),
        }
    }
    strip_trailing_commas(&out)
}

/// Drop every comma outside a string whose next non-whitespace character is `}` or `]`.
fn strip_trailing_commas(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        if in_string {
            out.push(c);
            if c == '\\' {
                if let Some(escaped) = chars.get(i) {
                    out.push(*escaped);
                    i += 1;
                }
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        if c == ',' {
            let next = chars[i..].iter().find(|n| !n.is_whitespace());
            if matches!(next, Some('}' | ']')) {
                continue;
            }
        }
        if c == '"' {
            in_string = true;
        }
        out.push(c);
    }
    out
}

/// The last path component of a command, so `/usr/local/bin/npx` and `npx` match.
pub(super) fn base_name(command: &str) -> String {
    let trimmed = command.trim();
    Path::new(trimmed)
        .file_name()
        .and_then(|n| n.to_str())
        .map_or_else(|| trimmed.to_owned(), str::to_owned)
}

/// Whether a configuration value is a credential: the key names one (`token`,
/// `secret`, `key`, `password`, `auth`, `cookie`, `credential`) and the value is not
/// empty, or the value has a well-known token shape (`sk-…`, `ghp_…`, …).
pub(super) fn looks_secret(key: &str, value: &str) -> bool {
    const NAMES: [&str; 8] = [
        "token",
        "secret",
        "password",
        "passwd",
        "cookie",
        "credential",
        "authorization",
        "apikey",
    ];
    let value = value.trim();
    if value.is_empty() {
        return false;
    }
    let key = key.to_ascii_lowercase();
    if NAMES.iter().any(|n| key.contains(n)) || key.ends_with("_key") || key.ends_with("-key") {
        return true;
    }
    redact_text(value) != value
}

/// Every server of a JSON `mcpServers` map. `disabled_by_list` names the servers a
/// separate list turns off (Claude Code's `disabledMcpjsonServers`).
pub(super) fn mcp_from_json(
    map: &Map<String, Value>,
    place: &Place,
    disabled_by_list: &[String],
) -> Vec<McpServer> {
    map.iter()
        .map(|(name, entry)| {
            let mut server = mcp_entry(name, entry, place);
            if disabled_by_list.iter().any(|d| d == name) {
                server.enabled = false;
            }
            server
        })
        .collect()
}

/// One server entry in the JSON shape Claude Code, Cursor, Gemini (and its fork Qwen
/// Code), Pi, Kimi Code, and Antigravity share:
/// `command` + `args` + `env` for stdio, `url` / `httpUrl` (+ `headers`) for remote,
/// an optional `type` / `transport`, and `disabled` / `enabled` flags.
pub(super) fn mcp_entry(name: &str, entry: &Value, place: &Place) -> McpServer {
    let get = |k: &str| entry.get(k);
    let string = |k: &str| get(k).and_then(Value::as_str).map(str::to_owned);
    let kind = string("type")
        .or_else(|| string("transport"))
        .map(|t| t.to_ascii_lowercase());
    let command = string("command");
    let url = string("httpUrl").or_else(|| string("url"));
    let transport = match (kind.as_deref(), command, url) {
        (Some("sse"), _, Some(url)) => Transport::Sse { url },
        (Some("http" | "streamable-http" | "streamable_http"), _, Some(url)) => {
            Transport::Http { url }
        }
        (_, Some(command), _) => Transport::Stdio {
            command,
            args: str_list(get("args")),
        },
        (_, None, Some(url)) => {
            if get("httpUrl").is_none() && matches!(place.agent, Agent::GeminiCli | Agent::QwenCode)
            {
                Transport::Sse { url }
            } else {
                Transport::Http { url }
            }
        }
        _ => Transport::Unknown,
    };
    let mut has_secrets = false;
    let mut env_keys = Vec::new();
    if let Some(env) = get("env").and_then(Value::as_object) {
        for (k, v) in env {
            env_keys.push(k.clone());
            if let Some(v) = v.as_str() {
                has_secrets |= looks_secret(k, v);
            }
        }
    }
    env_keys.sort();
    for headers_key in ["headers", "http_headers", "httpHeaders"] {
        if let Some(headers) = get(headers_key).and_then(Value::as_object) {
            for (k, v) in headers {
                if let Some(v) = v.as_str() {
                    has_secrets |= looks_secret(k, v);
                }
            }
        }
    }
    let enabled = !get("disabled").and_then(Value::as_bool).unwrap_or(false)
        && get("enabled").and_then(Value::as_bool).unwrap_or(true);
    McpServer {
        agent: place.agent.clone(),
        name: name.to_owned(),
        scope: place.scope,
        project: place.project.clone(),
        source: place.source.clone(),
        identity: transport.identity(),
        transport,
        enabled,
        env_keys,
        has_secrets,
    }
}

/// Every hook of a Claude-style `hooks` object: `{ "<Event>": [ { "matcher": …,
/// "hooks": [ { "type": "command", "command": …, "timeout": … } ] } ] }`. Cursor's
/// flatter shape (`{ "<event>": [ { "command": … } ] }`) is read by the same code.
/// Commands are redacted.
pub(super) fn hooks_from_json(hooks: &Value, place: &Place) -> Vec<Hook> {
    let mut out = Vec::new();
    let Some(events) = hooks.as_object() else {
        return out;
    };
    for (event, groups) in events {
        let Some(groups) = groups.as_array() else {
            continue;
        };
        for group in groups {
            let matcher = group
                .get("matcher")
                .and_then(Value::as_str)
                .filter(|m| !m.is_empty())
                .map(str::to_owned);
            match group.get("hooks").and_then(Value::as_array) {
                Some(inner) => {
                    for hook in inner {
                        out.push(hook_entry(event, matcher.clone(), hook, place));
                    }
                }
                None => out.push(hook_entry(event, matcher, group, place)),
            }
        }
    }
    out
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // non-negative, finite, rounded
fn hook_entry(event: &str, matcher: Option<String>, hook: &Value, place: &Place) -> Hook {
    let kind = hook
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("command")
        .to_owned();
    let command = hook
        .get("command")
        .and_then(Value::as_str)
        .map(redact_text)
        .or_else(|| hook.get("prompt").and_then(Value::as_str).map(redact_text));
    // Timeouts are written as whole seconds; a fractional one is read as a whole.
    let timeout_s = hook.get("timeout").and_then(|t| {
        t.as_u64().or_else(|| {
            t.as_f64()
                .filter(|f| f.is_finite() && *f >= 0.0)
                .map(|f| f.round() as u64)
        })
    });
    Hook {
        agent: place.agent.clone(),
        scope: place.scope,
        project: place.project.clone(),
        source: place.source.clone(),
        event: event.to_owned(),
        matcher,
        kind,
        command,
        timeout_s,
    }
}

/// A JSON array of strings (non-strings are skipped), or a lone string.
pub(super) fn str_list(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        Some(Value::String(s)) => vec![s.clone()],
        _ => Vec::new(),
    }
}

/// A scalar JSON value as text (`true`, `3`, the string itself); arrays and objects
/// as compact JSON.
pub(super) fn display_value(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place() -> Place {
        Place::new(
            Agent::ClaudeCode,
            Scope::User,
            None,
            PathBuf::from("/x/settings.json"),
        )
    }

    #[test]
    fn secrets_by_key_name_or_shape() {
        assert!(looks_secret("API_TOKEN", "abc"));
        assert!(looks_secret("Authorization", "Bearer x"));
        assert!(looks_secret("FIGMA_API_KEY", "x"));
        assert!(!looks_secret("API_TOKEN", "  "));
        assert!(!looks_secret("PATH", "/usr/bin"));
        assert!(looks_secret(
            "PATH",
            "sk-ant-api03-abcdefghijklmnopqrstuvwxyz"
        ));
    }

    #[test]
    fn mcp_entry_reads_stdio_and_remote_shapes() {
        let p = place();
        let stdio: Value = serde_json::json!({
            "command": "/usr/local/bin/npx",
            "args": ["-y", "@figma/mcp"],
            "env": { "FIGMA_API_KEY": "fig-1234", "HOME": "/u" }
        });
        let s = mcp_entry("figma", &stdio, &p);
        assert_eq!(
            s.transport,
            Transport::Stdio {
                command: "/usr/local/bin/npx".into(),
                args: vec!["-y".into(), "@figma/mcp".into()]
            }
        );
        assert_eq!(s.env_keys, vec!["FIGMA_API_KEY", "HOME"]);
        assert!(s.has_secrets);
        assert!(s.enabled);
        assert_eq!(s.identity, "npx -y @figma/mcp");

        let remote: Value = serde_json::json!({
            "type": "http",
            "url": "https://mcp.atlassian.com/v1/mcp",
            "headers": {},
            "disabled": true
        });
        let r = mcp_entry("atlassian", &remote, &p);
        assert_eq!(
            r.transport,
            Transport::Http {
                url: "https://mcp.atlassian.com/v1/mcp".into()
            }
        );
        assert!(!r.enabled);
        assert!(!r.has_secrets);

        let sse: Value = serde_json::json!({ "type": "sse", "url": "https://x/sse" });
        assert!(matches!(
            mcp_entry("s", &sse, &p).transport,
            Transport::Sse { .. }
        ));
        let none: Value = serde_json::json!({ "name": "?" });
        assert_eq!(mcp_entry("n", &none, &p).transport, Transport::Unknown);
    }

    #[test]
    fn gemini_url_means_sse_unless_http_url() {
        let p = Place::new(Agent::GeminiCli, Scope::User, None, PathBuf::from("/g"));
        let sse: Value = serde_json::json!({ "url": "https://x/sse" });
        assert!(matches!(
            mcp_entry("a", &sse, &p).transport,
            Transport::Sse { .. }
        ));
        let http: Value = serde_json::json!({ "httpUrl": "https://x/mcp" });
        assert!(matches!(
            mcp_entry("b", &http, &p).transport,
            Transport::Http { .. }
        ));
    }

    #[test]
    fn hooks_in_claude_and_cursor_shapes() {
        let p = place();
        let claude: Value = serde_json::json!({
            "PreToolUse": [
                { "matcher": "Bash", "hooks": [
                    { "type": "command", "command": "guard --token sk-abcdefghijklmnopqrstuvwxyz1234", "timeout": 30 },
                    { "type": "prompt", "prompt": "Is this safe?" }
                ] }
            ],
            "SessionStart": [ { "hooks": [ { "command": "echo hi" } ] } ]
        });
        let hooks = hooks_from_json(&claude, &p);
        assert_eq!(hooks.len(), 3);
        assert_eq!(hooks[0].event, "PreToolUse");
        assert_eq!(hooks[0].matcher.as_deref(), Some("Bash"));
        assert_eq!(hooks[0].kind, "command");
        assert!(!hooks[0].command.as_deref().unwrap().contains("sk-abcdef"));
        assert_eq!(hooks[0].timeout_s, Some(30));
        assert_eq!(hooks[1].kind, "prompt");
        assert_eq!(hooks[1].command.as_deref(), Some("Is this safe?"));
        assert_eq!(hooks[2].matcher, None);

        let cursor: Value = serde_json::json!({
            "beforeShellExecution": [ { "command": "./hooks/check.sh" } ]
        });
        let hooks = hooks_from_json(&cursor, &p);
        assert_eq!(hooks.len(), 1);
        assert_eq!(hooks[0].command.as_deref(), Some("./hooks/check.sh"));
    }

    fn parsed(jsonc: &str) -> Value {
        serde_json::from_str(&strip_jsonc(jsonc)).unwrap()
    }

    #[test]
    fn jsonc_comments_are_removed() {
        let v = parsed(
            r#"{
  // a line comment
  "a": 1, /* a block
  comment */ "b": [1, 2], // trailing
  /* leading */ "c": true
}"#,
        );
        assert_eq!(v["a"], 1);
        assert_eq!(v["b"], serde_json::json!([1, 2]));
        assert_eq!(v["c"], true);
        assert_eq!(strip_jsonc("{}"), "{}");
        // A block comment keeps its line breaks.
        assert_eq!(strip_jsonc("a/*\n\n*/b").matches('\n').count(), 2);
    }

    #[test]
    fn jsonc_comment_like_text_inside_strings_survives() {
        let v = parsed(
            r#"{
  "url": "https://example.com/a//b",
  "glob": "src/**/*.ts",
  "note": "/* not a comment */ and // not either",
  "quote": "she said \"// still a string\" and left", // real comment
  "k": "x" // done
}"#,
        );
        assert_eq!(v["url"], "https://example.com/a//b");
        assert_eq!(v["glob"], "src/**/*.ts");
        assert_eq!(v["note"], "/* not a comment */ and // not either");
        assert_eq!(v["quote"], "she said \"// still a string\" and left");
        assert_eq!(v["k"], "x");
    }

    #[test]
    fn jsonc_escaped_backslash_before_a_quote_ends_the_string() {
        // The string is `a\` (an escaped backslash), so the `//` after it is a comment.
        let v = parsed("{ \"a\": \"a\\\\\" // comment\n}");
        assert_eq!(v["a"], "a\\");
    }

    #[test]
    fn jsonc_trailing_commas_are_removed() {
        let v = parsed(
            r#"{
  "a": [1, 2, ],
  "b": { "c": "x,", "d": "y,]", },
  "e": [ { "f": 1, }, ],
}"#,
        );
        assert_eq!(v["a"], serde_json::json!([1, 2]));
        assert_eq!(v["b"]["c"], "x,");
        assert_eq!(v["b"]["d"], "y,]");
        assert_eq!(v["e"][0]["f"], 1);
        // A comma between values stays.
        assert_eq!(strip_jsonc("[1,2]"), "[1,2]");
        // A comma followed by a comment and a bracket is a trailing comma too.
        assert_eq!(parsed("[1, // last\n]"), serde_json::json!([1]));
    }

    #[test]
    fn jsonc_unterminated_comment_and_garbage_still_fail_to_parse() {
        assert!(serde_json::from_str::<Value>(&strip_jsonc("{ \"a\": 1 /* open")).is_err());
        assert!(serde_json::from_str::<Value>(&strip_jsonc("{ not json }")).is_err());
    }

    #[test]
    fn base_name_strips_directories() {
        assert_eq!(base_name("/usr/local/bin/npx"), "npx");
        assert_eq!(base_name(" node "), "node");
        assert_eq!(base_name(""), "");
    }
}
