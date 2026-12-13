//! Unified Render Pipeline orchestration
//!
//! This module provides the central RenderPipeline which coordinates the sequence
//! of processing stages: background neutralisation, background subtraction (Pro's
//! plugin), autostretching, saturation boosting, and contrast adjustment.

use crate::error::{Result, StackError};
use crate::frame::Frame;
use tracing::{debug, field, instrument, warn, Span};

mod config;
pub use config::{RenderPipelineConfig, ToneProfile};

use super::autostretch::{auto_stretch_frame, AutoStretchResult};
use super::output::apply_contrast_frame;
use super::scnr::apply_scnr;
use super::stretch::apply_shadow_saturation_boost;
use super::white_balance::{compute_white_balance_grid, neutralize_background};

/// Result from processing a frame through the pipeline
#[derive(Debug, Clone)]
pub struct PipelineResult {
    /// Auto-stretch result (if auto-stretch was applied)
    pub stretch_result: Option<AutoStretchResult>,
    /// Whether background neutralization was applied
    pub background_neutralized: bool,
    /// Whether background subtraction was applied
    pub background_subtracted: bool,
    /// Whether SCNR was applied
    pub scnr_applied: bool,
    /// Whether saturation boost was applied
    pub saturation_boosted: bool,
    /// Whether contrast was applied
    pub contrast_applied: bool,
}

/// Unified render pipeline for processing astronomical frames
pub struct RenderPipeline {
    config: RenderPipelineConfig,
}

impl RenderPipeline {
    /// Create a new render pipeline with the given configuration
    pub fn new(config: RenderPipelineConfig) -> Self {
        Self { config }
    }

    /// Create a pipeline with default configuration
    pub fn with_defaults() -> Self {
        Self::new(RenderPipelineConfig::default())
    }

    /// Get a reference to the current configuration
    pub fn config(&self) -> &RenderPipelineConfig {
        &self.config
    }

    /// Get a mutable reference to the configuration
    pub fn config_mut(&mut self) -> &mut RenderPipelineConfig {
        &mut self.config
    }

    /// Process a frame through the complete pipeline in-place
    #[instrument(skip(self, frame), fields(
        width = frame.width(),
        height = frame.height(),
        channels = frame.channels(),
        background_neutralized = field::Empty,
        background_subtracted = field::Empty,
        scnr_applied = field::Empty,
        auto_stretched = field::Empty,
        saturation_boosted = field::Empty,
        contrast_applied = field::Empty,
    ))]
    pub fn process(&self, frame: &mut Frame) -> Result<PipelineResult> {
        let channels = frame.channels();
        if channels != 1 && channels != 3 {
            return Err(StackError::InvalidConfiguration(format!(
                "RenderPipeline requires 1 or 3 channels, got {}",
                channels
            )));
        }

        let mut result = PipelineResult {
            stretch_result: None,
            background_neutralized: false,
            background_subtracted: false,
            scnr_applied: false,
            saturation_boosted: false,
            contrast_applied: false,
        };

        // Stage 0: Background Neutralization (Pre-subtraction)
        if self.config.neutralize_background && channels == 3 {
            let _span = tracing::info_span!("background_neutralization").entered();
            match compute_white_balance_grid(frame, 16, 25.0) {
                Ok(multipliers) => {
                    if let Err(e) = neutralize_background(frame, &multipliers) {
                        warn!(error = %e, "Background neutralization failed");
                    } else {
                        result.background_neutralized = true;
                        debug!("Background neutralization applied");
                    }
                }
                Err(e) => warn!(error = %e, "Failed to compute grid white balance"),
            }
        }

        // Stage 1: Background subtraction, the plugin's; skipped without a licensed one
        if self.config.background_subtraction {
            if let Some(plugin) = self.config.plugins.background() {
                let _span = tracing::info_span!("background_subtraction").entered();
                match plugin.estimate(frame, &self.config.background_config) {
                    Ok(model) => {
                        model.subtract_from(frame);
                        result.background_subtracted = true;
                        debug!(algorithm = %self.config.background_config.algorithm, "Background subtraction applied");
                    }
                    Err(e) => warn!(error = %e, "Background subtraction failed"),
                }
            }
        }

        // Stage 1.5: SCNR
        if self.config.scnr && channels == 3 {
            let _span = tracing::info_span!("scnr").entered();
            if let Err(e) = apply_scnr(frame, self.config.scnr_amount) {
                warn!(error = %e, "SCNR failed");
            } else {
                result.scnr_applied = true;
                debug!("SCNR applied");
            }
        }

        // Stage 2: Auto-stretch
        let contrast_config = if self.config.contrast
            && channels == 3
            && !self.config.contrast_config.is_disabled()
            && !self.config.saturation_boost
        {
            Some(&self.config.contrast_config)
        } else {
            None
        };

        if self.config.auto_stretch {
            let _span = tracing::info_span!("auto_stretch").entered();
            match auto_stretch_frame(
                frame,
                self.config.stretch_config,
                contrast_config,
                self.config.shadow_floor,
            ) {
                Ok(stretch_result) => {
                    result.stretch_result = Some(stretch_result);
                    debug!(
                        stretch_factor = stretch_result.stretch_factor,
                        black_point = stretch_result.black_point,
                        "Auto-stretch applied"
                    );
                }
                Err(e) => {
                    warn!(error = %e, "Auto-stretch failed");
                }
            }
        }

        // Stage 3: Saturation boost (RGB only)
        if self.config.saturation_boost && channels == 3 {
            let _span = tracing::info_span!("saturation_boost").entered();
            let mut sat_config = self.config.saturation_config;
            sat_config.enabled = true;

            if let Err(e) = apply_shadow_saturation_boost(frame, &sat_config, &self.config.plugins) {
                warn!(error = %e, "Saturation boost failed");
            } else {
                result.saturation_boosted = true;
                debug!("Saturation boost applied");
            }
        }

        // Stage 4: Contrast adjustment (RGB only for now)
        if self.config.contrast && channels == 3 && !self.config.contrast_config.is_disabled() {
            if contrast_config.is_some() && result.stretch_result.is_some() {
                // Already fused in the stretch stage
                result.contrast_applied = true;
                debug!("Contrast adjustment applied (fused)");
            } else {
                let _span = tracing::info_span!("contrast_adjustment").entered();
                if let Err(e) = apply_contrast_frame(frame, &self.config.contrast_config) {
                    warn!(error = %e, "Contrast adjustment failed");
                } else {
                    result.contrast_applied = true;
                    debug!("Contrast adjustment applied (separate pass)");
                }
            }
        }

        let span = Span::current();
        span.record("background_neutralized", result.background_neutralized);
        span.record("background_subtracted", result.background_subtracted);
        span.record("scnr_applied", result.scnr_applied);
        span.record("auto_stretched", result.stretch_result.is_some());
        span.record("saturation_boosted", result.saturation_boosted);
        span.record("contrast_applied", result.contrast_applied);

        Ok(result)
    }

    /// Process a frame and return a new frame (non-mutating)
    pub fn process_copy(&self, frame: &Frame) -> Result<(Frame, PipelineResult)> {
        let mut output = frame.clone();
        let result = self.process(&mut output)?;
        Ok((output, result))
    }
}

