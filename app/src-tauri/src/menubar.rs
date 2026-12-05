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
// Every length below is in pixels at 2× and even, so the copy a 1× display gets (macOS
// halves the image itself) keeps sharp baselines, cap tops, bar edges and ring centres
// instead of smearing each edge over two half-grey rows.

/// Air between two slots.
const GAP: f32 = 12.0;
/// Text sizes are given as cap heights (the height of `H` and of the digits), not as
/// ab_glyph's pixel scale, which spans ascent to descent (1.3 em in Geist Mono) and
/// made the old "24 px" text 6.5 pt tall. The menu bar's own 13 pt text has 9 pt caps.
/// One-line text (`CC 13%`): 8 pt caps.
const TEXT_CAP: f32 = 16.0;
/// Between a one-line label and its value; narrower than a monospace space.
const TEXT_GAP: f32 = 6.0;
/// The small label of a stacked slot: 6 pt caps, the smallest that still reads at 1×.
const LABEL_CAP: f32 = 12.0;
/// The value under it, as large as the one-line text.
const VALUE_CAP: f32 = 16.0;
/// Baselines: one-line text centred (caps 10–26); label caps 2–14, value caps 18–34.
const TEXT_BASELINE: f32 = 26.0;
const LABEL_BASELINE: f32 = 14.0;
const VALUE_BASELINE: f32 = 34.0;
/// Extra ink to the right of every glyph stem: Geist Mono Medium's stems are about
/// 1.5 px at these sizes, which a 1× display turns into a grey hairline.
const EMBOLDEN: i64 = 1;
/// Two bars under a label: shortest window (rows 18–24), then the longest (28–34).
const BAR_WIDTH: f32 = 48.0;
const BAR_HEIGHT: f32 = 6.0;
const BAR_TOPS: [f32; 2] = [18.0, 28.0];
/// Ring: diameter, stroke, and the gap to the text after it.
const RING: f32 = 32.0;
const RING_STROKE: f32 = 6.0;
const RING_GAP: f32 = 6.0;
/// Alpha of an empty track (bars, ring) against full ink.
const TRACK: f32 = 0.35;

/// Geist Mono Medium, OFL-1.1 (`assets/fonts/GeistMono-OFL.txt`).
static FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/GeistMono-Medium.ttf");

fn font() -> Option<&'static FontRef<'static>> {
    static FONT: OnceLock<Option<FontRef<'static>>> = OnceLock::new();
    FONT.get_or_init(|| FontRef::try_from_slice(FONT_BYTES).ok())
        .as_ref()
}

/// The font's cap height in font units (the top of `H`), and its height from ascent to
/// descent, which is what ab_glyph's pixel scale measures.
fn cap_units(font: &FontRef<'_>) -> Option<(f32, f32)> {
    // `H` sits on the baseline, so its far edge from 0 is the cap height whichever way
    // the bounds are oriented.
    let b = font.outline(font.glyph_id('H'))?.bounds;
    let cap = b.min.y.abs().max(b.max.y.abs());
    let height = font.height_unscaled();
    (cap > 0.0 && height > 0.0).then_some((cap, height))
}

/// The ab_glyph scale whose capitals are `cap` pixels tall.
fn scale_for(cap: f32) -> PxScale {
    // Geist Mono: caps are 710 of 1300 units; the fallback only matters without a font.
    let (cap_u, height_u) = font().and_then(cap_units).unwrap_or((710.0, 1300.0));
    PxScale::from(cap * height_u / cap_u)
}

/// The monospace advance at `cap`, rounded to an even number of pixels so every glyph
/// starts on the same sub-pixel phase at 2× and on a whole pixel at 1×.
fn advance(cap: f32) -> f32 {
    let scale = scale_for(cap);
    let raw = font().map_or(scale.x * 0.46, |f| {
        f.as_scaled(scale).h_advance(f.glyph_id('0'))
    });
    even(raw)
}

