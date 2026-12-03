//! Hierarchical text and equation morph planner:
//! 1. Myers (1986) linear-space divide-and-conquer LCS (`O(N+M)` memory) on
//!    visual Unicode grapheme clusters / glyph text.
//! 2. Exact rigid translation + scale (`Transform`) when `font_id` and
//!    `glyph_id` match.
//! 3. Gap pairing via Hungarian assignment (`N <= 24`) or deterministic greedy
//!    nearest-neighbor for large gaps, feeding into `zenith_geometry::plan_geometry_morph`.
//! 4. Graceful `CrossFade` fallback for non-outline glyphs (color emoji).
//! 5. Zero unchecked indexing in library code.

use zenith_geometry::{CompoundFillRule, MorphPlan, hungarian_min_cost, math, plan_geometry_morph};

use crate::text_outline::OutlinedSceneGlyph;

const HUNGARIAN_GAP_LIMIT: usize = 24;

/// One operation in a compiled hierarchical text/equation morph plan.
#[derive(Debug, Clone, PartialEq)]
pub enum TextMorphOp {
    /// Identical font+glyph translated and uniformly scaled from `from_index` to `to_index`.
    Transform {
        from_index: usize,
        to_index: usize,
        dx: f64,
        dy: f64,
        scale: f64,
    },
    /// Distinct outlined glyphs morphed via topology-preserving Procrustes plan.
    GeometryMorph {
        from_index: usize,
        to_index: usize,
        plan: MorphPlan,
    },
    /// Paired glyphs where at least one lacks vector outlines (e.g. color emoji).
    CrossFade { from_index: usize, to_index: usize },
    /// Source glyph with no target counterpart.
    FadeOut { from_index: usize },
    /// Target glyph with no source counterpart.
    FadeIn { to_index: usize },
}

/// Complete hierarchical morph plan between two glyph sequences.
#[derive(Debug, Clone, PartialEq)]
pub struct TextMorphPlan {
    pub ops: Vec<TextMorphOp>,
}

/// Compute a deterministic hierarchical morph plan between `from` and `to`.
#[must_use]
pub fn plan_text_morph(from: &[OutlinedSceneGlyph], to: &[OutlinedSceneGlyph]) -> TextMorphPlan {
    let from_keys: Vec<&str> = from.iter().map(|g| g.text.as_str()).collect();
    let to_keys: Vec<&str> = to.iter().map(|g| g.text.as_str()).collect();
    let matches = myers_lcs_pairs(&from_keys, &to_keys);

    let mut ops = Vec::with_capacity(from.len().max(to.len()));
    let mut prev_a = 0_usize;
    let mut prev_b = 0_usize;

    for (mi, mj) in matches {
        emit_gap(from, to, prev_a..mi, prev_b..mj, &mut ops);
        if let (Some(ga), Some(gb)) = (from.get(mi), to.get(mj)) {
            if ga.glyph_id == gb.glyph_id && ga.font_id == gb.font_id && ga.font_size > 0.0 {
                ops.push(TextMorphOp::Transform {
                    from_index: mi,
                    to_index: mj,
                    dx: gb.origin.x - ga.origin.x,
                    dy: gb.origin.y - ga.origin.y,
                    scale: f64::from(gb.font_size) / f64::from(ga.font_size),
                });
            } else {
                ops.push(pair_two_glyphs(mi, ga, mj, gb));
            }
        }
        prev_a = mi + 1;
        prev_b = mj + 1;
    }

    emit_gap(from, to, prev_a..from.len(), prev_b..to.len(), &mut ops);
    TextMorphPlan { ops }
}

