//! What ends a stack in the middle of a capture, through the stacking task and a real disk
//! writer. A GoTo: the stack so far is finished (and saved if stacks are), the way there is
//! never stacked, and the new target starts a stack of its own. A comet's nucleus box drawn
//! anew: the same, with nothing left out.

use std::path::PathBuf;
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{run_stacking_task, StackingChannels};
use crate::capture::channel::{CapturedFrame, QueueDepth, StackedFrame};
use crate::capture::context::StubCometPlugin;
use crate::capture::StackingCarryover;
use crate::state::{AppState, CameraRole, CaptureSettings, ConnectedCameraInfo};
use night_amplifier_core::camera::{CameraInfo, ImageFormat, RawFrame, SensorType};
use night_amplifier_core::disk_writer::WritingSessionType;
use night_amplifier_core::planetary::AlignmentRoi;
use night_amplifier_core::plugins::Plugins;
use night_amplifier_core::stacking::StackingType;

const SIZE: usize = 256;
const SUB: Duration = Duration::from_millis(1);

/// A field of 60 stars; another `seed` is another part of the sky.
fn sub_of(seed: u32) -> RawFrame {
    let mut next = seed.wrapping_mul(0x9E37_79B9) | 1;
    let mut random = |range: f32| {
        next ^= next << 13;
        next ^= next >> 17;
        next ^= next << 5;
        next as f32 / u32::MAX as f32 * range
    };
    let mut pixels = vec![600.0_f32; SIZE * SIZE];
    for _ in 0..60 {
        let (x, y, peak) = (12.0 + random(232.0), 12.0 + random(232.0), 9000.0 + random(30000.0));
        for py in (y as usize - 6)..=(y as usize + 6) {
            for px in (x as usize - 6)..=(x as usize + 6) {
                let r2 = (px as f32 - x).powi(2) + (py as f32 - y).powi(2);
                pixels[py * SIZE + px] += peak * (-r2 / 4.5).exp();
            }
        }
    }
    let bytes: Vec<u8> = pixels.iter().flat_map(|v| (v.min(65535.0) as u16).to_le_bytes()).collect();
    RawFrame { data: bytes.into(), width: SIZE as u32, height: SIZE as u32, format: ImageFormat::Raw16 }
}

struct Session {
    state: Arc<AppState>,
    subs: SyncSender<CapturedFrame>,
    shown: Receiver<StackedFrame>,
    render_depth: QueueDepth,
    task: std::thread::JoinHandle<()>,
    writer: std::thread::JoinHandle<()>,
    captures: PathBuf,
    camera: ConnectedCameraInfo,
    sent: u64,
}

impl Session {
    fn start(rt: &tokio::runtime::Runtime, edit: impl FnOnce(&mut CaptureSettings)) -> Self {
        Self::start_with(rt, Plugins::none(), edit)
    }

    fn start_with(rt: &tokio::runtime::Runtime, plugins: Plugins, edit: impl FnOnce(&mut CaptureSettings)) -> Self {
        let (mut state, writer) = AppState::new_for_testing();
        state.plugins = plugins;
        let state = Arc::new(state);
        let writer = std::thread::spawn(move || writer.run());
        let captures = state.disk_writer.raw_dir().parent().unwrap().to_path_buf();
        state.settings.update(|s| {
            s.stacking = true;
            s.wanderer_mode = false;
            s.save_stacked_image = true;
            s.exposure_us = SUB.as_micros() as u64;
            edit(s);
        });
        let info = CameraInfo {
            name: "Mock".into(),
            sensor_type: SensorType::Mono,
            max_width: SIZE as u32,
            max_height: SIZE as u32,
            ..Default::default()
        };
        let camera =
            ConnectedCameraInfo { id: "mock_0".into(), provider: "Mock".into(), index: 0, role: CameraRole::Main, info };
        state.roster.install(camera.clone(), false);
        state.disk_writer.start_session(WritingSessionType::IndividualFrames, "-stacking").unwrap();

        let mut session = Self {
            state,
            subs: sync_channel(1).0,
            shown: sync_channel(1).1,
            render_depth: QueueDepth::default(),
            task: std::thread::spawn(|| {}),
            writer,
            captures,
            camera,
            sent: 0,
        };
        session.run(rt, None);
        session
    }

