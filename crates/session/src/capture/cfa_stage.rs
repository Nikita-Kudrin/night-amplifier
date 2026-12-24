//! A capture loop's raw-CFA stage and demosaic, kept across its frames.

use night_amplifier_core::camera::{CameraInfo, CameraResult, RawFrame};
use night_amplifier_core::cfa::{CfaPipeline, SensorCorrectionSettings};
use night_amplifier_core::debayer::DebayerAlgorithm;
use night_amplifier_core::frame::Frame;
use tracing::info;

use super::stage_config::{build_cfa_pipeline, convert_captured_frame, debayer_algorithm};
use crate::state::{CaptureSettings, StackingType};

/// The raw-CFA stage, rebuilt only when what it is derived from moves: a stage may own
/// precomputed state, so it must not be reconstructed per frame. The key carries
/// `stacking_type` as well as the correction settings because the FPN stage is gated on
/// it — switching to Planetary has to drop that stage even though no sensor setting changed.
pub(super) struct CfaStage {
    key: Option<(SensorCorrectionSettings, StackingType)>,
    pipeline: CfaPipeline,
    debayer: DebayerAlgorithm,
}

impl Default for CfaStage {
    fn default() -> Self {
        Self { key: None, pipeline: CfaPipeline::new(), debayer: DebayerAlgorithm::Bilinear }
    }
}

impl CfaStage {
    /// `raw` corrected and demosaiced as `settings` ask.
    pub(super) fn convert(&mut self, raw: &RawFrame, settings: &CaptureSettings, info: &CameraInfo) -> CameraResult<Frame> {
        let key = (settings.sensor_correction.clone(), settings.stacking_type);
        if self.key.as_ref() != Some(&key) {
            self.key = Some(key);
            self.pipeline = build_cfa_pipeline(settings);
            self.debayer = debayer_algorithm(settings);
            info!(
                camera = %info.name,
                stages = ?self.pipeline.stage_names(),
                debayer = ?self.debayer,
                stacking_type = ?settings.stacking_type,
                "Raw-CFA stage configured"
            );
        }
        convert_captured_frame(raw, info, &self.pipeline, self.debayer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use night_amplifier_core::camera::{ImageFormat, SensorType};

    /// Settings that change the stage reach the next frame; the rest leave it as it stands.
    #[test]
    fn the_stage_follows_the_settings_it_is_built_from() {
        let raw = RawFrame { data: vec![0u8; 64 * 48 * 2].into(), width: 64, height: 48, format: ImageFormat::Raw16 };
        let info = CameraInfo { sensor_type: SensorType::Color, ..Default::default() };
        let mut stage = CfaStage::default();
        let mut settings = CaptureSettings::default();

        assert_eq!(stage.convert(&raw, &settings, &info).unwrap().width(), 64);
        let built = stage.key.clone();
        settings.gain = 200;
        stage.convert(&raw, &settings, &info).unwrap();
        assert!(stage.key == built, "a gain change rebuilt the stage");

        settings.sensor_correction.superpixel_debayer = true;
        assert_eq!(stage.convert(&raw, &settings, &info).unwrap().width(), 32);
        settings.stacking_type = StackingType::Planetary;
        assert_eq!(stage.convert(&raw, &settings, &info).unwrap().width(), 64, "planetary keeps its resolution");
    }
}
