use std::sync::mpsc;
use std::sync::Arc;
use tracing::{debug, warn};

use night_amplifier_core::frame::{Frame, NoiseField};
use night_amplifier_core::render::display::RenderReadyFrame;
use night_amplifier_core::stacking::CropRect;
use crate::state::{AppState, Resolution};
use night_amplifier_core::telemetry::metrics as telemetry_metrics;

use super::analysis::{AnalysisContext, PreviewAnalysis};
use super::channel::{QueueDepth, StackedFrame};
use super::daylight_tracker::DaylightTracker;
use super::pipeline;
use super::stack_crop;
use super::stream_encoding::{encode_watched, ConversionCache, FailureReports, StreamResolutions, StreamTarget};

/// Preview rendering and encoding, on a dedicated OS thread. Drains the channel to
/// the latest frame for UI responsiveness, runs `process_preview_frame()`, then
/// encodes each watched family once (the lossless LZ4 blob, the JPEG) here rather than
/// per client, so N clients cost one encode and WebSocket handlers just copy a pointer.
/// LZ4 chunk count is dynamic: max parallelism in live view, single chunk while
/// stacking (to yield cores to it).
pub fn run_render_task(
    state: Arc<AppState>,
    render_rx: mpsc::Receiver<StackedFrame>,
    render_depth: QueueDepth,
) {
    debug!("Render task started");

    let max_chunks = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(2, 8);

    // Outlives the loop: its per-frame conversions are cleared each iteration,
    // but the denoise buffers behind them are the whole point and are kept.
    let mut conversions = ConversionCache::default();
    let mut failures = FailureReports::default();

    // Also outlives the loop, for the same reason and with the same ownership: the
    // white-balance coefficients, background model and image statistics describe the
    // stack, not the frame, so a frame of the same stack can be served the previous
    // frame's measurements. `analysis` decides that per frame; see `capture::analysis`.
    let mut analysis = PreviewAnalysis::new();

    // Same lifetime, and for a stronger reason: the factor decides what the tone-curve
    // solve measures, so it must not move under a viewer. See `SessionBinFactor`.
    let mut session_bin = SessionBinFactor::default();

    // Reads the camera's daylight balance off the Moon every `DaylightTracker::PERIOD`.
    let mut daylight = DaylightTracker::default();

    while let Ok(msg) = render_rx.recv() {
        // Drain to the latest frame — skip intermediate stacked states
        let (latest, skipped) = drain_to_latest(msg, &render_rx);
        telemetry_metrics::record_frames_skipped_to_latest(skipped);

        // Once per message taken off the channel, not once per iteration: a drained
        // frame is still one the stacking task no longer has to account for, and
        // undercounting here would leave the depth permanently above zero and stop it
        // ever building another display frame.
        for _ in 0..=skipped {
            render_depth.taken();
        }

        let StackedFrame {
            mut display_frame,
            showing_stack,
            was_stacked,
            frame_number,
            settings,
            stack_depth,
            stack_generation,
            mut noise,
            crop,
            star_fwhm,
        } = latest;

        let _iter_span =
            tracing::info_span!("render_iteration", frame_number, showing_stack, was_stacked,)
                .entered();

        // The preview pipeline mutates in place. `make_mut` hands back the buffer
        // untouched when we hold the only handle (usual case); a live second holder
        // (disk saving, an in-flight solve) forces the copy instead. Staying inside the
        // `Arc` also lets the rendered frame reach `latest_raw_frame` without re-wrapping.
        //
        // This log predicts the decision rather than observing it — a holder dropping in
        // between is a false positive, harmless since no handle can be acquired here, so
        // silence still proves no copy.
        if Arc::get_mut(&mut display_frame).is_none() {
            debug!("Preview frame still shared, copying before render");
        }

        // Bin before the pipeline touches the frame, rather than after. See
        // `preview_bin_factor` for why this is an integer and what it costs when it
        // comes out 1, and `SessionBinFactor` for why it is not re-derived per frame.
        //
        // Resolved on the stack's uncropped size, before `auto_crop` cuts it: resolved on the
        // crop, the factor flipped 2 -> 1 once a crop took the frame under the target box,
        // doubling the pipeline's cost and changing the grain the tone curve was solved for.
        let bin = session_bin.resolve(
            display_frame.width(),
            display_frame.height(),
            settings.preview_resolution,
        );
        let (source_width, source_height) = (display_frame.width(), display_frame.height());
        // Cut before the pipeline measures anything: the thin border is what skewed the
        // whole frame's statistics. See `capture::stack_crop`. The frame's own settings decide
        // too, so a crop can never outlive the setting. A rect the frame cannot hold is shown
        // whole rather than costing the frame.
        let requested = crop.filter(|_| settings.auto_crop);
        let (crop, binned) = cut_for_render(&mut display_frame, &mut noise, requested, bin, &mut analysis);
        analysis.note_stack(stack_generation);
        // The stack's catalog footprints, carried onto the frame as cut and binned. Only
        // a stack is registered to the frame they were solved on, and only one its size.
        analysis.set_protection(
            showing_stack
                .then(|| state.field_solve.protection())
                .flatten()
                .and_then(|p| {
                    let source = (source_width, source_height);
                    p.mapped(source, crop.as_ref(), display_frame.width(), display_frame.height())
                })
                .map(Arc::new),
        );

        // Process frame through unified render pipeline
        let rendered = {
            let _timer = telemetry_metrics::time_stage(telemetry_metrics::FrameStage::Render);
            match pipeline::process_preview_frame_with_analysis(
                Arc::make_mut(&mut display_frame),
                &settings,
                &state.plugins,
                AnalysisContext {
                    showing_stack,
                    stack_depth,
                },
                &mut analysis,
            ) {
                Ok(res) => res,
                Err(e) => {
                    state.send_error(format!("Preview processing failed: {}", e));
                    continue;
                }
            }
        };
        state.stack_noise.publish(stack_generation, crop, analysis.noise_window());
        let preview_bin = if binned { bin } else { 1 };
        track_daylight_balance(&state, &mut daylight, (&display_frame, preview_bin), &rendered, std::time::Instant::now());

        // Use max parallel chunks for live view, single chunk during stacking.
        // Keyed on what is being displayed, not on whether this frame joined the
        // stack: a rejected frame still leaves the slow-moving stack on screen.
        let chunk_count = if showing_stack { 1 } else { max_chunks };

        // Coverage is a share of the stack: no stage between the accumulator and the
        // encoders changes it, so the map rides through untouched.
        let noise = noise.map(Arc::new);

        let mut pipeline_config = rendered.pipeline_config;
        pipeline_config.denoise.luma.star_sigma = star_sigma(star_fwhm, preview_bin);

        let ready_frame = Arc::new(night_amplifier_core::render::display::RenderReadyFrame {
            linear_frame: display_frame,
            pipeline_config,
            stretch_result: rendered.stretch_result,
            noise,
        });

        let raw_frame = ready_frame;

        // An async lock taken by `rt.block_on` from a thread that is not a tokio worker,
        // so the cost is a park/unpark round trip rather than a lock acquisition. This
        // and `publish_frame()` at the end of the loop are most of the 6.7 ms of
        // `render_iteration` self time that had no name. Only this end is spanned —
        // `publish_frame` is on the far side of the encode, so one span cannot cover
        // both without also covering the work between them.
        let (counter, resolutions) = {
            let _span = tracing::info_span!("publish_state").entered();
            // The live resolutions, not the frame's snapshot: a size change lands next frame.
            let resolutions = StreamResolutions::of(&state.settings.snapshot());
            state.stream_crop.publish(
                crop.map(|rect| crate::events::StreamCrop {
                    x: rect.x,
                    y: rect.y,
                    width: rect.width,
                    height: rect.height,
                    source_width,
                    source_height,
                }),
                live_stream_size(&raw_frame, resolutions),
            );
            state.main_stream.set_latest_raw_frame(Arc::clone(&raw_frame));
            // Claim the counter before encoding so every payload below is filed
            // under the same frame, then wake clients once they are all in place.
            (state.main_stream.begin_frame(), resolutions)
        };

        encode_payloads(
            &state,
            &raw_frame,
            counter,
            resolutions,
            &mut conversions,
            &mut failures,
            chunk_count,
        );

        state.main_stream.publish_frame();
    }

    debug!("Render task ended");
}

