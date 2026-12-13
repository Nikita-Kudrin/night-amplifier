//! Background removal's boundary; the gradient model itself is Pro's `plugins::background`.
//!
//! Community owns the settings' wire types ([`BackgroundExtractionAlgorithm`]), what the
//! session hands the plugin ([`BackgroundConfig`]: the algorithm, the catalog footprints
//! of the stack's plate solve, whether to profile the edges), the handle the pipeline
//! subtracts and the analysis cache carries ([`BackgroundModel`]), and the gate: without a
//! licensed plugin the stage is skipped, never an error, as the saturation boost is.

mod config;
pub mod protection;

pub use config::{BackgroundConfig, BackgroundExtractionAlgorithm};
pub use protection::{FieldProtection, ProtectedRegion};

use std::fmt;

use crate::error::Result;
use crate::frame::Frame;

/// A fitted background: what the pipeline subtracts from a frame and the analysis cache
/// keeps across frames of one stack. The windowing serves a moved crop's probe
/// (`PreviewAnalysis::carry`): the same model read on another part of its image.
pub trait BackgroundModel: Send + Sync + fmt::Debug {
    /// Subtract the model from `frame`, which has the shape the model was fitted on (or
    /// its window's); a mismatch is skipped with a warning, never a panic.
    fn subtract_from(&self, frame: &mut Frame);

    /// The model as a `width x height` frame at `(x, y)` of its window sees it: `None` if
    /// it reaches too far past the image the model was fitted on.
    fn windowed(&self, x: isize, y: isize, width: usize, height: usize) -> Option<Box<dyn BackgroundModel>>;

    /// The model as a frame of every `step`-th row of its window sees it (rows 0, `step`, ...).
    fn every_nth_row(&self, step: usize) -> Box<dyn BackgroundModel>;
}

/// Plugin trait for background removal (implemented in Pro): fit `frame`'s sky under
/// `config`, both algorithms included.
pub trait BackgroundPlugin: Send + Sync {
    fn estimate(&self, frame: &Frame, config: &BackgroundConfig) -> Result<Box<dyn BackgroundModel>>;
}
