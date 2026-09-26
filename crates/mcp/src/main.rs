//! `portkit-mcp`: stdio MCP server binary.
//!
//! Configure it in an agent, e.g. Claude Code: `claude mcp add portkit -- portkit-mcp`.
//! Logs go to stderr; stdout is reserved for the protocol.

#[tokio::main]
async fn main() {
    if let Err(e) = portkit_mcp::serve_stdio().await {
        eprintln!("portkit-mcp: {e}");
        std::process::exit(1);
    }
}
