//! The main window: a normal, resizable, decorated window with a sidebar (Now, Reclaim,
//! History, Settings). Created on demand and destroyed on close, so the app costs
//! nothing extra while only the tray is in use.
//!
//! On macOS the app runs as an accessory (no Dock icon, no app switcher entry). While
//! the main window exists it switches to a regular app so the window can be found with
//! ⌘-Tab and the Dock, and back to accessory when the window closes.

use std::sync::{Arc, Mutex, PoisonError};

use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, Window, WindowEvent};

use crate::poller::Shared;
use crate::tray;

/// Window label; the frontend renders the dashboard when it runs in this window.
pub const WINDOW_LABEL: &str = "dashboard";

/// Event asking an open dashboard to switch tab, payload `{ "tab": "history" }`.
pub const EVENT_TAB: &str = "dashboard://tab";

/// Tabs the frontend knows. Anything else is ignored rather than forwarded.
const TABS: [&str; 7] = [
    "now", "reclaim", "history", "usage", "config", "hygiene", "settings",
];

const DEFAULT_SIZE: (f64, f64) = (1040.0, 700.0);
const MIN_SIZE: (f64, f64) = (760.0, 480.0);

/// Tab requested before the window's WebView was ready to listen for [`EVENT_TAB`].
#[derive(Debug, Default)]
pub struct PendingTab(Mutex<Option<String>>);

impl PendingTab {
    /// Take the pending tab, leaving none.
    pub fn take(&self) -> Option<String> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    fn set(&self, tab: Option<String>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = tab;
    }
}

/// `tab` if the frontend knows it.
#[must_use]
pub fn known_tab(tab: Option<&str>) -> Option<&'static str> {
    let tab = tab?;
    TABS.iter().copied().find(|t| *t == tab)
}

/// Show the main window (creating it if needed), focus it, and switch to `tab` when
/// given. Hides the popover: the window takes over.
///
/// # Errors
///
/// Returns the Tauri error when the window cannot be created or shown.
pub fn open(app: &AppHandle, tab: Option<&str>) -> tauri::Result<()> {
    let tab = known_tab(tab);
    tray::hide(app);
    if let Some(window) = app.get_webview_window(WINDOW_LABEL) {
        let _ = window.unminimize();
        window.show()?;
        window.set_focus()?;
        if let Some(tab) = tab {
            app.emit_to(WINDOW_LABEL, EVENT_TAB, serde_json::json!({ "tab": tab }))?;
        }
    } else {
        if let Some(pending) = app.try_state::<PendingTab>() {
            pending.set(tab.map(str::to_owned));
        }
        WebviewWindowBuilder::new(app, WINDOW_LABEL, WebviewUrl::App("index.html".into()))
            .title("Yardmaster")
            .inner_size(DEFAULT_SIZE.0, DEFAULT_SIZE.1)
            .min_inner_size(MIN_SIZE.0, MIN_SIZE.1)
            .resizable(true)
            .center()
            .focused(true)
            .build()?;
        crate::lifecycle::record("main window opened");
    }
    set_regular_app(app, true);
    if let Some(shared) = app.try_state::<Arc<Shared>>() {
        shared.set_dashboard_open(true);
        shared.opened();
    }
    Ok(())
}

/// Window events for the main window. Returns `true` when `window` is the main window
/// (so the caller skips its popover handling).
pub fn on_window_event(window: &Window, event: &WindowEvent) -> bool {
    if window.label() != WINDOW_LABEL {
        return false;
    }
    if let WindowEvent::Destroyed = event {
        crate::lifecycle::record("main window closed");
        let app = window.app_handle();
        set_regular_app(app, false);
        if let Some(shared) = app.try_state::<Arc<Shared>>() {
            shared.set_dashboard_open(false);
        }
    }
    true
}

#[cfg(target_os = "macos")]
fn set_regular_app(app: &AppHandle, regular: bool) {
    let policy = if regular {
        tauri::ActivationPolicy::Regular
    } else {
        tauri::ActivationPolicy::Accessory
    };
    if let Err(e) = app.set_activation_policy(policy) {
        eprintln!("yardmaster: activation policy: {e}");
    }
}

/// Windows and Linux show every decorated window in the taskbar already.
#[cfg(not(target_os = "macos"))]
fn set_regular_app(_app: &AppHandle, _regular: bool) {}

#[cfg(test)]
mod tests {
    use super::known_tab;

    #[test]
    fn only_known_tabs_pass() {
        assert_eq!(known_tab(Some("history")), Some("history"));
        assert_eq!(known_tab(Some("usage")), Some("usage"));
        assert_eq!(known_tab(Some("config")), Some("config"));
        assert_eq!(known_tab(Some("hygiene")), Some("hygiene"));
        assert_eq!(known_tab(Some("bogus")), None);
        assert_eq!(known_tab(None), None);
    }
}
