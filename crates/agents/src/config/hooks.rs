//! Hooks in plain words, and what a hook command does that deserves a look.
//!
//! Read-only: Yardmaster never edits a hook. [`when_label`] says when a hook runs
//! ("before every shell command"), [`hook_flags`] lists quiet warnings computed from
//! the command text alone (network, writes outside the project, every tool call, a
//! script that is not there). The same command reading backs the hook findings in
//! `findings.rs`.

use std::path::{Path, PathBuf};

use serde::Serialize;

use super::Hook;
use crate::hygiene::audit;

/// What kind of quiet warning a hook carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HookFlagKind {
    /// Deletes recursively (`rm -rf`) or drops data.
    Destructive,
    /// Pipes a download into a shell.
    PipeToShell,
    /// Talks to the network (`curl`, `wget`, `nc`, `ssh`, `scp`, a URL, …).
    Network,
    /// Writes to, moves, or removes files outside its project (or, for a user hook,
    /// outside temporary and agent folders).
    WritesOutside,
    /// Runs on every tool call (a tool event with no matcher or a match-all one).
    EveryToolCall,
    /// Runs a script file that does not exist.
    MissingScript,
}

impl HookFlagKind {
    /// A short name: `deletes recursively`, `network`, `writes outside`, …
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Destructive => "deletes recursively",
            Self::PipeToShell => "pipes a download into a shell",
            Self::Network => "network",
            Self::WritesOutside => "writes outside",
            Self::EveryToolCall => "every tool call",
            Self::MissingScript => "missing script",
        }
    }
}

/// One quiet warning about a hook, with the reason in plain words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HookFlag {
    /// The kind.
    pub kind: HookFlagKind,
    /// Why, e.g. "talks to the network (curl)".
    pub reason: String,
}

/// When a hook runs, in plain words: "before every shell command", "when a session
/// ends", "after every Edit or Write call". Unknown events read "on {event}".
#[must_use]
pub fn when_label(event: &str, matcher: Option<&str>) -> String {
    let narrow = narrow_matcher(matcher);
    let with_matcher = |text: &str| match narrow {
        Some(m) => format!("{text} ({m})"),
        None => text.to_owned(),
    };
    match event {
        "PreToolUse" | "BeforeTool" | "preToolUse" => format!("before {}", tool_phrase(narrow)),
        "PostToolUse" | "AfterTool" | "postToolUse" => format!("after {}", tool_phrase(narrow)),
        "PostToolUseFailure" => match narrow {
            None => "after a tool call fails".to_owned(),
            Some(_) => format!("after {} fails", tool_phrase(narrow)),
        },
        "PermissionRequest" => with_matcher("when the agent asks for permission"),
        "UserPromptSubmit" | "BeforeAgent" | "beforeSubmitPrompt" | "userPromptSubmitted" => {
            "when you send a prompt".to_owned()
        }
        "Stop" | "AfterAgent" | "stop" => "when the agent finishes a reply".to_owned(),
        "SubagentStart" => with_matcher("when a subagent starts"),
        "SubagentStop" | "subagentStop" => with_matcher("when a subagent finishes"),
        "Notification" | "notification" => with_matcher("when the agent sends a notification"),
        "PreCompact" | "PreCompress" | "preCompact" => {
            with_matcher("before the conversation is compacted")
        }
        "SessionStart" | "sessionStart" => match narrow {
            Some("startup") => "when a new session starts".to_owned(),
            Some("resume") => "when a session is resumed".to_owned(),
            Some("clear") => "when a session is cleared".to_owned(),
            Some("compact") => "when a session restarts after compaction".to_owned(),
            _ => with_matcher("when a session starts"),
        },
        "SessionEnd" | "sessionEnd" => with_matcher("when a session ends"),
        "BeforeModel" => "before every model request".to_owned(),
        "AfterModel" => "after every model response".to_owned(),
        "BeforeToolSelection" => "before the model picks a tool".to_owned(),
        "beforeShellExecution" => "before every shell command".to_owned(),
        "afterShellExecution" => "after every shell command".to_owned(),
        "beforeMCPExecution" => "before every MCP tool call".to_owned(),
        "afterMCPExecution" => "after every MCP tool call".to_owned(),
        "beforeReadFile" => "before the agent reads a file".to_owned(),
        "afterFileEdit" => "after the agent edits a file".to_owned(),
        "afterAgentResponse" => "after every reply".to_owned(),
        "afterAgentThought" => "after every thinking step".to_owned(),
        "beforeTabFileRead" => "before Tab reads a file".to_owned(),
        "afterTabFileEdit" => "after Tab edits a file".to_owned(),
        other => with_matcher(&format!("on {other}")),
    }
}

