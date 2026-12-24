//! QHYCCD camera implementation

use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

pub mod ffi_types;
pub mod sdk;
pub mod shim;

use crate::ffi_safety::catch_ffi_panic;
use crate::CfaPattern;
use ffi_types::ControlId;
use shim::{scan_cameras, QhyHandle};

use super::error::{CameraError, CameraResult};
use super::exposure::{Acquisition, ExposureLoop, Poll, Progress, SdkExposure, WaitError};
use super::sdk_call::{sdk_call, sdk_reading, sdk_setting};
use super::traits::{Camera, CameraProvider};
use super::types::{
    CameraInfo, CameraStatus, CaptureConfig, GainPresets, ImageFormat, RawFrame, SensorType,
};

/// QHY camera provider
pub struct QhyProvider;

impl QhyProvider {
    pub fn new() -> Self {
        Self
    }
}

impl Default for QhyProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl CameraProvider for QhyProvider {
    fn name(&self) -> &'static str {
        "QHY"
    }

    fn is_available(&self) -> bool {
        sdk::QhySdk::try_load().is_some()
    }

    fn camera_count(&self) -> CameraResult<usize> {
        let cameras = catch_ffi_panic("QHY::scan_cameras", scan_cameras)?.unwrap_or_default();
        Ok(cameras.len())
    }

    /// Every scanned device, in scan order so positions match `open(index)`.
    fn list_cameras(&self) -> CameraResult<Vec<CameraInfo>> {
        let ids = catch_ffi_panic("QHY::scan_cameras", scan_cameras)?.unwrap_or_default();
        Ok(ids
            .iter()
            .enumerate()
            .map(|(index, id)| describe(id, index as i32))
            .collect())
    }

    /// From the scan alone: `list_cameras` opens every device. The QHY id string is
    /// model plus serial, so it serves as both.
    fn identities(&self) -> CameraResult<Vec<crate::camera::DeviceIdentity>> {
        let ids = catch_ffi_panic("QHY::scan_cameras", scan_cameras)?.unwrap_or_default();
        Ok(ids
            .into_iter()
            .map(|id| {
                let serial = crate::camera::identity::normalize_serial(&id);
                crate::camera::DeviceIdentity::new(id, serial)
            })
            .collect())
    }

    fn open(&self, index: usize) -> CameraResult<Box<dyn Camera>> {
        let camera = QhyCamera::open(index)?;
        Ok(Box::new(camera))
    }
}

/// Capabilities need an open handle (QHY has no `ASIGetCameraProperty`), but a device another
/// handle holds is described from its id alone and never opened — a second open of an open
/// QHY id is undocumented, and closing it could close the live camera. One that fails to
/// open is described the same way: dropping it shifted every later device onto its
/// neighbour's position.
fn describe(id: &str, index: i32) -> CameraInfo {
    catch_ffi_panic("QHY::open_camera", || QhyHandle::open_if_free(id))
        .ok()
        .and_then(Result::ok)
        .and_then(|camera| build_camera_info(&camera, id, index).ok())
        .unwrap_or_else(|| camera_info_from_id(id, index))
}

/// What the scan alone says: the QHY id is model plus serial.
fn camera_info_from_id(id: &str, index: i32) -> CameraInfo {
    CameraInfo {
        name: id.to_string(),
        id: index,
        serial: crate::camera::identity::normalize_serial(id),
        ..Default::default()
    }
}

fn build_camera_info(camera: &QhyHandle, id: &str, index: i32) -> CameraResult<CameraInfo> {
    let chip = sdk_call("QHY::chip_info", CameraError::OpenFailed, || camera.chip_info())?;

    let mut info = CameraInfo {
        max_width: chip.img_w,
        max_height: chip.img_h,
        pixel_size_x_um: chip.pixel_w,
        pixel_size_y_um: chip.pixel_h,
        sensor_type: if chip.bayer == "MONO" {
            SensorType::Mono
        } else {
            SensorType::Color
        },
        ..camera_info_from_id(id, index)
    };
    if let Ok(Ok((_, max, _))) =
        catch_ffi_panic("QHY::gain_range", || camera.param_range(ControlId::Gain))
    {
        info.max_gain = max as i32;
    }

    info.has_cooler = camera.is_control_available(ControlId::Cooler);
    info.supported_bins = camera.supported_bins();
    info.bayer_pattern = CfaPattern::from_name(&chip.bayer);
    info.bit_depth = chip.bpp as u8;
    info.supported_formats = if chip.bpp > 8 {
        vec![ImageFormat::Raw16, ImageFormat::Raw8]
    } else {
        vec![ImageFormat::Raw8]
    };
    Ok(info)
}