/// Every `DaylightTracker::PERIOD` of Planetary, reads the imaging camera's daylight balance
/// off `frame` if it shows the Moon, and saves what differs from the balance it was rendered
/// through: the flat settings and the camera's profile, announced as `settings_updated`, so
/// the next frame renders through it. `frame` is as the encoders get it: balanced, its black
/// still on, which is what `TargetMeasure` reads, and binned by `bin` from the sensor's. With
/// the stretch off no levels came with it: solved here, one histogram pass a period.
pub(crate) fn track_daylight_balance(
    state: &AppState,
    tracker: &mut DaylightTracker,
    (frame, bin): (&Frame, usize),
    rendered: &pipeline::PreviewRender,
    now: std::time::Instant,
) {
    use night_amplifier_core::render::planetary::{PlanetaryLevels, TargetMeasure};
    use night_amplifier_core::render::ToneProfile;
    if rendered.pipeline_config.tone != ToneProfile::Planetary || frame.channels() != 3 || !tracker.due(now) {
        return;
    }
    let _span = tracing::info_span!("daylight_balance_measure").entered();
    let levels = rendered.levels.unwrap_or_else(|| PlanetaryLevels::solve(frame));
    let in_force = rendered.pipeline_config.daylight_balance;
    let measure = TargetMeasure::of(frame, &levels).binned(bin);
    let implied = match measure.moon(&in_force) {
        Ok(implied) => implied,
        Err(why) => {
            debug!(?why, diameter = measure.diameter, bin, texture = measure.texture_excess(), limb = ?measure.limb, haze = measure.haze, "Not the Moon");
            return;
        }
    };
    let Some(next) = DaylightTracker::proposal(&in_force, implied) else { return };
    let role = crate::state::CameraRole::Main;
    let key = state
        .camera_in_role(role)
        .map(|camera| crate::camera::lifecycle::camera_profile_key(&camera.provider, &camera.info.name, role));
    state.settings.update(|settings| {
        let profile = settings.profile_for(role).calibrated_on_the_moon(next);
        profile.apply_to(settings);
        if let Some(key) = key {
            settings.camera_profiles.insert(key, profile);
        }
    });
    state.save_settings();
    let _ = state.events.send(crate::events::ServerEvent::SettingsUpdated);
    tracing::info!(red = next.red, green = next.green, blue = next.blue, "Daylight balance read off the Moon");
}

