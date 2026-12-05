//! OpenCode (sst/opencode): `opencode.json` / `opencode.jsonc` (JSON with comments and
//! trailing commas) in `~/.config/opencode` (the same place on every OS), at the root of
//! a project, and in a project's `.opencode/` folder. MCP servers, and the permission
//! rules that loosen or tighten what the agent may do.
//!
//! OpenCode has two generations of this file and both are read:
//!
//! | | V1 | V2 |
//! |---|---|---|
//! | MCP servers | `mcp.<name>`, `enabled` (default true) | `mcp.servers.<name>`, `disabled` (default false) |
//! | Permissions | `permission`: a string, or tool → action or tool → pattern → action | `permissions`: an array of `{action, resource, effect}` |
//! | Shell tool | `bash` (newer V1 docs: `shell`) | `shell` |
//!
//! In both, a local server's `command` is one array (the executable, then its
//! arguments), its variables are `environment`, and a remote server has a `url` and
//! `headers`. Values (variables, headers, OAuth secrets) are never copied out: only the
//! key names, and whether a value in the file looks like a credential. A value written
//! as an `{env:NAME}` or `{file:path}` substitution is a reference to a credential that
//! lives somewhere else, so it does not count.

use std::path::{Path, PathBuf};

use serde_json::Value;
use yardmaster_core::redact::redact_text;
use yardmaster_core::Agent;

use super::common::{self, Place};
use super::{ConfigRoots, Inventory, McpServer, Permission, Scope, Transport};

/// Both spellings are read; OpenCode merges them when both exist.
const CONFIG_FILES: [&str; 2] = ["opencode.json", "opencode.jsonc"];

/// Read this agent's files into the inventory.
pub(super) fn read(roots: &ConfigRoots, projects: &[PathBuf], inv: &mut Inventory) {
    if let Some(root) = &roots.opencode {
        for name in CONFIG_FILES {
            read_config(&root.join(name), Scope::User, None, inv);
        }
    }
    for project in projects {
        for dir in [project.clone(), project.join(".opencode")] {
            for name in CONFIG_FILES {
                read_config(&dir.join(name), Scope::Project, Some(project), inv);
            }
        }
    }
}

fn read_config(path: &Path, scope: Scope, project: Option<&Path>, inv: &mut Inventory) {
    let place = Place::new(Agent::OpenCode, scope, project, path.to_path_buf());
    let json = match common::read_jsonc(path) {
        Ok(None) => return,
        Ok(Some(json)) => json,
        Err(problem) => {
            common::record_source(inv, &place, Some(problem));
            return;
        }
    };
    common::record_source(inv, &place, None);
    inv.mcp.extend(mcp_servers(&json, &place));
    inv.permissions.extend(permissions(&json, &place));
}

/// A V1 server entry has a string `type`; a V2 `servers` map does not (a V1 server that
/// happens to be named `servers` does).
fn is_server_entry(value: &Value) -> bool {
    value.get("type").is_some_and(Value::is_string)
}

/// Every server under `mcp`: the V2 `mcp.servers` map and the V1 flat entries. Entries
/// without a `type` in the flat form are overrides of another file's server (or
/// OpenCode's own settings such as `timeout`), not servers.
fn mcp_servers(json: &Value, place: &Place) -> Vec<McpServer> {
    let Some(mcp) = json.get("mcp").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let v2 = mcp
        .get("servers")
        .filter(|servers| !is_server_entry(servers))
        .and_then(Value::as_object);
    if let Some(servers) = v2 {
        for (name, entry) in servers.iter().filter(|(_, e)| e.is_object()) {
            out.push(mcp_server(name, entry, place));
        }
    }
    for (name, entry) in mcp {
        if (v2.is_some() && name == "servers") || !is_server_entry(entry) {
            continue;
        }
        out.push(mcp_server(name, entry, place));
    }
    out
}

