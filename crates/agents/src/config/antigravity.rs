//! Antigravity (Google's agent IDE and `agy`): MCP servers only, from `mcp_config.json` in
//! `~/.gemini/antigravity` and in a workspace's `.agents`, key `mcpServers`. The
//! folder sits inside Gemini CLI's `~/.gemini`, but the two share no files: Gemini
//! CLI's reader never looks in `antigravity/`, and this one never reads Gemini's
//! `settings.json`. Skills and rules are not read.

use std::path::PathBuf;

use yardmaster_core::Agent;

use super::common;
use super::{ConfigRoots, Inventory, Scope};

/// Project folders this agent lists in its own configuration (Antigravity keeps none in
/// files this module reads).
#[must_use]
pub fn known_projects(_roots: &ConfigRoots) -> Vec<PathBuf> {
    Vec::new()
}

/// Read this agent's files into the inventory.
pub(super) fn read(roots: &ConfigRoots, projects: &[PathBuf], inv: &mut Inventory) {
    if let Some(root) = &roots.antigravity {
        common::read_mcp_servers_file(
            &root.join("mcp_config.json"),
            &Agent::Antigravity,
            Scope::User,
            None,
            inv,
        );
    }
    for project in projects {
        common::read_mcp_servers_file(
            &project.join(".agents").join("mcp_config.json"),
            &Agent::Antigravity,
            Scope::Project,
            Some(project),
            inv,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Transport;
    use std::fs;

    fn tmp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "yardmaster-antigravity-{tag}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_user_and_project_servers_without_values() {
        let home = tmp("home");
        let project = home.join("proj");
        fs::create_dir_all(home.join(".gemini/antigravity")).unwrap();
        fs::create_dir_all(project.join(".agents")).unwrap();
        fs::write(
            home.join(".gemini/antigravity/mcp_config.json"),
            r#"{"mcpServers":{"files":{"command":"npx","args":["-y","fs"],"env":{"API_KEY":"secret-value-123"}}}}"#,
        )
        .unwrap();
        fs::write(
            project.join(".agents/mcp_config.json"),
            r#"{"mcpServers":{"docs":{"url":"https://example.test/mcp"}}}"#,
        )
        .unwrap();
        let mut inv = Inventory::default();
        let roots = ConfigRoots::under(&home);
        read(&roots, std::slice::from_ref(&project), &mut inv);
        assert_eq!(inv.mcp.len(), 2);
        assert!(inv.mcp.iter().all(|s| s.agent == Agent::Antigravity));
        let files = inv.mcp.iter().find(|s| s.name == "files").unwrap();
        assert_eq!(files.scope, Scope::User);
        assert_eq!(files.env_keys, vec!["API_KEY"]);
        assert!(files.has_secrets);
        let docs = inv.mcp.iter().find(|s| s.name == "docs").unwrap();
        assert_eq!(docs.scope, Scope::Project);
        assert!(matches!(docs.transport, Transport::Http { .. }));
        assert!(!format!("{inv:?}").contains("secret-value-123"));
        assert_eq!(inv.sources.len(), 2);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn missing_file_is_nothing_and_bad_json_is_a_problem() {
        let home = tmp("bad");
        let roots = ConfigRoots::under(&home);
        let mut inv = Inventory::default();
        read(&roots, &[], &mut inv);
        assert!(inv.mcp.is_empty() && inv.sources.is_empty());
        fs::create_dir_all(home.join(".gemini/antigravity")).unwrap();
        fs::write(home.join(".gemini/antigravity/mcp_config.json"), "{ nope").unwrap();
        read(&roots, &[], &mut inv);
        assert_eq!(inv.sources.len(), 1);
        assert!(inv.sources[0].problem.is_some());
        let _ = fs::remove_dir_all(&home);
    }
}
