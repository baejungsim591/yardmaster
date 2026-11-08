//! A vendor-neutral view of what was said in a session: the user's prompts, the
//! agent's replies, and the tools it called, in order.
//!
//! Used by History (first prompt, full-text [`search`](crate::search), Markdown
//! [`export`](crate::export)). Only the session's own transcript is read
//! ([`Session::transcript`]); subagent transcripts are model-to-model traffic and are
//! left out.
//!
//! Both vendors inject context into user messages that the user never typed. These are
//! dropped block by block ([`clean_prompt`]):
//!
//! - Claude Code: `isMeta`, `isCompactSummary`, `isVisibleInTranscriptOnly`, and
//!   sidechain lines; lines whose `origin.kind` is not `human`; command output
//!   (`<local-command-stdout>…`),
//!   `<task-notification>`, `<system-reminder>`, `[Request interrupted by user]`,
//!   and `[Image …]` placeholders. Tool results are not prompts.
//! - Codex: `<environment_context>`, `<user_instructions>`, `# AGENTS.md
//!   instructions …`, and other whole-block XML wrappers; IDE context (`# Context from
//!   my IDE setup:`) is reduced to its `## My request for Codex:` part.
//!
//! A Claude Code slash command (`<command-name>/review</command-name>
//! <command-args>…</command-args>`) is what the user typed, so it becomes the text
//! `/review …`. Reasoning and thinking blocks are never included.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::Value;
use yardmaster_core::Agent;

use crate::jsonl::for_each_line;
use crate::model::Session;
use crate::{Error, Result};

/// Longest first prompt kept on a [`Session`], in characters.
pub const FIRST_PROMPT_CHARS: usize = 240;

/// Longest tool-call detail kept, in characters.
const DETAIL_CHARS: usize = 200;

/// Who wrote a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Speaker {
    /// The person at the keyboard.
    User,
    /// The agent.
    Assistant,
}

/// One step of a conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Entry {
    /// A prompt or a reply.
    Message {
        /// Who wrote it.
        speaker: Speaker,
        /// The text, injected context removed.
        text: String,
        /// RFC 3339 timestamp as written by the vendor.
        at: Option<String>,
    },
    /// A tool the agent called.
    Tool {
        /// Tool name (`Bash`, `Edit`, `shell`, `apply_patch`, …).
        name: String,
        /// The most telling argument: a command, a file path, a URL.
        detail: Option<String>,
        /// RFC 3339 timestamp as written by the vendor.
        at: Option<String>,
    },
}

impl Entry {
    /// The text of a message, `None` for tool calls.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match self {
            Entry::Message { text, .. } => Some(text),
            Entry::Tool { .. } => None,
        }
    }
}

/// Every entry of `session`'s own transcript, in order.
///
/// # Errors
///
/// [`Error::Io`] when the transcript cannot be opened or read, [`Error::Database`] when
/// the session lives in a database (OpenCode) that cannot be queried.
pub fn read(session: &Session) -> Result<Vec<Entry>> {
    if let Some(db) = &session.store {
        return crate::opencode::entries(db, &session.id);
    }
    let Some(path) = session.transcript() else {
        return Ok(Vec::new());
    };
    read_file(&session.agent, path)
}