fn emit_gap(
    from: &[OutlinedSceneGlyph],
    to: &[OutlinedSceneGlyph],
    a_range: std::ops::Range<usize>,
    b_range: std::ops::Range<usize>,
    ops: &mut Vec<TextMorphOp>,
) {
    let a_len = a_range.len();
    let b_len = b_range.len();
    if a_len == 0 {
        for j in b_range {
            ops.push(TextMorphOp::FadeIn { to_index: j });
        }
        return;
    }
    if b_len == 0 {
        for i in a_range {
            ops.push(TextMorphOp::FadeOut { from_index: i });
        }
        return;
    }

    let a_indices: Vec<usize> = a_range.collect();
    let b_indices: Vec<usize> = b_range.collect();

    if a_len <= HUNGARIAN_GAP_LIMIT && b_len <= HUNGARIAN_GAP_LIMIT {
        let cost: Vec<Vec<f64>> = a_indices
            .iter()
            .map(|&i| {
                b_indices
                    .iter()
                    .map(|&j| match (from.get(i), to.get(j)) {
                        (Some(ga), Some(gb)) => {
                            math::hypot(gb.origin.x - ga.origin.x, gb.origin.y - ga.origin.y)
                        }
                        _ => 0.0,
                    })
                    .collect()
            })
            .collect();
        let assign = hungarian_min_cost(&cost);
        let mut matched_b = vec![false; b_indices.len()];
        for (row, &i) in a_indices.iter().enumerate() {
            if let Some(col) = assign.get(row).copied().flatten()
                && let Some(&j) = b_indices.get(col)
                && let (Some(ga), Some(gb)) = (from.get(i), to.get(j))
            {
                if let Some(flag) = matched_b.get_mut(col) {
                    *flag = true;
                }
                ops.push(pair_two_glyphs(i, ga, j, gb));
            } else {
                ops.push(TextMorphOp::FadeOut { from_index: i });
            }
        }
        for (col, &j) in b_indices.iter().enumerate() {
            if !matched_b.get(col).copied().unwrap_or(false) {
                ops.push(TextMorphOp::FadeIn { to_index: j });
            }
        }
    } else {
        // Deterministic greedy nearest-neighbor pairing (tie-broken by index).
        let mut matched_b = vec![false; b_indices.len()];
        for &i in &a_indices {
            let Some(ga) = from.get(i) else {
                continue;
            };
            let mut best: Option<(f64, usize, usize)> = None;
            for (col, &j) in b_indices.iter().enumerate() {
                if matched_b.get(col).copied().unwrap_or(true) {
                    continue;
                }
                let Some(gb) = to.get(j) else {
                    continue;
                };
                let d = math::hypot(gb.origin.x - ga.origin.x, gb.origin.y - ga.origin.y);
                if best.is_none_or(|(bd, _, _)| d < bd) {
                    best = Some((d, col, j));
                }
            }
            if let Some((_, col, j)) = best
                && let Some(gb) = to.get(j)
            {
                if let Some(flag) = matched_b.get_mut(col) {
                    *flag = true;
                }
                ops.push(pair_two_glyphs(i, ga, j, gb));
            } else {
                ops.push(TextMorphOp::FadeOut { from_index: i });
            }
        }
        for (col, &j) in b_indices.iter().enumerate() {
            if !matched_b.get(col).copied().unwrap_or(false) {
                ops.push(TextMorphOp::FadeIn { to_index: j });
            }
        }
    }
}

fn pair_two_glyphs(
    from_index: usize,
    ga: &OutlinedSceneGlyph,
    to_index: usize,
    gb: &OutlinedSceneGlyph,
) -> TextMorphOp {
    if let (Some(geom_a), Some(geom_b)) = (&ga.geometry, &gb.geometry)
        && let Ok(plan) = plan_geometry_morph(geom_a, geom_b, CompoundFillRule::NonZero)
        && !plan.pairs.is_empty()
    {
        return TextMorphOp::GeometryMorph {
            from_index,
            to_index,
            plan,
        };
    }
    TextMorphOp::CrossFade {
        from_index,
        to_index,
    }
}

/// Myers (1986) linear-space divide-and-conquer LCS (`O((N+M)D)` time, `O(N+M)`
/// memory), returning matched `(i, j)` pairs in ascending order.
#[must_use]
pub fn myers_lcs_pairs(a: &[&str], b: &[&str]) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    let max_buf = a.len() + b.len() + 2;
    let mut vf = vec![0_isize; 2 * max_buf + 1];
    let mut vb = vec![0_isize; 2 * max_buf + 1];
    myers_lcs_rec(a, 0, b, 0, &mut vf, &mut vb, &mut pairs);
    pairs
}

