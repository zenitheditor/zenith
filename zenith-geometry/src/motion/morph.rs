//! Topology-aware vector morphing (`GeometryMorph`):
//! - Partitions contours by [`FilledContourBoundaryRole`] (`Paint` vs `Hole`)
//!   and `closed` flag before matching.
//! - Matches open contours only with open contours (forward vs reversed, no
//!   cyclic rotation).
//! - Factors out optimal 2D Procrustes / Kabsch rigid rotation + scale +
//!   centroid before interpolating local cubic residuals, eliminating the
//!   classic 180-degree linear-interpolation area collapse.
//! - Outputs deterministic `f32` control-point buffers for zero-dependency
//!   HTML `rAF` playback.

use crate::motion::trim::{cubic_arc_length, cubic_t_at_arc_length, split_cubic_unchecked};
use crate::{
    CompoundFillRule, CompoundPathGeometry, CubicBezier, FilledContourBoundaryRole, GeometryError,
    PathAnchor, PathGeometry, PathSegment, Point2, classify_compound_path_fill_topology, math,
};

const EPS: f64 = 1.0e-12;

/// One matched pair of normalized cubic contours ready for interpolation.
#[derive(Debug, Clone, PartialEq)]
pub struct MorphContourPair {
    pub closed: bool,
    pub centroid_from: Point2,
    pub centroid_to: Point2,
    pub rotation_rad: f64,
    pub scale_ratio: f64,
    pub from_local: Vec<CubicBezier>,
    pub to_local_aligned: Vec<CubicBezier>,
}

/// Compiled morph plan between two [`CompoundPathGeometry`] shapes.
#[derive(Debug, Clone, PartialEq)]
pub struct MorphPlan {
    pub pairs: Vec<MorphContourPair>,
}

