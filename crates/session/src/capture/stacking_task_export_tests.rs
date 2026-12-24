//! The saved stack on disk, through the stacking task's own export and a real disk writer:
//! cropped FITS and PNG with `auto_crop` on, the whole stack with it off.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{save_stacked_result, StackCrop};
use crate::capture::storage::FinalStack;
use crate::capture::context::{LiveStacker, StackSettings, StackingContext};
use crate::state::{AppState, CameraRole, CaptureSettings, ConnectedCameraInfo, ShownStack};
use night_amplifier_core::disk_writer::WritingSessionType;
use night_amplifier_core::frame::Frame;
use night_amplifier_core::registration::AffineTransform;

/// A 128² colour stack, deep enough to be cropped: a reference and subs whose leftmost 8 px
/// fell outside the warp, over a gradient sky so the PNG's render has something to measure.
fn drifted_stack() -> StackingContext {
    let size = 128;
    let settings = StackSettings::of(&CaptureSettings::default(), &night_amplifier_core::plugins::Plugins::none());
    let mut sky = Frame::zeros(size, size, 3).unwrap();
    for c in 0..3 {
        for y in 0..size {
            for x in 0..size {
                sky.set_pixel(x, y, c, 0.05 + 0.1 * x as f32 / size as f32 + 0.002 * ((x * 7 + y * 13) % 5) as f32);
            }
        }
    }
    let mut drifted = sky.clone();
    for c in 0..3 {
        for y in 0..size {
            for x in 0..8 {
                drifted.set_pixel(x, y, c, 0.0); // the warp border's value
            }
        }
    }
    let mut ctx = StackingContext::new(size, size, 3, &settings).expect("context");
    ctx.stacker.add_reference(&sky).unwrap();
    for _ in 1..night_amplifier_core::stacking::MIN_CROP_DEPTH {
        ctx.stacker.add_frame(&drifted, &AffineTransform::identity()).unwrap();
    }
    ctx
}

struct Saved {
    fits: Frame,
    /// `XORGSUBF`/`YORGSUBF`, when the header carries them.
    origin: Option<(i64, i64)>,
    png: image::RgbImage,
}

/// The value of an integer card in a FITS file's headers, read from the raw 80-byte cards.
fn card(bytes: &[u8], keyword: &str) -> Option<i64> {
    bytes.chunks(80).find_map(|card| {
        let card = std::str::from_utf8(card).ok()?;
        let (key, value) = card.split_once('=')?;
        (key.trim() == keyword).then(|| value.split('/').next().unwrap().trim().parse().ok())?
    })
}

fn file_ending(dir: &Path, suffix: &str) -> PathBuf {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.to_string_lossy().ends_with(suffix))
        .unwrap_or_else(|| panic!("no *{suffix} in {dir:?}"))
}

fn install_camera(state: &AppState) {
    let info = night_amplifier_core::camera::CameraInfo { name: "Mock".into(), ..Default::default() };
    let role = CameraRole::Main;
    let camera = ConnectedCameraInfo { id: "mock_0".into(), provider: "Mock".into(), index: 0, role, info };
    state.roster.install(camera, false);
}

/// Ends a stacking session the way the stacking task does, with `auto_crop` set to `on`.
fn save(ctx: &StackingContext, on: bool) -> (Saved, CaptureSettings) {
    save_through(ctx, on, None)
}

/// [`save`], the render task having shown the stack as `shown`.
fn save_through(ctx: &StackingContext, on: bool, shown: Option<ShownStack>) -> (Saved, CaptureSettings) {
    save_with(ctx, on, shown, night_amplifier_core::plugins::Plugins::installed(), |_| ())
}

