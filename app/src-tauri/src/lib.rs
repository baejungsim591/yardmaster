//! Tray app for `portkit`.
//!
//! The Rust side owns all facts: a poll thread (`poller`) scans with `portkit-core`, turns
//! snapshots into rows (`view`), and pushes diffs to the WebView. The tray (`tray`) shows
//! the count and toggles the popover. IPC (`commands`) is a thin wrapper over core.

use std::sync::Arc;

use tauri::{Manager, WindowEvent};

pub mod commands;
pub mod poller;
pub mod tray;
pub mod view;

/// Build and run the app. Blocks until quit.
pub fn run() {
    let shared = Arc::new(poller::Shared::new());

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(Arc::clone(&shared))
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot,
            commands::rescan,
            commands::hide_window,
            commands::set_pinned,
            commands::reveal_cwd,
            commands::stop_port,
        ])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            tray::build(app.handle())?;
            poller::spawn(app.handle().clone(), Arc::clone(&shared));
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::Focused(false) => {
                let app = window.app_handle();
                let pinned = app
                    .try_state::<Arc<poller::Shared>>()
                    .is_some_and(|s| s.is_pinned());
                if !pinned {
                    tray::hide(app);
                }
            }
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                tray::hide(window.app_handle());
            }
            _ => {}
        })
        .build(tauri::generate_context!());

    match app {
        Ok(app) => app.run(|_, _| {}),
        Err(e) => {
            eprintln!("portkit: failed to start: {e}");
            std::process::exit(1);
        }
    }
}
