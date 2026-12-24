//! What the encoders need to put a linear frame on screen: the tone curve solved on it,
//! with contrast and the shadow floor in the same table where nothing has to run between.

use std::sync::Arc;

use crate::error::Result;
use crate::frame::Frame;
use crate::statistics::ImageStats;

use super::autostretch::{prepare_auto_stretch_frame_with_stats, AutoStretchResult};
use super::display::StretchResult;
use super::output::{sky_level_after_contrast, ShadowFloor, ShadowFloorTable};
use super::stretch::cached_scale_lut;
use super::RenderPipelineConfig;

/// The solved tone of one frame.
pub struct PreparedTone {
    pub result: StretchResult,
    /// The solve behind it, for diagnostics.
    pub solve: AutoStretchResult,
}

/// Solves the auto-stretch from `stats`, which must describe `frame` as it is now, and takes
/// the black point off `frame`. The curve itself is left to the encoders, which read it from
/// the table while they resample.
///
/// Contrast is composed into that table where it can be, and `config.contrast` then cleared:
/// a separate pass costs every pixel a second luminance. It cannot be where something sits
/// between stretch and contrast: the saturation boost, or the AI denoiser, which reads the
/// stretched image before either (`render::denoise::ai`).
pub fn prepare_tone(
    frame: &mut Frame,
    config: &mut RenderPipelineConfig,
    stats: &ImageStats,
) -> Result<PreparedTone> {
    let solve = prepare_auto_stretch_frame_with_stats(frame, config.stretch_config, stats)?;

    let contrast = (config.contrast && !config.contrast_config.is_disabled()).then_some(&config.contrast_config);
    let fused = contrast.filter(|_| {
        frame.channels() == 3 && !config.saturation_boost && !config.denoise.ai.is_enabled()
    });
    // The floor anchors to where the sky ends up *after* contrast, so it asks whether contrast
    // runs at all, not whether it runs inside the table: those differ exactly when the
    // saturation boost is on, and the slider would mean one thing in Community and another in Pro.
    let shadow = config.shadow_floor.resolve(sky_level_after_contrast(solve.target_background, contrast));
    // Fused only with contrast. Otherwise the row tail applies it after the separate contrast
    // pass, so the order is stretch, saturation, contrast, floor either way.
    let fused_floor = if fused.is_some() { shadow.floor } else { ShadowFloor::NONE };
    let scale_lut =
        cached_scale_lut(config.stretch_config.tone_mapping, solve.stretch_factor, fused, fused_floor);
    let deferred_floor = fused.is_none() && !shadow.floor.is_none();
    if fused.is_some() {
        config.contrast = false;
    }

    Ok(PreparedTone {
        result: StretchResult {
            black_point: solve.black_point,
            scale_lut,
            color_intensity: config.stretch_config.color_intensity,
            deferred_shadow_floor: deferred_floor.then(|| Arc::new(ShadowFloorTable::new(shadow.floor))),
            sky_shadow: shadow.sky,
        },
        solve,
    })
}

#[cfg(test)]
mod tests {
    use super::super::autostretch::AutoStretchConfig;
    use super::super::output::ShadowFloorRequest;
    use super::super::stretch::ToneMappingAlgorithm;
    use super::super::testing::{render_rgb8, Rendered};
    use super::*;
    use crate::plugins::Plugins;

    const ALGORITHMS: [ToneMappingAlgorithm; 2] = [ToneMappingAlgorithm::Asinh, ToneMappingAlgorithm::Mtf];

    /// The stretch alone, through the encoder.
    fn config(stretch: AutoStretchConfig) -> RenderPipelineConfig {
        RenderPipelineConfig::new().with_plugins(Plugins::none()).with_stretch_config(stretch).with_contrast(false)
    }

    /// A noisy sky with a few stars, so the solver has real statistics to work from.
    fn noisy_sky(channels: usize, background: f32) -> Frame {
        let mut frame = Frame::zeros(64, 64, channels).unwrap();
        let mut seed: u32 = 12345;
        for y in 0..64 {
            for x in 0..64 {
                for c in 0..channels {
                    seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
                    let noise = ((seed >> 16) as f32 / 65536.0 - 0.5) * 0.01;
                    frame.set_pixel(x, y, c, (background + noise).max(0.0));
                }
            }
        }
        for k in 0..8 {
            for c in 0..channels {
                frame.set_pixel(4 + k * 7, 5 + k * 5, c, 0.8);
            }
        }
        frame
    }

