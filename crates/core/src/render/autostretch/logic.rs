use super::config::AutoStretchConfig;
use super::solver::solve_stretch_factor_newton;
use super::stats::{estimate_signal_fraction, AutoStretchResult};
use crate::frame::Frame;
use crate::render::black_point::estimate_background_mode;
use crate::render::stretch::{estimate_tone_mapping_strength, ToneMappingAlgorithm};
use crate::statistics::ImageStats;

/// Smallest sky-above-black gap the solver will stretch — a numerical guard keeping
/// the stretch factor finite when the sky sits on the black point. Was `1e-4` (6.5
/// ADU of 16-bit): on an IMX533 stack that exceeds `k * sigma` past ~16 subs, so the
/// floor silently set the black point instead of the solve — the only reason a deeper
/// stack ever looked smoother (grain 4.4->1.5 over 106 subs). `depth_grain_gain` now
/// does that on purpose. Now `1e-5` (0.65 ADU): the solver treats ≤`1e-6` as
/// degenerate (identity stretch), and real gaps run far above either (~2.9e-4 on one
/// sub, ~1.6e-4 at 106 frames with depth gain applied).
const MIN_EFFECTIVE_MEDIAN: f32 = 1e-5;

/// Stack depth past which the sky stops getting calmer. The split below is only
/// affordable while stack noise really falls as `sqrt(N)` — it doesn't, deep into a
/// real session: rejection, drift and a changing sky all take from it. On the
/// 106-sub IMX533 set, sigma falls as `N^0.41` over the first 32 subs and `N^0.19`
/// from there to 106; at a 1/8 split the gain stays under even that tail, so this no
/// longer gates the trade. Kept because a 3-5 hour session at 5 s reaches thousands
/// of subs, and nothing is gained letting the black point keep widening. Guarded by
/// `stack_depth_grain_tests`.
const MAX_GAIN_DEPTH: f32 = 64.0;

/// Share of the stack's `sqrt(N)` spent on a calmer sky rather than a brighter
/// target, at the middle of the Background Grain dial. `1/4` (even split), measured
/// against three real sessions, spends more than the stack delivers: at 114 subs it
/// put the black point 2.83 sigmas wider, costing the same 2.83x in target contrast
/// (M27 core 89->47). `1/8` gives the target back 1.5-1.7x (M27 47->78, globular
/// 98->150, M31 159->203) while the sky stays within a few percent, because the
/// wavelet — noise-relative, so it self-scales with depth — now carries that work.
pub const DEFAULT_GRAIN_SPLIT: f32 = 0.125;

/// Smallest split the dial can ask for, deliberately **not zero**: at `0` the wavelet
/// can't take over (its thresholds are noise-relative, so it removes a constant
/// *fraction* of noise, never pinning absolute output grain). On a 106-sub IMX533
/// session with denoising on, sky grain then *rises* with depth (1.41 -> 2.30 over
/// 1-106 subs) and target-to-grain peaks at 64 subs and falls back — the give-back
/// `MAX_GAIN_DEPTH` exists to prevent. At `1/12` grain stays near flat (1.41 -> 1.66),
/// so this is a setting a long session doesn't regress on.
pub const MIN_GRAIN_SPLIT: f32 = 1.0 / 12.0;

/// Largest split the dial can ask for: the even split, kept as the top of the range
/// because it is what the sky-first end of the trade actually means.
pub const MAX_GRAIN_SPLIT: f32 = 0.25;

/// Ceiling on the black point factor the solve may actually use.
///
/// `with_black_point_sigma` clamps to 5.0, and the depth gain then multiplies it, so
/// the product is what has to be bounded — not the setting. Derived from the split in
/// force rather than written out: with the split a user-facing dial, a literal here
/// would bound the default's ceiling and silently let the top of the dial past it.
fn max_effective_sigma(grain_split: f32) -> f32 {
    5.0 * MAX_GAIN_DEPTH.powf(grain_split)
}

