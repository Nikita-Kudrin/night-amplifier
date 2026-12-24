//! The camera side of a capture session: the probe frame, then a dedicated OS thread
//! taking frames and handing them to the stacking and storage channels.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{debug, error, warn};

use super::channel::{CapturedFrame, DepthSender, Offered};
use super::config_overrides::*;
use super::drop_log::DropLog;
use super::refusals::{back_off, ConfigRefusals, ERROR_BACKOFF, REJECTED_CONFIG_BACKOFF};
use super::stall::{handle_stall, StallSite, StallTracker, StallVerdict};
use super::storage;
use super::watchdog::*;
use crate::state::{AppState, CameraRole};
use night_amplifier_core::camera::{Camera, CameraError, CaptureConfig};

/// The sending ends of the two capture channels.
pub(crate) struct CaptureChannels {
    pub stacking: DepthSender<CapturedFrame>,
    pub storage: DepthSender<CapturedFrame>,
}

/// A capture session's frame numbers: the probe frame and the capture thread claim them,
/// and the orchestrator records where they got to so a resume carries on from there.
#[derive(Debug, Clone)]
pub(crate) struct FrameNumbers(Arc<AtomicU64>);

impl FrameNumbers {
    /// Numbering whose first claimed frame is `first`.
    pub(crate) fn starting_at(first: u64) -> Self {
        Self(Arc::new(AtomicU64::new(first.max(1) - 1)))
    }