    /// Starts the stacking task, on the stack an interrupted one left if there is one.
    fn run(&mut self, rt: &tokio::runtime::Runtime, carryover: Option<StackingCarryover>) {
        let (subs, stacking_rx) = sync_channel(4);
        let (render_tx, shown) = sync_channel(4);
        self.render_depth = QueueDepth::default();
        let channels = StackingChannels {
            stacking_rx,
            stacking_depth: QueueDepth::default(),
            render_tx,
            render_depth: self.render_depth.clone(),
            render_capacity: 4,
        };
        let (state, handle) = (Arc::clone(&self.state), rt.handle().clone());
        self.task = std::thread::spawn(move || run_stacking_task(state, channels, handle, carryover));
        (self.subs, self.shown) = (subs, shown);
    }

    /// Ends the task as a camera that dropped out does, parking its stack.
    fn interrupt(&mut self) {
        self.subs = sync_channel(1).0;
        std::mem::replace(&mut self.task, std::thread::spawn(|| {})).join().unwrap();
    }

    /// Runs one sub through the task, and returns what it handed to the renderer.
    fn sub(&mut self, seed: u32, delivered_at: Instant) -> StackedFrame {
        self.sent += 1;
        let message = CapturedFrame {
            frame: Arc::new(sub_of(seed)),
            frame_number: self.sent,
            settings: self.state.settings.snapshot(),
            camera_info: self.camera.clone(),
            delivered_at,
        };
        self.subs.send(message).unwrap();
        let shown = self.shown.recv_timeout(Duration::from_secs(10)).expect("a frame to show");
        // As the render task does: a queue it has not emptied is given no display copy.
        self.render_depth.taken();
        shown
    }

