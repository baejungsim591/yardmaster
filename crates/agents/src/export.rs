//! Markdown export of one session: a header with where and when it ran, then the
//! prompts, replies, and one line per tool call, in order (see
//! [`transcript`](crate::transcript) for what is left out).
//!
//! Transcripts contain secrets. With [`ExportOptions::redact`] (the default in every
//! client) all text goes through `yardmaster_core::redact::redact_text`, a best-effort
//! filter; the export says so in its header.

use std::fmt::Write as _;

use yardmaster_core::redact::redact_text;
use yardmaster_core::Agent;

use crate::model::Session;
use crate::transcript::{self, one_line, Entry, Speaker};
use crate::Result;

/// How to render an export.
#[derive(Debug, Clone, Copy)]
pub struct ExportOptions {
    /// Mask secrets in all text (`API_KEY=…`, `--token …`, `sk-…`, URL passwords).
    pub redact: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self { redact: true }
    }
}

/// Read `session`'s transcript and render it as Markdown.
///
/// # Errors
///
/// [`crate::Error::Io`] when the transcript cannot be read.
pub fn session_markdown(session: &Session, options: ExportOptions) -> Result<String> {
    let entries = transcript::read(session)?;
    Ok(markdown(session, &entries, options))
}

/// Render already-read entries as Markdown.
#[must_use]
pub fn markdown(session: &Session, entries: &[Entry], options: ExportOptions) -> String {
    let clean = |text: &str| {
        if options.redact {
            redact_text(text)
        } else {
            text.to_owned()
        }
    };
    let agent = session.agent.label();
    let title = session
        .title
        .as_deref()
        .or(session.first_prompt.as_deref())
        .map_or_else(|| "Untitled session".to_owned(), |t| one_line(t, 100));

    let mut out = String::new();
    let _ = writeln!(out, "# {}\n", clean(&title));
    let mut facts: Vec<(&str, String)> = vec![(
        "Agent",
        match &session.agent_version {
            Some(v) => format!("{agent} {v}"),
            None => agent.clone(),
        },
    )];
    if let Some(cwd) = &session.cwd {
        facts.push(("Folder", code(&cwd.display().to_string())));
    }
    if let Some(branch) = &session.git_branch {
        facts.push(("Branch", code(branch)));
    }
    if let Some(start) = &session.started_at {
        facts.push(("Started", timestamp(start)));
    }
    if let Some(last) = &session.last_activity_at {
        facts.push(("Last activity", timestamp(last)));
    }
    if !session.models.is_empty() {
        facts.push(("Models", session.models.join(", ")));
    }
    facts.push(("Session", code(&session.id)));
    if let Some(resume) = resume_command(session) {
        facts.push(("Resume", code(&resume)));
    }
    for (name, value) in facts {
        let _ = writeln!(out, "- **{name}:** {}", clean(&value));
    }
    if session.subagents > 0 {
        let _ = writeln!(out, "- **Subagents:** {} (not included)", session.subagents);
    }
    let _ = writeln!(
        out,
        "\n_Exported by yardmaster. {}Tool output, reasoning, and injected context are not included._",
        if options.redact {
            "Secrets in common formats are masked as `***`; check before sharing. "
        } else {
            "Not redacted: this may contain secrets. "
        }
    );

    let mut last_speaker: Option<Speaker> = None;
    let mut in_tools = false;
    for entry in entries {
        match entry {
            Entry::Message { speaker, text, at } => {
                // An agent's reply after its own tool calls stays under one heading.
                if *speaker == Speaker::Assistant && last_speaker == Some(Speaker::Assistant) {
                    let _ = write!(out, "\n{}\n", clean(text).trim_end());
                    in_tools = false;
                    continue;
                }
                let who = match speaker {
                    Speaker::User => "You".to_owned(),
                    Speaker::Assistant => agent.clone(),
                };
                let when = at
                    .as_deref()
                    .map(|t| format!(" · {}", timestamp(t)))
                    .unwrap_or_default();
                let _ = write!(out, "\n## {who}{when}\n\n{}\n", clean(text).trim_end());
                last_speaker = Some(*speaker);
                in_tools = false;
            }
            Entry::Tool { name, detail, .. } => {
                if !in_tools {
                    if last_speaker != Some(Speaker::Assistant) {
                        let _ = write!(out, "\n## {agent}\n");
                        last_speaker = Some(Speaker::Assistant);
                    }
                    out.push('\n');
                    in_tools = true;
                }
                match detail {
                    Some(d) => {
                        let _ = writeln!(out, "- {name}: {}", code(&clean(d)));
                    }
                    None => {
                        let _ = writeln!(out, "- {name}");
                    }
                }
            }
        }
    }
    out
}

