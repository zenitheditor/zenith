//! Ordered-dither gradient fills for frame and video export.
//!
//! tiny-skia stores 8-bit channels with no dither, so a slow gradient over a
//! large area shows flat bands that video compression then amplifies. This
//! module evaluates the gradient exactly at each device pixel, adds an 8x8
//! Bayer threshold before rounding, and hands the result to tiny-skia as a
//! nearest-sampled pattern in device space. The threshold depends only on the
//! device pixel, so a still gradient is identical in every frame.
//!
//! The math matches [`super::gradient::gradient_shader`]: the same gradient
//! line or radius over the fill box, pad spread, and stop colors interpolated
//! unpremultiplied.

use tiny_skia::{
    FilterQuality, Paint, Pattern, Pixmap, PremultipliedColorU8, SpreadMode, Transform,
};
use zenith_geometry::math;
use zenith_scene::GradientPaint;

/// 8x8 Bayer matrix, values `0..64`.
const BAYER8: [[u8; 8]; 8] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];

/// Largest pattern the dither builds, in pixels. Bigger fills fall back to
/// the plain shader.
const MAX_PIXELS: u64 = 64 * 1024 * 1024;

/// A dithered gradient pattern in device space and the shader transform that
/// places it under a fill drawn with `ts`.
pub(super) struct DitheredGradient {
    pixmap: Pixmap,
    shader_ts: Transform,
}

impl DitheredGradient {
    /// Build the pattern for a gradient over the user-space box `(x, y, w, h)`
    /// drawn with `ts` onto a `target_w` x `target_h` target. `None` when the
    /// box is empty, off the target, too large, or `ts` cannot invert.
    pub(super) fn build(
        gradient: &GradientPaint,
        (x, y, w, h): (f64, f64, f64, f64),
        ts: Transform,
        (target_w, target_h): (u32, u32),
    ) -> Option<Self> {
        if gradient.stops.len() < 2 || !(w > 0.0 && h > 0.0) {
            return None;
        }
        let inverse = ts.invert()?;
        let (x0, y0, x1, y1) = device_bounds(ts, (x, y, w, h), (target_w, target_h))?;
        let (pw, ph) = (x1 - x0, y1 - y0);
        if u64::from(pw) * u64::from(ph) > MAX_PIXELS {
            return None;
        }
        let mut pixmap = Pixmap::new(pw, ph)?;
        let field = Field::new(gradient, (x, y, w, h));
        let stops = Stops::new(gradient);
        let width = pw as usize;
        for (index, px) in pixmap.pixels_mut().iter_mut().enumerate() {
            let (i, j) = ((index % width) as u32, (index / width) as u32);
            let (dx, dy) = (x0 + i, y0 + j);
            let mut p = tiny_skia::Point::from_xy(dx as f32 + 0.5, dy as f32 + 0.5);
            inverse.map_point(&mut p);
            let rgba = stops.at(field.t(f64::from(p.x), f64::from(p.y)));
            let threshold = bayer_threshold(dx, dy);
            let q = rgba.map(|c| quantize(c, threshold));
            let a = q[3];
            let premul = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
            *px = PremultipliedColorU8::from_rgba(premul(q[0]), premul(q[1]), premul(q[2]), a)
                .unwrap_or(PremultipliedColorU8::TRANSPARENT);
        }
        let shader_ts = inverse.pre_translate(x0 as f32, y0 as f32);
        Some(Self { pixmap, shader_ts })
    }

    /// A paint that fills with this pattern under the same `ts` the pattern
    /// was built for.
    pub(super) fn paint(&self) -> Paint<'_> {
        Paint {
            shader: Pattern::new(
                self.pixmap.as_ref(),
                SpreadMode::Pad,
                FilterQuality::Nearest,
                1.0,
                self.shader_ts,
            ),
            anti_alias: true,
            ..Paint::default()
        }
    }
}