fn myers_lcs_rec(
    a: &[&str],
    a_off: usize,
    b: &[&str],
    b_off: usize,
    vf: &mut [isize],
    vb: &mut [isize],
    out: &mut Vec<(usize, usize)>,
) {
    // Strip common prefix and suffix in O(1) extra space.
    let mut prefix = 0_usize;
    let min_len = a.len().min(b.len());
    while prefix < min_len && a.get(prefix) == b.get(prefix) {
        out.push((a_off + prefix, b_off + prefix));
        prefix += 1;
    }

    let a_rem = a.get(prefix..).unwrap_or(&[]);
    let b_rem = b.get(prefix..).unwrap_or(&[]);
    let mut suffix = 0_usize;
    let rem_min = a_rem.len().min(b_rem.len());
    while suffix < rem_min
        && a_rem.get(a_rem.len() - 1 - suffix) == b_rem.get(b_rem.len() - 1 - suffix)
    {
        suffix += 1;
    }

    let a_mid = a_rem.get(..a_rem.len() - suffix).unwrap_or(&[]);
    let b_mid = b_rem.get(..b_rem.len() - suffix).unwrap_or(&[]);

    if !a_mid.is_empty()
        && !b_mid.is_empty()
        && let Some((x, y, u, v)) = find_middle_snake(a_mid, b_mid, vf, vb)
    {
        myers_lcs_rec(
            a_mid.get(..x).unwrap_or(&[]),
            a_off + prefix,
            b_mid.get(..y).unwrap_or(&[]),
            b_off + prefix,
            vf,
            vb,
            out,
        );
        let snake_len = u.saturating_sub(x).min(v.saturating_sub(y));
        for s in 0..snake_len {
            out.push((a_off + prefix + x + s, b_off + prefix + y + s));
        }
        myers_lcs_rec(
            a_mid.get(u..).unwrap_or(&[]),
            a_off + prefix + u,
            b_mid.get(v..).unwrap_or(&[]),
            b_off + prefix + v,
            vf,
            vb,
            out,
        );
    }

    let a_suf_start = a_off + prefix + a_rem.len() - suffix;
    let b_suf_start = b_off + prefix + b_rem.len() - suffix;
    for s in 0..suffix {
        out.push((a_suf_start + s, b_suf_start + s));
    }
}