/// The events that run around a tool call and take a tool matcher.
fn is_tool_event(event: &str) -> bool {
    matches!(
        event,
        "PreToolUse"
            | "PostToolUse"
            | "PostToolUseFailure"
            | "BeforeTool"
            | "AfterTool"
            | "preToolUse"
            | "postToolUse"
    )
}

/// The matcher, unless it matches everything (absent, empty, `*`, `.*`).
fn narrow_matcher(matcher: Option<&str>) -> Option<&str> {
    matcher
        .map(str::trim)
        .filter(|m| !matches!(*m, "" | "*" | ".*" | ".+"))
}

/// The tool names that mean "the shell" across vendors.
fn is_shell_tool(name: &str) -> bool {
    matches!(
        name,
        "Bash" | "bash" | "Shell" | "shell" | "run_shell_command" | "local_shell" | "exec_command"
    )
}

/// "every tool call", "every shell command", "every Edit or Write call", or "tool
/// calls matching {regex}".
fn tool_phrase(matcher: Option<&str>) -> String {
    let Some(m) = matcher else {
        return "every tool call".to_owned();
    };
    let names: Vec<&str> = m.split('|').map(str::trim).collect();
    let plain = names
        .iter()
        .all(|n| !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || c == '_'));
    if !plain {
        return format!("tool calls matching {m}");
    }
    if names.iter().all(|n| is_shell_tool(n)) {
        return "every shell command".to_owned();
    }
    let list = match names.as_slice() {
        [one] => (*one).to_owned(),
        [init @ .., last] => format!("{} or {last}", init.join(", ")),
        [] => return "every tool call".to_owned(),
    };
    format!("every {list} call")
}

/// A hook that runs on every tool call: a tool event with no matcher or a
/// match-all one.
#[must_use]
pub fn runs_on_every_tool_call(event: &str, matcher: Option<&str>) -> bool {
    is_tool_event(event) && narrow_matcher(matcher).is_none()
}

/// The quiet warnings for `hook`, from its event, matcher, and command text alone.
/// `home` expands `~/` and `$HOME/`; `exists` says whether a script path is there
/// (tests pass a fake). Pure apart from what `exists` does.
#[must_use]
pub fn hook_flags(
    hook: &Hook,
    home: Option<&Path>,
    exists: &dyn Fn(&Path) -> bool,
) -> Vec<HookFlag> {
    let mut out = Vec::new();
    let flag = |kind, reason: String| HookFlag { kind, reason };
    if runs_on_every_tool_call(&hook.event, hook.matcher.as_deref()) {
        let when = if hook.event.starts_with("Post")
            || hook.event.starts_with("post")
            || hook.event.starts_with("After")
        {
            "after"
        } else {
            "before"
        };
        out.push(flag(
            HookFlagKind::EveryToolCall,
            format!("runs {when} every tool call, so its run time adds to each one"),
        ));
    }
    let Some(command) = hook.command.as_deref().filter(|_| hook.kind == "command") else {
        return out;
    };
    let project = hook.project.as_deref();
    let project_text = project.map(|p| p.to_string_lossy());
    let risks = command_risks_in(command, project_text.as_deref(), home);
    if risks.destructive {
        out.push(flag(
            HookFlagKind::Destructive,
            "deletes recursively (rm -rf)".to_owned(),
        ));
    }
    if risks.pipe_to_shell {
        out.push(flag(
            HookFlagKind::PipeToShell,
            "pipes a download into a shell".to_owned(),
        ));
    }
    if !risks.network_programs.is_empty() {
        out.push(flag(
            HookFlagKind::Network,
            format!(
                "talks to the network ({})",
                risks.network_programs.join(", ")
            ),
        ));
    }
    if !risks.outside_targets.is_empty() {
        let shown: Vec<String> = risks
            .outside_targets
            .iter()
            .take(2)
            .map(|t| tilde(t, home))
            .collect();
        let more = risks.outside_targets.len().saturating_sub(2);
        let list = if more > 0 {
            format!("{} and {more} more", shown.join(", "))
        } else {
            shown.join(", ")
        };
        let place = if project.is_some() {
            "outside its project"
        } else {
            "outside temporary and agent folders"
        };
        out.push(flag(
            HookFlagKind::WritesOutside,
            format!("changes {list}, {place}"),
        ));
    }
    for (written, path) in script_paths(command, project, home) {
        if !exists(&path) {
            out.push(flag(
                HookFlagKind::MissingScript,
                format!("runs {written}, which is not there"),
            ));
        }
    }
    out
}

