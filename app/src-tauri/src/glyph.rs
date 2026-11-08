//! Menu-bar glyphs drawn at runtime.
//!
//! The tray icon is rasterised here instead of shipped as a PNG so that the shape, an
//! attention dot, and a short pulse can follow the settings without a pile of image
//! assets, and so that the alpha channel is always right: macOS tints a *template*
//! image by its alpha alone, which is how an opaque PNG ends up as a white square in the
//! menu bar. A tiny supersampled coverage rasteriser (flattened polygons, circles, and a
//! stroke) is plenty for the mower mark and a dot.

use std::sync::OnceLock;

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
    /// The mower mark or a plain dot.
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
        TrayIcon::Mark => mark_sample(x, y),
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

/// The mower mark (app icon "Yardmaster" with a lawn around it), traced from the app
/// icon on a 36-unit canvas and drawn at [`MARK_SCALE`] about [`MARK_CENTRE`]: a body
/// with a visor and a `>` prompt, two wheels set off by a gap, and a mound of grass with
/// a tuft at each end, held apart from the wheels by a thin halo. Holes and halos knock
/// out what is under them, in order, so the mark reads at 18 pt as one silhouette.
///
/// The shape is the same in `app/src/components/icons.tsx` and the site's `Mark`.
const MARK_CENTRE: Pt = (18.2, 17.9);
const MARK_SCALE: f32 = 0.97;
/// Ground line of the picture, in canvas units.
const GROUND: f32 = 24.1;
/// Gap between the grass and whatever it covers.
const GRASS_HALO: f32 = 0.85;
/// Half the stroke of the `>` prompt.
const PROMPT_HALF: f32 = 0.85;
const PROMPT: [Pt; 3] = [(26.9, 14.2), (28.9, 15.55), (26.9, 16.9)];
/// Wheels: centre, radius of the gap around it, radius of the wheel.
const WHEELS: [(Pt, f32, f32); 2] = [((7.7, 18.8), 6.4, 4.9), ((19.9, 21.2), 4.6, 3.2)];

type Pt = (f32, f32);

/// One segment of an outline, from the previous point.
enum Seg {
    Line(Pt),
    Quad(Pt, Pt),
    Cubic(Pt, Pt, Pt),
}

/// The flattened outlines of the mark, in canvas units.
struct MarkShapes {
    body: Vec<Pt>,
    visor: Vec<Pt>,
    grass: Vec<Vec<Pt>>,
}

impl MarkShapes {
    fn new() -> Self {
        use Seg::{Cubic, Line};
        let body = flatten(
            (3.0, 14.6),
            &[
                Cubic((3.4, 11.4), (5.4, 9.8), (7.8, 9.8)),
                Line((19.9, 9.6)),
                Cubic((24.2, 9.6), (28.0, 10.8), (29.8, 12.3)),
                Cubic((31.4, 13.6), (32.9, 16.0), (32.9, 18.2)),
                Line((32.9, 20.9)),
                Cubic((32.9, 21.3), (32.6, 21.6), (32.2, 21.6)),
                Line((4.4, 21.6)),
                Cubic((3.6, 21.6), (3.0, 21.0), (3.0, 20.2)),
            ],
        );
        let visor = flatten(
            (21.6, 13.3),
            &[
                Line((30.9, 13.3)),
                Cubic((31.3, 13.3), (31.6, 13.6), (31.7, 14.0)),
                Line((32.2, 16.9)),
                Cubic((32.3, 17.4), (31.9, 17.8), (31.5, 17.8)),
                Line((22.6, 17.8)),
                Cubic((22.2, 17.8), (21.9, 17.5), (21.8, 17.1)),
                Line((21.1, 14.0)),
                Cubic((21.0, 13.6), (21.2, 13.3), (21.6, 13.3)),
            ],
        );
        let mut grass = vec![lawn(
            (1.0, 35.0),
            (GROUND + 0.5, GROUND + 1.3),
            (GROUND + 3.1, GROUND + 2.3),
            3.4,
            1.8,
        )];
        grass.extend(tuft(2.2, 4.8, 1.7, GROUND + 0.8));
        grass.extend(tuft(34.4, 5.6, 1.8, GROUND + 0.6));
        Self { body, visor, grass }
    }

