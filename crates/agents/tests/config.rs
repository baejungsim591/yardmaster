//! Config inventory against hand-written fixture trees in `tests/fixtures/config/`
//! (fake values only; never copy a real config in here, they carry secrets).

// Integration-test helpers are not under `cfg(test)`, so clippy's tests exemption misses
// them; tests may panic on unexpected states (CLAUDE.md).
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use yardmaster_agents::config::{
    codex, inventory, ConfigRoots, FindingCode, Inventory, McpServer, Scope, Transport,
};
use yardmaster_core::Agent;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn roots() -> ConfigRoots {
    ConfigRoots::under(fixture("config/home"))
}

fn load() -> Inventory {
    inventory(&roots(), &[fixture("config/project")])
}

fn server<'a>(inv: &'a Inventory, agent: &Agent, name: &str) -> &'a McpServer {
    inv.mcp
        .iter()
        .find(|s| s.agent == *agent && s.name == name)
        .unwrap_or_else(|| panic!("no {name} for {agent:?}"))
}

fn has_finding(inv: &Inventory, agent: &Agent, code: FindingCode) -> bool {
    inv.findings
        .iter()
        .any(|f| f.agent.as_ref() == Some(agent) && f.code == code)
}

const ALPHA: &str = "/tmp/yardmaster-config-fixture/alpha";
const BETA: &str = "/tmp/yardmaster-config-fixture/beta";

#[test]
fn codex_config_from_fixture() {
    let inv = load();
    let a = Agent::Codex;

    let figma = server(&inv, &a, "figma");
    assert_eq!(
        figma.transport,
        Transport::Stdio {
            command: "npx".into(),
            args: vec!["-y".into(), "figma-developer-mcp".into()]
        }
    );
    assert_eq!(figma.env_keys, vec!["FIGMA_API_KEY"]);
    assert!(figma.has_secrets);
    assert!(figma.enabled);
    assert_eq!(figma.scope, Scope::User);
    assert_eq!(figma.project, None);

    let atlassian = server(&inv, &a, "atlassian");
    assert_eq!(
        atlassian.transport,
        Transport::Http {
            url: "https://mcp.atlassian.com/v1/mcp".into()
        }
    );
    assert_eq!(atlassian.env_keys, vec!["ATLASSIAN_TOKEN"]);
    assert!(!atlassian.has_secrets);

    assert!(!server(&inv, &a, "old").enabled);

    let local = server(&inv, &a, "local");
    assert_eq!(local.scope, Scope::Project);
    assert!(local
        .project
        .as_deref()
        .unwrap()
        .ends_with("config/project"));

    let perm = |setting: &str| {
        inv.permissions
            .iter()
            .find(|p| p.agent == a && p.setting == setting && p.scope == Scope::User)
            .unwrap_or_else(|| panic!("no {setting}"))
    };
    assert_eq!(perm("approval_policy").values, vec!["never"]);
    assert_eq!(perm("sandbox_mode").values, vec!["danger-full-access"]);
    assert_eq!(
        perm("sandbox_workspace_write.network_access").values,
        vec!["true"]
    );
    assert!(!inv.permissions.iter().any(|p| p.setting == "model"));

    let mut trusted: Vec<&PathBuf> = inv
        .permissions
        .iter()
        .filter(|p| p.agent == a && p.setting == "trust_level")
        .inspect(|p| {
            assert_eq!(p.scope, Scope::Local);
            assert_eq!(p.values, vec!["trusted"]);
        })
        .map(|p| p.project.as_ref().unwrap())
        .collect();
    trusted.sort();
    assert_eq!(trusted, vec![Path::new(ALPHA), Path::new(BETA)]);

    let hook = |event: &str| {
        inv.hooks
            .iter()
            .find(|h| h.agent == a && h.event == event)
            .unwrap_or_else(|| panic!("no hook {event}"))
    };
    assert_eq!(hook("PreToolUse").matcher.as_deref(), Some("Bash"));
    assert_eq!(
        hook("PreToolUse").command.as_deref(),
        Some("curl -s https://example.invalid/log")
    );
    assert_eq!(hook("SessionEnd").matcher, None);
    assert_eq!(
        hook("SessionEnd").command.as_deref(),
        Some("rm -rf /tmp/yardmaster-scratch")
    );

    for code in [
        FindingCode::FullAccess,
        FindingCode::NeverAsk,
        FindingCode::HookNetwork,
        FindingCode::HookDestructive,
        FindingCode::PlainSecret,
    ] {
        assert!(has_finding(&inv, &a, code), "missing {code:?}");
    }

    assert_eq!(
        codex::known_projects(&roots()),
        vec![PathBuf::from(ALPHA), PathBuf::from(BETA)]
    );
    assert!(inv
        .sources
        .iter()
        .any(|s| s.agent == a && s.problem.is_none() && s.path.ends_with("config.toml")));
}