fn mcp_server(name: &str, entry: &Value, place: &Place) -> McpServer {
    let string = |k: &str| {
        entry
            .get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let kind = string("type").map(str::to_ascii_lowercase);
    let command = common::str_list(entry.get("command"));
    let url = string("url").map(str::to_owned);
    let transport = match (kind.as_deref(), command.split_first(), url) {
        (Some("remote"), _, Some(url)) | (None, None, Some(url)) => Transport::Http { url },
        (Some("local") | None, Some((program, args)), _) => Transport::Stdio {
            command: program.clone(),
            args: args.to_vec(),
        },
        _ => Transport::Unknown,
    };

    let mut has_secrets = false;
    let mut env_keys = Vec::new();
    for field in ["environment", "headers"] {
        if let Some(map) = entry.get(field).and_then(Value::as_object) {
            for (key, value) in map {
                env_keys.push(key.clone());
                has_secrets |= value.as_str().is_some_and(|v| is_secret(key, v));
            }
        }
    }
    env_keys.sort();
    env_keys.dedup();
    if let Some(oauth) = entry.get("oauth").and_then(Value::as_object) {
        for key in ["clientSecret", "client_secret"] {
            has_secrets |= oauth
                .get(key)
                .and_then(Value::as_str)
                .is_some_and(|v| is_secret(key, v));
        }
    }

    let enabled = entry
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(true)
        && !entry
            .get("disabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    McpServer {
        agent: Agent::OpenCode,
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

/// A credential written into the file, not a reference to one kept elsewhere.
fn is_secret(key: &str, value: &str) -> bool {
    let reference = value.contains("{env:") || value.contains("{file:");
    !reference && common::looks_secret(key, value)
}

/// One row per permission setting: V1 `permission` (a string is the row `permission`; an
/// object gives one row per tool) and V2 `permissions` (one row per action). Object and
/// array rules become `pattern: action` / `resource: effect` strings.
fn permissions(json: &Value, place: &Place) -> Vec<Permission> {
    let row = |setting: &str, values: Vec<String>| Permission {
        agent: Agent::OpenCode,
        scope: place.scope,
        project: place.project.clone(),
        source: place.source.clone(),
        setting: setting.to_owned(),
        values: values.iter().map(|v| redact_text(v)).collect(),
    };
    let mut out = Vec::new();
    match json.get("permission") {
        Some(Value::String(action)) => out.push(row("permission", vec![action.clone()])),
        Some(Value::Object(tools)) => {
            for (tool, rule) in tools {
                out.push(row(tool, rule_values(rule)));
            }
        }
        _ => {}
    }
    if let Some(rules) = json.get("permissions").and_then(Value::as_array) {
        for (action, values) in action_rules(rules) {
            out.push(row(&action, values));
        }
    }
    out
}

/// A V1 tool's rule: an action, or patterns mapped to actions.
fn rule_values(rule: &Value) -> Vec<String> {
    match rule {
        Value::Object(patterns) => patterns
            .iter()
            .map(|(pattern, action)| format!("{pattern}: {}", common::display_value(action)))
            .collect(),
        other => vec![common::display_value(other)],
    }
}

/// V2 rules grouped by action in the order the actions first appear; each action keeps
/// its rules in file order, which is the order OpenCode evaluates them in (the last
/// match wins).
fn action_rules(rules: &[Value]) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for rule in rules {
        let (Some(action), Some(effect)) = (
            rule.get("action").and_then(Value::as_str),
            rule.get("effect").and_then(Value::as_str),
        ) else {
            continue;
        };
        let resource = rule.get("resource").and_then(Value::as_str).unwrap_or("*");
        let value = format!("{resource}: {effect}");
        match out.iter_mut().find(|(a, _)| a == action) {
            Some((_, values)) => values.push(value),
            None => out.push((action.to_owned(), vec![value])),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    fn place(scope: Scope) -> Place {
        Place::new(
            Agent::OpenCode,
            scope,
            None,
            PathBuf::from("/c/opencode.jsonc"),
        )
    }

    fn servers(json: &Value) -> Vec<McpServer> {
        mcp_servers(json, &place(Scope::User))
    }

    #[test]
    fn v1_local_and_remote_servers() {
        let found = servers(&json!({
            "mcp": {
                "figma": {
                    "type": "local",
                    "command": ["/usr/local/bin/npx", "-y", "figma-developer-mcp"],
                    "environment": { "FIGMA_API_KEY": "fake-value", "HOME": "/u" }
                },
                "docs": {
                    "type": "remote",
                    "url": "https://mcp.example.com/mcp",
                    "headers": { "Authorization": "Bearer fake-value" },
                    "enabled": false
                }
            }
        }));
        assert_eq!(found.len(), 2);
        let docs = &found[0];
        assert_eq!(docs.name, "docs");
        assert_eq!(
            docs.transport,
            Transport::Http {
                url: "https://mcp.example.com/mcp".into()
            }
        );
        assert!(!docs.enabled);
        assert!(docs.has_secrets);
        assert_eq!(docs.env_keys, vec!["Authorization"]);
        assert_eq!(docs.identity, "https://mcp.example.com/mcp");
        let figma = &found[1];
        assert_eq!(
            figma.transport,
            Transport::Stdio {
                command: "/usr/local/bin/npx".into(),
                args: vec!["-y".into(), "figma-developer-mcp".into()]
            }
        );
        assert!(figma.enabled, "enabled defaults to true");
        assert!(figma.has_secrets);
        assert_eq!(figma.env_keys, vec!["FIGMA_API_KEY", "HOME"]);
        assert_eq!(figma.identity, "npx -y figma-developer-mcp");
        assert_eq!(figma.agent, Agent::OpenCode);
        assert_eq!(figma.scope, Scope::User);
    }

    #[test]
    fn v2_servers_use_disabled() {
        let found = servers(&json!({
            "mcp": {
                "timeout": 5000,
                "servers": {
                    "playwright": { "type": "local", "command": ["bunx", "@playwright/mcp"] },
                    "off": { "type": "remote", "url": "https://x.example/mcp", "disabled": true }
                }
            }
        }));
        assert_eq!(found.len(), 2);
        let off = found.iter().find(|s| s.name == "off").unwrap();
        assert!(!off.enabled);
        let playwright = found.iter().find(|s| s.name == "playwright").unwrap();
        assert!(playwright.enabled);
        assert_eq!(playwright.identity, "bunx @playwright/mcp");
        assert!(found
            .iter()
            .all(|s| s.name != "servers" && s.name != "timeout"));
    }

    #[test]
    fn v1_server_may_be_called_servers_and_overrides_are_not_servers() {
        let found = servers(&json!({
            "mcp": {
                "servers": { "type": "local", "command": ["x"] },
                "other": { "enabled": false }
            }
        }));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "servers");
        let found = servers(&json!({ "mcp": [] }));
        assert!(found.is_empty(), "{found:?}");
        let found = servers(&json!({}));
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn unusual_servers_degrade_to_unknown() {
        let found = servers(&json!({
            "mcp": {
                "a": { "type": "local" },
                "b": { "type": "remote", "command": ["x"] },
                "c": { "type": "local", "command": [] }
            }
        }));
        assert!(found.iter().all(|s| s.transport == Transport::Unknown));
    }

    #[test]
    fn references_and_empty_values_are_not_secrets() {
        let found = servers(&json!({
            "mcp": {
                "ref": {
                    "type": "remote",
                    "url": "https://x.example/mcp",
                    "headers": {
                        "CONTEXT7_API_KEY": "{env:CONTEXT7_API_KEY}",
                        "Authorization": "Bearer {env:MCP_API_KEY}",
                        "X-Token": "{file:~/.secrets/token}"
                    }
                },
                "empty": {
                    "type": "local",
                    "command": ["x"],
                    "environment": { "API_TOKEN": "" }
                },
                "oauth": {
                    "type": "remote",
                    "url": "https://y.example/mcp",
                    "oauth": { "clientId": "abc", "clientSecret": "fake-value" }
                },
                "oauth_ref": {
                    "type": "remote",
                    "url": "https://z.example/mcp",
                    "oauth": { "client_secret": "{env:SECRET}" }
                }
            }
        }));
        let by = |n: &str| found.iter().find(|s| s.name == n).unwrap();
        assert!(!by("ref").has_secrets);
        assert_eq!(
            by("ref").env_keys,
            vec!["Authorization", "CONTEXT7_API_KEY", "X-Token"]
        );
        assert!(!by("empty").has_secrets);
        assert!(by("oauth").has_secrets);
        let got = &by("oauth").env_keys;
        assert!(got.is_empty(), "{got:?}");
        assert!(!by("oauth_ref").has_secrets);
    }

    fn rows(json: &Value) -> Vec<(String, Vec<String>)> {
        permissions(json, &place(Scope::User))
            .into_iter()
            .map(|p| (p.setting, p.values))
            .collect()
    }

    #[test]
    fn v1_permission_object_gives_a_row_per_tool() {
        let r = rows(&json!({
            "permission": {
                "edit": "ask",
                "bash": { "*": "allow", "rm *": "deny" },
                "webfetch": "deny"
            }
        }));
        assert_eq!(
            r,
            vec![
                (
                    "bash".to_owned(),
                    vec!["*: allow".to_owned(), "rm *: deny".to_owned()]
                ),
                ("edit".to_owned(), vec!["ask".to_owned()]),
                ("webfetch".to_owned(), vec!["deny".to_owned()]),
            ]
        );
    }

    #[test]
    fn v1_permission_string_is_one_row() {
        assert_eq!(
            rows(&json!({ "permission": "allow" })),
            vec![("permission".to_owned(), vec!["allow".to_owned()])]
        );
        let got = rows(&json!({ "permission": 3 }));
        assert!(got.is_empty(), "{got:?}");
        let got = rows(&json!({}));
        assert!(got.is_empty(), "{got:?}");
    }

    #[test]
    fn v2_permissions_group_rules_by_action_in_order() {
        let r = rows(&json!({
            "permissions": [
                { "action": "shell", "resource": "*", "effect": "ask" },
                { "action": "edit", "resource": "src/**", "effect": "allow" },
                { "action": "shell", "resource": "git status *", "effect": "allow" },
                { "action": "shell", "resource": "rm *" },
                { "resource": "x", "effect": "deny" }
            ]
        }));
        assert_eq!(
            r,
            vec![
                (
                    "shell".to_owned(),
                    vec!["*: ask".to_owned(), "git status *: allow".to_owned()]
                ),
                ("edit".to_owned(), vec!["src/**: allow".to_owned()]),
            ]
        );
    }

    #[test]
    fn permission_patterns_pass_through_redaction() {
        let r = rows(&json!({
            "permission": { "bash": { "curl -H sk-ant-api03-abcdefghijklmnopqrstuvwxyz *": "allow" } }
        }));
        assert!(!r[0].1[0].contains("abcdefghijklmnopqrstuvwxyz"));
    }

    #[test]
    fn reads_user_and_project_files_and_reports_unreadable_ones() {
        let dir = std::env::temp_dir().join(format!("yardmaster-opencode-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let project = dir.join("proj");
        fs::create_dir_all(dir.join(".config/opencode")).unwrap();
        fs::create_dir_all(project.join(".opencode")).unwrap();
        fs::write(
            dir.join(".config/opencode/opencode.jsonc"),
            "{\n  // comment\n  \"permission\": \"allow\",\n}\n",
        )
        .unwrap();
        fs::write(
            project.join("opencode.json"),
            r#"{ "mcp": { "a": { "type": "local", "command": ["x"] } } }"#,
        )
        .unwrap();
        fs::write(
            project.join(".opencode/opencode.jsonc"),
            "{ \"mcp\": { oops } }",
        )
        .unwrap();

        let roots = ConfigRoots::under(&dir);
        let mut inv = Inventory::default();
        read(&roots, std::slice::from_ref(&project), &mut inv);

        assert_eq!(inv.sources.len(), 3);
        let broken: Vec<_> = inv.sources.iter().filter(|s| s.problem.is_some()).collect();
        assert_eq!(broken.len(), 1);
        assert!(broken[0].path.ends_with(".opencode/opencode.jsonc"));
        assert!(broken[0]
            .problem
            .as_deref()
            .unwrap()
            .starts_with("not valid JSON"));
        assert_eq!(inv.permissions.len(), 1);
        assert_eq!(inv.permissions[0].scope, Scope::User);
        assert_eq!(inv.mcp.len(), 1);
        assert_eq!(inv.mcp[0].scope, Scope::Project);
        assert_eq!(inv.mcp[0].project.as_deref(), Some(project.as_path()));
        let _ = fs::remove_dir_all(&dir);
    }
}
