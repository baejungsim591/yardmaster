//! stdio MCP server for `portkit`.
//!
//! Thin wrapper over `portkit-core`: every tool is a snapshot plus formatting, and the
//! only side effect (`kill_port`) goes through [`portkit_core::kill_safely`] after the
//! stricter agent policy in [`policy`]. Graceful by default; `force` is explicit.

// Tauri-style command macros need owned `Parameters`; the lint has no way to know.
#![allow(clippy::needless_pass_by_value)]

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use portkit_core::{
    free_port, kill_safely, AgentOwner, Config, Discovery, KillOptions, KillOutcome, PortEntry,
    PortProbe, Snapshot,
};
use rmcp::handler::server::wrapper::{Json, Parameters};
use rmcp::model::{Implementation, ServerCapabilities, ServerConfig};
use rmcp::{tool, tool_handler, tool_router, ErrorData, ServerHandler, ServiceExt};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub mod policy;
pub mod summary;

use policy::Refusal;
use summary::PortSummary;

/// Default `wait_for_port` timeout.
const DEFAULT_WAIT_MS: u64 = 30_000;
/// Hard cap so a stuck agent cannot park the server forever.
const MAX_WAIT_MS: u64 = 300_000;
/// Poll interval while waiting.
const WAIT_POLL: Duration = Duration::from_millis(250);

/// Instructions sent to the client at initialize time.
const INSTRUCTIONS: &str = "portkit shows what is listening on this machine's local ports \
and who started it (project, framework, git branch, AI agent session). Use list_ports before \
choosing a port, whois to learn who owns a busy port, get_free_port to pick one, and \
wait_for_port after starting a dev server. kill_port stops a process gracefully (SIGTERM, \
wait, verify); pass force=true only if the graceful attempt reported still_running. It \
refuses databases, Docker, editors, OS services, other users' processes, and servers that a \
different, still-running agent session started; in those cases ask the user instead.";

/// The MCP server. Cheap to clone; the discovery engine is shared.
#[derive(Clone)]
pub struct PortKitServer {
    discovery: Arc<Mutex<Discovery>>,
    /// Agent session that launched this server, if any (usually the calling agent).
    self_owner: Option<AgentOwner>,
}

impl std::fmt::Debug for PortKitServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PortKitServer")
            .field("self_owner", &self.self_owner)
            .finish_non_exhaustive()
    }
}

impl Default for PortKitServer {
    fn default() -> Self {
        Self::new()
    }
}

/// Arguments for `list_ports`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct ListArgs {
    /// Include system daemons, editor helpers, and other users' processes.
    #[serde(default)]
    pub include_hidden: bool,
    /// Only servers that look abandoned (agent session ended, folder deleted).
    #[serde(default)]
    pub only_orphans: bool,
    /// Include bound UDP sockets as well as TCP listeners.
    #[serde(default)]
    pub include_udp: bool,
}

/// A single port argument.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct PortArg {
    /// TCP port number.
    pub port: u16,
}

/// Arguments for `get_free_port`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct FreePortArgs {
    /// First port to try (default 3000).
    pub from: Option<u16>,
    /// Last port to try (default 3999).
    pub to: Option<u16>,
}

/// Arguments for `kill_port`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct KillArgs {
    /// TCP port whose owning process should be stopped.
    pub port: u16,
    /// Escalate to SIGKILL (`taskkill /F`) if the process ignores the graceful stop.
    /// Only pass this after a previous call reported `still_running`.
    #[serde(default)]
    pub force: bool,
    /// Milliseconds to wait after the graceful signal (default 3000).
    pub grace_ms: Option<u64>,
}

/// Arguments for `wait_for_port`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct WaitArgs {
    /// TCP port to watch.
    pub port: u16,
    /// Give up after this many milliseconds (default 30000, max 300000).
    pub timeout_ms: Option<u64>,
    /// Wait for the port to become free instead of listening.
    #[serde(default)]
    pub until_free: bool,
}

/// Result of `list_ports`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ListOutput {
    /// Matching listeners, sorted by port.
    pub ports: Vec<PortSummary>,
    /// Caveats, e.g. sockets that could not be attributed without elevated rights.
    pub notes: Vec<String>,
}

/// Result of `whois`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct WhoisOutput {
    /// The port asked about.
    pub port: u16,
    /// Whether a visible process is listening on it.
    pub listening: bool,
    /// The listener, when visible.
    pub listener: Option<PortSummary>,
    /// When nothing is visible: whether the port could be bound, and if not, why.
    pub probe: Option<ProbeOutput>,
}

/// Flattened [`PortProbe`].
#[derive(Debug, Serialize, JsonSchema)]
pub struct ProbeOutput {
    /// `free` or `bound`.
    pub state: String,
    /// OS error when bound.
    pub error: Option<String>,
    /// Likely explanation when bound.
    pub hint: Option<String>,
}

/// Result of `get_free_port`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct FreePortOutput {
    /// A port that was free at the time of the call.
    pub port: u16,
}

