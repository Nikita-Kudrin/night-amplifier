//! What the live planetary stack is built from. It differs from deep sky throughout:
//! correlation-based registration (surface features, not star triangles), translation-only
//! alignment, and much higher frame rates (30-300 fps against seconds).
//!
//! The stack itself is `PlanetaryStackingContext` in the session crate, on `MasterStack`.

mod alignment;
mod plugin;
mod quality;
mod roi;
mod selection;

#[cfg(test)]
mod tests;

pub use alignment::{align, compute_centroid, Alignment, AlignmentReference, Fit, LuminancePyramid, Search};
pub use plugin::PlanetaryStackerPlugin;
pub use quality::{compute_quality, frame_to_luminance, QualityMetric};
pub use roi::AlignmentRoi;
pub use selection::best_frames;
