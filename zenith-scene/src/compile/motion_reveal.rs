//! Raster `draw` / `write` reveal over one node's compiled commands.
//!
//! Matches the HTML presenter:
//! - **Strokes** draw on: each stroke command is cut to the first `progress`
//!   fraction of its own length, all at once. Fills stay whole.
//! - **Text with no stroke under `write`** writes on glyph by glyph: glyph `i`
//!   of `n` fades in over `[0.7 i, 0.7 i + 2]` glyph slots of the cue.
//!
//! Stroke trims replace each command one for one. Glyph reveal can split a
//! run, so it only runs on spans that hold no stroke.

use zenith_geometry::math;

use crate::ir::{PathSegment, SceneCommand};

/// Flattening steps per cubic for arc length.
pub(super) const CUBIC_STEPS: usize = 16;
/// Bezier circle constant for ellipses and rounded corners.
const KAPPA: f64 = 0.552_284_749_830_793_6;

/// Apply a `progress` reveal (`0..=1`) to `commands[start..]`.
pub(in crate::compile) fn reveal(
    commands: &mut Vec<SceneCommand>,
    start: usize,
    progress: f64,
    write: bool,
) {
    let progress = progress.clamp(0.0, 1.0);
    if progress >= 1.0 {
        return;
    }
    let Some(span) = commands.get_mut(start..) else {
        return;
    };
    let mut any_stroke = false;
    for cmd in span.iter_mut() {
        if let Some(trimmed) = trimmed_stroke(cmd, progress) {
            *cmd = trimmed;
            any_stroke = true;
        }
    }
    if write && !any_stroke {
        write_glyphs(commands, start, progress);
    }
}

/// The stroke `cmd` cut to `progress` of its length, as an open `StrokePath`.
/// `None` for commands that are not strokes.
fn trimmed_stroke(cmd: &SceneCommand, progress: f64) -> Option<SceneCommand> {
    let (segments, color, stroke_width, linecap, dash) = match cmd {
        SceneCommand::StrokePath { segments, .. } => {
            // Keep joins, caps, and miter limit; an open trim has no inside.
            let mut out = cmd.clone();
            if let SceneCommand::StrokePath {
                segments: s,
                closed,
                align,
                ..
            } = &mut out
            {
                *s = trim_segments(segments, progress);
                *closed = false;
                *align = crate::ir::StrokeAlign::Center;
            }
            return Some(out);
        }
        SceneCommand::StrokeLine {
            x1,
            y1,
            x2,
            y2,
            color,
            stroke_width,
            stroke_linecap,
            stroke_dash,
            stroke_gap,
            ..
        } => (
            vec![
                PathSegment::MoveTo { x: *x1, y: *y1 },
                PathSegment::LineTo { x: *x2, y: *y2 },
            ],
            *color,
            *stroke_width,
            *stroke_linecap,
            super::stroke_dash::dash_pattern(*stroke_dash, *stroke_gap),
        ),
        SceneCommand::StrokePolyline {
            points,
            color,
            stroke_width,
            closed,
            ..
        } => (
            polyline_segments(points, *closed),
            *color,
            *stroke_width,
            None,
            None,
        ),
        SceneCommand::StrokeRect {
            x,
            y,
            w,
            h,
            color,
            stroke_width,
            stroke_linecap,
            stroke_dash,
            stroke_gap,
            ..
        } => (
            rounded_rect_segments(*x, *y, *w, *h, [0.0; 4]),
            *color,
            *stroke_width,
            *stroke_linecap,
            super::stroke_dash::dash_pattern(*stroke_dash, *stroke_gap),
        ),
        SceneCommand::StrokeRoundedRect {
            x,
            y,
            w,
            h,
            radius,
            radii,
            color,
            stroke_width,
            stroke_linecap,
            stroke_dash,
            stroke_gap,
            ..
        } => (
            rounded_rect_segments(*x, *y, *w, *h, radii.unwrap_or([*radius; 4])),
            *color,
            *stroke_width,
            *stroke_linecap,
            super::stroke_dash::dash_pattern(*stroke_dash, *stroke_gap),
        ),
        SceneCommand::StrokeEllipse {
            x,
            y,
            w,
            h,
            rx,
            ry,
            color,
            stroke_width,
            stroke_linecap,
            stroke_dash,
            stroke_gap,
            ..
        } => (
            ellipse_segments(*x, *y, rx.unwrap_or(*w / 2.0), ry.unwrap_or(*h / 2.0)),
            *color,
            *stroke_width,
            *stroke_linecap,
            super::stroke_dash::dash_pattern(*stroke_dash, *stroke_gap),
        ),
        SceneCommand::FillRect { .. }
        | SceneCommand::FillRoundedRect { .. }
        | SceneCommand::FillEllipse { .. }
        | SceneCommand::FillPolygon { .. }
        | SceneCommand::FillPath { .. }
        | SceneCommand::DrawImage { .. }
        | SceneCommand::DrawSvgAsset { .. }
        | SceneCommand::DrawGlyphRun { .. }
        | SceneCommand::PushClip { .. }
        | SceneCommand::PushClipRoundedRect { .. }
        | SceneCommand::PopClip
        | SceneCommand::PushLayer { .. }
        | SceneCommand::PopLayer
        | SceneCommand::PushTransform { .. }
        | SceneCommand::PushScaleTranslate { .. }
        | SceneCommand::PushTransformMatrix { .. }
        | SceneCommand::PopTransform
        | SceneCommand::BeginShadow { .. }
        | SceneCommand::EndShadow
        | SceneCommand::BeginBlur { .. }
        | SceneCommand::EndBlur
        | SceneCommand::BeginFilter { .. }
        | SceneCommand::EndFilter
        | SceneCommand::BeginMask { .. }
        | SceneCommand::EndMask
        | SceneCommand::BeginNode { .. }
        | SceneCommand::EndNode => return None,
    };
    let trimmed = trim_segments(&segments, progress);
    Some(SceneCommand::StrokePath {
        segments: match dash {
            Some((on, off)) => super::stroke_dash::dash_segments(&trimmed, on, off),
            None => trimmed,
        },
        color,
        stroke_width,
        closed: false,
        align: crate::ir::StrokeAlign::Center,
        clip_fill_rule: crate::ir::FillRule::NonZero,
        stroke_linejoin: None,
        stroke_linecap: linecap,
        stroke_miter_limit: None,
    })
}

