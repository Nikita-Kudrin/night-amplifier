//! The stall ladder's first rung: a lost frame restarts the stream in place, and only a
//! run of them is treated as a camera fault.

use night_amplifier_core::camera::testing::{Exposure, FakeCamera};
use night_amplifier_core::camera::{
    Camera, CameraInfo, CameraLink, CaptureConfig, ImageFormat, FRAME_STALL_ALLOWANCE,
    NETWORK_FLOOR_BYTES_PER_SEC, TRANSFER_FLOOR_BYTES_PER_SEC,
};
use crate::capture::channel::{PipelineCapacities, QueueDepth};
use crate::capture::stall::{EscalationReason, StallSite, StallTracker, StallVerdict, STALL_ESCALATION};
use crate::capture::capture_thread::{run_capture_task, CaptureChannels, FrameNumbers};
use crate::capture::watchdog::*;
use crate::events::ServerEvent;
use crate::state::{AppState, CameraRole, ConnectedCameraInfo};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

const MB: usize = 1_000_000;

fn neptune_info() -> CameraInfo {
    CameraInfo {
        name: "Neptune-C II".to_string(),
        max_width: 2712,
        max_height: 1538,
        ..Default::default()
    }
}

fn ares_info() -> CameraInfo {
    CameraInfo {
        name: "Ares-C PRO".to_string(),
        max_width: 3008,
        max_height: 3008,
        ..Default::default()
    }
}

fn raw16(exposure_us: u64) -> CaptureConfig {
    CaptureConfig {
        exposure_us,
        format: ImageFormat::Raw16,
        ..Default::default()
    }
}

/// The two field cases from 2026-09-07. Before, the Neptune waited 7.6 s and then lost
/// its handle; the Ares waited 30.8 s.
#[test]
fn stall_budget_at_the_field_cases() {
    let neptune = raw16(500_000);
    let budget = neptune.stall_budget(neptune.frame_bytes(&neptune_info()));
    assert_eq!(neptune.frame_bytes(&neptune_info()), 8_342_112);
    assert!(
        (Duration::from_millis(4_300)..Duration::from_millis(4_400)).contains(&budget),
        "Neptune 0.5 s: {budget:?}"
    );

    let ares = raw16(5_000_000);
    let budget = ares.stall_budget(ares.frame_bytes(&ares_info()));
    assert!(
        (Duration::from_millis(9_750)..Duration::from_millis(9_850)).contains(&budget),
        "Ares 5 s: {budget:?}"
    );
}

/// Swept rather than sampled: at every exposure, frame size and link the shim's budget
/// covers the exposure and the transfer, and the watchdog sits above it by the slack.
/// The watchdog firing first is the failure this whole ladder exists to remove. A network
/// frame is base64 (4 bytes per 3) at the network floor.
#[test]
fn the_watchdog_stays_above_the_stall_budget_everywhere() {
    let exposures_us = [0, 1_000, 10_000, 100_000, 500_000, 1_000_000, 5_000_000, 30_000_000, 600_000_000];
    let frame_sizes_mb = [1, 8, 18, 36, 61, 130];
    let links = [
        (CameraLink::Usb, 1.0, TRANSFER_FLOOR_BYTES_PER_SEC),
        (CameraLink::Network, 4.0 / 3.0, NETWORK_FLOOR_BYTES_PER_SEC),
    ];
    let cases = exposures_us.into_iter().flat_map(|e| frame_sizes_mb.into_iter().map(move |s| (e, s)));
    for (exposure_us, size_mb) in cases {
        for (link, inflation, floor_bytes_per_sec) in links {
            let config = CaptureConfig {
                exposure_us,
                format: ImageFormat::Raw8,
                ..Default::default()
            };
            let info = CameraInfo {
                max_width: (size_mb * MB) as u32,
                max_height: 1,
                link,
                ..Default::default()
            };
            let bytes = config.frame_bytes(&info);
            let budget = config.stall_budget_over(link, bytes);
            let transfer = Duration::from_secs_f64(bytes as f64 * inflation / floor_bytes_per_sec as f64);
            let floor = Duration::from_micros(exposure_us) + FRAME_STALL_ALLOWANCE + transfer;
            assert!(
                budget + Duration::from_millis(1) >= floor,
                "{exposure_us} us / {size_mb} MB / {link:?}: budget {budget:?} below {floor:?}"
            );
            assert_eq!(
                capture_watchdog_timeout(&config, &info),
                budget + WATCHDOG_SLACK,
                "{exposure_us} us / {size_mb} MB / {link:?}"
            );
        }
    }
}