    /// Whether a canvas point is ink. Each step paints or knocks out over the last.
    fn covers(&self, p: Pt) -> bool {
        let mut ink = inside(&self.body, p);
        if inside(&self.visor, p) {
            ink = false;
        }
        if PROMPT
            .windows(2)
            .any(|w| segment_distance(p, w[0], w[1]) <= PROMPT_HALF)
        {
            ink = true;
        }
        for (c, gap, radius) in WHEELS {
            let d = dist(p.0, p.1, c.0, c.1);
            if d <= gap {
                ink = d <= radius;
            }
        }
        if self.grass.iter().any(|g| inside(g, p)) {
            return true;
        }
        if self.grass.iter().any(|g| near(g, p, GRASS_HALO)) {
            return false;
        }
        ink
    }
}

/// The mark sampled once at every supersample position of the canvas, so pulse frames
/// and menu-bar redraws only read a table.
fn mark_samples() -> &'static [bool] {
    static SAMPLES: OnceLock<Vec<bool>> = OnceLock::new();
    SAMPLES.get_or_init(|| {
        let shapes = MarkShapes::new();
        let n = SIZE * SUPERSAMPLE;
        #[allow(clippy::cast_precision_loss)] // tiny integers
        let (step, half) = (1.0 / SUPERSAMPLE as f32, SIZE as f32 / 2.0);
        (0..n * n)
            .map(|i| {
                #[allow(clippy::cast_precision_loss)]
                let (x, y) = (((i % n) as f32 + 0.5) * step, ((i / n) as f32 + 0.5) * step);
                shapes.covers((
                    MARK_CENTRE.0 + (x - half) / MARK_SCALE,
                    MARK_CENTRE.1 + (y - half) / MARK_SCALE,
                ))
            })
            .collect()
    })
}

/// The mark at a supersample position (pixel coordinates, as `pixel_coverage` makes them).
fn mark_sample(x: f32, y: f32) -> bool {
    let n = SIZE * SUPERSAMPLE;
    #[allow(clippy::cast_precision_loss)]
    let ss = SUPERSAMPLE as f32;
    // Samples sit at (k + 0.5) / SUPERSAMPLE, so the floor is the sample's index.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (ix, iy) = ((x * ss) as u32, (y * ss) as u32);
    if ix >= n || iy >= n {
        return false;
    }
    mark_samples()[(iy * n + ix) as usize]
}

/// Points along an outline, curves cut into short lines.
fn flatten(start: Pt, segs: &[Seg]) -> Vec<Pt> {
    const STEPS: u8 = 12;
    let mut pts = vec![start];
    let mut at = start;
    for seg in segs {
        match *seg {
            Seg::Line(p) => {
                pts.push(p);
                at = p;
            }
            Seg::Quad(c, p) => {
                for k in 1..=STEPS {
                    let t = f32::from(k) / f32::from(STEPS);
                    let u = 1.0 - t;
                    pts.push((
                        u * u * at.0 + 2.0 * u * t * c.0 + t * t * p.0,
                        u * u * at.1 + 2.0 * u * t * c.1 + t * t * p.1,
                    ));
                }
                at = p;
            }
            Seg::Cubic(c1, c2, p) => {
                for k in 1..=STEPS {
                    let t = f32::from(k) / f32::from(STEPS);
                    let u = 1.0 - t;
                    // Bernstein weights of the four control points.
                    let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                    pts.push((
                        w[0] * at.0 + w[1] * c1.0 + w[2] * c2.0 + w[3] * p.0,
                        w[0] * at.1 + w[1] * c1.1 + w[2] * c2.1 + w[3] * p.1,
                    ));
                }
                at = p;
            }
        }
    }
    pts
}

/// A grass blade: a curved leaf from a base `w` wide at `(x, base)` up to a tip `h`
/// above it, leaning `lean` sideways.
fn blade(x: f32, h: f32, w: f32, lean: f32, base: f32) -> Vec<Pt> {
    let tip = (x + lean, base - h);
    flatten(
        (x - w / 2.0, base),
        &[
            Seg::Quad((x - w / 2.0 + lean * 0.25, base - h * 0.55), tip),
            Seg::Quad(
                (x + w / 2.0 + lean * 0.1, base - h * 0.45),
                (x + w / 2.0, base),
            ),
        ],
    )
}