    fn rendered(frame: &Frame, config: &RenderPipelineConfig) -> Rendered {
        render_rgb8(frame, config).unwrap()
    }

    #[test]
    fn the_sky_lands_on_the_target_background() {
        for algorithm in ALGORITHMS {
            let stretch = AutoStretchConfig::new().with_target_background(0.15).with_tone_mapping(algorithm);
            let out = rendered(&noisy_sky(3, 0.03), &config(stretch));
            let sky = out.median(0) as f32 / 255.0;
            assert!((sky - 0.15).abs() < 0.05, "{algorithm:?}: the sky is at {sky}");
        }
    }

    #[test]
    fn a_coloured_star_keeps_its_channels_order() {
        let mut frame = Frame::zeros(64, 64, 3).unwrap();
        for (c, sky) in [0.04, 0.05, 0.06].into_iter().enumerate() {
            frame.channel_data_mut(c).fill(sky);
        }
        for (c, star) in [0.8, 0.3, 0.2].into_iter().enumerate() {
            frame.set_pixel(16, 16, c, star);
        }
        let [r, g, b] = rendered(&frame, &config(AutoStretchConfig::default())).pixel(16, 16);
        assert!(r > g && g > b, "{:?}", [r, g, b]);
    }

    /// Every way a frame can be stretched honours the floor it is handed, whichever table or
    /// row pass carries it, and it moves the sky, not the stars.
    #[test]
    fn the_floor_darkens_the_sky_and_leaves_the_stars_on_every_path() {
        for algorithm in ALGORITHMS {
            for (channels, per_channel_black_point) in [(1usize, false), (3, false), (3, true)] {
                for contrast in [false, true] {
                    let stretch = AutoStretchConfig {
                        per_channel_black_point,
                        ..AutoStretchConfig::default().with_tone_mapping(algorithm)
                    };
                    let plain = config(stretch).with_contrast(contrast);
                    let floored = plain.clone().with_shadow_floor(ShadowFloorRequest { fraction: 1.0, hard: true });
                    let frame = noisy_sky(channels, 0.02);
                    let (before, after) = (rendered(&frame, &plain), rendered(&frame, &floored));
                    let label = format!("{algorithm:?}, {channels} ch, per channel {per_channel_black_point}, contrast {contrast}");
                    assert!(
                        f32::from(after.median(0)) < f32::from(before.median(0)) * 0.5,
                        "{label}: the floor left the sky at {} from {}",
                        after.median(0),
                        before.median(0)
                    );
                    let star = after.pixel(4, 5)[0];
                    assert!(star > 229, "{label}: the floor pulled a star core down to {star}");
                }
            }
        }
    }

    /// Asking for no floor is the identity, so that turning the feature on is the only thing
    /// that can change what an observer sees.
    #[test]
    fn a_zero_floor_changes_no_byte() {
        for algorithm in ALGORITHMS {
            for channels in [1usize, 3] {
                let plain = config(AutoStretchConfig::default().with_tone_mapping(algorithm));
                let zero = plain.clone().with_shadow_floor(ShadowFloorRequest { fraction: 0.0, hard: true });
                let frame = noisy_sky(channels, 0.02);
                assert_eq!(rendered(&frame, &plain).rgb, rendered(&frame, &zero).rgb, "{algorithm:?}, {channels} ch");
            }
        }
    }

    /// Contrast goes into the table unless something runs between it and the stretch.
    #[test]
    fn contrast_is_fused_only_where_nothing_runs_in_between() {
        let stats = |frame: &Frame| crate::statistics::compute_image_stats(frame).unwrap();
        let left_to_the_encoder = |channels: usize, boost: bool| {
            let mut frame = noisy_sky(channels, 0.02);
            let mut config = config(AutoStretchConfig::default()).with_contrast(true).with_saturation_boost(boost);
            let measured = stats(&frame);
            prepare_tone(&mut frame, &mut config, &measured).unwrap();
            config.contrast
        };
        assert!(!left_to_the_encoder(3, false));
        assert!(left_to_the_encoder(3, true), "the boost sits between stretch and contrast");
        assert!(left_to_the_encoder(1, false), "a mono frame has no luminance to scale by");
    }
}