pub struct QhyCamera {
    camera: QhyHandle,
    info: CameraInfo,
    exposure: ExposureLoop,
}

impl QhyCamera {
    /// The exposure loop and the SDK calls it drives, borrowed from this camera at once.
    fn adapter(&mut self) -> (&mut ExposureLoop, QhyExposure<'_>) {
        let Self { camera, info, exposure } = self;
        (exposure, QhyExposure { camera, info })
    }

    pub fn open(index: usize) -> CameraResult<Self> {
        let ids = catch_ffi_panic("QHY::scan_cameras", scan_cameras)?.unwrap_or_default();

        if index >= ids.len() {
            return Err(CameraError::InvalidCameraIndex {
                index,
                count: ids.len(),
            });
        }

        let id = &ids[index];
        let camera = sdk_call("QHY::open_camera", CameraError::OpenFailed, || QhyHandle::open(id))?;

        let info = build_camera_info(&camera, id, index as i32)?;

        let slf = Self {
            camera,
            info,
            exposure: ExposureLoop::new(),
        };

        // Initialize defaults
        let _ = slf.camera.set_stream_mode(0); // Single frame mode
        let _ = slf.camera.set_param(
            ControlId::TransferBit,
            if slf.info.bit_depth > 8 { 16.0 } else { 8.0 },
        );
        let _ = slf
            .camera
            .set_resolution(0, 0, slf.info.max_width, slf.info.max_height);

        Ok(slf)
    }
}

impl Camera for QhyCamera {
    fn info(&self) -> &CameraInfo {
        &self.info
    }

    fn gain_presets(&self) -> CameraResult<GainPresets> {
        // Note: These HCG/unity values are placeholder defaults.
        // QHY models vary widely in their actual thresholds and do not share a single scale.
        Ok(GainPresets {
            highest_dr: 0,
            hcg: 30,
            unity: 50,
            lowest_rn: self.info.max_gain,
            offset_highest_dr: 10,
            offset_hcg: 20,
            offset_unity: 30,
            offset_lowest_rn: 50,
        })
    }

    fn status(&self) -> CameraResult<CameraStatus> {
        let temp = sdk_reading("QHY::current_temp", 0.0, || self.camera.current_temperature())?;

        let pwm = sdk_reading("QHY::cooler_power", 0.0, || self.camera.cooler_power())?;

        let current_gain = sdk_reading("QHY::get_gain", 0.0, || self.camera.get_param(ControlId::Gain))? as i32;

        let current_offset = sdk_reading("QHY::get_offset", 0.0, || self.camera.get_param(ControlId::Offset))? as i32;

        let current_exposure_us = sdk_reading("QHY::get_exposure", 0.0, || {
            self.camera.get_param(ControlId::Exposure)
        })? as u64;

        let cooler_on = pwm > 0.0;

        Ok(CameraStatus {
            temperature_c: temp,
            cooler_power: Some(pwm),
            cooler_on,
            is_exposing: false,
            current_gain,
            current_offset,
            current_exposure_us,
            dew_heater_on: false,
        })
    }

    fn set_target_temperature(&mut self, temp_c: f64) -> CameraResult<()> {
        self.adapter().1.set_target_temperature(temp_c)
    }

    fn set_cooler(&mut self, enabled: bool) -> CameraResult<()> {
        self.adapter().1.set_cooler(enabled)
    }

    fn set_dew_heater(&mut self, _enabled: bool, _power: i32) -> CameraResult<()> {
        Err(CameraError::ParameterNotSupported("dew_heater".to_string()))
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
        let _ = catch_ffi_panic("QHY::close", || self.camera.close());
        Ok(())
    }

    fn provider_name(&self) -> &'static str {
        "QHY"
    }
}

/// `config`'s exposure, gain, offset, bin and bit depth, read out over `window`.
fn apply_capture_config(
    camera: &QhyHandle,
    config: &CaptureConfig,
    (x, y, w, h): (u32, u32, u32, u32),
) -> CameraResult<()> {
    let (exposure_us, gain, offset) = (config.exposure_us, config.gain, config.offset);
    let (bin, bits) = (config.bin as u32, bit_depth(config));
    sdk_setting("QHY::set_exposure", "exposure", || camera.set_param(ControlId::Exposure, exposure_us as f64))?;
    sdk_setting("QHY::set_gain", "gain", || camera.set_param(ControlId::Gain, gain as f64))?;
    sdk_setting("QHY::set_offset", "offset", || camera.set_param(ControlId::Offset, offset as f64))?;
    sdk_setting("QHY::set_resolution", "resolution", || camera.set_resolution(x, y, w, h))?;
    sdk_setting("QHY::set_bin", "bin mode", || camera.set_bin(bin))?;
    sdk_setting("QHY::set_bits", "bit mode", || camera.set_bits(bits))?;

    Ok(())
}