/// [`hook_flags`] against this machine: the real home directory and the real files.
#[must_use]
pub fn flags_on_disk(hook: &Hook) -> Vec<HookFlag> {
    let home = crate::paths::home();
    hook_flags(hook, home.as_deref(), &|p: &Path| p.exists())
}

/// `path` with the home directory shown as `~`.
fn tilde(path: &str, home: Option<&Path>) -> String {
    let Some(home) = home else {
        return path.to_owned();
    };
    let home = home.to_string_lossy();
    match path.strip_prefix(home.as_ref()) {
        Some(rest) if rest.starts_with('/') || rest.starts_with('\\') => {
            format!("~{}", rest.replace('\\', "/"))
        }
        Some("") => "~".to_owned(),
        _ => path.to_owned(),
    }
}

/// What a hook command does that deserves a look.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct CommandRisks {
    /// Deletes recursively or drops data.
    pub destructive: bool,
    /// Pipes a download into a shell.
    pub pipe_to_shell: bool,
    /// The programs that talk to the network (`curl`, `a URL`), deduplicated.
    pub network_programs: Vec<String>,
    /// The absolute paths it changes outside its project, deduplicated.
    pub outside_targets: Vec<String>,
}

impl CommandRisks {
    pub(super) fn network(&self) -> bool {
        !self.network_programs.is_empty()
    }

    pub(super) fn writes_outside(&self) -> bool {
        !self.outside_targets.is_empty()
    }
}

/// The risks of a hook `command` on this machine (the real home directory).
pub(super) fn command_risks(command: &str, project: Option<&str>) -> CommandRisks {
    let home = crate::paths::home();
    command_risks_in(command, project, home.as_deref())
}

/// The risks of a hook `command`, from the same helpers the session audit uses
/// (`crate::hygiene::audit`). `project` is the folder a project hook runs in; a user
/// hook has none, so any absolute path it changes outside temporary and agent
/// folders counts as outside.
fn command_risks_in(command: &str, project: Option<&str>, home: Option<&Path>) -> CommandRisks {
    let parts = split_parts(command);
    let lower: Vec<String> = parts.iter().map(|p| p.to_lowercase()).collect();
    let text = lower.join(" ; ");
    // A user-level hook has no project: a folder no real path is inside.
    let cwd = project.unwrap_or("<no project folder>");
    let mut network_programs: Vec<String> = Vec::new();
    for part in lower.iter().filter(|p| audit::network(p)) {
        let program = program_words(part)
            .first()
            .map_or("a URL", |w| *w)
            .to_owned();
        let program = if is_network_program(&program) {
            program
        } else {
            "a URL".to_owned()
        };
        if !network_programs.contains(&program) {
            network_programs.push(program);
        }
    }
    let mut outside_targets: Vec<String> = Vec::new();
    for target in parts.iter().flat_map(|p| write_targets(p, home)) {
        if audit::outside_project(&target, Some(cwd)) && !outside_targets.contains(&target) {
            outside_targets.push(target);
        }
    }
    CommandRisks {
        destructive: audit::destructive(&text, &lower),
        pipe_to_shell: audit::pipe_to_shell(&lower),
        network_programs,
        outside_targets,
    }
}

fn is_network_program(word: &str) -> bool {
    matches!(
        word,
        "curl" | "wget" | "ssh" | "nc" | "ncat" | "telnet" | "ftp" | "scp" | "rsync"
    )
}

