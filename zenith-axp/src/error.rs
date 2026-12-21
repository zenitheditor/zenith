//! Error types for the in-process Zenith AXP host crate.

use thiserror::Error;
use zenith_core::ParseError;
use zenith_pipeline::PipelineError;
use zenith_session::SessionError;
use zenith_tx::TxError;

/// Errors returned by [`crate::ZenithSessionEngine`], [`crate::ZenithAxpHost`], and
/// [`crate::build_loopback_router`].
#[derive(Debug, Error)]
pub enum ZenithAxpError {
    /// Underlying AXP runtime or protocol error.
    #[error(transparent)]
    Axp(#[from] axp_core::Error),

    /// Underlying `axp-studio` error.
    #[error("{0}")]
    Studio(axp_studio::Error),

    /// Optimistic revision check failed.
    #[error("revision conflict: expected rev-{expected}, actual rev-{actual}")]
    RevisionConflict {
        /// Expected monotonic revision.
        expected: u64,
        /// Current authoritative revision.
        actual: u64,
    },

    /// Operation was cancelled.
    #[error("operation cancelled")]
    Cancelled,

    /// Invalid input or parameter value.
    #[error("invalid input: {0}")]
    InvalidInput(String),

    /// Referenced artifact could not be found.
    #[error("artifact not found: {0}")]
    ArtifactNotFound(String),

    /// Filesystem or path confinement error.
    #[error("filesystem error: {0}")]
    Filesystem(String),

    /// Error from the Zenith pipeline (`validate`, `compile`, `render`, `perceive`).
    #[error("{message}")]
    Pipeline {
        /// Human-readable diagnostic summary.
        message: String,
        /// Recommended exit code (`1` validation, `2` operational).
        exit_code: u8,
    },

    /// Error from the Zenith session store.
    #[error("session error: {0}")]
    Session(String),

    /// Error from the Zenith transaction engine.
    #[error("transaction error: {0}")]
    Tx(String),

    /// Error parsing a `.zen` document.
    #[error("parse error: {0}")]
    Parse(String),

    /// Blocking task join failure.
    #[error("worker task failed: {0}")]
    TaskJoin(String),

    /// Serialization failure.
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}

impl ZenithAxpError {
    /// Converts this error into an [`axp_core::Error`] suitable for in-process capability handlers.
    #[must_use]
    pub fn into_axp_error(self) -> axp_core::Error {
        match self {
            Self::Axp(err) => err,
            Self::Studio(err) => err.into_axp_error(),
            Self::RevisionConflict { expected, actual } => axp_core::Error::RevisionConflict {
                expected: format!("rev-{expected}"),
                current: Some(format!("rev-{actual}")),
            },
            Self::Cancelled => axp_core::Error::JobCancelled,
            Self::InvalidInput(reason) => axp_core::Error::InvalidParams { reason },
            other => axp_core::Error::JobSpawn {
                reason: other.to_string(),
            },
        }
    }
}

impl From<axp_studio::Error> for ZenithAxpError {
    fn from(err: axp_studio::Error) -> Self {
        match err {
            axp_studio::Error::Axp(inner) => Self::Axp(inner),
            axp_studio::Error::InvalidInput(msg) => Self::InvalidInput(msg),
            axp_studio::Error::ArtifactNotFound(msg) => Self::ArtifactNotFound(msg),
            axp_studio::Error::Filesystem(msg) => Self::Filesystem(msg),
            axp_studio::Error::Cancelled => Self::Cancelled,
            other => Self::Studio(other),
        }
    }
}

impl From<PipelineError> for ZenithAxpError {
    fn from(err: PipelineError) -> Self {
        Self::Pipeline {
            message: err.message,
            exit_code: err.exit_code,
        }
    }
}

impl From<SessionError> for ZenithAxpError {
    fn from(err: SessionError) -> Self {
        Self::Session(err.message)
    }
}

impl From<TxError> for ZenithAxpError {
    fn from(err: TxError) -> Self {
        Self::Tx(err.to_string())
    }
}

impl From<ParseError> for ZenithAxpError {
    fn from(err: ParseError) -> Self {
        Self::Parse(err.message)
    }
}

impl From<tokio::task::JoinError> for ZenithAxpError {
    fn from(err: tokio::task::JoinError) -> Self {
        Self::TaskJoin(err.to_string())
    }
}