/// Every entry of one transcript file written by `agent`.
///
/// # Errors
///
/// [`Error::Io`] when the file cannot be opened or read.
pub fn read_file(agent: &Agent, path: &Path) -> Result<Vec<Entry>> {
    if *agent == Agent::GeminiCli {
        // Later records replace and rewind earlier ones: not one entry per line.
        return crate::gemini::entries(path);
    }
    let mut entries = Vec::new();
    for_each_line(path, |line| {
        parse_line(agent, line, &mut entries);
        true
    })
    .map_err(|source| Error::Io {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(entries)
}

/// Append the entries of one transcript line. Lines that are not JSON, or not a
/// message or tool call, add nothing.
pub(crate) fn parse_line(agent: &Agent, line: &[u8], out: &mut Vec<Entry>) {
    match agent {
        Agent::ClaudeCode => claude_line(line, out),
        Agent::Codex => codex_line(line, out),
        Agent::Cursor => crate::cursor::parse_line(line, out),
        Agent::Antigravity => crate::antigravity::parse_line(line, out),
        Agent::Pi => crate::pi::parse_line(line, out),
        Agent::QwenCode => crate::qwen::parse_line(line, out),
        Agent::KimiCode => crate::kimi::parse_line(line, out),
        _ => {}
    }
}

/// The user's prompt on this Claude Code line, if it carries one. A slash command
/// without arguments (`/clear`, `/model`) says nothing about the session and is not
/// a prompt here.
pub(crate) fn claude_prompt(line: &[u8]) -> Option<String> {
    let mut entries = Vec::new();
    claude_line(line, &mut entries);
    first_user_text(entries).filter(|t| !t.starts_with('/') || t.contains(char::is_whitespace))
}

/// The user's prompt in this Codex message item (a `response_item` payload or a
/// legacy bare item), if it carries one.
pub(crate) fn codex_prompt(item: &[u8]) -> Option<String> {
    let item = serde_json::from_slice::<Item>(item).ok()?;
    let mut entries = Vec::new();
    codex_item(item, None, &mut entries);
    first_user_text(entries)
}

fn first_user_text(entries: Vec<Entry>) -> Option<String> {
    entries.into_iter().find_map(|e| match e {
        Entry::Message {
            speaker: Speaker::User,
            text,
            ..
        } => Some(text),
        _ => None,
    })
}

/// Whitespace collapsed to single spaces and cut to `max` characters with an ellipsis.
#[must_use]
pub fn one_line(text: &str, max: usize) -> String {
    let mut out = String::new();
    for (i, word) in text.split_whitespace().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(word);
        if out.chars().count() > max {
            break;
        }
    }
    if out.chars().count() > max {
        out = out.chars().take(max.saturating_sub(1)).collect::<String>();
        out.truncate(out.trim_end().len());
        out.push('…');
    }
    out
}

/// Remove context the agent injected into a user text block. `None` when nothing the
/// user typed is left.
#[must_use]
pub fn clean_prompt(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Some(name) = tag_text(text, "command-name") {
        let name = name.trim();
        let args = tag_text(text, "command-args").map_or("", str::trim);
        let slash = if name.starts_with('/') { "" } else { "/" };
        let command = format!("{slash}{name} {args}");
        return Some(command.trim_end().to_owned()).filter(|c| c.len() > 1);
    }
    if let Some(rest) = text.strip_prefix("# Context from my IDE setup:") {
        let (_, request) = rest.split_once("## My request for Codex:")?;
        return clean_prompt(request);
    }
    let injected = text.starts_with("[Request interrupted by user")
        || text.starts_with("# AGENTS.md instructions")
        || (text.starts_with("[Image") && text.ends_with(']'))
        || is_wrapped(text);
    (!injected).then(|| text.to_owned())
}

/// The text between `<tag>` and `</tag>`, if both are present.
fn tag_text<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let start = text.find(&format!("<{tag}>"))? + tag.len() + 2;
    let len = text[start..].find(&format!("</{tag}>"))?;
    Some(&text[start..start + len])
}

/// True when the whole text is one or more XML-style blocks: it opens with `<tag>`
/// (or `<tag attr…>`) and closes with `</tag2>`. That is how both vendors wrap
/// injected context; a prompt the user typed rarely has this shape.
fn is_wrapped(text: &str) -> bool {
    fn is_tag_name(name: &str) -> bool {
        !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    }
    let Some(open) = text.strip_prefix('<') else {
        return false;
    };
    let Some(end) = open.find('>') else {
        return false;
    };
    let name = open[..end].split_whitespace().next().unwrap_or("");
    if !is_tag_name(name) || !text.ends_with('>') {
        return false;
    }
    text.rfind("</")
        .is_some_and(|i| is_tag_name(&text[i + 2..text.len() - 1]))
}

/// Text of a tool argument, cut to [`DETAIL_CHARS`].
fn detail(value: Option<&Value>) -> Option<String> {
    let text = match value? {
        Value::String(s) => s.clone(),
        // `["bash", "-lc", "cargo test"]` → the script itself.
        Value::Array(items) => {
            let parts: Vec<&str> = items.iter().filter_map(Value::as_str).collect();
            match parts.as_slice() {
                [shell, flag, script] if flag.starts_with('-') && !shell.is_empty() => {
                    (*script).to_owned()
                }
                _ => parts.join(" "),
            }
        }
        _ => return None,
    };
    let text = one_line(&text, DETAIL_CHARS);
    (!text.is_empty()).then_some(text)
}

/// The most telling argument of a tool call.
pub(crate) fn tool_detail(input: &Value) -> Option<String> {
    const KEYS: [&str; 16] = [
        "command",
        "cmd",
        "file_path",
        "filePath",
        "absolute_path",
        "path",
        "dir_path",
        "notebook_path",
        "pattern",
        "glob_pattern",
        "include",
        "target_directory",
        "url",
        "query",
        "description",
        "prompt",
    ];
    KEYS.iter().find_map(|k| detail(input.get(*k)))
}

