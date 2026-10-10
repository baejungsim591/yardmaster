//! Claude Code's configuration: MCP servers from `~/.claude.json` (user level and the
//! per-project entries) and project `.mcp.json` files; permissions, hooks, and MCP
//! switches from `settings.json` and `settings.local.json` at user and project level.
//!
//! `~/.claude.json` is app-owned and holds far more than configuration (caches,
//! onboarding flags, the OAuth account); only `mcpServers` and the few project keys
//! below are read, nothing else is looked at.

use std::path::{Path, PathBuf};

use serde_json::Value;
use yardmaster_core::Agent;

use super::common::{self, display_value, str_list, Place};
use super::{ConfigRoots, Inventory, Permission, Scope};

/// Project folders Claude Code has been started in (the keys of `projects` in
/// `~/.claude.json`).
#[must_use]
pub fn known_projects(roots: &ConfigRoots) -> Vec<PathBuf> {
    let Some(path) = roots.claude_json.as_deref() else {
        return Vec::new();
    };
    let Ok(Some(value)) = common::read_json(path) else {
        return Vec::new();
    };
    value
        .get("projects")
        .and_then(Value::as_object)
        .map(|projects| projects.keys().map(PathBuf::from).collect())
        .unwrap_or_default()
}

/// Read Claude Code's files into the inventory.
pub(super) fn read(roots: &ConfigRoots, projects: &[PathBuf], inv: &mut Inventory) {
    let state = roots
        .claude_json
        .as_deref()
        .and_then(|path| read_state(path, inv));
    if let Some(root) = roots.claude.as_deref() {
        for name in ["settings.json", "settings.local.json"] {
            read_settings(&root.join(name), Scope::User, None, inv);
        }
    }
    for project in projects {
        let entry = state
            .as_ref()
            .and_then(|s| s.get("projects"))
            .and_then(|p| p.get(project.to_string_lossy().as_ref()));
        let disabled = entry
            .map(|e| str_list(e.get("disabledMcpjsonServers")))
            .unwrap_or_default();
        read_mcp_json(&project.join(".mcp.json"), project, &disabled, inv);
        read_settings(
            &project.join(".claude").join("settings.json"),
            Scope::Project,
            Some(project),
            inv,
        );
        read_settings(
            &project.join(".claude").join("settings.local.json"),
            Scope::Local,
            Some(project),
            inv,
        );
    }
}

/// `~/.claude.json`: user-level `mcpServers`, and per project `mcpServers`,
/// `allowedTools`, and `hasTrustDialogAccepted`. Returns the parsed file so the
/// per-project switches can be consulted while reading `.mcp.json` files.
fn read_state(path: &Path, inv: &mut Inventory) -> Option<Value> {
    let place = Place::new(Agent::ClaudeCode, Scope::User, None, path.to_path_buf());
    let value = match common::read_json(path) {
        Ok(Some(value)) => value,
        Ok(None) => return None,
        Err(problem) => {
            common::record_source(inv, &place, Some(problem));
            return None;
        }
    };
    common::record_source(inv, &place, None);
    if let Some(map) = value.get("mcpServers").and_then(Value::as_object) {
        inv.mcp.extend(common::mcp_from_json(map, &place, &[]));
    }
    if let Some(projects) = value.get("projects").and_then(Value::as_object) {
        for (folder, entry) in projects {
            let project = PathBuf::from(folder);
            let local = Place::new(
                Agent::ClaudeCode,
                Scope::Local,
                Some(&project),
                path.to_path_buf(),
            );
            if let Some(map) = entry.get("mcpServers").and_then(Value::as_object) {
                inv.mcp.extend(common::mcp_from_json(map, &local, &[]));
            }
            let allowed = str_list(entry.get("allowedTools"));
            if !allowed.is_empty() {
                inv.permissions
                    .push(permission(&local, "allowedTools", allowed));
            }
            if let Some(trusted) = entry.get("hasTrustDialogAccepted").and_then(Value::as_bool) {
                inv.permissions.push(permission(
                    &local,
                    "hasTrustDialogAccepted",
                    vec![trusted.to_string()],
                ));
            }
        }
    }
    Some(value)
}