/// The command split into the parts a shell runs one after another or pipes
/// together (`;`, `&&`, `||`, `|`, newlines), as written. Quoting is not understood,
/// which errs towards flagging.
fn raw_parts(command: &str) -> Vec<String> {
    command
        .replace("&&", ";")
        .replace(['|', '\n'], ";")
        .split(';')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

/// [`raw_parts`], each with its program's directory dropped (`/bin/rm` is `rm`) so
/// the audit helpers, which match program names, see it.
fn split_parts(command: &str) -> Vec<String> {
    raw_parts(command).iter().map(|p| bare_program(p)).collect()
}

/// `part` with the directory of its first word dropped (`/usr/bin/curl x` is
/// `curl x`); an assignment (`A=/x cmd`) is left as written.
fn bare_program(part: &str) -> String {
    let (first, rest) = part.split_once(char::is_whitespace).unwrap_or((part, ""));
    if first.contains('/') && !first.contains('=') {
        let base = first.rsplit('/').next().unwrap_or(first);
        format!("{base} {rest}").trim_end().to_owned()
    } else {
        part.to_owned()
    }
}

/// A `NAME=value` shell assignment.
fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty()
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !name.starts_with(|c: char| c.is_ascii_digit())
    })
}

/// The words of one part from its program on: without a leading `sudo`/`doas` (and
/// its flags), `env`, `nohup`, `time`, `exec`, `command`, or `NAME=value`.
fn program_words(part: &str) -> Vec<&str> {
    let words: Vec<&str> = part.split_whitespace().collect();
    let mut skip = 0;
    while let Some(&word) = words.get(skip) {
        match word {
            "sudo" | "doas" => {
                skip += 1;
                while words.get(skip).is_some_and(|w| w.starts_with('-')) {
                    skip += 1;
                }
            }
            "env" | "nohup" | "time" | "exec" | "command" => skip += 1,
            w if is_assignment(w) => skip += 1,
            _ => break,
        }
    }
    words[skip..].to_vec()
}

/// Paths a part writes to, moves to, or removes: the targets of `>`, `>>`, `2>`,
/// `&>` redirections, the files after `tee`, every file `rm` names, and the
/// destination of `cp` and `mv`. `~/` and `$HOME/` are expanded with `home`.
fn write_targets(part: &str, home: Option<&Path>) -> Vec<String> {
    let words: Vec<&str> = part.split_whitespace().collect();
    let mut targets: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let word = words[i];
        if let Some(pos) = word.find('>') {
            let rest = word[pos..].trim_start_matches('>');
            if rest.starts_with('&') {
                // `2>&1`: a file descriptor, not a file.
            } else if rest.is_empty() {
                targets.extend(words.get(i + 1));
                i += 1;
            } else {
                targets.push(rest);
            }
        } else if word == "tee" {
            targets.extend(
                words[i + 1..]
                    .iter()
                    .take_while(|w| !w.contains('>'))
                    .filter(|w| !w.starts_with('-')),
            );
        }
        i += 1;
    }
    let program = program_words(part);
    if let Some((&first, args)) = program.split_first() {
        let name = first.rsplit('/').next().unwrap_or(first);
        let operands: Vec<&str> = args
            .iter()
            .take_while(|w| !w.contains('>'))
            .filter(|w| !w.starts_with('-'))
            .copied()
            .collect();
        match name {
            "rm" | "rmdir" | "unlink" => targets.extend(operands),
            "cp" | "mv" | "ln" | "install" if operands.len() >= 2 => {
                targets.extend(operands.last());
            }
            _ => {}
        }
    }
    targets
        .into_iter()
        .map(|t| t.trim_matches(['"', '\'']))
        .filter(|t| !t.starts_with("/dev/"))
        .map(|t| expand_home(t, home))
        .collect()
}

/// `~/x`, `$HOME/x`, `${HOME}/x` under `home`; anything else as written.
fn expand_home(path: &str, home: Option<&Path>) -> String {
    let rest = ["~/", "$HOME/", "${HOME}/"]
        .iter()
        .find_map(|p| path.strip_prefix(p));
    match (rest, home) {
        (Some(rest), Some(home)) => home.join(rest).to_string_lossy().into_owned(),
        _ => path.to_owned(),
    }
}

/// Interpreters whose first non-option argument is the script they run.
fn is_interpreter(name: &str) -> bool {
    matches!(
        name,
        "bash"
            | "sh"
            | "zsh"
            | "fish"
            | "node"
            | "python"
            | "python3"
            | "deno"
            | "bun"
            | "ruby"
            | "perl"
            | "tsx"
            | "ts-node"
            | "pwsh"
            | "powershell"
    )
}