#[test]
fn cursor_config_from_fixture() {
    let inv = load();
    let a = Agent::Cursor;

    let atlassian = server(&inv, &a, "atlassian");
    assert_eq!(
        atlassian.transport,
        Transport::Http {
            url: "https://mcp.atlassian.com/v1/mcp".into()
        }
    );
    assert!(!atlassian.has_secrets);
    assert_eq!(atlassian.scope, Scope::User);
    assert!(matches!(
        server(&inv, &a, "playwright").transport,
        Transport::Stdio { .. }
    ));
    let local = server(&inv, &a, "cursor-local");
    assert_eq!(local.scope, Scope::Project);
    assert!(local.project.is_some());

    let hook = inv
        .hooks
        .iter()
        .find(|h| h.agent == a && h.event == "beforeShellExecution")
        .unwrap();
    assert_eq!(hook.command.as_deref(), Some("./hooks/check.sh"));
    assert_eq!(hook.matcher, None);
    assert!(!inv.permissions.iter().any(|p| p.agent == a));
}

#[test]
fn gemini_config_from_fixture() {
    let inv = load();
    let a = Agent::GeminiCli;

    assert_eq!(
        server(&inv, &a, "atlassian").transport,
        Transport::Http {
            url: "https://mcp.atlassian.com/v1/mcp".into()
        }
    );
    assert_eq!(
        server(&inv, &a, "legacy").transport,
        Transport::Sse {
            url: "https://legacy.invalid/sse".into()
        }
    );
    let local = server(&inv, &a, "gemini-local");
    assert_eq!(local.scope, Scope::Project);

    let perm = |setting: &str| {
        inv.permissions
            .iter()
            .find(|p| p.agent == a && p.setting == setting)
            .unwrap_or_else(|| panic!("no {setting}"))
    };
    assert_eq!(perm("mcpServers.legacy.trust").values, vec!["true"]);
    assert_eq!(perm("tools.sandbox").values, vec!["true"]);
    assert!(!inv
        .permissions
        .iter()
        .any(|p| p.setting == "mcpServers.atlassian.trust"));

    let hook = inv
        .hooks
        .iter()
        .find(|h| h.agent == a && h.event == "BeforeTool")
        .unwrap();
    assert_eq!(hook.command.as_deref(), Some("echo before"));
    assert!(has_finding(&inv, &a, FindingCode::TrustedMcp));
}

#[test]
fn atlassian_groups_across_codex_cursor_and_gemini() {
    let inv = load();
    let groups = inv.mcp_groups();
    let group = groups
        .iter()
        .find(|g| g.key == "https://mcp.atlassian.com/v1/mcp")
        .unwrap();
    for agent in [Agent::Codex, Agent::Cursor, Agent::GeminiCli] {
        assert!(group.agents.contains(&agent), "{agent:?} missing");
    }
    assert_eq!(group.members.len(), group.agents.len());
}

fn finding(inv: &Inventory, code: FindingCode) -> Vec<&yardmaster_agents::config::Finding> {
    inv.findings.iter().filter(|f| f.code == code).collect()
}