/// The device-pixel bounds `(x0, y0, x1, y1)` of a user box under `ts`,
/// clipped to the target. `None` when nothing is on the target.
fn device_bounds(
    ts: Transform,
    (x, y, w, h): (f64, f64, f64, f64),
    (target_w, target_h): (u32, u32),
) -> Option<(u32, u32, u32, u32)> {
    let corners = [(x, y), (x + w, y), (x, y + h), (x + w, y + h)].map(|(cx, cy)| {
        let mut p = tiny_skia::Point::from_xy(cx as f32, cy as f32);
        ts.map_point(&mut p);
        (f64::from(p.x), f64::from(p.y))
    });
    let min_x = corners.iter().map(|c| c.0).fold(f64::INFINITY, f64::min);
    let max_x = corners
        .iter()
        .map(|c| c.0)
        .fold(f64::NEG_INFINITY, f64::max);
    let min_y = corners.iter().map(|c| c.1).fold(f64::INFINITY, f64::min);
    let max_y = corners
        .iter()
        .map(|c| c.1)
        .fold(f64::NEG_INFINITY, f64::max);
    if !(min_x.is_finite() && max_x.is_finite() && min_y.is_finite() && max_y.is_finite()) {
        return None;
    }
    let clamp = |v: f64, hi: u32| v.clamp(0.0, f64::from(hi)) as u32;
    let x0 = clamp(min_x.floor(), target_w);
    let y0 = clamp(min_y.floor(), target_h);
    let x1 = clamp(max_x.ceil(), target_w);
    let y1 = clamp(max_y.ceil(), target_h);
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1, y1))
}

/// Bayer threshold in `[0, 1)` for a device pixel.
fn bayer_threshold(x: u32, y: u32) -> f64 {
    let v = BAYER8
        .get((y % 8) as usize)
        .and_then(|row| row.get((x % 8) as usize))
        .copied()
        .unwrap_or(0);
    (f64::from(v) + 0.5) / 64.0
}

/// Round a `[0, 1]` channel to 8 bits with a dither threshold.
fn quantize(c: f64, threshold: f64) -> u8 {
    (c.clamp(0.0, 1.0) * 255.0 + threshold)
        .floor()
        .clamp(0.0, 255.0) as u8
}

/// The gradient parameter field over the fill box.
enum Field {
    Linear {
        sx: f64,
        sy: f64,
        dx: f64,
        dy: f64,
        len2: f64,
    },
    Radial {
        cx: f64,
        cy: f64,
        r: f64,
    },
}

impl Field {
    fn new(g: &GradientPaint, (x, y, w, h): (f64, f64, f64, f64)) -> Self {
        if g.radial {
            let cx = x + w * g.center_x.unwrap_or(0.5);
            let cy = y + h * g.center_y.unwrap_or(0.5);
            let r = g.radius_frac.unwrap_or(1.0) * math::hypot(w / 2.0, h / 2.0);
            Self::Radial { cx, cy, r }
        } else {
            let theta = g.angle_deg.to_radians();
            let (dir_x, dir_y) = (math::cos(theta), math::sin(theta));
            let half = ((w * dir_x).abs() + (h * dir_y).abs()) / 2.0;
            let (mx, my) = (x + w / 2.0, y + h / 2.0);
            let (sx, sy) = (mx - dir_x * half, my - dir_y * half);
            let (dx, dy) = (2.0 * dir_x * half, 2.0 * dir_y * half);
            Self::Linear {
                sx,
                sy,
                dx,
                dy,
                len2: dx * dx + dy * dy,
            }
        }
    }

    /// The pad-clamped gradient parameter at user point `(px, py)`.
    fn t(&self, px: f64, py: f64) -> f64 {
        let t = match *self {
            Self::Linear {
                sx,
                sy,
                dx,
                dy,
                len2,
            } => {
                if len2 > 0.0 {
                    ((px - sx) * dx + (py - sy) * dy) / len2
                } else {
                    0.0
                }
            }
            Self::Radial { cx, cy, r } => {
                if r > 0.0 {
                    math::hypot(px - cx, py - cy) / r
                } else {
                    1.0
                }
            }
        };
        t.clamp(0.0, 1.0)
    }
}