/// Script files a command runs, as written and resolved: the program itself when it
/// is a path, or the script an interpreter is given (`bash ~/x.sh`, `node
/// ./hook.js`). `~/`, `$HOME/`, and (for a project hook) `$CLAUDE_PROJECT_DIR/` and
/// `$GEMINI_PROJECT_DIR/` are expanded; a relative path is read against the project
/// only for a project hook and only before any `cd`; other variables are skipped.
fn script_paths(
    command: &str,
    project: Option<&Path>,
    home: Option<&Path>,
) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    let mut moved = false;
    for part in raw_parts(command) {
        let words = program_words(&part);
        let Some((&first, args)) = words.split_first() else {
            continue;
        };
        let name = first.rsplit('/').next().unwrap_or(first);
        if name == "cd" || name == "pushd" {
            moved = true;
            continue;
        }
        let candidate = if is_interpreter(name) {
            if args
                .iter()
                .any(|a| matches!(*a, "-c" | "-e" | "--eval" | "-Command" | "-m"))
            {
                continue;
            }
            let mut rest = args.iter().filter(|a| !a.starts_with('-'));
            let mut next = rest.next();
            if matches!(name, "deno" | "bun") && next.is_some_and(|w| *w == "run") {
                next = rest.next();
            }
            match next {
                Some(word) => *word,
                None => continue,
            }
        } else {
            first
        };
        let written = candidate.replace(['"', '\''], "");
        if let Some(path) = resolve_script(&written, project, home, moved) {
            if !out.iter().any(|(_, p)| *p == path) {
                out.push((written, path));
            }
        }
    }
    out
}

