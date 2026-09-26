//! Menu-bar / system-tray icon and the popover window that hangs off it.
//!
//! Left click toggles the popover directly under (or, on bottom taskbars, above) the
//! icon. Right click opens a small native menu. The icon title shows the number of
//! listening ports so the count is visible without opening anything.

use tauri::image::Image;
use tauri::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, LogicalPosition, Manager, Monitor, Rect, WebviewWindow};

use crate::poller::Shared;

/// Id of the single tray icon.
pub const TRAY_ID: &str = "main";
/// Label of the popover window, as declared in `tauri.conf.json`.
pub const WINDOW_LABEL: &str = "main";

const MENU_OPEN: &str = "open";
const MENU_RESCAN: &str = "rescan";
const MENU_QUIT: &str = "quit";

/// Gap between the icon and the popover, in logical pixels.
const GAP: f64 = 6.0;
/// Minimum distance from the work-area edge, in logical pixels.
const MARGIN: f64 = 8.0;

/// Create the tray icon. Call once from `setup`.
///
/// # Errors
///
/// Returns the Tauri error when the icon or its menu cannot be created.
pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, MENU_OPEN, "Open PortKit", true, None::<&str>)?;
    let rescan = MenuItem::with_id(app, MENU_RESCAN, "Rescan now", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, MENU_QUIT, "Quit PortKit", true, Some("CmdOrCtrl+Q"))?;
    let separator = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &rescan, &separator, &quit])?;

    // 44x44 template glyph; macOS scales it to the 18pt menu-bar height itself.
    let icon = Image::from_bytes(include_bytes!("../icons/tray@2x.png"))?;

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .icon_as_template(true)
        .tooltip("PortKit")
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
        MENU_RESCAN => {
            if let Some(shared) = app.try_state::<std::sync::Arc<Shared>>() {
                shared.request_scan();
            }
        }
        MENU_QUIT => app.exit(0),
        _ => {}
    }
}

/// Update the count shown next to the icon. Safe to call from any thread.
pub fn set_count(app: &AppHandle, count: usize) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let title = if count == 0 {
        None
    } else {
        Some(count.to_string())
    };
    let noun = if count == 1 { "port" } else { "ports" };
    let _ = tray.set_title(title);
    let _ = tray.set_tooltip(Some(format!("PortKit — {count} {noun} listening")));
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
    let pos = match anchor {
        Some(rect) => position_for(app, &window, &rect),
        None => fallback_position(app, &window),
    };
    if let Some(pos) = pos {
        let _ = window.set_position(pos);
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

/// Logical position that places the popover next to the icon on the icon's monitor.
fn position_for(
    app: &AppHandle,
    window: &WebviewWindow,
    rect: &Rect,
) -> Option<LogicalPosition<f64>> {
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
    Some(LogicalPosition::new(x, y))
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
