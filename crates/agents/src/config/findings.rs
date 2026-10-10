//! What in the inventory deserves a look. Derived from the inventory alone, after
//! every reader ran, so a finding never depends on which agent was read first.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde::Serialize;
use yardmaster_core::Agent;

use super::{DriftState, Inventory, Scope, SkillLink};

/// How much a finding matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Worth fixing: a setting that removes a safety net, a credential in plain
    /// text, a file that could not be read.
    Warn,
    /// Worth knowing: something configured in one tool only, a hook that talks to
    /// the network.
    Info,
}

/// What kind of finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingCode {
    /// Claude Code's `permissions.defaultMode` is `bypassPermissions`.
    BypassPermissions,
    /// Claude Code allows every shell command (`Bash` or `Bash(*)` in `allow`).
    BlanketAllow,
    /// Codex's `sandbox_mode` is `danger-full-access`.
    FullAccess,
    /// Codex's `approval_policy` is `never`.
    NeverAsk,
    /// A Gemini MCP server has `trust: true` (no tool-call confirmations).
    TrustedMcp,
    /// Claude Code's `enableAllProjectMcpServers` is on.
    AllProjectMcp,
    /// A hook command reaches the network.
    HookNetwork,
    /// A hook command deletes recursively.
    HookDestructive,
    /// A credential sits in plain text in a configuration file.
    PlainSecret,
    /// `CLAUDE.md` and `AGENTS.md` (or `GEMINI.md`) for the same folder differ.
    RulesDrift,
    /// A copied skill no longer matches the canonical one.
    SkillOutOfSync,
    /// A tool sees fewer skills than the canonical folder has.
    SkillsMissing,
    /// A user-level MCP server is configured in some tools only.
    McpOnlyIn,
    /// A configuration file could not be read or parsed.
    Unreadable,
}

impl FindingCode {
    /// A short machine-friendly label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::BypassPermissions => "bypass_permissions",
            Self::BlanketAllow => "blanket_allow",
            Self::FullAccess => "full_access",
            Self::NeverAsk => "never_ask",
            Self::TrustedMcp => "trusted_mcp",
            Self::AllProjectMcp => "all_project_mcp",
            Self::HookNetwork => "hook_network",
            Self::HookDestructive => "hook_destructive",
            Self::PlainSecret => "plain_secret",
            Self::RulesDrift => "rules_drift",
            Self::SkillOutOfSync => "skill_out_of_sync",
            Self::SkillsMissing => "skills_missing",
            Self::McpOnlyIn => "mcp_only_in",
            Self::Unreadable => "unreadable",
        }
    }
}

/// One thing worth a look.
#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    /// How much it matters.
    pub severity: Severity,
    /// What kind.
    pub code: FindingCode,
    /// The agent concerned, when one.
    pub agent: Option<Agent>,
    /// Where the setting lives.
    pub scope: Scope,
    /// The project concerned, when one.
    pub project: Option<PathBuf>,
    /// The file to open.
    pub source: PathBuf,
    /// One sentence, no file path (clients add it).
    pub message: String,
}

/// Add every finding the inventory supports. Idempotent on a fresh inventory.
pub(super) fn derive(inv: &mut Inventory) {
    let mut out = Vec::new();
    permissions(inv, &mut out);
    hooks(inv, &mut out);
    mcp(inv, &mut out);
    rules(inv, &mut out);
    skills(inv, &mut out);
    sources(inv, &mut out);
    inv.findings = out;
}