/// A 26 MP INDI frame is 70 MB of base64: 17.5 s at the network floor, where the USB
/// floor's 5.2 s for its 52 MB timed out a frame still arriving over Wi-Fi.
#[test]
fn a_network_frame_is_given_its_base64_and_the_network_floor() {
    let config = raw16(1_000_000);
    let info = CameraInfo { max_width: 6248, max_height: 4176, link: CameraLink::Network, ..Default::default() };
    let budget = config.stall_budget_over(info.link, config.frame_bytes(&info));
    let expected = Duration::from_secs(1) + FRAME_STALL_ALLOWANCE + Duration::from_millis(17_394);
    assert!(budget.abs_diff(expected) < Duration::from_millis(5), "{budget:?}");
    assert!(budget > config.stall_budget(config.frame_bytes(&info)) + Duration::from_secs(12));
}

#[test]
fn binning_and_roi_shrink_the_frame_the_budget_is_sized_for() {
    let info = ares_info();
    let binned = CaptureConfig {
        bin: 2,
        ..raw16(1_000)
    };
    assert_eq!(binned.frame_dimensions(&info), (1504, 1504));
    let roi = CaptureConfig {
        roi: Some((10, 10, 640, 480)),
        ..raw16(1_000)
    };
    assert_eq!(roi.frame_bytes(&info), 640 * 480 * 2);
}

#[test]
fn stalls_escalate_only_when_consecutive() {
    let mut tracker = StallTracker::default();
    for _ in 1..STALL_ESCALATION {
        assert_eq!(tracker.stalled(StallSite::Main), StallVerdict::RestartInPlace);
    }
    tracker.frame_delivered();
    for _ in 1..STALL_ESCALATION {
        assert_eq!(
            tracker.stalled(StallSite::Main),
            StallVerdict::RestartInPlace,
            "a delivered frame must reset the run"
        );
    }
    assert_eq!(tracker.stalled(StallSite::Main), StallVerdict::Escalate(EscalationReason::Run));
    assert_eq!(
        tracker.stalled(StallSite::Main),
        StallVerdict::RestartInPlace,
        "an escalation starts a fresh run"
    );
}

/// 2026-09-14: restarting in place cured at most 3 of 145 guide stalls, and each useless
/// restart cost a stall budget. Once a camera's restarts have failed in a row, the loop
/// the reopen starts goes straight back to reopening.
#[test]
fn a_camera_whose_restarts_never_recover_is_reopened_at_its_first_stall() {
    let (state, _dw) = AppState::new_for_testing();
    let state = Arc::new(state);

    let mut first_run = StallTracker::for_camera(&state, CameraRole::Guide, "Neptune-C II");
    assert_eq!(first_run.stalled(StallSite::Main), StallVerdict::RestartInPlace);
    assert_eq!(first_run.stalled(StallSite::Main), StallVerdict::RestartInPlace);
    assert_eq!(first_run.stalled(StallSite::Main), StallVerdict::Escalate(EscalationReason::Run));

    let mut after_reopen = StallTracker::for_camera(&state, CameraRole::Guide, "Neptune-C II");
    assert_eq!(
        after_reopen.stalled(StallSite::Main),
        StallVerdict::Escalate(EscalationReason::RestartsNotRecovering {
            failed: crate::camera::health::RESTART_DISTRUST_AFTER
        })
    );

    let mut other_camera = StallTracker::for_camera(&state, CameraRole::Main, "Ares-C PRO");
    assert_eq!(
        other_camera.stalled(StallSite::Main),
        StallVerdict::RestartInPlace,
        "the record belongs to the camera whose restarts failed"
    );
    let mut twin = StallTracker::for_camera(&state, CameraRole::Main, "Neptune-C II");
    assert_eq!(
        twin.stalled(StallSite::Main),
        StallVerdict::RestartInPlace,
        "a second body of the same model, in the other role, is another device"
    );
}

