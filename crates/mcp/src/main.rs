//! `portkit-mcp`: stdio MCP server binary.
//!
//! Configure it in an agent, e.g. Claude Code: `claude mcp add portkit -- portkit-mcp`.
//! Logs go to stderr; stdout is reserved for the protocol.

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        None => {}
        Some("--version" | "-V") => {
            println!("portkit-mcp {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Some(_) => {
            eprintln!(
                "portkit-mcp {}\nstdio MCP server; takes no arguments. Register it with your \
                 agent, e.g. `claude mcp add portkit -- portkit-mcp`.",
                env!("CARGO_PKG_VERSION")
            );
            std::process::exit(2);
        }
    }
    if let Err(e) = portkit_mcp::serve_stdio().await {
        eprintln!("portkit-mcp: {e}");
        std::process::exit(1);
    }
}
