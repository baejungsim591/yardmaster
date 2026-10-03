//! Menu-bar / system-tray icon and the popover window that hangs off it.
//!
//! Left click toggles the popover directly under (or, on bottom taskbars, above) the
//! icon. Right click opens a small native menu. The glyph is drawn at runtime
//! (`glyph`) from the settings: ring or dot, an attention badge while a server is
//! orphaned or LAN-exposed, and a short pulse when the count changes. The title next
//! to it shows the number of listening ports so the count is visible without opening
//! anything.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use serde::Serialize;
use tauri::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Monitor, Rect, WebviewWindow,
};
use tauri_plugin_autostart::ManagerExt;
use yardmaster_core::{AppSettings, TrayCount, TrayIcon};

use crate::agents_view::AgentsPayload;
use crate::glyph::{self, Spec};
use crate::poller::Shared;
use crate::view::{self, PortRow};

/// Id of the single tray icon.
pub const TRAY_ID: &str = "main";
/// Label of the popover window, as declared in `tauri.conf.json`.
pub const WINDOW_LABEL: &str = "main";

/// Event telling the WebView where, in logical pixels from the window's left edge, the
/// tray icon's centre is, so it can draw the popover arrow there.
pub const EVENT_ANCHOR: &str = "window://anchor";

#[derive(Debug, Clone, Serialize)]
struct AnchorPayload {
    /// Arrow x in logical pixels, or `None` when the popover is not under an icon.
    arrow_x: Option<f64>,
}

/// Event asking the WebView to switch view, payload `{ "view": "settings" }`.
pub const EVENT_NAVIGATE: &str = "window://navigate";

const MENU_OPEN: &str = "open";
const MENU_RESCAN: &str = "rescan";
const MENU_AUTOSTART: &str = "autostart";
const MENU_SETTINGS: &str = "settings";
const MENU_WINDOW: &str = "window";
const MENU_QUIT: &str = "quit";

/// Gap between the icon and the popover, in logical pixels.
const GAP: f64 = 6.0;
/// Minimum distance from the work-area edge, in logical pixels.
const MARGIN: f64 = 8.0;

/// What the glyph currently shows, so ticks without a change touch nothing, plus the
/// pulse guard. Kept in managed state.
#[derive(Debug, Default)]
pub struct TrayState {
    drawn: Mutex<Option<(TrayIcon, bool)>>,
    last_count: Mutex<Option<usize>>,
    pulsing: AtomicBool,
}

impl TrayState {
    fn drawn(&self) -> Option<(TrayIcon, bool)> {
        *self.drawn.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Create the tray icon. Call once from `setup`.
///
/// # Errors
///
/// Returns the Tauri error when the icon or its menu cannot be created.
pub fn build(app: &AppHandle, settings: &AppSettings) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, MENU_OPEN, "Open Yardmaster", true, None::<&str>)?;
    let window = MenuItem::with_id(app, MENU_WINDOW, "Open Window…", true, None::<&str>)?;
    let rescan = MenuItem::with_id(app, MENU_RESCAN, "Rescan Now", true, Some("CmdOrCtrl+R"))?;
    let autostart_on = app.autolaunch().is_enabled().unwrap_or(false);
    let autostart = CheckMenuItem::with_id(
        app,
        MENU_AUTOSTART,
        "Launch at Login",
        true,
        autostart_on,
        None::<&str>,
    )?;
    app.manage(autostart.clone());
    let settings_item =
        MenuItem::with_id(app, MENU_SETTINGS, "Settings…", true, Some("CmdOrCtrl+,"))?;
    let quit = MenuItem::with_id(app, MENU_QUIT, "Quit Yardmaster", true, Some("CmdOrCtrl+Q"))?;
    let menu = Menu::with_items(
        app,
        &[
            &open,
            &window,
            &rescan,
            &PredefinedMenuItem::separator(app)?,
            &autostart,
            &settings_item,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;

    let state = TrayState::default();
    *state.drawn.lock().unwrap_or_else(PoisonError::into_inner) = Some((settings.tray_icon, false));
    app.manage(state);

    // Drawn at runtime as a template image (alpha only); macOS tints it to the bar.
    let icon = glyph::image(Spec::platform(settings.tray_icon, false));
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .icon_as_template(true)
        .tooltip("Yardmaster")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| on_menu(app, &event))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(shared) = app.try_state::<std::sync::Arc<Shared>>() {
                    shared.set_anchor(rect);
                }
                toggle(app, Some(rect));
            }
        })
        .build(app)?;
    Ok(())
}

