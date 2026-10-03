//! Menu-bar glyphs drawn at runtime.
//!
//! The tray icon is rasterised here instead of shipped as a PNG so that the shape, an
//! attention dot, and a short pulse can follow the settings without a pile of image
//! assets, and so that the alpha channel is always right: macOS tints a *template*
//! image by its alpha alone, which is how an opaque PNG ends up as a white square in the
//! menu bar. A tiny supersampled coverage rasteriser is plenty for a ring, a stem, and
//! two dots.

use tauri::image::Image;
use yardmaster_core::TrayIcon;

/// Pixel size of the rendered icon: 18 pt at 2×. macOS scales it to 18 pt itself,
/// Windows and Linux panels resample to their own size.
pub const SIZE: u32 = 36;

/// Samples per axis per pixel for anti-aliasing.
const SUPERSAMPLE: u32 = 6;

/// Brand amber used where the icon is not a template (Windows, Linux).
const AMBER: [u8; 3] = [240, 160, 48];

/// What to draw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spec {
    /// Ring (power mark) or plain dot.
    pub icon: TrayIcon,
    /// Small badge dot at the bottom right.
    pub attention: bool,
    /// Alpha multiplier, `0.0..=1.0`; pulse frames use less than one.
    pub alpha: f32,
    /// Fill colour. Black for macOS template images, amber elsewhere.
    pub rgb: [u8; 3],
}

impl Spec {
    /// Full-alpha spec in the colour this platform needs.
    #[must_use]
    pub fn platform(icon: TrayIcon, attention: bool) -> Self {
        let rgb = if cfg!(target_os = "macos") {
            [0, 0, 0]
        } else {
            AMBER
        };
        Self {
            icon,
            attention,
            alpha: 1.0,
            rgb,
        }
    }

    /// Same drawing with a different alpha.
    #[must_use]
    pub fn with_alpha(self, alpha: f32) -> Self {
        Self { alpha, ..self }
    }
}

/// Render as a Tauri image.
#[must_use]
pub fn image(spec: Spec) -> Image<'static> {
    Image::new_owned(render(spec), SIZE, SIZE)
}

/// Straight-alpha RGBA pixels, `SIZE × SIZE`, row-major.
#[must_use]
pub fn render(spec: Spec) -> Vec<u8> {
    let mut out = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    let alpha = spec.alpha.clamp(0.0, 1.0);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let coverage = pixel_coverage(spec, x, y);
            // Coverage and alpha are both within 0..=1, so the product fits a byte.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let a = (coverage * alpha * 255.0).round() as u8;
            out.extend_from_slice(&[spec.rgb[0], spec.rgb[1], spec.rgb[2], a]);
        }
    }
    out
}

/// Fraction of the pixel covered by ink, by supersampling.
fn pixel_coverage(spec: Spec, px: u32, py: u32) -> f32 {
    #[allow(clippy::cast_precision_loss)] // tiny integers
    let step = 1.0 / SUPERSAMPLE as f32;
    let mut inside = 0u32;
    for sy in 0..SUPERSAMPLE {
        for sx in 0..SUPERSAMPLE {
            #[allow(clippy::cast_precision_loss)]
            let x = px as f32 + (sx as f32 + 0.5) * step;
            #[allow(clippy::cast_precision_loss)]
            let y = py as f32 + (sy as f32 + 0.5) * step;
            if covered(spec, x, y) {
                inside += 1;
            }
        }
    }
    #[allow(clippy::cast_precision_loss)]
    let total = (SUPERSAMPLE * SUPERSAMPLE) as f32;
    #[allow(clippy::cast_precision_loss)]
    let hit = inside as f32;
    hit / total
}

/// Whether the point is ink.
fn covered(spec: Spec, x: f32, y: f32) -> bool {
    #[allow(clippy::cast_precision_loss)]
    let c = SIZE as f32 / 2.0;
    let glyph = match spec.icon {
        TrayIcon::Ring => power_ring(x, y, c),
        TrayIcon::Dot => dist(x, y, c, c) <= 8.0,
    };
    if !spec.attention {
        return glyph;
    }
    // Badge at the bottom right with a transparent moat so it reads as separate.
    let (bx, by) = (c + 11.0, c + 11.0);
    let d = dist(x, y, bx, by);
    if d <= 4.5 {
        return true;
    }
    glyph && d > 7.5
}