/// `claude --resume <id>` / `codex resume <id>` / `gemini --resume <id>` /
/// `opencode --session <id>` / `pi --session <id>` / `qwen --resume <id>` /
/// `kimi --session <id>`, prefixed with `cd <folder> &&` when the folder is known
/// (most agents look sessions up by folder). `None` for subagents and for agents
/// without a resume command (Cursor, Antigravity).
#[must_use]
pub fn resume_command(session: &Session) -> Option<String> {
    if session.subagent || session.id.is_empty() {
        return None;
    }
    let command = match session.agent {
        Agent::ClaudeCode => format!("claude --resume {}", session.id),
        Agent::Codex => format!("codex resume {}", session.id),
        Agent::GeminiCli => format!("gemini --resume {}", session.id),
        Agent::OpenCode => format!("opencode --session {}", session.id),
        Agent::Pi => format!("pi --session {}", session.id),
        Agent::QwenCode => format!("qwen --resume {}", session.id),
        Agent::KimiCode => format!("kimi --session {}", session.id),
        _ => return None,
    };
    Some(match &session.cwd {
        Some(cwd) => format!(
            "cd {} && {command}",
            shell_quote(&cwd.display().to_string())
        ),
        None => command,
    })
}

/// Quote for POSIX shells (and PowerShell, which accepts single quotes too) when the
/// path needs it.
fn shell_quote(text: &str) -> String {
    let safe = text
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"/._-~:\\".contains(&b));
    if safe && !text.is_empty() {
        text.to_owned()
    } else {
        format!("'{}'", text.replace('\'', r"'\''"))
    }
}

/// Inline code that survives backticks inside the text.
fn code(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    if longest == 0 {
        format!("`{text}`")
    } else {
        format!("{fence} {text} {fence}")
    }
}

/// `2026-09-30T10:00:05.123Z` → `2026-09-30 10:00 UTC`; anything else as written.
fn timestamp(ts: &str) -> String {
    let utc = ts.ends_with('Z');
    match (ts.get(..10), ts.get(11..16)) {
        (Some(date), Some(time)) if ts.as_bytes().get(10) == Some(&b'T') => {
            format!("{date} {time}{}", if utc { " UTC" } else { "" })
        }
        _ => ts.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn demo() -> Session {
        let mut s = Session::new(
            Agent::ClaudeCode,
            "abc-123".into(),
            PathBuf::from("/x.jsonl"),
        );
        s.title = Some("Health endpoint".into());
        s.cwd = Some(PathBuf::from("/Users/me/my app"));
        s.git_branch = Some("main".into());
        s.agent_version = Some("2.1.0".into());
        s.started_at = Some("2026-09-30T10:00:00.000Z".into());
        s
    }

    #[test]
    fn renders_header_messages_and_tools() {
        let entries = vec![
            Entry::Message {
                speaker: Speaker::User,
                text: "Add it. API_KEY=hunter2".into(),
                at: Some("2026-09-30T10:00:00.000Z".into()),
            },
            Entry::Tool {
                name: "Bash".into(),
                detail: Some("ls `pwd`".into()),
                at: None,
            },
            Entry::Message {
                speaker: Speaker::Assistant,
                text: "Done.".into(),
                at: None,
            },
            Entry::Tool {
                name: "Edit".into(),
                detail: None,
                at: None,
            },
        ];
        let md = markdown(&demo(), &entries, ExportOptions::default());
        assert!(
            md.starts_with("# Health endpoint\n\n- **Agent:** Claude Code 2.1.0\n"),
            "{md}"
        );
        assert!(md.contains("- **Folder:** `/Users/me/my app`\n"));
        assert!(md.contains("- **Started:** 2026-09-30 10:00 UTC\n"));
        assert!(md.contains("- **Resume:** `cd '/Users/me/my app' && claude --resume abc-123`\n"));
        assert!(md.contains("\n## You · 2026-09-30 10:00 UTC\n\nAdd it. API_KEY=***\n"));
        assert!(md.contains("\n## Claude Code\n\n- Bash: `` ls `pwd` ``\n"));
        assert!(
            md.contains("- Bash: `` ls `pwd` ``\n\nDone.\n\n- Edit\n"),
            "{md}"
        );
        assert_eq!(md.matches("## Claude Code").count(), 1);
        assert!(!md.contains("hunter2"));
        let raw = markdown(&demo(), &entries, ExportOptions { redact: false });
        assert!(raw.contains("hunter2"));
        assert!(raw.contains("Not redacted"));
    }

    #[test]
    fn resume_quotes_only_when_needed() {
        let mut s = demo();
        s.cwd = Some(PathBuf::from("/Users/me/app"));
        assert_eq!(
            resume_command(&s).as_deref(),
            Some("cd /Users/me/app && claude --resume abc-123")
        );
        s.cwd = Some(PathBuf::from("/tmp/it's"));
        assert_eq!(
            resume_command(&s).as_deref(),
            Some(r"cd '/tmp/it'\''s' && claude --resume abc-123")
        );
        s.cwd = None;
        s.agent = Agent::Codex;
        assert_eq!(resume_command(&s).as_deref(), Some("codex resume abc-123"));
        s.subagent = true;
        assert_eq!(resume_command(&s), None);
    }
}
