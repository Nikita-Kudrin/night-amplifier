//! Error types for Push-To navigation

use thiserror::Error;

/// Push-To specific errors
#[derive(Debug, Error)]
pub enum PushToError {
    #[error("Configuration error: {0}")]
    ConfigError(String),

    /// The request named nothing the plugin can act on, e.g. no known database type.
    #[error("{0}")]
    InvalidRequest(String),

    /// Push-To is free but closed source: only a build from Community's source lacks it.
    #[error("This build does not include Push-To; the free Night Amplifier download does")]
    PluginRequired,

    #[error("Detection failed: {0}")]
    DetectionFailed(String),

    #[error("Plate solve failed: {0}")]
    SolveFailed(String),

    /// The solve was abandoned on request, not because it could not find the field.
    ///
    /// Kept distinct from [`PushToError::SolveFailed`] because the two demand opposite
    /// responses: a failure means the cached position is stale and the solver should
    /// try again, while a cancel means the user asked it to stop — the cached position
    /// is still the best thing known, and re-solving on the next frame would make the
    /// cancel button do nothing.
    #[error("Plate solve cancelled")]
    Cancelled,

    #[error("Not enough stars for plate solving (found {found}, need {required})")]
    NotEnoughStars { found: usize, required: usize },

    #[error("Frame quality too poor for plate solving: {0}")]
    PoorFrameQuality(String),

    #[error("Target '{0}' not found in catalog")]
    TargetNotFound(String),

    #[error("Database load failed: {0}")]
    DatabaseLoadFailed(String),

    /// One install of a kind at a time: two would download into the same files.
    #[error("An installation is already running")]
    InstallInProgress,

    #[error("Installation failed: {0}")]
    InstallFailed(String),

    #[error("IO error: {0}")]
    IoError(#[from] std::io::Error),
}

impl PushToError {
    /// Whether this says the *frame* was unusable rather than the *sky* unmatchable.
    ///
    /// The two demand opposite responses and were handled identically. A solve ASTAP
    /// ran and lost means the cached position is stale — we settled somewhere new and
    /// couldn't place it. A frame rejected before ASTAP saw it means only this picture
    /// was poor; the scope hasn't moved, the cached position is still best known, and
    /// the next frame usually fixes it. Conflating them discarded a good fix over one
    /// blurred frame, then refused to look again for a whole exponential backoff.
    pub fn is_frame_quality(&self) -> bool {
        matches!(self, Self::NotEnoughStars { .. } | Self::PoorFrameQuality(_))
    }
}

/// Result type for Push-To operations
pub type PushToResult<T> = Result<T, PushToError>;
