//! `yardmaster-mcp`: stdio MCP server binary.
//!
//! Configure it in an agent, e.g. Claude Code: `claude mcp add yardmaster -- yardmaster-mcp`.
//! Logs go to stderr; stdout is reserved for the protocol.

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        None => {}
        Some("--version" | "-V") => {
            println!("yardmaster-mcp {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Some(_) => {
            eprintln!(
                "yardmaster-mcp {}\nstdio MCP server; takes no arguments. Register it with your \
                 agent, e.g. `claude mcp add yardmaster -- yardmaster-mcp`.",
                env!("CARGO_PKG_VERSION")
            );
            std::process::exit(2);
        }
    }
    if let Err(e) = yardmaster_mcp::serve_stdio().await {
        eprintln!("yardmaster-mcp: {e}");
        std::process::exit(1);
    }
}