/// The session's typical star as a Gaussian sigma in the pixels of the frame the render
/// pipeline ran on: binned by `bin`, never resized by a crop. The encoder takes it on to
/// each stream's size.
fn star_sigma(star_fwhm: Option<f32>, bin: usize) -> Option<f32> {
    star_fwhm.map(|fwhm| fwhm / night_amplifier_core::detection::FWHM_PER_SIGMA / bin as f32)
}

/// The size of the `/ws/stream` payload `frame` is encoded at: what a crop change tells the
/// live view to wait for.
fn live_stream_size(frame: &RenderReadyFrame, resolutions: StreamResolutions) -> crate::events::StreamFrameSize {
    let (max_w, max_h) = resolutions.jpeg.bounding_box();
    let (width, height) = night_amplifier_core::render::display::output_dimensions(
        frame.linear_frame.width(),
        frame.linear_frame.height(),
        max_w,
        max_h,
    );
    crate::events::StreamFrameSize { width, height }
}

/// A failure is a display problem, not a camera one: it is logged and reported to the UI,
/// and deliberately *not* passed to `frame_rejected`, which would count it towards the
/// session's rejection rate — the signal that decides whether the camera still responds.
fn encode_payloads(
    state: &AppState,
    frame: &RenderReadyFrame,
    counter: u64,
    resolutions: StreamResolutions,
    conversions: &mut ConversionCache,
    failures: &mut FailureReports,
    chunk_count: usize,
) {
    let target = StreamTarget::imaging(&state.main_stream, chunk_count);
    let errors = encode_watched(target, frame, counter, resolutions, conversions, failures);
    for error in errors {
        warn!(error = %error, "Stream payload encoding failed");
        state.send_error(error);
    }
}

/// The preview bin factor for one capture session, resolved once and held, not
/// recomputed per frame. It used to flip between 1 and 2 every iteration against the
/// largest client's bounding box at a 2x boundary — binning isn't neutral, a 2x2 box
/// average halves MAD and moves the tone curve's black point with it (measured:
/// `scale_lut` gained 25.7% at the 1% input point), so every viewer saw the jump, not
/// just the arriving client. Instead it's a session property (sensor shape +
/// [`Resolution`]): shape stays in the key because binning/ROI/mono-colour swaps
/// reshape the frame mid-session and already reset the stack, the same deliberate act.
#[derive(Default)]
struct SessionBinFactor {
    resolved: Option<((usize, usize), Resolution)>,
    factor: usize,
}

impl SessionBinFactor {
    fn resolve(
        &mut self,
        width: usize,
        height: usize,
        resolution: Resolution,
    ) -> usize {
        let key = ((width, height), resolution);
        if self.resolved == Some(key) {
            return self.factor;
        }

        let factor = preview_bin(width, height, resolution);
        // `info`, not `debug`: this fires once per session and on the two changes the
        // observer makes deliberately, and it re-grades the picture when it moves.
        tracing::info!(
            width,
            height,
            ?resolution,
            factor,
            previous = ?self.resolved,
            "Preview bin factor resolved"
        );
        self.resolved = Some(key);
        self.factor = factor;
        factor
    }
}