/// Rounded to the nearest even pixel.
fn even(v: f32) -> f32 {
    (v / 2.0).round() * 2.0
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
    /// Free bytes on the home volume; `None` until read (or when the OS reports none).
    pub free_bytes: Option<u64>,
}

impl Readings {
    /// Each tool's windows from the poller's readings, as used at `now_ms` (0 % once a
    /// window has reset). Windows whose `<tool id>/<window key>` is in `hidden` are
    /// skipped.
    pub fn set_limits(&mut self, limits: &[AgentLimits], hidden: &[String], now_ms: u64) {
        let windows = |agent: &Agent| {
            limits.iter().find(|l| &l.agent == agent).map(|l| {
                let id = crate::usage_view::limits_key(agent);
                let mut w: Vec<_> = l
                    .limits
                    .windows
                    .iter()
                    .filter(|w| {
                        let key = format!("{id}/{}", crate::usage_view::window_key(w));
                        !hidden.contains(&key)
                    })
                    .collect();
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
        MenuModule::Disk => Content {
            label: "DISK",
            short: "FREE",
            value: r.free_bytes.map_or_else(|| "–".to_owned(), free_text),
            reserve: 4,
            windows: Vec::new(),
        },
    })
}

/// Free space in at most four characters, decimal like the rest of the app: `980M`,
/// `9.5G`, `212G`, `1.2T`.
fn free_text(bytes: u64) -> String {
    const G: u64 = 1_000_000_000;
    // Disk sizes stay far below 2^52, so f64 holds them exactly enough.
    #[allow(clippy::cast_precision_loss)]
    let (v, unit) = if bytes >= 999 * G + G / 2 {
        (bytes as f64 / (1_000.0 * G as f64), "T")
    } else if bytes >= G - G / 2_000 {
        (bytes as f64 / G as f64, "G")
    } else {
        (bytes as f64 / 1_000_000.0, "M")
    };
    if v < 9.95 {
        format!("{v:.1}{unit}")
    } else {
        format!("{v:.0}{unit}")
    }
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

    /// Text with capitals `cap` pixels tall, its left edge at `x` (an even pixel), each
    /// glyph on an even-pixel advance and widened by [`EMBOLDEN`].
    fn text(&mut self, text: &str, x: f32, baseline: f32, cap: f32) {
        let Some(font) = font() else {
            return;
        };
        let scale = scale_for(cap);
        let step = advance(cap);
        let mut pen = even(x);
        for c in text.chars() {
            let id = font.glyph_id(c);
            let glyph = id.with_scale_and_position(scale, point(pen, baseline));
            pen += step;
            let Some(outline) = font.outline_glyph(glyph) else {
                continue;
            };
            let bounds = outline.px_bounds();
            // Pixel bounds of a glyph a few dozen pixels wide.
            #[allow(clippy::cast_possible_truncation)]
            let (left, top) = (bounds.min.x as i64, bounds.min.y as i64);
            outline.draw(|gx, gy, coverage| {
                let (px, py) = (left + i64::from(gx), top + i64::from(gy));
                for dx in 0..=EMBOLDEN {
                    self.put(px + dx, py, coverage);
                }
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
        // Bounding box of a 32 px ring.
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

/// Width of `chars` monospace characters with `cap`-pixel capitals; always even.
fn mono_width(chars: usize, cap: f32) -> f32 {
    // A handful of characters.
    #[allow(clippy::cast_precision_loss)]
    let n = chars as f32;
    advance(cap) * n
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
    let label_w = mono_width(c.label.chars().count(), LABEL_CAP);
    let width = match style {
        SlotStyle::Text => {
            let short = c.short.chars().count();
            let gap = if short > 0 { TEXT_GAP } else { 0.0 };
            mono_width(short, TEXT_CAP) + gap + mono_width(value_chars, TEXT_CAP)
        }
        SlotStyle::Stacked => label_w.max(mono_width(value_chars, VALUE_CAP)),
        SlotStyle::Bars => label_w.max(BAR_WIDTH),
        SlotStyle::Ring => RING + RING_GAP + label_w.max(mono_width(value_chars, VALUE_CAP)),
    };
    Placed {
        width: (width / 2.0).ceil() * 2.0,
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

/// Centre `chars` of text with `cap`-pixel capitals in a slot `width` wide starting at
/// `x`, on an even pixel.
fn centred(x: f32, width: f32, chars: usize, cap: f32) -> f32 {
    x + even((width - mono_width(chars, cap)) / 2.0)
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
            canvas.text(c.short, x, TEXT_BASELINE, TEXT_CAP);
            let vx = x + p.width - mono_width(value_len, TEXT_CAP);
            canvas.text(&c.value, vx, TEXT_BASELINE, TEXT_CAP);
        }
        SlotStyle::Stacked => {
            canvas.text(
                c.label,
                centred(x, p.width, label_len, LABEL_CAP),
                LABEL_BASELINE,
                LABEL_CAP,
            );
            canvas.text(
                &c.value,
                centred(x, p.width, value_len, VALUE_CAP),
                VALUE_BASELINE,
                VALUE_CAP,
            );
        }
        SlotStyle::Bars => {
            canvas.text(
                c.label,
                centred(x, p.width, label_len, LABEL_CAP),
                LABEL_BASELINE,
                LABEL_CAP,
            );
            let bar_x = x + even((p.width - BAR_WIDTH) / 2.0);
            // Shortest window on top, longest below; a tool with one window draws one.
            let shown = [c.windows.first(), c.windows.get(1).or(c.windows.last())];
            for (top, percent) in BAR_TOPS.iter().zip(shown) {
                canvas.rect(bar_x, *top, BAR_WIDTH, BAR_HEIGHT, TRACK);
                if let Some(p) = percent {
                    // Whole points, so the fill ends on a sharp edge at 1× too; a used
                    // window always shows at least one.
                    let fill = even(BAR_WIDTH * f32::from(*p.min(&100)) / 100.0);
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
            canvas.text(c.label, tx, LABEL_BASELINE, LABEL_CAP);
            canvas.text(&c.value, tx, VALUE_BASELINE, VALUE_CAP);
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
    fn text_sizes_are_cap_heights_on_even_pixels() {
        // `H` drawn at the label size is LABEL_CAP pixels tall, sitting on the baseline.
        let f = font().expect("bundled font parses");
        for cap in [LABEL_CAP, VALUE_CAP, TEXT_CAP] {
            let g = f
                .glyph_id('H')
                .with_scale_and_position(scale_for(cap), point(0.0, 20.0));
            let b = f.outline_glyph(g).expect("H has an outline").px_bounds();
            assert!((20.0 - b.min.y - cap).abs() <= 1.0, "{cap}: {b:?}");
            let a = advance(cap);
            assert!(a >= 2.0 && (a % 2.0).abs() < f32::EPSILON, "{cap}: {a}");
        }
        // Every slot is an even number of pixels wide, so the next one starts on the
        // grid a 1× display keeps.
        let r = Readings::default();
        for module in [
            MenuModule::Agents,
            MenuModule::Tokens,
            MenuModule::ClaudeLimit,
        ] {
            for style in [
                SlotStyle::Text,
                SlotStyle::Stacked,
                SlotStyle::Bars,
                SlotStyle::Ring,
            ] {
                let w = place(slot(module, style), &r).width;
                assert!((w % 2.0).abs() < f32::EPSILON, "{module:?} {style:?}: {w}");
            }
        }
    }

    #[test]
    fn free_space_fits_four_characters() {
        let cases = [
            (0, "0.0M"),
            (980_000_000, "980M"),
            (999_700_000, "1.0G"),
            (9_500_000_000, "9.5G"),
            (212_400_000_000, "212G"),
            (999_700_000_000, "1.0T"),
            (1_240_000_000_000, "1.2T"),
        ];
        for (n, want) in cases {
            assert_eq!(free_text(n), want, "{n}");
            assert!(free_text(n).chars().count() <= 4);
        }
    }

    #[test]
    fn the_disk_slot_reads_free_space_or_a_dash() {
        let slots = [MenuSlot::new(MenuModule::Disk, SlotStyle::Text)];
        let none = Readings::default();
        assert_eq!(text_line(&slots, &none), "FREE –");
        let some = Readings {
            free_bytes: Some(212_400_000_000),
            ..Readings::default()
        };
        assert_eq!(text_line(&slots, &some), "FREE 212G");
        let c = content(MenuModule::Disk, &some).expect("content");
        assert_eq!((c.label, c.value.as_str()), ("DISK", "212G"));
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
        r.set_limits(&limits, &[], 1_000);
        // The 5-hour window reset at 500, so it reads 0 %; shortest first.
        assert_eq!(r.claude, Some(vec![0, 42]));
        // A hidden window leaves the numbers.
        r.set_limits(&limits, &["claude-code/300".to_owned()], 1_000);
        assert_eq!(r.claude, Some(vec![42]));
        r.set_limits(&limits, &["codex/300".to_owned()], 1_000);
        assert_eq!(r.claude, Some(vec![0, 42]));
        assert_eq!(r.codex, None);
    }

    /// The by-eye check of the drawing (see `dump::dump`); test-only pixel arithmetic.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::many_single_char_names,
        clippy::too_many_lines,
        clippy::type_complexity,
        reason = "a throwaway image dump: small images, short names, one long setup"
    )]
    mod dump {
        use super::*;

        /// Contact sheets of every module × style, as the menu bar shows them, for looking
        /// at by eye: `cargo test -p yardmaster-app --lib menubar::tests::dump -- --ignored`
        /// writes to `$TMPDIR/menubar-$MENUBAR_DUMP` (default `after`). Each row is one
        /// slot with a run of values, black ink on a light bar then white ink on a dark
        /// bar; `-2x` is the image as drawn, `-1x` box-downsampled the way a 1× display
        /// gets it, and `-x3` files are those enlarged three times, nearest neighbour.
        #[test]
        #[ignore = "writes PNGs for inspection"]
        fn dump() {
            let dir = std::env::temp_dir().join(format!(
                "menubar-{}",
                std::env::var("MENUBAR_DUMP").unwrap_or_else(|_| "after".to_owned())
            ));
            std::fs::create_dir_all(&dir).unwrap();
            let pct = |p: &[u8]| Readings {
                claude: Some(p.to_vec()),
                codex: Some(p.to_vec()),
                ..Readings::default()
            };
            let limit_values = vec![
                pct(&[0, 0]),
                pct(&[7, 3]),
                pct(&[13, 41]),
                pct(&[100, 88]),
                Readings::default(),
            ];
            let other_values = vec![
                Readings {
                    running: 3,
                    waiting: 1,
                    ports: 12,
                    dev_ports: 3,
                    tokens_today: Some(235_400_000),
                    ..Readings::default()
                },
                Readings {
                    running: 12,
                    ports: 7,
                    dev_ports: 0,
                    tokens_today: Some(1_240_000),
                    ..Readings::default()
                },
                Readings::default(),
            ];
            let styles = [
                SlotStyle::Text,
                SlotStyle::Stacked,
                SlotStyle::Bars,
                SlotStyle::Ring,
            ];
            let modules = [
                MenuModule::ClaudeLimit,
                MenuModule::CodexLimit,
                MenuModule::Agents,
                MenuModule::Tokens,
                MenuModule::Ports,
                MenuModule::DevPorts,
            ];
            // Rows of rendered frames (alpha only, width).
            let mut rows: Vec<(String, Vec<(Vec<f32>, u32)>)> = Vec::new();
            for style in styles {
                for module in modules {
                    let is_limit =
                        matches!(module, MenuModule::ClaudeLimit | MenuModule::CodexLimit);
                    if !is_limit && matches!(style, SlotStyle::Bars | SlotStyle::Ring) {
                        continue;
                    }
                    let values = if is_limit {
                        &limit_values
                    } else {
                        &other_values
                    };
                    let cells = values
                        .iter()
                        .map(|r| {
                            let slots =
                                vec![slot(MenuModule::Mark, SlotStyle::Text), slot(module, style)];
                            let (rgba, w) = render(&frame(slots, r.clone()));
                            (
                                rgba.chunks_exact(4)
                                    .map(|p| f32::from(p[3]) / 255.0)
                                    .collect(),
                                w,
                            )
                        })
                        .collect();
                    rows.push((format!("{module:?}-{style:?}"), cells));
                }
                // The whole item with several slots in this style.
                let slots = vec![
                    slot(MenuModule::Mark, SlotStyle::Text),
                    slot(MenuModule::Agents, style),
                    slot(MenuModule::ClaudeLimit, style),
                    slot(MenuModule::CodexLimit, style),
                    slot(MenuModule::Tokens, style),
                ];
                let r = Readings {
                    running: 3,
                    waiting: 1,
                    claude: Some(vec![13, 41]),
                    codex: Some(vec![7, 3]),
                    tokens_today: Some(235_400_000),
                    ..Readings::default()
                };
                let (rgba, w) = render(&frame(slots, r));
                rows.push((
                    format!("Item-{style:?}"),
                    vec![(
                        rgba.chunks_exact(4)
                            .map(|p| f32::from(p[3]) / 255.0)
                            .collect(),
                        w,
                    )],
                ));
            }
            for scale in [2u32, 1] {
                let all = sheet(&rows, scale);
                write_png(&dir.join(format!("sheet-{scale}x.png")), &all);
                write_png(
                    &dir.join(format!("sheet-{scale}x-x3.png")),
                    &enlarge(&all, 3),
                );
                for style in styles {
                    let picked: Vec<_> = rows
                        .iter()
                        .filter(|(name, _)| name.ends_with(&format!("-{style:?}")))
                        .cloned()
                        .collect();
                    let s = sheet(&picked, scale);
                    write_png(
                        &dir.join(format!("{style:?}-{scale}x-x3.png").to_lowercase()),
                        &enlarge(&s, 3),
                    );
                }
            }
            eprintln!("wrote {}", dir.display());
        }

        /// RGB image.
        struct Rgb {
            w: u32,
            h: u32,
            px: Vec<[u8; 3]>,
        }

        const LIGHT_BAR: [u8; 3] = [0xF2, 0xF2, 0xF2];
        const DARK_BAR: [u8; 3] = [0x1E, 0x1E, 0x1E];
        const PAD: u32 = 8;

        /// Rows of cells; each cell drawn on a light bar (left half) and a dark bar (right
        /// half), at 2× as drawn or box-downsampled to 1×.
        fn sheet(rows: &[(String, Vec<(Vec<f32>, u32)>)], scale: u32) -> Rgb {
            let half = rows
                .iter()
                .map(|(_, cells)| {
                    cells
                        .iter()
                        .map(|(_, w)| w / (3 - scale) + PAD)
                        .sum::<u32>()
                })
                .max()
                .unwrap()
                + PAD;
            let row_h = HEIGHT / (3 - scale) + PAD;
            let (w, h) = (half * 2, row_h * rows.len() as u32 + PAD);
            let mut img = Rgb {
                w,
                h,
                px: vec![[128, 128, 128]; (w * h) as usize],
            };
            for (ri, (_, cells)) in rows.iter().enumerate() {
                let y0 = PAD / 2 + ri as u32 * row_h;
                for (side, (bar, ink)) in
                    [(LIGHT_BAR, 0.0f32), (DARK_BAR, 255.0)].iter().enumerate()
                {
                    let x_base = side as u32 * half;
                    // The bar strip.
                    for y in y0 - PAD / 2..y0 + row_h - PAD / 2 {
                        for x in x_base..x_base + half {
                            img.px[(y * w + x) as usize] = *bar;
                        }
                    }
                    let mut x0 = x_base + PAD;
                    for (alpha, cw) in cells {
                        let (a, aw) = if scale == 2 {
                            (alpha.clone(), *cw)
                        } else {
                            box_down(alpha, *cw)
                        };
                        let ah = a.len() as u32 / aw;
                        for y in 0..ah {
                            for x in 0..aw {
                                let t = a[(y * aw + x) as usize];
                                let p = &mut img.px[((y0 + y) * w + x0 + x) as usize];
                                for c in 0..3 {
                                    let v = f32::from(bar[c]) * (1.0 - t) + ink * t;
                                    p[c] = v.round() as u8;
                                }
                            }
                        }
                        x0 += aw + PAD;
                    }
                }
            }
            img
        }

        /// 2×2 box filter, as a 1× display gets the 36 px image.
        fn box_down(a: &[f32], w: u32) -> (Vec<f32>, u32) {
            let h = a.len() as u32 / w;
            let (nw, nh) = (w.div_ceil(2), h / 2);
            let at = |x: u32, y: u32| if x < w { a[(y * w + x) as usize] } else { 0.0 };
            let mut out = Vec::new();
            for y in 0..nh {
                for x in 0..nw {
                    let (x2, y2) = (x * 2, y * 2);
                    out.push(
                        (at(x2, y2) + at(x2 + 1, y2) + at(x2, y2 + 1) + at(x2 + 1, y2 + 1)) / 4.0,
                    );
                }
            }
            (out, nw)
        }

        fn enlarge(img: &Rgb, k: u32) -> Rgb {
            let (w, h) = (img.w * k, img.h * k);
            let mut px = Vec::with_capacity((w * h) as usize);
            for y in 0..h {
                for x in 0..w {
                    px.push(img.px[((y / k) * img.w + x / k) as usize]);
                }
            }
            Rgb { w, h, px }
        }

        /// A minimal PNG writer (stored deflate), so the dump needs no image crate.
        fn write_png(path: &std::path::Path, img: &Rgb) {
            fn crc(data: &[u8]) -> u32 {
                let mut c = 0xFFFF_FFFFu32;
                for b in data {
                    c ^= u32::from(*b);
                    for _ in 0..8 {
                        c = if c & 1 == 1 {
                            0xEDB8_8320 ^ (c >> 1)
                        } else {
                            c >> 1
                        };
                    }
                }
                !c
            }
            fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
                out.extend_from_slice(&(data.len() as u32).to_be_bytes());
                let mut body = kind.to_vec();
                body.extend_from_slice(data);
                out.extend_from_slice(&body);
                out.extend_from_slice(&crc(&body).to_be_bytes());
            }
            let mut raw = Vec::new();
            for y in 0..img.h {
                raw.push(0);
                for x in 0..img.w {
                    raw.extend_from_slice(&img.px[(y * img.w + x) as usize]);
                }
            }
            let mut z = vec![0x78, 0x01];
            let blocks: Vec<_> = raw.chunks(65_535).collect();
            for (i, b) in blocks.iter().enumerate() {
                z.push(u8::from(i + 1 == blocks.len()));
                let len = b.len() as u16;
                z.extend_from_slice(&len.to_le_bytes());
                z.extend_from_slice(&(!len).to_le_bytes());
                z.extend_from_slice(b);
            }
            let (mut s1, mut s2) = (1u32, 0u32);
            for b in &raw {
                s1 = (s1 + u32::from(*b)) % 65_521;
                s2 = (s2 + s1) % 65_521;
            }
            z.extend_from_slice(&((s2 << 16) | s1).to_be_bytes());
            let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
            let mut ihdr = Vec::new();
            ihdr.extend_from_slice(&img.w.to_be_bytes());
            ihdr.extend_from_slice(&img.h.to_be_bytes());
            ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
            chunk(&mut out, b"IHDR", &ihdr);
            chunk(&mut out, b"IDAT", &z);
            chunk(&mut out, b"IEND", &[]);
            std::fs::write(path, out).unwrap();
        }
    }
}