/// How much wider than `black_point_sigma` the black point sits, for a stack of `frames`
/// at a given split. Stacking `N` buys `sqrt(N)` SNR; a scale-invariant curve with fixed
/// `k` sends all of it to faint-signal contrast, none to the sky (`mtf(k*sigma) =
/// target_background` pins sky grain at `T(1-T)/k` regardless of sigma — measured 4.2
/// output levels at 1 sub, 4.4 at 8). This splits the gain instead: `k` grows as
/// `N^grain_split`, so grain falls as `N^-grain_split` and contrast rises as
/// `N^(1/2-grain_split)` while stack noise still falls as `sqrt(N)` (see
/// `MAX_GAIN_DEPTH`); their ratio stays `sqrt(N)` regardless of split.
pub fn depth_grain_gain(frames: u32, grain_split: f32) -> f32 {
    (frames.max(1) as f32)
        .min(MAX_GAIN_DEPTH)
        .powf(grain_split.clamp(0.0, MAX_GRAIN_SPLIT))
}

/// Half-width of the band each signal-fraction gate blends across.
///
/// The gates were steps, and a stack deepening through one jumped: sigma falls with depth,
/// so the share of samples above `mode + 2 sigma` climbs even under a static sky. Orion's
/// crossed 0.2 at depth 7 and its core rendered 29 output levels brighter in one frame; a
/// field sitting on a gate flipped between two curves every frame. Outside the bands the
/// curve is exactly what the steps gave.
const GATE_BLEND: f32 = 0.05;

/// How far `signal_fraction` has crossed the gate at `threshold`: 0 below its band, 1
/// above it, linear between — a smoothstep would be half as steep again mid-band.
fn gate(signal_fraction: f32, threshold: f32) -> f32 {
    ((signal_fraction - threshold + GATE_BLEND) / (2.0 * GATE_BLEND)).clamp(0.0, 1.0)
}

/// The black point factor and target background a frame's share of signal asks for,
/// before the depth gain: a frame that is mostly signal gets its black point nearer the
/// sky, and past 0.4 a brighter sky.
fn signal_adapted(config: &AutoStretchConfig, signal_fraction: f32) -> (f32, f32) {
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let (above_low, above_high) = (gate(signal_fraction, 0.2), gate(signal_fraction, 0.4));
    let sigma = lerp(
        lerp(config.black_point_sigma, config.black_point_sigma * 0.8, above_low),
        (config.black_point_sigma * 0.6).max(1.5),
        above_high,
    );
    let target = lerp(
        config.target_background,
        (config.target_background * 1.3).min(0.20),
        above_high,
    );
    (sigma, target)
}

pub fn compute_auto_stretch(
    frame: &Frame,
    stats: &ImageStats,
    config: AutoStretchConfig,
) -> AutoStretchResult {
    compute_auto_stretch_with_algorithm(frame, stats, config, ToneMappingAlgorithm::Asinh)
}

