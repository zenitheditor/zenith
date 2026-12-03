use std::fmt;

use crate::math;

/// Error returned by deterministic motion timing evaluators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionError {
    InvalidSpringParams,
    InvalidCubicBezier,
    InvalidTime,
    InvalidTolerance,
    InvalidMaxPoints,
}

impl fmt::Display for MotionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MotionError::InvalidSpringParams => f.write_str(
                "spring stiffness, damping, and mass must be finite and positive, and velocity must be finite",
            ),
            MotionError::InvalidCubicBezier => f.write_str(
                "cubic-bezier control points must be finite with x1 and x2 in [0.0, 1.0]",
            ),
            MotionError::InvalidTime => f.write_str("time must be finite and non-negative"),
            MotionError::InvalidTolerance => f.write_str("tolerance must be finite and positive"),
            MotionError::InvalidMaxPoints => f.write_str("max_points must be at least 2"),
        }
    }
}

impl std::error::Error for MotionError {}

/// Physical parameters for a damped harmonic oscillator moving from `0.0` to `1.0`.
///
/// Governs `m * x'' + c * x' + k * (x - 1) = 0` with `x(0) = 0` and `x'(0) = velocity`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringParams {
    /// Spring stiffness `k > 0`.
    pub stiffness: f64,
    /// Damping coefficient `c > 0` (undamped `c == 0` is rejected because it never settles).
    pub damping: f64,
    /// Mass `m > 0`.
    pub mass: f64,
    /// Initial velocity `v0` in normalized units per second.
    pub velocity: f64,
}

impl SpringParams {
    /// Create spring parameters with zero initial velocity.
    #[must_use]
    pub const fn new(stiffness: f64, damping: f64, mass: f64) -> Self {
        Self {
            stiffness,
            damping,
            mass,
            velocity: 0.0,
        }
    }

    /// Return these parameters with an explicit initial velocity.
    #[must_use]
    pub const fn with_velocity(mut self, velocity: f64) -> Self {
        self.velocity = velocity;
        self
    }

    /// Validate that `stiffness`, `damping`, `mass` are finite and positive, and `velocity` is finite.
    pub fn validate(self) -> Result<(), MotionError> {
        if !self.stiffness.is_finite()
            || !self.damping.is_finite()
            || !self.mass.is_finite()
            || !self.velocity.is_finite()
            || self.stiffness <= 0.0
            || self.damping <= 0.0
            || self.mass <= 0.0
        {
            return Err(MotionError::InvalidSpringParams);
        }
        Ok(())
    }

    /// Natural angular frequency `omega_0 = sqrt(k / m)`.
    pub fn angular_frequency(self) -> Result<f64, MotionError> {
        self.validate()?;
        Ok((self.stiffness / self.mass).sqrt())
    }

    /// Damping ratio `zeta = c / (2 * sqrt(k * m))`.
    pub fn damping_ratio(self) -> Result<f64, MotionError> {
        self.validate()?;
        Ok(self.damping / (2.0 * (self.stiffness * self.mass).sqrt()))
    }
}

/// Instantaneous position and velocity of an analytical spring at time `t_sec`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringState {
    pub position: f64,
    pub velocity: f64,
}

/// Evaluate `sin(u) / u` with a 3-term Taylor series for `|u| < 1e-3`.
#[inline]
fn sinc(u: f64) -> f64 {
    if u.abs() < 1e-3 {
        let u2 = u * u;
        1.0 - u2 / 6.0 + (u2 * u2) / 120.0
    } else {
        math::sin(u) / u
    }
}