/// The stack as the pipeline measures it, and `analysis` told so: cut to `requested` (the
/// auto crop) and binned by `bin` in one pass, `noise` with it. A crop moving from another
/// first hands the analysis the stack's rows on the one it left, for the move's two-sided
/// probe (`PreviewAnalysis::left_window`). Returns the crop applied (`None` when the stack
/// could not be cut to it) and whether the frame was binned. Public so the integration tests
/// replay a stack through the render task's own cut.
pub fn cut_for_render(
    frame: &mut Arc<Frame>,
    noise: &mut Option<NoiseField>,
    requested: Option<CropRect>,
    bin: usize,
    analysis: &mut PreviewAnalysis,
) -> (Option<CropRect>, bool) {
    let _span = tracing::info_span!("crop_and_bin", factor = bin, cropped = requested.is_some()).entered();
    let left = analysis
        .left_window(requested, bin)
        .and_then(|(rect, stride)| stack_crop::cut_rows(frame, &rect, bin, stride).ok());
    let cut = requested.and_then(|rect| {
        let attempt = stack_crop::crop_coverage(noise.as_ref(), &rect)
            .and_then(|map| Ok((map, stack_crop::cut_display_frame(frame, Some(&rect), bin)?)));
        match attempt {
            Ok((map, binned)) => {
                *noise = map;
                Some((rect, binned))
            }
            Err(e) => {
                warn!(error = %e, "Auto crop failed, showing the stack whole");
                None
            }
        }
    });
    let (crop, binned) = match cut {
        Some((rect, binned)) => (Some(rect), binned),
        None => (None, stack_crop::cut_display_frame(frame, None, bin).unwrap_or(false)),
    };
    analysis.note_crop(crop);
    if let Some(rows) = left {
        analysis.note_left_window(rows);
    }
    // The map describes the frame, so it follows every geometry change the frame makes, and
    // only where the frame really was binned.
    if binned {
        *noise = noise.take().and_then(|field| field.binned(bin).ok());
    }
    (crop, binned)
}

/// The factor a `width x height` stack is binned by before the pipeline at Processing
/// Resolution `resolution`: [`preview_bin_factor`] against its box, 1 at Native. Public so
/// the integration tests render a stack in production's order (bin, then stretch).
pub fn preview_bin(width: usize, height: usize, resolution: Resolution) -> usize {
    resolution.target_box().map_or(1, |target| preview_bin_factor(width, height, target))
}

/// Largest integer bin that still leaves the preview the pixels [`Resolution`] asks
/// for — every pixel-walking stage above it (neutralisation, subtraction, SCNR,
/// black-point) pays for samples downsampling would otherwise drop (76% of a 3008²
/// frame at 1440p). All-or-nothing at the **2x boundary**: a 3008² sensor bins by 1 at
/// 4K (saves nothing) but by 2 at 1440p/1080p, a quarter of the samples. Capped at 4 —
/// past that the background grid has too few samples to mean anything. Bounds against
/// **output size**: a 3008² frame in a 2560x1440 box comes out 1440x1440 (short edge
/// binds), so the raw box would wrongly refuse to bin a square sensor.
fn preview_bin_factor(width: usize, height: usize, target: (u32, u32)) -> usize {
    const MAX_BIN: usize = 4;
    if target.0 == 0 || target.1 == 0 {
        return 1;
    }

    let (out_w, out_h) =
        night_amplifier_core::render::display::output_dimensions(width, height, target.0, target.1);

    (1..=MAX_BIN)
        .rev()
        .find(|&f| width / f >= out_w && height / f >= out_h)
        .unwrap_or(1)
}

/// Drain the receiver, keeping only the latest message.
///
/// Consumes all immediately available messages and returns the most recent one
/// along with how many were discarded, so a backed-up render stage is visible
/// in telemetry. This ensures the UI always shows the freshest available frame.
fn drain_to_latest(
    initial: StackedFrame,
    rx: &mpsc::Receiver<StackedFrame>,
) -> (StackedFrame, u64) {
    let mut latest = initial;
    let mut skipped = 0;
    while let Ok(newer) = rx.try_recv() {
        latest = newer;
        skipped += 1;
    }
    (latest, skipped)
}

#[cfg(test)]
mod tests {
    use super::{SessionBinFactor};
    use crate::state::Resolution;
    use std::sync::Arc;

    /// The default must bin nothing, whatever the sensor and whoever is connected.
    /// Native streaming promises the full frame, and this frame is also what
    /// `set_latest_raw_frame` stores for on-demand encodes — none of which upscale. The
    /// predecessor chose the factor from the connected client set against a 4K box,
    /// downsampling both cases: an unbinned ASI294MM Pro (8288x5644) fit the 4K box with
    /// room for a halving; an IMX411-class sensor lost a factor of four.
    #[test]
    fn the_default_preview_resolution_bins_nothing() {
        let mut session = SessionBinFactor::default();
        for (w, h) in [(8288, 5644), (14192, 10640), (3008, 3008), (2712, 1538)] {
            assert_eq!(
                session.resolve(w, h, crate::state::DEFAULT_PREVIEW_RESOLUTION),
                1,
                "{w}x{h} was binned at the default preview resolution"
            );
        }
    }

