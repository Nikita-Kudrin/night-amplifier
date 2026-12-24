//! The production render as one call, for tests that ask what a frame looks like on screen.

use std::sync::Arc;

use crate::error::{Result, StackError};
use crate::frame::Frame;
use crate::statistics::compute_image_stats;

use super::autostretch::AutoStretchResult;
use super::display::{frame_to_rgb8_downsampled, RenderReadyFrame};
use super::linear::{apply_linear_stages, ExactEstimates};
use super::tone::prepare_tone;
use super::RenderPipelineConfig;

/// A frame as the encoders hand it to a viewer: interleaved RGB8, mono replicated.
pub struct Rendered {
    pub rgb: Vec<u8>,
    pub width: usize,
    pub height: usize,
    /// The stretch it was rendered through, with auto-stretch on.
    pub solve: Option<AutoStretchResult>,
}

impl Rendered {
    pub fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.width + x) * 3;
        [self.rgb[i], self.rgb[i + 1], self.rgb[i + 2]]
    }

    pub fn median(&self, channel: usize) -> u8 {
        let mut samples: Vec<u8> = self.rgb.as_chunks::<3>().0.iter().map(|px| px[channel]).collect();
        let middle = samples.len() / 2;
        *samples.select_nth_unstable(middle).1
    }
}

/// Renders `frame` at its own size through the stages the live view and the saved PNG run,
/// every estimate measured on it.
pub fn render_rgb8(frame: &Frame, config: &RenderPipelineConfig) -> Result<Rendered> {
    let (mut frame, mut config) = (frame.clone(), config.clone());
    apply_linear_stages(&mut frame, &config, &mut ExactEstimates::default());
    let tone = match config.auto_stretch {
        true => {
            let stats = compute_image_stats(&frame)?;
            Some(prepare_tone(&mut frame, &mut config, &stats)?)
        }
        false => None,
    };
    let solve = tone.as_ref().map(|tone| tone.solve);
    let ready = RenderReadyFrame {
        linear_frame: Arc::new(frame),
        pipeline_config: config,
        stretch_result: tone.map(|tone| tone.result),
        noise: None,
    };
    let (rgb, width, height) =
        frame_to_rgb8_downsampled(&ready, u32::MAX, u32::MAX).map_err(StackError::InvalidConfiguration)?;
    Ok(Rendered { rgb, width: width as usize, height: height as usize, solve })
}
