//! The three shapes a vendor SDK call takes here. Each stops a panic at the boundary
//! (`catch_ffi_panic`), names the call in what it logs, and types the SDK's own refusal.

use super::device_lost::tolerate_unsupported;
use super::error::{CameraError, CameraResult};
use super::types::CameraInfo;
use crate::ffi_safety::catch_ffi_panic;

/// One call, its refusal wrapped by `refused`.
pub(super) fn sdk_call<T>(
    context: &str,
    refused: impl FnOnce(String) -> CameraError,
    call: impl FnOnce() -> Result<T, String>,
) -> CameraResult<T> {
    catch_ffi_panic(context, call)?.map_err(refused)
}

/// A setting a capture cannot do without.
pub(super) fn sdk_setting(
    context: &str,
    setting: &str,
    call: impl FnOnce() -> Result<(), String>,
) -> CameraResult<()> {
    let refused = |e| CameraError::SdkError { code: -1, message: format!("Failed to set {setting}: {e}") };
    sdk_call(context, refused, call)
}

/// One field of a status read: `fallback` where this model does not report it, an error when
/// the device is gone (`device_lost::tolerate_unsupported`).
pub(super) fn sdk_reading<T>(
    context: &str,
    fallback: T,
    call: impl FnOnce() -> Result<T, String>,
) -> CameraResult<T> {
    tolerate_unsupported(catch_ffi_panic(context, call)?, fallback)
}

impl CameraInfo {
    pub(super) fn require_cooler(&self) -> CameraResult<()> {
        if self.has_cooler { Ok(()) } else { Err(CameraError::ParameterNotSupported("cooler".to_string())) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::mark_device_lost;

    #[test]
    fn a_panic_at_the_boundary_is_an_error_of_every_shape() {
        let named = |outcome: CameraResult<()>| match outcome {
            Err(CameraError::FfiBoundaryError(message)) => message.contains("Vendor::call"),
            _ => false,
        };
        assert!(named(sdk_call("Vendor::call", CameraError::ExposureFailed, || panic!("boom"))));
        assert!(named(sdk_setting("Vendor::call", "gain", || panic!("boom"))));
        assert!(named(sdk_reading("Vendor::call", (), || panic!("boom"))));
    }

    #[test]
    fn a_refused_setting_names_itself_and_keeps_a_lost_device_told() {
        let refused = sdk_setting("Vendor::set_gain", "gain", || Err("too high (7)".to_string())).unwrap_err();
        assert_eq!(refused.to_string(), "SDK error: Failed to set gain: too high (7) (code: -1)");
        assert!(!refused.is_sdk_disconnected());
        let lost = sdk_setting("Vendor::set_gain", "gain", || Err(mark_device_lost("removed (5)")));
        assert!(lost.unwrap_err().is_sdk_disconnected());
    }

    #[test]
    fn a_reading_falls_back_only_while_the_device_is_there() {
        assert_eq!(sdk_reading("Vendor::offset", 7, || Err("not supported".to_string())), Ok(7));
        assert!(sdk_reading("Vendor::offset", 7, || Err(mark_device_lost("removed"))).is_err());
    }
}
