//! Perceptually uniform premultiplied Oklab color and gradient interpolation.
//!
//! Uses IEC 61966-2-1 sRGB transfer curves (`0.04045` / `0.0031308`),
//! Björn Ottosson's Oklab transform, constant-lightness/hue sRGB gamut
//! clipping, and `zenith_geometry::math` (`libm`) for bit-exact determinism
//! across platforms and WebAssembly.

use zenith_geometry::math;

use crate::color::{Color, GradientPaint, GradientStop};

/// A color in Björn Ottosson's perceptual Oklab space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklab {
    pub l: f64,
    pub a: f64,
    pub b: f64,
}

/// Convert a normalized sRGB channel (`0.0..=1.0`) to linear-light sRGB (IEC 61966-2-1).
#[inline]
fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        math::powf((c + 0.055) / 1.055, 2.4)
    }
}

/// Convert a linear-light sRGB channel (`0.0..=1.0`) to encoded sRGB (IEC 61966-2-1).
#[inline]
fn linear_to_srgb(c: f64) -> f64 {
    if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * math::powf(c, 1.0 / 2.4) - 0.055
    }
}

/// Convert an 8-bit sRGB triple to [`Oklab`].
#[must_use]
pub fn srgb_to_oklab(r: u8, g: u8, b: u8) -> Oklab {
    let lr = srgb_to_linear(f64::from(r) / 255.0);
    let lg = srgb_to_linear(f64::from(g) / 255.0);
    let lb = srgb_to_linear(f64::from(b) / 255.0);

    let l = 0.412_221_470_8 * lr + 0.536_332_536_3 * lg + 0.051_445_992_9 * lb;
    let m = 0.211_903_498_2 * lr + 0.680_699_545_1 * lg + 0.107_396_956_6 * lb;
    let s = 0.088_302_461_9 * lr + 0.281_718_837_6 * lg + 0.629_978_700_5 * lb;

    let l_ = math::cbrt(l);
    let m_ = math::cbrt(m);
    let s_ = math::cbrt(s);

    Oklab {
        l: 0.210_454_255_3 * l_ + 0.793_617_785_0 * m_ - 0.004_072_046_8 * s_,
        a: 1.977_998_495_1 * l_ - 2.428_592_205_0 * m_ + 0.450_593_709_9 * s_,
        b: 0.025_904_037_1 * l_ + 0.782_771_766_2 * m_ - 0.808_675_766_0 * s_,
    }
}

#[inline]
fn oklab_to_linear_srgb(lab: Oklab) -> (f64, f64, f64) {
    let l_ = lab.l + 0.396_337_777_4 * lab.a + 0.215_803_757_3 * lab.b;
    let m_ = lab.l - 0.105_561_345_8 * lab.a - 0.063_854_172_8 * lab.b;
    let s_ = lab.l - 0.089_484_177_5 * lab.a - 1.291_485_548_0 * lab.b;

    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;

    let r = 4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s;
    let g = -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s;
    let b = -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s;
    (r, g, b)
}

#[inline]
fn in_linear_srgb_gamut(r: f64, g: f64, b: f64) -> bool {
    (0.0..=1.0).contains(&r) && (0.0..=1.0).contains(&g) && (0.0..=1.0).contains(&b)
}

/// Convert [`Oklab`] to 8-bit sRGB with constant-lightness/hue gamut clipping.
#[must_use]
pub fn oklab_to_srgb(lab: Oklab) -> (u8, u8, u8) {
    if !lab.l.is_finite() || !lab.a.is_finite() || !lab.b.is_finite() || lab.l <= 0.0 {
        return (0, 0, 0);
    }
    if lab.l >= 1.0 {
        return (255, 255, 255);
    }

    let (mut r, mut g, mut b) = oklab_to_linear_srgb(lab);
    if !in_linear_srgb_gamut(r, g, b) {
        // Bisect chroma scale at fixed L and hue to land on the sRGB gamut boundary.
        let mut lo = 0.0;
        let mut hi = 1.0;
        for _ in 0..24 {
            let mid = 0.5 * (lo + hi);
            let cand = Oklab {
                l: lab.l,
                a: lab.a * mid,
                b: lab.b * mid,
            };
            let (cr, cg, cb) = oklab_to_linear_srgb(cand);
            if in_linear_srgb_gamut(cr, cg, cb) {
                lo = mid;
                r = cr;
                g = cg;
                b = cb;
            } else {
                hi = mid;
            }
        }
        if lo == 0.0 {
            let (cr, cg, cb) = oklab_to_linear_srgb(Oklab {
                l: lab.l,
                a: 0.0,
                b: 0.0,
            });
            r = cr;
            g = cg;
            b = cb;
        }
    }

    let to_u8 = |lin: f64| -> u8 {
        let enc = linear_to_srgb(lin.clamp(0.0, 1.0));
        (enc * 255.0).round().clamp(0.0, 255.0) as u8
    };
    (to_u8(r), to_u8(g), to_u8(b))
}