/// Convenience function: process frame with default pipeline settings
pub fn process_frame_default(frame: &mut Frame) -> Result<PipelineResult> {
    RenderPipeline::with_defaults().process(frame)
}

/// Convenience function: process frame for deep sky imaging
pub fn process_frame_deep_sky(frame: &mut Frame) -> Result<PipelineResult> {
    RenderPipeline::new(RenderPipelineConfig::deep_sky()).process(frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::Plugins;

    #[test]
    fn test_pipeline_config_presets() {
        let config = RenderPipelineConfig::deep_sky();
        assert!(config.background_subtraction);
        assert!(config.auto_stretch);

    }

    #[test]
    fn test_pipeline_process_rgb() {
        let data = vec![0.05f32; 64 * 64 * 3];
        let mut frame = Frame::from_f32_vec(data, 64, 64, 3).unwrap();
        let pipeline = RenderPipeline::with_defaults();
        let result = pipeline.process(&mut frame).unwrap();
        assert!(result.stretch_result.is_some());
    }

    #[test]
    fn test_pipeline_all_stages() {
        let data = vec![0.05f32; 32 * 32 * 3];
        let mut frame = Frame::from_f32_vec(data, 32, 32, 3).unwrap();
        let config = RenderPipelineConfig::deep_sky();
        let pipeline = RenderPipeline::new(config);
        let result = pipeline.process(&mut frame).unwrap();
        assert!(result.background_neutralized);
        assert_eq!(result.background_subtracted, Plugins::installed().background().is_some());
        assert!(result.stretch_result.is_some());
        assert_eq!(result.saturation_boosted, Plugins::installed().saturation().is_some());
    }

    /// A horizontal ramp, so what the subtraction stage did (or did not do) is visible.
    fn ramp() -> Frame {
        let mut frame = Frame::zeros(64, 64, 1).unwrap();
        for y in 0..64 {
            for x in 0..64 {
                frame.set_pixel(x, y, 0, 0.1 + x as f32 / 63.0 * 0.4);
            }
        }
        frame
    }

    /// Background removal is the plugin's: the stage runs through the slot and is skipped
    /// without one, never failing the frame, as the saturation boost is.
    #[test]
    fn background_subtraction_runs_only_through_the_plugin() {
        use crate::plugins::testing::FakeBackground;
        use std::sync::Arc;

        let config = |plugins: Plugins| {
            RenderPipelineConfig::new()
                .with_plugins(plugins)
                .with_background_subtraction(true)
                .with_auto_stretch(false)
                .with_contrast(false)
        };
        let mut without = ramp();
        let result = RenderPipeline::new(config(Plugins::none())).process(&mut without).unwrap();
        assert!(!result.background_subtracted);
        assert_eq!(without.data(), ramp().data(), "without a plugin the frame is left as it is");

        let plugins = Plugins::none().with_background(Arc::new(FakeBackground::flat(0.05))).always_licensed();
        let mut with = ramp();
        let result = RenderPipeline::new(config(plugins)).process(&mut with).unwrap();
        assert!(result.background_subtracted);
        assert!(with.data().iter().zip(ramp().data()).all(|(a, b)| (a - (b - 0.05)).abs() < 1e-6));
    }

    /// The colour cast is Community's to take: neutralisation has its own switch and runs
    /// with background subtraction off, or without the plugin to run it.
    #[test]
    fn neutralisation_does_not_depend_on_background_subtraction() {
        let mut frame = Frame::zeros(32, 32, 3).unwrap();
        for c in 0..3 {
            frame.channel_data_mut(c).fill(0.1 * (c + 1) as f32);
        }
        let config = RenderPipelineConfig::new()
            .with_plugins(Plugins::none())
            .with_background_neutralization(true)
            .with_background_subtraction(false)
            .with_auto_stretch(false)
            .with_contrast(false);
        let result = RenderPipeline::new(config).process(&mut frame).unwrap();
        assert!(result.background_neutralized);
        assert!(!result.background_subtracted);
        let medians: Vec<f32> = (0..3).map(|c| frame.channel_data(c)[0]).collect();
        assert!(medians.iter().all(|m| (m - medians[0]).abs() < 1e-3), "{medians:?}");
    }
}
