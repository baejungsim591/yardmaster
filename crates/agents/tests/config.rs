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
        FindingCode::NoGuardrails,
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
        vec![
            RuleKind::ClaudeMd,
            RuleKind::ClaudeRule,
            RuleKind::AgentsMd,
            RuleKind::AgentsMd
        ],
        "user rules sort by path within the scope"
    );
    let global = &user[0];
    assert_eq!(global.lines, 4);
    assert_eq!(global.readers, vec![Agent::ClaudeCode]);
    assert!(global.imports.is_empty(), "{:?}", global.imports);
    assert_eq!(user[2].readers, vec![Agent::Codex], "~/.codex/AGENTS.md");
    assert!(user[3].path.ends_with(".config/opencode/AGENTS.md"));
    assert_eq!(user[3].readers, vec![Agent::OpenCode]);
    assert_eq!(user[3].lines, 3);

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
    assert!(!claude_md.readers.contains(&Agent::OpenCode));
    let agents_md = in_project
        .iter()
        .find(|r| r.kind == RuleKind::AgentsMd)
        .unwrap();
    assert!(agents_md.readers.contains(&Agent::OpenCode));
    assert!(agents_md.readers.contains(&Agent::Codex));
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
        vec![
            Agent::ClaudeCode,
            Agent::Codex,
            Agent::Cursor,
            Agent::GeminiCli,
            Agent::OpenCode
        ],
        "every installed agent is a host; cursor and gemini have no skills folder yet"
    );

    let names: Vec<&str> = inv.skills.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "alpha",
            "bad-skill",
            "beta",
            "gamma",
            "opencode-helper",
            "own-skill"
        ]
    );
    let skill = |name: &str| inv.skills.iter().find(|s| s.name == name).unwrap();

    let alpha = skill("alpha");
    assert_eq!(alpha.description.as_deref(), Some("Alpha skill"));
    assert!(alpha.canonical.is_some());
    assert_eq!(alpha.installs.len(), 4);
    let copies: Vec<_> = alpha
        .installs
        .iter()
        .filter(|i| !matches!(i.agent, Agent::OpenCode | Agent::GeminiCli))
        .collect();
    assert_eq!(copies.len(), 2);
    assert!(copies
        .iter()
        .all(|i| i.link == SkillLink::Copy && i.in_sync == Some(true) && i.scope == Scope::User));
    for reader in [Agent::OpenCode, Agent::GeminiCli] {
        let link = alpha.installs.iter().find(|i| i.agent == reader).unwrap();
        assert_eq!(link.link, SkillLink::Link, "it reads ~/.agents/skills");
        assert_eq!(Some(&link.path), alpha.canonical.as_ref());
    }

    let beta = skill("beta");
    assert_eq!(
        beta.description.as_deref(),
        Some("Beta skill, version 2"),
        "canonical wins"
    );
    assert_eq!(beta.installs.len(), 3);
    assert_eq!(beta.installs[0].agent, Agent::ClaudeCode);
    assert_eq!(beta.installs[0].in_sync, Some(false));

    let gamma = skill("gamma");
    assert!(gamma.canonical.is_some());
    assert_eq!(
        gamma.installs.len(),
        2,
        "canonical, read by OpenCode and Gemini CLI"
    );
    assert!(gamma.installs.iter().any(|i| i.agent == Agent::OpenCode));

    let helper = skill("opencode-helper");
    assert!(helper.canonical.is_none());
    assert_eq!(helper.installs.len(), 1);
    assert_eq!(helper.installs[0].agent, Agent::OpenCode);
    assert_eq!(helper.installs[0].link, SkillLink::Native);
    assert_eq!(helper.installs[0].scope, Scope::User);

    let own = skill("own-skill");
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
    assert_eq!(
        missing.len(),
        3,
        "OpenCode and Gemini CLI read the canonical folder themselves; Cursor is installed but has no skills folder"
    );
    assert!(missing
        .iter()
        .any(|f| f.message == "Cursor sees 0 of the 3 skills in ~/.agents/skills"));
    assert!(missing
        .iter()
        .any(|f| f.message == "Claude Code sees 2 of the 3 skills in ~/.agents/skills"));
    assert!(missing
        .iter()
        .any(|f| f.message == "Codex sees 1 of the 3 skills in ~/.agents/skills"));
}