/// Compact `Float32Array`-ready buffer for one morphed contour (exported to HTML).
#[derive(Debug, Clone, PartialEq)]
pub struct MorphContourBuffer {
    pub closed: bool,
    pub centroid_from: [f32; 2],
    pub centroid_to: [f32; 2],
    pub rotation_rad: f32,
    pub scale_ratio: f32,
    /// Flat `[p0x, p0y, p1x, p1y, p2x, p2y, p3x, p3y, ...]` in `from_local`.
    pub from_local: Vec<f32>,
    /// Flat `[p0x, p0y, p1x, p1y, p2x, p2y, p3x, p3y, ...]` in `to_local_aligned`.
    pub to_local_aligned: Vec<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContourBucket {
    Paint,
    Hole,
    Open,
}

#[derive(Debug, Clone)]
struct ExtractedContour {
    bucket: ContourBucket,
    closed: bool,
    cubics: Vec<CubicBezier>,
    centroid: Point2,
    signed_area: f64,
    radius: f64,
}

/// Compile a topology-preserving, Procrustes-decomposed [`MorphPlan`] between
/// `from` and `to`.
pub fn plan_geometry_morph(
    from: &CompoundPathGeometry,
    to: &CompoundPathGeometry,
    rule: CompoundFillRule,
) -> Result<MorphPlan, GeometryError> {
    let from_contours = extract_contours(from, rule)?;
    let to_contours = extract_contours(to, rule)?;

    let mut pairs = Vec::new();
    for bucket in [
        ContourBucket::Paint,
        ContourBucket::Hole,
        ContourBucket::Open,
    ] {
        let a: Vec<&ExtractedContour> = from_contours
            .iter()
            .filter(|c| c.bucket == bucket)
            .collect();
        let b: Vec<&ExtractedContour> = to_contours.iter().filter(|c| c.bucket == bucket).collect();
        if a.is_empty() && b.is_empty() {
            continue;
        }
        match_bucket(&a, &b, &mut pairs);
    }

    Ok(MorphPlan { pairs })
}

/// Evaluate a [`MorphPlan`] at normalized progress `t` (unclamped for spring
/// overshoots, though `scale` is clamped to `>= 0.0`).
pub fn eval_morph_path(plan: &MorphPlan, t: f64) -> Result<CompoundPathGeometry, GeometryError> {
    let mut contours = Vec::with_capacity(plan.pairs.len());
    for pair in &plan.pairs {
        let cubics = eval_pair_cubics(pair, t);
        if cubics.is_empty() {
            continue;
        }
        contours.push(cubics_to_path(&cubics, pair.closed)?);
    }
    Ok(CompoundPathGeometry::new(contours))
}

/// Export a [`MorphPlan`] into compact `f32` buffers for zero-dependency HTML
/// `rAF` morphing.
#[must_use]
pub fn morph_plan_to_buffers(plan: &MorphPlan) -> Vec<MorphContourBuffer> {
    plan.pairs
        .iter()
        .map(|pair| MorphContourBuffer {
            closed: pair.closed,
            centroid_from: [pair.centroid_from.x as f32, pair.centroid_from.y as f32],
            centroid_to: [pair.centroid_to.x as f32, pair.centroid_to.y as f32],
            rotation_rad: pair.rotation_rad as f32,
            scale_ratio: pair.scale_ratio as f32,
            from_local: flatten_cubics_f32(&pair.from_local),
            to_local_aligned: flatten_cubics_f32(&pair.to_local_aligned),
        })
        .collect()
}

/// Solve exact minimum-cost rectangular assignment via the Hungarian
/// (Kuhn-Munkres) algorithm. Returns `assignment[row] = Some(col)` for each
/// matched row in `0..rows`.
#[must_use]
pub fn hungarian_min_cost(cost: &[Vec<f64>]) -> Vec<Option<usize>> {
    let rows = cost.len();
    let cols = cost.first().map_or(0, Vec::len);
    if rows == 0 || cols == 0 {
        return vec![None; rows];
    }

    let transposed = rows > cols;
    let (n, m) = if transposed {
        (cols, rows)
    } else {
        (rows, cols)
    };

    // 1-indexed Kuhn-Munkres for n <= m.
    let mut u = vec![0.0_f64; n + 1];
    let mut v = vec![0.0_f64; m + 1];
    let mut p = vec![0_usize; m + 1];
    let mut way = vec![0_usize; m + 1];

    for i in 1..=n {
        p[0] = i;
        let mut j0 = 0_usize;
        let mut minv = vec![f64::INFINITY; m + 1];
        let mut used = vec![false; m + 1];

        loop {
            used[j0] = true;
            let i0 = p[j0];
            let mut delta = f64::INFINITY;
            let mut j1 = 0_usize;

            for j in 1..=m {
                if used[j] {
                    continue;
                }
                let raw = if transposed {
                    cost.get(j - 1)
                        .and_then(|r| r.get(i0 - 1))
                        .copied()
                        .unwrap_or(0.0)
                } else {
                    cost.get(i0 - 1)
                        .and_then(|r| r.get(j - 1))
                        .copied()
                        .unwrap_or(0.0)
                };
                let cur = raw - u[i0] - v[j];
                if cur < minv[j] {
                    minv[j] = cur;
                    way[j] = j0;
                }
                if minv[j] < delta {
                    delta = minv[j];
                    j1 = j;
                }
            }

            for j in 0..=m {
                if used[j] {
                    u[p[j]] += delta;
                    v[j] -= delta;
                } else {
                    minv[j] -= delta;
                }
            }
            j0 = j1;
            if p[j0] == 0 {
                break;
            }
        }

        loop {
            let j1 = way[j0];
            p[j0] = p[j1];
            j0 = j1;
            if j0 == 0 {
                break;
            }
        }
    }

    let mut out = vec![None; rows];
    for (j, &row_idx) in p.iter().enumerate().take(m + 1).skip(1) {
        if row_idx == 0 {
            continue;
        }
        if transposed {
            if let Some(slot) = out.get_mut(j - 1) {
                *slot = Some(row_idx - 1);
            }
        } else if let Some(slot) = out.get_mut(row_idx - 1) {
            *slot = Some(j - 1);
        }
    }
    out
}

fn extract_contours(
    path: &CompoundPathGeometry,
    rule: CompoundFillRule,
) -> Result<Vec<ExtractedContour>, GeometryError> {
    let mut closed_indices = Vec::new();
    let mut closed_geoms = Vec::new();
    for (idx, contour) in path.contours().iter().enumerate() {
        if contour.closed() && !contour.anchors().is_empty() {
            closed_indices.push(idx);
            closed_geoms.push(contour.clone());
        }
    }

    let roles: Vec<Option<FilledContourBoundaryRole>> = if closed_geoms.is_empty() {
        Vec::new()
    } else {
        let closed_compound = CompoundPathGeometry::new(closed_geoms);
        match classify_compound_path_fill_topology(&closed_compound, rule, 0.25) {
            Ok(topo) => topo.contours.into_iter().map(|c| Some(c.role)).collect(),
            Err(_) => vec![None; closed_indices.len()],
        }
    };

    let mut out = Vec::with_capacity(path.contour_count());
    let mut closed_cursor = 0_usize;

    for contour in path.contours() {
        let cubics = path_to_cubics(contour)?;
        if cubics.is_empty() {
            if contour.closed() && !contour.anchors().is_empty() {
                closed_cursor += 1;
            }
            continue;
        }
        let (centroid, signed_area, radius) = contour_moments(&cubics, contour.closed());
        let bucket = if !contour.closed() {
            ContourBucket::Open
        } else {
            let role = roles.get(closed_cursor).copied().flatten();
            closed_cursor += 1;
            match role {
                Some(FilledContourBoundaryRole::Hole) => ContourBucket::Hole,
                Some(
                    FilledContourBoundaryRole::Paint | FilledContourBoundaryRole::NoFillChange,
                )
                | None => ContourBucket::Paint,
            }
        };
        out.push(ExtractedContour {
            bucket,
            closed: contour.closed(),
            cubics,
            centroid,
            signed_area,
            radius,
        });
    }

    Ok(out)
}

fn match_bucket(
    a: &[&ExtractedContour],
    b: &[&ExtractedContour],
    pairs: &mut Vec<MorphContourPair>,
) {
    let cost: Vec<Vec<f64>> = a
        .iter()
        .map(|ca| {
            b.iter()
                .map(|cb| {
                    let dist =
                        math::hypot(ca.centroid.x - cb.centroid.x, ca.centroid.y - cb.centroid.y);
                    let r_diff = (ca.radius - cb.radius).abs();
                    dist + 0.25 * r_diff
                })
                .collect()
        })
        .collect();

    let assignment = hungarian_min_cost(&cost);
    let mut matched_b = vec![false; b.len()];

    for (i, ca) in a.iter().enumerate() {
        if let Some(j) = assignment.get(i).copied().flatten()
            && let Some(cb) = b.get(j)
        {
            matched_b[j] = true;
            pairs.push(build_contour_pair(ca, cb));
        } else {
            let target_pt = nearest_centroid(ca.centroid, b).unwrap_or(ca.centroid);
            pairs.push(build_collapse_pair(ca, target_pt, true));
        }
    }

    for (j, cb) in b.iter().enumerate() {
        if !matched_b[j] {
            let start_pt = nearest_centroid(cb.centroid, a).unwrap_or(cb.centroid);
            pairs.push(build_collapse_pair(cb, start_pt, false));
        }
    }
}

fn nearest_centroid(pt: Point2, list: &[&ExtractedContour]) -> Option<Point2> {
    let mut best: Option<(f64, Point2)> = None;
    for c in list {
        let d = math::hypot(pt.x - c.centroid.x, pt.y - c.centroid.y);
        if best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, c.centroid));
        }
    }
    best.map(|(_, p)| p)
}

