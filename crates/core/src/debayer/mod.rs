//! Debayering (demosaicing): converts single-channel Bayer CFA data to full RGB, since
//! each sensor pixel has only one colour filter. The four 2x2 patterns (named by
//! top-left arrangement): RGGB (most common in astro cameras), BGGR, GRBG, GBRG.
//!
//! Algorithms: **Bilinear** (full resolution, the default) and **Superpixel** (one RGB pixel
//! per 2x2 quad, half resolution). The camera names the pattern; `detection`, which guesses
//! it from the samples, serves test fixtures that come without a camera.

mod algorithms;
#[cfg(any(test, feature = "test-support"))]
mod detection;
mod pattern;

#[cfg(any(test, feature = "test-support"))]
pub use detection::{detect_cfa_pattern, PatternDetectionResult};
pub use pattern::CfaPattern;

use crate::error::{Result, StackError};
use crate::frame::Frame;
use tracing::instrument;

use algorithms::{debayer_bilinear, debayer_superpixel};

/// Debayering algorithm selection
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DebayerAlgorithm {
    /// Simple bilinear interpolation at full resolution
    #[default]
    Bilinear,

    /// One RGB pixel per 2x2 CFA quad - half resolution, no interpolation
    ///
    /// Interpolates nothing, so it invents no chroma noise and keeps a surviving
    /// hot sample inside one output pixel. Halves both dimensions, which is free
    /// on a sensor that oversamples the eyepiece screen and a real loss on one
    /// that does not.
    Superpixel,
}

/// Configuration for debayering operations
#[derive(Debug, Clone)]
pub struct DebayerConfig {
    /// The CFA pattern of the sensor
    pub pattern: CfaPattern,
    /// The debayering algorithm to use
    pub algorithm: DebayerAlgorithm,
}

impl DebayerConfig {
    /// Create a new debayer config with the specified pattern
    pub fn new(pattern: CfaPattern) -> Self {
        Self {
            pattern,
            algorithm: DebayerAlgorithm::Bilinear,
        }
    }

    /// Set the debayering algorithm
    pub fn with_algorithm(mut self, algorithm: DebayerAlgorithm) -> Self {
        self.algorithm = algorithm;
        self
    }
}

/// Debayerer for converting CFA raw data to RGB
pub struct Debayerer {
    config: DebayerConfig,
}

impl Debayerer {
    /// Create a new debayerer with the given configuration
    pub fn new(config: DebayerConfig) -> Self {
        Self { config }
    }

    /// Debayer a single-channel frame to RGB
    ///
    /// # Arguments
    /// * `frame` - Single-channel (grayscale) frame containing raw Bayer data
    ///
    /// # Returns
    /// A new 3-channel RGB frame with interpolated color values
    #[instrument(skip(self, frame), fields(
        resolution = %format!("{}x{}", frame.width(), frame.height()),
        pattern = ?self.config.pattern,
        algorithm = ?self.config.algorithm
    ))]
    pub fn debayer(&self, frame: &Frame) -> Result<Frame> {
        if frame.channels() != 1 {
            return Err(StackError::ChannelMismatch {
                expected: 1,
                actual: frame.channels(),
            });
        }

        // Timed here rather than in each camera provider: every colour camera
        // and the simulator funnel through this one call.
        let _timer =
            crate::telemetry::metrics::time_stage(crate::telemetry::metrics::FrameStage::Debayer);

        match self.config.algorithm {
            DebayerAlgorithm::Bilinear => debayer_bilinear(frame, self.config.pattern),
            DebayerAlgorithm::Superpixel => debayer_superpixel(frame, self.config.pattern),
        }
    }
}

/// Convenience function to debayer with a specific CFA pattern
pub fn debayer_with_pattern(frame: &Frame, pattern: CfaPattern) -> Result<Frame> {
    debayer_with_config(frame, DebayerConfig::new(pattern))
}

/// Convenience function to debayer with full configuration
pub fn debayer_with_config(frame: &Frame, config: DebayerConfig) -> Result<Frame> {
    Debayerer::new(config).debayer(frame)
}

