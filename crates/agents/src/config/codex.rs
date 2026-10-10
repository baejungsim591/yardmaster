//! Codex: `config.toml` (MCP servers, approval and sandbox settings, trusted projects)
//! and `hooks.json`, at user level and inside projects (`<project>/.codex/`).

use std::path::{Path, PathBuf};

use toml::{Table, Value};
use yardmaster_core::Agent;

use super::common::{self, Place};
use super::{ConfigRoots, Inventory, McpServer, Permission, Scope, Transport};

/// Project folders this agent lists in its own configuration (the `[projects]` table
/// of the user's `config.toml`).
#[must_use]
pub fn known_projects(roots: &ConfigRoots) -> Vec<PathBuf> {
    let Some(root) = &roots.codex else {
        return Vec::new();
    };
    let Ok(Some(text)) = common::read_text(&root.join("config.toml")) else {
        return Vec::new();
    };
    let Ok(table) = toml::from_str::<Table>(&text) else {
        return Vec::new();
    };
    table
        .get("projects")
        .and_then(Value::as_table)
        .map(|t| t.keys().map(PathBuf::from).collect())
        .unwrap_or_default()
}

/// Read this agent's files into the inventory.
pub(super) fn read(roots: &ConfigRoots, projects: &[PathBuf], inv: &mut Inventory) {
    if let Some(root) = &roots.codex {
        read_config(&root.join("config.toml"), Scope::User, None, inv);
        read_hooks(&root.join("hooks.json"), Scope::User, None, inv);
    }
    for project in projects {
        let dir = project.join(".codex");
        read_config(&dir.join("config.toml"), Scope::Project, Some(project), inv);
        read_hooks(&dir.join("hooks.json"), Scope::Project, Some(project), inv);
    }
}

fn read_hooks(path: &Path, scope: Scope, project: Option<&Path>, inv: &mut Inventory) {
    let place = Place::new(Agent::Codex, scope, project, path.to_path_buf());
    match common::read_json(path) {
        Ok(None) => {}
        Err(problem) => common::record_source(inv, &place, Some(problem)),
        Ok(Some(json)) => {
            common::record_source(inv, &place, None);
            if let Some(hooks) = json.get("hooks") {
                inv.hooks.extend(common::hooks_from_json(hooks, &place));
            }
        }
    }
}

fn read_config(path: &Path, scope: Scope, project: Option<&Path>, inv: &mut Inventory) {
    let place = Place::new(Agent::Codex, scope, project, path.to_path_buf());
    let text = match common::read_text(path) {
        Ok(None) => return,
        Ok(Some(text)) => text,
        Err(problem) => {
            common::record_source(inv, &place, Some(problem));
            return;
        }
    };
    let table = match toml::from_str::<Table>(&text) {
        Ok(table) => table,
        Err(e) => {
            common::record_source(inv, &place, Some(format!("not valid TOML: {e}")));
            return;
        }
    };
    common::record_source(inv, &place, None);

    if let Some(servers) = table.get("mcp_servers").and_then(Value::as_table) {
        for (name, entry) in servers {
            if let Some(entry) = entry.as_table() {
                inv.mcp.push(mcp_server(name, entry, &place));
            }
        }
    }
    permissions(&table, &place, inv);
    if scope == Scope::User {
        trusted_projects(&table, &place, inv);
    }
}

