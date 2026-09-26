//! Global keyboard shortcut that toggles the popover.
//!
//! Registered from Rust, so the WebView needs no `global-shortcut` capability. The
//! binding lives in the shared config (`app.shortcut`); `None` disables it.

use tauri::AppHandle;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::tray;

/// Replace whatever is registered with `binding` (e.g. `Alt+Shift+P`).
///
/// # Errors
///
/// Returns a message when the string does not parse or the OS refuses the binding (for
/// example because another app owns it). Nothing stays registered in that case.
pub fn apply(app: &AppHandle, binding: Option<&str>) -> Result<(), String> {
    let gs = app.global_shortcut();
    gs.unregister_all().map_err(|e| e.to_string())?;
    let Some(binding) = binding.map(str::trim).filter(|b| !b.is_empty()) else {
        return Ok(());
    };
    let shortcut = parse(binding)?;
    gs.on_shortcut(shortcut, |app, _, event| {
        if event.state() == ShortcutState::Pressed {
            tray::toggle(app, None);
        }
    })
    .map_err(|e| format!("could not register {binding}: {e}"))
}

/// Parse a binding string, rejecting bare keys without a modifier.
///
/// # Errors
///
/// Returns a message describing what is wrong with the string.
pub fn parse(binding: &str) -> Result<Shortcut, String> {
    let shortcut: Shortcut = binding
        .parse()
        .map_err(|e| format!("'{binding}' is not a valid shortcut: {e}"))?;
    if shortcut.mods.is_empty() {
        return Err(format!(
            "'{binding}' needs a modifier such as Alt, Shift, or CmdOrCtrl"
        ));
    }
    Ok(shortcut)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_modified_keys() {
        assert!(parse("Alt+Shift+P").is_ok());
        assert!(parse("CmdOrCtrl+Shift+.").is_ok());
        assert!(parse("Super+Space").is_ok());
    }

    #[test]
    fn rejects_bare_keys_and_garbage() {
        assert!(parse("P").is_err());
        assert!(parse("Alt+").is_err());
        assert!(parse("Ctrl+NotAKey").is_err());
    }
}
