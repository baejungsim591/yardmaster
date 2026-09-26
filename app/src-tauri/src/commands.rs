//! IPC commands exposed to the WebView.
//!
//! Every command is a thin wrapper over `portkit-core` or the poller state. Stopping a
//! process goes through [`portkit_core::kill_safely`] like every other client.

// Tauri's command macro requires `State` and `AppHandle` arguments by value.
#![allow(clippy::needless_pass_by_value)]

use std::sync::Arc;
use std::time::Duration;

use portkit_core::{kill_safely, KillOptions, KillReport};
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use crate::poller::Shared;
use crate::tray;
use crate::view::{RowKey, SnapshotPayload};

type SharedState<'a> = State<'a, Arc<Shared>>;

/// Latest rows as known by the poller.
#[tauri::command]
pub fn get_snapshot(shared: SharedState<'_>) -> SnapshotPayload {
    shared.snapshot()
}

/// Ask the poller to scan immediately.
#[tauri::command]
pub fn rescan(shared: SharedState<'_>) {
    shared.request_scan();
}

/// Hide the popover (Escape key).
#[tauri::command]
pub fn hide_window(app: AppHandle) {
    tray::hide(&app);
}

/// Keep the popover open when it loses focus.
#[tauri::command]
pub fn set_pinned(shared: SharedState<'_>, pinned: bool) {
    shared.set_pinned(pinned);
}

/// Reveal the working directory of a row in the file manager.
///
/// # Errors
///
/// Returns a message when the row is gone, has no directory, or the OS refuses.
#[tauri::command]
pub fn reveal_cwd(app: AppHandle, shared: SharedState<'_>, key: RowKey) -> Result<(), String> {
    let entry = shared.find(key).ok_or("that process is no longer listed")?;
    let cwd = entry
        .cwd
        .ok_or("no working directory known for that process")?;
    if !entry.cwd_exists {
        return Err("the working directory no longer exists".into());
    }
    app.opener()
        .reveal_item_in_dir(cwd)
        .map_err(|e| e.to_string())
}

/// Stop the process behind a row.
///
/// `force` is false on the first attempt: SIGTERM, wait, verify, and report. The UI then
/// offers a second, explicit force-stop that escalates to SIGKILL. The kill never
/// touches the protected list; that gate arrives with the week 4 confirmation dialog.
///
/// # Errors
///
/// Returns a message when the row is gone or the core reports a failure.
#[tauri::command]
pub async fn stop_port(
    shared: SharedState<'_>,
    key: RowKey,
    force: bool,
) -> Result<KillReport, String> {
    let entry = shared.find(key).ok_or("that process is no longer listed")?;
    let options = KillOptions {
        grace: Duration::from_secs(3),
        force_after_grace: force,
        kill_tree: true,
        allow_protected: false,
        protected: Vec::new(),
    };
    let report = tauri::async_runtime::spawn_blocking(move || kill_safely(&entry, &options))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    shared.request_scan();
    Ok(report)
}