fn build_collapse_pair(
    contour: &ExtractedContour,
    point: Point2,
    collapse_to_point: bool,
) -> MorphContourPair {
    let local = translate_cubics(&contour.cubics, -contour.centroid.x, -contour.centroid.y);
    let zero_cubic = CubicBezier::new_unchecked(
        Point2::new_unchecked(0.0, 0.0),
        Point2::new_unchecked(0.0, 0.0),
        Point2::new_unchecked(0.0, 0.0),
        Point2::new_unchecked(0.0, 0.0),
    );
    let collapsed = vec![zero_cubic; local.len()];
    if collapse_to_point {
        MorphContourPair {
            closed: contour.closed,
            centroid_from: contour.centroid,
            centroid_to: point,
            rotation_rad: 0.0,
            scale_ratio: 1.0,
            from_local: local,
            to_local_aligned: collapsed,
        }
    } else {
        MorphContourPair {
            closed: contour.closed,
            centroid_from: point,
            centroid_to: contour.centroid,
            rotation_rad: 0.0,
            scale_ratio: 1.0,
            from_local: collapsed,
            to_local_aligned: local,
        }
    }
}

fn build_contour_pair(a: &ExtractedContour, b: &ExtractedContour) -> MorphContourPair {
    let target_count = a.cubics.len().max(b.cubics.len());
    let from_norm = subdivide_to_count(&a.cubics, target_count);
    let mut to_norm = subdivide_to_count(&b.cubics, target_count);

    if !a.closed {
        // Open contours: test forward vs reversed only (never cyclic rotation).
        let to_rev = reverse_cubics(&to_norm);
        let d_fwd = cubic_list_sq_dist(&from_norm, &to_norm);
        let d_rev = cubic_list_sq_dist(&from_norm, &to_rev);
        if d_rev < d_fwd {
            to_norm = to_rev;
        }
        let from_local = translate_cubics(&from_norm, -a.centroid.x, -a.centroid.y);
        let to_local_aligned = translate_cubics(&to_norm, -b.centroid.x, -b.centroid.y);
        return MorphContourPair {
            closed: false,
            centroid_from: a.centroid,
            centroid_to: b.centroid,
            rotation_rad: 0.0,
            scale_ratio: 1.0,
            from_local,
            to_local_aligned,
        };
    }

    // Closed contours: enforce matching winding direction so Paint/Hole winding
    // is never inverted during morph.
    if (a.signed_area * b.signed_area) < 0.0 {
        to_norm = reverse_cubics(&to_norm);
    }

    let from_local = translate_cubics(&from_norm, -a.centroid.x, -a.centroid.y);
    let to_local_raw = translate_cubics(&to_norm, -b.centroid.x, -b.centroid.y);

    let m = from_local.len();
    let mut best_energy = f64::INFINITY;
    let mut best_rotation = 0.0_f64;
    let mut best_scale = 1.0_f64;
    let mut best_aligned = to_local_raw.clone();

    for shift in 0..m {
        let shifted = rotate_slice(&to_local_raw, shift);
        let (rot, scale, energy) = solve_procrustes(&from_local, &shifted);
        if energy < best_energy {
            best_energy = energy;
            best_rotation = rot;
            best_scale = scale;
            let inv_scale = if scale > EPS { 1.0 / scale } else { 1.0 };
            best_aligned = transform_cubics_rigid(&shifted, -rot, inv_scale);
        }
    }

    MorphContourPair {
        closed: true,
        centroid_from: a.centroid,
        centroid_to: b.centroid,
        rotation_rad: best_rotation,
        scale_ratio: best_scale,
        from_local,
        to_local_aligned: best_aligned,
    }
}