/// File names in an `apply_patch` body (`*** Update File: src/main.rs`).
fn patch_files(patch: &str) -> Option<String> {
    let files: Vec<&str> = patch
        .lines()
        .filter_map(|l| {
            let l = l.strip_prefix("*** ")?;
            let (verb, file) = l.split_once(" File: ")?;
            matches!(verb, "Add" | "Update" | "Delete").then_some(file.trim())
        })
        .collect();
    (!files.is_empty()).then(|| one_line(&files.join(", "), DETAIL_CHARS))
}

/* --- Claude Code ------------------------------------------------------------------- */

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)] // mirrors the vendor's flags one to one
struct ClaudeLine {
    #[serde(rename = "type")]
    kind: Option<String>,
    timestamp: Option<String>,
    #[serde(default)]
    is_meta: bool,
    #[serde(default)]
    is_sidechain: bool,
    #[serde(default)]
    is_compact_summary: bool,
    #[serde(default)]
    is_visible_in_transcript_only: bool,
    origin: Option<Origin>,
    message: Option<ClaudeMessage>,
}

#[derive(Deserialize)]
struct Origin {
    kind: Option<String>,
}

#[derive(Deserialize)]
struct ClaudeMessage {
    content: Option<Content>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Content {
    Text(String),
    Blocks(Vec<ClaudeBlock>),
}

#[derive(Deserialize)]
struct ClaudeBlock {
    #[serde(rename = "type")]
    kind: Option<String>,
    text: Option<String>,
    name: Option<String>,
    input: Option<Value>,
}

fn claude_line(bytes: &[u8], out: &mut Vec<Entry>) {
    let Ok(line) = serde_json::from_slice::<ClaudeLine>(bytes) else {
        return;
    };
    let Some(content) = line.message.and_then(|m| m.content) else {
        return;
    };
    let at = line.timestamp;
    match line.kind.as_deref() {
        Some("user") => {
            let human = line
                .origin
                .as_ref()
                .is_none_or(|o| o.kind.as_deref().is_none_or(|k| k == "human"));
            if line.is_meta
                || line.is_sidechain
                || line.is_compact_summary
                || line.is_visible_in_transcript_only
                || !human
            {
                return;
            }
            let texts: Vec<String> = match content {
                Content::Text(text) => clean_prompt(&text).into_iter().collect(),
                Content::Blocks(blocks) => blocks
                    .into_iter()
                    .filter(|b| b.kind.as_deref() == Some("text"))
                    .filter_map(|b| b.text.as_deref().and_then(clean_prompt))
                    .collect(),
            };
            if !texts.is_empty() {
                out.push(Entry::Message {
                    speaker: Speaker::User,
                    text: texts.join("\n\n"),
                    at,
                });
            }
        }
        Some("assistant") => {
            let Content::Blocks(blocks) = content else {
                if let Content::Text(text) = content {
                    push_reply(out, &text, at);
                }
                return;
            };
            for block in blocks {
                match block.kind.as_deref() {
                    Some("text") => {
                        push_reply(out, block.text.as_deref().unwrap_or_default(), at.clone());
                    }
                    Some("tool_use") => out.push(Entry::Tool {
                        name: block.name.unwrap_or_else(|| "tool".to_owned()),
                        detail: block.input.as_ref().and_then(tool_detail),
                        at: at.clone(),
                    }),
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

fn push_reply(out: &mut Vec<Entry>, text: &str, at: Option<String>) {
    let text = text.trim();
    if !text.is_empty() {
        out.push(Entry::Message {
            speaker: Speaker::Assistant,
            text: text.to_owned(),
            at,
        });
    }
}

/* --- Codex ------------------------------------------------------------------------- */

#[derive(Deserialize)]
struct CodexLine<'a> {
    timestamp: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    #[serde(borrow)]
    payload: Option<&'a RawValue>,
}

/// A response item: a message, or one of the tool-call shapes.
#[derive(Deserialize)]
struct Item {
    #[serde(rename = "type")]
    kind: Option<String>,
    role: Option<String>,
    content: Option<Vec<CodexBlock>>,
    name: Option<String>,
    /// `function_call`: JSON arguments as a string.
    arguments: Option<String>,
    /// `custom_tool_call`: free-form input (an `apply_patch` body, …).
    input: Option<String>,
    /// `local_shell_call`.
    action: Option<Value>,
}

#[derive(Deserialize)]
struct CodexBlock {
    #[serde(rename = "type")]
    kind: Option<String>,
    text: Option<String>,
}

fn codex_line(bytes: &[u8], out: &mut Vec<Entry>) {
    let Ok(line) = serde_json::from_slice::<CodexLine<'_>>(bytes) else {
        return;
    };
    let item = match (line.kind.as_deref(), line.payload) {
        (Some("response_item"), Some(payload)) => serde_json::from_str::<Item>(payload.get()),
        // Legacy (≤ 0.4x): bare response items, one per line.
        (Some(_), None) => serde_json::from_slice::<Item>(bytes),
        _ => return,
    };
    if let Ok(item) = item {
        codex_item(item, line.timestamp, out);
    }
}

fn codex_item(item: Item, at: Option<String>, out: &mut Vec<Entry>) {
    match item.kind.as_deref() {
        Some("message") => {
            let speaker = match item.role.as_deref() {
                Some("user") => Speaker::User,
                Some("assistant") => Speaker::Assistant,
                _ => return, // developer and system messages are instructions
            };
            let texts: Vec<String> = item
                .content
                .unwrap_or_default()
                .into_iter()
                .filter(|b| matches!(b.kind.as_deref(), Some("input_text" | "output_text")))
                .filter_map(|b| {
                    let text = b.text?;
                    match speaker {
                        Speaker::User => clean_prompt(&text),
                        Speaker::Assistant => {
                            Some(text.trim().to_owned()).filter(|t| !t.is_empty())
                        }
                    }
                })
                .collect();
            if !texts.is_empty() {
                out.push(Entry::Message {
                    speaker,
                    text: texts.join("\n\n"),
                    at,
                });
            }
        }
        Some("function_call") => {
            let args = item
                .arguments
                .as_deref()
                .and_then(|a| serde_json::from_str::<Value>(a).ok());
            out.push(Entry::Tool {
                name: item.name.unwrap_or_else(|| "tool".to_owned()),
                detail: args.as_ref().and_then(tool_detail),
                at,
            });
        }
        Some("custom_tool_call") => {
            let input = item.input.unwrap_or_default();
            let detail = patch_files(&input).or_else(|| {
                let line = one_line(&input, DETAIL_CHARS);
                (!line.is_empty()).then_some(line)
            });
            out.push(Entry::Tool {
                name: item.name.unwrap_or_else(|| "tool".to_owned()),
                detail,
                at,
            });
        }
        Some("local_shell_call") => out.push(Entry::Tool {
            name: "shell".to_owned(),
            detail: item.action.as_ref().and_then(tool_detail),
            at,
        }),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(agent: &Agent, lines: &[&str]) -> Vec<Entry> {
        let mut out = Vec::new();
        for l in lines {
            parse_line(agent, l.as_bytes(), &mut out);
        }
        out
    }

    #[test]
    fn cleans_injected_context() {
        assert_eq!(
            clean_prompt("  fix the build  ").as_deref(),
            Some("fix the build")
        );
        assert_eq!(
            clean_prompt("<command-name>/clear</command-name>\n<command-message>clear</command-message>\n<command-args></command-args>").as_deref(),
            Some("/clear")
        );
        assert_eq!(
            clean_prompt("<command-message>review</command-message>\n<command-name>/review</command-name>\n            <command-args>the auth PR</command-args>").as_deref(),
            Some("/review the auth PR")
        );
        assert_eq!(claude_prompt(br#"{"type":"user","message":{"content":"<command-name>/clear</command-name><command-args></command-args>"}}"#), None);
        assert_eq!(
            claude_prompt(br#"{"type":"user","message":{"content":"<command-name>/pr-prep</command-name><command-args>login fix</command-args>"}}"#).as_deref(),
            Some("/pr-prep login fix")
        );
        assert_eq!(
            clean_prompt("<local-command-stdout>ok</local-command-stdout>"),
            None
        );
        assert_eq!(
            clean_prompt("<environment_context>\n  <cwd>/x</cwd>\n</environment_context>"),
            None
        );
        assert_eq!(
            clean_prompt("<task-notification id=\"1\">done</task-notification>"),
            None
        );
        assert_eq!(
            clean_prompt("# AGENTS.md instructions for /x\n\n<INSTRUCTIONS>…</INSTRUCTIONS>"),
            None
        );
        assert_eq!(
            clean_prompt("[Request interrupted by user for tool use]"),
            None
        );
        assert_eq!(clean_prompt("[Image #1]"), None);
        assert_eq!(
            clean_prompt("# Context from my IDE setup:\n\n## Open tabs:\n- a.rs\n\n## My request for Codex:\nrename foo").as_deref(),
            Some("rename foo")
        );
        assert_eq!(
            clean_prompt("# Context from my IDE setup:\n## Open tabs:\n- a.rs"),
            None
        );
        // A prompt that merely mentions a tag is kept.
        assert_eq!(
            clean_prompt("<div> is wrong here").as_deref(),
            Some("<div> is wrong here")
        );
        assert_eq!(
            clean_prompt("why does <b>x</b> fail?").as_deref(),
            Some("why does <b>x</b> fail?")
        );
    }

    #[test]
    fn reads_claude_lines() {
        let out = entries(
            &Agent::ClaudeCode,
            &[
                r#"{"type":"user","message":{"role":"user","content":"Add a health check"},"timestamp":"t1"}"#,
                r#"{"type":"user","isMeta":true,"message":{"content":"<system-reminder>x</system-reminder>"}}"#,
                r#"{"type":"user","origin":{"kind":"task-notification"},"message":{"content":"Background task done"}}"#,
                r#"{"type":"assistant","message":{"content":[{"type":"thinking","thinking":"hmm"},{"type":"text","text":"On it."},{"type":"tool_use","name":"Bash","input":{"command":"cargo test","description":"run tests"}}]},"timestamp":"t2"}"#,
                r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"x","content":"ok"}]}}"#,
                r#"{"type":"user","message":{"content":[{"type":"text","text":"<ide_opened_file>a.rs</ide_opened_file>"},{"type":"text","text":"Now a test"}]},"origin":{"kind":"human"}}"#,
                r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Edit","input":{"file_path":"/x/src/main.rs","old_string":"a"}}]}}"#,
                "not json",
            ],
        );
        assert_eq!(
            out,
            vec![
                Entry::Message {
                    speaker: Speaker::User,
                    text: "Add a health check".into(),
                    at: Some("t1".into())
                },
                Entry::Message {
                    speaker: Speaker::Assistant,
                    text: "On it.".into(),
                    at: Some("t2".into())
                },
                Entry::Tool {
                    name: "Bash".into(),
                    detail: Some("cargo test".into()),
                    at: Some("t2".into())
                },
                Entry::Message {
                    speaker: Speaker::User,
                    text: "Now a test".into(),
                    at: None
                },
                Entry::Tool {
                    name: "Edit".into(),
                    detail: Some("/x/src/main.rs".into()),
                    at: None
                },
            ]
        );
    }

    #[test]
    fn reads_codex_lines_current_and_legacy() {
        let out = entries(
            &Agent::Codex,
            &[
                r#"{"timestamp":"t0","type":"session_meta","payload":{"id":"x"}}"#,
                r#"{"timestamp":"t1","type":"response_item","payload":{"type":"message","role":"developer","content":[{"type":"input_text","text":"rules"}]}}"#,
                r#"{"timestamp":"t1","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context><cwd>/x</cwd></environment_context>"}]}}"#,
                r#"{"timestamp":"t2","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Fix the login page"}]}}"#,
                r#"{"timestamp":"t3","type":"response_item","payload":{"type":"reasoning","summary":[]}}"#,
                r#"{"timestamp":"t3","type":"response_item","payload":{"type":"function_call","name":"shell","arguments":"{\"command\":[\"bash\",\"-lc\",\"npm test\"]}"}}"#,
                r#"{"timestamp":"t4","type":"response_item","payload":{"type":"custom_tool_call","name":"apply_patch","input":"*** Begin Patch\n*** Update File: src/login.tsx\n@@\n*** End Patch"}}"#,
                r#"{"timestamp":"t5","type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Fixed."}]}}"#,
                r#"{"timestamp":"t5","type":"event_msg","payload":{"type":"agent_message","message":"Fixed."}}"#,
                r#"{"type":"message","role":"user","content":[{"type":"input_text","text":"legacy prompt"}]}"#,
            ],
        );
        let texts: Vec<String> = out
            .iter()
            .map(|e| match e {
                Entry::Message { speaker, text, .. } => format!("{speaker:?}: {text}"),
                Entry::Tool { name, detail, .. } => {
                    format!("{name}: {}", detail.as_deref().unwrap_or(""))
                }
            })
            .collect();
        assert_eq!(
            texts,
            vec![
                "User: Fix the login page",
                "shell: npm test",
                "apply_patch: src/login.tsx",
                "Assistant: Fixed.",
                "User: legacy prompt",
            ]
        );
        assert_eq!(
            codex_prompt(br#"{"type":"message","role":"user","content":[{"type":"input_text","text":"hi"}]}"#).as_deref(),
            Some("hi")
        );
    }

    #[test]
    fn one_line_collapses_and_cuts() {
        assert_eq!(one_line("  a\n\n b\tc ", 10), "a b c");
        assert_eq!(one_line("abcdef ghijkl", 8), "abcdef…");
        assert_eq!(one_line("şşşşşşşşşş", 4), "şşş…");
    }
}