fn on_menu(app: &AppHandle, event: &MenuEvent) {
    match event.id().as_ref() {
        MENU_OPEN => show(app, None),
        MENU_WINDOW => {
            if let Err(e) = crate::dashboard::open(app, None) {
                eprintln!("yardmaster: main window: {e}");
            }
        }
        MENU_RESCAN => {
            if let Some(shared) = app.try_state::<std::sync::Arc<Shared>>() {
                shared.request_scan();
            }
        }
        MENU_AUTOSTART => {
            let manager = app.autolaunch();
            let result = if manager.is_enabled().unwrap_or(false) {
                manager.disable()
            } else {
                manager.enable()
            };
            if let Err(e) = result {
                eprintln!("yardmaster: launch at login: {e}");
            }
            // The check mark follows the real state; re-read it rather than trusting the toggle.
            if let Some(item) = autostart_item(app) {
                let _ = item.set_checked(manager.is_enabled().unwrap_or(false));
            }
        }
        MENU_SETTINGS => {
            show(app, None);
            let _ = app.emit(EVENT_NAVIGATE, serde_json::json!({ "view": "settings" }));
        }
        MENU_QUIT => app.exit(0),
        _ => {}
    }
}

/// The "Launch at Login" check item, kept in managed state because Tauri's tray icon
/// does not expose its menu for lookup.
fn autostart_item(app: &AppHandle) -> Option<CheckMenuItem<tauri::Wry>> {
    app.try_state::<CheckMenuItem<tauri::Wry>>()
        .map(|item| item.inner().clone())
}

/// `Yardmaster — 5 ports listening · 2 agents · 1 waiting`.
fn tooltip(listening: usize, noun: &str, agents: &[&str]) -> String {
    let mut out = format!("Yardmaster — {listening} {noun} listening");
    for part in agents.iter().filter(|p| !p.is_empty()) {
        out.push_str(" · ");
        out.push_str(part);
    }
    out
}

/// Update glyph, count, and tooltip from the latest rows. Safe to call from any thread;
/// the icon and title changes are marshalled to the main thread by Tauri.
pub fn refresh(app: &AppHandle, rows: &[PortRow], agents: &AgentsPayload, settings: &AppSettings) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let listening = view::visible_count(rows);
    let count = match settings.tray_count {
        TrayCount::Off => None,
        TrayCount::All => Some(listening),
        TrayCount::Dev => Some(view::dev_count(rows)),
    };
    let title = count.filter(|c| *c > 0).map(|c| c.to_string());
    let noun = if listening == 1 { "port" } else { "ports" };
    let _ = tray.set_title(title);
    let _ = tray.set_tooltip(Some(tooltip(
        listening,
        noun,
        &[&agents.summary, &agents.leftover_summary],
    )));

    let Some(state) = app.try_state::<TrayState>() else {
        return;
    };
    let want = (
        settings.tray_icon,
        settings.tray_attention
            && (view::needs_attention(rows) || agents.waiting > 0 || agents.sweepable > 0),
    );
    let redraw = {
        let mut drawn = state.drawn.lock().unwrap_or_else(PoisonError::into_inner);
        let changed = *drawn != Some(want);
        *drawn = Some(want);
        changed
    };
    if redraw {
        let _ = tray.set_icon(Some(glyph::image(Spec::platform(want.0, want.1))));
    }
    let previous = state
        .last_count
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .replace(listening);
    if settings.tray_pulse && previous.is_some_and(|p| p != listening) {
        pulse(app.clone());
    }
}

/// Fade the glyph out and back twice, about half a second in total. Skipped while a
/// pulse is already running.
fn pulse(app: AppHandle) {
    const FRAMES: [f32; 6] = [0.3, 0.65, 1.0, 0.3, 0.65, 1.0];
    const FRAME: Duration = Duration::from_millis(90);
    let already = app
        .try_state::<TrayState>()
        .is_none_or(|state| state.pulsing.swap(true, Ordering::Relaxed));
    if already {
        return;
    }
    let handle = app.clone();
    let spawned = thread::Builder::new()
        .name("yardmaster-tray-pulse".into())
        .spawn(move || {
            if let (Some(tray), Some(state)) =
                (app.tray_by_id(TRAY_ID), app.try_state::<TrayState>())
            {
                for alpha in FRAMES {
                    // Re-read each frame so a redraw during the pulse is not undone.
                    let (icon, attention) = state.drawn().unwrap_or((TrayIcon::Ring, false));
                    let spec = Spec::platform(icon, attention).with_alpha(alpha);
                    let _ = tray.set_icon(Some(glyph::image(spec)));
                    thread::sleep(FRAME);
                }
                state.pulsing.store(false, Ordering::Relaxed);
            }
        });
    if spawned.is_err() {
        if let Some(state) = handle.try_state::<TrayState>() {
            state.pulsing.store(false, Ordering::Relaxed);
        }
    }
}

