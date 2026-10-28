//! What it takes to start one configured MCP server the way its agent would: the
//! environment values and the working folder from its entry.
//!
//! The inventory keeps only the *names* of a server's environment variables. The values
//! are read here, from the server's source file, at the moment a user asks for a
//! health check, and handed to that one child process. [`Launch`] never prints them:
//! its `Debug` shows names only, and it has no `Serialize`.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use serde_json::Value;
use yardmaster_core::Agent;

use super::{common, McpServer, Scope};

/// The environment and folder one server starts with.
#[derive(Clone, Default)]
pub struct Launch {
    env: Vec<(String, String)>,
    cwd: Option<PathBuf>,
}

impl Launch {
    /// The variables to set for the child, values expanded (`${VAR}`, `${VAR:-x}`,
    /// `$VAR`, OpenCode's `{env:VAR}`) from this process's environment.
    pub(crate) fn env(&self) -> &[(String, String)] {
        &self.env
    }

    /// The folder the entry names (`cwd`), if any.
    pub(crate) fn cwd(&self) -> Option<&Path> {
        self.cwd.as_deref()
    }

    /// Every value worth scrubbing from what the child prints: four characters or more.
    pub(crate) fn values(&self) -> Vec<&str> {
        self.env
            .iter()
            .map(|(_, v)| v.as_str())
            .filter(|v| v.chars().count() >= 4)
            .collect()
    }
}

impl fmt::Debug for Launch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Launch")
            .field("env", &self.env.iter().map(|(k, _)| k).collect::<Vec<_>>())
            .field("cwd", &self.cwd)
            .finish()
    }
}

/// Read `server`'s entry from its source file again and collect what starting it
/// needs.
///
/// # Errors
///
/// The file cannot be read or parsed, or no longer has this server.
pub fn launch_of(server: &McpServer) -> Result<Launch, String> {
    let entry = match server.agent {
        Agent::Codex => return codex(server),
        Agent::OpenCode => opencode_entry(server)?,
        _ => json_entry(server)?,
    };
    let env_field = if server.agent == Agent::OpenCode {
        "environment"
    } else {
        "env"
    };
    let mut env = Vec::new();
    if let Some(map) = entry.get(env_field).and_then(Value::as_object) {
        for (key, value) in map {
            let raw = match value {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => continue,
            };
            env.push((key.clone(), expand(&raw, &lookup)));
        }
    }
    let cwd = entry
        .get("cwd")
        .and_then(Value::as_str)
        .map(|c| expand(c, &lookup))
        .filter(|c| !c.is_empty())
        .map(PathBuf::from);
    Ok(Launch { env, cwd })
}

/// The folder an agent would start the server in: the entry's own `cwd`, else the
/// project for project and local servers, else the home folder.
#[must_use]
pub fn start_folder(server: &McpServer, launch: &Launch, home: &Path) -> PathBuf {
    let base = match server.scope {
        Scope::User => home.to_path_buf(),
        Scope::Project | Scope::Local => {
            server.project.clone().unwrap_or_else(|| home.to_path_buf())
        }
    };
    match launch.cwd() {
        Some(cwd) if cwd.is_absolute() => cwd.to_path_buf(),
        Some(cwd) => base.join(cwd),
        None => base,
    }
}

