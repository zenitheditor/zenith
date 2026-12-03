//! Adaptive arc-length integration, exact de Casteljau path trimming (`Draw`),
//! and arc-length motion path sampling (`Follow` with auto-orient).
//!
//! All transcendental calls route through [`crate::math`] (`libm`) for
//! bit-identical determinism across platforms and WebAssembly.

use crate::{
    CompoundPathGeometry, CubicBezier, GeometryError, PathAnchor, PathGeometry, PathSegment,
    Point2, math,
};

/// 5-point Gauss-Legendre nodes on `[-1, 1]` and their weights.
const GL5_NODES: [f64; 5] = [
    -0.906_179_845_938_664,
    -0.538_469_310_105_683_1,
    0.0,
    0.538_469_310_105_683_1,
    0.906_179_845_938_664,
];

const GL5_WEIGHTS: [f64; 5] = [
    0.236_926_885_056_189_1,
    0.478_628_670_499_366_5,
    0.568_888_888_888_888_9,
    0.478_628_670_499_366_5,
    0.236_926_885_056_189_1,
];

const MAX_SUBDIV_DEPTH: u8 = 14;
const ZERO_LEN_EPS: f64 = 1.0e-12;

/// Sampled point and unit tangent along a motion path (`Follow` cue).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionPathSample {
    pub point: Point2,
    pub tangent: Point2,
    pub angle_deg: f64,
}

/// Exact arc length of a [`CubicBezier`] using adaptive de Casteljau
/// subdivision and 5-point Gauss-Legendre quadrature with scale-relative tolerance.
#[must_use]
pub fn cubic_arc_length(curve: CubicBezier) -> f64 {
    let whole = gl5_arc_length(curve);
    let tol = (whole * 1.0e-9).max(1.0e-12);
    adaptive_cubic_arc_length(curve, whole, tol, MAX_SUBDIV_DEPTH)
}

/// Exact arc length of a single [`PathSegment`].
#[must_use]
pub fn segment_arc_length(segment: PathSegment) -> f64 {
    match segment {
        PathSegment::Line { start, end } => math::hypot(end.x - start.x, end.y - start.y),
        PathSegment::Cubic { curve } => cubic_arc_length(curve),
    }
}

/// Total arc length of a [`PathGeometry`].
pub fn path_arc_length(path: &PathGeometry) -> Result<f64, GeometryError> {
    let mut total = 0.0;
    for seg in path.segments()? {
        total += segment_arc_length(seg);
    }
    Ok(total)
}

/// Total arc length across all contours of a [`CompoundPathGeometry`].
pub fn compound_path_arc_length(path: &CompoundPathGeometry) -> Result<f64, GeometryError> {
    let mut total = 0.0;
    for contour in path.contours() {
        total += path_arc_length(contour)?;
    }
    Ok(total)
}

/// Split a [`CubicBezier`] at parameter `t` in `[0, 1]` using de Casteljau.
#[must_use]
pub(crate) fn split_cubic_unchecked(curve: CubicBezier, t: f64) -> (CubicBezier, CubicBezier) {
    let ab = curve.p0.lerp(curve.p1, t);
    let bc = curve.p1.lerp(curve.p2, t);
    let cd = curve.p2.lerp(curve.p3, t);
    let abbc = ab.lerp(bc, t);
    let bccd = bc.lerp(cd, t);
    let mid = abbc.lerp(bccd, t);
    (
        CubicBezier::new_unchecked(curve.p0, ab, abbc, mid),
        CubicBezier::new_unchecked(mid, bccd, cd, curve.p3),
    )
}

