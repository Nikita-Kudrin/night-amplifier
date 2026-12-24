//! The exposure loop every vendor SDK, and INDI, shares.
//!
//! Apply a config only when it changed (its cooler on its own, the stream running on), keep a free-running stream or trigger one exposure
//! at a time, and give up on cancel or a stall. A vendor implements [`SdkExposure`] — the
//! calls its SDK makes, quirks included — and [`ExposureLoop`] owns the state machine, so
//! it is tested once, without hardware, for all of them. The stall clock starts on entering
//! `capture`, config reapply included — the instant the watchdog starts its own, which
//! [`CaptureConfig::stall_budget`] has to stay below.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tracing::{debug, info_span, warn};

use super::error::{CameraError, CameraResult};
use super::types::{BufferPool, CameraInfo, CaptureConfig, CoolerSetting, RawFrame};

/// How a frame is acquired.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Acquisition {
    /// A free-running video stream, left running between frames.
    Stream,
    /// One triggered exposure per frame.
    Single,
}

/// Where the exposure in flight stands, for an SDK whose poll depends on it.
pub(crate) struct Progress<'a> {
    pub acquisition: Acquisition,
    pub config: &'a CaptureConfig,
    /// Since the exposure started.
    pub waited: Duration,
    /// How long the frame may take before it counts as stalled.
    pub budget: Duration,
}

impl Progress<'_> {
    pub fn left(&self) -> Duration {
        self.budget.saturating_sub(self.waited)
    }
}

/// One look for the frame.
pub(crate) enum Poll {
    /// The frame is in the buffer, at this size.
    Ready { width: u32, height: u32 },
    /// The frame arrived self-describing — INDI's FITS BLOB carries its own size and
    /// depth — so it comes as it is and the buffer goes unused.
    Delivered(RawFrame),
    /// Not yet. The SDK call waited, or the backend slept, before saying so.
    Pending,
    /// The exposure failed. Any cleanup the SDK needs is already done; `stream_ended`
    /// says whether a running stream went with it.
    Failed {
        error: CameraError,
        stream_ended: bool,
    },
}

/// Why a call that asks an SDK for the frame returned none, told from its code: matched by
/// the rendered text, SVBony's timeout stopped being one the day that text was reworded.
#[derive(Debug, PartialEq)]
pub enum WaitError {
    /// None yet, or the SDK refused: the next wait may deliver.
    NotReady(String),
    /// No wait can deliver: the device or the handle is gone, or the buffer is too small.
    Refused(String),
}

/// The calls one vendor's SDK makes for [`ExposureLoop`].
pub(crate) trait SdkExposure {
    fn info(&self) -> &CameraInfo;

    /// How `config`'s frames are taken. An SDK without a video stream overrides this to
    /// take single exposures.
    fn acquisition(&self, config: &CaptureConfig) -> Acquisition {
        if config.is_continuous() {
            Acquisition::Stream
        } else {
            Acquisition::Single
        }
    }

    /// Pushes a config that differs from the last one applied, all but its cooler, which
    /// goes through the two calls below.
    fn apply(&mut self, config: &CaptureConfig) -> CameraResult<()>;

    /// Asked only of a camera with a cooler, possibly while its stream runs. Required, not
    /// defaulted: four of six backends left it out of `apply`, and never cooled in a capture.
    fn set_target_temperature(&mut self, temp_c: f64) -> CameraResult<()>;

    fn set_cooler(&mut self, enabled: bool) -> CameraResult<()>;

    fn start(&mut self, acquisition: Acquisition) -> CameraResult<()>;

    /// Ends a running stream for good, to reconfigure or to switch to single exposures.
    fn end_stream(&mut self) {
        self.abort(Acquisition::Stream);
    }

    /// Abandons the exposure in flight on cancel or a stall, best effort.
    fn abort(&mut self, acquisition: Acquisition);

    /// Runs before a stalled exposure is aborted, while the SDK still holds its counters.
    fn on_stall(&mut self, _progress: &Progress) {}

    /// Bytes the SDK may write for the frame, which comes cut to the size it was
    /// [`Ready`](Poll::Ready) at; for an SDK that delivers whole frames, the size the stall
    /// budget expects. Asked once the exposure has started: some SDKs only know it then.
    fn frame_len(&mut self, config: &CaptureConfig) -> CameraResult<usize>;

    /// Frames come as [`Poll::Delivered`], in buffers of their own: none is set aside (INDI
    /// zeroed a whole frame's buffer per capture that it never wrote).
    fn delivers_frames(&self) -> bool {
        false
    }

    fn poll(&mut self, progress: &Progress, buffer: &mut [u8]) -> Poll;

    /// After a single exposure delivered its frame.
    fn finish_single(&mut self) -> CameraResult<()> {
        Ok(())
    }
}

/// How long a cooler setting the camera refused rests before it is sent again: a video
/// stream would otherwise repeat it with every frame.
const COOLER_RETRY: Duration = Duration::from_secs(2);

/// The exposure state a vendor camera keeps beside its SDK handle.
#[derive(Default)]
pub(crate) struct ExposureLoop {
    cancel_flag: Arc<AtomicBool>,
    last_applied: Option<CaptureConfig>,
    cooler: CoolerState,
    streaming: bool,
    buffers: BufferPool,
}

/// What the camera holds of the configs' cooler settings.
#[derive(Default)]
struct CoolerState {
    applied: Option<CoolerSetting>,
    refused: Option<(CoolerSetting, Instant)>,
}

