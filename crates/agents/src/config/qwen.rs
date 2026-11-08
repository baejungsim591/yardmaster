//! Qwen Code (a Gemini CLI fork): `settings.json` in `~/.qwen` (`$QWEN_HOME`) and in
//! `<project>/.qwen`, in Gemini's format: MCP servers (`url` is SSE, `httpUrl` is
//! streamable HTTP), hooks, `trust`, and the settings that loosen confirmation or
//! sandboxing. Parsed by the Gemini reader, attributed to Qwen Code. Skills and rule
//! files (`QWEN.md`, `AGENTS.md`) are read by `skills` and `rules`.

use std::path::PathBuf;

use yardmaster_core::Agent;

use super::gemini::read_settings;
use super::{ConfigRoots, Inventory, Scope};

/// Project folders this agent lists in its own configuration (Qwen Code keeps none in
/// its settings).
#[must_use]
pub fn known_projects(_roots: &ConfigRoots) -> Vec<PathBuf> {
    Vec::new()
}

/// Read this agent's files into the inventory.
pub(super) fn read(roots: &ConfigRoots, projects: &[PathBuf], inv: &mut Inventory) {
    if let Some(root) = &roots.qwen {
        read_settings(
            &root.join("settings.json"),
            &Agent::QwenCode,
            Scope::User,
            None,
            inv,
        );
    }
    for project in projects {
        read_settings(
            &project.join(".qwen").join("settings.json"),
            &Agent::QwenCode,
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

    #[test]
    fn reads_gemini_format_as_qwen() {
        let home =
            std::env::temp_dir().join(format!("yardmaster-qwen-unit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(home.join(".qwen")).unwrap();
        fs::write(
            home.join(".qwen/settings.json"),
            r#"{"mcpServers":{
                "sse":{"url":"https://example.test/sse","trust":true},
                "http":{"httpUrl":"https://example.test/mcp"},
                "local":{"command":"node","args":["s.js"],"env":{"TOKEN":"value-abc-999"}}},
               "tools":{"sandbox":false}}"#,
        )
        .unwrap();
        let mut inv = Inventory::default();
        read(&ConfigRoots::under(&home), &[], &mut inv);
        assert!(inv.mcp.iter().all(|s| s.agent == Agent::QwenCode));
        let by = |n: &str| inv.mcp.iter().find(|s| s.name == n).unwrap();
        assert!(matches!(by("sse").transport, Transport::Sse { .. }));
        assert!(matches!(by("http").transport, Transport::Http { .. }));
        assert_eq!(by("local").env_keys, vec!["TOKEN"]);
        assert!(inv.permissions.iter().all(|p| p.agent == Agent::QwenCode));
        assert!(inv
            .permissions
            .iter()
            .any(|p| p.setting == "mcpServers.sse.trust"));
        assert!(inv.permissions.iter().any(|p| p.setting == "tools.sandbox"));
        assert!(!format!("{inv:?}").contains("value-abc-999"));
        let _ = fs::remove_dir_all(&home);
    }
}