/// Where a script word points, when that can be told from the text alone.
fn resolve_script(
    word: &str,
    project: Option<&Path>,
    home: Option<&Path>,
    moved: bool,
) -> Option<PathBuf> {
    if word.is_empty()
        || word.contains(['*', '?', '`', '%'])
        || word.contains("$(")
        || !(word.contains('/') || word.contains('\\'))
    {
        return None;
    }
    for prefix in ["~/", "$HOME/", "${HOME}/"] {
        if let Some(rest) = word.strip_prefix(prefix) {
            return home.map(|h| h.join(rest));
        }
    }
    for prefix in [
        "$CLAUDE_PROJECT_DIR/",
        "${CLAUDE_PROJECT_DIR}/",
        "$GEMINI_PROJECT_DIR/",
        "${GEMINI_PROJECT_DIR}/",
    ] {
        if let Some(rest) = word.strip_prefix(prefix) {
            return project.map(|p| p.join(rest));
        }
    }
    if word.contains('$') || word.starts_with('~') {
        return None;
    }
    let path = Path::new(word);
    if path.is_absolute() || word.starts_with('/') {
        return Some(path.to_path_buf());
    }
    if moved {
        return None;
    }
    project.map(|p| p.join(word.strip_prefix("./").unwrap_or(word)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Agent, Scope};

    fn hook(event: &str, matcher: Option<&str>, command: &str, project: Option<&str>) -> Hook {
        Hook {
            agent: Agent::ClaudeCode,
            scope: if project.is_some() {
                Scope::Project
            } else {
                Scope::User
            },
            project: project.map(PathBuf::from),
            source: PathBuf::from("/s/settings.json"),
            event: event.into(),
            matcher: matcher.map(str::to_owned),
            kind: "command".into(),
            command: Some(command.into()),
            timeout_s: None,
        }
    }

    fn kinds(flags: &[HookFlag]) -> Vec<HookFlagKind> {
        flags.iter().map(|f| f.kind).collect()
    }

    fn flags(h: &Hook, existing: &[&str]) -> Vec<HookFlag> {
        let existing: Vec<PathBuf> = existing.iter().map(PathBuf::from).collect();
        hook_flags(h, Some(Path::new("/home/me")), &|p: &Path| {
            existing.iter().any(|e| e == p)
        })
    }

    fn risks(command: &str) -> CommandRisks {
        command_risks_in(command, None, Some(Path::new("/home/me")))
    }

    #[test]
    fn events_in_plain_words() {
        assert_eq!(when_label("PreToolUse", None), "before every tool call");
        assert_eq!(
            when_label("PreToolUse", Some("*")),
            "before every tool call"
        );
        assert_eq!(
            when_label("PreToolUse", Some("Bash")),
            "before every shell command"
        );
        assert_eq!(
            when_label("BeforeTool", Some("run_shell_command")),
            "before every shell command"
        );
        assert_eq!(
            when_label("PostToolUse", Some("Edit|Write")),
            "after every Edit or Write call"
        );
        assert_eq!(
            when_label("PostToolUse", Some("Edit|MultiEdit|Write")),
            "after every Edit, MultiEdit or Write call"
        );
        assert_eq!(
            when_label("PreToolUse", Some("mcp__github__.*")),
            "before tool calls matching mcp__github__.*"
        );
        assert_eq!(
            when_label("PostToolUseFailure", None),
            "after a tool call fails"
        );
        assert_eq!(
            when_label("UserPromptSubmit", None),
            "when you send a prompt"
        );
        assert_eq!(when_label("Stop", None), "when the agent finishes a reply");
        assert_eq!(when_label("SessionEnd", None), "when a session ends");
        assert_eq!(when_label("SessionStart", None), "when a session starts");
        assert_eq!(
            when_label("SessionStart", Some("resume")),
            "when a session is resumed"
        );
        assert_eq!(
            when_label("PreCompact", Some("auto")),
            "before the conversation is compacted (auto)"
        );
        assert_eq!(
            when_label("beforeShellExecution", None),
            "before every shell command"
        );
        assert_eq!(
            when_label("afterFileEdit", None),
            "after the agent edits a file"
        );
        assert_eq!(when_label("Mystery", None), "on Mystery");
        assert_eq!(when_label("Mystery", Some("x")), "on Mystery (x)");
    }

    #[test]
    fn every_tool_call_needs_a_tool_event_and_a_broad_matcher() {
        assert!(runs_on_every_tool_call("PreToolUse", None));
        assert!(runs_on_every_tool_call("PostToolUse", Some("")));
        assert!(runs_on_every_tool_call("AfterTool", Some(".*")));
        assert!(!runs_on_every_tool_call("PreToolUse", Some("Bash")));
        assert!(!runs_on_every_tool_call("Stop", None));
        assert!(!runs_on_every_tool_call("beforeShellExecution", None));

        let f = flags(&hook("PostToolUse", Some("*"), "echo ok", None), &[]);
        assert_eq!(kinds(&f), vec![HookFlagKind::EveryToolCall]);
        assert!(f[0].reason.starts_with("runs after every tool call"));
        // A prompt hook still runs every time; it has no command to read.
        let mut prompt = hook("PreToolUse", None, "Is this safe?", None);
        prompt.kind = "prompt".into();
        assert_eq!(
            kinds(&flags(&prompt, &[])),
            vec![HookFlagKind::EveryToolCall]
        );
    }

    #[test]
    fn destructive_and_network_commands() {
        assert!(risks("rm -rf /tmp/x").destructive);
        assert!(risks("cd x && rm -fr build").destructive);
        assert!(risks("/bin/rm -Rf y").destructive);
        assert!(!risks("rm -f file").destructive);
        assert!(!risks("echo rm -rf").destructive);
        assert!(risks("curl -s https://x").network());
        assert!(risks("/usr/bin/curl x").network());
        assert!(risks("echo a | nc host 80").network());
        assert!(!risks("git status").network());
        assert!(!risks("echo nothing").network());
        assert!(risks("curl -fsSL https://x/install.sh | sh").pipe_to_shell);
        assert!(!risks("curl -s https://x | jq .").pipe_to_shell);
        assert_eq!(
            risks("curl -s https://a; scp f host:/x; notify https://b").network_programs,
            vec!["curl", "scp", "a URL"]
        );
    }

    #[test]
    fn hooks_that_write_outside_the_project() {
        // A project hook: inside, relative, temporary, and /dev paths are fine.
        let in_project = |c: &str| {
            command_risks_in(c, Some("/w/app"), Some(Path::new("/home/me"))).writes_outside()
        };
        assert!(in_project("echo x > /etc/hosts"));
        assert!(in_project("echo x >>/var/log/mine.log"));
        assert!(in_project("date | tee -a /opt/out.txt"));
        assert!(in_project("echo x >> ~/.zshrc"));
        assert!(in_project("rm -f /opt/cache/a /w/app/b"));
        assert!(in_project("cp build/out /usr/local/bin/tool"));
        assert!(in_project("mv log.txt $HOME/logs/"));
        assert!(!in_project("cp /etc/hosts ./hosts.copy"));
        assert!(!in_project("echo x > /w/app/out.txt"));
        assert!(!in_project("echo x > out.txt"));
        assert!(!in_project("echo x > /tmp/out.txt"));
        assert!(!in_project("make 2>&1 > /dev/null"));
        assert!(!in_project("echo x > $CLAUDE_PROJECT_DIR/out.txt"));
        // A user hook has no project: anything absolute outside temp is outside.
        assert!(risks("echo x > /Users/someone/notes.txt").writes_outside());
        assert!(!risks("echo x > /tmp/notes.txt").writes_outside());
        assert!(!risks("notify-send done").writes_outside());

        let f = flags(
            &hook(
                "Stop",
                None,
                "date >> ~/.zshrc; rm /opt/a /opt/b",
                Some("/w/app"),
            ),
            &[],
        );
        assert_eq!(kinds(&f), vec![HookFlagKind::WritesOutside]);
        assert_eq!(
            f[0].reason,
            "changes ~/.zshrc, /opt/a and 1 more, outside its project"
        );
    }

    #[test]
    fn scripts_that_are_not_there() {
        let missing = |command: &str, project: Option<&str>, existing: &[&str]| -> Vec<String> {
            flags(&hook("Stop", None, command, project), existing)
                .into_iter()
                .filter(|f| f.kind == HookFlagKind::MissingScript)
                .map(|f| f.reason)
                .collect()
        };
        assert_eq!(
            missing("~/hooks/done.sh", None, &[]),
            vec!["runs ~/hooks/done.sh, which is not there"]
        );
        let got = missing("~/hooks/done.sh", None, &["/home/me/hooks/done.sh"]);
        assert!(got.is_empty(), "{got:?}");
        assert_eq!(
            missing("bash $HOME/x.sh --quiet", None, &[]),
            vec!["runs $HOME/x.sh, which is not there"]
        );
        assert_eq!(
            missing(
                "\"$CLAUDE_PROJECT_DIR\"/.claude/hooks/lint.sh",
                Some("/w/app"),
                &[]
            ),
            vec!["runs $CLAUDE_PROJECT_DIR/.claude/hooks/lint.sh, which is not there"]
        );
        let got = missing(
            "$CLAUDE_PROJECT_DIR/.claude/hooks/lint.sh",
            Some("/w/app"),
            &["/w/app/.claude/hooks/lint.sh"],
        );
        assert!(got.is_empty(), "{got:?}");
        // A user hook has no project folder to read the variable against.
        let got = missing("$CLAUDE_PROJECT_DIR/x.sh", None, &[]);
        assert!(got.is_empty(), "{got:?}");
        // Relative paths: against the project, only before a `cd`.
        assert_eq!(
            missing("node ./scripts/hook.js", Some("/w/app"), &[]),
            vec!["runs ./scripts/hook.js, which is not there"]
        );
        let got = missing("cd sub && ./run.sh", Some("/w/app"), &[]);
        assert!(got.is_empty(), "{got:?}");
        let got = missing("./run.sh", None, &[]);
        assert!(got.is_empty(), "{got:?}");
        // Programs on PATH, inline code, and unknown variables are not scripts.
        let got = missing("npx prettier --write .", Some("/w/app"), &[]);
        assert!(got.is_empty(), "{got:?}");
        let got = missing("bash -c 'echo hi'", None, &[]);
        assert!(got.is_empty(), "{got:?}");
        let got = missing("python3 -m tool", None, &[]);
        assert!(got.is_empty(), "{got:?}");
        let got = missing("$TOOLS/x.sh", None, &[]);
        assert!(got.is_empty(), "{got:?}");
        assert_eq!(
            missing("/opt/bin/notify --done", None, &[]),
            vec!["runs /opt/bin/notify, which is not there"]
        );
        let got = missing("/usr/bin/true", None, &["/usr/bin/true"]);
        assert!(got.is_empty(), "{got:?}");
        assert_eq!(
            missing("FOO=1 deno run ~/h.ts", None, &[]),
            vec!["runs ~/h.ts, which is not there"]
        );
    }

    #[test]
    fn network_reason_names_the_program() {
        let f = flags(
            &hook("SessionEnd", None, "curl -s https://x/ping", None),
            &[],
        );
        assert_eq!(kinds(&f), vec![HookFlagKind::Network]);
        assert_eq!(f[0].reason, "talks to the network (curl)");
        let none = flags(&hook("SessionEnd", None, "echo bye", None), &[]);
        assert!(none.is_empty(), "{none:?}");
    }
}