fn lookup(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// The entry in a JSON `mcpServers` file (Claude Code, Cursor, Gemini CLI). Claude
/// Code's local-scope servers sit under `projects.<folder>.mcpServers` in its state file.
fn json_entry(server: &McpServer) -> Result<Value, String> {
    let json = common::read_jsonc(&server.source)?
        .ok_or_else(|| format!("{} is gone", server.source.display()))?;
    let map = match (server.agent == Agent::ClaudeCode, server.scope) {
        (true, Scope::Local) => {
            let project = server
                .project
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            json.get("projects")
                .and_then(|p| p.get(project.as_str()))
                .and_then(|p| p.get("mcpServers"))
        }
        _ => json.get("mcpServers"),
    };
    map.and_then(|m| m.get(&server.name))
        .cloned()
        .ok_or_else(|| missing(server))
}

/// OpenCode: `mcp.servers.<name>` (current) or `mcp.<name>` (older).
fn opencode_entry(server: &McpServer) -> Result<Value, String> {
    let json = common::read_jsonc(&server.source)?
        .ok_or_else(|| format!("{} is gone", server.source.display()))?;
    let mcp = json.get("mcp");
    mcp.and_then(|m| m.get("servers"))
        .and_then(|s| s.get(&server.name))
        .filter(|e| e.is_object())
        .or_else(|| mcp.and_then(|m| m.get(&server.name)))
        .cloned()
        .ok_or_else(|| missing(server))
}

/// Codex: `[mcp_servers.<name>]` with an `env` table, `env_vars` passed through from
/// the parent (inherited anyway), and `cwd`.
fn codex(server: &McpServer) -> Result<Launch, String> {
    let text = common::read_text(&server.source)?
        .ok_or_else(|| format!("{} is gone", server.source.display()))?;
    let table: toml::Table = text.parse().map_err(|e| format!("not valid TOML: {e}"))?;
    let entry = table
        .get("mcp_servers")
        .and_then(|s| s.get(&server.name))
        .and_then(toml::Value::as_table)
        .ok_or_else(|| missing(server))?;
    let mut env: BTreeMap<String, String> = BTreeMap::new();
    if let Some(map) = entry.get("env").and_then(toml::Value::as_table) {
        for (key, value) in map {
            let text = match value {
                toml::Value::String(s) => s.clone(),
                toml::Value::Integer(i) => i.to_string(),
                toml::Value::Float(f) => f.to_string(),
                toml::Value::Boolean(b) => b.to_string(),
                _ => continue,
            };
            env.insert(key.clone(), text);
        }
    }
    let cwd = entry
        .get("cwd")
        .and_then(toml::Value::as_str)
        .filter(|c| !c.is_empty())
        .map(PathBuf::from);
    Ok(Launch {
        env: env.into_iter().collect(),
        cwd,
    })
}

fn missing(server: &McpServer) -> String {
    format!(
        "{} no longer has a server named {}",
        server.source.display(),
        server.name
    )
}

/// `${VAR}`, `${VAR:-default}`, `$VAR`, and `{env:VAR}` replaced with their values
/// (empty when unset and no default); everything else kept.
fn expand(text: &str, get: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(['$', '{']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if let Some(inner) = tail.strip_prefix("${") {
            if let Some(end) = inner.find('}') {
                let body = &inner[..end];
                let (name, default) = match body.split_once(":-") {
                    Some((n, d)) => (n, Some(d)),
                    None => (body, None),
                };
                if is_name(name) {
                    let value = get(name).filter(|v| !v.is_empty());
                    out.push_str(&value.unwrap_or_else(|| default.unwrap_or("").to_owned()));
                    rest = &inner[end + 1..];
                    continue;
                }
            }
        } else if let Some(inner) = tail.strip_prefix("{env:") {
            if let Some(end) = inner.find('}') {
                let name = &inner[..end];
                if is_name(name) {
                    out.push_str(&get(name).unwrap_or_default());
                    rest = &inner[end + 1..];
                    continue;
                }
            }
        } else if let Some(inner) = tail.strip_prefix('$') {
            let len = inner
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(inner.len());
            let name = &inner[..len];
            if is_name(name) {
                out.push_str(&get(name).unwrap_or_default());
                rest = &inner[len..];
                continue;
            }
        }
        // Not a reference: keep the character and move on.
        let ch = tail.chars().next().map_or(1, char::len_utf8);
        out.push_str(&tail[..ch]);
        rest = &tail[ch..];
    }
    out.push_str(rest);
    out
}

fn is_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Transport;
    use std::fs;

    fn get(name: &str) -> Option<String> {
        match name {
            "HOME" => Some("/h".into()),
            "TOKEN" => Some("t0ken".into()),
            "EMPTY" => Some(String::new()),
            _ => None,
        }
    }

    #[test]
    fn expands_every_reference_shape() {
        assert_eq!(expand("${HOME}/x", &get), "/h/x");
        assert_eq!(expand("$HOME/x", &get), "/h/x");
        assert_eq!(expand("{env:TOKEN}", &get), "t0ken");
        assert_eq!(expand("${NOPE:-dflt}", &get), "dflt");
        assert_eq!(expand("${EMPTY:-dflt}", &get), "dflt");
        assert_eq!(expand("${NOPE}", &get), "");
        assert_eq!(expand("a$ b {x} $1 ${", &get), "a$ b {x} $1 ${");
        assert_eq!(expand("päss$HOME", &get), "päss/h");
    }

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("yardmaster-launch-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn server(agent: Agent, scope: Scope, project: Option<&str>, source: &Path) -> McpServer {
        McpServer {
            agent,
            name: "srv".into(),
            scope,
            project: project.map(PathBuf::from),
            source: source.to_path_buf(),
            transport: Transport::Unknown,
            enabled: true,
            env_keys: Vec::new(),
            has_secrets: false,
            identity: String::new(),
        }
    }

    #[test]
    fn reads_values_from_each_file_shape() {
        let dir = temp("shapes");
        let claude = dir.join(".claude.json");
        fs::write(
            &claude,
            r#"{ "mcpServers": { "srv": { "command": "x", "env": { "A": "1", "N": 2 } } },
                 "projects": { "/p": { "mcpServers": { "srv": { "command": "x", "env": { "L": "local" }, "cwd": "sub" } } } } }"#,
        )
        .unwrap();
        let user = launch_of(&server(Agent::ClaudeCode, Scope::User, None, &claude)).unwrap();
        assert_eq!(
            user.env(),
            [("A".into(), "1".into()), ("N".into(), "2".into())]
        );
        let local = server(Agent::ClaudeCode, Scope::Local, Some("/p"), &claude);
        let launch = launch_of(&local).unwrap();
        assert_eq!(launch.env(), [("L".into(), "local".into())]);
        assert_eq!(
            start_folder(&local, &launch, Path::new("/home")),
            PathBuf::from("/p/sub")
        );

        let codex = dir.join("config.toml");
        fs::write(
            &codex,
            "[mcp_servers.srv]\ncommand = \"x\"\nenv = { K = \"v\" }\n",
        )
        .unwrap();
        let launch = launch_of(&server(Agent::Codex, Scope::User, None, &codex)).unwrap();
        assert_eq!(launch.env(), [("K".into(), "v".into())]);

        let opencode = dir.join("opencode.jsonc");
        fs::write(
            &opencode,
            "{ // comment\n \"mcp\": { \"srv\": { \"type\": \"local\", \"command\": [\"x\"], \"environment\": { \"E\": \"e\" } } } }",
        )
        .unwrap();
        let launch = launch_of(&server(Agent::OpenCode, Scope::User, None, &opencode)).unwrap();
        assert_eq!(launch.env(), [("E".into(), "e".into())]);

        let gone = launch_of(&server(
            Agent::Cursor,
            Scope::User,
            None,
            &dir.join("absent"),
        ));
        assert!(gone.unwrap_err().contains("is gone"));
        let other = server(Agent::GeminiCli, Scope::User, None, &claude);
        let mut renamed = other.clone();
        renamed.name = "other".into();
        assert!(launch_of(&renamed).unwrap_err().contains("no longer has"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn debug_never_shows_values() {
        let launch = Launch {
            env: vec![("API_KEY".into(), "super-secret-value".into())],
            cwd: None,
        };
        let shown = format!("{launch:?}");
        assert!(shown.contains("API_KEY") && !shown.contains("super-secret-value"));
        assert_eq!(launch.values(), ["super-secret-value"]);
    }
}
