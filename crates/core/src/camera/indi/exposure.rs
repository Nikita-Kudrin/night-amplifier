//! One capture's INDI calls: the config sent and answered, the exposure triggered, and the
//! frame told from another client's.

use std::time::Duration;

use tokio::runtime::Handle;
use tracing::debug;

use super::controls::{self, GAIN, OFFSET};
use super::cooler;
use super::watch::{DriverWatch, Heard, EXPOSURE};
use crate::camera::exposure::{Acquisition, Poll, Progress, SdkExposure};
use crate::camera::{BufferPool, CameraError, CameraInfo, CameraResult, CaptureConfig};
use crate::indi::client::IndiClient;
use crate::indi::device::IndiDevice;
use crate::indi::fits_decoder::{FitsDecoder, FitsHeader};
use crate::indi::xml::{SetBlob, SwitchState};

/// How long one poll waits for a BLOB before checking for a cancel.
const POLL_WAIT: Duration = Duration::from_millis(5);

/// How long a config change waits for the driver's answers. libindi answers each within
/// milliseconds; a driver that answers none costs this once per change, out of the
/// frame's stall budget.
pub(super) const ANSWER_WAIT: Duration = Duration::from_secs(2);

/// How far a frame's `EXPTIME` may be from the exposure asked for and still be this
/// capture's: a DSLR driver rounds to its shutter speeds, a third of a stop apart.
const EXPOSURE_TOLERANCE: f64 = 0.25;

/// How long an abort waits for the exposure to end: milliseconds from a driver that answers,
/// and well inside the capture watchdog's slack from one that hangs.
const ABORT_WAIT: Duration = Duration::from_millis(500);

/// INDI's calls for the shared [`ExposureLoop`]: properties over the client, frames as FITS
/// BLOBs, and the driver's answers through one [`DriverWatch`] per capture. A property the
/// driver does not define is not sent (a driver without `CCD_OFFSET` still exposes); one it
/// refuses fails the capture with its reason.
pub(super) struct IndiExposure<'a> {
    pub client: &'a IndiClient,
    pub device: &'a str,
    pub info: &'a CameraInfo,
    pub runtime: Handle,
    /// `CCD_EXPOSURE` both sets the length and triggers, so it is sent at start.
    pub exposure_s: f64,
    pub pool: &'a mut BufferPool,
    pub watch: DriverWatch,
}

