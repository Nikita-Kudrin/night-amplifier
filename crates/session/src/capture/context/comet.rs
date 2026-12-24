//! Comet stacking, driven through the Pro `CometPlugin`.

use tracing::{info, warn};

use super::{LiveStackError, LiveStacker, StackSettings};
use night_amplifier_core::frame::{Frame, NoiseField};
use night_amplifier_core::planetary::AlignmentRoi;
use crate::capture::frame_gate::FrameAdmission;
use crate::state::CaptureSettings;
use night_amplifier_core::stacking::{CometContext, StackingType};

/// A [`LiveStacker`] over the plugin's context, which owns the nucleus alignment.
pub struct CometStacker {
    context: Box<dyn CometContext>,
    /// The box the observer drew, as the context got it. The context's own follows the
    /// nucleus from sub to sub, so an edit shows only against this one.
    drawn_roi: Option<AlignmentRoi>,
}

impl CometStacker {
    /// `Err` without the Pro plugin: Community has no comet alignment to run.
    pub fn new(
        width: usize,
        height: usize,
        channels: usize,
        settings: &StackSettings,
    ) -> Result<Self, LiveStackError> {
        let plugin = settings
            .plugins
            .comet()
            .ok_or(LiveStackError::PluginMissing(StackingType::Comet))?;
        Ok(Self {
            context: plugin.create_context(width, height, channels, &settings.comet()),
            drawn_roi: settings.comet_roi,
        })
    }

    #[cfg(test)]
    pub(crate) fn from_context(context: Box<dyn CometContext>) -> Self {
        Self { context, drawn_roi: None }
    }
}

impl LiveStacker for CometStacker {
    fn kind(&self) -> StackingType {
        StackingType::Comet
    }

    fn geometry(&self) -> (usize, usize, usize) {
        (self.context.width(), self.context.height(), self.context.channels())
    }

    fn depth(&self) -> usize {
        self.context.frame_count()
    }

    fn has_reference(&self) -> bool {
        self.context.frame_count() > 0
    }

    fn apply_settings(&mut self, settings: &StackSettings) {
        self.context.update_from_settings(&settings.comet());
    }

    /// Every sub is aligned on where the first one's box found the nucleus: another box may
    /// find another point, so it starts another stack.
    fn is_outdated_by(&self, settings: &CaptureSettings) -> bool {
        settings.comet_roi.is_some_and(|roi| self.drawn_roi != Some(roi))
    }

    fn set_reference(&mut self, frame: &Frame) -> Result<(), LiveStackError> {
        self.context.initialize_with_reference(frame)?;
        info!("Comet stacking initialized with reference frame");
        Ok(())
    }

    fn offer(
        &mut self,
        frame: &Frame,
        _settings: &StackSettings,
    ) -> Result<FrameAdmission, LiveStackError> {
        // An error is a frame the nucleus could not be found in, not a broken stack:
        // the accumulated comet stays on screen.
        let added = match self.context.add_frame(frame) {
            Ok(true) => {
                info!(frame_count = self.context.frame_count(), "Frame added to comet stack");
                true
            }
            Ok(false) => {
                info!(
                    frame_count = self.context.frame_count(),
                    "Comet alignment failed, frame not added to stack"
                );
                false
            }
            Err(e) => {
                warn!(error = %e, "Error adding frame to comet stack");
                false
            }
        };
        Ok(FrameAdmission::unreasoned(added))
    }

    fn snapshot(&self) -> Result<(Frame, Option<NoiseField>), LiveStackError> {
        Ok((self.context.compute()?, None))
    }
}

/// A scripted [`CometContext`]: each `add_frame` pops the next scripted answer, and the
/// stack is a flat frame whose level is its depth, so a test can tell stacks apart.
#[cfg(test)]
pub(crate) struct StubComet {
    geometry: (usize, usize, usize),
    frames: usize,
    answers: std::collections::VecDeque<night_amplifier_core::error::Result<bool>>,
}

#[cfg(test)]
impl StubComet {
    pub(crate) fn new(width: usize, height: usize, channels: usize) -> Self {
        Self {
            geometry: (width, height, channels),
            frames: 0,
            answers: Default::default(),
        }
    }

    /// Answers for the next `add_frame` calls; past them, every frame aligns.
    pub(crate) fn answering(mut self, answers: Vec<night_amplifier_core::error::Result<bool>>) -> Self {
        self.answers = answers.into();
        self
    }
}

#[cfg(test)]
impl CometContext for StubComet {
    fn initialize_with_reference(&mut self, _frame: &Frame) -> night_amplifier_core::error::Result<()> {
        self.frames = 1;
        Ok(())
    }

