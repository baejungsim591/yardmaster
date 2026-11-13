//! The menu-bar item as one image: the brand mark and the slots the user picked
//! (agents, ports, tokens today, each tool's limit), left to right.
//!
//! macOS shows a status item's image at 18 pt high and as wide as its aspect ratio, so
//! the whole item is drawn here as a *template* image (black ink, meaning in the alpha
//! channel) and tinted by the menu bar itself, light or dark. Every slot reserves the
//! width of its widest value, so the item does not jitter as numbers change, and the
//! item stops at [`MAX_WIDTH`]: slots that do not fit are left out (the tooltip still
//! names them). Text is the bundled Geist Mono through `ab_glyph`.
//!
//! Windows tray icons are square and Linux indicators resample theirs, so there only the
//! mark is drawn and the slots become a line of text ([`text_line`]: the indicator label
//! on Linux, the tooltip everywhere).

use std::sync::OnceLock;

use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
use serde::Serialize;
use yardmaster_agents::AgentLimits;
use yardmaster_core::{Agent, MenuModule, MenuSlot, SlotStyle, TrayIcon};

use crate::glyph::{self, Spec};

/// Image height in pixels: 18 pt at 2×.
pub const HEIGHT: u32 = glyph::SIZE;
/// Widest item, in pixels (150 pt): wider items crowd other apps out of the menu bar.
pub const MAX_WIDTH: u32 = 300;
/// The mark is square: [`glyph::SIZE`] pixels.
const MARK_WIDTH: f32 = 36.0;
/// Air between two slots.
const GAP: f32 = 12.0;
/// One-line text (`CC 13%`).
const TEXT_PX: f32 = 24.0;
/// Between a one-line label and its value; narrower than a monospace space.
const TEXT_GAP: f32 = 6.0;
/// The small label of a stacked slot.
const LABEL_PX: f32 = 15.0;
/// The value under it.
const VALUE_PX: f32 = 21.0;
/// Baselines: one-line text centred on the cap height; label and value stacked.
const TEXT_BASELINE: f32 = 26.5;
const LABEL_BASELINE: f32 = 13.0;
const VALUE_BASELINE: f32 = 33.5;
/// Two bars under a label: shortest window, then the longest.
const BAR_WIDTH: f32 = 40.0;
const BAR_HEIGHT: f32 = 4.0;
const BAR_TOPS: [f32; 2] = [18.0, 27.0];
/// Ring: diameter, stroke, and the gap to the text after it.
const RING: f32 = 28.0;
const RING_STROKE: f32 = 4.0;
const RING_GAP: f32 = 6.0;
/// Alpha of an empty track (bars, ring) against full ink.
const TRACK: f32 = 0.3;

/// Geist Mono Medium, OFL-1.1 (`assets/fonts/GeistMono-OFL.txt`).
static FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/GeistMono-Medium.ttf");

fn font() -> Option<&'static FontRef<'static>> {
    static FONT: OnceLock<Option<FontRef<'static>>> = OnceLock::new();
    FONT.get_or_init(|| FontRef::try_from_slice(FONT_BYTES).ok())
        .as_ref()
}

/// The numbers the slots show, gathered by the poller.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Readings {
    /// Live agent sessions.
    pub running: usize,
    /// Of those, waiting for the user.
    pub waiting: usize,
    /// Ports listed by default.
    pub ports: usize,
    /// Dev servers.
    pub dev_ports: usize,
    /// Tokens since local midnight; `None` until counted.
    pub tokens_today: Option<u64>,
    /// Claude Code's windows as used now, shortest first, in whole percent.
    pub claude: Option<Vec<u8>>,
    /// Codex's, the same way.
    pub codex: Option<Vec<u8>>,
}