#[test]
fn skill_problems_from_fixture() {
    use yardmaster_agents::config::SkillProblemCode as C;
    let inv = load();
    let project = fixture("config/project");

    for skill in &inv.skills {
        if skill.name == "bad-skill" {
            continue;
        }
        assert!(skill.problems.is_empty(), "{} is valid", skill.name);
    }
    let bad = inv.skills.iter().find(|s| s.name == "bad-skill").unwrap();
    let codes: Vec<C> = bad.problems.iter().map(|p| p.code).collect();
    assert_eq!(codes, vec![C::BadName, C::NameMismatch, C::NoDescription]);
    assert!(bad
        .problems
        .iter()
        .all(|p| p.path.ends_with("bad-skill/SKILL.md") && p.path.starts_with(&project)));
    assert_eq!(
        bad.problems[1].detail,
        "the name \"bad_skill\" is not the folder name \"bad-skill\""
    );

    let invalid = finding(&inv, FindingCode::SkillInvalid);
    assert_eq!(invalid.len(), 1);
    assert_eq!(invalid[0].agent, Some(Agent::ClaudeCode));
    assert_eq!(invalid[0].scope, Scope::Project);
    assert_eq!(invalid[0].project.as_deref(), Some(project.as_path()));
    assert!(invalid[0].message.contains("bad-skill"));
    assert!(invalid[0].message.ends_with("(and 2 more)"));
    let found = finding(&inv, FindingCode::SkillTooLong);
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn opencode_config_from_fixture() {
    let inv = load();
    let a = Agent::OpenCode;
    let project = fixture("config/project");

    // opencode.jsonc has comments and trailing commas.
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
    assert!(figma.enabled, "enabled defaults to true");
    assert_eq!(figma.scope, Scope::User);

    let atlassian = server(&inv, &a, "atlassian");
    assert_eq!(
        atlassian.transport,
        Transport::Http {
            url: "https://mcp.atlassian.com/v1/mcp".into()
        }
    );
    assert_eq!(atlassian.env_keys, vec!["Authorization"]);
    assert!(atlassian.has_secrets);
    assert!(!atlassian.enabled);

    // opencode.json at the project root.
    let local = server(&inv, &a, "opencode-local");
    assert_eq!(local.scope, Scope::Project);
    assert_eq!(local.project.as_deref(), Some(project.as_path()));
    assert!(!local.has_secrets);

    // The same server written in four agents' files is one group.
    let groups = inv.mcp_groups();
    let group = groups
        .iter()
        .find(|g| g.key == "https://mcp.atlassian.com/v1/mcp")
        .unwrap();
    assert!(group.agents.contains(&Agent::OpenCode));

    let perm = |setting: &str, scope: Scope| {
        inv.permissions
            .iter()
            .find(|p| p.agent == a && p.setting == setting && p.scope == scope)
            .unwrap_or_else(|| panic!("no {setting} in {scope:?}"))
    };
    assert_eq!(perm("bash", Scope::User).values, vec!["allow"]);
    assert_eq!(perm("edit", Scope::User).values, vec!["ask"]);
    assert_eq!(
        perm("webfetch", Scope::User).values,
        vec!["*: ask", "https://docs.example.invalid/*: allow"]
    );
    let project_bash = perm("bash", Scope::Project);
    assert_eq!(project_bash.values, vec!["*: ask", "git *: allow"]);
    assert_eq!(project_bash.project.as_deref(), Some(project.as_path()));
    assert!(project_bash.source.ends_with(".opencode/opencode.jsonc"));

    // `bash: allow` at user level is a blanket allow; the project's `*: ask` is not.
    let blanket: Vec<_> = inv
        .findings
        .iter()
        .filter(|f| f.agent.as_ref() == Some(&a) && f.code == FindingCode::BlanketAllow)
        .collect();
    assert_eq!(blanket.len(), 1);
    assert_eq!(blanket[0].scope, Scope::User);
    assert!(blanket[0]
        .source
        .ends_with(".config/opencode/opencode.jsonc"));
    let secrets = inv
        .findings
        .iter()
        .filter(|f| f.agent.as_ref() == Some(&a) && f.code == FindingCode::PlainSecret)
        .count();
    assert_eq!(secrets, 2, "figma's variable and atlassian's header");

    // Every file read is a source, and none failed to parse.
    let mut files: Vec<String> = inv
        .sources
        .iter()
        .filter(|s| s.agent == a)
        .inspect(|s| assert!(s.problem.is_none(), "{:?}", s.problem))
        .map(|s| s.path.to_string_lossy().replace('\\', "/"))
        .collect();
    files.sort();
    assert_eq!(files.len(), 3);
    assert!(files
        .iter()
        .any(|f| f.ends_with("home/.config/opencode/opencode.jsonc")));
    assert!(files.iter().any(|f| f.ends_with("project/opencode.json")));
    assert!(files
        .iter()
        .any(|f| f.ends_with("project/.opencode/opencode.jsonc")));

    // Key names are reported, values never are.
    let text = serde_json::to_string(&inv).unwrap();
    assert!(text.contains("FIGMA_API_KEY") && text.contains("Authorization"));
    assert!(
        !text.contains("fake-value"),
        "env and header values stay in the file"
    );
    assert!(!text.contains("Bearer"));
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
    assert!(
        !text.contains("fake-value"),
        "OpenCode env and header values never leave the file"
    );
}

fn agents_inventory() -> Inventory {
    inventory(
        &ConfigRoots::under(fixture("config/agents-home")),
        &[fixture("config/agents-project")],
    )
}

#[test]
fn pi_qwen_kimi_antigravity_mcp_from_fixture() {
    let inv = agents_inventory();

    let pi = server(&inv, &Agent::Pi, "pi-files");
    assert_eq!(pi.scope, Scope::User);
    assert_eq!(pi.env_keys, vec!["PI_API_KEY"]);
    assert!(pi.has_secrets);
    assert_eq!(server(&inv, &Agent::Pi, "pi-project").scope, Scope::Project);

    let remote = server(&inv, &Agent::QwenCode, "qwen-remote");
    assert!(matches!(remote.transport, Transport::Sse { .. }));
    assert!(remote.has_secrets);
    assert!(matches!(
        server(&inv, &Agent::QwenCode, "qwen-http").transport,
        Transport::Http { .. }
    ));
    assert_eq!(
        server(&inv, &Agent::QwenCode, "qwen-project").scope,
        Scope::Project
    );
    assert!(has_finding(&inv, &Agent::QwenCode, FindingCode::TrustedMcp));
    assert!(!has_finding(
        &inv,
        &Agent::GeminiCli,
        FindingCode::TrustedMcp
    ));

    assert!(matches!(
        server(&inv, &Agent::KimiCode, "kimi-stream").transport,
        Transport::Sse { .. }
    ));
    assert!(server(&inv, &Agent::KimiCode, "kimi-local").has_secrets);
    assert_eq!(
        server(&inv, &Agent::KimiCode, "kimi-project").scope,
        Scope::Project
    );

    let agy = server(&inv, &Agent::Antigravity, "agy-docs");
    assert_eq!(agy.env_keys, vec!["AGY_KEY"]);
    assert_eq!(
        server(&inv, &Agent::Antigravity, "agy-workspace").scope,
        Scope::Project
    );

    // ~/.gemini is shared: neither agent picks up the other's servers.
    assert!(inv
        .mcp
        .iter()
        .filter(|s| s.agent == Agent::GeminiCli)
        .all(|s| s.name == "gemini-only"));
    assert_eq!(
        inv.mcp
            .iter()
            .filter(|s| s.agent == Agent::Antigravity)
            .count(),
        2
    );

    let text = serde_json::to_value(&inv).unwrap().to_string();
    for value in ["fake-value", "fake-token"] {
        assert!(!text.contains(value), "{value} leaked");
    }
}

#[test]
fn pi_qwen_kimi_rules_and_drift_from_fixture() {
    use yardmaster_agents::config::{DriftState, RuleKind};
    let inv = agents_inventory();
    let project = fixture("config/agents-project");

    let user: Vec<_> = inv
        .rules
        .iter()
        .filter(|r| r.scope == Scope::User)
        .collect();
    let readers = |kind: RuleKind, name: &str| {
        user.iter()
            .find(|r| {
                // `/` in `name`, `\` on Windows paths.
                r.kind == kind && r.path.to_string_lossy().replace('\\', "/").contains(name)
            })
            .unwrap_or_else(|| panic!("no {name}"))
            .readers
            .clone()
    };
    assert_eq!(readers(RuleKind::AgentsMd, ".pi/agent"), vec![Agent::Pi]);
    assert_eq!(
        readers(RuleKind::AgentsMd, ".kimi-code"),
        vec![Agent::KimiCode]
    );
    assert_eq!(readers(RuleKind::QwenMd, ".qwen"), vec![Agent::QwenCode]);

    let agents_md = inv
        .rules
        .iter()
        .find(|r| r.project.as_deref() == Some(project.as_path()) && r.kind == RuleKind::AgentsMd)
        .unwrap();
    for agent in [Agent::Pi, Agent::QwenCode, Agent::KimiCode] {
        assert!(agents_md.readers.contains(&agent), "{agent:?}");
    }
    let claude_md = inv
        .rules
        .iter()
        .find(|r| r.project.as_deref() == Some(project.as_path()) && r.kind == RuleKind::ClaudeMd)
        .unwrap();
    assert!(claude_md.readers.contains(&Agent::Pi));

    let drift: Vec<_> = inv
        .drift
        .iter()
        .filter(|d| d.project.as_deref() == Some(project.as_path()))
        .collect();
    assert_eq!(drift.len(), 2);
    let state_of = |left: &str| {
        drift
            .iter()
            .find(|d| d.left.file_name().unwrap() == left)
            .unwrap()
            .state
    };
    assert_eq!(state_of("CLAUDE.md"), DriftState::Different);
    assert_eq!(state_of("QWEN.md"), DriftState::Same);
}

#[test]
fn pi_qwen_kimi_skills_from_fixture() {
    use yardmaster_agents::config::SkillLink;
    let inv = agents_inventory();
    let hosts: Vec<Agent> = inv.skill_hosts.iter().map(|h| h.agent.clone()).collect();
    assert_eq!(
        hosts,
        vec![
            Agent::GeminiCli,
            Agent::KimiCode,
            Agent::Pi,
            Agent::QwenCode
        ]
    );

    for (name, agent) in [
        ("pi-own", Agent::Pi),
        ("qwen-own", Agent::QwenCode),
        ("kimi-own", Agent::KimiCode),
    ] {
        let skill = inv.skills.iter().find(|s| s.name == name).unwrap();
        assert_eq!(skill.installs.len(), 1, "{name}");
        assert_eq!(skill.installs[0].agent, agent);
        assert_eq!(skill.installs[0].link, SkillLink::Native);
    }
    let shared = inv.skills.iter().find(|s| s.name == "shared").unwrap();
    let mut agents: Vec<Agent> = shared.installs.iter().map(|i| i.agent.clone()).collect();
    agents.sort_by_key(Agent::label);
    assert_eq!(
        agents,
        vec![
            Agent::GeminiCli,
            Agent::KimiCode,
            Agent::Pi,
            Agent::QwenCode
        ],
        "sorted by label"
    );
    assert!(shared.installs.iter().all(|i| i.link == SkillLink::Link));
}

#[test]
fn rule_tokens_budgets_and_remove_lines_from_fixture() {
    let inv = load();
    let a = Agent::ClaudeCode;

    // Every rule file has an estimate: a quarter of its characters, rounded up.
    assert!(!inv.rules.is_empty());
    for rule in &inv.rules {
        let text = std::fs::read_to_string(&rule.path).unwrap();
        assert_eq!(
            rule.tokens,
            (text.chars().count() as u64).div_ceil(4),
            "{}",
            rule.path.display()
        );
    }
    let user = inv
        .rules
        .iter()
        .find(|r| r.scope == Scope::User && r.readers.contains(&a))
        .unwrap();
    assert!(user.reach.every_project);
    let project_rule = inv
        .rules
        .iter()
        .find(|r| r.scope == Scope::Project && r.readers.contains(&a))
        .unwrap();
    assert!(!project_rule.reach.every_project);
    assert!(project_rule
        .reach
        .projects
        .contains(&fixture("config/project")));

    // The project's budget adds the user-level file, the project's own, and the skills.
    let budget = inv
        .budgets
        .iter()
        .find(|b| b.project == fixture("config/project"))
        .unwrap();
    let claude = budget.agents.iter().find(|b| b.agent == a).unwrap();
    assert!(claude.rules.iter().any(|r| r.path == user.path));
    assert!(claude.rules.iter().any(|r| r.path == project_rule.path));
    assert_eq!(
        claude.total_tokens,
        claude.rule_tokens + claude.skills_tokens
    );
    assert!(claude.rule_tokens >= user.tokens + project_rule.tokens);
    assert!(claude.label().starts_with('~'));

    // A broad setting offers the exact line to remove.
    assert!(has_finding(&inv, &a, FindingCode::SkipPermissionPrompt));
    let lines: Vec<&str> = inv
        .findings
        .iter()
        .filter(|f| f.agent.as_ref() == Some(&a))
        .filter_map(|f| inv.remove_line(f))
        .collect();
    assert!(lines.contains(&"\"defaultMode\": \"bypassPermissions\""));
    assert!(lines.contains(&"\"Bash\""));
    assert!(lines.contains(&"\"skipDangerousModePermissionPrompt\": true"));
}