/// Find the middle snake `(x, y, u, v)` of the shortest edit script in `O(N+M)` space.
fn find_middle_snake(
    a: &[&str],
    b: &[&str],
    vf: &mut [isize],
    vb: &mut [isize],
) -> Option<(usize, usize, usize, usize)> {
    let n = a.len() as isize;
    let m = b.len() as isize;
    let delta = n - m;
    let odd = (delta & 1) != 0;
    let max_d = (n + m + 1) / 2;
    let offset = (vf.len() / 2) as isize;

    if let Some(slot) = vf.get_mut((offset + 1) as usize) {
        *slot = 0;
    }
    if let Some(slot) = vb.get_mut((offset + 1) as usize) {
        *slot = 0;
    }

    for d in 0..=max_d {
        // Forward step.
        let mut k = -d;
        while k <= d {
            let idx = (k + offset) as usize;
            let down = k == -d
                || (k != d
                    && vf.get(idx.saturating_sub(1)).copied().unwrap_or(0)
                        < vf.get(idx + 1).copied().unwrap_or(0));
            let x_start = if down {
                vf.get(idx + 1).copied().unwrap_or(0)
            } else {
                vf.get(idx.saturating_sub(1)).copied().unwrap_or(0) + 1
            };
            let y_start = x_start - k;
            let mut x = x_start;
            let mut y = y_start;
            while x < n && y < m && a.get(x as usize) == b.get(y as usize) {
                x += 1;
                y += 1;
            }
            if let Some(slot) = vf.get_mut(idx) {
                *slot = x;
            }
            if odd && k >= delta - (d - 1) && k <= delta + (d - 1) {
                let rev_k = delta - k;
                let rev_x = vb.get((rev_k + offset) as usize).copied().unwrap_or(0);
                if x + rev_x >= n {
                    return Some((
                        x_start.max(0) as usize,
                        y_start.max(0) as usize,
                        x.max(0) as usize,
                        y.max(0) as usize,
                    ));
                }
            }
            k += 2;
        }

        // Backward step.
        let mut k = -d;
        while k <= d {
            let idx = (k + offset) as usize;
            let up = k == -d
                || (k != d
                    && vb.get(idx.saturating_sub(1)).copied().unwrap_or(0)
                        < vb.get(idx + 1).copied().unwrap_or(0));
            let x_start = if up {
                vb.get(idx + 1).copied().unwrap_or(0)
            } else {
                vb.get(idx.saturating_sub(1)).copied().unwrap_or(0) + 1
            };
            let y_start = x_start - k;
            let mut x = x_start;
            let mut y = y_start;
            while x < n && y < m && a.get((n - 1 - x) as usize) == b.get((m - 1 - y) as usize) {
                x += 1;
                y += 1;
            }
            if let Some(slot) = vb.get_mut(idx) {
                *slot = x;
            }
            if !odd && k >= delta - d && k <= delta + d {
                let fwd_k = delta - k;
                let fwd_x = vf.get((fwd_k + offset) as usize).copied().unwrap_or(0);
                if fwd_x + x >= n {
                    let u = (n - x_start).max(0) as usize;
                    let v = (m - y_start).max(0) as usize;
                    let sx = (n - x).max(0) as usize;
                    let sy = (m - y).max(0) as usize;
                    return Some((sx, sy, u, v));
                }
            }
            k += 2;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use zenith_geometry::{CompoundPathGeometry, PathAnchor, PathGeometry, Point2};

    use super::*;
    use crate::Color;

    fn dummy_glyph(idx: usize, ch: &str, x: f64, with_outline: bool) -> OutlinedSceneGlyph {
        let geometry = if with_outline {
            let rect = PathGeometry::new(
                vec![
                    PathAnchor::new(Point2::new_unchecked(x, 0.0), None, None).expect("a0"),
                    PathAnchor::new(Point2::new_unchecked(x + 10.0, 0.0), None, None).expect("a1"),
                    PathAnchor::new(Point2::new_unchecked(x + 10.0, 14.0), None, None).expect("a2"),
                    PathAnchor::new(Point2::new_unchecked(x, 14.0), None, None).expect("a3"),
                ],
                true,
            )
            .expect("rect");
            Some(CompoundPathGeometry::new(vec![rect]))
        } else {
            None
        };
        OutlinedSceneGlyph {
            source_node_id: Some("eq".to_owned()),
            run_index: 0,
            glyph_index: idx,
            font_id: "Noto Sans".to_owned(),
            font_size: 24.0,
            glyph_id: ch.bytes().next().map_or(0, u16::from),
            text: ch.to_owned(),
            origin: Point2::new_unchecked(x, 0.0),
            color: Color::srgb(255, 255, 255, 255),
            stroke_color: None,
            stroke_width: None,
            geometry,
            arc_length: 48.0,
        }
    }

    #[test]
    fn equation_morph_reuses_common_glyphs_via_transform_and_morphs_diffs() {
        let from: Vec<_> = ["E", "=", "m", "c", "2"]
            .iter()
            .enumerate()
            .map(|(i, s)| dummy_glyph(i, s, (i as f64) * 16.0, true))
            .collect();
        let to: Vec<_> = ["E", "2", "=", "(", "m", "c", "2", ")", "2"]
            .iter()
            .enumerate()
            .map(|(i, s)| dummy_glyph(i, s, (i as f64) * 16.0, true))
            .collect();

        let plan = plan_text_morph(&from, &to);
        let transforms = plan
            .ops
            .iter()
            .filter(|op| matches!(op, TextMorphOp::Transform { .. }))
            .count();
        assert_eq!(
            transforms, 5,
            "all 5 original glyphs should transform-match"
        );
    }

    #[test]
    fn emoji_without_outline_falls_back_to_cross_fade() {
        let from = vec![dummy_glyph(0, "🚀", 0.0, false)];
        let to = vec![dummy_glyph(0, "✨", 40.0, false)];
        let plan = plan_text_morph(&from, &to);
        assert_eq!(
            plan.ops,
            vec![TextMorphOp::CrossFade {
                from_index: 0,
                to_index: 0
            }]
        );
    }

    #[test]
    fn five_hundred_glyph_hierarchical_morph_completes_under_budget() {
        let mut from = Vec::with_capacity(500);
        let mut to = Vec::with_capacity(500);
        for i in 0..500 {
            let ch = match i % 5 {
                0 => "a",
                1 => "b",
                2 => "c",
                3 => "d",
                _ => "e",
            };
            from.push(dummy_glyph(i, ch, (i as f64) * 10.0, true));
            let ch_to = if i % 50 == 7 { "x" } else { ch };
            to.push(dummy_glyph(i, ch_to, (i as f64) * 10.0 + 4.0, true));
        }

        let start = Instant::now();
        let plan = plan_text_morph(&from, &to);
        let elapsed = start.elapsed();
        assert!(!plan.ops.is_empty());
        assert!(
            elapsed.as_millis() < 50,
            "500-glyph hierarchical morph took {:?} (debug budget < 50ms)",
            elapsed
        );
    }
}