#[test]
fn a_restart_that_brings_frames_back_keeps_the_ordinary_ladder() {
    let (state, _dw) = AppState::new_for_testing();
    let state = Arc::new(state);

    let mut tracker = StallTracker::for_camera(&state, CameraRole::Guide, "Neptune-C II");
    assert_eq!(tracker.stalled(StallSite::Main), StallVerdict::RestartInPlace);
    assert_eq!(tracker.stalled(StallSite::Main), StallVerdict::RestartInPlace, "the first restart failed");
    tracker.frame_delivered();

    let mut after = StallTracker::for_camera(&state, CameraRole::Guide, "Neptune-C II");
    assert_eq!(
        after.stalled(StallSite::Main),
        StallVerdict::RestartInPlace,
        "a restart that worked clears the failure before it"
    );
}

#[test]
fn restart_history_ages_out_and_a_success_clears_it() {
    use crate::camera::health::{
        distrusted_restarts, record_restart_outcome, RestartHistory, RESTART_HISTORY_TTL,
    };
    let t0 = std::time::Instant::now();
    let stale = t0 + RESTART_HISTORY_TTL + Duration::from_secs(1);

    let mut history = RestartHistory::default();
    history.record_failure(t0);
    assert_eq!(history.distrusted(t0), None, "one failure is not a pattern");
    history.record_failure(t0);
    assert_eq!(history.distrusted(t0), Some(2));
    assert_eq!(history.distrusted(stale), None, "an old record must not shape a new session");

    history.record_failure(stale);
    assert_eq!(history.distrusted(stale), None, "a stale count restarts rather than resumes");
    history.record_failure(stale);
    assert_eq!(history.distrusted(stale), Some(2));

    let (state, _dw) = AppState::new_for_testing();
    distrust_restarts(&state, CameraRole::Guide, "Neptune-C II");
    assert!(distrusted_restarts(&state, CameraRole::Guide, "Neptune-C II").is_some(), "precondition");
    record_restart_outcome(&state, CameraRole::Guide, "Neptune-C II", true);
    assert_eq!(distrusted_restarts(&state, CameraRole::Guide, "Neptune-C II"), None, "a restart that worked clears it");
}

/// A call the watchdog abandoned is still inside the SDK, and a reconnect must be able
/// to see that until it finally returns.
#[test]
fn an_abandoned_capture_stays_in_flight_until_it_returns() {
    let (state, _dw) = AppState::new_for_testing();
    let state = Arc::new(state);
    let release = Arc::new(AtomicBool::new(false));
    let camera = scripted(vec![Exposure::BlockUntil(Arc::clone(&release))]);

    let outcome = capture_frame_bounded(
        Box::new(camera),
        CaptureConfig::default(),
        1,
        Duration::from_millis(50),
        &state,
        CameraRole::Guide,
    );
    assert!(matches!(outcome, CaptureOutcome::TimedOut));
    let calls = &state.slot(CameraRole::Guide).sdk_calls;
    assert_eq!(calls.in_flight(), 1, "the stuck call is still in the SDK");
    assert_eq!(state.slot(CameraRole::Main).sdk_calls.in_flight(), 0);

    release.store(true, Ordering::SeqCst);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while calls.in_flight() > 0 && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(calls.in_flight(), 0, "returning must take it off the count");
}

// --- The capture loops ---------------------------------------------------------------

/// Plays `steps`, then delivers frames until `then_frames` runs out.
fn scripted(steps: Vec<Exposure>) -> FakeCamera {
    FakeCamera::new("Scripted Camera").provider("Scripted").scripted(steps)
}

fn connected(info: &CameraInfo, role: CameraRole) -> ConnectedCameraInfo {
    ConnectedCameraInfo {
        id: "scripted_0".to_string(),
        provider: "Scripted".to_string(),
        index: 0,
        role,
        info: info.clone(),
    }
}

pub(super) struct MainLoopRun {
    pub returned_handle: bool,
    pub frames: usize,
    pub delivered: u64,
    pub events: Vec<ServerEvent>,
    pub fault_streak: Option<u32>,
}

pub(super) async fn drive_main_loop(steps: Vec<Exposure>, extra_frames: usize) -> MainLoopRun {
    let (state, _dw) = AppState::new_for_testing();
    drive_main_loop_on(Arc::new(state), steps, extra_frames).await
}

