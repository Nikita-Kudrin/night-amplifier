//! Outlier rejection algorithms for image stacking (Community Stub)
//!
//! Sigma clipping and its winsorized form run in the Night Amplifier Pro version.

use crate::error::Result;
use crate::stacking::config::StackingConfig;
use crate::stacking::incremental_pixel::IncrementalPixel;

/// Rejection method for stacking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub enum RejectionMethod {
    /// No rejection - simple average of all frames
    #[default]
    None,
    /// Sigma clipping: reject values > N sigma from mean (Pro only)
    SigmaClip,
    /// Winsorized sigma clipping: clip outliers to threshold instead of rejecting (Pro only)
    WinsorizedSigmaClip,
    /// Min-max rejection. Not offered and never run (the live stack keeps no sample history
    /// to take a minimum from), but settings files hold it: a session clips by sigma instead.
    MinMax,
}

impl RejectionMethod {
    /// What a session asks for when the observer never chose: sigma clipping in a build
    /// that ships the rejection plugin, `None` in Community, which has nothing else to
    /// run. Keyed on the build, not the licence, so a lapsed licence never rewrites a
    /// saved choice — the live path already resolves an unlicensed one to `None`.
    pub fn best_available() -> Self {
        if crate::plugins::Plugins::installed().ships_rejection() {
            Self::SigmaClip
        } else {
            Self::None
        }
    }
}

/// Plugin trait for advanced outlier rejection methods
pub trait RejectionPlugin: Send + Sync {
    fn is_enabled(&self) -> bool {
        true
    }

    /// Blends one sub into the stack, sample by sample, each judged against the running mean
    /// and scale of its own pixel. A sample within `border_tolerance` of `border_value` is
    /// outside the sub's frame.
    fn blend_incremental(
        &self,
        pixels: &mut [IncrementalPixel],
        frame_data: &[f32],
        border_value: f32,
        border_tolerance: f32,
        weight: f32,
        config: &StackingConfig,
    ) -> Result<()>;

    /// Judges a batch of subs the stack restarts from (`MasterStack::restack`), each
    /// sample against the same pixel of the others, before any is blended: sets a sample
    /// to NaN to drop it, or moves it to clip it. `subs[k][i]` is sub `k`'s sample `i`; a
    /// sample within `border_tolerance` of `border_value` is outside that sub's frame.
    ///
    /// The default judges nothing, so a plugin without it restacks as it streams.
    fn reject_batch(
        &self,
        _subs: &mut [&mut [f32]],
        _border_value: f32,
        _border_tolerance: f32,
        _config: &StackingConfig,
    ) -> Result<()> {
        Ok(())
    }
}
