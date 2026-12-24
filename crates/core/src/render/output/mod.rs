//! The last stages of a render, row by row inside the encoders: contrast, shadow floor, sky
//! shadow, and the f32 to 8-bit conversion.

mod blue_noise;
mod contrast;
mod quantize;
mod shadow_floor;
mod sky_shadow;

pub use contrast::{apply_contrast_slice, apply_s_curve, ContrastConfig};
pub use quantize::DisplayOutput;
pub use shadow_floor::{
    apply_shadow_floor_slice, sky_level_after_contrast, ResolvedShadow, ShadowFloor,
    ShadowFloorRequest, ShadowFloorTable,
};
pub use sky_shadow::SkyShadow;
/// The whole-image reference the streaming path is pinned against.
///
/// `pub` rather than `pub(crate)` only so the Pro repo's denoise tests can reach it: the
/// denoised half of that pinning (`..._after_denoise_...`) moved there with the filters,
/// and a reference implementation that only one of the two callers can see stops being a
/// reference. Production uses `encoding::sky_shadow_rows`, which streams; staging the
/// whole image held two more full planes (~208 MB at 26 MP).
pub use sky_shadow::apply_sky_shadow_interleaved;
pub(crate) use sky_shadow::{guide_row, luma_row, sky_sample_rows, sky_sample_stride};
/// `write_row_rgb8` is `pub` for the same reason: it is the f32 -> 8-bit boundary every
/// such reference has to cross to compare bytes with the encoders.
pub use quantize::write_row_rgb8;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_s_curve_contrast_effect() {
        let config = ContrastConfig::moderate();
        assert!(apply_s_curve(0.2, &config) < 0.2);
        assert!(apply_s_curve(0.8, &config) > 0.8);
    }
}
