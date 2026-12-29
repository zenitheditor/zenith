//! Host-supplied monotonic clock for render timeouts.

use std::time::Duration;

/// Monotonic time source supplied by the host.
///
/// The pipeline never reads system clocks directly so every call stays
/// deterministic and wasm-safe.
pub trait Clock: Sync {
    /// Monotonic time elapsed since any fixed origin.
    fn now(&self) -> Duration;
}