fn permissions(inv: &Inventory, out: &mut Vec<Finding>) {
    for p in &inv.permissions {
        let mut push = |severity, code, message: String| {
            out.push(Finding {
                severity,
                code,
                agent: Some(p.agent.clone()),
                scope: p.scope,
                project: p.project.clone(),
                source: p.source.clone(),
                message,
            });
        };
        let values: Vec<String> = p.values.iter().map(|v| v.trim().to_owned()).collect();
        match (p.agent.clone(), p.setting.as_str()) {
            (Agent::ClaudeCode, "permissions.defaultMode")
                if values.iter().any(|v| v == "bypassPermissions") =>
            {
                push(
                    Severity::Warn,
                    FindingCode::BypassPermissions,
                    "Claude Code runs every tool without asking (defaultMode is bypassPermissions)"
                        .into(),
                );
            }
            (Agent::ClaudeCode, "permissions.allow") => {
                let blanket = values.iter().find(|v| is_blanket_shell(v));
                if let Some(rule) = blanket {
                    push(
                        Severity::Warn,
                        FindingCode::BlanketAllow,
                        format!("Claude Code may run any shell command without asking (allow rule {rule})"),
                    );
                }
            }
            (Agent::ClaudeCode, "enableAllProjectMcpServers")
                if values.iter().any(|v| v == "true") =>
            {
                push(
                    Severity::Info,
                    FindingCode::AllProjectMcp,
                    "Claude Code starts every MCP server a project's .mcp.json lists without asking"
                        .into(),
                );
            }
            (Agent::Codex, "sandbox_mode") if values.iter().any(|v| v == "danger-full-access") => {
                push(
                    Severity::Warn,
                    FindingCode::FullAccess,
                    "Codex runs commands with full access to the file system and network (sandbox_mode is danger-full-access)".into(),
                );
            }
            (Agent::GeminiCli, setting)
                if values.iter().any(|v| v == "true") && trusted_mcp_name(setting).is_some() =>
            {
                let name = trusted_mcp_name(setting).unwrap_or_default();
                push(
                    Severity::Warn,
                    FindingCode::TrustedMcp,
                    format!("Gemini CLI runs every tool of the MCP server {name} without confirmation (trust is true)"),
                );
            }
            (Agent::Codex, "approval_policy") if values.iter().any(|v| v == "never") => {
                push(
                    Severity::Warn,
                    FindingCode::NeverAsk,
                    "Codex never asks before running commands (approval_policy is never)".into(),
                );
            }
            _ => {}
        }
    }
}

/// The server name of a Gemini `mcpServers.<name>.trust` setting.
fn trusted_mcp_name(setting: &str) -> Option<&str> {
    setting
        .strip_prefix("mcpServers.")
        .and_then(|rest| rest.strip_suffix(".trust"))
}

/// `Bash`, `Bash(*)`, `Bash(*:*)`, `Bash(:*)`: every shell command.
fn is_blanket_shell(rule: &str) -> bool {
    let rule = rule.trim();
    rule == "Bash" || rule == "Bash(*)" || rule == "Bash(*:*)" || rule == "Bash(:*)"
}

fn hooks(inv: &Inventory, out: &mut Vec<Finding>) {
    for h in &inv.hooks {
        let Some(command) = h.command.as_deref() else {
            continue;
        };
        if h.kind != "command" {
            continue;
        }
        let what = format!("{} hook on {}", h.agent.label(), h.event);
        if is_destructive(command) {
            out.push(Finding {
                severity: Severity::Warn,
                code: FindingCode::HookDestructive,
                agent: Some(h.agent.clone()),
                scope: h.scope,
                project: h.project.clone(),
                source: h.source.clone(),
                message: format!("A {what} deletes recursively (rm -rf)"),
            });
        }
        if talks_to_network(command) {
            out.push(Finding {
                severity: Severity::Info,
                code: FindingCode::HookNetwork,
                agent: Some(h.agent.clone()),
                scope: h.scope,
                project: h.project.clone(),
                source: h.source.clone(),
                message: format!("A {what} talks to the network"),
            });
        }
    }
}

fn is_destructive(command: &str) -> bool {
    let lower = command.to_ascii_lowercase();
    lower
        .split([';', '&', '|', '\n'])
        .map(str::trim)
        .any(|part| {
            let mut words = part.split_whitespace();
            let Some(first) = words.next() else {
                return false;
            };
            (first == "rm" || first.ends_with("/rm"))
                && words.any(|w| w.starts_with('-') && w.contains('r') && w.contains('f'))
        })
}

fn talks_to_network(command: &str) -> bool {
    const TOOLS: [&str; 6] = ["curl ", "wget ", "nc ", "ncat ", "ssh ", "scp "];
    let lower = command.to_ascii_lowercase();
    lower.contains("http://")
        || lower.contains("https://")
        || TOOLS.iter().any(|t| {
            lower.starts_with(t)
                || lower.contains(&format!(" {t}"))
                || lower.contains(&format!("/{t}"))
        })
}