fn polyline_segments(points: &[f64], closed: bool) -> Vec<PathSegment> {
    let mut out = Vec::with_capacity(points.len() / 2 + 1);
    for (i, &[x, y]) in points.as_chunks::<2>().0.iter().enumerate() {
        out.push(if i == 0 {
            PathSegment::MoveTo { x, y }
        } else {
            PathSegment::LineTo { x, y }
        });
    }
    if closed {
        out.push(PathSegment::Close);
    }
    out
}

/// A rectangle with corner radii `[tl, tr, br, bl]`, clockwise from the top
/// edge, as the HTML `<rect>` draws.
fn rounded_rect_segments(x: f64, y: f64, w: f64, h: f64, radii: [f64; 4]) -> Vec<PathSegment> {
    let cap = (w.min(h) / 2.0).max(0.0);
    let [tl, tr, br, bl] = radii.map(|r| r.clamp(0.0, cap));
    let k = KAPPA;
    let mut s = vec![
        PathSegment::MoveTo { x: x + tl, y },
        PathSegment::LineTo { x: x + w - tr, y },
    ];
    if tr > 0.0 {
        s.push(PathSegment::CubicTo {
            x1: x + w - tr + k * tr,
            y1: y,
            x2: x + w,
            y2: y + tr - k * tr,
            x: x + w,
            y: y + tr,
        });
    }
    s.push(PathSegment::LineTo {
        x: x + w,
        y: y + h - br,
    });
    if br > 0.0 {
        s.push(PathSegment::CubicTo {
            x1: x + w,
            y1: y + h - br + k * br,
            x2: x + w - br + k * br,
            y2: y + h,
            x: x + w - br,
            y: y + h,
        });
    }
    s.push(PathSegment::LineTo {
        x: x + bl,
        y: y + h,
    });
    if bl > 0.0 {
        s.push(PathSegment::CubicTo {
            x1: x + bl - k * bl,
            y1: y + h,
            x2: x,
            y2: y + h - bl + k * bl,
            x,
            y: y + h - bl,
        });
    }
    s.push(PathSegment::LineTo { x, y: y + tl });
    if tl > 0.0 {
        s.push(PathSegment::CubicTo {
            x1: x,
            y1: y + tl - k * tl,
            x2: x + tl - k * tl,
            y2: y,
            x: x + tl,
            y,
        });
    }
    s.push(PathSegment::Close);
    s
}