impl IndiExposure<'_> {
    /// The device as the client last heard it. Gone, the connection is.
    fn device(&self) -> CameraResult<IndiDevice> {
        self.runtime.block_on(self.client.get_device(self.device)).ok_or(CameraError::Disconnected)
    }

    /// Turns `on` on in a one-of-many switch the device defines, which turns its siblings off.
    /// A read-only one is not sent: a driver drops it without an answer to wait for.
    fn switch_on(&mut self, device: &IndiDevice, property: &str, on: &str) -> CameraResult<()> {
        if device.get_switch(property, on).is_none() || device.is_read_only(property) {
            return Ok(());
        }
        let sent = self.client.set_switch(self.device, property, vec![(on, SwitchState::On)]);
        self.runtime.block_on(sent).map_err(|_| CameraError::Disconnected)?;
        self.watch.expect(property, device.get_property_state(property));
        Ok(())
    }

    /// Sets `elements` of a number vector the device defines with all of them, unless it is
    /// read-only.
    fn set_numbers(&mut self, device: &IndiDevice, property: &str, elements: Vec<(&str, f64)>) -> CameraResult<()> {
        let defined = elements.iter().all(|(element, _)| device.get_number(property, element).is_some());
        if !defined || device.is_read_only(property) {
            return Ok(());
        }
        let sent = self.client.set_number(self.device, property, elements);
        self.runtime.block_on(sent).map_err(|_| CameraError::Disconnected)?;
        self.watch.expect(property, device.get_property_state(property));
        Ok(())
    }

    /// Gain or offset, wherever this driver keeps it, held to the range it last reported:
    /// the camera's info was read at open, and a driver may change a range since.
    fn set_control(&mut self, device: &IndiDevice, places: &'static [controls::Control], value: i32) -> CameraResult<()> {
        let Some((place, number)) = controls::find(device, places) else { return Ok(()) };
        let value = controls::clamped(number, f64::from(value));
        self.set_numbers(device, place.property, vec![(place.element, value)])
    }

    /// The frame, if it is this capture's and the size asked for.
    fn frame(&mut self, blob: SetBlob, config: &CaptureConfig) -> Poll {
        let failed = |message: String| Poll::Failed { error: CameraError::ExposureFailed(message), stream_ended: false };
        // Another client's video stream shares the BLOB; its frames are not ours.
        if blob.format.starts_with(".stream") {
            return Poll::Pending;
        }
        if blob.format != ".fits" {
            return failed(format!("the driver sent a {} frame, not FITS", blob.format));
        }
        if blob.data.len() != blob.size {
            return failed(format!("a frame of {} bytes arrived as {}", blob.size, blob.data.len()));
        }
        let (frame, header) = match FitsDecoder::parse_fits_frame(blob.data.as_bytes(), self.pool) {
            Ok(decoded) => decoded,
            Err(e) => return failed(e.to_string()),
        };
        if !self.is_ours(&header, config) {
            debug!(device = self.device, "INDI frame of another exposure passed over");
            return Poll::Pending;
        }
        let asked = config.frame_dimensions(self.info);
        let sent = (frame.width, frame.height);
        if self.sets_the_crop() && !is_trimmed(sent, asked) {
            return failed(format!("the driver sent a {}x{} frame for a {}x{} one", sent.0, sent.1, asked.0, asked.1));
        }
        self.watch.frame_taken();
        Poll::Delivered(frame)
    }

    /// A frame says how it was taken (libindi writes `EXPTIME` and `XBINNING`): one exposed
    /// or binned otherwise is another client's, or an exposure aborted before this one.
    fn is_ours(&self, header: &FitsHeader, config: &CaptureConfig) -> bool {
        let exposure_matches = header.number("EXPTIME").is_none_or(|seconds| {
            (seconds - self.exposure_s).abs() <= (self.exposure_s * EXPOSURE_TOLERANCE).max(0.001)
        });
        let bin_matches = header.number("XBINNING").is_none_or(|bin| bin == f64::from(config.bin.max(1)));
        exposure_matches && bin_matches
    }

    /// Whether this capture chooses the region read. Not on a sensor whose size its driver
    /// does not know yet (a DSLR's before its first frame: a 0x0 crop is refused), nor where
    /// the driver only reports `CCD_FRAME`: both send the whole sensor, whatever its size.
    fn sets_the_crop(&self) -> bool {
        self.info.has_sensor_size() && self.device().is_ok_and(|device| !device.is_read_only("CCD_FRAME"))
    }
}

/// Whether `sent` is `asked`, or what a driver cut it to: ZWO's, SVBony's and Player One's
/// read binned widths in 8s or 4s and heights in 2s (an IMX571 at bin 2 is 3120 px, not
/// 3124). `CCD_FRAME` cannot tell: libindi writes the size asked for back over theirs.
fn is_trimmed(sent: (u32, u32), asked: (u32, u32)) -> bool {
    let within = |sent: u32, asked: u32, step: u32| sent <= asked && asked - sent < step;
    within(sent.0, asked.0, 8) && within(sent.1, asked.1, 2)
}

/// What a driver's answer means for the capture.
fn refusal(heard: Heard) -> CameraError {
    match heard {
        Heard::Refused { property, reason } if property == EXPOSURE => {
            CameraError::ExposureFailed(reason.unwrap_or_else(|| "the driver refused the exposure".to_string()))
        }
        Heard::Refused { property, reason } => CameraError::InvalidParameter {
            name: property,
            message: reason.unwrap_or_else(|| "refused by the driver".to_string()),
        },
        Heard::Aborted => CameraError::ExposureFailed("another program aborted the exposure".to_string()),
        Heard::Disconnected | Heard::Frame(_) => CameraError::Disconnected,
    }
}