/// Resize the popover to the configured size and, if it is showing, re-anchor it.
pub fn apply_size(app: &AppHandle, width: u16, height: u16) {
    let Some(window) = app.get_webview_window(WINDOW_LABEL) else {
        return;
    };
    let _ = window.set_size(LogicalSize::new(f64::from(width), f64::from(height)));
    if window.is_visible().unwrap_or(false) {
        show(app, None);
    }
}

/// Show the popover if hidden, hide it otherwise.
pub fn toggle(app: &AppHandle, anchor: Option<Rect>) {
    let Some(window) = app.get_webview_window(WINDOW_LABEL) else {
        return;
    };
    if window.is_visible().unwrap_or(false) {
        hide(app);
    } else {
        show(app, anchor);
    }
}

/// Show and focus the popover, positioned relative to the tray icon when known.
///
/// Without an anchor (menu item, global shortcut) the last clicked tray rect is reused;
/// before any click the popover opens at the top centre of the monitor under the cursor.
pub fn show(app: &AppHandle, anchor: Option<Rect>) {
    let Some(window) = app.get_webview_window(WINDOW_LABEL) else {
        return;
    };
    let shared = app.try_state::<std::sync::Arc<Shared>>();
    let anchor = anchor.or_else(|| shared.as_ref().and_then(|s| s.anchor()));
    let placed = match anchor {
        Some(rect) => position_for(app, &window, &rect),
        None => fallback_position(app, &window).map(|p| (p, None)),
    };
    if let Some((pos, arrow_x)) = placed {
        let _ = window.set_position(pos);
        let _ = app.emit(EVENT_ANCHOR, AnchorPayload { arrow_x });
    }
    let _ = window.show();
    let _ = window.set_focus();
    if let Some(shared) = app.try_state::<std::sync::Arc<Shared>>() {
        shared.set_visible(true);
    }
}

/// Hide the popover and drop polling to the background cadence.
pub fn hide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(WINDOW_LABEL) {
        let _ = window.hide();
    }
    if let Some(shared) = app.try_state::<std::sync::Arc<Shared>>() {
        shared.set_visible(false);
    }
}

/// Logical position that places the popover next to the icon on the icon's monitor,
/// plus the arrow offset inside the window (only when hanging below the icon).
fn position_for(
    app: &AppHandle,
    window: &WebviewWindow,
    rect: &Rect,
) -> Option<(LogicalPosition<f64>, Option<f64>)> {
    let monitor = monitor_containing(app, rect)?;
    let scale = monitor.scale_factor();

    let icon_pos = rect.position.to_logical::<f64>(scale);
    let icon_size = rect.size.to_logical::<f64>(scale);
    let icon = Box2 {
        x: icon_pos.x,
        y: icon_pos.y,
        w: icon_size.width,
        h: icon_size.height,
    };

    let work = monitor.work_area();
    let work_pos = work.position.to_logical::<f64>(scale);
    let work_size = work.size.to_logical::<f64>(scale);
    let work = Box2 {
        x: work_pos.x,
        y: work_pos.y,
        w: work_size.width,
        h: work_size.height,
    };

    let size = window.outer_size().ok()?.to_logical::<f64>(scale);
    let (x, y) = popover_origin(icon, (size.width, size.height), work);
    let below = y > icon.y;
    let arrow_x = below.then(|| (icon.x + icon.w / 2.0 - x).clamp(16.0, size.width - 16.0));
    Some((LogicalPosition::new(x, y), arrow_x))
}

/// Top centre of the monitor under the cursor (or the primary one).
fn fallback_position(app: &AppHandle, window: &WebviewWindow) -> Option<LogicalPosition<f64>> {
    let cursor = app.cursor_position().ok();
    let monitors = app.available_monitors().ok()?;
    let monitor = cursor
        .and_then(|c| {
            monitors.into_iter().find(|m| {
                let p = m.position();
                let s = m.size();
                c.x >= f64::from(p.x)
                    && c.x < f64::from(p.x) + f64::from(s.width)
                    && c.y >= f64::from(p.y)
                    && c.y < f64::from(p.y) + f64::from(s.height)
            })
        })
        .or_else(|| app.primary_monitor().ok().flatten())?;
    let scale = monitor.scale_factor();
    let work = monitor.work_area();
    let work_pos = work.position.to_logical::<f64>(scale);
    let work_size = work.size.to_logical::<f64>(scale);
    let size = window.outer_size().ok()?.to_logical::<f64>(scale);
    let x = work_pos.x + (work_size.width - size.width) / 2.0;
    let y = work_pos.y + MARGIN;
    Some(LogicalPosition::new(x, y))
}