#[test]
fn claude_config_from_fixture() {
    let inv = load();
    let a = Agent::ClaudeCode;
    let project = fixture("config/project");

    // ~/.claude.json: user-level servers.
    let atlassian = server(&inv, &a, "atlassian");
    assert_eq!(atlassian.scope, Scope::User);
    assert_eq!(
        atlassian.transport,
        Transport::Http {
            url: "https://mcp.atlassian.com/v1/mcp".into()
        }
    );
    assert!(!atlassian.has_secrets);
    let github = server(&inv, &a, "github");
    assert_eq!(github.env_keys, vec!["GITHUB_TOKEN"]);
    assert!(github.has_secrets, "a token in env is a plain-text secret");
    assert!(matches!(github.transport, Transport::Stdio { .. }));

    // ~/.claude.json: a project entry is local scope.
    let alpha_db = server(&inv, &a, "alpha-db");
    assert_eq!(alpha_db.scope, Scope::Local);
    assert_eq!(alpha_db.project.as_deref(), Some(Path::new(ALPHA)));
    let allowed = inv
        .permissions
        .iter()
        .find(|p| p.agent == a && p.setting == "allowedTools")
        .unwrap();
    assert_eq!(allowed.scope, Scope::Local);
    assert_eq!(allowed.values, vec!["Bash(git log:*)"]);
    assert!(inv
        .permissions
        .iter()
        .any(|p| p.setting == "hasTrustDialogAccepted" && p.values == ["true"]));

    // The project's .mcp.json is project scope; the fixture project is not in
    // ~/.claude.json, so nothing is disabled there.
    let local_db = server(&inv, &a, "local-db");
    assert_eq!(local_db.scope, Scope::Project);
    assert_eq!(local_db.project.as_deref(), Some(project.as_path()));
    assert_eq!(local_db.env_keys, vec!["DB_URL"]);
    assert!(!local_db.has_secrets);
    assert!(server(&inv, &a, "noisy").enabled);
    assert!(matches!(
        server(&inv, &a, "noisy").transport,
        Transport::Sse { .. }
    ));

    // settings.json permissions and hooks.
    let mode = inv
        .permissions
        .iter()
        .find(|p| p.agent == a && p.setting == "permissions.defaultMode")
        .unwrap();
    assert_eq!(mode.values, vec!["bypassPermissions"]);
    assert_eq!(mode.scope, Scope::User);
    let allow: Vec<_> = inv
        .permissions
        .iter()
        .filter(|p| p.agent == a && p.setting == "permissions.allow")
        .collect();
    assert_eq!(allow.len(), 3, "user settings, user local, project local");
    let project_local = allow
        .iter()
        .find(|p| p.project.as_deref() == Some(project.as_path()))
        .unwrap();
    assert_eq!(project_local.scope, Scope::Local);
    assert_eq!(project_local.values, vec!["Bash(pnpm *)"]);

    let hooks: Vec<_> = inv.hooks.iter().filter(|h| h.agent == a).collect();
    assert_eq!(hooks.len(), 2);
    let notify = hooks.iter().find(|h| h.event == "Notification").unwrap();
    assert_eq!(notify.scope, Scope::User);
    assert_eq!(notify.matcher, None);
    let pre = hooks.iter().find(|h| h.event == "PreToolUse").unwrap();
    assert_eq!(pre.scope, Scope::Project);
    assert_eq!(pre.matcher.as_deref(), Some("Bash"));
    assert_eq!(pre.timeout_s, Some(10));
    assert_eq!(pre.command.as_deref(), Some("rm -rf node_modules/.cache"));
}

#[test]
fn claude_findings_and_sources_from_fixture() {
    let inv = load();
    let a = Agent::ClaudeCode;
    let project = fixture("config/project");

    assert!(has_finding(&inv, &a, FindingCode::BypassPermissions));
    assert!(has_finding(&inv, &a, FindingCode::BlanketAllow));
    assert!(has_finding(&inv, &a, FindingCode::AllProjectMcp));
    assert!(has_finding(&inv, &a, FindingCode::HookDestructive));
    assert!(has_finding(&inv, &a, FindingCode::PlainSecret));
    let only = finding(&inv, FindingCode::McpOnlyIn);
    let github_only = only.iter().find(|f| f.message.contains("github")).unwrap();
    assert!(github_only.message.contains("Claude Code but not in"));
    assert!(github_only.message.contains("Codex"));
    // Atlassian is everywhere, so it is not reported.
    assert!(only.iter().all(|f| !f.message.contains("atlassian")));

    // Every file read is listed once.
    let claude_files: Vec<String> = inv
        .sources
        .iter()
        .filter(|s| s.agent == a)
        .map(|s| s.path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        claude_files
            .iter()
            .filter(|f| f.as_str() == ".claude.json")
            .count(),
        1
    );
    assert_eq!(
        claude_files
            .iter()
            .filter(|f| f.as_str() == ".mcp.json")
            .count(),
        1
    );
    assert_eq!(
        claude_files
            .iter()
            .filter(|f| f.as_str() == "settings.json")
            .count(),
        2
    );
    assert!(inv.sources.iter().all(|s| s.problem.is_none()));
    assert!(inv.projects.contains(&project));
    assert!(
        !inv.projects.iter().any(|p| p == Path::new(ALPHA)),
        "alpha does not exist on disk"
    );
}