/// An ellipse centered in the box at `(x, y)` with radii `(rx, ry)`, starting
/// at its right point and running clockwise in screen space.
fn ellipse_segments(x: f64, y: f64, rx: f64, ry: f64) -> Vec<PathSegment> {
    let (cx, cy) = (x + rx, y + ry);
    let (kx, ky) = (KAPPA * rx, KAPPA * ry);
    vec![
        PathSegment::MoveTo { x: cx + rx, y: cy },
        PathSegment::CubicTo {
            x1: cx + rx,
            y1: cy + ky,
            x2: cx + kx,
            y2: cy + ry,
            x: cx,
            y: cy + ry,
        },
        PathSegment::CubicTo {
            x1: cx - kx,
            y1: cy + ry,
            x2: cx - rx,
            y2: cy + ky,
            x: cx - rx,
            y: cy,
        },
        PathSegment::CubicTo {
            x1: cx - rx,
            y1: cy - ky,
            x2: cx - kx,
            y2: cy - ry,
            x: cx,
            y: cy - ry,
        },
        PathSegment::CubicTo {
            x1: cx + kx,
            y1: cy - ry,
            x2: cx + rx,
            y2: cy - ky,
            x: cx + rx,
            y: cy,
        },
        PathSegment::Close,
    ]
}

/// One drawable piece of a path, from the pen point.
#[derive(Clone, Copy)]
enum Piece {
    Line { from: (f64, f64), to: (f64, f64) },
    Cubic { p: [(f64, f64); 4] },
}

impl Piece {
    fn length(self) -> f64 {
        match self {
            Self::Line { from, to } => dist(from, to),
            Self::Cubic { p } => {
                let mut len = 0.0;
                let mut prev = p[0];
                for i in 1..=CUBIC_STEPS {
                    let pt = cubic_at(p, i as f64 / CUBIC_STEPS as f64);
                    len += dist(prev, pt);
                    prev = pt;
                }
                len
            }
        }
    }

    /// The segment for the first `want` px of this piece, ending the pen there.
    fn cut(self, want: f64, len: f64) -> PathSegment {
        match self {
            Self::Line { from, to } => {
                let t = if len > 0.0 { want / len } else { 1.0 };
                PathSegment::LineTo {
                    x: from.0 + (to.0 - from.0) * t,
                    y: from.1 + (to.1 - from.1) * t,
                }
            }
            Self::Cubic { p } => {
                let t = cubic_param_at_length(p, want);
                let [_, a, b, c] = split_cubic(p, t);
                PathSegment::CubicTo {
                    x1: a.0,
                    y1: a.1,
                    x2: b.0,
                    y2: b.1,
                    x: c.0,
                    y: c.1,
                }
            }
        }
    }

    fn whole(self) -> PathSegment {
        match self {
            Self::Line { to, .. } => PathSegment::LineTo { x: to.0, y: to.1 },
            Self::Cubic { p } => PathSegment::CubicTo {
                x1: p[1].0,
                y1: p[1].1,
                x2: p[2].0,
                y2: p[2].1,
                x: p[3].0,
                y: p[3].1,
            },
        }
    }
}

