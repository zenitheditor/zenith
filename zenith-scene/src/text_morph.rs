//! Hierarchical text and equation morph planner:
//! 1. Myers LCS on visual Unicode grapheme clusters / glyph text.
//! 2. Exact rigid translation (`Transform`) for matched identical glyphs.
//! 3. Gap pairing via Hungarian assignment (`N <= 24`) or deterministic greedy
//!    nearest-neighbor for large gaps, feeding into `zenith_geometry::plan_geometry_morph`
//!    (Hungarian contour matching within each glyph).
//! 4. Graceful `CrossFade` fallback for non-outline glyphs (color emoji).

use zenith_geometry::{CompoundFillRule, MorphPlan, hungarian_min_cost, math, plan_geometry_morph};

use crate::text_outline::OutlinedSceneGlyph;

const HUNGARIAN_GAP_LIMIT: usize = 24;

/// One operation in a compiled hierarchical text/equation morph plan.
#[derive(Debug, Clone, PartialEq)]
pub enum TextMorphOp {
    /// Identical glyph translated from `from_index` to `to_index`.
    Transform {
        from_index: usize,
        to_index: usize,
        dx: f64,
        dy: f64,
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
            if ga.glyph_id == gb.glyph_id {
                ops.push(TextMorphOp::Transform {
                    from_index: mi,
                    to_index: mj,
                    dx: gb.origin.x - ga.origin.x,
                    dy: gb.origin.y - ga.origin.y,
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
                matched_b[col] = true;
                ops.push(pair_two_glyphs(i, ga, j, gb));
            } else {
                ops.push(TextMorphOp::FadeOut { from_index: i });
            }
        }
        for (col, &j) in b_indices.iter().enumerate() {
            if !matched_b[col] {
                ops.push(TextMorphOp::FadeIn { to_index: j });
            }
        }
    } else {
        // Linear-time deterministic positional pairing for very large edit gaps.
        let paired = a_len.min(b_len);
        for k in 0..paired {
            let i = a_indices[k];
            let j = b_indices[k];
            if let (Some(ga), Some(gb)) = (from.get(i), to.get(j)) {
                ops.push(pair_two_glyphs(i, ga, j, gb));
            }
        }
        for &i in &a_indices[paired..] {
            ops.push(TextMorphOp::FadeOut { from_index: i });
        }
        for &j in &b_indices[paired..] {
            ops.push(TextMorphOp::FadeIn { to_index: j });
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

/// Myers $O((N+M)D)$ shortest-edit-script LCS returning matched `(i, j)` pairs
/// in ascending order.
#[must_use]
pub fn myers_lcs_pairs(a: &[&str], b: &[&str]) -> Vec<(usize, usize)> {
    let n = a.len();
    let m = b.len();
    if n == 0 || m == 0 {
        return Vec::new();
    }

    let max_d = n + m;
    let offset = max_d as isize;
    let mut v = vec![0_isize; 2 * max_d + 1];
    let mut trace: Vec<Vec<isize>> = Vec::new();

    'outer: for d in 0..=max_d {
        let d_i = d as isize;
        let mut k = -d_i;
        while k <= d_i {
            let idx = (k + offset) as usize;
            let mut x = if k == -d_i || (k != d_i && v[idx - 1] < v[idx + 1]) {
                v[idx + 1]
            } else {
                v[idx - 1] + 1
            };
            let mut y = x - k;
            while (x as usize) < n && (y as usize) < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[idx] = x;
            if (x as usize) >= n && (y as usize) >= m {
                trace.push(v.clone());
                break 'outer;
            }
            k += 2;
        }
        trace.push(v.clone());
    }

    let mut pairs = Vec::new();
    let mut x = n as isize;
    let mut y = m as isize;

    for (d_idx, snap) in trace.iter().enumerate().rev() {
        let d = d_idx as isize;
        let k = x - y;
        let prev_k = if d == 0 {
            0
        } else {
            let idx = (k + offset) as usize;
            let prev = trace.get(d_idx - 1).unwrap_or(snap);
            if k == -d || (k != d && prev[idx - 1] < prev[idx + 1]) {
                k + 1
            } else {
                k - 1
            }
        };
        let prev_x = if d == 0 {
            0
        } else {
            trace
                .get(d_idx - 1)
                .map_or(0, |p| p[(prev_k + offset) as usize])
        };
        let prev_y = prev_x - prev_k;

        while x > prev_x && y > prev_y {
            x -= 1;
            y -= 1;
            pairs.push((x as usize, y as usize));
        }
        if d > 0 {
            x = prev_x;
            y = prev_y;
        }
    }

    pairs.reverse();
    pairs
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
        // "E=mc²" -> "E²=(mc²)²"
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