impl ExposureLoop {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancel_flag.store(true, Ordering::SeqCst);
    }

    pub fn cancel_token(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel_flag)
    }

    pub(crate) fn is_streaming(&self) -> bool {
        self.streaming
    }

    /// Forgets the last config applied, so the next capture pushes it to the camera again.
    pub fn invalidate(&mut self) {
        self.last_applied = None;
        self.cooler = CoolerState::default();
    }

    pub fn capture<S: SdkExposure>(
        &mut self,
        sdk: &mut S,
        config: &CaptureConfig,
    ) -> CameraResult<RawFrame> {
        let started = Instant::now();
        config.validate(sdk.info())?;
        self.cancel_flag.store(false, Ordering::SeqCst);

        if config.should_reapply(self.last_applied.as_ref()) {
            let _span = info_span!("configure_camera", sensor_mode = ?config.sensor_mode).entered();
            // Every SDK wants its stream stopped first: SVBony's header says so for the
            // ROI, ToupTek's for the resolution, and both INDI drivers stop around a change.
            self.end_stream(sdk);
            sdk.apply(config)?;
            self.last_applied = Some(config.clone());
        }
        self.apply_cooler(sdk, config.cooler());

        let _span = info_span!("read_frame").entered();
        let acquisition = sdk.acquisition(config);
        match acquisition {
            Acquisition::Stream if self.streaming => {}
            Acquisition::Stream => {
                sdk.start(Acquisition::Stream)?;
                self.streaming = true;
            }
            Acquisition::Single => {
                self.end_stream(sdk);
                sdk.start(Acquisition::Single)?;
            }
        }

        let len = sdk.frame_len(config)?;
        let mut buffer = self.buffers.get(if sdk.delivers_frames() { 0 } else { len });
        let budget = config.stall_budget_over(sdk.info().link, len);
        let frame = loop {
            if self.cancel_flag.load(Ordering::SeqCst) {
                return Err(self.give_up(sdk, acquisition, CameraError::Cancelled));
            }
            let progress = Progress {
                acquisition,
                config,
                waited: started.elapsed(),
                budget,
            };
            if progress.waited > budget {
                sdk.on_stall(&progress);
                return Err(self.give_up(sdk, acquisition, CameraError::ExposureTimeout(budget)));
            }
            match sdk.poll(&progress, &mut buffer) {
                Poll::Ready { width, height } => {
                    let pixels = width as usize * height as usize;
                    buffer.truncate(pixels * config.format.bytes_per_pixel());
                    break RawFrame {
                        data: buffer,
                        width,
                        height,
                        format: config.format,
                    }
                }
                Poll::Delivered(frame) => break frame,
                Poll::Pending => {}
                Poll::Failed {
                    error,
                    stream_ended,
                } => {
                    if stream_ended {
                        self.streaming = false;
                    }
                    // Refused after `apply` returned (INDI echoes a value before its Alert):
                    // the camera holds something else, so the next capture applies again.
                    if matches!(error, CameraError::InvalidParameter { .. }) {
                        self.last_applied = None;
                    }
                    return Err(error);
                }
            }
        };

        if acquisition == Acquisition::Single {
            sdk.finish_single()?;
        }
        Ok(frame)
    }

    /// Sends a changed cooler setting, the stream left running: a guide camera's ramp steps
    /// every 12 s. A refusal costs no frame; it is reported once and tried again.
    fn apply_cooler<S: SdkExposure>(&mut self, sdk: &mut S, wanted: CoolerSetting) {
        if !sdk.info().has_cooler || self.cooler.applied == Some(wanted) {
            return;
        }
        let refused_before = self.cooler.refused.filter(|(setting, _)| *setting == wanted);
        if refused_before.is_some_and(|(_, at)| at.elapsed() < COOLER_RETRY) {
            return;
        }
        let target = match wanted.target_c.filter(|_| wanted.enabled) {
            Some(temp_c) => sdk.set_target_temperature(temp_c),
            None => Ok(()),
        };
        // Sent whatever became of the target: a cooler left on is the worse outcome.
        let switched = sdk.set_cooler(wanted.enabled);
        let Err(error) = target.and(switched) else {
            self.cooler = CoolerState { applied: Some(wanted), refused: None };
            return;
        };
        self.cooler = CoolerState { applied: None, refused: Some((wanted, Instant::now())) };
        let camera = &sdk.info().name;
        if refused_before.is_some() {
            debug!(%camera, ?wanted, %error, "Cooler setting still not accepted");
        } else {
            warn!(%camera, ?wanted, %error, "The camera did not accept its cooler setting");
        }
    }

    /// Ends a stream the last `capture` left running; a no-op otherwise. Also how a
    /// vendor's [`Camera::end_stream`](super::traits::Camera::end_stream) parks a handle.
    pub(crate) fn end_stream<S: SdkExposure>(&mut self, sdk: &mut S) {
        if self.streaming {
            sdk.end_stream();
            self.streaming = false;
        }
    }

    fn give_up<S: SdkExposure>(
        &mut self,
        sdk: &mut S,
        acquisition: Acquisition,
        error: CameraError,
    ) -> CameraError {
        sdk.abort(acquisition);
        if acquisition == Acquisition::Stream {
            self.streaming = false;
        }
        error
    }
}

#[cfg(test)]
#[path = "exposure_tests.rs"]
mod tests;