/// Monitor whose physical bounds contain the centre of the tray icon.
fn monitor_containing(app: &AppHandle, rect: &Rect) -> Option<Monitor> {
    let monitors = app.available_monitors().ok()?;
    // Physical centre; tray rects are reported in physical pixels with a top-left origin.
    let (cx, cy) = match (rect.position, rect.size) {
        (tauri::Position::Physical(p), tauri::Size::Physical(s)) => (
            f64::from(p.x) + f64::from(s.width) / 2.0,
            f64::from(p.y) + f64::from(s.height) / 2.0,
        ),
        (pos, size) => {
            // Logical variants: convert with the primary monitor's scale as a best effort.
            let scale = app
                .primary_monitor()
                .ok()
                .flatten()
                .map_or(1.0, |m| m.scale_factor());
            let p = pos.to_physical::<f64>(scale);
            let s = size.to_physical::<f64>(scale);
            (p.x + s.width / 2.0, p.y + s.height / 2.0)
        }
    };
    monitors
        .into_iter()
        .find(|m| {
            let p = m.position();
            let s = m.size();
            let x0 = f64::from(p.x);
            let y0 = f64::from(p.y);
            cx >= x0 && cx < x0 + f64::from(s.width) && cy >= y0 && cy < y0 + f64::from(s.height)
        })
        .or_else(|| app.primary_monitor().ok().flatten())
}

/// Axis-aligned box in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Box2 {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// Top-left corner for a popover of `size` anchored to `icon`, kept inside `work`.
///
/// Prefers hanging below the icon (macOS menu bar); flips above when the icon sits in the
/// lower half of the work area (Windows / Linux bottom panels).
fn popover_origin(icon: Box2, size: (f64, f64), work: Box2) -> (f64, f64) {
    let (w, h) = size;
    let min_x = work.x + MARGIN;
    let max_x = (work.x + work.w - w - MARGIN).max(min_x);
    let x = (icon.x + icon.w / 2.0 - w / 2.0).clamp(min_x, max_x);

    let icon_center_y = icon.y + icon.h / 2.0;
    let below = icon.y + icon.h + GAP;
    let above = icon.y - h - GAP;
    let min_y = work.y + MARGIN;
    let max_y = (work.y + work.h - h - MARGIN).max(min_y);
    let y = if icon_center_y < work.y + work.h / 2.0 {
        below
    } else {
        above
    };
    (x, y.clamp(min_y, max_y))
}

#[cfg(test)]
mod tests {
    // The expected values are small integers in f64; exact comparison is intended.
    #![allow(clippy::float_cmp)]

    use super::*;

    const WORK: Box2 = Box2 {
        x: 0.0,
        y: 25.0,
        w: 1440.0,
        h: 875.0,
    };

    #[test]
    fn hangs_below_a_menu_bar_icon_centred() {
        let icon = Box2 {
            x: 1200.0,
            y: 0.0,
            w: 40.0,
            h: 24.0,
        };
        let (x, y) = popover_origin(icon, (400.0, 520.0), WORK);
        assert_eq!(x, 1020.0);
        assert_eq!(y, 25.0 + MARGIN); // clamped to the work area top, just under the bar
    }

    #[test]
    fn clamps_to_the_right_edge() {
        let icon = Box2 {
            x: 1420.0,
            y: 0.0,
            w: 20.0,
            h: 24.0,
        };
        let (x, _) = popover_origin(icon, (400.0, 520.0), WORK);
        assert_eq!(x, 1440.0 - 400.0 - MARGIN);
    }

    #[test]
    fn flips_above_a_bottom_taskbar_icon() {
        let work = Box2 {
            x: 0.0,
            y: 0.0,
            w: 1920.0,
            h: 1040.0,
        };
        let icon = Box2 {
            x: 1800.0,
            y: 1044.0,
            w: 24.0,
            h: 24.0,
        };
        let (_, y) = popover_origin(icon, (400.0, 520.0), work);
        assert_eq!(y, 1040.0 - 520.0 - MARGIN);
    }

    #[test]
    fn secondary_monitor_offset_is_respected() {
        let work = Box2 {
            x: 1440.0,
            y: 25.0,
            w: 1920.0,
            h: 1055.0,
        };
        let icon = Box2 {
            x: 1500.0,
            y: 0.0,
            w: 24.0,
            h: 24.0,
        };
        let (x, _) = popover_origin(icon, (400.0, 520.0), work);
        assert_eq!(x, 1448.0);
    }
}