/// The ⏻ mark: a ring with a gap at the top and a stem through the gap. Geometry is in
/// pixels of the 36 px canvas (radius 12.7 px = 6.35 pt, stroke 3.6 px = 1.8 pt).
fn power_ring(x: f32, y: f32, c: f32) -> bool {
    const RADIUS: f32 = 12.7;
    const HALF_STROKE: f32 = 1.8;
    const GAP_HALF_ANGLE: f32 = 0.62; // radians, ≈ 35°

    let dx = x - c;
    let dy = y - c;
    let r = (dx * dx + dy * dy).sqrt();
    // Angle from straight up, so the gap is centred on the stem.
    let angle = dx.atan2(-dy).abs();

    let on_arc = (r - RADIUS).abs() <= HALF_STROKE && angle >= GAP_HALF_ANGLE;
    // Round caps on both arc ends.
    let cap = |sign: f32| {
        let ex = c + sign * RADIUS * GAP_HALF_ANGLE.sin();
        let ey = c - RADIUS * GAP_HALF_ANGLE.cos();
        dist(x, y, ex, ey) <= HALF_STROKE
    };
    // Stem: capsule from just above the ring's top down to a little short of the centre.
    let stem_top = c - RADIUS - HALF_STROKE + HALF_STROKE; // cap centre aligned with ring top
    let stem_bottom = c - 2.5;
    let on_stem = dx.abs() <= HALF_STROKE && y >= stem_top && y <= stem_bottom
        || dist(x, y, c, stem_top) <= HALF_STROKE
        || dist(x, y, c, stem_bottom) <= HALF_STROKE;

    on_arc || cap(1.0) || cap(-1.0) || on_stem
}

fn dist(x: f32, y: f32, cx: f32, cy: f32) -> f32 {
    ((x - cx).powi(2) + (y - cy).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha_at(pixels: &[u8], x: u32, y: u32) -> u8 {
        pixels[((y * SIZE + x) * 4 + 3) as usize]
    }

    fn spec(icon: TrayIcon, attention: bool) -> Spec {
        Spec {
            icon,
            attention,
            alpha: 1.0,
            rgb: [0, 0, 0],
        }
    }

    #[test]
    fn ring_has_a_transparent_centre_and_an_opaque_stem_and_arc() {
        let px = render(spec(TrayIcon::Ring, false));
        assert_eq!(px.len(), (SIZE * SIZE * 4) as usize);
        assert_eq!(alpha_at(&px, 18, 20), 0, "centre is empty");
        assert_eq!(alpha_at(&px, 18, 9), 255, "stem");
        assert_eq!(alpha_at(&px, 18, 30), 255, "bottom of the arc");
        assert_eq!(alpha_at(&px, 18, 2), 0, "above the glyph");
        assert_eq!(alpha_at(&px, 1, 1), 0, "corner");
    }

    #[test]
    fn dot_is_solid_in_the_middle_only() {
        let px = render(spec(TrayIcon::Dot, false));
        assert_eq!(alpha_at(&px, 18, 18), 255);
        assert_eq!(alpha_at(&px, 18, 31), 0);
    }

    #[test]
    fn attention_badge_knocks_out_the_arc_beneath_it() {
        let plain = render(spec(TrayIcon::Ring, false));
        let badged = render(spec(TrayIcon::Ring, true));
        // (22, 31) is on the arc and inside the badge's moat.
        assert!(alpha_at(&plain, 22, 31) >= 128);
        assert_eq!(alpha_at(&badged, 22, 31), 0);
        assert_eq!(alpha_at(&badged, 29, 29), 255, "badge centre");
    }

    #[test]
    fn alpha_scales_every_pixel() {
        let full = render(spec(TrayIcon::Dot, false));
        let half = render(spec(TrayIcon::Dot, false).with_alpha(0.5));
        assert_eq!(alpha_at(&full, 18, 18), 255);
        assert_eq!(alpha_at(&half, 18, 18), 128);
        assert_eq!(alpha_at(&half, 0, 0), 0);
    }

    #[test]
    fn edges_are_anti_aliased() {
        let px = render(spec(TrayIcon::Dot, false));
        // Dot radius 8 around (18,18): the pixel at (24,12) straddles the edge.
        let a = alpha_at(&px, 24, 12);
        assert!(a > 0 && a < 255, "edge pixel alpha was {a}");
    }
}