/// The first `progress` fraction of `segments` by arc length.
fn trim_segments(segments: &[PathSegment], progress: f64) -> Vec<PathSegment> {
    // (move-to point, pieces) per subpath, closes as a line home.
    let mut subpaths: Vec<((f64, f64), Vec<Piece>)> = Vec::new();
    let mut pen = (0.0, 0.0);
    let mut home = (0.0, 0.0);
    for seg in segments {
        match *seg {
            PathSegment::MoveTo { x, y } => {
                pen = (x, y);
                home = pen;
                subpaths.push((pen, Vec::new()));
            }
            PathSegment::LineTo { x, y } => {
                push_piece(
                    &mut subpaths,
                    pen,
                    Piece::Line {
                        from: pen,
                        to: (x, y),
                    },
                );
                pen = (x, y);
            }
            PathSegment::CubicTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => {
                push_piece(
                    &mut subpaths,
                    pen,
                    Piece::Cubic {
                        p: [pen, (x1, y1), (x2, y2), (x, y)],
                    },
                );
                pen = (x, y);
            }
            PathSegment::Close => {
                if dist(pen, home) > 1e-9 {
                    push_piece(
                        &mut subpaths,
                        pen,
                        Piece::Line {
                            from: pen,
                            to: home,
                        },
                    );
                }
                pen = home;
            }
        }
    }
    let total: f64 = subpaths
        .iter()
        .flat_map(|(_, pieces)| pieces.iter())
        .map(|p| p.length())
        .sum();
    let mut left = total * progress;
    let mut out = Vec::new();
    for (start, pieces) in subpaths {
        if left <= 0.0 {
            break;
        }
        out.push(PathSegment::MoveTo {
            x: start.0,
            y: start.1,
        });
        for piece in pieces {
            if left <= 0.0 {
                break;
            }
            let len = piece.length();
            if len <= left {
                out.push(piece.whole());
                left -= len;
            } else {
                out.push(piece.cut(left, len));
                left = 0.0;
            }
        }
    }
    out
}

fn push_piece(subpaths: &mut Vec<((f64, f64), Vec<Piece>)>, pen: (f64, f64), piece: Piece) {
    if subpaths.is_empty() {
        subpaths.push((pen, Vec::new()));
    }
    if let Some((_, pieces)) = subpaths.last_mut() {
        pieces.push(piece);
    }
}

pub(super) fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    math::hypot(b.0 - a.0, b.1 - a.1)
}

pub(super) fn cubic_at(p: [(f64, f64); 4], t: f64) -> (f64, f64) {
    let u = 1.0 - t;
    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    (
        a * p[0].0 + b * p[1].0 + c * p[2].0 + d * p[3].0,
        a * p[0].1 + b * p[1].1 + c * p[2].1 + d * p[3].1,
    )
}

/// The parameter where the flattened arc length of `p` reaches `want`.
fn cubic_param_at_length(p: [(f64, f64); 4], want: f64) -> f64 {
    let mut acc = 0.0;
    let mut prev = p[0];
    for i in 1..=CUBIC_STEPS {
        let t = i as f64 / CUBIC_STEPS as f64;
        let pt = cubic_at(p, t);
        let step = dist(prev, pt);
        if acc + step >= want {
            let frac = if step > 0.0 { (want - acc) / step } else { 0.0 };
            return (t - 1.0 / CUBIC_STEPS as f64) + frac / CUBIC_STEPS as f64;
        }
        acc += step;
        prev = pt;
    }
    1.0
}

/// The first half `[p0, a, b, c]` of `p` split at `t` (de Casteljau).
fn split_cubic(p: [(f64, f64); 4], t: f64) -> [(f64, f64); 4] {
    let lerp = |a: (f64, f64), b: (f64, f64)| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    let ab = lerp(p[0], p[1]);
    let bc = lerp(p[1], p[2]);
    let cd = lerp(p[2], p[3]);
    let abc = lerp(ab, bc);
    let bcd = lerp(bc, cd);
    [p[0], ab, abc, lerp(abc, bcd)]
}

