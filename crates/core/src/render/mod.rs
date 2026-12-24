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
    compute_auto_stretch, depth_grain_gain,
    solve_stretch_factor, solve_stretch_factor_newton, AutoStretchConfig, AutoStretchResult,
    StretchAggressiveness, DEFAULT_GRAIN_SPLIT, MAX_GRAIN_SPLIT, MIN_GRAIN_SPLIT,
};
pub use black_point::{
    calculate_black_point, calculate_black_points, calculate_luminance_black_point,
    estimate_background_mode, subtract_black_point,
    subtract_black_point_uniform, BackgroundEstimate, BlackPointConfig,
};
pub use denoise::{
    take, AiComputePreference, AiComputeReport, AiDenoiseConfig, AiDenoisePlugin,
    BenchmarkProgress, BenchmarkState, ComputeRung, DenoiseConfig,
    DenoisePlugin, DenoiseScratch, DenoiseSettings, LumaDenoiseConfig, RungReport,
    MAX_LEVELS as MAX_WAVELET_LEVELS,
};
pub use output::{
    apply_s_curve, sky_level_after_contrast, ContrastConfig, DisplayOutput, ResolvedShadow,
    ShadowFloor, ShadowFloorRequest, ShadowFloorTable, SkyShadow,
};
pub use stretch::{
    asinh, asinh_stretch, estimate_tone_mapping_strength, SaturationBoostConfig,
    SaturationPlugin, ToneMappingAlgorithm,
};
pub use white_balance::{
    compute_neutralization_multipliers, compute_white_balance_grid,
    compute_white_balance_grid_with_config, neutralize_background,
    WhiteBalanceConfig,
};

pub use pipeline::{RenderPipelineConfig, ToneProfile};