    pub(crate) fn claim(&self) -> u64 {
        self.0.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// The number the next [`Self::claim`] returns.
    pub(crate) fn peek(&self) -> u64 {
        self.0.load(Ordering::SeqCst) + 1
    }
}

/// What a failed exposure says about the camera. The two capture loops act on it each in its
/// own way, but must read it alike.
pub(super) enum CaptureFailure {
    /// Called off by us; nothing is wrong.
    Cancelled,
    /// The handle's device is gone.
    DeviceLost,
    /// No frame came within this long.
    Stalled(Duration),
    /// The camera will not take what it was asked; asking again changes nothing.
    ConfigRefused,
    Other,
}

impl CaptureFailure {
    pub(super) fn of(error: &CameraError) -> Self {
        match error {
            CameraError::Cancelled => Self::Cancelled,
            // Before the refusals: an unplugged camera refuses every setting it is sent.
            _ if error.is_sdk_disconnected() => Self::DeviceLost,
            CameraError::ExposureTimeout(budget) => Self::Stalled(*budget),
            CameraError::InvalidParameter { .. } => Self::ConfigRefused,
            _ => Self::Other,
        }
    }
}

/// What a failed capture means for the capture loop.
enum AfterFailure {
    /// Try the next frame.
    Next,
    /// Stop the capture; the handle is still good.
    Stop,
    /// The handle is gone or stalled for good: recovery takes it from here.
    Fault,
}

fn after_failure(
    e: CameraError,
    camera: &dyn Camera,
    stalls: &mut StallTracker,
    refusals: &mut ConfigRefusals,
    state: &Arc<AppState>,
    stacking: bool,
) -> AfterFailure {
    match CaptureFailure::of(&e) {
        CaptureFailure::Cancelled => {
            debug!("Capture cancelled (likely due to settings update), starting next frame");
            camera.cancel_token().store(false, std::sync::atomic::Ordering::SeqCst);
            return AfterFailure::Next;
        }
        // The handle is invalid — don't return it. No message to the user here: recovery
        // decides whether they need one.
        CaptureFailure::DeviceLost => {
            error!(error = %e, "Camera disconnected during capture");
            return AfterFailure::Fault;
        }
        CaptureFailure::Stalled(budget) => {
            let verdict = handle_stall(stalls, StallSite::Main, state, &camera.info().name, budget);
            if let StallVerdict::Escalate(_) = verdict {
                return AfterFailure::Fault;
            }
            state.frame_rejected(stacking, format!("Frame stalled after {budget:?}"));
            return AfterFailure::Next;
        }
        CaptureFailure::ConfigRefused => {
            if refusals.report(state, CameraRole::Main, &camera.info().name, &e) {
                state.frame_rejected(stacking, format!("Capture failed: {e}"));
            }
            back_off(REJECTED_CONFIG_BACKOFF, || state.is_cancelled());
            return AfterFailure::Next;
        }
        CaptureFailure::Other => {}
    }

    warn!(error = %e, "Frame capture failed");
    state.frame_rejected(stacking, format!("Capture failed: {e}"));
    if storage::should_stop_on_errors(state) {
        error!(error = %e, "Too many capture failures, stopping");
        state.send_error(format!("Too many capture failures, stopping: {e}"));
        return AfterFailure::Stop;
    }
    // A session with a stack is never stopped over a burst, so an exposure refused at once
    // would be retried as fast as the driver answers.
    if state.stats.counts().stacked > 0 {
        back_off(ERROR_BACKOFF, || state.is_cancelled());
    }
    AfterFailure::Next
}

/// Camera capture loop running on a dedicated OS thread.
///
/// Acquires frames from the camera and sends them (as `Arc<Frame>`) to the
/// stacking and storage channels. Uses `try_send` on the stacking channel
/// to avoid blocking when the pipeline can't keep up — frames are dropped
/// and counted. The storage channel uses `try_send` independently.
pub(crate) fn run_capture_task(
    state: Arc<AppState>,
    mut camera: Box<dyn night_amplifier_core::camera::Camera>,
    channels: CaptureChannels,
    numbers: FrameNumbers,
) -> Option<Box<dyn night_amplifier_core::camera::Camera>> {
    debug!("Capture task started");

    let mut last_status_at = Instant::now()
        .checked_sub(STATUS_POLL_INTERVAL)
        .unwrap_or_else(Instant::now);
    let mut camera_ok = true;
    let mut storage_drops = DropLog::default();
    let mut stalls = StallTracker::for_camera(&state, CameraRole::Main, &camera.info().name);
    let mut refusals = ConfigRefusals::default();

    loop {
        if state.is_cancelled() {
            break;
        }

        // Read settings snapshot for this frame
        let settings = state.settings_for_new_frame();
        let mut capture_config = settings.to_capture_config();

        let camera_info = state
            .camera_in_role(CameraRole::Main)
            .filter(|c| c.info.name == camera.info().name);
        let camera_info = match camera_info {
            Some(info) => info,
            None => {
                warn!("Camera info not found, stopping capture");
                break;
            }
        };

        fit_to_camera(&mut capture_config, &camera_info.info);

        // Capture a frame (blocking FFI call, bounded so a stuck SDK call
        // can't freeze the pipeline indefinitely — see capture_frame_bounded).
        let watchdog_timeout = capture_watchdog_timeout(&capture_config, camera.info());
        let (new_camera, capture_result) = match capture_frame_bounded(
            camera,
            capture_config,
            numbers.peek(),
            watchdog_timeout,
            &state,
            CameraRole::Main,
        ) {
            CaptureOutcome::Completed(cam, result) => (cam, result),
            // The handle is gone — moved into a detached thread that didn't
            // return in time. Nothing left to close() or return;
            // `stacking_tx`/`storage_tx` still drop normally on the way out.
            CaptureOutcome::TimedOut => return None,
        };
        camera = new_camera;

        let raw_frame = match capture_result {
            Ok(f) => f,
            Err(e) => match after_failure(e, camera.as_ref(), &mut stalls, &mut refusals, &state, settings.stacking) {
                AfterFailure::Next => continue,
                AfterFailure::Stop => break,
                AfterFailure::Fault => {
                    camera_ok = false;
                    break;
                }
            },
        };

        let delivered_at = Instant::now();
        stalls.frame_delivered();
        refusals.frame_delivered();

        if state.is_cancelled() {
            break;
        }

        if camera.info().has_cooler && last_status_at.elapsed() >= STATUS_POLL_INTERVAL {
            camera = match poll_camera_status_bounded(
                camera,
                &state,
                CameraRole::Main,
                settings.target_temp_c,
            ) {
                StatusPollOutcome::Completed(camera) => {
                    last_status_at = Instant::now();
                    camera
                }
                StatusPollOutcome::TimedOut => return None,
            };
        }

        let frame_number = numbers.claim();
        // Counted before either send: the denominator of the drop rate is what the
        // camera produced, not what the pipeline managed to accept.
        state.frame_delivered();
        let arc_frame = Arc::new(raw_frame);

        // Send to stacking channel (non-blocking — drop frame if full)
        let stacking_msg = CapturedFrame {
            frame: Arc::clone(&arc_frame),
            frame_number,
            settings: settings.clone(),
            camera_info: camera_info.clone(),
            delivered_at,
        };
        if channels.stacking.offer(stacking_msg) != Offered::Queued {
            state.frame_dropped();
            debug!(frame_number, "Frame dropped: stacking pipeline busy");
        }
        channels.stacking.report_depth();

        // Send to storage channel (non-blocking — independent dropping)
        if settings.saves_raw_frames() && state.disk_writer.is_enabled() {
            let storage_msg = CapturedFrame {
                frame: arc_frame,
                frame_number,
                settings,
                camera_info,
                delivered_at,
            };
            if channels.storage.offer(storage_msg) != Offered::Queued {
                if let Some(dropped) = storage_drops.record() {
                    warn!(frame_number, dropped, "Raw frames dropped: storage pipeline busy");
                }
            }
            channels.storage.report_depth();
        }
    }

    if let Some(dropped) = storage_drops.flush() {
        warn!(
            dropped,
            "Raw frames dropped since the last report: storage pipeline busy"
        );
    }

    debug!("Capture task ended");
    // `channels` is dropped here, signaling downstream to exit.
    // Return the handle so the orchestrator can hand it back to the camera
    // session (or drop it on a hard disconnect).
    if camera_ok {
        return Some(camera);
    }
    release_faulted_handle(camera, &state, CameraRole::Main);
    None
}

/// The first frame of a session. A stall hands the camera back at once, as a fault for
/// recovery to reopen (`EscalationReason::FirstFrame`): restarting in place never brought
/// a first frame back. Ending the session over it instead discarded the capture recovery
/// had just saved.
pub(super) fn capture_probe_frame(
    camera: Box<dyn Camera>,
    config: CaptureConfig,
    frame_number: u64,
    watchdog_timeout: Duration,
    state: &Arc<AppState>,
) -> CaptureOutcome {
    let outcome = capture_frame_bounded(camera, config, frame_number, watchdog_timeout, state, CameraRole::Main);
    if let CaptureOutcome::Completed(returned, Err(CameraError::ExposureTimeout(budget))) = &outcome {
        let name = &returned.info().name;
        let mut stalls = StallTracker::for_camera(state, CameraRole::Main, name);
        handle_stall(&mut stalls, StallSite::FirstFrame, state, name, *budget);
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_refused_by_a_camera_that_is_gone_is_a_lost_camera() {
        let refused = |message: String| CameraError::InvalidParameter { name: "gain".into(), message };
        assert!(matches!(CaptureFailure::of(&refused("out of range".into())), CaptureFailure::ConfigRefused));
        let gone = String::from("device lost: no such device");
        assert!(matches!(CaptureFailure::of(&refused(gone)), CaptureFailure::DeviceLost));
        let stalled = CameraError::ExposureTimeout(Duration::from_secs(3));
        assert!(matches!(CaptureFailure::of(&stalled), CaptureFailure::Stalled(_)));
        assert!(matches!(CaptureFailure::of(&CameraError::Cancelled), CaptureFailure::Cancelled));
    }
}