/// Glyph-by-glyph write-on over the glyph runs of `commands[start..]`.
fn write_glyphs(commands: &mut Vec<SceneCommand>, start: usize, progress: f64) {
    let Some(span) = commands.get(start..) else {
        return;
    };
    let total: usize = span
        .iter()
        .map(|c| {
            if let SceneCommand::DrawGlyphRun { glyphs, .. } = c {
                glyphs.len()
            } else {
                0
            }
        })
        .sum();
    if total == 0 {
        return;
    }
    let n = total as f64;
    let alpha_of = |i: usize| ((progress * n - 0.7 * i as f64) / 2.0).clamp(0.0, 1.0);
    let mut out = Vec::with_capacity(span.len());
    let mut index = 0usize;
    for cmd in span {
        let SceneCommand::DrawGlyphRun { glyphs, color, .. } = cmd else {
            out.push(cmd.clone());
            continue;
        };
        // Consecutive glyphs with the same quantized alpha share one run.
        let mut current: Option<(u8, Vec<crate::ir::SceneGlyph>)> = None;
        let flush = |cur: &mut Option<(u8, Vec<crate::ir::SceneGlyph>)>, out: &mut Vec<_>| {
            if let Some((a, gs)) = cur.take()
                && a > 0
            {
                let mut run = cmd.clone();
                if let SceneCommand::DrawGlyphRun {
                    glyphs: g,
                    color: c,
                    stroke_color,
                    ..
                } = &mut run
                {
                    *g = gs;
                    c.a = scale_alpha(color.a, a);
                    if let Some(sc) = stroke_color.as_mut() {
                        sc.a = scale_alpha(sc.a, a);
                    }
                }
                out.push(run);
            }
        };
        for glyph in glyphs {
            let a = (alpha_of(index) * 255.0).round() as u8;
            index += 1;
            match current.as_mut() {
                Some((ca, gs)) if *ca == a => gs.push(glyph.clone()),
                _ => {
                    flush(&mut current, &mut out);
                    current = Some((a, vec![glyph.clone()]));
                }
            }
        }
        flush(&mut current, &mut out);
    }
    commands.truncate(start);
    commands.extend(out);
}

/// Apply `reveals` to the series tag spans of chart `chart_id` in
/// `commands[start..]`. A span at alpha 0 is removed. A span between 0 and 1
/// draws inside a compositing layer at that opacity, so overlapping passes of
/// one series (area, line, markers) fade as one.
pub(in crate::compile) fn fade_series(
    commands: &mut Vec<SceneCommand>,
    start: usize,
    chart_id: &str,
    reveals: &[zenith_motion::SeriesReveal],
) {
    let prefix = super::chart::series_prefix(chart_id);
    let Some(span) = commands.get(start..) else {
        return;
    };
    // The product of every matching reveal, or `None` when the span is fully shown.
    let alpha_of = |id: &str| -> Option<f64> {
        let rest = id.strip_prefix(&prefix)?;
        let alpha = reveals
            .iter()
            .filter(|r| super::chart::series_matches(rest, &r.spec))
            .map(|r| r.alpha.clamp(0.0, 1.0))
            .product::<f64>();
        (alpha < 1.0).then_some(alpha)
    };
    let mut kept = Vec::with_capacity(span.len() + 2);
    let mut skip_depth = 0usize;
    let mut layer_depth = 0usize;
    for cmd in span {
        if skip_depth > 0 {
            if let SceneCommand::BeginNode { .. } = cmd {
                skip_depth += 1;
            } else if let SceneCommand::EndNode = cmd {
                skip_depth -= 1;
            }
            continue;
        }
        if layer_depth > 0 {
            kept.push(cmd.clone());
            if let SceneCommand::BeginNode { .. } = cmd {
                layer_depth += 1;
            } else if let SceneCommand::EndNode = cmd {
                layer_depth -= 1;
                if layer_depth == 0 {
                    kept.push(SceneCommand::PopLayer);
                }
            }
            continue;
        }
        if let SceneCommand::BeginNode { id, .. } = cmd
            && let Some(alpha) = alpha_of(id)
        {
            if alpha <= 0.0 {
                skip_depth = 1;
            } else {
                kept.push(SceneCommand::PushLayer {
                    opacity: alpha,
                    blend_mode: None,
                });
                kept.push(cmd.clone());
                layer_depth = 1;
            }
            continue;
        }
        kept.push(cmd.clone());
    }
    commands.truncate(start);
    commands.extend(kept);
}

/// Opacity of an unfocused code line under `lines`, as the HTML presenter.
const DIMMED_LINE_ALPHA: u8 = 71; // 0.28 * 255

