//! Binary entry point for the tray app.
// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `limits relay` makes the app binary the relay for Claude Code's statusLine.
    if let Some(code) = yardmaster_app_lib::relay::from_args(std::env::args_os().skip(1)) {
        std::process::exit(code);
    }
    // `--mcp` makes the app binary Yardmaster's MCP server on stdin/stdout, so an agent
    // can start it without a separate install (see `yardmaster_agents::write::connect`).
    if std::env::args_os()
        .skip(1)
        .any(|a| a == yardmaster_agents::write::MCP_FLAG)
    {
        let code = match tauri::async_runtime::block_on(yardmaster_mcp::serve_stdio()) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("yardmaster --mcp: {e:#}");
                1
            }
        };
        std::process::exit(code);
    }
    yardmaster_app_lib::run();
}
