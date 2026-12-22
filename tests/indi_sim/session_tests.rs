//! The application layer through a real driver: discovery, detection, Connect, a capture
//! saved to disk, and both camera roles, at the shipped timings. The state is
//! `AppState::new_for_testing`'s: no vendor SDK, no saved settings, only this server.

use std::sync::Arc;
use std::time::Duration;

use fitsio::hdu::HduInfo;
use night_amplifier::session::camera::lifecycle::WarmupPolicy;
use night_amplifier::session::events::ServerEvent;
use night_amplifier::session::services::{CameraService, CaptureService, IndiService};
use night_amplifier::session::state::{
    AppState, CameraRole, CaptureState, IndiDetectionConfig, IndiDetectionStatus, IndiServerMode, IndiServerSource,
    RawFrameSaving,
};
use tokio::time::Instant;

use super::harness::{Driver, IndiSim, GUIDE_CCD, READY_WITHIN};
use super::oracle::median;

pub const CCD: &str = "CCD Simulator";

/// A state whose INDI server is `sim`'s, saving every live-view frame, with its own disk
/// writer running.
pub fn rig(sim: &IndiSim) -> Arc<AppState> {
    let (state, writer) = AppState::new_for_testing();
    std::thread::spawn(move || writer.run());
    state.settings.update(|settings| {
        settings.indi_server_mode = IndiServerMode::Manual;
        settings.indi_server_host = "127.0.0.1".into();
        settings.indi_server_port = sim.port();
        settings.exposure_us = 100_000;
        settings.stacking = false;
        settings.raw_frame_saving = RawFrameSaving { live_view: true, ..RawFrameSaving::default() };
    });
    Arc::new(state)
}

/// Waits for `ready`, panicking with `what` after `budget`.
pub async fn eventually(what: &str, budget: Duration, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + budget;
    while !ready() {
        assert!(Instant::now() < deadline, "{what}: not within {budget:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Disconnects every camera without a warm-up, so the next test's server is not held.
pub async fn teardown(state: &Arc<AppState>) {
    CaptureService::stop_capture(state).await;
    for role in CameraRole::all() {
        if let Some(camera) = state.camera_in_role(role) {
            let _ = CameraService::disconnect_camera(state, &camera.id, WarmupPolicy::Skip).await;
        }
    }
}

/// Every raw FITS the state saved, oldest first.
fn saved_frames(state: &AppState) -> Vec<std::path::PathBuf> {
    let sessions = std::fs::read_dir(state.disk_writer.raw_dir()).into_iter().flatten().flatten();
    let mut frames: Vec<_> = sessions
        .flat_map(|session| std::fs::read_dir(session.path()).into_iter().flatten().flatten())
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "fits"))
        .collect();
    frames.sort();
    frames
}

/// `(width, height, samples)` of a saved frame as cfitsio reads it.
fn read_saved(path: &std::path::Path) -> (usize, usize, Vec<u16>) {
    let mut file = fitsio::FitsFile::open(path).expect("cfitsio opens the saved frame");
    let hdu = file.primary_hdu().expect("a primary HDU");
    let HduInfo::ImageInfo { shape, .. } = &hdu.info else { panic!("not an image") };
    let (height, width) = (shape[0], shape[1]);
    (width, height, hdu.read_image(&mut file).expect("the saved samples"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn discovery_lists_the_simulator_as_indi_0() {
    let sim = IndiSim::with(&[Driver::Ccd, Driver::Telescope]).await;
    let state = rig(&sim);
    let mut events = state.subscribe_events();

    CameraService::list_cameras(&state).await;
    let discovered = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            if let Ok(ServerEvent::CameraDiscovered { camera }) = events.recv().await {
                return camera;
            }
        }
    });
    let camera = discovered.await.expect("the simulator's camera was never listed");
    assert_eq!((camera.id.as_str(), camera.name.as_str()), ("indi_0", CCD));
    let listed: Vec<_> = CameraService::list_known_cameras(&state).await.into_iter().map(|c| c.id).collect();
    assert!(listed.contains(&"indi_0".to_string()), "{listed:?}");
    assert!(!listed.contains(&"indi_1".to_string()), "the mount is not a camera: {listed:?}");
}

/// Automatic mode adopts the simulator: a libindi driver proves it is INDI.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn auto_detection_adopts_the_simulator() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let (mut state, _writer) = AppState::new_for_testing();
    state.indi_config = IndiDetectionConfig {
        defaults: vec![("127.0.0.1".into(), sim.port(), IndiServerSource::Localhost)],
        ..IndiDetectionConfig::isolated()
    };
    let state = Arc::new(state);

    IndiService::detect_and_adopt(&state).await;
    let settings = state.settings.snapshot();
    assert_eq!((settings.indi_server_mode, settings.indi_server_port), (IndiServerMode::Auto, sim.port()));
    let found = IndiDetectionStatus::Found { host: "127.0.0.1".into(), port: sim.port(), cameras: 1 };
    assert_eq!(state.indi_detection.status(), found);
}

/// An indiserver running no driver (an idle INDI Web Manager) proves nothing: unverified,
/// never adopted, the saved server kept.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn an_idle_server_is_never_adopted() {
    let sim = IndiSim::idle().await;
    let (mut state, _writer) = AppState::new_for_testing();
    state.indi_config = IndiDetectionConfig {
        defaults: vec![("127.0.0.1".into(), sim.port(), IndiServerSource::Localhost)],
        ..IndiDetectionConfig::isolated()
    };
    let saved = state.settings.snapshot().indi_server_port;
    let state = Arc::new(state);

    IndiService::detect_and_adopt(&state).await;
    assert_eq!(state.indi_detection.status(), IndiDetectionStatus::NotFound);
    assert_eq!(state.settings.snapshot().indi_server_port, saved);
}