pub(super) async fn drive_main_loop_on(state: Arc<AppState>, steps: Vec<Exposure>, extra_frames: usize) -> MainLoopRun {
    let mut events = state.subscribe_events();

    let camera = {
        let state = Arc::clone(&state);
        scripted(steps).then_frames(extra_frames, move || state.request_cancel())
    };
    let controls = camera.controls();
    state.roster.install(connected(camera.info(), CameraRole::Main), false);
    let name = camera.info().name.clone();

    let (stacking_tx, stacking_rx) = mpsc::sync_channel(64);
    let (storage_tx, storage_rx) = mpsc::sync_channel(64);
    let channels = CaptureChannels {
        stacking_tx,
        storage_tx,
        stacking_depth: QueueDepth::default(),
        storage_depth: QueueDepth::default(),
        capacities: PipelineCapacities {
            stacking: 64,
            storage: 64,
            render: 1,
        },
    };
    let returned = {
        let state = Arc::clone(&state);
        tokio::task::spawn_blocking(move || {
            run_capture_task(state, Box::new(camera), channels, FrameNumbers::starting_at(1))
        })
        .await
        .unwrap()
    };
    drop((stacking_rx, storage_rx));

    let mut seen = Vec::new();
    while let Ok(event) = events.try_recv() {
        seen.push(event);
    }
    let fault_streak = state.roster.fault_streak(CameraRole::Main, &name).map(|(count, _)| count);
    MainLoopRun {
        returned_handle: returned.is_some(),
        frames: controls.frames.load(Ordering::SeqCst),
        delivered: state.stats.delivered(),
        events: seen,
        fault_streak,
    }
}

fn has_error_or_disconnect(events: &[ServerEvent]) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            ServerEvent::Error { .. } | ServerEvent::CameraDisconnected { .. }
        )
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_single_stall_costs_one_frame_not_the_camera() {
    let run = drive_main_loop(vec![Exposure::Frame, Exposure::Stall, Exposure::Frame], 3).await;

    assert!(run.returned_handle, "the loop must keep the handle through a stall");
    assert_eq!(run.frames, 5);
    assert_eq!(run.delivered, 5, "frames after the stall still reach the pipeline");
    assert_eq!(run.fault_streak, None, "an answered stall is not a camera fault");
    assert!(!has_error_or_disconnect(&run.events), "nothing to tell the user");
}