/// Evaluate exact spring position and velocity at `t_sec >= 0.0` using closed-form ODE solutions.
///
/// Uses cancellation-free `sinc`/`sinhc` Taylor branches around `|zeta - 1| < 1e-3`
/// and negative-exponent forms for large overdamped times to prevent overflow.
pub fn eval_spring_state(params: SpringParams, t_sec: f64) -> Result<SpringState, MotionError> {
    params.validate()?;
    if !t_sec.is_finite() || t_sec < 0.0 {
        return Err(MotionError::InvalidTime);
    }
    if t_sec == 0.0 {
        return Ok(SpringState {
            position: 0.0,
            velocity: params.velocity,
        });
    }

    let sqrt_k = params.stiffness.sqrt();
    let sqrt_m = params.mass.sqrt();
    let omega0 = sqrt_k / sqrt_m;
    let zeta = params.damping / (2.0 * sqrt_k * sqrt_m);
    let y0 = -1.0;
    let v0 = params.velocity;
    let b = v0 + zeta * omega0 * y0;
    let dv_coeff = zeta * omega0 * v0 + omega0 * omega0 * y0;

    let (y, dy) = if zeta < 1.0 {
        if zeta * omega0 * t_sec > 750.0 {
            (0.0, 0.0)
        } else {
            let omega_d = omega0 * ((1.0 - zeta) * (1.0 + zeta)).sqrt();
            let u = omega_d * t_sec;
            let decay = math::exp(-zeta * omega0 * t_sec);
            let c = math::cos(u);
            let t_sinc = t_sec * sinc(u);
            let y = decay * (y0 * c + b * t_sinc);
            let dy = decay * (v0 * c - dv_coeff * t_sinc);
            (y, dy)
        }
    } else if zeta > 1.0 {
        let s = ((zeta - 1.0) * (zeta + 1.0)).sqrt();
        let omega_h = omega0 * s;
        let u = omega_h * t_sec;
        if u < 1e-3 {
            if zeta * omega0 * t_sec > 750.0 {
                (0.0, 0.0)
            } else {
                let u2 = u * u;
                let cosh_u = 1.0 + u2 * 0.5 + (u2 * u2) / 24.0;
                let sinhc_u = 1.0 + u2 / 6.0 + (u2 * u2) / 120.0;
                let decay = math::exp(-zeta * omega0 * t_sec);
                let y = decay * (y0 * cosh_u + b * t_sec * sinhc_u);
                let dy = decay * (v0 * cosh_u - dv_coeff * t_sec * sinhc_u);
                (y, dy)
            }
        } else {
            // Both roots are strictly negative; compute r2 via rationalized form
            // to avoid catastrophic cancellation when zeta >> 1.
            let r1 = -omega0 * (zeta + s);
            let r2 = -omega0 / (zeta + s);
            if r2 * t_sec < -750.0 {
                (0.0, 0.0)
            } else {
                let e1 = math::exp(r1 * t_sec);
                let e2 = math::exp(r2 * t_sec);
                let decay_cosh = 0.5 * (e1 + e2);
                let decay_t_sinhc = 0.5 * (e2 - e1) / omega_h;
                let y = y0 * decay_cosh + b * decay_t_sinhc;
                let dy = v0 * decay_cosh - dv_coeff * decay_t_sinhc;
                (y, dy)
            }
        }
    } else if omega0 * t_sec > 750.0 {
        (0.0, 0.0)
    } else {
        let decay = math::exp(-omega0 * t_sec);
        let y = decay * (y0 + b * t_sec);
        let dy = decay * (v0 - dv_coeff * t_sec);
        (y, dy)
    };

    Ok(SpringState {
        position: 1.0 + y,
        velocity: dy,
    })
}

/// Evaluate exact spring position at `t_sec >= 0.0`.
pub fn eval_spring(params: SpringParams, t_sec: f64) -> Result<f64, MotionError> {
    Ok(eval_spring_state(params, t_sec)?.position)
}

/// Compute the settling time `t_settle` using the strictly monotone Lyapunov
/// energy invariant `E(t) = (x(t) - 1)^2 + (x'(t) / omega_0)^2 < epsilon^2`.
///
/// Since `dE/dt = -4 * zeta * omega_0 * (x'/omega_0)^2 <= 0` for all `zeta > 0`,
/// `E(t) < epsilon^2` is strictly monotone in `t`, guarantees both
/// `|x(t') - 1| < epsilon` and `|x'(t')| / omega_0 < epsilon` for all
/// `t' >= t_settle`, and converges in `O(1)` 60-step bisection without hanging
/// on lightly damped springs.
pub fn spring_settling_time(params: SpringParams, epsilon: f64) -> Result<f64, MotionError> {
    params.validate()?;
    if !epsilon.is_finite() || epsilon <= 0.0 {
        return Err(MotionError::InvalidTolerance);
    }

    let sqrt_k = params.stiffness.sqrt();
    let sqrt_m = params.mass.sqrt();
    let omega0 = sqrt_k / sqrt_m;
    let zeta = params.damping / (2.0 * sqrt_k * sqrt_m);
    let eps2 = epsilon * epsilon;

    let is_settled = |t: f64| -> Result<bool, MotionError> {
        let st = eval_spring_state(params, t)?;
        let y = st.position - 1.0;
        let w = st.velocity / omega0;
        Ok(y * y + w * w < eps2)
    };

    if is_settled(0.0)? {
        return Ok(0.0);
    }

    let slow_rate = if zeta <= 1.0 {
        zeta * omega0
    } else {
        omega0 / (zeta + ((zeta - 1.0) * (zeta + 1.0)).sqrt())
    };

    let vel_term = math::ln(1.0 + params.velocity.abs() / omega0);
    let mut t_hi = ((math::ln(4.0 / epsilon) + vel_term + 4.0) / slow_rate).max(1e-3);

    for _ in 0..64 {
        if is_settled(t_hi)? {
            break;
        }
        t_hi *= 2.0;
        if !t_hi.is_finite() {
            return Err(MotionError::InvalidSpringParams);
        }
    }

    let mut lo = 0.0;
    let mut hi = t_hi;
    for _ in 0..60 {
        let mid = 0.5 * (lo + hi);
        if is_settled(mid)? {
            hi = mid;
        } else {
            lo = mid;
        }
    }

    Ok(hi)
}