/// Extract the sub-cubic of `curve` on `[t0, t1]` (`0 <= t0 <= t1 <= 1`).
#[must_use]
pub(crate) fn sub_cubic(curve: CubicBezier, t0: f64, t1: f64) -> CubicBezier {
    let t0 = t0.clamp(0.0, 1.0);
    let t1 = t1.clamp(t0, 1.0);
    if t0 <= ZERO_LEN_EPS && t1 >= 1.0 - ZERO_LEN_EPS {
        return curve;
    }
    let (_, after_t0) = split_cubic_unchecked(curve, t0);
    let denom = 1.0 - t0;
    if denom <= ZERO_LEN_EPS {
        return CubicBezier::new_unchecked(curve.p3, curve.p3, curve.p3, curve.p3);
    }
    let local_t1 = ((t1 - t0) / denom).clamp(0.0, 1.0);
    let (piece, _) = split_cubic_unchecked(after_t0, local_t1);
    piece
}

/// Invert arc length on a [`CubicBezier`]: find `t` in `[0, 1]` such that the
/// arc length on `[0, t]` equals `target_s`.
#[must_use]
pub(crate) fn cubic_t_at_arc_length(curve: CubicBezier, target_s: f64, total_s: f64) -> f64 {
    if total_s <= ZERO_LEN_EPS || target_s <= 0.0 {
        return 0.0;
    }
    if target_s >= total_s {
        return 1.0;
    }

    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    let mut t = (target_s / total_s).clamp(0.0, 1.0);

    for _ in 0..32 {
        let (left, _) = split_cubic_unchecked(curve, t);
        let len = cubic_arc_length(left);
        let err = len - target_s;
        if err.abs() <= (1.0e-7 * total_s).max(1.0e-12) {
            return t;
        }
        if err < 0.0 {
            lo = t;
        } else {
            hi = t;
        }
        let deriv = curve.derivative(t);
        let speed = math::hypot(deriv.x, deriv.y);
        let next = if speed > ZERO_LEN_EPS {
            let cand = t - err / speed;
            if cand > lo && cand < hi {
                cand
            } else {
                0.5 * (lo + hi)
            }
        } else {
            0.5 * (lo + hi)
        };
        if (next - t).abs() <= 1.0e-12 {
            return next;
        }
        t = next;
    }
    0.5 * (lo + hi)
}

/// Trim a [`PathGeometry`] to normalized arc-length interval `[start, end]`.
///
/// Zero-length segments are safely skipped without producing `NaN`.
pub fn trim_path(path: &PathGeometry, start: f64, end: f64) -> Result<PathGeometry, GeometryError> {
    if !start.is_finite() || !end.is_finite() {
        return Err(GeometryError::NonFinitePoint);
    }
    let start = start.clamp(0.0, 1.0);
    let end = end.clamp(0.0, 1.0);
    if end <= start + ZERO_LEN_EPS {
        return PathGeometry::new(Vec::new(), false);
    }
    if start <= ZERO_LEN_EPS && end >= 1.0 - ZERO_LEN_EPS {
        return Ok(path.clone());
    }

    let segments = path.segments()?;
    let lengths: Vec<f64> = segments.iter().copied().map(segment_arc_length).collect();
    let total: f64 = lengths.iter().sum();
    if total <= ZERO_LEN_EPS {
        return PathGeometry::new(Vec::new(), false);
    }

    let s_start = start * total;
    let s_end = end * total;
    let mut trimmed_segments: Vec<PathSegment> = Vec::new();
    let mut accum = 0.0;

    for (seg, seg_len) in segments.into_iter().zip(lengths) {
        let seg_end = accum + seg_len;
        if seg_len <= ZERO_LEN_EPS || seg_end <= s_start + ZERO_LEN_EPS {
            accum = seg_end;
            continue;
        }
        if accum >= s_end - ZERO_LEN_EPS {
            break;
        }

        let local_s0 = (s_start - accum).clamp(0.0, seg_len);
        let local_s1 = (s_end - accum).clamp(local_s0, seg_len);
        if local_s1 - local_s0 > ZERO_LEN_EPS {
            match seg {
                PathSegment::Line { start: p0, end: p1 } => {
                    let t0 = local_s0 / seg_len;
                    let t1 = local_s1 / seg_len;
                    trimmed_segments.push(PathSegment::Line {
                        start: p0.lerp(p1, t0),
                        end: p0.lerp(p1, t1),
                    });
                }
                PathSegment::Cubic { curve } => {
                    let t0 = cubic_t_at_arc_length(curve, local_s0, seg_len);
                    let t1 = cubic_t_at_arc_length(curve, local_s1, seg_len);
                    trimmed_segments.push(PathSegment::Cubic {
                        curve: sub_cubic(curve, t0, t1),
                    });
                }
            }
        }
        accum = seg_end;
    }

    segments_to_open_path(&trimmed_segments)
}