/// Interpolate two [`Color`] values in premultiplied Oklab space.
///
/// Transparent endpoints preserve the opaque endpoint's chroma so fading from
/// `#00000000` never produces dark-gray fringes. Out-of-gamut midpoints and
/// spring overshoots (`t < 0` or `t > 1`) are gamut-clipped at constant
/// lightness and hue.
#[must_use]
pub fn lerp_color_oklab(a: Color, b: Color, t: f64) -> Color {
    let t = if t.is_finite() { t } else { 0.0 };
    if a.a == 0 && b.a == 0 {
        return Color::srgb(0, 0, 0, 0);
    }

    let alpha_a = f64::from(a.a) / 255.0;
    let alpha_b = f64::from(b.a) / 255.0;
    let alpha_raw = alpha_a + (alpha_b - alpha_a) * t;
    let alpha_out = alpha_raw.clamp(0.0, 1.0);
    let out_a = (alpha_out * 255.0).round().clamp(0.0, 255.0) as u8;

    let lab_out = if a.a == 0 {
        srgb_to_oklab(b.r, b.g, b.b)
    } else if b.a == 0 {
        srgb_to_oklab(a.r, a.g, a.b)
    } else if alpha_raw <= 1e-6 {
        let la = srgb_to_oklab(a.r, a.g, a.b);
        let lb = srgb_to_oklab(b.r, b.g, b.b);
        Oklab {
            l: la.l + (lb.l - la.l) * t,
            a: la.a + (lb.a - la.a) * t,
            b: la.b + (lb.b - la.b) * t,
        }
    } else {
        let la = srgb_to_oklab(a.r, a.g, a.b);
        let lb = srgb_to_oklab(b.r, b.g, b.b);
        let pl = la.l * alpha_a + (lb.l * alpha_b - la.l * alpha_a) * t;
        let pa = la.a * alpha_a + (lb.a * alpha_b - la.a * alpha_a) * t;
        let pb = la.b * alpha_a + (lb.b * alpha_b - la.b * alpha_a) * t;
        Oklab {
            l: pl / alpha_raw,
            a: pa / alpha_raw,
            b: pb / alpha_raw,
        }
    };

    let (r, g, b_ch) = oklab_to_srgb(lab_out);
    let cmyk = match (a.cmyk, b.cmyk) {
        (Some(ca), Some(cb)) => {
            let tf = t as f32;
            Some([
                (ca[0] + (cb[0] - ca[0]) * tf).clamp(0.0, 100.0),
                (ca[1] + (cb[1] - ca[1]) * tf).clamp(0.0, 100.0),
                (ca[2] + (cb[2] - ca[2]) * tf).clamp(0.0, 100.0),
                (ca[3] + (cb[3] - ca[3]) * tf).clamp(0.0, 100.0),
            ])
        }
        _ => None,
    };

    Color {
        r,
        g,
        b: b_ch,
        a: out_a,
        cmyk,
    }
}

/// Promote a solid [`Color`] into a uniform 2-stop [`GradientPaint`] for
/// solid-to-gradient morphing.
#[must_use]
pub fn solid_as_gradient(color: Color, angle_deg: f64) -> GradientPaint {
    GradientPaint {
        angle_deg,
        stops: vec![
            GradientStop { offset: 0.0, color },
            GradientStop { offset: 1.0, color },
        ],
        radial: false,
        center_x: None,
        center_y: None,
        radius_frac: None,
    }
}

