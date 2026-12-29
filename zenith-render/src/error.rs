//! Error type for the render crate.

/// An error produced by the rasterization or encoding pipeline.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderError {
    /// Human-readable description of what went wrong.
    pub message: String,
}

impl RenderError {
    /// Construct a `RenderError` with the given message.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    /// Canonical message returned when a cooperative render budget trips.
    pub const BUDGET_EXCEEDED_MESSAGE: &'static str = "render budget exceeded";

    /// Construct a `RenderError` signaling that a cooperative [`zenith_core::RenderBudget`] tripped.
    #[must_use]
    pub fn budget_exceeded() -> Self {
        Self::new(Self::BUDGET_EXCEEDED_MESSAGE)
    }

    /// Returns `true` when this error came from a tripped cooperative render budget.
    #[must_use]
    pub fn is_budget_exceeded(&self) -> bool {
        self.message == Self::BUDGET_EXCEEDED_MESSAGE
    }
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for RenderError {}