/// CSS-compatible cubic-bezier timing curve `(0, 0) -> (x1, y1) -> (x2, y2) -> (1, 1)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CubicBezierEasing {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

impl CubicBezierEasing {
    /// Construct and validate a cubic-bezier easing curve.
    pub fn new(x1: f64, y1: f64, x2: f64, y2: f64) -> Result<Self, MotionError> {
        if !x1.is_finite()
            || !y1.is_finite()
            || !x2.is_finite()
            || !y2.is_finite()
            || !(0.0..=1.0).contains(&x1)
            || !(0.0..=1.0).contains(&x2)
        {
            return Err(MotionError::InvalidCubicBezier);
        }
        Ok(Self { x1, y1, x2, y2 })
    }

    /// Evaluate `y` at normalized time `t` in `[0.0, 1.0]`.
    pub fn eval(self, t: f64) -> Result<f64, MotionError> {
        if !t.is_finite() || !(0.0..=1.0).contains(&t) {
            return Err(MotionError::InvalidTime);
        }
        if t == 0.0 {
            return Ok(0.0);
        }
        if t == 1.0 {
            return Ok(1.0);
        }

        let u = solve_cubic_x(self.x1, self.x2, t);
        Ok(eval_cubic_1d(self.y1, self.y2, u))
    }
}

#[inline]
fn eval_cubic_1d(p1: f64, p2: f64, u: f64) -> f64 {
    let ax = 3.0 * p1 - 3.0 * p2 + 1.0;
    let bx = 3.0 * p2 - 6.0 * p1;
    let cx = 3.0 * p1;
    ((ax * u + bx) * u + cx) * u
}

#[inline]
fn eval_cubic_1d_deriv(p1: f64, p2: f64, u: f64) -> f64 {
    let ax = 3.0 * p1 - 3.0 * p2 + 1.0;
    let bx = 3.0 * p2 - 6.0 * p1;
    let cx = 3.0 * p1;
    (3.0 * ax * u + 2.0 * bx) * u + cx
}

fn solve_cubic_x(x1: f64, x2: f64, target_x: f64) -> f64 {
    let mut lo = 0.0;
    let mut hi = 1.0;
    let mut u = target_x;

    for _ in 0..8 {
        let x = eval_cubic_1d(x1, x2, u) - target_x;
        let dx = eval_cubic_1d_deriv(x1, x2, u);
        if x.abs() <= 1e-14 && x.abs() <= 1e-12 * dx.abs() {
            return u;
        }
        if x < 0.0 {
            lo = u;
        } else {
            hi = u;
        }
        if dx.abs() < 1e-9 {
            break;
        }
        let next = u - x / dx;
        if next <= lo || next >= hi {
            u = 0.5 * (lo + hi);
        } else {
            u = next;
        }
    }

    for _ in 0..56 {
        if (hi - lo) < 1e-12 {
            return 0.5 * (lo + hi);
        }
        let x = eval_cubic_1d(x1, x2, u) - target_x;
        if x < 0.0 {
            lo = u;
        } else {
            hi = u;
        }
        u = 0.5 * (lo + hi);
    }

    u
}