fn solve_procrustes(a: &[CubicBezier], b: &[CubicBezier]) -> (f64, f64, f64) {
    let mut dot = 0.0_f64;
    let mut cross = 0.0_f64;
    let mut norm_a_sq = 0.0_f64;
    let mut norm_b_sq = 0.0_f64;

    for (ca, cb) in a.iter().zip(b.iter()) {
        for (pa, pb) in [(ca.p0, cb.p0), (ca.p1, cb.p1), (ca.p2, cb.p2)] {
            dot += pa.x * pb.x + pa.y * pb.y;
            cross += pa.x * pb.y - pa.y * pb.x;
            norm_a_sq += pa.x * pa.x + pa.y * pa.y;
            norm_b_sq += pb.x * pb.x + pb.y * pb.y;
        }
    }

    let rot = if math::hypot(cross, dot) > EPS {
        math::atan2(cross, dot)
    } else {
        0.0
    };
    let scale = if norm_a_sq > EPS && norm_b_sq > EPS {
        (norm_b_sq / norm_a_sq).sqrt()
    } else {
        1.0
    };

    let (sin_r, cos_r) = math::sin_cos(rot);
    let mut energy = 0.0_f64;
    for (ca, cb) in a.iter().zip(b.iter()) {
        for (pa, pb) in [(ca.p0, cb.p0), (ca.p1, cb.p1), (ca.p2, cb.p2)] {
            let rx = scale * (pa.x * cos_r - pa.y * sin_r);
            let ry = scale * (pa.x * sin_r + pa.y * cos_r);
            let dx = rx - pb.x;
            let dy = ry - pb.y;
            energy += dx * dx + dy * dy;
        }
    }

    (rot, scale, energy)
}