/// Result of `kill_port`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct KillOutput {
    /// The port asked about.
    pub port: u16,
    /// Process that was (or would have been) stopped.
    pub pid: Option<u32>,
    /// Its name.
    pub process: Option<String>,
    /// `terminated`, `forced`, `already_gone`, `still_running`, `refused`,
    /// `permission_denied`, or `not_listening`.
    pub outcome: String,
    /// Human-readable detail, always set for refusals.
    pub detail: Option<String>,
    /// Whether the port was free when the call returned.
    pub port_free: bool,
    /// Set when a supervisor (nodemon, pm2, launchd…) is likely to restart it.
    pub supervisor_hint: Option<String>,
    /// Wall time spent.
    pub elapsed_ms: u64,
}

/// Result of `wait_for_port`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct WaitOutput {
    /// The port watched.
    pub port: u16,
    /// True when the condition was met before the timeout.
    pub satisfied: bool,
    /// How long the call waited.
    pub waited_ms: u64,
    /// The listener when the port is listening at return time.
    pub listener: Option<PortSummary>,
}

type ToolResult<T> = Result<Json<T>, ErrorData>;

#[tool_router]
impl PortKitServer {
    /// Create a server and work out which agent session launched it.
    #[must_use]
    pub fn new() -> Self {
        let mut discovery = Discovery::new();
        let self_owner = discovery.self_owner();
        Self {
            discovery: Arc::new(Mutex::new(discovery)),
            self_owner,
        }
    }

    async fn snapshot(&self) -> Result<Snapshot, ErrorData> {
        let discovery = Arc::clone(&self.discovery);
        tokio::task::spawn_blocking(move || {
            discovery
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .snapshot()
        })
        .await
        .map_err(|e| ErrorData::internal_error(e.to_string(), None))?
        .map_err(|e| ErrorData::internal_error(e.to_string(), None))
    }

    fn load_config() -> Config {
        Config::load().unwrap_or_default()
    }

    #[tool(
        name = "list_ports",
        description = "List every TCP port something is listening on locally, with the owning \
                       process, project, framework, git branch, and the AI agent session that \
                       started it. Hidden system/editor ports are excluded unless asked.",
        annotations(read_only_hint = true, idempotent_hint = true)
    )]
    async fn list_ports(&self, Parameters(args): Parameters<ListArgs>) -> ToolResult<ListOutput> {
        let snapshot = self.snapshot().await?;
        let config = Self::load_config();
        let ports = snapshot
            .entries
            .iter()
            .filter(|e| args.include_udp || e.protocol == portkit_core::Protocol::Tcp)
            .filter(|e| args.include_hidden || !e.classification.hidden_by_default)
            .filter(|e| !args.only_orphans || e.orphan.is_some())
            .map(|e| PortSummary::from_entry(e, &config))
            .collect();
        Ok(Json(ListOutput {
            ports,
            notes: snapshot.notes,
        }))
    }

    #[tool(
        name = "whois",
        description = "Everything known about one TCP port: process, project, framework, branch, \
                       agent session, orphan status. When nothing visible is listening, reports \
                       whether the port can be bound and, if not, why (another user, reserved \
                       range).",
        annotations(read_only_hint = true, idempotent_hint = true)
    )]
    async fn whois(&self, Parameters(args): Parameters<PortArg>) -> ToolResult<WhoisOutput> {
        let snapshot = self.snapshot().await?;
        let config = Self::load_config();
        let listener = snapshot
            .tcp(args.port)
            .map(|e| PortSummary::from_entry(e, &config));
        let probe = if listener.is_none() {
            Some(probe_output(free_port::probe(args.port)))
        } else {
            None
        };
        Ok(Json(WhoisOutput {
            port: args.port,
            listening: listener.is_some(),
            listener,
            probe,
        }))
    }

    #[tool(
        name = "get_free_port",
        description = "Return a TCP port nobody is listening on, checked against the socket table \
                       and by actually binding it. Default range 3000-3999.",
        annotations(read_only_hint = true)
    )]
    async fn get_free_port(
        &self,
        Parameters(args): Parameters<FreePortArgs>,
    ) -> ToolResult<FreePortOutput> {
        let from = args.from.unwrap_or(free_port::DEFAULT_RANGE.0);
        let to = args.to.unwrap_or(free_port::DEFAULT_RANGE.1);
        if from > to {
            return Err(ErrorData::invalid_params(
                "`from` must not exceed `to`",
                None,
            ));
        }
        let snapshot = self.snapshot().await?;
        let port = free_port::find(&snapshot, from, to)
            .map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
        Ok(Json(FreePortOutput { port }))
    }

    #[tool(
        name = "kill_port",
        description = "Stop the process listening on a TCP port. Graceful by default: SIGTERM, \
                       wait, verify the port is free. Pass force=true only after a call reported \
                       still_running. Refuses databases, Docker, editors, OS services, other \
                       users' processes, and servers started by a different agent session that \
                       is still running.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn kill_port(&self, Parameters(args): Parameters<KillArgs>) -> ToolResult<KillOutput> {
        let snapshot = self.snapshot().await?;
        let Some(target) = snapshot.tcp(args.port).cloned() else {
            return Ok(Json(KillOutput {
                port: args.port,
                pid: None,
                process: None,
                outcome: "not_listening".into(),
                detail: Some("nothing visible is listening on that port".into()),
                port_free: matches!(free_port::probe(args.port), PortProbe::Free),
                supervisor_hint: None,
                elapsed_ms: 0,
            }));
        };
        let config = Self::load_config();
        if let Some(refusal) = policy::check(&target, self.self_owner.as_ref(), &config.protected) {
            return Ok(Json(refused(&target, &refusal)));
        }
        let options = KillOptions {
            grace: Duration::from_millis(args.grace_ms.unwrap_or(3000).min(60_000)),
            force_after_grace: args.force,
            kill_tree: true,
            allow_protected: false,
            protected: config.protected,
        };
        let report = tokio::task::spawn_blocking(move || kill_safely(&target, &options))
            .await
            .map_err(|e| ErrorData::internal_error(e.to_string(), None))?
            .map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
        Ok(Json(kill_output(&report)))
    }

    #[tool(
        name = "wait_for_port",
        description = "Block until a TCP port is listening (default) or free (until_free=true), \
                       polling every 250 ms. Use after starting a dev server or after kill_port. \
                       Default timeout 30 s, max 300 s.",
        annotations(read_only_hint = true)
    )]
    async fn wait_for_port(
        &self,
        Parameters(args): Parameters<WaitArgs>,
    ) -> ToolResult<WaitOutput> {
        let timeout =
            Duration::from_millis(args.timeout_ms.unwrap_or(DEFAULT_WAIT_MS).min(MAX_WAIT_MS));
        let started = Instant::now();
        let config = Self::load_config();
        loop {
            let snapshot = self.snapshot().await?;
            let listener = snapshot.tcp(args.port);
            let satisfied = listener.is_some() != args.until_free;
            if satisfied || started.elapsed() >= timeout {
                return Ok(Json(WaitOutput {
                    port: args.port,
                    satisfied,
                    waited_ms: elapsed_ms(started),
                    listener: listener.map(|e| PortSummary::from_entry(e, &config)),
                }));
            }
            tokio::time::sleep(WAIT_POLL).await;
        }
    }
}