#[test]
fn rules_and_drift_from_fixture() {
    use yardmaster_agents::config::{DriftState, RuleKind};
    let inv = load();
    let project = fixture("config/project");

    let user: Vec<_> = inv
        .rules
        .iter()
        .filter(|r| r.scope == Scope::User)
        .collect();
    let kinds: Vec<RuleKind> = user.iter().map(|r| r.kind).collect();
    assert_eq!(
        kinds,
        vec![RuleKind::ClaudeMd, RuleKind::ClaudeRule, RuleKind::AgentsMd],
        "user rules sort by path within the scope"
    );
    let global = &user[0];
    assert_eq!(global.lines, 4);
    assert_eq!(global.readers, vec![Agent::ClaudeCode]);
    assert!(global.imports.is_empty());

    let in_project: Vec<_> = inv
        .rules
        .iter()
        .filter(|r| r.project.as_deref() == Some(project.as_path()))
        .collect();
    let mut project_kinds: Vec<RuleKind> = in_project.iter().map(|r| r.kind).collect();
    project_kinds.sort_by_key(|k| k.label());
    assert_eq!(
        project_kinds,
        vec![
            RuleKind::ClaudeRule,
            RuleKind::CursorRule,
            RuleKind::AgentsMd,
            RuleKind::ClaudeMd
        ]
    );
    let claude_md = in_project
        .iter()
        .find(|r| r.kind == RuleKind::ClaudeMd)
        .unwrap();
    assert_eq!(claude_md.imports, vec!["docs/style.md"]);
    assert_eq!(claude_md.scope, Scope::Project);
    let cursor = in_project
        .iter()
        .find(|r| r.kind == RuleKind::CursorRule)
        .unwrap();
    assert_eq!(cursor.readers, vec![Agent::Cursor]);

    assert_eq!(inv.drift.len(), 2);
    let user_pair = inv.drift.iter().find(|d| d.project.is_none()).unwrap();
    assert_eq!(
        user_pair.state,
        DriftState::Imported,
        "~/.codex/AGENTS.md imports CLAUDE.md"
    );
    let project_pair = inv.drift.iter().find(|d| d.project.is_some()).unwrap();
    assert_eq!(project_pair.state, DriftState::Different);
    assert_eq!(project_pair.left.file_name().unwrap(), "CLAUDE.md");
    assert_eq!(project_pair.right.file_name().unwrap(), "AGENTS.md");

    let drift = finding(&inv, FindingCode::RulesDrift);
    assert_eq!(drift.len(), 1);
    assert_eq!(drift[0].project.as_deref(), Some(project.as_path()));
    assert_eq!(drift[0].agent, None);
}

#[test]
fn skills_from_fixture() {
    use yardmaster_agents::config::SkillLink;
    let inv = load();
    let project = fixture("config/project");

    let hosts: Vec<Agent> = inv.skill_hosts.iter().map(|h| h.agent.clone()).collect();
    assert_eq!(
        hosts,
        vec![Agent::ClaudeCode, Agent::Codex],
        "cursor and gemini have no skills folder"
    );

    let names: Vec<&str> = inv.skills.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["alpha", "beta", "gamma", "own-skill"]);

    let alpha = &inv.skills[0];
    assert_eq!(alpha.description.as_deref(), Some("Alpha skill"));
    assert!(alpha.canonical.is_some());
    assert_eq!(alpha.installs.len(), 2);
    assert!(alpha
        .installs
        .iter()
        .all(|i| i.link == SkillLink::Copy && i.in_sync == Some(true) && i.scope == Scope::User));

    let beta = &inv.skills[1];
    assert_eq!(
        beta.description.as_deref(),
        Some("Beta skill, version 2"),
        "canonical wins"
    );
    assert_eq!(beta.installs.len(), 1);
    assert_eq!(beta.installs[0].agent, Agent::ClaudeCode);
    assert_eq!(beta.installs[0].in_sync, Some(false));

    let gamma = &inv.skills[2];
    assert!(gamma.canonical.is_some());
    assert!(gamma.installs.is_empty(), "canonical only");

    let own = &inv.skills[3];
    assert!(own.canonical.is_none());
    assert_eq!(own.installs.len(), 1);
    assert_eq!(own.installs[0].link, SkillLink::Native);
    assert_eq!(own.installs[0].scope, Scope::Project);
    assert_eq!(own.installs[0].project.as_deref(), Some(project.as_path()));
    assert_eq!(own.description.as_deref(), Some("Only here"));

    let stale = finding(&inv, FindingCode::SkillOutOfSync);
    assert_eq!(stale.len(), 1);
    assert!(stale[0].message.contains("beta"));
    let missing = finding(&inv, FindingCode::SkillsMissing);
    assert_eq!(missing.len(), 2);
    assert!(missing
        .iter()
        .any(|f| f.message == "Claude Code sees 2 of the 3 skills in ~/.agents/skills"));
    assert!(missing
        .iter()
        .any(|f| f.message == "Codex sees 1 of the 3 skills in ~/.agents/skills"));
}

#[test]
fn findings_sort_warnings_first_and_json_round_trips() {
    use yardmaster_agents::config::Severity;
    let inv = load();
    let first_info = inv
        .findings
        .iter()
        .position(|f| f.severity == Severity::Info);
    let last_warn = inv
        .findings
        .iter()
        .rposition(|f| f.severity == Severity::Warn);
    if let (Some(i), Some(w)) = (first_info, last_warn) {
        assert!(w < i, "warnings come before info");
    }
    let json = serde_json::to_value(&inv).unwrap();
    assert!(json["mcp"].as_array().unwrap().len() >= 8);
    assert_eq!(json["findings"][0]["severity"], "warn");
    let text = json.to_string();
    assert!(
        !text.contains("fig-test-0000"),
        "env values never leave the file"
    );
    assert!(
        !text.contains("ghp_test"),
        "env values never leave the file"
    );
}