impl Readings {
    /// Each tool's windows from the poller's readings, as used at `now_ms` (0 % once a
    /// window has reset).
    pub fn set_limits(&mut self, limits: &[AgentLimits], now_ms: u64) {
        let windows = |agent: &Agent| {
            limits.iter().find(|l| &l.agent == agent).map(|l| {
                let mut w: Vec<_> = l.limits.windows.iter().collect();
                w.sort_by_key(|w| w.window_minutes.unwrap_or(u64::MAX));
                w.iter()
                    .map(|w| {
                        // Clamped to 0–100 first, so the cast cannot truncate.
                        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                        let p = w.used_at(now_ms).clamp(0.0, 100.0).round() as u8;
                        p
                    })
                    .collect()
            })
        };
        self.claude = windows(&Agent::ClaudeCode);
        self.codex = windows(&Agent::Codex);
    }
}

/// Everything one drawing depends on; the tray redraws only when this changes.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    /// Slots in order.
    pub slots: Vec<MenuSlot>,
    /// Their numbers.
    pub readings: Readings,
    /// Mark shape.
    pub icon: TrayIcon,
    /// Attention badge on the mark.
    pub attention: bool,
    /// Alpha of the mark alone (the pulse fades it).
    pub mark_alpha: f32,
}

/// What a slot says, before drawing.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Content {
    /// `CC`, `AGENTS`; empty for a bare count.
    label: &'static str,
    /// One-line label (`CC`, `AG`); empty for a bare count.
    short: &'static str,
    /// `13%`, `3·1`, `235M`, `–` without data.
    value: String,
    /// The widest value this slot expects, so the width does not follow the number.
    reserve: usize,
    /// Window percentages (limits only), shortest first.
    windows: Vec<u8>,
}

fn content(module: MenuModule, r: &Readings) -> Option<Content> {
    let count = |label, short, n: usize| Content {
        label,
        short,
        value: n.to_string(),
        reserve: 2,
        windows: Vec::new(),
    };
    let limit = |label, windows: &Option<Vec<u8>>| Content {
        label,
        short: label,
        value: windows
            .as_ref()
            .and_then(|w| w.first())
            .map_or_else(|| "–".to_owned(), |p| format!("{p}%")),
        reserve: 4,
        windows: windows.clone().unwrap_or_default(),
    };
    Some(match module {
        MenuModule::Mark => return None,
        MenuModule::Agents => Content {
            label: "AGENTS",
            short: "AG",
            value: if r.waiting > 0 {
                format!("{}·{}", r.running, r.waiting)
            } else {
                r.running.to_string()
            },
            reserve: 3,
            windows: Vec::new(),
        },
        MenuModule::Ports => count("PORTS", "", r.ports),
        MenuModule::DevPorts => count("DEV", "", r.dev_ports),
        MenuModule::Tokens => Content {
            label: "TODAY",
            short: "TK",
            value: r.tokens_today.map_or_else(|| "–".to_owned(), compact),
            reserve: 4,
            windows: Vec::new(),
        },
        MenuModule::ClaudeLimit => limit("CC", &r.claude),
        MenuModule::CodexLimit => limit("CX", &r.codex),
    })
}

/// At most four characters: `980`, `12k`, `1.2M`, `235M`.
fn compact(n: u64) -> String {
    const UNITS: [(u64, &str); 3] = [(1_000_000_000, "B"), (1_000_000, "M"), (1_000, "k")];
    if n < 1_000 {
        return n.to_string();
    }
    for (i, (size, unit)) in UNITS.iter().enumerate().rev() {
        let next = i.checked_sub(1).and_then(|j| UNITS.get(j));
        // Token counts stay far below 2^52, so f64 holds them exactly enough.
        #[allow(clippy::cast_precision_loss)]
        let v = n as f64 / *size as f64;
        if v >= 999.5 && next.is_some() {
            continue;
        }
        return if v < 9.95 {
            format!("{v:.1}{unit}")
        } else {
            format!("{v:.0}{unit}")
        };
    }
    n.to_string()
}