/// Debayers `frame` by the pattern its samples suggest, for a fixture that names none.
/// Returns the RGB frame and the detection.
#[cfg(any(test, feature = "test-support"))]
pub fn debayer_auto(frame: &Frame) -> Result<(Frame, PatternDetectionResult)> {
    let detection = detect_cfa_pattern(frame)?;
    let rgb = debayer_with_pattern(frame, detection.pattern)?;
    Ok((rgb, detection))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn debayer(frame: &Frame) -> Result<Frame> {
        debayer_with_pattern(frame, CfaPattern::Rggb)
    }

    #[test]
    fn test_debayer_creates_rgb_output() {
        let mut data = vec![0.5f32; 16];
        data[0] = 0.8;
        data[5] = 0.3;

        let frame = Frame::from_f32_vec(data, 4, 4, 1).unwrap();
        let result = debayer(&frame).unwrap();

        assert_eq!(result.channels(), 3);
        assert_eq!(result.width(), 4);
        assert_eq!(result.height(), 4);
    }

    #[test]
    fn test_debayer_channel_mismatch_error() {
        let frame = Frame::zeros(4, 4, 3).unwrap();
        let result = debayer(&frame);
        assert!(matches!(result, Err(StackError::ChannelMismatch { .. })));
    }

    #[test]
    fn test_pure_red_pattern() {
        let mut data = vec![0.0f32; 16];
        data[0] = 1.0;
        data[2] = 1.0;
        data[8] = 1.0;
        data[10] = 1.0;

        let frame = Frame::from_f32_vec(data, 4, 4, 1).unwrap();
        let result = debayer(&frame).unwrap();

        assert!(result.get_pixel(0, 0, 0) > 0.5);
        assert!(result.get_pixel(0, 0, 2) < 0.5);
    }

    #[test]
    fn test_debayer_preserves_dimensions() {
        let frame = Frame::zeros(1920, 1080, 1).unwrap();
        let result = debayer(&frame).unwrap();

        assert_eq!(result.width(), 1920);
        assert_eq!(result.height(), 1080);
        assert_eq!(result.channels(), 3);
    }

    #[test]
    fn test_debayer_auto() {
        let mut data = vec![0.0f32; 64 * 64];
        for y in 0..64 {
            for x in 0..64 {
                let idx = y * 64 + x;
                data[idx] = match ((y & 1), (x & 1)) {
                    (0, 0) => 0.8,
                    (0, 1) => 0.5,
                    (1, 0) => 0.5,
                    (1, 1) => 0.2,
                    _ => unreachable!(),
                };
            }
        }

        let frame = Frame::from_f32_vec(data, 64, 64, 1).unwrap();
        let (rgb, detection) = debayer_auto(&frame).unwrap();

        assert_eq!(rgb.channels(), 3);
        assert_eq!(detection.pattern, CfaPattern::Rggb);
    }

    #[test]
    fn test_debayer_pure_white_frame() {
        let data = vec![1.0f32; 16];
        let frame = Frame::from_f32_vec(data, 4, 4, 1).unwrap();
        let result = debayer(&frame).unwrap();
        for &v in result.data() {
            assert!((v - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    fn test_debayer_pure_black_frame() {
        let data = vec![0.0f32; 16];
        let frame = Frame::from_f32_vec(data, 4, 4, 1).unwrap();
        let result = debayer(&frame).unwrap();
        for &v in result.data() {
            assert!(v.abs() < 1e-6);
        }
    }

    #[test]
    fn test_debayer_1x1_frame() {
        let data = vec![0.5f32; 1];
        let frame = Frame::from_f32_vec(data, 1, 1, 1).unwrap();
        let result = debayer(&frame).unwrap();
        assert_eq!(result.width(), 1);
        assert_eq!(result.height(), 1);
        assert_eq!(result.channels(), 3);
        // Fallback to scalar duplication
        for &v in result.data() {
            assert!((v - 0.5).abs() < 1e-6);
        }
    }
}
