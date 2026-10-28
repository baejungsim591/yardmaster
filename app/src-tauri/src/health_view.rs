//! The MCP health check of the Config view: start a configured server once, ask for its
//! tools, stop it. The check itself is `yardmaster_agents::health`; this module picks
//! which entry of each server group is checked and makes every label the view shows.
//!
//! A check runs only when the user clicks it. No environment value, header, or secret
//! is part of the result: the library reports a redacted command or URL, tool names,
//! and a sentence.

use std::path::Path;

use serde::{Deserialize, Serialize};
use yardmaster_agents::config::{Inventory, McpServer};
use yardmaster_agents::health::{HealthCheck, HealthOutcome};

use crate::sessions::tilde;

/// Which servers to check.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct HealthRequest {
    /// The groups, by `ConfigMcp.identity`; the same server in several agents is one
    /// group and is started once.
    #[serde(default)]
    pub identities: Vec<String>,
}

/// What the view shows after a check.
#[derive(Debug, Clone, Serialize)]
pub struct HealthPayload {
    /// One row per group asked for, in the order asked; a name nobody has is left out.
    pub rows: Vec<HealthRow>,
}

/// One checked group.
#[derive(Debug, Clone, Serialize)]
pub struct HealthRow {
    /// The group, as the request named it.
    pub identity: String,
    /// The verdict, for the colour.
    pub outcome: HealthOutcome,
    /// `ok`, `needs sign-in`, `failed`, `timed out`, `not checked`.
    pub label: &'static str,
    /// `ok · 12 tools · 340 ms · figma 1.2.0`, `needs sign-in`, `failed: …`.
    pub summary: String,
    /// The agent whose entry was started or reached.
    pub agent: String,
    /// Tilde path of the file that entry is in.
    pub file: String,
    /// `stdio`, `http`, `sse`, or `unknown`.
    pub transport: String,
    /// The command line or URL, redacted.
    pub target: String,
    /// `figma 1.2.0`, when the server answered.
    pub server: Option<String>,
    /// The protocol revision it answered with.
    pub protocol: Option<String>,
    /// Its tools, by name.
    pub tools: Vec<String>,
    /// It has more tools than are listed.
    pub more_tools: bool,
    /// `340 ms`, `1.2 s`.
    pub elapsed: String,
    /// The library's sentence: what went wrong, or a note on what worked.
    pub detail: String,
}

/// The entry of each requested group that gets checked.
#[derive(Debug)]
pub enum Pick<'a> {
    /// Start or reach this entry.
    Check(&'a McpServer),
    /// Every entry of the group is switched off in its file.
    Disabled(&'a McpServer),
}

/// For each identity asked for (once, in order), the group's first enabled entry; a
/// group whose entries are all off is reported without starting anything. Identities
/// no group has are skipped.
#[must_use]
pub fn select<'a>(inv: &'a Inventory, identities: &[String]) -> Vec<(String, Pick<'a>)> {
    let groups = inv.mcp_groups();
    let mut seen: Vec<&str> = Vec::new();
    let mut out = Vec::new();
    for identity in identities {
        if seen.contains(&identity.as_str()) {
            continue;
        }
        seen.push(identity);
        let Some(group) = groups.iter().find(|g| &g.key == identity) else {
            continue;
        };
        let members: Vec<&McpServer> = group.members.iter().map(|&i| &inv.mcp[i]).collect();
        let pick = match members.iter().find(|m| m.enabled) {
            Some(server) => Pick::Check(server),
            None => match members.first() {
                Some(server) => Pick::Disabled(server),
                None => continue,
            },
        };
        out.push((identity.clone(), pick));
    }
    out
}

/// The row for a finished check.
#[must_use]
pub fn row(identity: &str, check: &HealthCheck, home: Option<&Path>) -> HealthRow {
    HealthRow {
        identity: identity.to_owned(),
        outcome: check.outcome,
        label: check.outcome.label(),
        summary: summary(check),
        agent: check.agent.label(),
        file: tilde(&check.source, home),
        transport: check.transport.to_owned(),
        target: check.target.clone(),
        server: server_label(check),
        protocol: check.protocol.clone(),
        tools: check.tools.clone(),
        more_tools: check.more_tools,
        elapsed: elapsed_label(check.elapsed_ms),
        detail: check.detail.clone(),
    }
}

