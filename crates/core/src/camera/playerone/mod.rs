//! Player One Astronomy camera implementation

pub mod ffi_types;
pub mod sdk;
pub mod shim;

use shim::Camera as POACamera;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use super::error::{CameraError, CameraResult};
use super::sdk_call::{sdk_call, sdk_reading};
use super::traits::{Camera, CameraProvider};
use super::exposure::{ExposureLoop, SdkExposure};
use super::types::{CameraInfo, CameraStatus, CaptureConfig, GainPresets, RawFrame};
use crate::ffi_safety::catch_ffi_panic;

mod capture;
mod properties;
mod sensor_mode;

use capture::PlayerOneExposure;
pub use properties::camera_info_from_description;

/// Apply the `USB_BANDWIDTH_ENV` field switch, then read the limit back. The read-back is
/// `info` while the switch is set: a field log at the default level must say what the
/// stream ran at, or the experiment answers nothing.
fn apply_usb_bandwidth_override(camera: &mut POACamera, name: &str) {
    let requested = super::types::usb_bandwidth_override();
    if let Some(percent) = requested {
        let range = match catch_ffi_panic("PlayerOne::usb_bandwidth_range", || camera.usb_bandwidth_range()) {
            Ok(Some(Ok(range))) => Some(range),
            _ => None,
        };
        match super::types::usb_bandwidth_within(percent, range) {
            Err((min, max)) => tracing::warn!(
                camera = %name, percent, min, max,
                "USB bandwidth limit is outside what this camera accepts; not applied"
            ),
            Ok(limit) => {
                let applied = catch_ffi_panic("PlayerOne::set_usb_bandwidth_limit", || {
                    camera.set_usb_bandwidth_limit(limit)
                })
                .map_err(|e| e.to_string())
                .and_then(|result| result);
                if let Err(e) = applied {
                    tracing::warn!(camera = %name, percent, error = %e, "USB bandwidth limit was not applied");
                }
            }
        }
    }
    let Ok(Ok(limit)) = catch_ffi_panic("PlayerOne::usb_bandwidth_limit", || camera.usb_bandwidth_limit()) else {
        return;
    };
    if requested.is_some() {
        tracing::info!(camera = %name, usb_bandwidth_limit = limit, requested, "USB bandwidth limit");
    } else {
        tracing::debug!(camera = %name, usb_bandwidth_limit = limit, "USB bandwidth limit");
    }
}

/// Player One camera provider
pub struct PlayerOneProvider;

impl PlayerOneProvider {
    pub fn new() -> Self {
        Self
    }
}

impl Default for PlayerOneProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl CameraProvider for PlayerOneProvider {
    fn name(&self) -> &'static str {
        "PlayerOne"
    }

    fn is_available(&self) -> bool {
        true
    }

    fn camera_count(&self) -> CameraResult<usize> {
        catch_ffi_panic("PlayerOne::camera_count", || POACamera::all_cameras().len())
            .map_err(CameraError::from)
    }

    fn list_cameras(&self) -> CameraResult<Vec<CameraInfo>> {
        let descriptions = catch_ffi_panic("PlayerOne::list_cameras", POACamera::all_cameras)?;
        Ok(descriptions
            .iter()
            .map(camera_info_from_description)
            .collect())
    }

    fn identities(&self) -> CameraResult<Vec<crate::camera::DeviceIdentity>> {
        Ok(self
            .list_cameras()?
            .iter()
            .map(|info| crate::camera::DeviceIdentity::of(info).with_device_id(info.id))
            .collect())
    }

    fn open(&self, index: usize) -> CameraResult<Box<dyn Camera>> {
        let camera = PlayerOneCamera::open(index)?;
        Ok(Box::new(camera))
    }
}

/// Player One camera handle
pub struct PlayerOneCamera {
    camera: POACamera,
    info: CameraInfo,
    exposure: ExposureLoop,
}

impl PlayerOneCamera {
    /// The exposure loop and the SDK calls it drives, borrowed from this camera at once.
    fn adapter(&mut self) -> (&mut ExposureLoop, PlayerOneExposure<'_>) {
        let Self { camera, info, exposure } = self;
        (exposure, PlayerOneExposure { camera, info })
    }