/// Sample position, unit tangent, and auto-orient angle (degrees) at
/// normalized arc-length `s` in `[0, 1]` along `path`.
pub fn sample_motion_path(
    path: &PathGeometry,
    s: f64,
) -> Result<Option<MotionPathSample>, GeometryError> {
    if !s.is_finite() {
        return Err(GeometryError::NonFinitePoint);
    }
    let segments = path.segments()?;
    if segments.is_empty() {
        return Ok(None);
    }
    let lengths: Vec<f64> = segments.iter().copied().map(segment_arc_length).collect();
    let total: f64 = lengths.iter().sum();
    if total <= ZERO_LEN_EPS {
        let Some(first) = path.anchors().first() else {
            return Ok(None);
        };
        return Ok(Some(MotionPathSample {
            point: first.point,
            tangent: Point2::new_unchecked(1.0, 0.0),
            angle_deg: 0.0,
        }));
    }

    let target = s.clamp(0.0, 1.0) * total;
    let mut accum = 0.0;
    let mut chosen: Option<(PathSegment, f64, f64)> = None;
    for (seg, seg_len) in segments.into_iter().zip(lengths) {
        if seg_len <= ZERO_LEN_EPS {
            continue;
        }
        if target <= accum + seg_len || chosen.is_none() {
            chosen = Some((seg, (target - accum).clamp(0.0, seg_len), seg_len));
            if target <= accum + seg_len {
                break;
            }
        }
        accum += seg_len;
    }

    let Some((seg, local_s, seg_len)) = chosen else {
        return Ok(None);
    };

    let (point, raw_tangent) = match seg {
        PathSegment::Line { start, end } => {
            let t = (local_s / seg_len).clamp(0.0, 1.0);
            (
                start.lerp(end, t),
                Point2::new_unchecked(end.x - start.x, end.y - start.y),
            )
        }
        PathSegment::Cubic { curve } => {
            let t = cubic_t_at_arc_length(curve, local_s, seg_len);
            let pt = curve.evaluate(t);
            let mut d = curve.derivative(t);
            if math::hypot(d.x, d.y) <= ZERO_LEN_EPS {
                // Exact L'Hopital higher-order derivatives at degenerate handles / cusps.
                let d2 = cubic_second_derivative(curve, t);
                let sign = if t >= 0.5 { -1.0 } else { 1.0 };
                if math::hypot(d2.x, d2.y) > ZERO_LEN_EPS {
                    d = Point2::new_unchecked(sign * d2.x, sign * d2.y);
                } else {
                    let d3 = cubic_third_derivative(curve);
                    d = d3;
                }
            }
            (pt, d)
        }
    };

    let norm = math::hypot(raw_tangent.x, raw_tangent.y);
    let tangent = if norm > ZERO_LEN_EPS {
        Point2::new_unchecked(raw_tangent.x / norm, raw_tangent.y / norm)
    } else {
        Point2::new_unchecked(1.0, 0.0)
    };
    let angle_deg = math::atan2(tangent.y, tangent.x).to_degrees();
    Ok(Some(MotionPathSample {
        point,
        tangent,
        angle_deg,
    }))
}

