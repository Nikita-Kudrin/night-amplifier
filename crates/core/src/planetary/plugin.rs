//! The seam Pro's multi-point alignment plugs into.

use crate::error::Result;
use crate::frame::Frame;

use super::alignment::{LuminancePyramid, Search};
use super::roi::AlignmentRoi;

/// Multi-point alignment for the live planetary stack (implemented in Pro).
pub trait PlanetaryStackerPlugin: Send + Sync {
    /// Aligns and warps the frame against the reference using multi-point surface alignment.
    /// Frame and reference come as the luminance levels the session searched them on, so the
    /// plugin builds none of its own (it once built both, ~19 ms a 3008² frame). `search` is
    /// where each point looks: the frame's global shift and how far around it seeing may
    /// move a patch.
    fn warp_frame(
        &self,
        frame: &Frame,
        frame_luminance: &LuminancePyramid,
        reference: &LuminancePyramid,
        roi: &AlignmentRoi,
        search: Search,
    ) -> Result<Frame>;
    /// Clears any cached alignment points when the reference frame changes
    fn clear_cache(&self);
}