fn mcp(inv: &Inventory, out: &mut Vec<Finding>) {
    for s in &inv.mcp {
        if s.has_secrets {
            out.push(Finding {
                severity: Severity::Warn,
                code: FindingCode::PlainSecret,
                agent: Some(s.agent.clone()),
                scope: s.scope,
                project: s.project.clone(),
                source: s.source.clone(),
                message: format!(
                    "A credential for the MCP server {} sits in plain text here",
                    s.name
                ),
            });
        }
    }
    // A user-level server that only some tools have, when more than one tool has any
    // MCP server at all.
    let agents_with_mcp: BTreeSet<String> = inv
        .mcp
        .iter()
        .filter(|s| s.scope == Scope::User)
        .map(|s| s.agent.label())
        .collect();
    if agents_with_mcp.len() < 2 {
        return;
    }
    for group in inv.mcp_groups() {
        let members: Vec<_> = group
            .members
            .iter()
            .filter_map(|&i| inv.mcp.get(i))
            .filter(|s| s.scope == Scope::User)
            .collect();
        if members.is_empty() {
            continue;
        }
        let has: BTreeSet<String> = members.iter().map(|s| s.agent.label()).collect();
        let missing: Vec<&String> = agents_with_mcp.difference(&has).collect();
        if missing.is_empty() {
            continue;
        }
        let first = members[0];
        let has_list = has.iter().cloned().collect::<Vec<_>>().join(", ");
        let missing_list = missing
            .iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        out.push(Finding {
            severity: Severity::Info,
            code: FindingCode::McpOnlyIn,
            agent: Some(first.agent.clone()),
            scope: Scope::User,
            project: None,
            source: first.source.clone(),
            message: format!(
                "The MCP server {} is configured in {has_list} but not in {missing_list}",
                first.name
            ),
        });
    }
}

fn rules(inv: &Inventory, out: &mut Vec<Finding>) {
    for d in &inv.drift {
        if d.state != DriftState::Different {
            continue;
        }
        let left = file_name(&d.left);
        let right = file_name(&d.right);
        out.push(Finding {
            severity: Severity::Warn,
            code: FindingCode::RulesDrift,
            agent: None,
            scope: if d.project.is_some() {
                Scope::Project
            } else {
                Scope::User
            },
            project: d.project.clone(),
            source: d.left.clone(),
            message: format!(
                "{left} and {right} differ, so the agents reading them get different rules"
            ),
        });
    }
}

fn skills(inv: &Inventory, out: &mut Vec<Finding>) {
    let canonical = inv.skills.iter().filter(|s| s.canonical.is_some()).count();
    for skill in &inv.skills {
        for install in &skill.installs {
            if install.link == SkillLink::Copy && install.in_sync == Some(false) {
                out.push(Finding {
                    severity: Severity::Warn,
                    code: FindingCode::SkillOutOfSync,
                    agent: Some(install.agent.clone()),
                    scope: install.scope,
                    project: install.project.clone(),
                    source: install.path.clone(),
                    message: format!(
                        "{}'s copy of the skill {} differs from the one in ~/.agents/skills",
                        install.agent.label(),
                        skill.name
                    ),
                });
            }
        }
    }
    if canonical == 0 {
        return;
    }
    for host in &inv.skill_hosts {
        let seen = inv
            .skills
            .iter()
            .filter(|s| s.canonical.is_some())
            .filter(|s| {
                s.installs
                    .iter()
                    .any(|i| i.scope == Scope::User && i.agent == host.agent)
            })
            .count();
        if seen < canonical {
            out.push(Finding {
                severity: Severity::Info,
                code: FindingCode::SkillsMissing,
                agent: Some(host.agent.clone()),
                scope: Scope::User,
                project: None,
                source: host.path.clone(),
                message: format!(
                    "{} sees {seen} of the {canonical} skills in ~/.agents/skills",
                    host.agent.label()
                ),
            });
        }
    }
}

fn sources(inv: &Inventory, out: &mut Vec<Finding>) {
    for s in &inv.sources {
        if let Some(problem) = &s.problem {
            out.push(Finding {
                severity: Severity::Warn,
                code: FindingCode::Unreadable,
                agent: Some(s.agent.clone()),
                scope: s.scope,
                project: s.project.clone(),
                source: s.path.clone(),
                message: format!("{} cannot load this file: {problem}", s.agent.label()),
            });
        }
    }
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .map_or_else(|| path.display().to_string(), str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blanket_shell_rules() {
        assert!(is_blanket_shell("Bash"));
        assert!(is_blanket_shell("Bash(*)"));
        assert!(is_blanket_shell(" Bash(*:*) "));
        assert!(!is_blanket_shell("Bash(git *)"));
        assert!(!is_blanket_shell("Read"));
    }

    #[test]
    fn destructive_and_network_commands() {
        assert!(is_destructive("rm -rf /tmp/x"));
        assert!(is_destructive("cd x && rm -fr build"));
        assert!(is_destructive("/bin/rm -Rf y"));
        assert!(!is_destructive("rm -f file"));
        assert!(!is_destructive("echo rm -rf"));
        assert!(talks_to_network("curl -s https://x"));
        assert!(talks_to_network("/usr/bin/curl x"));
        assert!(talks_to_network("echo a | nc host 80"));
        assert!(!talks_to_network("git status"));
        assert!(!talks_to_network("echo nothing"));
    }
}