fn eval_pair_cubics(pair: &MorphContourPair, t: f64) -> Vec<CubicBezier> {
    let cx = pair.centroid_from.x + (pair.centroid_to.x - pair.centroid_from.x) * t;
    let cy = pair.centroid_from.y + (pair.centroid_to.y - pair.centroid_from.y) * t;
    let angle = pair.rotation_rad * t;
    let scale = (1.0 + (pair.scale_ratio - 1.0) * t).max(0.0);
    let (sin_a, cos_a) = math::sin_cos(angle);

    let map_pt = |a: Point2, b: Point2| -> Point2 {
        let lx = a.x + (b.x - a.x) * t;
        let ly = a.y + (b.y - a.y) * t;
        Point2::new_unchecked(
            cx + scale * (lx * cos_a - ly * sin_a),
            cy + scale * (lx * sin_a + ly * cos_a),
        )
    };

    pair.from_local
        .iter()
        .zip(pair.to_local_aligned.iter())
        .map(|(ca, cb)| {
            CubicBezier::new_unchecked(
                map_pt(ca.p0, cb.p0),
                map_pt(ca.p1, cb.p1),
                map_pt(ca.p2, cb.p2),
                map_pt(ca.p3, cb.p3),
            )
        })
        .collect()
}

fn path_to_cubics(path: &PathGeometry) -> Result<Vec<CubicBezier>, GeometryError> {
    let segs = path.segments()?;
    let mut cubics = Vec::with_capacity(segs.len());
    for seg in segs {
        match seg {
            PathSegment::Line { start, end } => {
                cubics.push(CubicBezier::new_unchecked(
                    start,
                    start.lerp(end, 1.0 / 3.0),
                    start.lerp(end, 2.0 / 3.0),
                    end,
                ));
            }
            PathSegment::Cubic { curve } => cubics.push(curve),
        }
    }
    Ok(cubics)
}

fn cubics_to_path(cubics: &[CubicBezier], closed: bool) -> Result<PathGeometry, GeometryError> {
    if cubics.is_empty() {
        return PathGeometry::new(Vec::new(), closed);
    }
    if closed {
        let mut anchors = Vec::with_capacity(cubics.len());
        for (i, c) in cubics.iter().enumerate() {
            let prev = if i == 0 {
                cubics.last()
            } else {
                cubics.get(i - 1)
            };
            let in_h = prev.map(|p| p.p2);
            anchors.push(PathAnchor::new(c.p0, in_h, Some(c.p1))?);
        }
        PathGeometry::new(anchors, true)
    } else {
        let mut anchors = Vec::with_capacity(cubics.len() + 1);
        for (i, c) in cubics.iter().enumerate() {
            if i == 0 {
                anchors.push(PathAnchor::new(c.p0, None, Some(c.p1))?);
            } else if let Some(prev) = anchors.last_mut() {
                prev.out_handle = Some(c.p1);
            }
            anchors.push(PathAnchor::new(c.p3, Some(c.p2), None)?);
        }
        PathGeometry::new(anchors, false)
    }
}

fn subdivide_to_count(cubics: &[CubicBezier], target: usize) -> Vec<CubicBezier> {
    let mut out = cubics.to_vec();
    while out.len() < target {
        let mut longest_idx = 0_usize;
        let mut longest_len = -1.0_f64;
        for (idx, c) in out.iter().enumerate() {
            let len = cubic_arc_length(*c);
            if len > longest_len {
                longest_len = len;
                longest_idx = idx;
            }
        }
        let Some(&curve) = out.get(longest_idx) else {
            break;
        };
        let t_mid = if longest_len > EPS {
            cubic_t_at_arc_length(curve, 0.5 * longest_len, longest_len)
        } else {
            0.5
        };
        let (left, right) = split_cubic_unchecked(curve, t_mid);
        out[longest_idx] = left;
        out.insert(longest_idx + 1, right);
    }
    out
}

fn reverse_cubics(cubics: &[CubicBezier]) -> Vec<CubicBezier> {
    cubics
        .iter()
        .rev()
        .map(|c| CubicBezier::new_unchecked(c.p3, c.p2, c.p1, c.p0))
        .collect()
}

fn rotate_slice(cubics: &[CubicBezier], shift: usize) -> Vec<CubicBezier> {
    if cubics.is_empty() {
        return Vec::new();
    }
    let s = shift % cubics.len();
    let mut out = Vec::with_capacity(cubics.len());
    out.extend_from_slice(&cubics[s..]);
    out.extend_from_slice(&cubics[..s]);
    out
}