/// Sample a normalized curve `eval(t)` on `[0.0, 1.0]` into adaptive piecewise-linear
/// `(t, value)` control points suitable for CSS `linear(...)`.
///
/// Seeds a uniform base grid so oscillatory curves do not miss lobes, then subdivides
/// intervals with highest midpoint/quarter-point error until all intervals satisfy
/// `max_error` or `max_points` is reached.
pub fn bake_css_linear(
    eval: impl Fn(f64) -> f64,
    max_error: f64,
    max_points: usize,
) -> Result<Vec<(f64, f64)>, MotionError> {
    if !max_error.is_finite() || max_error <= 0.0 {
        return Err(MotionError::InvalidTolerance);
    }
    if max_points < 2 {
        return Err(MotionError::InvalidMaxPoints);
    }

    let seed_segments = 16usize.min(max_points - 1);
    let mut points = Vec::with_capacity(max_points.min(128));
    for i in 0..=seed_segments {
        let t = i as f64 / seed_segments as f64;
        let v = eval(t);
        if !v.is_finite() {
            return Err(MotionError::InvalidTime);
        }
        points.push((t, v));
    }

    while points.len() < max_points {
        let mut worst_idx: Option<usize> = None;
        let mut worst_err = max_error;
        let mut worst_t = 0.0;
        let mut worst_v = 0.0;

        for (idx, pair) in points.windows(2).enumerate() {
            let [(t0, v0), (t1, v1)] = *pair else {
                continue;
            };
            for frac in [0.25, 0.5, 0.75] {
                let tm = t0 + (t1 - t0) * frac;
                let vm = eval(tm);
                if !vm.is_finite() {
                    return Err(MotionError::InvalidTime);
                }
                let interp = v0 + (v1 - v0) * frac;
                let err = (vm - interp).abs();
                if err > worst_err {
                    worst_err = err;
                    worst_idx = Some(idx);
                    worst_t = tm;
                    worst_v = vm;
                }
            }
        }

        match worst_idx {
            Some(idx) => {
                points.insert(idx + 1, (worst_t, worst_v));
            }
            None => break,
        }
    }

    Ok(points)
}

/// Format `(t, value)` points into a deterministic CSS `linear(...)` timing function string.
#[must_use]
pub fn format_css_linear(points: &[(f64, f64)]) -> String {
    let mut out = String::from("linear(");
    for (idx, &(t, v)) in points.iter().enumerate() {
        if idx > 0 {
            out.push_str(", ");
        }
        let is_endpoint =
            (idx == 0 && t == 0.0) || (idx + 1 == points.len() && (t - 1.0).abs() < 1e-12);
        if is_endpoint {
            out.push_str(&format_fixed(v, 4));
        } else {
            out.push_str(&format_fixed(v, 4));
            out.push(' ');
            out.push_str(&format_fixed(t * 100.0, 2));
            out.push('%');
        }
    }
    out.push(')');
    out
}