    /// The factor is a property of the session, not of who is watching.
    ///
    /// This is the whole point of `SessionBinFactor`: the tone curve is solved from the
    /// binned frame, so a factor that tracked the connected client set would re-solve
    /// the curve for *every* viewer whenever one of them opened or closed a tab.
    #[test]
    fn the_bin_factor_does_not_move_while_the_session_runs() {
        use crate::state::{AppState, StreamKind, ViewerGuard};
        use std::sync::Arc;

        let (state, _disk_writer) = AppState::new_for_testing();
        let state = Arc::new(state);

        let mut session = SessionBinFactor::default();
        let first = session.resolve(3008, 3008, Resolution::Qhd1440);
        assert_eq!(first, 2, "a 3008x3008 sensor halves into the 1440 box");

        // A phone arrives, then an eyepiece, then both leave.
        {
            let _phone = ViewerGuard::new(Arc::clone(&state.main_stream), StreamKind::Jpeg);
            assert_eq!(session.resolve(3008, 3008, Resolution::Qhd1440), first);
            let _eyepiece = ViewerGuard::new(Arc::clone(&state.main_stream), StreamKind::Lossless);
            assert_eq!(session.resolve(3008, 3008, Resolution::Qhd1440), first);
        }
        assert_eq!(session.resolve(3008, 3008, Resolution::Qhd1440), first);
    }

    /// The two things the observer *does* control still re-solve it.
    #[test]
    fn a_shape_or_setting_change_re_resolves_the_bin_factor() {
        let mut session = SessionBinFactor::default();
        assert_eq!(session.resolve(3008, 3008, Resolution::Native), 1);
        assert_eq!(
            session.resolve(3008, 3008, Resolution::Hd1080),
            2,
            "the observer asked for a cheaper preview"
        );
        assert_eq!(
            session.resolve(1504, 1504, Resolution::Hd1080),
            1,
            "hardware binning already halved the frame; binning again would go under 1080"
        );
    }

    /// How far binning moves the tone curve, as a number rather than an assumption.
    /// Binning isn't neutral: the stretch solves from median/MAD, and a 2x2 box average
    /// roughly halves MAD, moving the black point and curve — why [`SessionBinFactor`]
    /// holds the factor for the session rather than tracking connected clients (a phone
    /// opening a tab would re-grade the picture for everyone). The bound is
    /// deliberately loose: it exists to keep the number tracked and catch the shift
    /// *growing*, not to claim it's small — tighten it if a change makes the solve less
    /// resolution-sensitive.
    #[test]
    fn binning_moves_the_tone_curve_by_a_bounded_amount() {
        use night_amplifier_core::frame::Frame;
        use crate::capture::pipeline::process_preview_frame;
        use crate::state::CaptureSettings;

        // A light-pollution gradient with read noise — the shape the solver is for.
        let (w, h) = (1200usize, 1200usize);
        let mut seed = 0x51A2_B3C4u32;
        let mut rand = move || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / 16_777_216.0
        };
        let mut frame = Frame::zeros(w, h, 3).unwrap();
        for y in 0..h {
            for x in 0..w {
                let grad = 0.02 + 0.06 * (x as f32 / w as f32) + 0.03 * (y as f32 / h as f32);
                for c in 0..3 {
                    frame.set_pixel(x, y, c, grad + (rand() - 0.5) * 0.02);
                }
            }
        }
        // Stars, so the solve has real structure above the sky rather than only noise.
        for _ in 0..400 {
            let cx = (rand() * (w - 16) as f32) as usize + 8;
            let cy = (rand() * (h - 16) as f32) as usize + 8;
            let peak = 0.2 + rand() * 0.7;
            for dy in 0..7usize {
                for dx in 0..7usize {
                    let (x, y) = (cx + dx - 3, cy + dy - 3);
                    let d2 = (dx as f32 - 3.0).powi(2) + (dy as f32 - 3.0).powi(2);
                    let v = peak * (-d2 / 2.6).exp();
                    for c in 0..3 {
                        let cur = frame.get_pixel(x, y, c);
                        frame.set_pixel(x, y, c, (cur + v).min(1.0));
                    }
                }
            }
        }

        // Background removal on, as the measurement was taken: the plugin is Pro's, so a
        // plane through the fixture's own gradient (the sky's base level left, as the
        // model's gradient-only mode leaves it) stands in for it at both sizes.
        let settings = CaptureSettings { background_subtraction: true, ..CaptureSettings::default() };
        let plugins = night_amplifier_core::plugins::Plugins::none()
            .with_background(std::sync::Arc::new(night_amplifier_core::plugins::testing::FakeBackground::sloped(0.0, 0.06, 0.03)))
            .always_licensed();
        let mut full = frame.clone();
        let mut binned = frame.downsample(2).unwrap();

        let full_stretch = process_preview_frame(&mut full, &settings, &plugins).unwrap().stretch_result;
        let binned_stretch = process_preview_frame(&mut binned, &settings, &plugins).unwrap().stretch_result;

