//! Binary entry point for the tray app.
// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `limits relay` makes the app binary the relay for Claude Code's statusLine.
    if let Some(code) = yardmaster_app_lib::relay::from_args(std::env::args_os().skip(1)) {
        std::process::exit(code);
    }
    yardmaster_app_lib::run();
}