fn cubic_second_derivative(c: CubicBezier, t: f64) -> Point2 {
    let omt = 1.0 - t;
    let x =
        6.0 * omt * (c.p2.x - 2.0 * c.p1.x + c.p0.x) + 6.0 * t * (c.p3.x - 2.0 * c.p2.x + c.p1.x);
    let y =
        6.0 * omt * (c.p2.y - 2.0 * c.p1.y + c.p0.y) + 6.0 * t * (c.p3.y - 2.0 * c.p2.y + c.p1.y);
    Point2::new_unchecked(x, y)
}

fn cubic_third_derivative(c: CubicBezier) -> Point2 {
    Point2::new_unchecked(
        6.0 * (c.p3.x - 3.0 * c.p2.x + 3.0 * c.p1.x - c.p0.x),
        6.0 * (c.p3.y - 3.0 * c.p2.y + 3.0 * c.p1.y - c.p0.y),
    )
}

fn gl5_arc_length(curve: CubicBezier) -> f64 {
    let mut sum = 0.0;
    for (node, weight) in GL5_NODES.iter().zip(GL5_WEIGHTS.iter()) {
        let t = 0.5 * (node + 1.0);
        let d = curve.derivative(t);
        sum += weight * math::hypot(d.x, d.y);
    }
    0.5 * sum
}

fn adaptive_cubic_arc_length(curve: CubicBezier, whole: f64, tol: f64, depth: u8) -> f64 {
    if depth == 0 {
        return whole;
    }
    let (left, right) = split_cubic_unchecked(curve, 0.5);
    let l_left = gl5_arc_length(left);
    let l_right = gl5_arc_length(right);
    let split_sum = l_left + l_right;
    if (whole - split_sum).abs() <= tol {
        return split_sum;
    }
    adaptive_cubic_arc_length(left, l_left, tol * 0.5, depth - 1)
        + adaptive_cubic_arc_length(right, l_right, tol * 0.5, depth - 1)
}

