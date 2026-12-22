use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{back_off, ERROR_BACKOFF, REJECTED_CONFIG_BACKOFF};
use crate::capture::watchdog_tests::{drive_main_loop, drive_main_loop_on, run_guide_loop_on};
use crate::events::ServerEvent;
use crate::state::AppState;
use night_amplifier_core::camera::testing::Exposure;

const REASON: &str = "Valid range is from 1 to 640. Requested value is 1280";

fn errors(events: &[ServerEvent]) -> Vec<String> {
    let message = |event: &ServerEvent| match event {
        ServerEvent::Error { message } => Some(message.clone()),
        _ => None,
    };
    events.iter().filter_map(message).collect()
}

fn failed_frames(events: &[ServerEvent]) -> usize {
    events.iter().filter(|event| matches!(event, ServerEvent::FrameRejected { .. })).count()
}

/// A session with one sub stacked: a burst of failures no longer stops it.
fn stacked() -> Arc<AppState> {
    let (state, _dw) = AppState::new_for_testing();
    state.stats.frame_captured(true, true);
    Arc::new(state)
}

/// With a stack to keep, a refused setting was retried 24 times a second for as long as the
/// session ran, and the observer never told.
#[tokio::test(flavor = "multi_thread")]
async fn a_setting_refused_mid_session_is_told_once_and_retried_slowly() {
    let state = stacked();
    let started = Instant::now();
    let steps = vec![Exposure::Frame, Exposure::Refuse(REASON), Exposure::Refuse(REASON), Exposure::Frame];
    let run = drive_main_loop_on(Arc::clone(&state), steps, 0).await;

    assert!(started.elapsed() >= REJECTED_CONFIG_BACKOFF * 2, "retried after {:?}", started.elapsed());
    assert!(run.returned_handle);
    assert_eq!(run.frames, 2, "frames come again once it is taken");
    let errors = errors(&run.events);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains(REASON) && errors[0].contains("Scripted Camera"), "{errors:?}");
    assert_eq!(failed_frames(&run.events), 1);
    assert!(state.stats.last_rejection_reason().is_some_and(|reason| reason.contains(REASON)));
}

/// A frame between two refusals makes the second one news; so does another reason.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_refusal_is_told_again() {
    let steps = vec![Exposure::Refuse(REASON), Exposure::Refuse("too cold"), Exposure::Frame, Exposure::Refuse("too cold")];
    let run = drive_main_loop(steps, 0).await;
    assert_eq!(errors(&run.events).len(), 3, "{:?}", errors(&run.events));
}

/// "Too many capture failures" alone left the observer to guess at what the driver had said.
#[tokio::test(flavor = "multi_thread")]
async fn a_burst_of_failures_stops_the_capture_with_the_last_one_s_reason() {
    let run = drive_main_loop((0..20).map(|_| Exposure::Fail("shutter stuck")).collect(), 5).await;
    assert!(run.returned_handle);
    assert_eq!(run.frames, 0);
    let errors = errors(&run.events);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("shutter stuck"), "{errors:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_camera_with_a_stack_to_keep_is_retried_slowly_not_stopped() {
    let started = Instant::now();
    let run = drive_main_loop_on(stacked(), (0..3).map(|_| Exposure::Fail("shutter stuck")).collect(), 1).await;
    assert!(started.elapsed() >= ERROR_BACKOFF * 3, "retried after {:?}", started.elapsed());
    assert_eq!(run.frames, 1);
    assert!(errors(&run.events).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_guide_loop_tells_a_refused_setting_once() {
    let (state, _dw) = AppState::new_for_testing();
    let state = Arc::new(state);
    let mut events = state.subscribe_events();
    let steps = vec![Exposure::Refuse(REASON), Exposure::Refuse(REASON), Exposure::Frame];
    let (kept_handle, frames) = run_guide_loop_on(&state, steps, 0).await;

    assert!(kept_handle);
    assert_eq!(frames, 1);
    let mut seen = Vec::new();
    while let Ok(event) = events.try_recv() {
        seen.push(event);
    }
    let errors = errors(&seen);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].starts_with("Guide camera 'Scripted Camera' rejected its settings"), "{errors:?}");
}

#[test]
fn a_stop_ends_a_back_off_early() {
    let started = Instant::now();
    back_off(Duration::from_secs(30), || started.elapsed() >= Duration::from_millis(100));
    assert!(started.elapsed() < Duration::from_secs(1), "{:?}", started.elapsed());
}
