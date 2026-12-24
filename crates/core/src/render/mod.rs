//! Non-linear stretching and final rendering for display
//!
//! This module provides the final step in the EAA pipeline: converting the
//! 32-bit floating-point stacked image into a visually pleasing 8-bit output.

pub mod autostretch;
mod black_point;
pub mod denoise;
pub mod display;
pub mod linear;
pub mod output;
pub mod pipeline;
pub mod planetary;
pub mod scnr;
pub mod simd;
pub mod stretch;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
pub mod tone;
mod white_balance;

// Re-export all public items from submodules
pub use autostretch::{
    auto_stretch_default, auto_stretch_frame, compute_auto_stretch, depth_grain_gain,
    solve_stretch_factor, solve_stretch_factor_newton, AutoStretchConfig, AutoStretchResult,
    StretchAggressiveness, DEFAULT_GRAIN_SPLIT, MAX_GRAIN_SPLIT, MIN_GRAIN_SPLIT,
};
pub use black_point::{
    calculate_black_point, calculate_black_points, calculate_luminance_black_point,
    estimate_background_mode, subtract_black_point, subtract_black_point_auto,
    subtract_black_point_uniform, BackgroundEstimate, BlackPointConfig,
};
pub use denoise::{
    take, AiComputePreference, AiComputeReport, AiDenoiseConfig, AiDenoisePlugin,
    BenchmarkProgress, BenchmarkState, ComputeRung, DenoiseConfig,
    DenoisePlugin, DenoiseScratch, DenoiseSettings, LumaDenoiseConfig, RungReport,
    MAX_LEVELS as MAX_WAVELET_LEVELS,
};
pub use output::{
    apply_contrast_frame, apply_s_curve, apply_shadow_floor_frame, finalize_for_display,
    frame_to_rgb8, frame_to_rgb8_simple, frame_to_rgb8_with_contrast, sky_level_after_contrast,
    ContrastConfig, DisplayOutput, OutputConfig, ResolvedShadow, ShadowFloor, ShadowFloorRequest,
    ShadowFloorTable, SkyShadow,
};
pub use stretch::{
    apply_shadow_saturation_boost, apply_tone_mapping, asinh, asinh_stretch,
    asinh_stretch_color_preserving, asinh_stretch_frame, estimate_tone_mapping_strength,
    SaturationBoostConfig, SaturationPlugin, ToneMappingAlgorithm,
};
pub use white_balance::{
    compute_neutralization_multipliers, compute_white_balance_grid,
    compute_white_balance_grid_with_config, neutralize_background, neutralize_background_auto,
    WhiteBalanceConfig,
};

// Re-export pipeline types for convenient access
pub use pipeline::{
    process_frame_deep_sky, process_frame_default, PipelineResult, RenderPipeline,
    RenderPipelineConfig, ToneProfile,
};

use crate::error::Result;
use crate::frame::Frame;

/// Convenience function: render with auto-stretch
pub fn render_with_auto_stretch(frame: &Frame) -> Result<Vec<u8>> {
    let pipeline = RenderPipeline::with_defaults();
    let (stretched, _) = pipeline.process_copy(frame)?;
    frame_to_rgb8_simple(&stretched)
}

/// Convenience function: render with custom asinh stretch
pub fn render_with_stretch(frame: &Frame, stretch: f32) -> Result<Vec<u8>> {
    let config = RenderPipelineConfig::default()
        .with_stretch_config(AutoStretchConfig::default().with_target_background(stretch));
    let pipeline = RenderPipeline::new(config);
    let (stretched, _) = pipeline.process_copy(frame)?;
    frame_to_rgb8_simple(&stretched)
}

/// Convenience function: render with no additional stretch
pub fn render_to_rgb8(frame: &Frame) -> Result<Vec<u8>> {
    frame_to_rgb8_simple(frame)
}
