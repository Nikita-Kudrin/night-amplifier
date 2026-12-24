//! The stages a frame goes through while it is still linear: the sky's colour cast, the
//! gradient, the green excess. The live view, the saved FITS and a moved crop's probe differ
//! only in where the two estimates come from ([`LinearEstimates`]), so they agree on
//! everything else.

use crate::background::BackgroundModel;
use crate::error::Result;
use crate::frame::Frame;
use tracing::{info_span, warn};

use super::scnr::apply_scnr;
use super::white_balance::{compute_white_balance_grid_with_config, neutralize_background, WhiteBalanceConfig};
use super::RenderPipelineConfig;

/// Blocks a side of the white balance grid.
const WHITE_BALANCE_GRID: usize = 16;
/// The percentile of the blocks' medians taken for sky.
const WHITE_BALANCE_PERCENTILE: f32 = 25.0;

/// Where [`apply_linear_stages`] gets what it takes from the frame.
pub trait LinearEstimates {
    fn white_balance(&mut self, frame: &Frame) -> Result<[f32; 3]>;

    /// `fit` runs the background plugin on the frame as the stages before left it.
    fn background(
        &mut self,
        fit: &dyn Fn() -> Result<Box<dyn BackgroundModel>>,
    ) -> Result<&dyn BackgroundModel>;
}

/// Measured on the frame itself, every pixel read: what a saved picture is worth.
#[derive(Default)]
pub struct ExactEstimates(Option<Box<dyn BackgroundModel>>);

impl LinearEstimates for ExactEstimates {
    fn white_balance(&mut self, frame: &Frame) -> Result<[f32; 3]> {
        measure_white_balance(frame, WhiteBalanceConfig::exact())
    }

    fn background(
        &mut self,
        fit: &dyn Fn() -> Result<Box<dyn BackgroundModel>>,
    ) -> Result<&dyn BackgroundModel> {
        Ok(&**self.0.insert(fit()?))
    }
}

/// The multipliers that neutralise `frame`'s sky.
pub fn measure_white_balance(frame: &Frame, config: WhiteBalanceConfig) -> Result<[f32; 3]> {
    let _span = info_span!("wb_grid").entered();
    compute_white_balance_grid_with_config(frame, WHITE_BALANCE_GRID, WHITE_BALANCE_PERCENTILE, config)
}