/// Dim every code line in `commands[start..]` outside the `lines` focus,
/// cross-faded from the previous focus by the focus progress. A line is a
/// distinct glyph baseline, numbered from 1 top to bottom, gutter numbers
/// included.
pub(in crate::compile) fn dim_code_lines(
    commands: &mut [SceneCommand],
    start: usize,
    focus: &zenith_motion::LineFocus,
) {
    let keep = zenith_motion::parse_line_set(&focus.spec);
    let kept_before = focus.from.as_deref().map(zenith_motion::parse_line_set);
    let progress = focus.progress.clamp(0.0, 1.0);
    let strength = |line: u32| -> u8 {
        let full = |lit: bool| {
            if lit {
                255.0
            } else {
                f64::from(DIMMED_LINE_ALPHA)
            }
        };
        let to = full(keep.contains(&line));
        let from = full(kept_before.as_ref().is_none_or(|set| set.contains(&line)));
        (from + (to - from) * progress).round() as u8
    };
    let Some(span) = commands.get_mut(start..) else {
        return;
    };
    let mut baselines: Vec<f64> = span
        .iter()
        .filter_map(|c| {
            if let SceneCommand::DrawGlyphRun { y, .. } = c {
                Some(*y)
            } else {
                None
            }
        })
        .collect();
    baselines.sort_by(f64::total_cmp);
    baselines.dedup_by(|a, b| (*a - *b).abs() < 0.5);
    for cmd in span.iter_mut() {
        if let SceneCommand::DrawGlyphRun {
            y,
            color,
            stroke_color,
            ..
        } = cmd
        {
            let line = baselines
                .iter()
                .position(|b| (b - *y).abs() < 0.5)
                .map_or(0, |i| i as u32 + 1);
            let by = strength(line);
            if by < 255 {
                color.a = scale_alpha(color.a, by);
                if let Some(sc) = stroke_color.as_mut() {
                    sc.a = scale_alpha(sc.a, by);
                }
            }
        }
    }
}