    pub fn open(index: usize) -> CameraResult<Self> {
        let descriptions = catch_ffi_panic("PlayerOne::open::all_cameras", POACamera::all_cameras)?;
        if descriptions.is_empty() {
            return Err(CameraError::NoCamerasFound);
        }
        if index >= descriptions.len() {
            return Err(CameraError::InvalidCameraIndex {
                index,
                count: descriptions.len(),
            });
        }

        let description = descriptions.into_iter().nth(index).unwrap();
        let mut info = camera_info_from_description(&description);

        let mut camera = sdk_call("PlayerOne::open::description.open", CameraError::OpenFailed, || {
            description.open()
        })?;

        info.sensor_modes = sensor_mode::list_sensor_modes(camera.id());
        info.has_dew_heater = camera.is_config_supported(ffi_types::POAConfig::POA_HEATER_POWER);

        apply_usb_bandwidth_override(&mut camera, &info.name);

        Ok(Self {
            camera,
            info,
            exposure: ExposureLoop::new(),
        })
    }
}

impl Camera for PlayerOneCamera {
    fn info(&self) -> &CameraInfo {
        &self.info
    }

    fn gain_presets(&self) -> CameraResult<GainPresets> {
        Ok(GainPresets {
            highest_dr: 0,
            hcg: self.info.hcg_gain,
            unity: self.info.unity_gain,
            lowest_rn: self.info.max_gain,
            offset_highest_dr: 10,
            offset_hcg: 30,
            offset_unity: 20,
            offset_lowest_rn: 50,
        })
    }

    fn status(&self) -> CameraResult<CameraStatus> {
        let temperature = sdk_reading("PlayerOne::temperature", 0.0, || self.camera.temperature())? as f64;

        let current_gain = sdk_reading("PlayerOne::gain", (0, false), || self.camera.gain())?.0 as i32;

        let current_offset = sdk_reading("PlayerOne::offset", 0, || self.camera.offset())? as i32;

        let current_exposure_us = sdk_reading("PlayerOne::exposure", (0, false), || self.camera.exposure())?.0 as u64;

        let cooler_power = if self.info.has_cooler {
            Some(sdk_reading("PlayerOne::cooler_power", 0, || self.camera.cooler_power())? as f64)
        } else {
            None
        };

        let cooler_on = if self.info.has_cooler {
            sdk_reading("PlayerOne::cooler", false, || self.camera.cooler())?
        } else {
            false
        };

        let dew_heater_on = if self.info.has_dew_heater {
            sdk_reading("PlayerOne::dew_heater_power", 0, || self.camera.dew_heater_power())? > 0
        } else {
            false
        };

        Ok(CameraStatus {
            temperature_c: temperature,
            cooler_power,
            cooler_on,
            is_exposing: false,
            current_gain,
            current_offset,
            current_exposure_us,
            dew_heater_on,
        })
    }

    fn set_target_temperature(&mut self, temp_c: f64) -> CameraResult<()> {
        self.adapter().1.set_target_temperature(temp_c)
    }

    fn set_cooler(&mut self, enabled: bool) -> CameraResult<()> {
        self.adapter().1.set_cooler(enabled)
    }

    fn set_dew_heater(&mut self, enabled: bool, power: i32) -> CameraResult<()> {
        if !self.info.has_dew_heater {
            return Err(CameraError::ParameterNotSupported("dew_heater".to_string()));
        }
        let power_val = if enabled { power as i64 } else { 0 };
        let refused = |e| CameraError::ParameterNotSupported(format!("dew_heater: {e}"));
        sdk_call("PlayerOne::set_dew_heater_power", refused, || self.camera.set_dew_heater_power(power_val))
    }

    fn capture(&mut self, config: &CaptureConfig) -> CameraResult<RawFrame> {
        let (exposure, mut sdk) = self.adapter();
        exposure.capture(&mut sdk, config)
    }

    fn invalidate_config_cache(&mut self) {
        self.exposure.invalidate();
    }

    fn end_stream(&mut self) {
        let (exposure, mut sdk) = self.adapter();
        exposure.end_stream(&mut sdk);
    }

    fn cancel(&self) {
        self.exposure.cancel();
    }

    fn cancel_token(&self) -> Arc<AtomicBool> {
        self.exposure.cancel_token()
    }

    fn close(&mut self) -> CameraResult<()> {
        Ok(())
    }

    fn provider_name(&self) -> &'static str {
        "PlayerOne"
    }
}
