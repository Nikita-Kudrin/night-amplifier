//! The window a planetary frame is aligned by.

/// Region of interest for alignment
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct AlignmentRoi {
    /// X coordinate of top-left corner
    pub x: usize,
    /// Y coordinate of top-left corner
    pub y: usize,
    /// Width of the ROI
    pub width: usize,
    /// Height of the ROI
    pub height: usize,
}

impl AlignmentRoi {
    /// Creates a new ROI
    pub fn new(x: usize, y: usize, width: usize, height: usize) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Creates a centered ROI with the given size
    pub fn centered(frame_width: usize, frame_height: usize, roi_size: usize) -> Self {
        let x = (frame_width.saturating_sub(roi_size)) / 2;
        let y = (frame_height.saturating_sub(roi_size)) / 2;
        let width = roi_size.min(frame_width);
        let height = roi_size.min(frame_height);
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Creates an ROI centered at a specific coordinate
    pub fn centered_at(
        x_center: f32,
        y_center: f32,
        roi_width: usize,
        roi_height: usize,
        frame_width: usize,
        frame_height: usize,
    ) -> Self {
        let half_w = roi_width as f32 / 2.0;
        let half_h = roi_height as f32 / 2.0;

        let start_x = (x_center - half_w).max(0.0) as usize;
        let start_y = (y_center - half_h).max(0.0) as usize;

        let w = roi_width.min(frame_width.saturating_sub(start_x));
        let h = roi_height.min(frame_height.saturating_sub(start_y));

        Self {
            x: start_x,
            y: start_y,
            width: w,
            height: h,
        }
    }

    /// The window a `width`x`height` frame is aligned by: `chosen`, or one half its short
    /// side (64 px at least); with `tracking`, that size centred there, the reference's
    /// centroid, so the window sits on the target wherever the reference caught it.
    pub fn for_alignment(width: usize, height: usize, chosen: Option<Self>, tracking: Option<(f32, f32)>) -> Self {
        let default_side = (width.min(height) / 2).max(64);
        let (side_w, side_h) = chosen.map_or((default_side, default_side), |r| (r.width, r.height));
        if let Some((cx, cy)) = tracking {
            return Self::centered_at(cx, cy, side_w, side_h, width, height);
        }
        chosen.unwrap_or_else(|| Self::centered(width, height, default_side))
    }
}
