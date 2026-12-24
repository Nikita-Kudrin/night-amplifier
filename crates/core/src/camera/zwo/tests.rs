use super::sdk::fake;
use super::*;
use crate::camera::call_log::take_calls;

#[test]
fn test_provider_available() {
    let provider = ZwoProvider::new();
    assert!(provider.is_available());
    assert_eq!(provider.name(), "ZWO");
}

#[test]
fn test_num_cameras_returns_zero_without_sdk() {
    // Without the actual SDK .so loaded, num_cameras should return 0
    let count = shim::num_cameras();
    assert_eq!(count, 0);
}

#[test]
fn test_get_camera_ids_without_hardware() {
    // Without hardware, get_camera_ids returns either None (SDK not installed)
    // or Some(empty map) (SDK installed, no cameras connected)
    let ids = shim::get_camera_ids();
    match ids {
        None => {} // SDK not installed - expected in CI
        Some(map) => assert!(map.is_empty(), "Expected no cameras without hardware"),
    }
}

/// An ASI2600 on the fake SDK, as `open` leaves it.
fn camera() -> ZwoCamera {
    let (camera, properties) = ZwoShimCamera::open_with(&fake::API, fake::CAMERA_ID).unwrap();
    let info = camera_info_from_properties(&properties, fake::CAMERA_ID);
    take_calls();
    ZwoCamera { camera, info, exposure: ExposureLoop::new() }
}

/// Half of 6248 is 3124, which the SDK refuses: its widths go in 8s. No ASI2600 took a
/// binned frame.
#[test]
fn a_binned_frame_is_asked_for_in_the_steps_the_sdk_takes() {
    let mut camera = camera();
    for (bin, width, height) in [(2u8, 3120, 2088), (1, 6248, 4176)] {
        let config = CaptureConfig { exposure_us: 2_000_000, bin, ..Default::default() };
        let frame = camera.capture(&config).unwrap();
        assert_eq!((frame.width, frame.height), (width, height));
        assert_eq!(frame.data.len(), (width * height * 2) as usize);
    }
}

/// Left open, the device stayed taken by nobody until the process ended.
#[test]
fn a_camera_that_opens_but_does_not_come_up_is_closed_again() {
    let up = ["OpenCamera()", "InitCamera()", "CloseCamera()"];
    let unlisted = ZwoShimCamera::open_with(&fake::API, fake::CAMERA_ID + 1);
    assert!(unlisted.is_err());
    assert_eq!(take_calls(), up);

    fake::fail_init();
    assert!(ZwoShimCamera::open_with(&fake::API, fake::CAMERA_ID).is_err());
    assert_eq!(take_calls(), up);
}

/// The order the SDK is told things in: the format before the size it is set with, the
/// cooler after both, the stream last.
#[test]
fn a_config_reaches_the_sdk_in_order() {
    let mut camera = camera();
    let config = CaptureConfig { exposure_us: 500_000, gain: 120, bin: 2, ..Default::default() }.with_target_temp(-10.0);
    camera.capture(&config).unwrap();
    let raw16 = ffi_types::ASI_IMG_TYPE_ASI_IMG_RAW16;
    let set = |control: u32, value: i32| format!("SetControlValue({control}, {value}, 0)");
    assert_eq!(
        take_calls(),
        [
            set(ffi_types::ASI_CONTROL_TYPE_ASI_EXPOSURE, 500_000),
            set(ffi_types::ASI_CONTROL_TYPE_ASI_GAIN, 120),
            format!("SetROIFormat(6248, 4176, 1, {raw16})"),
            "SetStartPos(0, 0)".to_string(),
            format!("SetROIFormat(3120, 2088, 2, {raw16})"),
            set(ffi_types::ASI_CONTROL_TYPE_ASI_TARGET_TEMP, -10),
            set(ffi_types::ASI_CONTROL_TYPE_ASI_COOLER_ON, 1),
            "StartVideoCapture()".to_string(),
        ]
    );
}