    fn add_frame(&mut self, _frame: &Frame) -> night_amplifier_core::error::Result<bool> {
        let added = self.answers.pop_front().unwrap_or(Ok(true))?;
        self.frames += usize::from(added);
        Ok(added)
    }

    fn compute(&self) -> night_amplifier_core::error::Result<Frame> {
        if self.frames == 0 {
            return Err(night_amplifier_core::error::StackError::EmptyStack);
        }
        let (width, height, channels) = self.geometry;
        Frame::filled(width, height, channels, self.frames as f32 / 100.0)
    }

    fn frame_count(&self) -> usize {
        self.frames
    }

    fn width(&self) -> usize {
        self.geometry.0
    }

    fn height(&self) -> usize {
        self.geometry.1
    }

    fn channels(&self) -> usize {
        self.geometry.2
    }

    fn update_from_settings(&mut self, _settings: &night_amplifier_core::stacking::CometSettings) {}
}

/// Hands out [`StubComet`]s: a comet mode without Pro.
#[cfg(test)]
pub(crate) struct StubCometPlugin;

#[cfg(test)]
impl night_amplifier_core::stacking::CometPlugin for StubCometPlugin {
    fn create_context(
        &self,
        width: usize,
        height: usize,
        channels: usize,
        _settings: &night_amplifier_core::stacking::CometSettings,
    ) -> Box<dyn CometContext> {
        Box::new(StubComet::new(width, height, channels))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stacker(answers: Vec<night_amplifier_core::error::Result<bool>>) -> CometStacker {
        CometStacker::from_context(Box::new(StubComet::new(32, 32, 1).answering(answers)))
    }

    fn frame() -> Frame {
        Frame::filled(32, 32, 1, 0.1).unwrap()
    }

    #[test]
    fn without_the_plugin_there_is_no_comet_stack() {
        let settings = StackSettings::of(&CaptureSettings::default(), &night_amplifier_core::plugins::Plugins::none());
        let refused = CometStacker::new(32, 32, 1, &settings).err();
        assert_eq!(
            refused,
            Some(LiveStackError::PluginMissing(StackingType::Comet)),
            "Community has no comet alignment to run"
        );
    }

    #[test]
    fn the_reference_is_what_makes_a_stack() {
        let mut comet = stacker(vec![]);
        assert!(!comet.has_reference());
        comet.set_reference(&frame()).unwrap();
        assert!(comet.has_reference());
        assert_eq!(comet.depth(), 1);
        assert_eq!(comet.geometry(), (32, 32, 1));
    }

    /// The nucleus not being found is a verdict on the frame, not on the stack: the
    /// accumulated comet has to stay on screen, so neither outcome is an `Err`.
    #[test]
    fn a_frame_the_nucleus_cannot_be_found_in_leaves_the_stack_alone() {
        let settings = StackSettings::of(&CaptureSettings::default(), &night_amplifier_core::plugins::Plugins::none());
        let mut comet = stacker(vec![
            Ok(false),
            Err(night_amplifier_core::error::StackError::Registration("lost the nucleus".into())),
            Ok(true),
        ]);
        comet.set_reference(&frame()).unwrap();

        for _ in 0..2 {
            let verdict = comet.offer(&frame(), &settings).expect("never an Err");
            assert!(!verdict.added);
            assert_eq!(verdict.rejected_because, None, "comet reports no reasons");
        }
        assert!(comet.offer(&frame(), &settings).unwrap().added);
        assert_eq!(comet.depth(), 2);

        let (stack, noise) = comet.snapshot().unwrap();
        assert!((stack.get_pixel(0, 0, 0) - 0.02).abs() < 1e-6, "the two-frame stack");
        assert!(noise.is_none(), "the plugin keeps no coverage map");
    }

    /// Only a box the observer drew anew: not the same one again, nor none at all.
    #[test]
    fn only_another_box_outdates_the_stack() {
        let plugins = night_amplifier_core::plugins::Plugins::none()
            .with_comet(std::sync::Arc::new(StubCometPlugin))
            .always_licensed();
        let drawn = AlignmentRoi { x: 3, y: 4, width: 10, height: 12 };
        let with = |comet_roi| CaptureSettings { comet_roi, ..CaptureSettings::default() };
        let stack = |roi| CometStacker::new(32, 32, 1, &StackSettings::of(&with(roi), &plugins)).unwrap();

        assert!(!stack(None).is_outdated_by(&with(None)));
        assert!(stack(None).is_outdated_by(&with(Some(drawn))), "the first box drawn on a running stack");
        assert!(!stack(Some(drawn)).is_outdated_by(&with(Some(drawn))));
        assert!(stack(Some(drawn)).is_outdated_by(&with(Some(AlignmentRoi { x: 5, ..drawn }))));
        assert!(!stack(Some(drawn)).is_outdated_by(&with(None)), "no box says nothing about the nucleus");
    }
}