/// Sample a sorted gradient stop list at `offset` in `[0.0, 1.0]` using
/// premultiplied Oklab. When `prefer_left` is `true`, duplicate hard-stop
/// offsets return the left-hand limit; otherwise they return the right-hand limit.
fn sample_gradient_stops(stops: &[GradientStop], offset: f64, prefer_left: bool) -> Color {
    let Some(first) = stops.first() else {
        return Color::srgb(0, 0, 0, 0);
    };
    if offset < first.offset {
        return first.color;
    }
    if prefer_left {
        for pair in stops.windows(2) {
            let [s0, s1] = pair else {
                continue;
            };
            if (offset - s0.offset).abs() <= 1e-12 {
                return s0.color;
            }
            if offset < s1.offset {
                let span = s1.offset - s0.offset;
                if span <= 1e-12 {
                    return s0.color;
                }
                return lerp_color_oklab(s0.color, s1.color, (offset - s0.offset) / span);
            }
        }
    } else {
        for pair in stops.windows(2) {
            let [s0, s1] = pair else {
                continue;
            };
            if offset <= s1.offset {
                let span = s1.offset - s0.offset;
                if span <= 1e-12 {
                    return s1.color;
                }
                return lerp_color_oklab(s0.color, s1.color, (offset - s0.offset) / span);
            }
        }
    }
    stops.last().map_or(first.color, |last| last.color)
}

