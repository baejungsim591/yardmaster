//! Pi (`pi-coding-agent`): `mcp.json` in `~/.pi/agent` (`$PI_CODING_AGENT_DIR`) and in
//! `<project>/.pi`, key `mcpServers`. Skills and rule files are read by `skills` and
//! `rules`.

use std::path::PathBuf;

use yardmaster_core::Agent;

use super::common;
use super::{ConfigRoots, Inventory, Scope};

/// Project folders this agent lists in its own configuration (Pi keeps none in
/// files this module reads).
#[must_use]
pub fn known_projects(_roots: &ConfigRoots) -> Vec<PathBuf> {
    Vec::new()
}

/// Read this agent's files into the inventory.
pub(super) fn read(roots: &ConfigRoots, projects: &[PathBuf], inv: &mut Inventory) {
    if let Some(root) = &roots.pi {
        common::read_mcp_servers_file(&root.join("mcp.json"), &Agent::Pi, Scope::User, None, inv);
    }
    for project in projects {
        common::read_mcp_servers_file(
            &project.join(".pi").join("mcp.json"),
            &Agent::Pi,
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
        let dir = std::env::temp_dir().join(format!("yardmaster-pi-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_user_and_project_servers_without_values() {
        let home = tmp("home");
        let project = home.join("proj");
        fs::create_dir_all(home.join(".pi/agent")).unwrap();
        fs::create_dir_all(project.join(".pi")).unwrap();
        fs::write(
            home.join(".pi/agent/mcp.json"),
            r#"{"mcpServers":{"files":{"command":"npx","args":["-y","fs"],"env":{"API_KEY":"secret-value-123"}}}}"#,
        )
        .unwrap();
        fs::write(
            project.join(".pi/mcp.json"),
            r#"{"mcpServers":{"docs":{"url":"https://example.test/mcp"}}}"#,
        )
        .unwrap();
        let mut inv = Inventory::default();
        let roots = ConfigRoots::under(&home);
        read(&roots, std::slice::from_ref(&project), &mut inv);
        assert_eq!(inv.mcp.len(), 2);
        assert!(inv.mcp.iter().all(|s| s.agent == Agent::Pi));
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
        assert!(
            inv.mcp.is_empty() && inv.sources.is_empty(),
            "expected nothing"
        );
        fs::create_dir_all(home.join(".pi/agent")).unwrap();
        fs::write(home.join(".pi/agent/mcp.json"), "{ nope").unwrap();
        read(&roots, &[], &mut inv);
        assert_eq!(inv.sources.len(), 1);
        assert!(inv.sources[0].problem.is_some());
        let _ = fs::remove_dir_all(&home);
    }
}