fn translate_cubics(cubics: &[CubicBezier], dx: f64, dy: f64) -> Vec<CubicBezier> {
    let shift = |p: Point2| Point2::new_unchecked(p.x + dx, p.y + dy);
    cubics
        .iter()
        .map(|c| CubicBezier::new_unchecked(shift(c.p0), shift(c.p1), shift(c.p2), shift(c.p3)))
        .collect()
}

fn transform_cubics_rigid(cubics: &[CubicBezier], angle: f64, scale: f64) -> Vec<CubicBezier> {
    let (sin_a, cos_a) = math::sin_cos(angle);
    let xform = |p: Point2| {
        Point2::new_unchecked(
            scale * (p.x * cos_a - p.y * sin_a),
            scale * (p.x * sin_a + p.y * cos_a),
        )
    };
    cubics
        .iter()
        .map(|c| CubicBezier::new_unchecked(xform(c.p0), xform(c.p1), xform(c.p2), xform(c.p3)))
        .collect()
}

fn cubic_list_sq_dist(a: &[CubicBezier], b: &[CubicBezier]) -> f64 {
    let mut sum = 0.0_f64;
    for (ca, cb) in a.iter().zip(b.iter()) {
        for (pa, pb) in [
            (ca.p0, cb.p0),
            (ca.p1, cb.p1),
            (ca.p2, cb.p2),
            (ca.p3, cb.p3),
        ] {
            let dx = pa.x - pb.x;
            let dy = pa.y - pb.y;
            sum += dx * dx + dy * dy;
        }
    }
    sum
}

fn contour_moments(cubics: &[CubicBezier], closed: bool) -> (Point2, f64, f64) {
    let samples_per_seg = 8_usize;
    let mut pts = Vec::with_capacity(cubics.len() * samples_per_seg + 1);
    for c in cubics {
        for k in 0..samples_per_seg {
            let t = (k as f64) / (samples_per_seg as f64);
            pts.push(c.evaluate(t));
        }
    }
    if !closed && let Some(last) = cubics.last() {
        pts.push(last.p3);
    }
    if pts.is_empty() {
        return (Point2::new_unchecked(0.0, 0.0), 0.0, 0.0);
    }

    let mut signed_area = 0.0_f64;
    let mut cx = 0.0_f64;
    let mut cy = 0.0_f64;
    if closed && pts.len() >= 3 {
        let mut area2 = 0.0_f64;
        for i in 0..pts.len() {
            let p0 = pts[i];
            let p1 = pts[(i + 1) % pts.len()];
            let cross = p0.x * p1.y - p1.x * p0.y;
            area2 += cross;
            cx += (p0.x + p1.x) * cross;
            cy += (p0.y + p1.y) * cross;
        }
        signed_area = 0.5 * area2;
        if area2.abs() > EPS {
            cx /= 3.0 * area2;
            cy /= 3.0 * area2;
        } else {
            let inv = 1.0 / (pts.len() as f64);
            cx = pts.iter().map(|p| p.x).sum::<f64>() * inv;
            cy = pts.iter().map(|p| p.y).sum::<f64>() * inv;
        }
    } else {
        let inv = 1.0 / (pts.len() as f64);
        cx = pts.iter().map(|p| p.x).sum::<f64>() * inv;
        cy = pts.iter().map(|p| p.y).sum::<f64>() * inv;
    }

    let centroid = Point2::new_unchecked(cx, cy);
    let mut max_r = 0.0_f64;
    for p in &pts {
        let r = math::hypot(p.x - cx, p.y - cy);
        if r > max_r {
            max_r = r;
        }
    }
    (centroid, signed_area, max_r)
}