fn segments_to_open_path(segments: &[PathSegment]) -> Result<PathGeometry, GeometryError> {
    if segments.is_empty() {
        return PathGeometry::new(Vec::new(), false);
    }
    let mut anchors: Vec<PathAnchor> = Vec::with_capacity(segments.len() + 1);
    for (idx, seg) in segments.iter().enumerate() {
        match *seg {
            PathSegment::Line { start, end } => {
                if idx == 0 {
                    anchors.push(PathAnchor::new(start, None, None)?);
                }
                anchors.push(PathAnchor::new(end, None, None)?);
            }
            PathSegment::Cubic { curve } => {
                if idx == 0 {
                    anchors.push(PathAnchor::new(curve.p0, None, Some(curve.p1))?);
                } else if let Some(prev) = anchors.last_mut() {
                    prev.out_handle = Some(curve.p1);
                }
                anchors.push(PathAnchor::new(curve.p3, Some(curve.p2), None)?);
            }
        }
    }
    PathGeometry::new(anchors, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quarter_circle_arc_length_and_trim_match_reference() {
        // Standard 4-point cubic approximation of a radius-100 quarter circle.
        let r = 100.0;
        let k = r * 0.552_284_749_830_793_6;
        let curve = CubicBezier::new(
            Point2::new_unchecked(r, 0.0),
            Point2::new_unchecked(r, k),
            Point2::new_unchecked(k, r),
            Point2::new_unchecked(0.0, r),
        )
        .expect("valid curve");

        let len = cubic_arc_length(curve);
        let exact_quarter = r * std::f64::consts::FRAC_PI_2;
        assert!(
            (len - exact_quarter).abs() < 0.03,
            "quarter circle cubic len={len}, exact={exact_quarter}"
        );

        // Compare adaptive GL5 against dense 20,000-step polyline integration.
        let n = 20_000;
        let mut dense = 0.0;
        let mut prev = curve.evaluate(0.0);
        for i in 1..=n {
            let cur = curve.evaluate(f64::from(i) / f64::from(n));
            dense += math::hypot(cur.x - prev.x, cur.y - prev.y);
            prev = cur;
        }
        assert!(
            (len - dense).abs() < 1.0e-6,
            "adaptive len={len}, dense={dense}"
        );

        let path = PathGeometry::new(
            vec![
                PathAnchor::new(curve.p0, None, Some(curve.p1)).expect("a0"),
                PathAnchor::new(curve.p3, Some(curve.p2), None).expect("a1"),
            ],
            false,
        )
        .expect("path");
        let trimmed = trim_path(&path, 0.25, 0.75).expect("trim");
        let trimmed_len = path_arc_length(&trimmed).expect("len");
        assert!(
            (trimmed_len - 0.5 * len).abs() < 1.0e-5,
            "trimmed={trimmed_len}, half={}",
            0.5 * len
        );
    }

    #[test]
    fn cusp_cubic_arc_length_matches_dense_reference() {
        let curve = CubicBezier::new(
            Point2::new_unchecked(0.0, 0.0),
            Point2::new_unchecked(100.0, 100.0),
            Point2::new_unchecked(0.0, 100.0),
            Point2::new_unchecked(100.0, 0.0),
        )
        .expect("cusp curve");
        let len = cubic_arc_length(curve);
        let n = 40_000;
        let mut dense = 0.0;
        let mut prev = curve.evaluate(0.0);
        for i in 1..=n {
            let cur = curve.evaluate(f64::from(i) / f64::from(n));
            dense += math::hypot(cur.x - prev.x, cur.y - prev.y);
            prev = cur;
        }
        assert!(
            (len - dense).abs() < 1.0e-6,
            "cusp adaptive len={len}, dense={dense}"
        );
    }

    #[test]
    fn zero_length_segments_never_produce_nan() {
        let p = Point2::new_unchecked(10.0, 20.0);
        let path = PathGeometry::new(
            vec![
                PathAnchor::new(p, None, None).expect("a0"),
                PathAnchor::new(p, None, None).expect("a1"),
                PathAnchor::new(Point2::new_unchecked(110.0, 20.0), None, None).expect("a2"),
            ],
            false,
        )
        .expect("path");

        let len = path_arc_length(&path).expect("len");
        assert!((len - 100.0).abs() < 1.0e-9);
        let trimmed = trim_path(&path, 0.0, 0.5).expect("trim");
        assert!((path_arc_length(&trimmed).expect("tlen") - 50.0).abs() < 1.0e-6);

        let sample = sample_motion_path(&path, 0.5)
            .expect("sample")
            .expect("some");
        assert!((sample.point.x - 60.0).abs() < 1.0e-6);
        assert!((sample.point.y - 20.0).abs() < 1.0e-6);
        assert!(sample.angle_deg.is_finite() && sample.angle_deg.abs() < 1.0e-6);
    }

    #[test]
    fn two_anchor_closed_cubic_loop_has_valid_topology_and_trims() {
        let loop_path = PathGeometry::new(
            vec![
                PathAnchor::new(
                    Point2::new_unchecked(0.0, 0.0),
                    Some(Point2::new_unchecked(0.0, -50.0)),
                    Some(Point2::new_unchecked(0.0, 50.0)),
                )
                .expect("a0"),
                PathAnchor::new(
                    Point2::new_unchecked(100.0, 0.0),
                    Some(Point2::new_unchecked(100.0, 50.0)),
                    Some(Point2::new_unchecked(100.0, -50.0)),
                )
                .expect("a1"),
            ],
            true,
        )
        .expect("loop");

        assert_eq!(loop_path.topology().closed_subpath_count, 1);
        assert_eq!(loop_path.topology().segment_count, 2);
        let total = path_arc_length(&loop_path).expect("len");
        assert!(total > 200.0);
        let half = trim_path(&loop_path, 0.0, 0.5).expect("half");
        assert!((path_arc_length(&half).expect("half len") - 0.5 * total).abs() < 1.0e-4);
    }
}
