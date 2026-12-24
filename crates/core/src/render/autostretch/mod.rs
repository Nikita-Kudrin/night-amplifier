//! Automatic stretch factor calculation
//!
//! This module provides the autostretch solver that calculates the optimal stretch factor
//! to map the image's background median to a target brightness.

use crate::error::{Result, StackError};
use crate::frame::Frame;

mod config;
pub(crate) mod logic;
pub mod solver;
mod stats;

pub use config::{AutoStretchConfig, StretchAggressiveness};
pub use logic::{
    compute_auto_stretch, compute_auto_stretch_with_algorithm, depth_grain_gain,
    DEFAULT_GRAIN_SPLIT, MAX_GRAIN_SPLIT, MIN_GRAIN_SPLIT,
};
pub use solver::{solve_stretch_factor, solve_stretch_factor_newton};
pub use stats::{estimate_signal_fraction, AutoStretchResult};

use super::black_point::{
    calculate_black_points, subtract_black_point, subtract_black_point_uniform, BlackPointConfig,
};

/// Solves the stretch and subtracts its black point, leaving the curve to the encoders. The
/// statistics are the caller's, so the render task can reuse one set across several frames
/// of the same stack; see `session::capture::analysis` for when that's sound.
///
/// **Statistics must describe the frame as it is now** — after neutralisation, background
/// subtraction and SCNR — since the black point they yield is subtracted from it;
/// measuring before those stages would remove a pedestal the frame no longer has.
pub fn prepare_auto_stretch_frame_with_stats(
    frame: &mut Frame,
    config: AutoStretchConfig,
    stats: &crate::statistics::ImageStats,
) -> Result<AutoStretchResult> {
    let channels = frame.channels();
    if channels != 1 && channels != 3 {
        return Err(StackError::InvalidConfiguration(format!(
            "auto-stretch requires 1 or 3 channels, got {}",
            channels
        )));
    }

    // The two halves scale with completely different things — the solve is a bounded
    // Newton/bisection iteration over scalars, the subtraction is one pass over every
    // sample — so 7.0 ms of unattributed self time here could have been either. It is
    // almost entirely the subtraction, and now says so.
    let mut result = {
        let _span = tracing::info_span!("solve_stretch", algorithm = ?config.tone_mapping).entered();
        compute_auto_stretch_with_algorithm(frame, stats, config, config.tone_mapping)
    };

    if channels == 3 && config.per_channel_black_point {
        // `result.adaptive_sigma`, not `config.black_point_sigma`: the curve was solved against
        // a gap of that many sigmas, and a subtraction using the raw setting removes a
        // different one — by the whole depth gain on a deep stack.
        let bp_config = BlackPointConfig::new(result.adaptive_sigma);
        let black_points = {
            let _span = tracing::info_span!("calculate_black_points").entered();
            calculate_black_points(frame, stats, bp_config)?
        };
        let _span = tracing::info_span!("subtract_black_point", per_channel = true).entered();
        subtract_black_point(frame, &black_points)?;
        // Set black point to 0 in the result since we already subtracted it per-channel
        result.black_point = 0.0;
    } else {
        let _span = tracing::info_span!("subtract_black_point", per_channel = false).entered();
        subtract_black_point_uniform(frame, result.black_point)?;
        // Set black point to 0 in the result since we already subtracted it uniformly
        result.black_point = 0.0;
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_autostretch_config_defaults() {
        let config = AutoStretchConfig::default();
        assert!((config.target_background - 0.10).abs() < 1e-6);
    }

    #[test]
    fn a_two_channel_frame_is_refused() {
        let mut frame = Frame::filled(64, 64, 2, 0.5).unwrap();
        let stats = crate::statistics::compute_image_stats(&frame).unwrap();
        let result = prepare_auto_stretch_frame_with_stats(&mut frame, AutoStretchConfig::default(), &stats);
        assert!(matches!(result, Err(StackError::InvalidConfiguration(_))));
    }
}
