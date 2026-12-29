//! Cooperative, sticky, thread-safe time and memory budget for one render.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

const TRIP_NONE: u8 = 0;
const TRIP_TIME: u8 = 1;
const TRIP_MEMORY: u8 = 2;

/// Why a [`RenderBudget`] tripped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BudgetTrip {
    /// The host stop signal reported that the time budget expired.
    Time,
    /// Retained plus requested bytes exceeded the configured memory cap.
    Memory,
}

/// Sticky, thread-safe cooperative budget shared across one render call.
///
/// The first trip wins and never changes. With neither a stop signal nor a
/// byte cap configured, checks are cheap no-ops.
pub struct RenderBudget<'a> {
    stop: Option<&'a (dyn Fn() -> bool + Sync)>,
    max_bytes: Option<u64>,
    charged_bytes: AtomicU64,
    trip: AtomicU8,
}

impl<'a> RenderBudget<'a> {
    /// A budget with no stop signal and no memory cap.
    #[must_use]
    pub const fn unlimited() -> Self {
        Self::new(None, None)
    }

    /// Creates a budget with an optional stop signal and an optional byte cap.
    #[must_use]
    pub const fn new(stop: Option<&'a (dyn Fn() -> bool + Sync)>, max_bytes: Option<u64>) -> Self {
        Self {
            stop,
            max_bytes,
            charged_bytes: AtomicU64::new(0),
            trip: AtomicU8::new(TRIP_NONE),
        }
    }

    /// Returns `true` while the budget has not tripped and the stop signal
    /// (if any) does not request stopping.
    #[inline]
    #[must_use]
    pub fn proceed(&self) -> bool {
        if self.trip.load(Ordering::Acquire) != TRIP_NONE {
            return false;
        }
        if let Some(stop) = self.stop
            && stop()
        {
            self.trip_with(BudgetTrip::Time);
            return false;
        }
        true
    }

    /// Adds `bytes` of retained memory (saturating) and trips
    /// [`BudgetTrip::Memory`] when the total exceeds the cap.
    ///
    /// Returns `false` once tripped. Exact equality with the cap is allowed.
    #[inline]
    #[must_use]
    pub fn charge(&self, bytes: u64) -> bool {
        if self.trip.load(Ordering::Acquire) != TRIP_NONE {
            return false;
        }
        let Some(max) = self.max_bytes else {
            return true;
        };
        let prev = self
            .charged_bytes
            .try_update(Ordering::AcqRel, Ordering::Acquire, |cur| {
                Some(cur.saturating_add(bytes))
            });
        let new_total = match prev {
            Ok(p) | Err(p) => p.saturating_add(bytes),
        };
        if new_total > max {
            self.trip_with(BudgetTrip::Memory);
            return false;
        }
        self.trip.load(Ordering::Acquire) == TRIP_NONE
    }

    /// Checks whether a temporary allocation of `bytes` fits within the cap on
    /// top of retained bytes, without keeping the charge.
    ///
    /// Trips [`BudgetTrip::Memory`] when the sum exceeds the cap. Returns
    /// `false` once tripped. Exact equality with the cap is allowed.
    #[inline]
    #[must_use]
    pub fn admits(&self, bytes: u64) -> bool {
        if self.trip.load(Ordering::Acquire) != TRIP_NONE {
            return false;
        }
        let Some(max) = self.max_bytes else {
            return true;
        };
        let current = self.charged_bytes.load(Ordering::Acquire);
        if current.saturating_add(bytes) > max {
            self.trip_with(BudgetTrip::Memory);
            return false;
        }
        self.trip.load(Ordering::Acquire) == TRIP_NONE
    }

    /// Returns the first reason the budget tripped, if it has tripped.
    #[inline]
    #[must_use]
    pub fn tripped(&self) -> Option<BudgetTrip> {
        match self.trip.load(Ordering::Acquire) {
            TRIP_TIME => Some(BudgetTrip::Time),
            TRIP_MEMORY => Some(BudgetTrip::Memory),
            _ => None,
        }
    }

    /// Returns the total retained bytes charged so far (saturating at `u64::MAX`).
    #[inline]
    #[must_use]
    pub fn charged_bytes(&self) -> u64 {
        self.charged_bytes.load(Ordering::Acquire)
    }

    /// Returns the configured memory cap in bytes, if any.
    #[inline]
    #[must_use]
    pub const fn max_bytes(&self) -> Option<u64> {
        self.max_bytes
    }
    fn trip_with(&self, reason: BudgetTrip) {
        let code = match reason {
            BudgetTrip::Time => TRIP_TIME,
            BudgetTrip::Memory => TRIP_MEMORY,
        };
        let _ = self
            .trip
            .compare_exchange(TRIP_NONE, code, Ordering::AcqRel, Ordering::Acquire);
    }
}