/// `CC 13% · AG 3·1 · 7`: the slots as one line of text, for indicator labels and
/// tooltips.
#[must_use]
pub fn text_line(slots: &[MenuSlot], r: &Readings) -> String {
    slots
        .iter()
        .filter_map(|s| content(s.module, r))
        .map(|c| {
            if c.short.is_empty() {
                c.value
            } else {
                format!("{} {}", c.short, c.value)
            }
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Ink coverage, `width × HEIGHT`, 0–1.
struct Canvas {
    width: u32,
    ink: Vec<f32>,
}

impl Canvas {
    fn new(width: u32) -> Self {
        Self {
            width,
            ink: vec![0.0; (width * HEIGHT) as usize],
        }
    }

    fn put(&mut self, x: i64, y: i64, a: f32) {
        if x < 0 || y < 0 || x >= i64::from(self.width) || y >= i64::from(HEIGHT) {
            return;
        }
        // Both within the canvas, checked above.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let i = (y as usize) * (self.width as usize) + x as usize;
        if let Some(px) = self.ink.get_mut(i) {
            *px = px.max(a.clamp(0.0, 1.0));
        }
    }

    /// Text with its left edge at `x`.
    fn text(&mut self, text: &str, x: f32, baseline: f32, px: f32) {
        let Some(font) = font() else {
            return;
        };
        let scale = PxScale::from(px);
        let scaled = font.as_scaled(scale);
        let mut pen = x;
        for c in text.chars() {
            let id = font.glyph_id(c);
            let glyph = id.with_scale_and_position(scale, point(pen, baseline));
            pen += scaled.h_advance(id);
            let Some(outline) = font.outline_glyph(glyph) else {
                continue;
            };
            let bounds = outline.px_bounds();
            // Pixel bounds of a glyph a few dozen pixels wide.
            #[allow(clippy::cast_possible_truncation)]
            let (left, top) = (bounds.min.x as i64, bounds.min.y as i64);
            outline.draw(|gx, gy, coverage| {
                self.put(left + i64::from(gx), top + i64::from(gy), coverage);
            });
        }
    }

    /// Axis-aligned rectangle; a fractional right edge gets partial ink.
    fn rect(&mut self, left: f32, top: f32, width: f32, height: f32, alpha: f32) {
        if width <= 0.0 {
            return;
        }
        let right = left + width;
        // Coordinates within the 300 × 36 canvas.
        #[allow(clippy::cast_possible_truncation)]
        let (x0, x1, y0, y1) = (
            left.floor() as i64,
            right.ceil() as i64,
            top.round() as i64,
            (top + height).round() as i64,
        );
        for py in y0..y1 {
            for px in x0..x1 {
                #[allow(clippy::cast_precision_loss)]
                let cover = ((px as f32 + 1.0).min(right) - (px as f32).max(left)).clamp(0.0, 1.0);
                self.put(px, py, cover * alpha);
            }
        }
    }

    /// Ring centred at (`cx`, `cy`): the track, and `percent` of it in full ink from 12
    /// o'clock clockwise.
    fn ring(&mut self, cx: f32, cy: f32, percent: u8) {
        const SAMPLES: u8 = 4;
        let outer = RING / 2.0;
        let inner = outer - RING_STROKE;
        let sweep = f32::from(percent.min(100)) / 100.0 * std::f32::consts::TAU;
        // Bounding box of a 28 px ring.
        #[allow(clippy::cast_possible_truncation)]
        let (x0, y0) = ((cx - outer).floor() as i64, (cy - outer).floor() as i64);
        #[allow(clippy::cast_possible_truncation)]
        let span = (RING + 2.0) as i64;
        for py in y0..y0 + span {
            for px in x0..x0 + span {
                let (mut on, mut lit) = (0u8, 0u8);
                for sy in 0..SAMPLES {
                    for sx in 0..SAMPLES {
                        #[allow(clippy::cast_precision_loss)]
                        let x = px as f32 + (f32::from(sx) + 0.5) / f32::from(SAMPLES) - cx;
                        #[allow(clippy::cast_precision_loss)]
                        let y = py as f32 + (f32::from(sy) + 0.5) / f32::from(SAMPLES) - cy;
                        let r = (x * x + y * y).sqrt();
                        if r < inner || r > outer {
                            continue;
                        }
                        on += 1;
                        // Angle from 12 o'clock, clockwise, 0..TAU.
                        let angle = x.atan2(-y).rem_euclid(std::f32::consts::TAU);
                        if angle <= sweep {
                            lit += 1;
                        }
                    }
                }
                let total = f32::from(SAMPLES * SAMPLES);
                let a = (f32::from(lit) + f32::from(on - lit) * TRACK) / total;
                self.put(px, py, a);
            }
        }
    }

    /// Black template pixels, straight alpha.
    fn rgba(&self) -> Vec<u8> {
        self.ink
            .iter()
            .flat_map(|a| {
                // 0–1 scaled to a byte.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let a = (a * 255.0).round() as u8;
                [0, 0, 0, a]
            })
            .collect()
    }
}

/// Width of `chars` monospace characters at `px`.
fn mono_width(chars: usize, px: f32) -> f32 {
    let advance = font().map_or(px * 0.6, |f| {
        f.as_scaled(PxScale::from(px)).h_advance(f.glyph_id('0'))
    });
    // A handful of characters.
    #[allow(clippy::cast_precision_loss)]
    let n = chars as f32;
    advance * n
}

/// A slot laid out: its width and how to draw it at an x offset.
struct Placed {
    width: f32,
    style: SlotStyle,
    content: Option<Content>,
}

fn place(slot: MenuSlot, r: &Readings) -> Placed {
    let Some(c) = content(slot.module, r) else {
        return Placed {
            width: MARK_WIDTH,
            style: slot.style,
            content: None,
        };
    };
    let is_limit = matches!(
        slot.module,
        MenuModule::ClaudeLimit | MenuModule::CodexLimit
    );
    // Bars and rings belong to limits; anything else draws them stacked.
    let style = match slot.style {
        SlotStyle::Bars | SlotStyle::Ring if !is_limit => SlotStyle::Stacked,
        s => s,
    };
    let value_chars = c.value.chars().count().max(c.reserve);
    let label_w = mono_width(c.label.chars().count(), LABEL_PX);
    let width = match style {
        SlotStyle::Text => {
            let short = c.short.chars().count();
            let gap = if short > 0 { TEXT_GAP } else { 0.0 };
            mono_width(short, TEXT_PX) + gap + mono_width(value_chars, TEXT_PX)
        }
        SlotStyle::Stacked => label_w.max(mono_width(value_chars, VALUE_PX)),
        SlotStyle::Bars => label_w.max(BAR_WIDTH),
        SlotStyle::Ring => RING + RING_GAP + label_w.max(mono_width(value_chars, VALUE_PX)),
    };
    Placed {
        width: width.ceil(),
        style,
        content: Some(c),
    }
}

/// The slots that fit in [`MAX_WIDTH`], in order, and their total width; the rest are
/// left out.
fn layout(slots: &[MenuSlot], readings: &Readings) -> (Vec<Placed>, f32) {
    let mut placed: Vec<Placed> = Vec::new();
    let mut width = 0.0;
    for slot in slots {
        let p = place(*slot, readings);
        let next = if placed.is_empty() {
            p.width
        } else {
            width + GAP + p.width
        };
        #[allow(clippy::cast_precision_loss)]
        if next > MAX_WIDTH as f32 {
            break;
        }
        width = next;
        placed.push(p);
    }
    (placed, width)
}

/// Draws the item. Returns straight-alpha RGBA pixels and the width; the height is
/// [`HEIGHT`].
#[must_use]
pub fn render(frame: &Frame) -> (Vec<u8>, u32) {
    let (placed, width) = layout(&frame.slots, &frame.readings);
    // Width of at most 300 px.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let mut canvas = Canvas::new((width.ceil() as u32).max(1));
    let mut x = 0.0;
    for p in &placed {
        draw(&mut canvas, p, x, frame);
        x += p.width + GAP;
    }
    let w = canvas.width;
    (canvas.rgba(), w)
}

/// Centre `chars` of text at `px` in a slot `width` wide starting at `x`.
fn centred(x: f32, width: f32, chars: usize, px: f32) -> f32 {
    x + (width - mono_width(chars, px)) / 2.0
}

fn draw(canvas: &mut Canvas, p: &Placed, x: f32, frame: &Frame) {
    let Some(c) = &p.content else {
        let spec = Spec {
            icon: frame.icon,
            attention: frame.attention,
            alpha: frame.mark_alpha,
            rgb: [0, 0, 0],
        };
        let mark = glyph::render(spec);
        // The mark sits at a whole-pixel offset.
        #[allow(clippy::cast_possible_truncation)]
        let left = x.round() as i64;
        for (i, px) in mark.chunks_exact(4).enumerate() {
            let size = glyph::SIZE as usize;
            #[allow(clippy::cast_possible_wrap)]
            let (gx, gy) = ((i % size) as i64, (i / size) as i64);
            canvas.put(left + gx, gy, f32::from(px[3]) / 255.0);
        }
        return;
    };
    let value_len = c.value.chars().count();
    let label_len = c.label.chars().count();
    match p.style {
        SlotStyle::Text => {
            // Label on the left, value right-aligned, so digits stay put as they change.
            canvas.text(c.short, x, TEXT_BASELINE, TEXT_PX);
            let vx = x + p.width - mono_width(value_len, TEXT_PX);
            canvas.text(&c.value, vx, TEXT_BASELINE, TEXT_PX);
        }
        SlotStyle::Stacked => {
            canvas.text(
                c.label,
                centred(x, p.width, label_len, LABEL_PX),
                LABEL_BASELINE,
                LABEL_PX,
            );
            canvas.text(
                &c.value,
                centred(x, p.width, value_len, VALUE_PX),
                VALUE_BASELINE,
                VALUE_PX,
            );
        }
        SlotStyle::Bars => {
            canvas.text(
                c.label,
                centred(x, p.width, label_len, LABEL_PX),
                LABEL_BASELINE,
                LABEL_PX,
            );
            let bar_x = x + (p.width - BAR_WIDTH) / 2.0;
            // Shortest window on top, longest below; a tool with one window draws one.
            let shown = [c.windows.first(), c.windows.get(1).or(c.windows.last())];
            for (top, percent) in BAR_TOPS.iter().zip(shown) {
                canvas.rect(bar_x, *top, BAR_WIDTH, BAR_HEIGHT, TRACK);
                if let Some(p) = percent {
                    let fill = BAR_WIDTH * f32::from(*p.min(&100)) / 100.0;
                    // A used window always shows a sliver.
                    let fill = if *p > 0 { fill.max(2.0) } else { 0.0 };
                    canvas.rect(bar_x, *top, fill, BAR_HEIGHT, 1.0);
                }
            }
        }
        SlotStyle::Ring => {
            #[allow(clippy::cast_precision_loss)]
            let cy = HEIGHT as f32 / 2.0;
            canvas.ring(x + RING / 2.0, cy, c.windows.first().copied().unwrap_or(0));
            let tx = x + RING + RING_GAP;
            canvas.text(c.label, tx, LABEL_BASELINE, LABEL_PX);
            canvas.text(&c.value, tx, VALUE_BASELINE, VALUE_PX);
        }
    }
}

/// The preview Settings shows: the item drawn with the current numbers, as alpha only
/// (the WebView tints it with its own ink colour), base64.
#[derive(Debug, Clone, Serialize)]
pub struct Preview {
    /// Pixels wide; the height is [`HEIGHT`].
    pub width: u32,
    /// Pixels high.
    pub height: u32,
    /// One alpha byte per pixel, row-major, base64.
    pub alpha: String,
    /// How many of the slots fit; the ones after them are left out of the item.
    pub shown: usize,
    /// The same slots as one line of text, for screen readers and other platforms.
    pub text: String,
}

/// Draws `slots` for the Settings preview.
#[must_use]
pub fn preview(slots: Vec<MenuSlot>, readings: Readings, icon: TrayIcon) -> Preview {
    use base64::Engine as _;
    let text = text_line(&slots, &readings);
    let shown = layout(&slots, &readings).0.len();
    let frame = Frame {
        slots,
        readings,
        icon,
        attention: false,
        mark_alpha: 1.0,
    };
    let (rgba, width) = render(&frame);
    let alpha: Vec<u8> = rgba.chunks_exact(4).map(|p| p[3]).collect();
    Preview {
        width,
        height: HEIGHT,
        alpha: base64::engine::general_purpose::STANDARD.encode(alpha),
        shown,
        text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(module: MenuModule, style: SlotStyle) -> MenuSlot {
        MenuSlot::new(module, style)
    }

    fn frame(slots: Vec<MenuSlot>, readings: Readings) -> Frame {
        Frame {
            slots,
            readings,
            icon: TrayIcon::Mark,
            attention: false,
            mark_alpha: 1.0,
        }
    }

    fn ink(rgba: &[u8]) -> usize {
        rgba.chunks_exact(4).filter(|p| p[3] > 0).count()
    }

    #[test]
    fn the_font_loads_and_has_the_characters_we_draw() {
        let f = font().expect("bundled font parses");
        for c in "0123456789%·–.kMBAGENTSPORTSDEVTODAYCCXK ".chars() {
            assert_ne!(f.glyph_id(c).0, 0, "missing glyph for {c:?}");
        }
    }

    #[test]
    fn compact_numbers_fit_four_characters() {
        let cases = [
            (0, "0"),
            (980, "980"),
            (1_000, "1.0k"),
            (12_400, "12k"),
            (999_400, "999k"),
            (999_600, "1.0M"),
            (1_240_000, "1.2M"),
            (235_400_000, "235M"),
            (3_100_000_000, "3.1B"),
        ];
        for (n, want) in cases {
            assert_eq!(compact(n), want, "{n}");
            assert!(compact(n).chars().count() <= 4);
        }
    }

    #[test]
    fn values_do_not_change_the_width() {
        let slots = vec![
            slot(MenuModule::Mark, SlotStyle::Text),
            slot(MenuModule::ClaudeLimit, SlotStyle::Stacked),
            slot(MenuModule::Tokens, SlotStyle::Text),
            slot(MenuModule::Agents, SlotStyle::Stacked),
        ];
        let low = Readings {
            claude: Some(vec![3, 1]),
            tokens_today: Some(12),
            running: 1,
            ..Readings::default()
        };
        let high = Readings {
            claude: Some(vec![100, 88]),
            tokens_today: Some(235_400_000),
            running: 3,
            waiting: 1,
            ..Readings::default()
        };
        let (a, wa) = render(&frame(slots.clone(), low));
        let (b, wb) = render(&frame(slots, high));
        assert_eq!(wa, wb);
        assert_eq!(a.len(), (wa * HEIGHT * 4) as usize);
        assert_ne!(a, b);
    }

    #[test]
    fn slots_past_the_maximum_width_are_left_out() {
        let all = [
            MenuModule::Mark,
            MenuModule::Agents,
            MenuModule::ClaudeLimit,
            MenuModule::CodexLimit,
            MenuModule::Tokens,
            MenuModule::Ports,
            MenuModule::DevPorts,
        ];
        let slots: Vec<_> = all.iter().map(|m| slot(*m, SlotStyle::Ring)).collect();
        let (_, w) = render(&frame(slots.clone(), Readings::default()));
        assert!(w <= MAX_WIDTH, "{w}");
        assert!(w > MAX_WIDTH / 2);
        let p = preview(slots, Readings::default(), TrayIcon::Mark);
        assert!(p.shown > 1 && p.shown < all.len(), "{}", p.shown);
        assert_eq!(p.width, w);
    }

    #[test]
    fn the_mark_alone_is_the_glyph() {
        let (rgba, w) = render(&frame(
            vec![slot(MenuModule::Mark, SlotStyle::Text)],
            Readings::default(),
        ));
        assert_eq!(w, glyph::SIZE);
        assert!((f64::from(MARK_WIDTH) - f64::from(glyph::SIZE)).abs() < f64::EPSILON);
        let mark = glyph::render(Spec {
            icon: TrayIcon::Mark,
            attention: false,
            alpha: 1.0,
            rgb: [0, 0, 0],
        });
        assert_eq!(rgba, mark);
    }

    #[test]
    fn bars_and_rings_show_how_much_is_used() {
        let draw = |claude: Vec<u8>, style| {
            let r = Readings {
                claude: Some(claude),
                ..Readings::default()
            };
            ink(&render(&frame(vec![slot(MenuModule::ClaudeLimit, style)], r)).0)
        };
        // The track is there at 0 %; more use means more full ink, not more pixels,
        // so compare the alpha sums instead.
        let sum = |claude: Vec<u8>, style| {
            let r = Readings {
                claude: Some(claude),
                ..Readings::default()
            };
            let (rgba, _) = render(&frame(vec![slot(MenuModule::ClaudeLimit, style)], r));
            rgba.chunks_exact(4).map(|p| u32::from(p[3])).sum::<u32>()
        };
        assert!(draw(vec![0, 0], SlotStyle::Bars) > 0);
        assert!(sum(vec![80, 40], SlotStyle::Bars) > sum(vec![10, 5], SlotStyle::Bars));
        assert!(sum(vec![80], SlotStyle::Ring) > sum(vec![10], SlotStyle::Ring));
    }

    #[test]
    fn bars_and_rings_fall_back_to_stacked_outside_limits() {
        let p = place(
            slot(MenuModule::Ports, SlotStyle::Ring),
            &Readings::default(),
        );
        assert_eq!(p.style, SlotStyle::Stacked);
    }

    #[test]
    fn text_line_names_each_slot() {
        let slots = vec![
            slot(MenuModule::Mark, SlotStyle::Text),
            slot(MenuModule::ClaudeLimit, SlotStyle::Bars),
            slot(MenuModule::Agents, SlotStyle::Text),
            slot(MenuModule::Ports, SlotStyle::Text),
            slot(MenuModule::CodexLimit, SlotStyle::Text),
        ];
        let r = Readings {
            claude: Some(vec![13, 12]),
            running: 3,
            waiting: 1,
            ports: 7,
            ..Readings::default()
        };
        assert_eq!(text_line(&slots, &r), "CC 13% · AG 3·1 · 7 · CX –");
    }

    #[test]
    fn readings_take_each_window_as_used_now() {
        use yardmaster_agents::{RateLimits, RateWindow};
        let window = |minutes, used, reset| RateWindow {
            used_percent: used,
            window_minutes: Some(minutes),
            resets_at_ms: Some(reset),
            scope: None,
        };
        let limits = vec![AgentLimits {
            agent: Agent::ClaudeCode,
            limits: RateLimits {
                at_ms: 0,
                plan: None,
                windows: vec![window(10_080, 41.6, 9_000), window(300, 77.0, 500)],
                source: None,
                resets: None,
            },
        }];
        let mut r = Readings::default();
        r.set_limits(&limits, 1_000);
        // The 5-hour window reset at 500, so it reads 0 %; shortest first.
        assert_eq!(r.claude, Some(vec![0, 42]));
        assert_eq!(r.codex, None);
    }
}