/// The row for a group nothing was started for.
#[must_use]
pub fn disabled_row(identity: &str, server: &McpServer, home: Option<&Path>) -> HealthRow {
    let detail = "switched off in every file that names it".to_owned();
    HealthRow {
        identity: identity.to_owned(),
        outcome: HealthOutcome::NotChecked,
        label: HealthOutcome::NotChecked.label(),
        summary: format!("not checked: {detail}"),
        agent: server.agent.label(),
        file: tilde(&server.source, home),
        transport: String::new(),
        target: String::new(),
        server: None,
        protocol: None,
        tools: Vec::new(),
        more_tools: false,
        elapsed: elapsed_label(0),
        detail,
    }
}

/// One line for the group row.
#[must_use]
pub fn summary(check: &HealthCheck) -> String {
    let detail = one_line(&check.detail);
    let with_detail = |lead: &str| {
        if detail.is_empty() {
            lead.to_owned()
        } else {
            format!("{lead}: {detail}")
        }
    };
    match check.outcome {
        HealthOutcome::Ok => {
            let mut parts = vec![
                "ok".to_owned(),
                tools_label(check.tools.len(), check.more_tools),
                elapsed_label(check.elapsed_ms),
            ];
            parts.extend(server_label(check));
            parts.join(" · ")
        }
        HealthOutcome::NeedsSignIn => "needs sign-in".to_owned(),
        HealthOutcome::Failed => with_detail("failed"),
        HealthOutcome::TimedOut => format!("timed out after {}", elapsed_label(check.elapsed_ms)),
        HealthOutcome::NotChecked => with_detail("not checked"),
    }
}

/// `no tools`, `1 tool`, `12 tools`, `200+ tools`.
fn tools_label(count: usize, more: bool) -> String {
    match (count, more) {
        (0, _) => "no tools".to_owned(),
        (1, false) => "1 tool".to_owned(),
        (n, true) => format!("{n}+ tools"),
        (n, false) => format!("{n} tools"),
    }
}

/// `340 ms` below a second, `1.2 s` above.
fn elapsed_label(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else {
        format!("{}.{} s", ms / 1000, (ms % 1000) / 100)
    }
}

/// `figma 1.2.0`, `figma`, or `1.2.0`.
fn server_label(check: &HealthCheck) -> Option<String> {
    match (&check.server_name, &check.server_version) {
        (Some(name), Some(version)) => Some(format!("{name} {version}")),
        (Some(one), None) | (None, Some(one)) => Some(one.clone()),
        (None, None) => None,
    }
}

