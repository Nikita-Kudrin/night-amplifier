//! INDI Camera Implementation

use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use tokio::runtime::Handle;
use tracing::info;

use super::controls::{self, GAIN, OFFSET};
use super::exposure::IndiExposure;
use super::provider::{camera_info, ccd_devices, sensor_size};
use super::watch::{DriverWatch, EXPOSURE};
use crate::camera::exposure::ExposureLoop;
use crate::camera::{
    BufferPool, Camera, CameraError, CameraInfo, CameraResult, CameraStatus, CaptureConfig,
    IndiEndpoint, RawFrame,
};
use crate::indi::handshake::connect_device;
use crate::indi::client::IndiClient;
use crate::indi::device::IndiDevice;
use crate::indi::xml::{BlobEnable, PropertyState, SwitchState};

/// The BLOB property an INDI CCD sends its frames on.
const FRAME_BLOB: &str = "CCD1";

pub struct IndiCamera {
    client: IndiClient,
    /// The runtime the camera was opened on. Capture and monitor threads are plain
    /// threads, where `Handle::current()` panics, so every call blocks on this one.
    runtime: Handle,
    device_name: String,
    info: CameraInfo,
    exposure: ExposureLoop,
    pool: BufferPool,
    /// See [`DriverWatch::aborts_unanswered`]: the watch is a capture's, the debt outlives it.
    aborts_unanswered: u32,
}

impl IndiCamera {
    /// The exposure loop and the INDI calls it drives, borrowed from this camera at once.
    /// Watches the driver from before anything is sent, so no answer is missed.
    fn adapter(&mut self, runtime: Handle, exposure_s: f64) -> (&mut ExposureLoop, IndiExposure<'_>) {
        let Self { client, device_name, info, exposure, pool, aborts_unanswered, .. } = self;
        let watch = DriverWatch::new(client, device_name, FRAME_BLOB, *aborts_unanswered);
        let sdk = IndiExposure { client, device: device_name, info, runtime, exposure_s, pool, watch };
        (exposure, sdk)
    }

    /// The CCD at `index` of the server's CCDs by name. Only as good as the moment the
    /// list was read: [`Self::connect_named`] is what Connect and recovery open.
    pub async fn connect(endpoint: &IndiEndpoint, index: usize) -> CameraResult<Self> {
        let client = Self::open_client(endpoint).await?;
        tokio::time::sleep(endpoint.definitions_wait).await;
        let mut ccds = ccd_devices(client.list_devices().await);
        if index >= ccds.len() {
            return Err(CameraError::InvalidCameraIndex { index, count: ccds.len() });
        }
        let listed = ccds.swap_remove(index);
        Self::open_device(client, listed, index).await
    }

    /// The CCD named `name`, listed at `index`. Each listing is a connection of its own,
    /// read after a wait, so a driver answering late or restarting between listing and
    /// opening moved every index after it: opened by index, Connect could install the
    /// guide camera as Main. Waits for the device itself, at most `named_device_wait`.
    pub async fn connect_named(endpoint: &IndiEndpoint, name: &str, index: usize) -> CameraResult<Self> {
        let client = Self::open_client(endpoint).await?;
        let deadline = tokio::time::Instant::now() + endpoint.named_device_wait;
        loop {
            let found = client.get_device(name).await.filter(IndiDevice::is_ccd);
            if let Some(listed) = found {
                return Self::open_device(client, listed, index).await;
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(CameraError::OpenFailed(format!("'{name}' is not on the INDI server")));
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    async fn open_client(endpoint: &IndiEndpoint) -> CameraResult<IndiClient> {
        let mut client = IndiClient::new();
        client
            .connect(&endpoint.host, endpoint.port, Duration::from_secs(3))
            .await
            .map_err(|e| CameraError::OpenFailed(e.to_string()))?;
        Ok(client)
    }

    async fn open_device(client: IndiClient, listed: IndiDevice, index: usize) -> CameraResult<Self> {
        let device_name = listed.name.clone();
        let device = connect_device(&client, &listed, "CCD_INFO").await.map_err(|e| CameraError::OpenFailed(e.to_string()))?;
        client
            .enable_blob(&device_name, Some(FRAME_BLOB), BlobEnable::Also)
            .await
            .map_err(|e| CameraError::OpenFailed(e.to_string()))?;

        let info = camera_info(&device, index);
        let (width, height) = info.sensor_size_or_largest();
        client.fit_frame(width, height, u32::from(info.bit_depth));
        Ok(Self {
            client,
            runtime: Handle::current(),
            device_name,
            info,
            exposure: ExposureLoop::new(),
            pool: BufferPool::new(),
            aborts_unanswered: 0,
        })
    }

    fn block_on<F: std::future::Future>(&self, future: F) -> F::Output {
        tokio::task::block_in_place(|| self.runtime.block_on(future))
    }

    /// A DSLR's driver (`indi_gphoto_ccd`) reads its sensor's size off the first frame and
    /// reports 0x0 until then. The next capture sends its full config, the crop included.
    fn learn_sensor_size(&mut self, frame: &RawFrame, bin: u8) {
        if self.info.has_sensor_size() {
            return;
        }
        let device = self.runtime.block_on(self.client.get_device(&self.device_name));
        let bin = u32::from(bin.max(1));
        let (width, height) = device
            .map(|device| sensor_size(&device))
            .filter(|&(width, height)| width > 0 && height > 0)
            .unwrap_or((frame.width * bin, frame.height * bin));
        info!(camera = %self.device_name, width, height, "INDI driver knows its sensor's size now");
        (self.info.max_width, self.info.max_height) = (width, height);
        self.client.fit_frame(width, height, u32::from(self.info.bit_depth));
        self.exposure.invalidate();
    }

    async fn check_connection(&self) -> CameraResult<()> {
        if !self.client.is_connected().await {
            Err(CameraError::Disconnected)
        } else {
            Ok(())
        }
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
                status.is_exposing = dev.get_property_state(EXPOSURE) == Some(PropertyState::Busy);
                status.current_gain = controls::find(&dev, &GAIN).map_or(0, |(_, gain)| gain.value.round() as i32);
                status.current_offset = controls::find(&dev, &OFFSET).map_or(0, |(_, offset)| offset.value.round() as i32);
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
            let captured = exposure.capture(&mut sdk, config);
            self.aborts_unanswered = sdk.watch.aborts_unanswered();
            let frame = captured?;
            self.learn_sensor_size(&frame, config.bin);
            Ok(frame)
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

    /// A driver without `CCD_COOLER` (the CCD simulator, many CCDs) regulates once it has a
    /// target temperature; a switch it never defined is not sent.
    fn set_cooler(&mut self, on: bool) -> CameraResult<()> {
        self.block_on(async {
            let device = self.client.get_device(&self.device_name).await;
            if !device.is_some_and(|device| device.properties.contains_key("CCD_COOLER")) {
                return Ok(());
            }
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
pub(super) mod tests;