/// Gradient stops as unpremultiplied `[0, 1]` RGBA, offsets ascending.
struct Stops(Vec<(f64, [f64; 4])>);

impl Stops {
    fn new(g: &GradientPaint) -> Self {
        let mut stops: Vec<(f64, [f64; 4])> = g
            .stops
            .iter()
            .map(|s| {
                let c = s.color;
                (
                    s.offset.clamp(0.0, 1.0),
                    [c.r, c.g, c.b, c.a].map(|v| f64::from(v) / 255.0),
                )
            })
            .collect();
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        Self(stops)
    }

    fn at(&self, t: f64) -> [f64; 4] {
        let (Some(first), Some(last)) = (self.0.first(), self.0.last()) else {
            return [0.0; 4];
        };
        if t <= first.0 {
            return first.1;
        }
        for pair in self.0.windows(2) {
            let [(o0, c0), (o1, c1)] = pair else {
                continue;
            };
            if t <= *o1 {
                let span = o1 - o0;
                let u = if span > 0.0 { (t - o0) / span } else { 1.0 };
                return [0, 1, 2, 3].map(|k| c0[k] + (c1[k] - c0[k]) * u);
            }
        }
        last.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenith_scene::{Color, GradientStop};

    fn gradient(radial: bool) -> GradientPaint {
        GradientPaint {
            stops: vec![
                GradientStop {
                    offset: 0.0,
                    color: Color::srgb(10, 40, 90, 255),
                },
                GradientStop {
                    offset: 1.0,
                    color: Color::srgb(6, 29, 61, 255),
                },
            ],
            angle_deg: 0.0,
            radial,
            center_x: None,
            center_y: None,
            radius_frac: None,
        }
    }

    /// Mean blue value of each 8x8 block along the top block row.
    fn block_means(pm: &Pixmap) -> Vec<f64> {
        (0..pm.width() / 8)
            .map(|bx| {
                let sum: u32 = (0..8)
                    .flat_map(|y| (0..8).map(move |x| (bx * 8 + x, y)))
                    .map(|(x, y)| pm.pixel(x, y).map_or(0, |p| u32::from(p.blue())))
                    .sum();
                f64::from(sum) / 64.0
            })
            .collect()
    }

    #[test]
    fn dither_tracks_the_exact_gradient_between_levels() {
        let d = DitheredGradient::build(
            &gradient(false),
            (0.0, 0.0, 1280.0, 64.0),
            Transform::identity(),
            (1280, 64),
        )
        .expect("pattern");
        let means = block_means(&d.pixmap);
        // Undithered, 160 blocks take only the 30 integer levels 61..=90.
        let mut distinct: Vec<i64> = means.iter().map(|m| (m * 64.0).round() as i64).collect();
        distinct.dedup();
        assert!(
            distinct.len() > 100,
            "{} distinct block means",
            distinct.len()
        );
        // Each block mean stays within half a level of the exact gradient.
        for (bx, mean) in means.iter().enumerate() {
            let center = (bx as f64 * 8.0 + 4.0) / 1280.0;
            let exact = 90.0 + (61.0 - 90.0) * center;
            assert!((mean - exact).abs() < 0.5, "block {bx}: {mean} vs {exact}");
        }
    }

    #[test]
    fn pattern_is_deterministic_and_clipped_to_the_target() {
        let a = DitheredGradient::build(
            &gradient(true),
            (-50.0, -50.0, 400.0, 300.0),
            Transform::identity(),
            (200, 100),
        )
        .expect("pattern");
        let b = DitheredGradient::build(
            &gradient(true),
            (-50.0, -50.0, 400.0, 300.0),
            Transform::identity(),
            (200, 100),
        )
        .expect("pattern");
        assert_eq!((a.pixmap.width(), a.pixmap.height()), (200, 100));
        assert_eq!(a.pixmap.data(), b.pixmap.data());
        assert!(
            DitheredGradient::build(
                &gradient(false),
                (500.0, 500.0, 10.0, 10.0),
                Transform::identity(),
                (200, 100)
            )
            .is_none()
        );
    }
}