/// Two stalls with a frame between them are two separate hiccups, not a run.
#[tokio::test(flavor = "multi_thread")]
async fn stalls_separated_by_a_frame_never_escalate() {
    let mut steps = Vec::new();
    for _ in 0..4 {
        steps.extend([Exposure::Stall, Exposure::Stall, Exposure::Frame]);
    }
    let run = drive_main_loop(steps, 1).await;

    assert!(run.returned_handle);
    assert_eq!(run.fault_streak, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_of_stalls_hands_the_camera_to_recovery() {
    let steps = (0..STALL_ESCALATION).map(|_| Exposure::Stall).collect();
    let run = drive_main_loop(steps, 5).await;

    assert!(!run.returned_handle, "an escalated stall ends as a device fault");
    assert_eq!(run.frames, 0);
    assert_eq!(run.fault_streak, Some(1), "recorded once, as one incident");
    assert!(!has_error_or_disconnect(&run.events), "recovery decides what the user sees");
}

async fn drive_guide_loop(steps: Vec<Exposure>, extra_frames: usize) -> (bool, usize) {
    let (state, _dw) = AppState::new_for_testing();
    run_guide_loop_on(&Arc::new(state), steps, extra_frames).await
}

#[tokio::test(flavor = "multi_thread")]
async fn the_guide_loop_restarts_a_stalled_stream_in_place() {
    let (kept_handle, frames) = drive_guide_loop(vec![Exposure::Stall, Exposure::Stall, Exposure::Frame], 2).await;
    assert!(kept_handle);
    assert_eq!(frames, 3);
}

/// A run of stalls means the bus is wedged — exactly when a vendor close can hang (the
/// field log has a ~3 min freeze inside PlayerOne's SDK). The escalation closes the
/// handle synchronously on the capture thread, unbounded, so the pipeline never ends,
/// `return_from_capture` never runs, and recovery never starts.
#[tokio::test(flavor = "multi_thread")]
async fn an_escalated_stall_does_not_wait_on_a_hung_close() {
    let (state, _dw) = AppState::new_for_testing();
    let state = Arc::new(state);
    let release = Arc::new(AtomicBool::new(false));
    let camera = scripted((0..STALL_ESCALATION).map(|_| Exposure::Stall).collect())
        .close_blocks_until(Arc::clone(&release));
    state.roster.install(connected(camera.info(), CameraRole::Main), false);

    let (stacking_tx, _stacking_rx) = mpsc::sync_channel(4);
    let (storage_tx, _storage_rx) = mpsc::sync_channel(4);
    let channels = CaptureChannels {
        stacking_tx,
        storage_tx,
        stacking_depth: QueueDepth::default(),
        storage_depth: QueueDepth::default(),
        capacities: PipelineCapacities { stacking: 4, storage: 4, render: 1 },
    };
    let task = tokio::task::spawn_blocking({
        let state = Arc::clone(&state);
        move || run_capture_task(state, Box::new(camera), channels, FrameNumbers::starting_at(1))
    });

    let ended = tokio::time::timeout(Duration::from_secs(2), task).await;
    release.store(true, Ordering::SeqCst);
    assert!(ended.is_ok(), "the capture task is stuck inside close(); recovery cannot start");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_guide_loop_hands_a_run_of_stalls_to_recovery() {
    let steps = (0..STALL_ESCALATION).map(|_| Exposure::Stall).collect();
    let (kept_handle, frames) = drive_guide_loop(steps, 2).await;
    assert!(!kept_handle);
    assert_eq!(frames, 0);
}

// --- Restarts that do not work are skipped ------------------------------------------

/// What a reopen-and-stall spell leaves behind: this camera's restarts failing in a row.
fn distrust_restarts(state: &AppState, role: CameraRole, camera_name: &str) {
    for _ in 0..crate::camera::health::RESTART_DISTRUST_AFTER {
        crate::camera::health::record_restart_outcome(state, role, camera_name, false);
    }
}

pub(super) async fn run_guide_loop_on(
    state: &Arc<AppState>,
    steps: Vec<Exposure>,
    extra_frames: usize,
) -> (bool, usize) {
    let cancel = Arc::new(AtomicBool::new(false));
    let camera = {
        let cancel = Arc::clone(&cancel);
        scripted(steps).then_frames(extra_frames, move || cancel.store(true, Ordering::SeqCst))
    };
    let controls = camera.controls();
    let info = connected(camera.info(), CameraRole::Guide);
    let state = Arc::clone(state);
    let rt = tokio::runtime::Handle::current();
    let returned = tokio::task::spawn_blocking(move || {
        crate::capture::guide_task::run(&state, &info, Box::new(camera), &cancel, None, &rt)
    })
    .await
    .unwrap();
    (returned.is_some(), controls.frames.load(Ordering::SeqCst))
}

/// The field sequence end to end: the first run pays for its restarts, and the loop the
/// reopen starts on the same camera goes straight back to reopening — ~6 s an outage at a
/// 0.5 s exposure instead of ~15 s.
#[tokio::test(flavor = "multi_thread")]
async fn the_guide_loop_after_a_reopen_skips_restarts_that_did_not_work() {
    let (state, _dw) = AppState::new_for_testing();
    let state = Arc::new(state);

    let run = (0..STALL_ESCALATION).map(|_| Exposure::Stall).collect();
    let (kept_handle, _) = run_guide_loop_on(&state, run, 2).await;
    assert!(!kept_handle, "precondition: the first run escalates");

    let (kept_handle, frames) = run_guide_loop_on(&state, vec![Exposure::Stall], 2).await;
    assert!(!kept_handle, "the reopened loop must not restart a stream that never recovered");
    assert_eq!(frames, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_camera_whose_restarts_never_work_is_reopened_at_its_first_stall() {
    let (state, _dw) = AppState::new_for_testing();
    let state = Arc::new(state);
    distrust_restarts(&state, CameraRole::Main, "Scripted Camera");

    let run = drive_main_loop_on(state, vec![Exposure::Frame, Exposure::Stall], 3).await;

    assert!(!run.returned_handle, "a restart known not to work must not be spent");
    assert_eq!(run.frames, 1);
    assert_eq!(run.fault_streak, Some(1), "reopened as the fault it is");
    assert!(!has_error_or_disconnect(&run.events), "recovery decides what the user sees");
}

#[test]
fn a_first_frame_stall_reopens_at_once_and_later_ones_restart_in_place() {
    let mut tracker = StallTracker::default();
    assert_eq!(
        tracker.stalled(StallSite::FirstFrame),
        StallVerdict::Escalate(EscalationReason::FirstFrame)
    );
    assert_eq!(tracker.stalled(StallSite::Main), StallVerdict::RestartInPlace, "a reopen starts no run");
    assert_eq!(tracker.stalled(StallSite::Guide), StallVerdict::RestartInPlace);
}