fn flatten_cubics_f32(cubics: &[CubicBezier]) -> Vec<f32> {
    let mut out = Vec::with_capacity(cubics.len() * 8);
    for c in cubics {
        out.push(c.p0.x as f32);
        out.push(c.p0.y as f32);
        out.push(c.p1.x as f32);
        out.push(c.p1.y as f32);
        out.push(c.p2.x as f32);
        out.push(c.p2.y as f32);
        out.push(c.p3.x as f32);
        out.push(c.p3.y as f32);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect_contour(x: f64, y: f64, w: f64, h: f64, reverse: bool) -> PathGeometry {
        let mut pts = vec![
            Point2::new_unchecked(x, y),
            Point2::new_unchecked(x + w, y),
            Point2::new_unchecked(x + w, y + h),
            Point2::new_unchecked(x, y + h),
        ];
        if reverse {
            pts.reverse();
        }
        let anchors = pts
            .into_iter()
            .map(|p| PathAnchor::new(p, None, None).expect("anchor"))
            .collect();
        PathGeometry::new(anchors, true).expect("rect")
    }

    #[test]
    fn rotated_180_morph_never_collapses_area_at_midpoint() {
        // Asymmetric L-ish trapezoid rotated by 180 degrees around (100, 100).
        let pts_a = vec![
            Point2::new_unchecked(50.0, 60.0),
            Point2::new_unchecked(160.0, 60.0),
            Point2::new_unchecked(140.0, 140.0),
            Point2::new_unchecked(50.0, 140.0),
        ];
        let pts_b: Vec<Point2> = pts_a
            .iter()
            .map(|p| Point2::new_unchecked(200.0 - p.x, 200.0 - p.y))
            .collect();
        let from = CompoundPathGeometry::new(vec![
            PathGeometry::new(
                pts_a
                    .into_iter()
                    .map(|p| PathAnchor::new(p, None, None).expect("a"))
                    .collect(),
                true,
            )
            .expect("from"),
        ]);
        let to = CompoundPathGeometry::new(vec![
            PathGeometry::new(
                pts_b
                    .into_iter()
                    .map(|p| PathAnchor::new(p, None, None).expect("b"))
                    .collect(),
                true,
            )
            .expect("to"),
        ]);

        let plan = plan_geometry_morph(&from, &to, CompoundFillRule::NonZero).expect("plan");
        let mid = eval_morph_path(&plan, 0.5).expect("mid");
        let cubics_a = path_to_cubics(&from.contours()[0]).expect("ca");
        let cubics_mid = path_to_cubics(&mid.contours()[0]).expect("cm");
        let (_, area_a, _) = contour_moments(&cubics_a, true);
        let (_, area_mid, _) = contour_moments(&cubics_mid, true);

        assert!(
            (area_mid.abs() - area_a.abs()).abs() < 1.0,
            "180-deg morph collapsed area: start={}, mid={}",
            area_a.abs(),
            area_mid.abs()
        );
    }

    #[test]
    fn paint_and_hole_contours_preserve_winding_and_never_cross_match() {
        // Donut A (outer CCW + inner CW hole) -> Donut B (shifted + scaled).
        let from = CompoundPathGeometry::new(vec![
            rect_contour(0.0, 0.0, 100.0, 100.0, false),
            rect_contour(30.0, 30.0, 40.0, 40.0, true),
        ]);
        let to = CompoundPathGeometry::new(vec![
            rect_contour(200.0, 50.0, 120.0, 120.0, false),
            rect_contour(235.0, 85.0, 50.0, 50.0, true),
        ]);

        let plan = plan_geometry_morph(&from, &to, CompoundFillRule::NonZero).expect("plan");
        assert_eq!(plan.pairs.len(), 2);

        let mid = eval_morph_path(&plan, 0.5).expect("mid");
        let topo = classify_compound_path_fill_topology(&mid, CompoundFillRule::NonZero, 0.25)
            .expect("mid topology");
        assert_eq!(topo.contours.len(), 2);
        let paint_count = topo
            .contours
            .iter()
            .filter(|c| c.role == FilledContourBoundaryRole::Paint)
            .count();
        let hole_count = topo
            .contours
            .iter()
            .filter(|c| c.role == FilledContourBoundaryRole::Hole)
            .count();
        assert_eq!(paint_count, 1);
        assert_eq!(hole_count, 1);
    }

    #[test]
    fn hungarian_solves_minimum_cost_assignment() {
        let cost = vec![
            vec![9.0, 2.0, 7.0],
            vec![6.0, 4.0, 3.0],
            vec![5.0, 8.0, 1.0],
        ];
        let assign = hungarian_min_cost(&cost);
        // Optimal: row0->col1 (2), row1->col0 (6), row2->col2 (1) => total 9.
        assert_eq!(assign, vec![Some(1), Some(0), Some(2)]);
    }
}
