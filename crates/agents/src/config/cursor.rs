//! Cursor: `mcp.json` and `hooks.json`, in `~/.cursor` and in `<project>/.cursor`.

use std::path::{Path, PathBuf};

use serde_json::Value;
use yardmaster_core::Agent;

use super::common::{self, Place};
use super::{ConfigRoots, Inventory, Scope};

/// Project folders this agent lists in its own configuration (Cursor keeps none in
/// files this module reads).
#[must_use]
pub fn known_projects(_roots: &ConfigRoots) -> Vec<PathBuf> {
    Vec::new()
}

/// Read this agent's files into the inventory.
pub(super) fn read(roots: &ConfigRoots, projects: &[PathBuf], inv: &mut Inventory) {
    if let Some(root) = &roots.cursor {
        read_dir(root, Scope::User, None, inv);
    }
    for project in projects {
        read_dir(&project.join(".cursor"), Scope::Project, Some(project), inv);
    }
}

fn read_dir(dir: &Path, scope: Scope, project: Option<&Path>, inv: &mut Inventory) {
    let mcp = dir.join("mcp.json");
    let place = Place::new(Agent::Cursor, scope, project, mcp.clone());
    if let Some(json) = load(&mcp, &place, inv) {
        if let Some(map) = json.get("mcpServers").and_then(Value::as_object) {
            inv.mcp.extend(common::mcp_from_json(map, &place, &[]));
        }
    }
    let hooks = dir.join("hooks.json");
    let place = Place::new(Agent::Cursor, scope, project, hooks.clone());
    if let Some(json) = load(&hooks, &place, inv) {
        if let Some(h) = json.get("hooks") {
            inv.hooks.extend(common::hooks_from_json(h, &place));
        }
    }
}

/// The parsed file; records the source, or its problem. Missing files give `None`
/// without a source.
fn load(path: &Path, place: &Place, inv: &mut Inventory) -> Option<Value> {
    match common::read_json(path) {
        Ok(None) => None,
        Ok(Some(json)) => {
            common::record_source(inv, place, None);
            Some(json)
        }
        Err(problem) => {
            common::record_source(inv, place, Some(problem));
            None
        }
    }
}