fn mcp_server(name: &str, entry: &Table, place: &Place) -> McpServer {
    let string = |k: &str| entry.get(k).and_then(Value::as_str).map(str::to_owned);
    let transport = match (string("command"), string("url")) {
        (Some(command), _) => Transport::Stdio {
            command,
            args: entry
                .get("args")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
        },
        (None, Some(url)) => Transport::Http { url },
        (None, None) => Transport::Unknown,
    };
    let mut env_keys = Vec::new();
    let mut has_secrets = false;
    if let Some(env) = entry.get("env").and_then(Value::as_table) {
        for (k, v) in env {
            env_keys.push(k.clone());
            if let Some(v) = v.as_str() {
                has_secrets |= common::looks_secret(k, v);
            }
        }
    }
    if let Some(var) = string("bearer_token_env_var") {
        env_keys.push(var);
    }
    if let Some(headers) = entry.get("http_headers").and_then(Value::as_table) {
        for (k, v) in headers {
            if let Some(v) = v.as_str() {
                has_secrets |= common::looks_secret(k, v);
            }
        }
    }
    if let Some(headers) = entry.get("env_http_headers").and_then(Value::as_table) {
        env_keys.extend(
            headers
                .values()
                .filter_map(Value::as_str)
                .map(str::to_owned),
        );
    }
    env_keys.sort();
    env_keys.dedup();
    McpServer {
        agent: Agent::Codex,
        name: name.to_owned(),
        scope: place.scope,
        project: place.project.clone(),
        source: place.source.clone(),
        identity: transport.identity(),
        transport,
        enabled: entry
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        env_keys,
        has_secrets,
    }
}

/// A TOML value as text: strings as-is, scalars via `to_string`, arrays comma-joined.
fn render(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Array(items) => items.iter().map(render).collect::<Vec<_>>().join(","),
        Value::Boolean(b) => b.to_string(),
        Value::Integer(i) => i.to_string(),
        Value::Float(f) => f.to_string(),
        Value::Datetime(d) => d.to_string(),
        Value::Table(_) => String::new(),
    }
}

fn permissions(table: &Table, place: &Place, inv: &mut Inventory) {
    let mut push = |setting: &str, value: &Value| {
        inv.permissions.push(Permission {
            agent: Agent::Codex,
            scope: place.scope,
            project: place.project.clone(),
            source: place.source.clone(),
            setting: setting.to_owned(),
            values: vec![render(value)],
        });
    };
    for key in ["approval_policy", "sandbox_mode"] {
        if let Some(v) = table.get(key) {
            push(key, v);
        }
    }
    for (section, key) in [
        ("sandbox_workspace_write", "network_access"),
        ("shell_environment_policy", "inherit"),
    ] {
        if let Some(v) = table
            .get(section)
            .and_then(Value::as_table)
            .and_then(|t| t.get(key))
        {
            push(&format!("{section}.{key}"), v);
        }
    }
}

fn trusted_projects(table: &Table, place: &Place, inv: &mut Inventory) {
    let Some(projects) = table.get("projects").and_then(Value::as_table) else {
        return;
    };
    for (path, entry) in projects {
        if let Some(level) = entry.get("trust_level") {
            inv.permissions.push(Permission {
                agent: Agent::Codex,
                scope: Scope::Local,
                project: Some(PathBuf::from(path)),
                source: place.source.clone(),
                setting: "trust_level".to_owned(),
                values: vec![render(level)],
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_scalars_and_arrays() {
        assert_eq!(render(&Value::String("never".into())), "never");
        assert_eq!(render(&Value::Boolean(true)), "true");
        assert_eq!(render(&Value::Integer(3)), "3");
        let arr = Value::Array(vec![Value::String("a".into()), Value::Integer(2)]);
        assert_eq!(render(&arr), "a,2");
    }

    #[test]
    fn server_never_keeps_values() {
        let table: Table = toml::from_str(
            r#"
command = "npx"
args = ["-y", "x"]
env = { MY_TOKEN = "abc" }
bearer_token_env_var = "TOK"
"#,
        )
        .unwrap();
        let place = Place::new(Agent::Codex, Scope::User, None, PathBuf::from("/c.toml"));
        let s = mcp_server("x", &table, &place);
        assert_eq!(s.env_keys, vec!["MY_TOKEN", "TOK"]);
        assert!(s.has_secrets);
        assert_eq!(s.identity, "npx -y x");
    }
}