fn bit_depth(config: &CaptureConfig) -> u32 {
    match config.format {
        ImageFormat::Raw8 | ImageFormat::Rgb24 => 8,
        ImageFormat::Raw16 => 16,
    }
}

/// QHY's calls for the shared [`ExposureLoop`].
struct QhyExposure<'a> {
    camera: &'a QhyHandle,
    info: &'a CameraInfo,
}

impl SdkExposure for QhyExposure<'_> {
    fn info(&self) -> &CameraInfo {
        self.info
    }

    fn apply(&mut self, config: &CaptureConfig) -> CameraResult<()> {
        apply_capture_config(self.camera, config, config.frame_window(self.info))
    }

    fn set_target_temperature(&mut self, temp_c: f64) -> CameraResult<()> {
        self.info.require_cooler()?;
        sdk_call("QHY::set_temp", CameraError::CoolingFailed, || self.camera.set_target_temperature(temp_c))
    }

    fn set_cooler(&mut self, enabled: bool) -> CameraResult<()> {
        self.info.require_cooler()?;
        if !enabled {
            // Disable TEC by setting manual PWM to 0
            sdk_call("QHY::set_manual_pwm", CameraError::CoolingFailed, || {
                self.camera.set_param(ControlId::ManualPWM, 0.0)
            })?;
        }
        // When enabling, the actual target is set by set_target_temperature
        // which calls SetQHYCCDParam(Cooler, temp) and switches to auto mode.
        Ok(())
    }

    fn start(&mut self, acquisition: Acquisition) -> CameraResult<()> {
        match acquisition {
            Acquisition::Stream => {
                let _ = catch_ffi_panic("QHY::set_stream_mode", || self.camera.set_stream_mode(1));
                let _ = catch_ffi_panic("QHY::init", || self.camera.init());
                sdk_call("QHY::start_live", CameraError::ExposureFailed, || self.camera.start_live())
            }
            Acquisition::Single => {
                sdk_call("QHY::start_single", CameraError::ExposureFailed, || self.camera.start_single_frame())
            }
        }
    }

    /// Back to single-frame mode, which a cancel or a stall does not need: those only stop
    /// the stream, and the next start re-enters live mode anyway.
    fn end_stream(&mut self) {
        let _ = catch_ffi_panic("QHY::stop_live", || self.camera.stop_live());
        let _ = catch_ffi_panic("QHY::set_stream_mode", || self.camera.set_stream_mode(0));
        let _ = catch_ffi_panic("QHY::init", || self.camera.init());
    }

    fn abort(&mut self, acquisition: Acquisition) {
        let _ = match acquisition {
            Acquisition::Stream => catch_ffi_panic("QHY::stop_live", || self.camera.stop_live()),
            Acquisition::Single => catch_ffi_panic("QHY::cancel", || self.camera.cancel()),
        };
    }

    fn frame_len(&mut self, config: &CaptureConfig) -> CameraResult<usize> {
        Ok(config.frame_bytes(self.info))
    }

    fn poll(&mut self, progress: &Progress, buffer: &mut [u8]) -> Poll {
        let read = match progress.acquisition {
            Acquisition::Stream => {
                catch_ffi_panic("QHY::get_live", || self.camera.get_live_frame(buffer))
            }
            Acquisition::Single => {
                catch_ffi_panic("QHY::get_single", || self.camera.get_single_frame(buffer))
            }
        };
        let error = match read {
            Ok(Ok((width, height))) => return Poll::Ready { width, height },
            Ok(Err(WaitError::NotReady(_))) => {
                back_off(progress);
                return Poll::Pending;
            }
            Ok(Err(WaitError::Refused(e))) => CameraError::ExposureFailed(e),
            Err(e) => CameraError::ExposureFailed(e.to_string()),
        };
        let stream_ended = progress.acquisition == Acquisition::Stream;
        if stream_ended {
            let _ = catch_ffi_panic("QHY::stop_live", || self.camera.stop_live());
        }
        Poll::Failed {
            error,
            stream_ended,
        }
    }
}

/// Sleeps until 50 ms before the exposure ends, at most 100 ms at a time, then polls every
/// 5 ms.
fn back_off(progress: &Progress) {
    let exposure = Duration::from_micros(progress.config.exposure_us);
    let polling_from = exposure.saturating_sub(Duration::from_millis(50));
    if progress.waited < polling_from {
        std::thread::sleep((polling_from - progress.waited).min(Duration::from_millis(100)));
    } else {
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(test)]
mod tests;