/// Runs the linear stages `config` asks for on `frame`, in place. A stage that cannot run
/// leaves the frame as it was and says so in the log: a picture with a gradient beats none.
/// Returns whether every one asked for ran.
pub fn apply_linear_stages(
    frame: &mut Frame,
    config: &RenderPipelineConfig,
    estimates: &mut dyn LinearEstimates,
) -> bool {
    let colour = frame.channels() == 3;
    let mut complete = true;
    let mut finish = |stage: &str, result: Result<()>| {
        if let Err(e) = result {
            warn!(error = %e, stage, "Render stage skipped");
            complete = false;
        }
    };

    if config.neutralize_background && colour {
        let _span = info_span!("background_neutralization").entered();
        let applied = estimates.white_balance(frame).and_then(|multipliers| {
            let _span = info_span!("wb_apply").entered();
            neutralize_background(frame, &multipliers)
        });
        finish("background neutralization", applied);
    }

    if let Some(plugin) = config.plugins.background().filter(|_| config.background_subtraction) {
        let _span = info_span!("background_subtraction").entered();
        let fitted = estimates.background(&|| plugin.estimate(frame, &config.background_config));
        finish("background subtraction", fitted.map(|model| {
            let _span = info_span!("subtract_model").entered();
            model.subtract_from(frame);
        }));
    }

    if config.scnr && colour {
        let _span = info_span!("scnr").entered();
        finish("SCNR", apply_scnr(frame, config.scnr_amount));
    }
    complete
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::StackError;
    use crate::plugins::testing::FakeBackground;
    use crate::plugins::Plugins;
    use std::sync::Arc;

    /// A horizontal ramp, so what the subtraction did (or did not do) is visible.
    fn ramp() -> Frame {
        let mut frame = Frame::zeros(64, 64, 1).unwrap();
        for y in 0..64 {
            for x in 0..64 {
                frame.set_pixel(x, y, 0, 0.1 + x as f32 / 63.0 * 0.4);
            }
        }
        frame
    }

    /// A flat colour frame, each channel at its own level.
    fn cast(levels: [f32; 3]) -> Frame {
        let mut frame = Frame::zeros(64, 64, 3).unwrap();
        for (c, level) in levels.into_iter().enumerate() {
            frame.channel_data_mut(c).fill(level);
        }
        frame
    }

    fn levels(frame: &Frame) -> [f32; 3] {
        std::array::from_fn(|c| frame.channel_data(c)[0])
    }

    fn config(plugins: Plugins) -> RenderPipelineConfig {
        RenderPipelineConfig::new().with_plugins(plugins)
    }

    /// Background removal is the plugin's: skipped without one, never failing the frame.
    #[test]
    fn background_subtraction_runs_only_through_the_plugin() {
        let mut without = ramp();
        let asked = config(Plugins::none()).with_background_subtraction(true);
        assert!(apply_linear_stages(&mut without, &asked, &mut ExactEstimates::default()));
        assert_eq!(without.data(), ramp().data(), "without a plugin the frame is left as it is");

        let plugins = Plugins::none().with_background(Arc::new(FakeBackground::flat(0.05))).always_licensed();
        let mut with = ramp();
        let asked = config(plugins).with_background_subtraction(true);
        assert!(apply_linear_stages(&mut with, &asked, &mut ExactEstimates::default()));
        assert!(with.data().iter().zip(ramp().data()).all(|(a, b)| (a - (b - 0.05)).abs() < 1e-6));
    }

    /// The colour cast is Community's to take: neutralisation has its own switch and runs
    /// with background subtraction off, or without the plugin to run it.
    #[test]
    fn neutralisation_does_not_depend_on_background_subtraction() {
        let mut frame = cast([0.1, 0.2, 0.3]);
        let asked = config(Plugins::none()).with_background_neutralization(true);
        assert!(apply_linear_stages(&mut frame, &asked, &mut ExactEstimates::default()));
        let [r, g, b] = levels(&frame);
        assert!((r - g).abs() < 1e-3 && (g - b).abs() < 1e-3, "{:?}", [r, g, b]);
    }

    /// Mono frames have no cast and no green: neither stage applies, neither is a failure.
    #[test]
    fn a_mono_frame_skips_the_colour_stages() {
        let mut frame = ramp();
        let asked = config(Plugins::none()).with_background_neutralization(true).with_scnr(true);
        assert!(apply_linear_stages(&mut frame, &asked, &mut ExactEstimates::default()));
        assert_eq!(frame.data(), ramp().data());
    }

    /// Fails to measure either, as a frame too small for the grid does.
    struct Unmeasurable;

    impl LinearEstimates for Unmeasurable {
        fn white_balance(&mut self, _: &Frame) -> Result<[f32; 3]> {
            Err(StackError::InvalidConfiguration("no grid".into()))
        }

        fn background(
            &mut self,
            _: &dyn Fn() -> Result<Box<dyn BackgroundModel>>,
        ) -> Result<&dyn BackgroundModel> {
            Err(StackError::InvalidConfiguration("no fit".into()))
        }
    }

    /// A stage that fails is reported, and costs neither the frame nor the stages after it.
    #[test]
    fn a_stage_that_fails_leaves_the_others_running() {
        let plugins = Plugins::none().with_background(Arc::new(FakeBackground::flat(0.05))).always_licensed();
        let asked =
            config(plugins).with_background_neutralization(true).with_background_subtraction(true).with_scnr(true);
        let mut frame = cast([0.1, 0.3, 0.1]);
        assert!(!apply_linear_stages(&mut frame, &asked, &mut Unmeasurable));
        // SCNR keeps the brightness, so what neither estimate took is still in it.
        let kept = crate::frame::luminance(0.1, 0.3, 0.1);
        let [r, g, b] = levels(&frame);
        assert!([r, g, b].iter().all(|v| (v - kept).abs() < 1e-6), "{:?} is not grey at {kept}", [r, g, b]);
    }
}