/// Three blades leaning out from the middle.
fn tuft(x: f32, h: f32, w: f32, base: f32) -> [Vec<Pt>; 3] {
    [
        blade(x - w * 0.75, h * 0.72, w, -h * 0.3, base),
        blade(x + w * 0.75, h * 0.82, w, h * 0.28, base),
        blade(x, h, w * 1.05, h * 0.04, base),
    ]
}

/// A mound of lawn from `xs.0` to `xs.1` with a serrated top. `top` and `bottom` are the
/// edge heights (middle, ends) of a parabola; `tooth` is the tooth width, `rise` its height.
fn lawn(xs: (f32, f32), top: (f32, f32), bottom: (f32, f32), tooth: f32, rise: f32) -> Vec<Pt> {
    let (x0, x1) = xs;
    let edge = |(mid, end): (f32, f32), x: f32| {
        let u = (x - f32::midpoint(x0, x1)) / ((x1 - x0) / 2.0);
        mid + (end - mid) * u * u
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a handful of teeth
    let n = ((x1 - x0) / tooth).round().max(1.0) as u16;
    let step = (x1 - x0) / f32::from(n);
    let mut pts = vec![(x0, edge(bottom, x0)), (x0, edge(top, x0))];
    for i in 0..n {
        let a = x0 + f32::from(i) * step;
        let peak = a + step / 2.0;
        pts.push((peak, edge(top, peak) - rise));
        pts.push((a + step, edge(top, a + step)));
    }
    for i in (0..=n).rev() {
        let x = x0 + f32::from(i) * step;
        pts.push((x, edge(bottom, x)));
    }
    pts
}

/// Even-odd point-in-polygon test; the outline closes back to its first point.
fn inside(poly: &[Pt], p: Pt) -> bool {
    let mut odd = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            odd = !odd;
        }
        j = i;
    }
    odd
}

/// Whether the point is within `r` of the polygon's outline.
fn near(poly: &[Pt], p: Pt, r: f32) -> bool {
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        if segment_distance(p, poly[j], poly[i]) <= r {
            return true;
        }
        j = i;
    }
    false
}

fn segment_distance(p: Pt, a: Pt, b: Pt) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    dist(p.0, p.1, a.0 + t * dx, a.1 + t * dy)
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
    fn mark_has_a_body_wheels_a_visor_and_grass() {
        let px = render(spec(TrayIcon::Mark, false));
        assert_eq!(px.len(), (SIZE * SIZE * 4) as usize);
        assert_eq!(alpha_at(&px, 14, 11), 255, "top of the body");
        assert_eq!(alpha_at(&px, 8, 18), 255, "rear wheel");
        assert_eq!(alpha_at(&px, 7, 13), 0, "gap around the rear wheel");
        assert_eq!(alpha_at(&px, 23, 15), 0, "visor");
        assert_eq!(alpha_at(&px, 27, 15), 255, "prompt in the visor");
        assert_eq!(alpha_at(&px, 18, 25), 255, "lawn");
        assert_eq!(
            alpha_at(&px, 14, 22),
            0,
            "gap between the body and the lawn"
        );
        assert_eq!(alpha_at(&px, 18, 3), 0, "above the glyph");
        assert_eq!(alpha_at(&px, 1, 1), 0, "corner");
    }

    #[test]
    fn dot_is_solid_in_the_middle_only() {
        let px = render(spec(TrayIcon::Dot, false));
        assert_eq!(alpha_at(&px, 18, 18), 255);
        assert_eq!(alpha_at(&px, 18, 31), 0);
    }

    #[test]
    fn attention_badge_knocks_out_the_mark_beneath_it() {
        let plain = render(spec(TrayIcon::Mark, false));
        let badged = render(spec(TrayIcon::Mark, true));
        // (23, 25) is on the lawn and inside the badge's moat.
        assert_eq!(alpha_at(&plain, 23, 25), 255);
        assert_eq!(alpha_at(&badged, 23, 25), 0);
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
