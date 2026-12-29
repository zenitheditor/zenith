//! Shared render time/memory limit enforcement for pipeline entry points.

use std::collections::BTreeMap;
use std::time::Duration;

use zenith_core::{BudgetTrip, RenderBudget};
use zenith_render::RenderError;
use zenith_scene::Scene;

use super::options::RenderLimits;
use crate::error::PipelineError;
use crate::host::Host;
use crate::io::Clock;

/// Tracks the start time and configured [`RenderLimits`] for one pipeline call.
///
/// Construct with [`LimitWatch::start`] before doing any work. It rejects a
/// configured `timeout` when the host supplies no [`Clock`] (`render.clock_missing`).
pub(crate) struct LimitWatch<'a> {
    limits: RenderLimits,
    clock: Option<&'a dyn Clock>,
    start: Option<Duration>,
}

impl<'a> LimitWatch<'a> {
    /// Validate that a configured timeout has a host clock and read the start time once.
    pub(crate) fn start(host: Host<'a>, limits: RenderLimits) -> Result<Self, PipelineError> {
        if let Some(timeout) = limits.timeout
            && host.clock.is_none()
        {
            return Err(PipelineError::new(
                "render.clock_missing",
                format!(
                    "render timeout={}ms requires a host clock",
                    timeout.as_millis()
                ),
                2,
            ));
        }
        let start = if limits.timeout.is_some() {
            host.clock.map(Clock::now)
        } else {
            None
        };
        Ok(Self {
            limits,
            clock: host.clock,
            start,
        })
    }

    /// Returns `true` when the elapsed time strictly exceeds `limits.timeout`.
    pub(crate) fn is_expired(&self) -> bool {
        match (self.clock, self.start, self.limits.timeout) {
            (Some(clock), Some(start), Some(timeout)) => {
                clock.now().saturating_sub(start) > timeout
            }
            _ => false,
        }
    }

    /// Build a [`RenderBudget`] wired to `stop` (which should call [`Self::is_expired`])
    /// and `self.limits.max_memory_bytes`.
    pub(crate) fn make_budget<'b>(&self, stop: &'b (dyn Fn() -> bool + Sync)) -> RenderBudget<'b> {
        let stop_ref = self.limits.timeout.is_some().then_some(stop);
        RenderBudget::new(stop_ref, self.limits.max_memory_bytes)
    }

    /// Enforce `max_pages` as soon as the page count is known, before compiling.
    pub(crate) fn check_pages(&self, page_count: usize) -> Result<(), PipelineError> {
        self.limits.check_pages(page_count)
    }

    /// Return `render.limit_exceeded` if `budget` has tripped or time just expired.
    pub(crate) fn check_budget(&self, budget: &RenderBudget<'_>) -> Result<(), PipelineError> {
        if !budget.proceed() {
            let trip = budget.tripped().unwrap_or(BudgetTrip::Time);
            return Err(self.limit_error(trip));
        }
        Ok(())
    }

    /// Charge `w * h * 4` bytes for every raster asset dimension before output decoding.
    pub(crate) fn charge_image_sizes(
        &self,
        budget: &RenderBudget<'_>,
        image_sizes: &BTreeMap<String, (f64, f64)>,
    ) -> Result<(), PipelineError> {
        for &(w, h) in image_sizes.values() {
            if !budget.proceed() {
                return Err(self.limit_error(budget.tripped().unwrap_or(BudgetTrip::Time)));
            }
            if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 {
                let bytes = (w.ceil() as u64)
                    .saturating_mul(h.ceil() as u64)
                    .saturating_mul(4);
                if !budget.charge(bytes) {
                    return Err(self.limit_error(budget.tripped().unwrap_or(BudgetTrip::Memory)));
                }
            }
        }
        Ok(())
    }

    /// Charge the deterministic retained estimate of `scene`.
    pub(crate) fn charge_scene(
        &self,
        budget: &RenderBudget<'_>,
        scene: &Scene,
    ) -> Result<(), PipelineError> {
        if !budget.charge(scene.estimated_bytes()) {
            return Err(self.limit_error(budget.tripped().unwrap_or(BudgetTrip::Memory)));
        }
        Ok(())
    }

    /// Charge retained output bytes (PDF, PNG, SVG, HTML, email).
    pub(crate) fn charge_output(
        &self,
        budget: &RenderBudget<'_>,
        byte_len: usize,
    ) -> Result<(), PipelineError> {
        if !budget.charge(byte_len as u64) {
            return Err(self.limit_error(budget.tripped().unwrap_or(BudgetTrip::Memory)));
        }
        Ok(())
    }

    /// Check `admits(w * h * 4)` for a temporary surface without retaining the charge.
    pub(crate) fn admits_surface(
        &self,
        budget: &RenderBudget<'_>,
        width: u32,
        height: u32,
    ) -> Result<(), PipelineError> {
        let bytes = u64::from(width)
            .saturating_mul(u64::from(height))
            .saturating_mul(4);
        if !budget.proceed() || !budget.admits(bytes) {
            return Err(self.limit_error(budget.tripped().unwrap_or(BudgetTrip::Memory)));
        }
        Ok(())
    }

    /// Convert a backend [`RenderError`] to `render.limit_exceeded` when the budget tripped.
    pub(crate) fn map_render_error(
        &self,
        budget: &RenderBudget<'_>,
        err: RenderError,
        fallback_code: &str,
        context: &str,
    ) -> PipelineError {
        if err.is_budget_exceeded() || budget.tripped().is_some() {
            return self.limit_error(budget.tripped().unwrap_or(BudgetTrip::Time));
        }
        PipelineError::new(fallback_code, format!("{context}{err}"), 2)
    }

    /// Build the canonical `render.limit_exceeded` error naming only the limit field and value.
    pub(crate) fn limit_error(&self, trip: BudgetTrip) -> PipelineError {
        let msg = match trip {
            BudgetTrip::Time => format!(
                "render limit exceeded: timeout={}ms",
                self.limits.timeout.map_or(0, |t| t.as_millis())
            ),
            BudgetTrip::Memory => format!(
                "render limit exceeded: max_memory_bytes={}",
                self.limits.max_memory_bytes.unwrap_or(0)
            ),
        };
        PipelineError::new("render.limit_exceeded", msg, 2)
    }
}