/// Interpolate two [`GradientPaint`] values by normalizing stop offsets to their
/// sorted union (preserving hard stops), interpolating each stop in premultiplied
/// Oklab, and wrapping `angle_deg` along the shortest angular arc.
#[must_use]
pub fn lerp_gradient_oklab(a: &GradientPaint, b: &GradientPaint, t: f64) -> GradientPaint {
    let t = if t.is_finite() { t } else { 0.0 };

    let a_ang = if a.angle_deg.is_finite() {
        a.angle_deg
    } else {
        0.0
    };
    let b_ang = if b.angle_deg.is_finite() {
        b.angle_deg
    } else {
        0.0
    };
    // Shortest-arc angle interpolation in [-180, 180].
    let delta = (b_ang - a_ang + 180.0).rem_euclid(360.0) - 180.0;
    let angle_deg = (a_ang + delta * t).rem_euclid(360.0);

    let mut a_sorted: Vec<GradientStop> = a.stops.clone();
    a_sorted.sort_by(|x, y| x.offset.total_cmp(&y.offset));
    let mut b_sorted: Vec<GradientStop> = b.stops.clone();
    b_sorted.sort_by(|x, y| x.offset.total_cmp(&y.offset));

    let mut raw_offsets: Vec<(f64, bool)> = Vec::with_capacity(a_sorted.len() + b_sorted.len());
    for list in [&a_sorted, &b_sorted] {
        for (idx, stop) in list.iter().enumerate() {
            let off = stop.offset.clamp(0.0, 1.0);
            let is_hard_right = idx > 0
                && list
                    .get(idx - 1)
                    .is_some_and(|prev| (prev.offset.clamp(0.0, 1.0) - off).abs() <= 1e-6);
            raw_offsets.push((off, !is_hard_right));
        }
    }
    raw_offsets.sort_by(|x, y| x.0.total_cmp(&y.0).then_with(|| y.1.cmp(&x.1)));

    let mut sampled_offsets: Vec<(f64, bool)> = Vec::with_capacity(raw_offsets.len());
    for item in raw_offsets {
        if sampled_offsets
            .last()
            .is_none_or(|prev| (item.0 - prev.0).abs() > 1e-6 || item.1 != prev.1)
        {
            sampled_offsets.push(item);
        }
    }

    let stops = sampled_offsets
        .into_iter()
        .map(|(offset, prefer_left)| {
            let ca = sample_gradient_stops(&a_sorted, offset, prefer_left);
            let cb = sample_gradient_stops(&b_sorted, offset, prefer_left);
            GradientStop {
                offset,
                color: lerp_color_oklab(ca, cb, t),
            }
        })
        .collect();

    let radial = if t < 0.5 { a.radial } else { b.radial };
    let lerp_opt = |oa: Option<f64>, ob: Option<f64>, default: f64| -> Option<f64> {
        if oa.is_none() && ob.is_none() {
            return None;
        }
        let va = oa.unwrap_or(default);
        let vb = ob.unwrap_or(default);
        Some(va + (vb - va) * t)
    };

    GradientPaint {
        angle_deg,
        stops,
        radial,
        center_x: lerp_opt(a.center_x, b.center_x, 0.5),
        center_y: lerp_opt(a.center_y, b.center_y, 0.5),
        radius_frac: lerp_opt(a.radius_frac, b.radius_frac, 1.0).map(|r| r.max(0.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklab_roundtrip_srgb_primaries() {
        let samples = [
            (0, 0, 0),
            (255, 255, 255),
            (255, 0, 0),
            (0, 255, 0),
            (0, 0, 255),
            (18, 128, 224),
            (245, 198, 42),
        ];
        for (r, g, b) in samples {
            let lab = srgb_to_oklab(r, g, b);
            let (rr, gg, bb) = oklab_to_srgb(lab);
            assert!(
                r.abs_diff(rr) <= 1 && g.abs_diff(gg) <= 1 && b.abs_diff(bb) <= 1,
                "roundtrip drift for ({r},{g},{b}) -> ({rr},{gg},{bb})"
            );
        }
    }

    #[test]
    fn transparent_endpoint_preserves_chroma_without_dark_fringe() {
        let transparent_black = Color::srgb(0, 0, 0, 0);
        let red = Color::srgb(255, 0, 0, 255);
        let mid = lerp_color_oklab(transparent_black, red, 0.5);
        assert_eq!(mid.r, 255);
        assert_eq!(mid.g, 0);
        assert_eq!(mid.b, 0);
        assert!(mid.a.abs_diff(128) <= 1);
    }

    #[test]
    fn out_of_gamut_midpoint_and_spring_overshoot_stay_valid() {
        let blue = Color::srgb(0, 0, 255, 255);
        let yellow = Color::srgb(255, 255, 0, 255);
        for &t in &[-0.25, 0.5, 1.25] {
            let c = lerp_color_oklab(blue, yellow, t);
            assert_eq!(c.a, 255);
            // Constant-L/H gamut clipping produces finite valid RGB without panic.
            let _ = srgb_to_oklab(c.r, c.g, c.b);
        }
    }

    #[test]
    fn cmyk_preserved_only_when_both_endpoints_have_cmyk() {
        let a = Color::cmyk(10.0, 20.0, 30.0, 40.0, 100, 100, 100);
        let b = Color::cmyk(30.0, 40.0, 50.0, 60.0, 50, 50, 50);
        let both = lerp_color_oklab(a, b, 0.5);
        assert_eq!(both.cmyk, Some([20.0, 30.0, 40.0, 50.0]));

        let mixed = lerp_color_oklab(a, Color::srgb(50, 50, 50, 255), 0.5);
        assert_eq!(mixed.cmyk, None);
    }

    #[test]
    fn gradient_interpolation_unions_stops_and_wraps_shortest_angle() {
        let g1 = GradientPaint {
            angle_deg: 350.0,
            stops: vec![
                GradientStop {
                    offset: 0.0,
                    color: Color::srgb(255, 0, 0, 255),
                },
                GradientStop {
                    offset: 1.0,
                    color: Color::srgb(0, 0, 255, 255),
                },
            ],
            radial: false,
            center_x: None,
            center_y: None,
            radius_frac: None,
        };
        let g2 = GradientPaint {
            angle_deg: 10.0,
            stops: vec![
                GradientStop {
                    offset: 0.0,
                    color: Color::srgb(0, 255, 0, 255),
                },
                GradientStop {
                    offset: 0.5,
                    color: Color::srgb(255, 255, 0, 255),
                },
                GradientStop {
                    offset: 1.0,
                    color: Color::srgb(0, 0, 255, 255),
                },
            ],
            radial: false,
            center_x: None,
            center_y: None,
            radius_frac: None,
        };

        let mid = lerp_gradient_oklab(&g1, &g2, 0.5);
        assert!(mid.angle_deg.abs() < 1e-9 || (mid.angle_deg - 360.0).abs() < 1e-9);
        assert_eq!(mid.stops.len(), 3);
        assert_eq!(mid.stops[0].offset, 0.0);
        assert_eq!(mid.stops[1].offset, 0.5);
        assert_eq!(mid.stops[2].offset, 1.0);
    }
}
