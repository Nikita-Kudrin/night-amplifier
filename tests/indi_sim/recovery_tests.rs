//! What a real server's failures do to a session, at the shipped recovery timings: a
//! driver that crashes and comes back, a server that restarts, one that is gone.

use std::sync::Arc;
use std::time::{Duration, Instant};

use night_amplifier::session::services::{CameraService, CaptureService};
use night_amplifier::session::state::{AppState, CameraRole, CaptureState};

use super::harness::{Driver, IndiSim};
use super::session_tests::{eventually, rig, teardown, CCD};

/// Frames are coming, then `cause` runs: the capture recovers and frames come again, from
/// the same camera, in the same session.
async fn recovers_from(sim: &mut IndiSim, state: &Arc<AppState>, cause: impl AsyncFnOnce(&mut IndiSim)) {
    CameraService::connect_camera(state, "indi_0", CameraRole::Main).await.unwrap();
    CaptureService::start_capture(state, None).await.unwrap();
    eventually("frames before the fault", Duration::from_secs(30), || state.stats.delivered() >= 3).await;

    cause(sim).await;
    let before = state.stats.delivered();
    eventually("the fault noticed", Duration::from_secs(30), || state.capture_state() == CaptureState::Recovering).await;
    eventually("frames after recovery", Duration::from_secs(90), || state.stats.delivered() >= before + 3).await;
    assert_eq!(state.capture_state(), CaptureState::Capturing);
    assert_eq!(state.camera_in_role(CameraRole::Main).map(|c| c.info.name).as_deref(), Some(CCD));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_driver_crash_mid_capture_recovers() {
    let mut sim = IndiSim::with(&[Driver::Ccd]).await;
    let state = rig(&sim);

    recovers_from(&mut sim, &state, async |sim| sim.kill_driver(Driver::Ccd)).await;
    teardown(&state).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_server_restart_mid_capture_recovers() {
    let mut sim = IndiSim::with(&[Driver::Ccd]).await;
    let state = rig(&sim);

    recovers_from(&mut sim, &state, async |sim| {
        sim.kill().await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        sim.restart().await;
    })
    .await;
    teardown(&state).await;
}

/// Without automatic reconnect a lost server ends the session: the camera is let go and
/// the capture stops, rather than waiting on a socket that is closed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn without_auto_reconnect_a_lost_server_ends_the_session() {
    let mut sim = IndiSim::with(&[Driver::Ccd]).await;
    let state = rig(&sim);
    state.settings.update(|settings| settings.auto_reconnect = false);
    CameraService::connect_camera(&state, "indi_0", CameraRole::Main).await.unwrap();
    CaptureService::start_capture(&state, None).await.unwrap();
    eventually("frames before the loss", Duration::from_secs(30), || state.stats.delivered() >= 3).await;

    sim.kill().await;
    eventually("the camera let go", Duration::from_secs(60), || state.camera_in_role(CameraRole::Main).is_none()).await;
    eventually("the capture stopped", Duration::from_secs(30), || state.capture_state() == CaptureState::Idle).await;
}

/// A server that is down refuses Connect at once, without holding the connect lock for
/// the open's whole timeout.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_server_that_is_down_fails_connect_promptly() {
    let mut sim = IndiSim::with(&[Driver::Ccd]).await;
    let state = rig(&sim);
    sim.kill().await;

    let started = Instant::now();
    let refused = CameraService::connect_camera(&state, "indi_0", CameraRole::Main).await;
    assert!(refused.is_err(), "connected to a server that is down");
    assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    assert!(state.camera_in_role(CameraRole::Main).is_none());
}