    /// Ends the capture; the stacked FITS files' names and frames, oldest first.
    fn stop(self) -> Vec<String> {
        drop(self.subs);
        self.task.join().unwrap();
        self.state.disk_writer.end_session();
        drop(self.state);
        self.writer.join().unwrap();
        let mut names: Vec<String> = std::fs::read_dir(self.captures.join("stacked"))
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        std::fs::remove_dir_all(&self.captures).ok();
        names.sort();
        names
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread().build().unwrap()
}

#[test]
fn a_goto_finishes_the_stack_and_the_target_starts_its_own() {
    let rt = runtime();
    let mut session = Session::start(&rt, |_| {});
    for _ in 0..3 {
        session.sub(1, Instant::now());
    }
    assert_eq!(session.state.stats.counts().stacked, 3, "precondition: the field stacks");

    session.state.mount.slew_started();
    session.state.mount.slew_moved();
    let moving = session.sub(9, Instant::now());
    assert!(!moving.showing_stack && moving.stack_depth == 0, "the view goes on showing the old field");
    session.state.mount.slew_ended();
    let straddling = session.sub(9, Instant::now() - Duration::from_secs(1));
    assert!(!straddling.showing_stack, "a sub begun before the mount had stopped");
    assert_eq!(session.state.stats.counts().stacked, 0, "neither is in the new stack");
    assert_eq!(session.state.stats.counts().rejected, 0, "nor counted as a bad one");

    for _ in 0..2 {
        session.sub(2, Instant::now() + SUB * 2);
    }
    assert_eq!(session.state.stats.counts().stacked, 2, "the new target stacks from its first sub");

    let names = session.stop();
    let fits: Vec<_> = names.iter().filter(|name| name.ends_with(".fits")).collect();
    let pngs: Vec<_> = names.iter().filter(|name| name.ends_with(".png")).collect();
    assert_eq!((fits.len(), pngs.len()), (2, 2), "one overwrote the other: {names:?}");
    let own = fits.iter().map(|name| name.trim_end_matches(".fits")).min_by_key(|name| name.len()).unwrap();
    for name in &names {
        assert!(name.starts_with(own), "{name} is not filed under its capture");
    }
    for name in fits {
        let png = name.replace(".fits", "_stretched.png");
        assert!(pngs.iter().any(|other| **other == png), "{name} has no picture beside it: {names:?}");
    }
}

/// Behind a limit only its driver knows of. The subs meanwhile are held, as it might have gone.
#[test]
fn a_target_the_mount_refuses_leaves_the_stack_as_it_was() {
    let rt = runtime();
    let mut session = Session::start(&rt, |_| {});
    for _ in 0..3 {
        session.sub(1, Instant::now());
    }
    session.state.mount.slew_started();
    session.sub(1, Instant::now());
    session.state.mount.slew_ended();
    let resumed = session.sub(1, Instant::now());
    assert!(resumed.showing_stack, "the stack is back on screen");
    let counts = session.state.stats.counts();
    assert_eq!((counts.stacked, counts.rejected), (4, 0));
    let names = session.stop();
    assert_eq!(names.len(), 2, "one stack, one FITS and one PNG: {names:?}");
}

/// The camera dropped out, the observer picked another target meanwhile, and the capture
/// resumed: no sub of the new field can join the parked stack, which turned each one away.
#[test]
fn a_stack_parked_over_a_goto_is_not_resumed_on_the_new_field() {
    let rt = runtime();
    let mut session = Session::start(&rt, |_| {});
    for _ in 0..3 {
        session.sub(1, Instant::now());
    }
    session.interrupt();
    session.state.mount.slew_started();
    session.state.mount.slew_moved();
    session.state.mount.slew_ended();
    let carried = session.state.resume.take_stack();
    assert!(carried.is_some(), "precondition: the stack was parked");
    session.run(&rt, carried);

    for _ in 0..3 {
        session.sub(2, Instant::now() + SUB * 2);
    }
    let counts = session.state.stats.counts();
    session.stop();
    assert_eq!((counts.stacked, counts.rejected), (3, 0));
}

/// The setting decides, as it does at Stop; and Wanderer never saves its stack.
#[test]
fn the_finished_stack_is_saved_only_where_stacks_are() {
    let rt = runtime();
    let off: fn(&mut CaptureSettings) = |s| s.save_stacked_image = false;
    let wanderer: fn(&mut CaptureSettings) = |s| s.wanderer_mode = true;
    for edit in [off, wanderer] {
        let mut session = Session::start(&rt, edit);
        for _ in 0..3 {
            session.sub(1, Instant::now());
        }
        session.state.mount.slew_started();
        session.state.mount.slew_moved();
        session.state.mount.slew_ended();
        session.sub(2, Instant::now() + SUB * 2);
        assert_eq!(session.state.stats.counts().stacked, 1, "the stack restarts whatever is saved");
        assert_eq!(session.stop(), Vec::<String>::new());
    }
}

/// The manual has the observer draw the box once the comet is on screen, so mid-stack. The
/// stack once stopped growing there: every later sub was turned away.
#[test]
fn a_nucleus_box_drawn_mid_stack_starts_a_stack_that_grows() {
    let rt = runtime();
    let plugins = Plugins::none().with_comet(Arc::new(StubCometPlugin)).always_licensed();
    let mut session = Session::start_with(&rt, plugins, |s| s.stacking_type = StackingType::Comet);
    let draw = |session: &Session, x| {
        session.state.settings.update(|s| s.comet_roi = Some(AlignmentRoi { x, y: 90, width: 40, height: 40 }));
    };
    for _ in 0..4 {
        session.sub(1, Instant::now());
    }
    draw(&session, 100);
    let first = session.sub(1, Instant::now());
    assert!(!first.showing_stack, "the old stack is gone, the new one is this sub");
    for depth in 2..=6 {
        assert_eq!(session.sub(1, Instant::now()).stack_depth, depth);
    }
    draw(&session, 100);
    assert_eq!(session.sub(1, Instant::now()).stack_depth, 7, "the same box again changes nothing");
    assert_eq!(session.state.stats.counts().stacked, 7);

    let names = session.stop();
    assert_eq!(names.len(), 4, "two stacks, a FITS and a PNG each: {names:?}");
}