/// [`save_through`] with `plugins`, on a state `prepare` has set up.
fn save_with(
    ctx: &StackingContext,
    on: bool,
    shown: Option<ShownStack>,
    plugins: night_amplifier_core::plugins::Plugins,
    prepare: impl FnOnce(&AppState),
) -> (Saved, CaptureSettings) {
    let (mut state, writer) = AppState::new_for_testing();
    state.plugins = plugins;
    prepare(&state);
    let state = Arc::new(state);
    let writer = std::thread::spawn(move || writer.run());
    let captures = state.disk_writer.raw_dir().parent().unwrap().to_path_buf();
    state.settings.update(|s| {
        s.stacking = true;
        s.wanderer_mode = false;
        s.save_stacked_image = true;
        s.auto_crop = on;
        s.background_subtraction = true;
    });
    install_camera(&state);
    state.frame_captured(true, true, None);
    state.disk_writer.start_session(WritingSessionType::IndividualFrames, "-stacking").unwrap();

    if let Some(shown) = shown {
        state.stack_noise.publish(0, shown.crop, shown.window);
    }
    save_stacked_result(&state, Some(ctx as &dyn LiveStacker), &mut StackCrop::new(), 0, crate::capture::storage::StackEnd::Capture);

    let settings = (*state.settings.snapshot()).clone();
    state.disk_writer.end_session();
    drop(state);
    writer.join().unwrap();

    let stacked = captures.join("stacked");
    let fits_path = file_ending(&stacked, ".fits");
    let bytes = std::fs::read(&fits_path).unwrap();
    let saved = Saved {
        fits: night_amplifier_core::fits::read_frame(&fits_path).unwrap(),
        origin: card(&bytes, "XORGSUBF").zip(card(&bytes, "YORGSUBF")),
        png: image::open(file_ending(&stacked, "_stretched.png")).unwrap().to_rgb8(),
    };
    std::fs::remove_dir_all(&captures).ok();
    (saved, settings)
}

#[test]
fn the_saved_stack_is_cropped_with_the_setting_on() {
    let ctx = drifted_stack();
    let (saved, _) = save(&ctx, true);

    assert_eq!((saved.fits.width(), saved.fits.height()), (120, 128));
    assert_eq!(saved.origin, Some((8, 0)));
    assert_eq!(saved.png.dimensions(), (120, 128));
}

/// With the setting off the files are what they were before `auto_crop` existed: the whole
/// stack, no origin card, and the PNG the export renders from the uncropped accumulator.
#[test]
fn the_saved_stack_is_whole_with_the_setting_off() {
    let ctx = drifted_stack();
    let (saved, settings) = save(&ctx, false);

    assert_eq!((saved.fits.width(), saved.fits.height()), (128, 128));
    assert_eq!(saved.origin, None);

    let (whole, coverage) = ctx.snapshot().unwrap();
    let (expected, w, h) = crate::capture::storage::render_stacked_png(
        FinalStack { coverage, ..FinalStack::bare(whole, ctx.depth()) },
        &settings,
        &night_amplifier_core::plugins::Plugins::installed(),
    )
    .unwrap();
    assert_eq!(saved.png.dimensions(), (w, h));
    assert!(saved.png.as_raw() == &expected, "the saved PNG is not the uncropped stack's render");
}

/// The saved stack is the live view's picture: cut to the crop the render task last showed
/// (here not the one the tracker would decide, at x 8), and rendered through the noise window
/// it carried the stack's figure through as that crop moved, not the final crop's own MAD.
#[test]
fn the_saved_stack_is_the_live_view_s_crop_through_its_noise_window() {
    use night_amplifier_core::stacking::CropRect;
    let ctx = drifted_stack();
    let crop = CropRect { x: 16, y: 8, width: 96, height: 112 };
    let (plain, settings) = save_through(&ctx, true, Some(ShownStack { crop: Some(crop), window: 1.0 }));
    let (through, _) = save_through(&ctx, true, Some(ShownStack { crop: Some(crop), window: 0.8 }));
    assert_eq!((through.origin, through.png.dimensions()), (Some((16, 8)), (96, 112)), "the crop the live view showed");
    assert!(plain.png.as_raw() != through.png.as_raw(), "the window did not reach the saved PNG");

    let (mut whole, coverage) = ctx.snapshot().unwrap();
    let coverage = crate::capture::stack_crop::crop_stack(&mut whole, coverage.as_ref(), &crop).unwrap();
    let plugins = night_amplifier_core::plugins::Plugins::installed();
    let stack = FinalStack { coverage, noise_window: 0.8, ..FinalStack::bare(whole, ctx.depth()) };
    let (expected, _, _) = crate::capture::storage::render_stacked_png(stack, &settings, &plugins).unwrap();
    assert!(through.png.as_raw() == &expected, "the saved PNG is not the stack's render through its window");
}