        let full_lut = full_stretch.expect("full-resolution stretch").scale_lut;
        let binned_lut = binned_stretch.expect("binned stretch").scale_lut;
        let worst = full_lut
            .entries()
            .iter()
            .zip(binned_lut.entries())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);

        // Measured on this fixture: gain 2.7351 -> 3.4380 at the 1 % input point
        // (+25.7 %) and 5.0621 -> 5.8775 at 10 % (+16.1 %), with the curve unchanged by
        // mid-tones. Shadows are exactly where an EAA viewer is looking.
        let sample = |lut: &night_amplifier_core::render::stretch::ScaleLut, t: f32| {
            lut[night_amplifier_core::render::stretch::scale_lut_position(t).0]
        };
        eprintln!(
            "curve at 1%/10%/50%: full {:.4}/{:.4}/{:.4}  binned {:.4}/{:.4}/{:.4}  worst {worst:.4}",
            sample(&full_lut, 0.01),
            sample(&full_lut, 0.10),
            sample(&full_lut, 0.50),
            sample(&binned_lut, 0.01),
            sample(&binned_lut, 0.10),
            sample(&binned_lut, 0.50),
        );

        assert!(
            worst > 0.1,
            "binning no longer moves the tone curve ({worst:.4}) — if the solve has been \
             made resolution-independent, tighten this bound rather than deleting it"
        );
        // 1.06 when SessionBinFactor was introduced; 9.85 since background removal takes
        // the whole gradient (2026-10-17): the 30 % it used to leave dominated this
        // fixture's MAD identically at both sizes, masking the noise the 2x2 box halves.
        // Real stacks moved both ways (worst point, 0.7 -> 1.0: M101 89 -> 120, fireworks
        // 108 -> 7, Cat's Eye 11 -> 11), and the session holds its bin, so nothing flips.
        // 12.37 at Black level 0 %, the default since 2026-10-20 (9.85 was at 30 %): the
        // brighter sky target spends more gain in the shadows at both sizes. 12.51 with
        // the plane standing in for the model (2026-12-13), which leaves the sky noise alone.
        assert!(
            worst < 13.5,
            "binning moved the tone curve by {worst:.4}, up from the 12.51 measured at the \
             shipped Black level"
        );
    }

    /// Binning must never take the frame below what a client asked for — that is the
    /// whole safety property, and every other case is an optimisation on top of it.
    #[test]
    fn preview_binning_never_goes_under_the_requested_box() {
        use super::preview_bin_factor;

        // IMX533, 3008x3008. The 4K box does not survive a halving (1504 < 2160), so
        // it must bin by 1 — this is the traced configuration, and it saves nothing.
        assert_eq!(preview_bin_factor(3008, 3008, (3840, 2160)), 1);
        assert_eq!(preview_bin_factor(3008, 3008, (2560, 2160)), 1);

        // A 1440p or 1080p box leaves room for one halving: 1504 clears both.
        assert_eq!(preview_bin_factor(3008, 3008, (2560, 1440)), 2);
        assert_eq!(preview_bin_factor(3008, 3008, (1920, 1080)), 2);

        // IMX464, 2712x1538 — the short edge is what binds. 1356x769 is under 1080, so
        // even the smallest box cannot bin this sensor.
        assert_eq!(preview_bin_factor(2712, 1538, (1920, 1080)), 1);
    }

    /// The exact boundary, in both directions, on a frame where one more pixel decides
    /// it. An off-by-one here is a preview served below the resolution its client asked
    /// for, which no test downstream of the encoder would catch.
    #[test]
    fn preview_binning_is_exact_at_the_boundary() {
        use super::preview_bin_factor;

        assert_eq!(
            preview_bin_factor(2160, 2160, (1080, 1080)),
            2,
            "2160 / 2 == 1080 exactly, which still covers the box"
        );
        assert_eq!(
            preview_bin_factor(2159, 2159, (1080, 1080)),
            1,
            "one pixel short of twice the box must not bin"
        );
    }

    /// A frame far larger than anything asked for still stops at the cap, and a
    /// degenerate box cannot produce a divide-by-zero or an unbounded factor.
    #[test]
    fn preview_binning_is_bounded() {
        use super::preview_bin_factor;

        assert_eq!(preview_bin_factor(16_000, 16_000, (1920, 1080)), 4);
        assert_eq!(preview_bin_factor(3008, 3008, (0, 0)), 1);
    }

    #[test]
    fn test_drain_to_latest_single_frame() {
        let (tx, rx) = std::sync::mpsc::sync_channel::<super::StackedFrame>(8);

        let settings = crate::state::CaptureSettings::default();
        let frame = night_amplifier_core::frame::Frame::zeros(4, 4, 3).unwrap();
        let msg = super::StackedFrame {
            noise: None,
            display_frame: std::sync::Arc::new(frame),
            showing_stack: true,
            was_stacked: true,
            frame_number: 1,
            settings: settings.into(),
            stack_depth: 0,
            stack_generation: 0,
            crop: None,
            star_fwhm: None,
        };

        // No extra messages — should return initial
        let (result, skipped) = super::drain_to_latest(msg, &rx);
        assert!(result.was_stacked);
        assert_eq!(skipped, 0);
        drop(tx);
    }

    #[test]
    fn test_drain_to_latest_multiple_frames() {
        let (tx, rx) = std::sync::mpsc::sync_channel::<super::StackedFrame>(8);

        let settings = crate::state::CaptureSettings::default();
        let initial = super::StackedFrame {
            noise: None,
            display_frame: Arc::new(night_amplifier_core::frame::Frame::zeros(4, 4, 3).unwrap()),
            showing_stack: false,
            was_stacked: false,
            frame_number: 0,
            settings: settings.clone().into(),
            stack_depth: 0,
            stack_generation: 0,
            crop: None,
            star_fwhm: None,
        };

        // Queue additional frames
        for n in 0..3 {
            let msg = super::StackedFrame {
                noise: None,
                display_frame: Arc::new(night_amplifier_core::frame::Frame::zeros(4, 4, 3).unwrap()),
                showing_stack: false,
                was_stacked: false,
                frame_number: n + 1,
                settings: settings.clone().into(),
                stack_depth: 0,
                stack_generation: 0,
                crop: None,
                star_fwhm: None,
            };
            tx.send(msg).unwrap();
        }
        // Last frame is the "latest"
        let last = super::StackedFrame {
            noise: None,
            display_frame: Arc::new(night_amplifier_core::frame::Frame::filled(4, 4, 3, 1.0).unwrap()),
            showing_stack: true,
            was_stacked: true,
            frame_number: 4,
            settings: settings.clone().into(),
            stack_depth: 0,
            stack_generation: 0,
            crop: None,
            star_fwhm: None,
        };
        tx.send(last).unwrap();

        let (result, skipped) = super::drain_to_latest(initial, &rx);
        // Should get the last frame (was_stacked = true, filled with 1.0)
        assert!(result.was_stacked);
        assert!(result.display_frame.get_pixel(0, 0, 0) > 0.9);
        // The initial frame plus the three queued ones were all superseded.
        assert_eq!(skipped, 4);
        drop(tx);
    }

    /// A flat disc of `radius`, patched with darker maria, in the raw IMX533 Moon's colour.
    fn moon_frame(radius: f32) -> night_amplifier_core::frame::Frame {
        const RAW: [f32; 3] = [0.944, 1.0, 0.487];
        let (w, h) = (600, 500);
        let mut frame = night_amplifier_core::frame::Frame::zeros(w, h, 3).unwrap();
        for y in 0..h {
            for x in 0..w {
                let r = (x as f32 - 300.0).hypot(y as f32 - 250.0) / radius;
                let mut level = if r < 1.0 { 0.5 } else { 0.0 };
                let (u, v) = (x as f32 / radius * 6.0, y as f32 / radius * 6.0);
                if r < 1.0 && (u.sin() * (v * 1.3).cos()) > 0.35 {
                    level *= 0.72;
                }
                for (c, t) in RAW.iter().enumerate() {
                    frame.set_pixel(x, y, c, (level + 0.002) * t);
                }
            }
        }
        frame
    }

    fn rendered_planetary(
        frame: &mut night_amplifier_core::frame::Frame,
        settings: &crate::state::CaptureSettings,
    ) -> crate::capture::pipeline::PreviewRender {
        crate::capture::pipeline::process_preview_frame_with_analysis(
            frame,
            settings,
            &night_amplifier_core::plugins::Plugins::none(),
            super::AnalysisContext { showing_stack: false, stack_depth: 1 },
            &mut super::PreviewAnalysis::new(),
        )
        .unwrap()
    }

    /// Planetary showing the Moon: the first frame calibrates the imaging camera's balance,
    /// announced once; nothing within the period; and through the balance it set, the same
    /// Moon proposes nothing more.
    #[test]
    fn the_moon_on_screen_calibrates_the_camera_once_and_then_holds() {
        use crate::state::{AppState, CaptureSettings};
        use night_amplifier_core::render::planetary::{DaylightBalance, DaylightBalanceSource, MOON_COLOUR};
        use night_amplifier_core::stacking::StackingType;
        use std::time::{Duration, Instant};

        let (state, _disk_writer) = AppState::new_for_testing();
        state.settings.update(|settings| settings.stacking_type = StackingType::Planetary);
        let mut events = state.events.subscribe();
        let settings = CaptureSettings::clone(&state.settings.snapshot());
        assert_eq!(settings.daylight_balance, DaylightBalance::PRIOR, "a fresh profile renders through the prior");
        let mut tracker = super::DaylightTracker::default();
        let start = Instant::now();

        let mut frame = moon_frame(180.0);
        let rendered = rendered_planetary(&mut frame, &settings);
        super::track_daylight_balance(&state, &mut tracker, (&frame, 1), &rendered, start);

        let saved = state.settings.snapshot();
        assert_eq!(saved.daylight_balance_source, DaylightBalanceSource::Moon);
        let expected = DaylightBalance { red: MOON_COLOUR[0] / 0.944, green: 1.0, blue: MOON_COLOUR[2] / 0.487 }.sanitized();
        assert!(!saved.daylight_balance.differs_from(&expected, 0.03), "{:?} against {expected:?}", saved.daylight_balance);
        assert!(matches!(events.try_recv(), Ok(crate::events::ServerEvent::SettingsUpdated)));

        // The same frame a second later: not due.
        super::track_daylight_balance(&state, &mut tracker, (&frame, 1), &rendered, start + Duration::from_secs(1));
        assert!(events.try_recv().is_err());

        // Rendered through the balance it set, two seconds on: within the dead band, nothing saved.
        let mut frame = moon_frame(180.0);
        let rendered = rendered_planetary(&mut frame, &CaptureSettings::clone(&saved));
        assert_eq!(rendered.pipeline_config.daylight_balance, saved.daylight_balance);
        super::track_daylight_balance(&state, &mut tracker, (&frame, 1), &rendered, start + Duration::from_secs(2));
        assert!(events.try_recv().is_err(), "the same Moon through its own balance changes nothing");
        assert_eq!(state.settings.snapshot().daylight_balance, saved.daylight_balance);
    }

    /// Deep Sky, a mono frame and a planet leave the balance alone.
    #[test]
    fn nothing_but_the_moon_in_planetary_touches_the_balance() {
        use crate::state::{AppState, CaptureSettings};
        use night_amplifier_core::render::planetary::DaylightBalanceSource;
        use night_amplifier_core::stacking::StackingType;
        use std::time::Instant;

        let (state, _disk_writer) = AppState::new_for_testing();
        let mut tracker = super::DaylightTracker::default();

        let deep_sky = CaptureSettings::default();
        let mut frame = moon_frame(180.0);
        let rendered = rendered_planetary(&mut frame, &deep_sky);
        super::track_daylight_balance(&state, &mut tracker, (&frame, 1), &rendered, Instant::now());
        assert_eq!(state.settings.snapshot().daylight_balance_source, DaylightBalanceSource::Prior, "Deep Sky");

        let planetary = CaptureSettings { stacking_type: StackingType::Planetary, ..Default::default() };
        let mut speck = moon_frame(40.0);
        let rendered = rendered_planetary(&mut speck, &planetary);
        super::track_daylight_balance(&state, &mut tracker, (&speck, 1), &rendered, Instant::now());
        assert_eq!(state.settings.snapshot().daylight_balance_source, DaylightBalanceSource::Prior, "a speck");
    }

    /// With the stretch off no levels come with the frame, and the Moon is still read; binned
    /// by the preview, its size counts in sensor pixels: 100 px shown is a 200 px Moon at bin 2.
    #[test]
    fn the_moon_is_read_with_the_stretch_off_and_through_the_preview_bin() {
        use crate::state::{AppState, CaptureSettings};
        use night_amplifier_core::render::planetary::DaylightBalanceSource;
        use night_amplifier_core::stacking::StackingType;
        use std::time::Instant;

        let source = |state: &AppState| state.settings.snapshot().daylight_balance_source;
        for (auto_stretch, radius, bin) in [(false, 180.0, 1), (true, 50.0, 2)] {
            let (state, _disk_writer) = AppState::new_for_testing();
            let settings = CaptureSettings { stacking_type: StackingType::Planetary, auto_stretch, ..Default::default() };
            let mut frame = moon_frame(radius);
            let rendered = rendered_planetary(&mut frame, &settings);
            assert_eq!(rendered.levels.is_some(), auto_stretch);
            if bin > 1 {
                super::track_daylight_balance(&state, &mut super::DaylightTracker::default(), (&frame, 1), &rendered, Instant::now());
                assert_eq!(source(&state), DaylightBalanceSource::Prior, "100 px unbinned is a speck");
            }
            super::track_daylight_balance(&state, &mut super::DaylightTracker::default(), (&frame, bin), &rendered, Instant::now());
            assert_eq!(source(&state), DaylightBalanceSource::Moon, "stretch {auto_stretch}, bin {bin}");
        }
    }
}

#[cfg(test)]
#[path = "render_task_stream_tests.rs"]
mod stream_tests;

#[cfg(test)]
#[path = "render_task_crop_tests.rs"]
mod crop_tests;