// The macro generates `async fn` trait methods without awaits; that is rmcp's shape.
#[allow(clippy::unused_async_trait_impl)]
#[tool_handler]
impl ServerHandler for PortKitServer {
    fn get_info(&self) -> ServerConfig {
        let mut info = ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("portkit", env!("CARGO_PKG_VERSION")));
        info.instructions = Some(INSTRUCTIONS.into());
        info
    }
}

fn probe_output(probe: PortProbe) -> ProbeOutput {
    match probe {
        PortProbe::Free => ProbeOutput {
            state: "free".into(),
            error: None,
            hint: None,
        },
        PortProbe::Bound { error, hint } => ProbeOutput {
            state: "bound".into(),
            error: Some(error),
            hint: Some(hint),
        },
    }
}

fn refused(target: &PortEntry, refusal: &Refusal) -> KillOutput {
    KillOutput {
        port: target.port,
        pid: Some(target.pid),
        process: Some(target.process_name.clone()),
        outcome: "refused".into(),
        detail: Some(refusal.describe()),
        port_free: false,
        supervisor_hint: None,
        elapsed_ms: 0,
    }
}

fn kill_output(report: &portkit_core::KillReport) -> KillOutput {
    let (outcome, detail) = match &report.outcome {
        KillOutcome::AlreadyGone => ("already_gone", None),
        KillOutcome::Terminated => ("terminated", None),
        KillOutcome::Forced => ("forced", None),
        KillOutcome::StillRunning => (
            "still_running",
            Some("the process ignored the graceful stop; call again with force=true if the user agrees".to_string()),
        ),
        KillOutcome::PermissionDenied => ("permission_denied", None),
        KillOutcome::Refused { reason } => ("refused", Some(reason.describe())),
    };
    KillOutput {
        port: report.port,
        pid: Some(report.pid),
        process: Some(report.process_name.clone()),
        outcome: outcome.into(),
        detail,
        port_free: report.port_free,
        supervisor_hint: report.supervisor_hint.clone(),
        elapsed_ms: report.elapsed_ms,
    }
}

#[allow(clippy::cast_possible_truncation)] // waits are capped at five minutes
fn elapsed_ms(since: Instant) -> u64 {
    since.elapsed().as_millis() as u64
}

/// Serve over stdin/stdout until the client disconnects.
///
/// # Errors
///
/// Returns the transport or initialization error.
pub async fn serve_stdio() -> anyhow::Result<()> {
    let service = PortKitServer::new().serve(rmcp::transport::stdio()).await?;
    service.waiting().await?;
    Ok(())
}