/// Whitespace and line breaks collapsed, for a single line.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use yardmaster_agents::config::{Scope, Transport};
    use yardmaster_core::Agent;

    use super::*;

    fn check(outcome: HealthOutcome) -> HealthCheck {
        HealthCheck {
            agent: Agent::ClaudeCode,
            name: "figma".into(),
            scope: Scope::User,
            project: None,
            source: PathBuf::from("/h/.claude.json"),
            transport: "stdio",
            target: "npx -y figma-mcp".into(),
            outcome,
            server_name: None,
            server_version: None,
            protocol: None,
            tools: Vec::new(),
            more_tools: false,
            elapsed_ms: 340,
            detail: String::new(),
        }
    }

    fn server(agent: Agent, name: &str, url: &str, enabled: bool) -> McpServer {
        let transport = Transport::Http { url: url.into() };
        McpServer {
            agent,
            name: name.into(),
            scope: Scope::User,
            project: None,
            source: PathBuf::from("/h/f.json"),
            identity: transport.identity(),
            transport,
            enabled,
            env_keys: Vec::new(),
            has_secrets: false,
        }
    }

    #[test]
    fn an_answer_is_summarised_with_tools_time_and_server() {
        let mut c = check(HealthOutcome::Ok);
        c.tools = (0..12).map(|i| format!("tool{i}")).collect();
        c.server_name = Some("figma".into());
        c.server_version = Some("1.2.0".into());
        assert_eq!(summary(&c), "ok · 12 tools · 340 ms · figma 1.2.0");
        c.tools.truncate(1);
        c.server_version = None;
        assert_eq!(summary(&c), "ok · 1 tool · 340 ms · figma");
        c.tools.clear();
        c.server_name = None;
        assert_eq!(summary(&c), "ok · no tools · 340 ms");
        c.tools = vec!["a".into(); 200];
        c.more_tools = true;
        assert_eq!(summary(&c), "ok · 200+ tools · 340 ms");
    }

    #[test]
    fn the_other_verdicts_are_one_short_line() {
        let mut c = check(HealthOutcome::NeedsSignIn);
        c.detail = "answered 401".into();
        assert_eq!(summary(&c), "needs sign-in");

        let mut c = check(HealthOutcome::Failed);
        c.detail = "exited with status 1\nsh: npx: command not found\n".into();
        assert_eq!(
            summary(&c),
            "failed: exited with status 1 sh: npx: command not found"
        );
        c.detail.clear();
        assert_eq!(summary(&c), "failed");

        let mut c = check(HealthOutcome::TimedOut);
        c.elapsed_ms = 10_004;
        assert_eq!(summary(&c), "timed out after 10.0 s");

        let mut c = check(HealthOutcome::NotChecked);
        c.detail = "the entry has neither a command nor a URL".into();
        assert_eq!(
            summary(&c),
            "not checked: the entry has neither a command nor a URL"
        );
    }

    #[test]
    fn durations_switch_to_seconds_at_one_second() {
        assert_eq!(elapsed_label(0), "0 ms");
        assert_eq!(elapsed_label(999), "999 ms");
        assert_eq!(elapsed_label(1000), "1.0 s");
        assert_eq!(elapsed_label(1250), "1.2 s");
        assert_eq!(elapsed_label(9_999), "9.9 s");
    }

    #[test]
    fn a_row_names_the_entry_that_was_checked() {
        let mut c = check(HealthOutcome::Ok);
        c.tools = vec!["get_file".into()];
        let r = row("npx -y figma-mcp", &c, Some(Path::new("/h")));
        assert_eq!(r.identity, "npx -y figma-mcp");
        assert_eq!(r.label, "ok");
        assert_eq!(r.agent, "Claude Code");
        assert_eq!(r.file, "~/.claude.json");
        assert_eq!(r.elapsed, "340 ms");
        assert_eq!(r.tools, vec!["get_file".to_owned()]);
        let json = serde_json::to_value(&r).unwrap();
        assert_eq!(json["outcome"], "ok");
        let json =
            serde_json::to_value(row("x", &check(HealthOutcome::NeedsSignIn), None)).unwrap();
        assert_eq!(json["outcome"], "needs_sign_in");
    }

    #[test]
    fn the_first_enabled_entry_of_a_group_is_checked() {
        let url = "https://mcp.example.com/mcp";
        let inv = Inventory {
            mcp: vec![
                server(Agent::Codex, "ex", url, false),
                server(Agent::ClaudeCode, "ex", url, true),
                server(Agent::Cursor, "off", "https://off.example.com", false),
            ],
            ..Inventory::default()
        };
        let identities: Vec<String> = inv.mcp.iter().map(|m| m.identity.clone()).collect();
        let mut asked = identities.clone();
        asked.push("nobody has this".into());
        let picks = select(&inv, &asked);
        assert_eq!(picks.len(), 2, "same group once, unknown skipped");
        assert_eq!(picks[0].0, identities[0]);
        match &picks[0].1 {
            Pick::Check(s) => assert_eq!(s.agent, Agent::ClaudeCode),
            Pick::Disabled(_) => panic!("an entry is enabled"),
        }
        assert!(matches!(&picks[1].1, Pick::Disabled(s) if s.name == "off"));
        let r = disabled_row(&picks[1].0, &inv.mcp[2], None);
        assert_eq!(r.outcome, HealthOutcome::NotChecked);
        assert_eq!(
            r.summary,
            "not checked: switched off in every file that names it"
        );
    }
}