impl SdkExposure for IndiExposure<'_> {
    fn info(&self) -> &CameraInfo {
        self.info
    }

    /// Every frame is an exposure of its own, a stream's too. A driver's video stream sends
    /// 8-bit `.stream` BLOBs exposed by `STREAMING_EXPOSURE`, not FITS: a stream once
    /// delivered one frame, then failed every other as "FITS END keyword not found".
    fn acquisition(&self, _config: &CaptureConfig) -> Acquisition {
        Acquisition::Single
    }

    /// Asks for uncompressed FITS, the only frames `frame` reads, whatever an earlier client
    /// (Ekos) chose; then waits for the driver's answers, failing on a refusal.
    fn apply(&mut self, config: &CaptureConfig) -> CameraResult<()> {
        let device = self.device()?;
        self.switch_on(&device, "CCD_TRANSFER_FORMAT", "FORMAT_FITS")?;
        self.switch_on(&device, "CCD_COMPRESSION", "INDI_DISABLED")?;
        self.switch_on(&device, "CCD_FRAME_TYPE", "FRAME_LIGHT")?;

        let bin = f64::from(config.bin);
        self.set_numbers(&device, "CCD_BINNING", vec![("HOR_BIN", bin), ("VER_BIN", bin)])?;

        // `CCD_FRAME` is in unbinned pixels; a config's ROI is in binned ones, as the SDKs take
        // it. Sent as-is, a binned crop read half its size from the wrong place.
        // Without one to send, the driver reads its whole sensor.
        let scale = u32::from(config.bin.max(1));
        let (x, y, w, h) = config
            .roi
            .map_or((0, 0, self.info.max_width, self.info.max_height), |(x, y, w, h)| {
                (x * scale, y * scale, w * scale, h * scale)
            });
        let frame = [("X", x), ("Y", y), ("WIDTH", w), ("HEIGHT", h)].map(|(element, v)| (element, f64::from(v)));
        if self.sets_the_crop() {
            self.set_numbers(&device, "CCD_FRAME", frame.to_vec())?;
        }

        self.set_control(&device, &GAIN, config.gain)?;
        self.set_control(&device, &OFFSET, config.offset)?;
        let deadline = tokio::time::Instant::now() + ANSWER_WAIT;
        self.runtime.block_on(self.watch.acknowledged(deadline)).map_err(refusal)
    }

    fn set_target_temperature(&mut self, temp_c: f64) -> CameraResult<()> {
        self.runtime.block_on(cooler::set_target(self.client, self.device, temp_c))
    }

    fn set_cooler(&mut self, enabled: bool) -> CameraResult<()> {
        self.runtime.block_on(cooler::switch(self.client, self.device, enabled))
    }

    /// A device whose driver restarted defines no `CCD_EXPOSURE` until it is connected
    /// again: that is a lost camera, for recovery to reopen, not a frame to wait for.
    fn start(&mut self, _acquisition: Acquisition) -> CameraResult<()> {
        if self.device()?.get_number(EXPOSURE, "CCD_EXPOSURE_VALUE").is_none() {
            return Err(CameraError::Disconnected);
        }
        self.watch.watch(EXPOSURE);
        let trigger = self.client.set_number(self.device, EXPOSURE, vec![("CCD_EXPOSURE_VALUE", self.exposure_s)]);
        self.runtime.block_on(trigger).map_err(|_| CameraError::Disconnected)
    }

    /// Waits for the driver to have ended it, so the next capture does not hear its end.
    fn abort(&mut self, _acquisition: Acquisition) {
        if !self.device().is_ok_and(|device| device.get_switch("CCD_ABORT_EXPOSURE", "ABORT").is_some()) {
            return;
        }
        let abort = self.client.set_switch(self.device, "CCD_ABORT_EXPOSURE", vec![("ABORT", SwitchState::On)]);
        if self.runtime.block_on(abort).is_ok() {
            self.runtime.block_on(self.watch.ended(ABORT_WAIT));
        }
    }

    /// INDI frames arrive self-describing; this is only the size the stall budget expects
    /// — the same estimate the capture watchdog derives its own timeout from.
    fn frame_len(&mut self, config: &CaptureConfig) -> CameraResult<usize> {
        Ok(config.frame_bytes(self.info))
    }

    fn delivers_frames(&self) -> bool {
        true
    }

    fn poll(&mut self, progress: &Progress, _buffer: &mut [u8]) -> Poll {
        let failed = |error| Poll::Failed { error, stream_ended: false };
        match self.runtime.block_on(self.watch.next(POLL_WAIT)) {
            Some(Heard::Frame(blob)) => self.frame(blob, progress.config),
            Some(heard) => failed(refusal(heard)),
            None if self.runtime.block_on(self.client.is_connected()) => Poll::Pending,
            None => failed(CameraError::Disconnected),
        }
    }
}

#[cfg(test)]
#[path = "exposure_tests.rs"]
mod tests;