pub fn compute_auto_stretch_with_algorithm(
    frame: &Frame,
    stats: &ImageStats,
    config: AutoStretchConfig,
    algorithm: ToneMappingAlgorithm,
) -> AutoStretchResult {
    let background = estimate_background_mode(frame);
    let mode = background.mode;
    let mean_sigma = stats.mean_sigma();

    let signal_fraction = estimate_signal_fraction(&background.luminance_samples, mode, mean_sigma);
    let (signal_sigma, target_background) = signal_adapted(&config, signal_fraction);

    let adaptive_sigma = (signal_sigma * depth_grain_gain(config.stack_depth, config.grain_split))
        .min(max_effective_sigma(config.grain_split));

    // Floor the gap, then derive the black point from it.
    //
    // Flooring only `effective_median` let the solver be told the sky sits 1e-4 above
    // black while the black point actually applied put it at 5.7e-5 — the stretch was
    // solved for a sky 1.75x brighter than the one it rendered, and the error grows
    // with depth because the gap is `k * sigma`. Deriving both from one value keeps
    // them equal by construction.
    let gap = (adaptive_sigma * mean_sigma).max(MIN_EFFECTIVE_MEDIAN);
    let black_point = (mode - gap).max(0.0);
    let effective_median = (mode - black_point).max(MIN_EFFECTIVE_MEDIAN);

    // Everything the solve turns on, in one line. `signal_fraction` is measured
    // against `mode + 2 * mean_sigma`, so it moves with the *noise* as well as the
    // signal — a deepening stack shrinks sigma and walks it through the 0.2/0.4 gates
    // without the sky having changed at all, which is why they are bands (`GATE_BLEND`).
    tracing::debug!(
        mode,
        mean_sigma,
        signal_fraction,
        stack_depth = config.stack_depth,
        grain_split = config.grain_split,
        adaptive_sigma,
        black_point,
        effective_median,
        "Auto-stretch inputs"
    );

    let stretch_factor = match algorithm {
        ToneMappingAlgorithm::Asinh => {
            let adaptive_config = AutoStretchConfig { target_background, ..config };
            solve_stretch_factor_newton(effective_median, target_background, &adaptive_config)
        }
        ToneMappingAlgorithm::Mtf => {
            estimate_tone_mapping_strength(algorithm, effective_median, target_background)
        }
    };

    AutoStretchResult {
        stretch_factor,
        target_background,
        black_point,
        adaptive_sigma,
        sky: mode,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::statistics::compute_image_stats;

    /// Read off the split rather than restating it: the split is a product decision —
    /// now a user-facing one — and a copy here would go on asserting an old value. What
    /// is fixed is the *shape* — one at a single frame, rising with depth, and stopping.
    ///
    /// Swept across the dial's whole range, not only its default. Two of the three
    /// rejected fixes in this area were only wrong away from the shipped value.
    #[test]
    fn depth_grain_gain_rises_with_depth_and_stops() {
        for split in [MIN_GRAIN_SPLIT, DEFAULT_GRAIN_SPLIT, MAX_GRAIN_SPLIT] {
            let ceiling = MAX_GAIN_DEPTH.powf(split);
            assert!((depth_grain_gain(1, split) - 1.0).abs() < 1e-6);
            assert!(
                (depth_grain_gain(0, split) - 1.0).abs() < 1e-6,
                "an unknown depth is one frame"
            );
            assert!((depth_grain_gain(16, split) - 16f32.powf(split)).abs() < 1e-5);
            assert!(
                depth_grain_gain(16, split) > depth_grain_gain(4, split)
                    && depth_grain_gain(4, split) > depth_grain_gain(1, split),
                "a deeper stack must place the black point wider, not narrower"
            );
            assert!((depth_grain_gain(64, split) - ceiling).abs() < 1e-5);
            assert!(
                (depth_grain_gain(10_000, split) - ceiling).abs() < 1e-5,
                "the gain must stop so a very deep stack keeps growing its target"
            );
        }

        // The ceiling is what the target pays, and at the *default* it has to stay
        // modest: that is the whole reason the split is 1/8 and not the even 1/4, which
        // gives up more contrast than the spatial filters would cost to buy the same
        // sky. The top of the dial reaches 2.83x, but only because someone asked.
        let shipped = MAX_GAIN_DEPTH.powf(DEFAULT_GRAIN_SPLIT);
        assert!(shipped < 1.8, "the shipped ceiling is {shipped:.2}x");
    }

    /// The dial's two ends are a real range and the right way round: asking for a calmer
    /// sky must widen the black point, and asking for a brighter target must narrow it.
    #[test]
    fn a_wider_split_places_the_black_point_wider() {
        const {
            assert!(MIN_GRAIN_SPLIT > 0.0, "the dial must not reach a zero split");
            assert!(MIN_GRAIN_SPLIT < DEFAULT_GRAIN_SPLIT && DEFAULT_GRAIN_SPLIT < MAX_GRAIN_SPLIT);
        }
        let gains: Vec<f32> = [MIN_GRAIN_SPLIT, DEFAULT_GRAIN_SPLIT, MAX_GRAIN_SPLIT]
            .iter()
            .map(|&s| depth_grain_gain(64, s))
            .collect();
        assert!(gains[0] < gains[1] && gains[1] < gains[2], "{gains:?} is not monotone");
        assert!(
            max_effective_sigma(MIN_GRAIN_SPLIT) < max_effective_sigma(MAX_GRAIN_SPLIT),
            "the stated ceiling must follow the split it bounds, not sit at one value"
        );
    }

    /// The setting is clamped, the gain multiplies it, and the *product* is what places
    /// the black point — so that is what has to be bounded. Left unbounded the two
    /// clamps have to be read together to know the real ceiling, which is how a factor
    /// documented as 1.5-3.0 quietly became 20.
    #[test]
    fn the_black_point_factor_the_solve_uses_has_a_stated_ceiling() {
        let frame = noisy_sky(128, 0.05, 0.002);
        let stats = compute_image_stats(&frame).unwrap();
        // At the top of the dial as well as its default: the ceiling is derived from the
        // split, so a literal would bound one setting and let the other straight past.
        for split in [DEFAULT_GRAIN_SPLIT, MAX_GRAIN_SPLIT] {
            let config = AutoStretchConfig::new()
                .with_tone_mapping(ToneMappingAlgorithm::Mtf)
                .with_black_point_sigma(99.0)
                .with_grain_split(split)
                .with_stack_depth(100_000);

            let result = compute_auto_stretch_with_algorithm(
                &frame,
                &stats,
                config,
                ToneMappingAlgorithm::Mtf,
            );
            let ceiling = max_effective_sigma(split);
            assert!(
                result.adaptive_sigma <= ceiling + 1e-4,
                "the solve used {} sigmas, past the stated ceiling of {ceiling}",
                result.adaptive_sigma
            );
            assert!(
                (result.adaptive_sigma - 5.0 * depth_grain_gain(u32::MAX, split)).abs() < 1e-3,
                "the ceiling must be exactly the two clamps multiplied, not a third number"
            );
        }
    }

    /// A per-channel black point is subtracted from the frame the curve is solved for,
    /// so it has to be placed at the sigma the solve used — not at the raw setting,
    /// which at depth differs by the whole gain.
    #[test]
    fn the_result_reports_the_sigma_its_black_point_was_placed_at() {
        let frame = noisy_sky(128, 0.05, 0.002);
        let stats = compute_image_stats(&frame).unwrap();
        let config = AutoStretchConfig::new().with_tone_mapping(ToneMappingAlgorithm::Mtf);

        for depth in [1u32, 16, 64] {
            let r = compute_auto_stretch_with_algorithm(
                &frame,
                &stats,
                config.with_stack_depth(depth),
                ToneMappingAlgorithm::Mtf,
            );
            let gap = r.sky - r.black_point;
            assert!(
                (gap - r.adaptive_sigma * stats.mean_sigma()).abs() < 1e-6,
                "{depth} frames: the black point sits {gap} below the sky but the result \
                 reports {} sigmas of {}",
                r.adaptive_sigma,
                stats.mean_sigma()
            );
        }
    }

    /// Every `black_point_sigma` and `target_background` a solve starts from: the two
    /// deep-sky profiles and the default the exports use.
    fn gate_configs() -> Vec<AutoStretchConfig> {
        use crate::render::autostretch::StretchAggressiveness::{Low, Medium};
        let mut configs: Vec<_> = [Low, Medium]
            .into_iter()
            .map(AutoStretchConfig::from_profile)
            .collect();
        configs.push(AutoStretchConfig::default());
        // The setting's floor, where the upper gate's `max(1.5)` makes it steepest.
        configs.push(AutoStretchConfig::default().with_black_point_sigma(0.5));
        configs
    }

    /// No share of signal is a cliff. The steps these replaced moved the black point by a
    /// fifth of itself or more between two frames whose signal fraction differed in the
    /// fourth decimal place — which every deepening stack that crosses 0.2 or 0.4 does.
    #[test]
    fn the_signal_gates_have_no_step() {
        for config in gate_configs() {
            let mut previous = signal_adapted(&config, 0.0);
            for i in 1..=10_000 {
                let fraction = i as f32 / 10_000.0;
                let (sigma, target) = signal_adapted(&config, fraction);
                assert!(
                    (sigma / previous.0 - 1.0).abs() < 0.005,
                    "black point factor {} -> {sigma} at signal fraction {fraction} \
                     (setting {})",
                    previous.0,
                    config.black_point_sigma
                );
                assert!(
                    (target / previous.1 - 1.0).abs() < 0.005,
                    "target background {} -> {target} at signal fraction {fraction}",
                    previous.1
                );
                previous = (sigma, target);
            }
        }
    }

    /// Away from the two thresholds nothing moved: a field clearly below, between or above
    /// them renders exactly as the steps rendered it.
    #[test]
    fn away_from_the_gates_the_curve_is_the_old_steps() {
        for config in gate_configs() {
            let (b, t) = (config.black_point_sigma, config.target_background);
            let above_both = ((b * 0.6).max(1.5), (t * 1.3).min(0.20));
            for (fraction, expected) in [
                (0.0, (b, t)),
                (0.14, (b, t)),
                (0.26, (b * 0.8, t)),
                (0.34, (b * 0.8, t)),
                (0.46, above_both),
                (1.0, above_both),
            ] {
                let got = signal_adapted(&config, fraction);
                assert!(
                    (got.0 - expected.0).abs() < 1e-6 && (got.1 - expected.1).abs() < 1e-6,
                    "signal fraction {fraction}: {got:?}, the steps gave {expected:?}"
                );
            }
        }
    }

    /// The same sky at two depths: the deeper one is stretched more gently, which is
    /// what a calmer sky is made of. Nothing else about the frame changes.
    #[test]
    fn a_deeper_stack_lowers_the_black_point_and_softens_the_curve() {
        let frame = noisy_sky(128, 0.05, 0.002);
        let stats = compute_image_stats(&frame).unwrap();
        let config = AutoStretchConfig::new().with_tone_mapping(ToneMappingAlgorithm::Mtf);

        let shallow = compute_auto_stretch_with_algorithm(
            &frame,
            &stats,
            config.with_stack_depth(1),
            ToneMappingAlgorithm::Mtf,
        );
        let deep = compute_auto_stretch_with_algorithm(
            &frame,
            &stats,
            config.with_stack_depth(16),
            ToneMappingAlgorithm::Mtf,
        );

        let shallow_gap = shallow.sky - shallow.black_point;
        let deep_gap = deep.sky - deep.black_point;
        let ratio = deep_gap / shallow_gap;
        let expected = depth_grain_gain(16, config.grain_split);
        assert!(
            (ratio - expected).abs() < 0.05,
            "16 frames should widen the sky-to-black gap by {expected:.3}x, got {ratio:.3}x"
        );
        assert!(
            deep.stretch_factor > shallow.stretch_factor,
            "the deeper stack should take the gentler curve: midtone {} against {}",
            deep.stretch_factor,
            shallow.stretch_factor
        );
    }

    /// A sky with per-pixel noise, which the solver needs to have any statistics at all.
    fn noisy_sky(size: usize, level: f32, sigma: f32) -> Frame {
        let mut seed: u32 = 12345;
        let mut frame = Frame::zeros(size, size, 3).unwrap();
        for y in 0..size {
            for x in 0..size {
                for c in 0..3 {
                    seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
                    let noise = ((seed >> 16) as f32 / 65536.0 - 0.5) * sigma * 3.46;
                    frame.set_pixel(x, y, c, level + noise);
                }
            }
        }
        frame
    }

    #[test]
    fn test_compute_auto_stretch_basic() {
        let background = 0.05;
        let mut frame = Frame::filled(64, 64, 3, background).unwrap();

        // Add some "stars". Written with `set_pixel`: the interleaved version put all
        // three samples in the red plane, so the stars were three adjacent red pixels
        // and the test passed only because the flat background is layout-invariant.
        for (sx, sy) in [(10usize, 10usize), (30, 30), (50, 50)] {
            frame.set_pixel(sx, sy, 0, 0.9);
            frame.set_pixel(sx, sy, 1, 0.85);
            frame.set_pixel(sx, sy, 2, 0.8);
        }
        let stats = compute_image_stats(&frame).unwrap();

        let config = AutoStretchConfig::new().with_black_point_sigma(0.5);
        let result = compute_auto_stretch(&frame, &stats, config);

        assert!(result.stretch_factor > 1.0);
        assert!((result.sky - background).abs() < 0.02);
    }

    /// Deterministic near-Gaussian sky, so `mean_sigma` is a known small number.
    fn sky_frame(width: usize, height: usize, level: f32, sigma: f32) -> Frame {
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        let mut next = || {
            let mut sum = 0.0f32;
            for _ in 0..12 {
                state ^= state >> 12;
                state ^= state << 25;
                state ^= state >> 27;
                sum += (state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / 16_777_216.0;
            }
            sum - 6.0
        };
        let mut data = vec![0.0f32; width * height * 3];
        for v in data.iter_mut() {
            *v = (level + next() * sigma).max(0.0);
        }
        Frame::from_f32_vec(data, width, height, 3).unwrap()
    }

    /// The sky level the solver is told about must be the one the black point
    /// actually produces.
    ///
    /// The gap is `k * sigma`, so it shrinks as a stack deepens. Flooring only the
    /// value handed to the solver, and not the black point derived from the same
    /// quantity, makes the two disagree by more as integration grows: on a 71-frame
    /// field stack the solver stretched for a sky 1.75x brighter than the one the
    /// black point left, and the render dimmed steadily from 16 frames on.
    #[test]
    fn solver_sees_the_sky_the_black_point_actually_leaves() {
        // sigma small enough that k * sigma lands under the solver's floor.
        let frame = sky_frame(256, 256, 0.0024, 2e-5);
        let stats = compute_image_stats(&frame).unwrap();
        let config = AutoStretchConfig::new().with_black_point_sigma(2.0);

        let result = compute_auto_stretch(&frame, &stats, config);

        assert!(
            result.black_point > 0.0,
            "test needs a black point above the clamp, got {}",
            result.black_point
        );
        let actual_gap = result.sky - result.black_point;
        let solved_for = solve_stretch_factor_newton(actual_gap, result.target_background, &config);
        assert!(
            (result.stretch_factor / solved_for - 1.0).abs() < 1e-3,
            "the curve was solved for another sky than the black point leaves: {} against {solved_for}",
            result.stretch_factor
        );
    }

    #[test]
    fn test_compute_auto_stretch_different_targets() {
        let mut data = vec![0.0f32; 64 * 64 * 3];
        for (i, v) in data.iter_mut().enumerate() {
            let rand = (i % 100) as f32 / 100.0;
            *v = 0.05 + rand * 0.1; // 0.05 to 0.15
        }

        let frame = Frame::from_f32_vec(data, 64, 64, 3).unwrap();
        let stats = compute_image_stats(&frame).unwrap();

        let result_low = compute_auto_stretch(
            &frame,
            &stats,
            AutoStretchConfig::new()
                .with_target_background(0.10)
                .with_black_point_sigma(0.5),
        );
        let result_high = compute_auto_stretch(
            &frame,
            &stats,
            AutoStretchConfig::new()
                .with_target_background(0.25)
                .with_black_point_sigma(0.5),
        );

        assert!(result_high.stretch_factor > result_low.stretch_factor);
    }
}