/// Connect, capture, Stop: frames are delivered, saved, and read back as the driver's
/// values — the decode checked end to end, through the writer.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_capture_delivers_frames_and_saves_them_as_read() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let state = rig(&sim);

    let connected = CameraService::connect_camera(&state, "indi_0", CameraRole::Main).await.unwrap();
    assert_eq!((connected.provider.as_str(), connected.info.name.as_str()), ("indi", CCD));
    assert_eq!((connected.info.max_width, connected.info.max_height), (1280, 1024));
    CaptureService::start_capture(&state, None).await.unwrap();
    eventually("ten frames delivered", Duration::from_secs(30), || state.stats.delivered() >= 10).await;
    assert!(state.main_stream.frame_counter() > 0, "nothing reached the live view");
    CaptureService::stop_capture(&state).await;
    eventually("the capture stopped", Duration::from_secs(30), || state.capture_state() == CaptureState::Idle).await;

    let frames = saved_frames(&state);
    assert!(frames.len() >= 5, "{} frames saved", frames.len());
    let (width, height, samples) = read_saved(&frames[0]);
    assert_eq!((width, height), (1280, 1024));
    let level = median(&samples);
    assert!(level < 1000, "a starless frame saved at median {level}");
    teardown(&state).await;
}

/// Two simulated CCDs, one per role: each role exposes its own camera, by name.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn main_and_guide_on_two_simulated_ccds() {
    let sim = IndiSim::with(&[Driver::Ccd, GUIDE_CCD]).await;
    let state = rig(&sim);
    let watcher = sim.client().await;
    let mut guide_frames = watcher.watch_frames(GUIDE_CCD.device()).await;
    let mut main_frames = watcher.watch_frames(CCD).await;

    CameraService::connect_camera(&state, "indi_0", CameraRole::Main).await.unwrap();
    CameraService::connect_camera(&state, "indi_1", CameraRole::Guide).await.unwrap();
    let name = |role| state.camera_in_role(role).map(|c| c.info.name);
    assert_eq!((name(CameraRole::Main).as_deref(), name(CameraRole::Guide).as_deref()), (Some(CCD), Some("Guide Simulator")));

    guide_frames.next(Duration::from_secs(15)).await;
    CaptureService::start_capture(&state, None).await.unwrap();
    main_frames.next(Duration::from_secs(15)).await;
    eventually("main frames delivered", Duration::from_secs(30), || state.stats.delivered() >= 3).await;
    teardown(&state).await;
}

/// Disconnect lets the camera go: a second Connect opens it again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_disconnected_camera_connects_again() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let state = rig(&sim);

    CameraService::connect_camera(&state, "indi_0", CameraRole::Main).await.unwrap();
    CameraService::disconnect_camera(&state, "indi_0", WarmupPolicy::Skip).await.unwrap();
    eventually("the camera let go", Duration::from_secs(15), || state.camera_in_role(CameraRole::Main).is_none()).await;

    CameraService::connect_camera(&state, "indi_0", CameraRole::Main).await.unwrap();
    CaptureService::start_capture(&state, None).await.unwrap();
    eventually("frames after reconnecting", Duration::from_secs(30), || state.stats.delivered() >= 3).await;
    teardown(&state).await;
}

/// Another program shrinks the simulated sensor under a running session: the observer reads
/// the driver's own reason once, the retries are slow, and frames come again once it is back.
/// With a sub stacked it was retried 24 times a second, and nothing said why.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_setting_refused_mid_session_says_why_once_and_captures_again_when_it_is_taken() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let state = rig(&sim);
    CameraService::connect_camera(&state, "indi_0", CameraRole::Main).await.unwrap();
    CaptureService::start_capture(&state, None).await.unwrap();
    eventually("frames", Duration::from_secs(30), || state.stats.delivered() >= 3).await;
    state.stats.frame_captured(true, true);

    let mut events = state.subscribe_events();
    let panel = sim.client().await;
    panel.set_numbers(CCD, "SIMULATOR_SETTINGS", &[("SIM_XRES", 640.0), ("SIM_YRES", 512.0)]).await;
    panel.wait_for(CCD, "shrunk", READY_WITHIN, |d| d.get_number("CCD_FRAME", "WIDTH").is_some_and(|w| w.max == 640.0)).await;
    state.settings.update(|settings| settings.gain += 1);
    let (mut told, mut failed) = (Vec::new(), 0);
    let until = Instant::now() + Duration::from_secs(5);
    while let Ok(Ok(event)) = tokio::time::timeout_at(until, events.recv()).await {
        match event {
            ServerEvent::Error { message } => told.push(message),
            ServerEvent::FrameRejected { .. } => failed += 1,
            _ => {}
        }
    }
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("CCD_FRAME") && told[0].contains("range"), "{told:?}");
    assert!(failed <= 2, "{failed} failed frames in 5 s");
    assert_eq!(state.capture_state(), CaptureState::Capturing);

    panel.set_numbers(CCD, "SIMULATOR_SETTINGS", &[("SIM_XRES", 1280.0), ("SIM_YRES", 1024.0)]).await;
    let before = state.stats.delivered();
    eventually("frames again", Duration::from_secs(15), || state.stats.delivered() >= before + 3).await;
    teardown(&state).await;
}
