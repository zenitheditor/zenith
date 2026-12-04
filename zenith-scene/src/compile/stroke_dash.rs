//! Dash patterns for strokes that `draw` trims.
//!
//! A trimmed stroke becomes a `StrokePath`, which carries no dash. The dash
//! is cut into the path here instead, with the raster backend's rules.

use super::motion_reveal::{CUBIC_STEPS, cubic_at, dist};
use crate::ir::PathSegment;

/// The `(dash, gap)` pattern of a dashed shape stroke, as the raster backend
/// reads it: no pattern when `dash` is absent or not positive, or when the gap
/// is zero. A missing gap equals the dash.
pub(super) fn dash_pattern(dash: Option<f64>, gap: Option<f64>) -> Option<(f64, f64)> {
    let on = dash.filter(|d| *d > 0.0)?;
    let off = gap.unwrap_or(on).max(0.0);
    (off > 0.0).then_some((on, off))
}

/// `segments` cut into dashes of `on` px separated by `off` px. The pattern
/// restarts at each subpath, as the renderer's dash does, so a trimmed dashed
/// stroke shows the same dashes as the whole stroke. Curves are flattened.
pub(super) fn dash_segments(segments: &[PathSegment], on: f64, off: f64) -> Vec<PathSegment> {
    let mut dasher = Dasher {
        on,
        period: on + off,
        phase: 0.0,
        drawing: false,
        out: Vec::new(),
    };
    let mut pen = (0.0, 0.0);
    let mut home = pen;
    for seg in segments {
        match *seg {
            PathSegment::MoveTo { x, y } => {
                pen = (x, y);
                home = pen;
                dasher.phase = 0.0;
                dasher.drawing = false;
            }
            PathSegment::LineTo { x, y } => {
                dasher.line(pen, (x, y));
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
                let p = [pen, (x1, y1), (x2, y2), (x, y)];
                let mut prev = pen;
                for i in 1..=CUBIC_STEPS {
                    let pt = cubic_at(p, i as f64 / CUBIC_STEPS as f64);
                    dasher.line(prev, pt);
                    prev = pt;
                }
                pen = (x, y);
            }
            PathSegment::Close => {
                dasher.line(pen, home);
                pen = home;
            }
        }
    }
    dasher.out
}

/// Walks lines through a dash pattern, emitting the "on" stretches.
struct Dasher {
    on: f64,
    period: f64,
    /// Distance into the current period.
    phase: f64,
    /// Whether `out` ends in an open dash at the walk position.
    drawing: bool,
    out: Vec<PathSegment>,
}

impl Dasher {
    fn line(&mut self, a: (f64, f64), b: (f64, f64)) {
        let len = dist(a, b);
        if len <= 0.0 {
            return;
        }
        let at = |d: f64| {
            let t = d / len;
            (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
        };
        let mut done = 0.0;
        while done < len {
            let lit = self.phase < self.on;
            let state_left = if lit {
                self.on - self.phase
            } else {
                self.period - self.phase
            };
            let step = state_left.min(len - done);
            let next = done + step;
            if lit {
                if !self.drawing {
                    let (x, y) = at(done);
                    self.out.push(PathSegment::MoveTo { x, y });
                    self.drawing = true;
                }
                let (x, y) = at(next);
                self.out.push(PathSegment::LineTo { x, y });
            }
            self.phase += step;
            if lit && self.phase >= self.on {
                self.drawing = false;
            }
            if self.phase >= self.period {
                self.phase = 0.0;
            }
            done = next;
        }
    }
}