/// The catalog objects the live view keeps the background model out of: the PNG and the FITS
/// once had it fitted across them, taking part of a frame-filling nebula for sky.
#[test]
fn the_saved_files_keep_the_live_view_s_protected_objects() {
    use crate::capture::field_solve::FIRST_DEPTH;
    use night_amplifier_core::background::{BackgroundConfig, BackgroundModel, BackgroundPlugin, ProtectedRegion};
    use night_amplifier_core::plugins::{testing::FakeBackground, Plugins};
    use std::sync::Mutex;

    /// What each fit was told to keep out of: `[frame width, cx, cy]` of its one region.
    #[derive(Default)]
    struct Recorder(Mutex<Vec<[f32; 3]>>);
    impl BackgroundPlugin for Recorder {
        fn estimate(&self, frame: &Frame, config: &BackgroundConfig) -> night_amplifier_core::error::Result<Box<dyn BackgroundModel>> {
            let region = config.protection.as_ref().expect("a protected fit").regions[0];
            self.0.lock().unwrap().push([frame.width() as f32, region.cx, region.cy]);
            FakeBackground::flat(0.0).estimate(frame, config)
        }
    }

    let recorder = Arc::new(Recorder::default());
    let plugins = Plugins::none().with_background(Arc::clone(&recorder)).always_licensed();
    let solved = |state: &AppState| {
        let ticket = state.field_solve.claim(FIRST_DEPTH).expect("a stack this deep is solved");
        let nebula = ProtectedRegion { cx: 60.0, cy: 50.0, semi_major: 20.0, semi_minor: 10.0, angle: 0.0 };
        state.field_solve.finish(ticket, Ok(vec![nebula]), (128, 128), FIRST_DEPTH);
    };
    save_with(&drifted_stack(), true, None, plugins, solved);

    // Cropped at x 8: the footprint moves with the pixels it covers.
    let fits = recorder.0.lock().unwrap();
    assert_eq!(*fits, vec![[120.0, 52.0, 50.0]; 2], "the FITS's fit and the PNG's");
}

/// The night's one irreplaceable output: a stack that cannot be read is told to the observer.
#[test]
fn a_stack_that_cannot_be_read_is_reported() {
    use crate::capture::context::{LiveStackError, StubComet, CometStacker};
    use crate::capture::frame_gate::FrameAdmission;
    use night_amplifier_core::error::StackError;
    use night_amplifier_core::frame::NoiseField;
    use night_amplifier_core::stacking::StackingType;

    /// A stub comet stack of one sub, whose accumulator then breaks.
    struct Broken(CometStacker);
    impl LiveStacker for Broken {
        fn kind(&self) -> StackingType {
            self.0.kind()
        }
        fn geometry(&self) -> (usize, usize, usize) {
            self.0.geometry()
        }
        fn depth(&self) -> usize {
            self.0.depth()
        }
        fn has_reference(&self) -> bool {
            self.0.has_reference()
        }
        fn apply_settings(&mut self, _: &StackSettings) {}
        fn set_reference(&mut self, frame: &Frame) -> Result<(), LiveStackError> {
            self.0.set_reference(frame)
        }
        fn offer(&mut self, frame: &Frame, settings: &StackSettings) -> Result<FrameAdmission, LiveStackError> {
            self.0.offer(frame, settings)
        }
        fn snapshot(&self) -> Result<(Frame, Option<NoiseField>), LiveStackError> {
            Err(StackError::InvalidConfiguration("out of memory".into()).into())
        }
    }

    let (state, _writer) = AppState::new_for_testing();
    let state = Arc::new(state);
    install_camera(&state);
    state.settings.update(|s| {
        s.stacking = true;
        s.wanderer_mode = false;
        s.save_stacked_image = true;
    });
    let mut events = state.subscribe_events();
    let mut errors = move || {
        std::iter::from_fn(|| events.try_recv().ok())
            .filter_map(|event| match event {
                crate::events::ServerEvent::Error { message } => Some(message),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let mut stack = Broken(CometStacker::from_context(Box::new(StubComet::new(8, 8, 1))));
    let end = crate::capture::storage::StackEnd::Capture;

    save_stacked_result(&state, Some(&stack), &mut StackCrop::new(), 0, end);
    assert_eq!(errors(), Vec::<String>::new(), "a capture that never got a reference has nothing to lose");

    stack.set_reference(&Frame::filled(8, 8, 1, 0.1).unwrap()).unwrap();
    save_stacked_result(&state, Some(&stack), &mut StackCrop::new(), 0, end);
    let told = errors();
    assert!(matches!(&told[..], [one] if one.starts_with("The stack was not saved: ")), "{told:?}");
}
