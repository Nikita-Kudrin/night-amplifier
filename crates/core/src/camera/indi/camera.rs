//! INDI Camera Implementation

use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use tokio::runtime::Handle;

use super::provider::{camera_info, ccd_devices};
use crate::camera::exposure::{Acquisition, ExposureLoop, Poll, Progress, SdkExposure};
use crate::camera::{
    BufferPool, Camera, CameraError, CameraInfo, CameraResult, CameraStatus, CaptureConfig,
    IndiEndpoint, RawFrame,
};
use crate::indi::client::{BlobWatch, IndiClient};
use crate::indi::device::{IndiDevice, CONNECTION};
use crate::indi::error::IndiError;
use crate::indi::fits_decoder::FitsDecoder;
use crate::indi::xml::{BlobEnable, SwitchState};

/// The BLOB property an INDI CCD sends its frames on.
const FRAME_BLOB: &str = "CCD1";

/// How long a driver may take to open its device and define the CCD's properties.
const DEVICE_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// How long one poll waits for a BLOB before checking for a cancel.
const POLL_WAIT: Duration = Duration::from_millis(5);

pub struct IndiCamera {
    client: IndiClient,
    /// The runtime the camera was opened on. Capture and monitor threads are plain
    /// threads, where `Handle::current()` panics, so every call blocks on this one.
    runtime: Handle,
    device_name: String,
    info: CameraInfo,
    exposure: ExposureLoop,
    decode_buffer: Vec<u8>,
    pool: BufferPool,
}

impl IndiCamera {
    /// The exposure loop and the INDI calls it drives, borrowed from this camera at once.
    fn adapter(&mut self, runtime: Handle, exposure_s: f64) -> (&mut ExposureLoop, IndiExposure<'_>) {
        let Self { client, device_name, info, exposure, decode_buffer, pool, .. } = self;
        let sdk = IndiExposure {
            client,
            device: device_name,
            info,
            runtime,
            exposure_s,
            decode_buffer,
            pool,
            blobs: None,
        };
        (exposure, sdk)
    }

    pub async fn connect(endpoint: &IndiEndpoint, index: usize) -> CameraResult<Self> {
        let mut client = IndiClient::new();
        client
            .connect(&endpoint.host, endpoint.port, Duration::from_secs(3))
            .await
            .map_err(|e| CameraError::OpenFailed(e.to_string()))?;

        tokio::time::sleep(endpoint.definitions_wait).await;

        let mut ccds = ccd_devices(client.list_devices().await);
        if index >= ccds.len() {
            return Err(CameraError::InvalidCameraIndex { index, count: ccds.len() });
        }
        let listed = ccds.swap_remove(index);
        let device_name = listed.name.clone();
        let device = connect_device(&client, &listed).await?;

        // Ensure BLOBs are enabled for this connection
        client
            .enable_blob(&device_name, Some(FRAME_BLOB), BlobEnable::Also)
            .await
            .map_err(|e| CameraError::OpenFailed(e.to_string()))?;

        let info = camera_info(&device, index);
        Ok(Self {
            client,
            runtime: Handle::current(),
            device_name,
            info,
            exposure: ExposureLoop::new(),
            decode_buffer: Vec::new(),
            pool: BufferPool::new(),
        })
    }

    fn block_on<F: std::future::Future>(&self, future: F) -> F::Output {
        tokio::task::block_in_place(|| self.runtime.block_on(future))
    }

    async fn check_connection(&self) -> CameraResult<()> {
        if !self.client.is_connected().await {
            Err(CameraError::Disconnected)
        } else {
            Ok(())
        }
    }
}