fn format_fixed(v: f64, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" || trimmed.is_empty() {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// High-precision RK4 reference integrator for `m * x'' + c * x' + k * (x - 1) = 0`.
    fn rk4_spring(params: SpringParams, t_end: f64, dt: f64) -> SpringState {
        let steps = (t_end / dt).round() as usize;
        let h = t_end / steps as f64;
        let mut x = 0.0;
        let mut v = params.velocity;
        let accel = |pos: f64, vel: f64| -> f64 {
            (-params.damping * vel - params.stiffness * (pos - 1.0)) / params.mass
        };
        for _ in 0..steps {
            let k1x = v;
            let k1v = accel(x, v);
            let k2x = v + 0.5 * h * k1v;
            let k2v = accel(x + 0.5 * h * k1x, v + 0.5 * h * k1v);
            let k3x = v + 0.5 * h * k2v;
            let k3v = accel(x + 0.5 * h * k2x, v + 0.5 * h * k2v);
            let k4x = v + h * k3v;
            let k4v = accel(x + h * k3x, v + h * k3v);
            x += (h / 6.0) * (k1x + 2.0 * k2x + 2.0 * k3x + k4x);
            v += (h / 6.0) * (k1v + 2.0 * k2v + 2.0 * k3v + k4v);
        }
        SpringState {
            position: x,
            velocity: v,
        }
    }

    #[test]
    fn rejects_invalid_spring_params() {
        assert_eq!(
            SpringParams::new(0.0, 10.0, 1.0).validate(),
            Err(MotionError::InvalidSpringParams)
        );
        assert_eq!(
            SpringParams::new(100.0, 0.0, 1.0).validate(),
            Err(MotionError::InvalidSpringParams)
        );
        assert_eq!(
            SpringParams::new(100.0, -5.0, 1.0).validate(),
            Err(MotionError::InvalidSpringParams)
        );
        assert_eq!(
            SpringParams::new(100.0, 10.0, 0.0).validate(),
            Err(MotionError::InvalidSpringParams)
        );
        assert_eq!(
            SpringParams::new(100.0, 10.0, 1.0)
                .with_velocity(f64::NAN)
                .validate(),
            Err(MotionError::InvalidSpringParams)
        );
    }

    #[test]
    fn spring_matches_rk4_across_all_damping_regimes() {
        // Test underdamped, near-critical (-, 0, +), and overdamped regimes with zero and non-zero v0.
        let k: f64 = 256.0;
        let m: f64 = 1.0;
        let c_crit = 2.0 * (k * m).sqrt(); // 32.0
        let zetas = [0.25, 0.6, 0.999999, 1.0, 1.000001, 2.0, 5.0];
        let velocities = [0.0, 4.5, -3.0];

        for &zeta in &zetas {
            for &v0 in &velocities {
                let params = SpringParams::new(k, zeta * c_crit, m).with_velocity(v0);
                for &t in &[0.05, 0.15, 0.4, 1.0] {
                    let analytical = eval_spring_state(params, t).unwrap();
                    let numerical = rk4_spring(params, t, 1e-5);
                    assert!(
                        (analytical.position - numerical.position).abs() < 1e-9,
                        "pos mismatch at zeta={zeta}, v0={v0}, t={t}: {} vs {}",
                        analytical.position,
                        numerical.position
                    );
                    assert!(
                        (analytical.velocity - numerical.velocity).abs() < 1e-8,
                        "vel mismatch at zeta={zeta}, v0={v0}, t={t}: {} vs {}",
                        analytical.velocity,
                        numerical.velocity
                    );
                }
            }
        }
    }

    #[test]
    fn spring_settling_time_stays_settled() {
        let cases = [
            SpringParams::new(260.0, 24.0, 1.0),
            SpringParams::new(180.0, 12.0, 1.0).with_velocity(8.0),
            SpringParams::new(200.0, 80.0, 1.0), // overdamped zeta > 2.8
            SpringParams::new(256.0, 32.0, 1.0), // critically damped
        ];
        let eps = 1e-4;
        for params in cases {
            let t_settle = spring_settling_time(params, eps).unwrap();
            assert!(t_settle > 0.0 && t_settle.is_finite());
            let omega0 = params.angular_frequency().unwrap();
            for mult in [1.0, 1.1, 1.5, 2.0] {
                let st = eval_spring_state(params, t_settle * mult).unwrap();
                assert!((st.position - 1.0).abs() < eps * 1.01);
                assert!((st.velocity.abs() / omega0) < eps * 1.01);
            }
        }
    }

    #[test]
    fn cubic_bezier_matches_linear_and_endpoints() {
        let lin = CubicBezierEasing::new(0.0, 0.0, 1.0, 1.0).unwrap();
        for i in 0..=10 {
            let t = i as f64 / 10.0;
            assert!((lin.eval(t).unwrap() - t).abs() < 1e-11);
        }

        let ease = CubicBezierEasing::new(0.25, 0.1, 0.25, 1.0).unwrap();
        assert_eq!(ease.eval(0.0).unwrap(), 0.0);
        assert_eq!(ease.eval(1.0).unwrap(), 1.0);
        let mid = ease.eval(0.5).unwrap();
        assert!(mid > 0.75 && mid < 0.85);
    }

    #[test]
    fn bake_css_linear_meets_error_bound_for_springs() {
        let params = SpringParams::new(260.0, 20.0, 1.0);
        let t_end = spring_settling_time(params, 1e-4).unwrap();
        let eval = |t: f64| eval_spring(params, t * t_end).unwrap();

        let pts = bake_css_linear(eval, 5e-4, 96).unwrap();
        assert!(pts.len() >= 9 && pts.len() <= 96);

        // Verify piecewise linear interpolation error across 500 dense samples.
        for i in 0..=500 {
            let t = i as f64 / 500.0;
            let exact = eval(t);
            let seg = pts.partition_point(|&(pt, _)| pt < t);
            let approx = if seg == 0 {
                pts[0].1
            } else if seg >= pts.len() {
                pts[pts.len() - 1].1
            } else {
                let (t0, v0) = pts[seg - 1];
                let (t1, v1) = pts[seg];
                let f = (t - t0) / (t1 - t0);
                v0 + (v1 - v0) * f
            };
            assert!(
                (exact - approx).abs() < 6e-4,
                "baked linear error too large at t={t}: exact={exact}, approx={approx}"
            );
        }

        let css = format_css_linear(&pts);
        assert!(css.starts_with("linear(0, "));
        assert!(css.ends_with(')'));
    }
}