fn scale_alpha(base: u8, by: u8) -> u8 {
    ((u16::from(base) * u16::from(by) + 127) / 255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::Color;

    fn line_len(segs: &[PathSegment]) -> f64 {
        let mut pen = (0.0, 0.0);
        let mut len = 0.0;
        for s in segs {
            match *s {
                PathSegment::MoveTo { x, y } => pen = (x, y),
                PathSegment::LineTo { x, y } => {
                    len += dist(pen, (x, y));
                    pen = (x, y);
                }
                PathSegment::CubicTo { .. } | PathSegment::Close => {}
            }
        }
        len
    }

    #[test]
    fn line_and_rect_draw_to_the_progress_fraction() {
        let mut cmds = vec![
            SceneCommand::StrokeLine {
                x1: 0.0,
                y1: 0.0,
                x2: 100.0,
                y2: 0.0,
                color: Color::srgb(0, 0, 0, 255),
                stroke_width: 2.0,
                stroke_dash: None,
                stroke_gap: None,
                stroke_linecap: None,
            },
            SceneCommand::StrokeRect {
                x: 0.0,
                y: 0.0,
                w: 100.0,
                h: 50.0,
                color: Color::srgb(0, 0, 0, 255),
                stroke_width: 2.0,
                stroke_dash: None,
                stroke_gap: None,
                stroke_linecap: None,
            },
        ];
        reveal(&mut cmds, 0, 0.25, false);
        let lens: Vec<f64> = cmds
            .iter()
            .map(|c| {
                if let SceneCommand::StrokePath { segments, .. } = c {
                    line_len(segments)
                } else {
                    -1.0
                }
            })
            .collect();
        assert!((lens[0] - 25.0).abs() < 1e-9, "{lens:?}");
        assert!((lens[1] - 75.0).abs() < 1e-9, "{lens:?}");
    }

    #[test]
    fn ellipse_half_drawn_ends_on_the_far_side() {
        let segs = ellipse_segments(0.0, 0.0, 50.0, 50.0);
        let half = trim_segments(&segs, 0.5);
        let Some(PathSegment::CubicTo { x, y, .. }) = half.last() else {
            panic!("{half:?}");
        };
        assert!(
            (x - 0.0).abs() < 0.5 && (y - 50.0).abs() < 0.5,
            "({x}, {y})"
        );
    }

    #[test]
    fn write_fades_glyphs_in_order() {
        let glyph = |dx: f32| crate::ir::SceneGlyph {
            glyph_id: 1,
            dx,
            dy: 0.0,
            text: String::new(),
        };
        let mut cmds = vec![SceneCommand::DrawGlyphRun {
            x: 0.0,
            y: 10.0,
            font_id: "f".to_owned(),
            font_size: 10.0,
            color: Color::srgb(0, 0, 0, 255),
            stroke_color: None,
            stroke_width: None,
            link: None,
            selectable: true,
            source_node_id: None,
            glyphs: (0..10).map(|i| glyph(i as f32 * 5.0)).collect(),
        }];
        reveal(&mut cmds, 0, 0.3, true);
        // progress 0.3 of 10 glyphs: glyphs 0-1 full, 2-4 partial, 5+ hidden.
        let shown: Vec<(usize, u8)> = cmds
            .iter()
            .filter_map(|c| {
                if let SceneCommand::DrawGlyphRun { glyphs, color, .. } = c {
                    Some((glyphs.len(), color.a))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(shown.first(), Some(&(2, 255)), "{shown:?}");
        let visible: usize = shown.iter().map(|(n, _)| n).sum();
        assert_eq!(visible, 5, "{shown:?}");
        assert!(shown.iter().skip(1).all(|&(_, a)| a < 255), "{shown:?}");
    }

    fn series_node(index: usize, label: &str) -> Vec<SceneCommand> {
        vec![
            SceneCommand::BeginNode {
                id: format!("ch#series/{index}/{label}"),
                motion_key: None,
            },
            SceneCommand::StrokeLine {
                x1: 0.0,
                y1: 0.0,
                x2: 10.0,
                y2: 0.0,
                color: Color::srgb(0, 0, 0, 255),
                stroke_width: 1.0,
                stroke_dash: None,
                stroke_gap: None,
                stroke_linecap: None,
            },
            SceneCommand::EndNode,
        ]
    }

    #[test]
    fn series_fade_in_a_layer_and_hide_at_zero() {
        let mut cmds = series_node(0, "a");
        cmds.extend(series_node(1, "b"));
        cmds.extend(series_node(2, "c"));
        let reveals = [
            zenith_motion::SeriesReveal {
                spec: "a".to_owned(),
                alpha: 0.0,
            },
            zenith_motion::SeriesReveal {
                spec: "1".to_owned(),
                alpha: 0.5,
            },
        ];
        fade_series(&mut cmds, 0, "ch", &reveals);
        // Series a is gone, b draws in a half-opacity layer, c is untouched.
        assert_eq!(cmds.len(), 8, "{cmds:?}");
        assert!(matches!(
            cmds[0],
            SceneCommand::PushLayer { opacity, blend_mode: None } if (opacity - 0.5).abs() < 1e-12
        ));
        assert!(matches!(&cmds[1], SceneCommand::BeginNode { id, .. } if id == "ch#series/1/b"));
        assert!(matches!(cmds[3], SceneCommand::EndNode));
        assert!(matches!(cmds[4], SceneCommand::PopLayer));
        assert!(matches!(&cmds[5], SceneCommand::BeginNode { id, .. } if id == "ch#series/2/c"));
    }

    #[test]
    fn a_drawing_dashed_line_keeps_its_dashes() {
        let mut cmds = vec![SceneCommand::StrokeLine {
            x1: 0.0,
            y1: 0.0,
            x2: 100.0,
            y2: 0.0,
            color: Color::srgb(0, 0, 0, 255),
            stroke_width: 2.0,
            stroke_dash: Some(10.0),
            stroke_gap: Some(5.0),
            stroke_linecap: None,
        }];
        reveal(&mut cmds, 0, 0.5, false);
        let SceneCommand::StrokePath { segments, .. } = &cmds[0] else {
            panic!("expected a path: {cmds:?}");
        };
        // 50 px of a 10-on 5-off pattern: dashes 0-10, 15-25, 30-40, 45-50.
        let starts: Vec<f64> = segments
            .iter()
            .filter_map(|s| match *s {
                PathSegment::MoveTo { x, .. } => Some(x),
                _ => None,
            })
            .collect();
        let ends: Vec<f64> = segments
            .iter()
            .filter_map(|s| match *s {
                PathSegment::LineTo { x, .. } => Some(x),
                _ => None,
            })
            .collect();
        assert_eq!(starts, vec![0.0, 15.0, 30.0, 45.0]);
        assert_eq!(ends, vec![10.0, 25.0, 40.0, 50.0]);
    }
}