impl Default for RenderBudget<'_> {
    fn default() -> Self {
        Self::unlimited()
    }
}

impl std::fmt::Debug for RenderBudget<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RenderBudget")
            .field("has_stop", &self.stop.is_some())
            .field("max_bytes", &self.max_bytes)
            .field("charged_bytes", &self.charged_bytes.load(Ordering::Acquire))
            .field("tripped", &self.tripped())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::thread;

    #[test]
    fn unlimited_never_trips() {
        let budget = RenderBudget::unlimited();
        assert!(budget.proceed());
        assert!(budget.charge(u64::MAX));
        assert!(budget.admits(u64::MAX));
        assert_eq!(budget.tripped(), None);
        assert_eq!(budget.charged_bytes(), 0);
    }

    #[test]
    fn exact_cap_allowed_one_more_trips() {
        let budget = RenderBudget::new(None, Some(100));
        assert!(budget.admits(100));
        assert_eq!(budget.tripped(), None);
        assert!(budget.charge(60));
        assert!(budget.admits(40));
        assert_eq!(budget.tripped(), None);
        assert!(budget.charge(40));
        assert_eq!(budget.charged_bytes(), 100);
        assert_eq!(budget.tripped(), None);
        assert!(!budget.admits(1));
        assert_eq!(budget.tripped(), Some(BudgetTrip::Memory));
        assert!(!budget.proceed());
        assert!(!budget.charge(0));
    }

    #[test]
    fn admits_does_not_retain_charge() {
        let budget = RenderBudget::new(None, Some(10));
        assert!(budget.admits(8));
        assert_eq!(budget.charged_bytes(), 0);
        assert!(budget.admits(8));
        assert!(budget.charge(5));
        assert!(budget.admits(5));
        assert!(!budget.admits(6));
        assert_eq!(budget.tripped(), Some(BudgetTrip::Memory));
    }

    #[test]
    fn charge_saturates_without_wrapping() {
        let budget = RenderBudget::new(None, Some(u64::MAX - 1));
        assert!(budget.charge(u64::MAX - 1));
        assert_eq!(budget.charged_bytes(), u64::MAX - 1);
        assert!(!budget.charge(10));
        assert_eq!(budget.charged_bytes(), u64::MAX);
        assert_eq!(budget.tripped(), Some(BudgetTrip::Memory));

        let big = RenderBudget::new(None, Some(u64::MAX));
        assert!(big.charge(u64::MAX));
        assert!(big.admits(10));
        assert_eq!(big.tripped(), None);
    }

    #[test]
    fn first_trip_wins_and_is_sticky() {
        let flag = AtomicBool::new(true);
        let stop = || flag.load(Ordering::SeqCst);
        let budget = RenderBudget::new(Some(&stop), Some(10));
        assert!(!budget.proceed());
        assert_eq!(budget.tripped(), Some(BudgetTrip::Time));
        flag.store(false, Ordering::SeqCst);
        assert!(!budget.proceed());
        assert!(!budget.charge(20));
        assert!(!budget.admits(20));
        assert_eq!(budget.tripped(), Some(BudgetTrip::Time));

        let mem_first = RenderBudget::new(Some(&stop), Some(10));
        assert!(!mem_first.charge(11));
        assert_eq!(mem_first.tripped(), Some(BudgetTrip::Memory));
        flag.store(true, Ordering::SeqCst);
        assert!(!mem_first.proceed());
        assert_eq!(mem_first.tripped(), Some(BudgetTrip::Memory));
    }

    #[test]
    fn stop_signal_trips_time() {
        let flag = AtomicBool::new(false);
        let stop = || flag.load(Ordering::SeqCst);
        let budget = RenderBudget::new(Some(&stop), None);
        assert!(budget.proceed());
        flag.store(true, Ordering::SeqCst);
        assert!(!budget.proceed());
        assert_eq!(budget.tripped(), Some(BudgetTrip::Time));
        assert!(!budget.charge(1));
        assert!(!budget.admits(1));
    }

    #[test]
    fn multithreaded_charging_trips_deterministically() {
        let budget = RenderBudget::new(None, Some(1_000));
        thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    for _ in 0..100 {
                        let _ = budget.charge(5);
                    }
                });
            }
        });
        assert_eq!(budget.tripped(), Some(BudgetTrip::Memory));
        assert!(budget.charged_bytes() > 1_000);
    }

    #[test]
    fn multithreaded_under_cap_never_trips() {
        let budget = RenderBudget::new(None, Some(8 * 100 * 5));
        thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    for _ in 0..100 {
                        assert!(budget.charge(5));
                    }
                });
            }
        });
        assert_eq!(budget.charged_bytes(), 4_000);
        assert_eq!(budget.tripped(), None);
    }
}