/// The device as it reads once its driver holds it open. A CCD driver defines `CCD_INFO`,
/// `CCD_EXPOSURE` and the frame BLOB only after `CONNECTION.CONNECT`, so a device nothing
/// has connected yet (no Ekos session before ours) is switched on here and waited for.
async fn connect_device(client: &IndiClient, device: &IndiDevice) -> CameraResult<IndiDevice> {
    if device.is_connected() || !device.properties.contains_key(CONNECTION) {
        return Ok(device.clone());
    }
    let switches = vec![("CONNECT", SwitchState::On), ("DISCONNECT", SwitchState::Off)];
    client
        .set_switch(&device.name, CONNECTION, switches)
        .await
        .map_err(|e| CameraError::OpenFailed(e.to_string()))?;
    let deadline = tokio::time::Instant::now() + DEVICE_CONNECT_TIMEOUT;
    loop {
        let ready = client.get_device(&device.name).await.filter(|d| d.properties.contains_key("CCD_INFO"));
        if let Some(ready) = ready {
            return Ok(ready);
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(CameraError::OpenFailed(format!("{} did not connect", device.name)));
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

impl Camera for IndiCamera {
    fn info(&self) -> &CameraInfo {
        &self.info
    }

    fn gain_presets(&self) -> CameraResult<crate::camera::GainPresets> {
        Ok(crate::camera::GainPresets::default())
    }

    fn status(&self) -> CameraResult<CameraStatus> {
        self.block_on(async {
            self.check_connection().await?;

            let mut status = CameraStatus {
                temperature_c: 0.0,
                cooler_on: false,
                cooler_power: None,
                dew_heater_on: false,
                is_exposing: false,
                current_gain: 0,
                current_offset: 0,
                current_exposure_us: 0,
            };

            if let Some(dev) = self.client.get_device(&self.device_name).await {
                if let Some(num) = dev.get_number("CCD_TEMPERATURE", "CCD_TEMPERATURE_VALUE") {
                    status.temperature_c = num.value;
                }
                if let Some(sw) = dev.get_switch("CCD_COOLER", "COOLER_ON") {
                    status.cooler_on = sw.value == SwitchState::On;
                }
                if let Some(num) = dev.get_number("CCD_COOLER_POWER", "CCD_COOLER_VALUE") {
                    status.cooler_power = Some(num.value);
                }
            }

            Ok(status)
        })
    }

    fn capture(&mut self, config: &CaptureConfig) -> CameraResult<RawFrame> {
        let runtime = self.runtime.clone();
        tokio::task::block_in_place(|| {
            runtime.block_on(self.check_connection())?;
            let exposure_s = config.exposure_us as f64 / 1_000_000.0;
            let (exposure, mut sdk) = self.adapter(runtime, exposure_s);
            exposure.capture(&mut sdk, config)
        })
    }

    fn invalidate_config_cache(&mut self) {
        self.exposure.invalidate();
    }

    fn cancel(&self) {
        self.exposure.cancel();
    }

    fn cancel_token(&self) -> Arc<AtomicBool> {
        self.exposure.cancel_token()
    }

    fn close(&mut self) -> CameraResult<()> {
        let mut client = self.client.clone();
        self.block_on(async move { client.disconnect().await });
        Ok(())
    }

    fn provider_name(&self) -> &'static str {
        "indi"
    }

    fn set_target_temperature(&mut self, temp_c: f64) -> CameraResult<()> {
        self.block_on(async {
            self.client
                .set_number(
                    &self.device_name,
                    "CCD_TEMPERATURE",
                    vec![("CCD_TEMPERATURE_VALUE", temp_c)],
                )
                .await
                .map_err(|e| CameraError::CoolingFailed(e.to_string()))
        })
    }

    fn set_cooler(&mut self, on: bool) -> CameraResult<()> {
        self.block_on(async {
            let state = if on {
                SwitchState::On
            } else {
                SwitchState::Off
            };
            let other = if on {
                SwitchState::Off
            } else {
                SwitchState::On
            };
            self.client
                .set_switch(
                    &self.device_name,
                    "CCD_COOLER",
                    vec![("COOLER_ON", state), ("COOLER_OFF", other)],
                )
                .await
                .map_err(|e| CameraError::CoolingFailed(e.to_string()))
        })
    }

    fn set_dew_heater(&mut self, _enabled: bool, _power: i32) -> CameraResult<()> {
        // INDI doesn't have a standard dew heater property, mostly vendor specific.
        Ok(())
    }
}

/// INDI's calls for the shared [`ExposureLoop`]: properties over the client, frames as
/// FITS BLOBs. Property writes that fail are ignored, as they always were — a driver
/// without, say, `CCD_OFFSET` still exposes.
struct IndiExposure<'a> {
    client: &'a IndiClient,
    device: &'a str,
    info: &'a CameraInfo,
    runtime: Handle,
    /// `CCD_EXPOSURE` both sets the length and triggers, so it is sent at start.
    exposure_s: f64,
    decode_buffer: &'a mut Vec<u8>,
    pool: &'a mut BufferPool,
    /// Taken before an exposure is triggered and dropped with the adapter, so nothing
    /// sent between captures queues up — only the exposure in flight is read.
    blobs: Option<BlobWatch>,
}

impl IndiExposure<'_> {
    /// Turns `on` on in a one-of-many switch, which turns its siblings off.
    fn set_switch(&self, property: &str, on: &str) {
        let elements = vec![(on, SwitchState::On)];
        let _ = self
            .runtime
            .block_on(self.client.set_switch(self.device, property, elements));
    }

    fn set_numbers(&self, property: &str, elements: Vec<(&str, f64)>) {
        let _ = self
            .runtime
            .block_on(self.client.set_number(self.device, property, elements));
    }

    fn decode(&mut self, blob: &str) -> CameraResult<RawFrame> {
        FitsDecoder::decode_base64_blob(blob, self.decode_buffer)
            .and_then(|()| FitsDecoder::parse_fits_buffer(self.decode_buffer, self.pool))
            .map_err(|e| CameraError::ExposureFailed(e.to_string()))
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

    /// Asks for uncompressed FITS, the only frames `decode` reads, whatever an earlier
    /// client (Ekos) chose.
    fn apply(&mut self, config: &CaptureConfig) -> CameraResult<()> {
        self.set_switch("CCD_TRANSFER_FORMAT", "FORMAT_FITS");
        self.set_switch("CCD_COMPRESSION", "INDI_DISABLED");
        let frame_type = vec![
            ("FRAME_LIGHT", SwitchState::On),
            ("FRAME_BIAS", SwitchState::Off),
            ("FRAME_DARK", SwitchState::Off),
            ("FRAME_FLAT", SwitchState::Off),
        ];
        let _ = self
            .runtime
            .block_on(self.client.set_switch(self.device, "CCD_FRAME_TYPE", frame_type));

        let bin = f64::from(config.bin);
        self.set_numbers("CCD_BINNING", vec![("HOR_BIN", bin), ("VER_BIN", bin)]);

        let (x, y, w, h) = config
            .roi
            .unwrap_or((0, 0, self.info.max_width, self.info.max_height));
        self.set_numbers(
            "CCD_FRAME",
            vec![
                ("X", f64::from(x)),
                ("Y", f64::from(y)),
                ("WIDTH", f64::from(w)),
                ("HEIGHT", f64::from(h)),
            ],
        );

        self.set_numbers("CCD_GAIN", vec![("GAIN", f64::from(config.gain))]);
        self.set_numbers("CCD_OFFSET", vec![("OFFSET", f64::from(config.offset))]);
        Ok(())
    }

    /// Watches for the BLOB before anything can send one.
    fn start(&mut self, _acquisition: Acquisition) -> CameraResult<()> {
        self.blobs = Some(self.client.watch_blobs(self.device, FRAME_BLOB));
        self.runtime
            .block_on(self.client.set_number(
                self.device,
                "CCD_EXPOSURE",
                vec![("CCD_EXPOSURE_VALUE", self.exposure_s)],
            ))
            .map_err(|e| CameraError::ExposureFailed(e.to_string()))
    }

    fn abort(&mut self, _acquisition: Acquisition) {
        self.set_switch("CCD_ABORT_EXPOSURE", "ABORT");
    }

    /// INDI frames arrive self-describing; this is only the size the stall budget expects
    /// — the same estimate the capture watchdog derives its own timeout from.
    fn frame_len(&mut self, config: &CaptureConfig) -> CameraResult<usize> {
        Ok(config.frame_bytes(self.info))
    }

    fn poll(&mut self, _progress: &Progress, _buffer: &mut [u8]) -> Poll {
        let (client, device) = (self.client, self.device);
        let blobs = self
            .blobs
            .get_or_insert_with(|| client.watch_blobs(device, FRAME_BLOB));
        let failed = |error| Poll::Failed {
            error,
            stream_ended: false,
        };
        match self.runtime.block_on(blobs.next(POLL_WAIT)) {
            // Another client's video stream shares the BLOB; its frames are not ours.
            Ok(Some(blob)) if blob.format.starts_with(".stream") => Poll::Pending,
            Ok(Some(blob)) if blob.format != ".fits" => failed(CameraError::ExposureFailed(format!(
                "the driver sent a {} frame, not FITS",
                blob.format
            ))),
            Ok(Some(blob)) => {
                match self.decode(&blob.value) {
                    Ok(frame) => Poll::Delivered(frame),
                    Err(error) => failed(error),
                }
            }
            Ok(None) if self.runtime.block_on(client.is_connected()) => Poll::Pending,
            Ok(None) | Err(IndiError::Disconnected) => failed(CameraError::Disconnected),
            Err(e) => failed(CameraError::ExposureFailed(e.to_string())),
        }
    }
}

impl Drop for IndiCamera {
    fn drop(&mut self) {
        let mut client = self.client.clone();
        self.runtime.spawn(async move {
            client.disconnect().await;
        });
    }
}

#[cfg(test)]
#[path = "camera_tests.rs"]
mod tests;