/// A project's `.mcp.json` (shared, checked in). `disabled` names the servers the
/// user turned off for this project in `~/.claude.json`.
fn read_mcp_json(path: &Path, project: &Path, disabled: &[String], inv: &mut Inventory) {
    let place = Place::new(
        Agent::ClaudeCode,
        Scope::Project,
        Some(project),
        path.to_path_buf(),
    );
    match common::read_json(path) {
        Ok(Some(value)) => {
            common::record_source(inv, &place, None);
            if let Some(map) = value.get("mcpServers").and_then(Value::as_object) {
                inv.mcp.extend(common::mcp_from_json(map, &place, disabled));
            }
        }
        Ok(None) => {}
        Err(problem) => common::record_source(inv, &place, Some(problem)),
    }
}

/// A `settings.json` / `settings.local.json`: `permissions.*`, the MCP switches, and
/// `hooks`.
fn read_settings(path: &Path, scope: Scope, project: Option<&Path>, inv: &mut Inventory) {
    let place = Place::new(Agent::ClaudeCode, scope, project, path.to_path_buf());
    let value = match common::read_json(path) {
        Ok(Some(value)) => value,
        Ok(None) => return,
        Err(problem) => {
            common::record_source(inv, &place, Some(problem));
            return;
        }
    };
    common::record_source(inv, &place, None);
    if let Some(perms) = value.get("permissions").and_then(Value::as_object) {
        for key in [
            "defaultMode",
            "allow",
            "ask",
            "deny",
            "additionalDirectories",
            "disableBypassPermissionsMode",
        ] {
            if let Some(v) = perms.get(key) {
                let values = match v {
                    Value::Array(_) => str_list(Some(v)),
                    other => vec![display_value(other)],
                };
                inv.permissions
                    .push(permission(&place, &format!("permissions.{key}"), values));
            }
        }
    }
    for key in [
        "enableAllProjectMcpServers",
        "enabledMcpjsonServers",
        "disabledMcpjsonServers",
    ] {
        if let Some(v) = value.get(key) {
            let values = match v {
                Value::Array(_) => str_list(Some(v)),
                other => vec![display_value(other)],
            };
            inv.permissions.push(permission(&place, key, values));
        }
    }
    if let Some(hooks) = value.get("hooks") {
        inv.hooks.extend(common::hooks_from_json(hooks, &place));
    }
}

fn permission(place: &Place, setting: &str, values: Vec<String>) -> Permission {
    Permission {
        agent: place.agent.clone(),
        scope: place.scope,
        project: place.project.clone(),
        source: place.source.clone(),
        setting: setting.to_owned(),
        values,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn project_mcp_json_honours_the_disabled_list() {
        let dir =
            std::env::temp_dir().join(format!("yardmaster-claude-cfg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let project = dir.join("proj");
        fs::create_dir_all(&project).unwrap();
        let state = format!(
            r#"{{ "projects": {{ {:?}: {{ "disabledMcpjsonServers": ["noisy"] }} }} }}"#,
            project.to_string_lossy()
        );
        fs::write(dir.join(".claude.json"), state).unwrap();
        fs::write(
            project.join(".mcp.json"),
            r#"{ "mcpServers": { "noisy": { "command": "x" }, "quiet": { "command": "y" } } }"#,
        )
        .unwrap();
        let roots = ConfigRoots::under(&dir);
        let mut inv = Inventory::default();
        read(&roots, std::slice::from_ref(&project), &mut inv);
        let by_name = |n: &str| inv.mcp.iter().find(|s| s.name == n).unwrap();
        assert!(!by_name("noisy").enabled);
        assert!(by_name("quiet").enabled);
        assert_eq!(by_name("quiet").scope, Scope::Project);
        assert_eq!(known_projects(&roots), vec![project.clone()]);
        assert_eq!(inv.sources.len(), 2);

        fs::write(project.join(".mcp.json"), "{ not json").unwrap();
        let mut inv = Inventory::default();
        read(&roots, &[project], &mut inv);
        let broken = inv
            .sources
            .iter()
            .find(|s| s.path.ends_with(".mcp.json"))
            .unwrap();
        assert!(broken
            .problem
            .as_deref()
            .unwrap()
            .starts_with("not valid JSON"));
        let _ = fs::remove_dir_all(&dir);
    }
}
