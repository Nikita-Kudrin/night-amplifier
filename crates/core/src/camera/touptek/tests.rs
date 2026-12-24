use super::sdk::{check_hresult, fake};
use super::*;
use crate::camera::call_log::take_calls;
use crate::CfaPattern;

#[test]
fn test_check_hresult_success() {
    assert!(check_hresult(0, "test").is_ok()); // S_OK
    assert!(check_hresult(1, "test").is_ok()); // S_FALSE (also success)
    assert!(check_hresult(42, "test").is_ok()); // any positive
}

#[test]
fn test_check_hresult_failure() {
    let result = check_hresult(-1, "MyFunc");
    assert!(result.is_err());
    let msg = result.unwrap_err();
    assert!(msg.contains("MyFunc"));
    assert!(msg.contains("HRESULT"));
}

#[test]
fn test_check_hresult_known_error_codes() {
    // E_FAIL = 0x80004005 as i32 is negative
    let e_fail: i32 = 0x80004005_u32 as i32;
    assert!(check_hresult(e_fail, "test").is_err());

    // E_INVALIDARG = 0x80070057 as i32 is negative
    let e_invalidarg: i32 = 0x80070057_u32 as i32;
    assert!(check_hresult(e_invalidarg, "test").is_err());
}

#[test]
fn test_parse_fourcc_rggb() {
    assert_eq!(parse_fourcc_bayer(FOURCC_RGGB), Some(CfaPattern::Rggb));
}

#[test]
fn test_parse_fourcc_bggr() {
    assert_eq!(parse_fourcc_bayer(FOURCC_BGGR), Some(CfaPattern::Bggr));
}

#[test]
fn test_parse_fourcc_grbg() {
    assert_eq!(parse_fourcc_bayer(FOURCC_GRBG), Some(CfaPattern::Grbg));
}

#[test]
fn test_parse_fourcc_gbrg() {
    assert_eq!(parse_fourcc_bayer(FOURCC_GBRG), Some(CfaPattern::Gbrg));
}

#[test]
fn test_parse_fourcc_mono() {
    assert_eq!(parse_fourcc_bayer(FOURCC_YYYY), None);
}

#[test]
fn test_parse_fourcc_unknown() {
    assert_eq!(parse_fourcc_bayer(0xDEADBEEF), None);
}

#[test]
fn test_make_fourcc_values() {
    // Verify our const fn produces the correct byte ordering
    assert_eq!(FOURCC_RGGB, u32::from_le_bytes(*b"RGGB"));
    assert_eq!(FOURCC_BGGR, u32::from_le_bytes(*b"BGGR"));
    assert_eq!(FOURCC_GRBG, u32::from_le_bytes(*b"GRBG"));
    assert_eq!(FOURCC_GBRG, u32::from_le_bytes(*b"GBRG"));
    assert_eq!(FOURCC_YYYY, u32::from_le_bytes(*b"YYYY"));
}

#[test]
fn test_flag_constants() {
    // Verify key flag values match the SDK header
    assert_eq!(TOUPCAM_FLAG_MONO, 0x10);
    assert_eq!(TOUPCAM_FLAG_TEC, 0x80);
    assert_eq!(TOUPCAM_FLAG_TEC_ONOFF, 0x20000);
    assert_eq!(TOUPCAM_FLAG_USB30, 0x40);
    assert_eq!(TOUPCAM_FLAG_RAW16, 0x8000);
    assert_eq!(TOUPCAM_FLAG_RAW8, 0x80000000);
}

#[test]
fn test_event_constants() {
    assert_eq!(TOUPCAM_EVENT_IMAGE, 0x0004);
    assert_eq!(TOUPCAM_EVENT_ERROR, 0x0080);
    assert_eq!(TOUPCAM_EVENT_DISCONNECTED, 0x0081);
}

#[test]
fn test_option_constants() {
    assert_eq!(TOUPCAM_OPTION_RAW, 0x04);
    assert_eq!(TOUPCAM_OPTION_BINNING, 0x17);
    assert_eq!(TOUPCAM_OPTION_BITDEPTH, 0x06);
    assert_eq!(TOUPCAM_OPTION_TEC, 0x08);
}

#[test]
fn test_toupcam_max() {
    assert_eq!(TOUPCAM_MAX, 128);
}

#[test]
fn test_provider_not_available_without_sdk() {
    let provider = TouptekProvider::new();
    // Without the ToupTek shared library installed, provider should not be available
    // but should not crash
    let _available = provider.is_available();
    assert_eq!(provider.name(), "ToupTek");
}

#[test]
fn an_sdk_string_ends_at_its_terminator() {
    let mut units = [0 as TChar; 16];
    for (slot, byte) in units.iter_mut().zip(b"GP-1200") {
        *slot = *byte as TChar;
    }
    assert_eq!(tchar_to_string(&units), "GP-1200");
}

/// A string that fills its array has no terminator; reading one with `CStr` ran past the end.
#[test]
fn an_unterminated_sdk_string_stops_at_the_array_end() {
    let units = [b'A' as TChar; 64];
    assert_eq!(tchar_to_string(&units), "A".repeat(64));
}

fn device(name: &str, model: *const ToupcamModelV2) -> ToupcamDeviceV2 {
    let mut displayname = [0 as TChar; 64];
    for (slot, byte) in displayname.iter_mut().zip(name.bytes()) {
        *slot = byte as TChar;
    }
    ToupcamDeviceV2 {
        displayname,
        id: [0; 64],
        model,
    }
}

/// `open(index)` indexes the raw enumeration and `identities` comes from the list, so a
/// device the list cannot describe must still hold its position.
#[test]
fn a_device_without_a_model_keeps_every_position() {
    // SAFETY: a plain C struct of numbers and pointers; all-zero is a valid empty model.
    let model: ToupcamModelV2 = unsafe { std::mem::zeroed() };
    let devices = [device("No Model", std::ptr::null()), device("GP-1200", &model)];
    let listed: Vec<_> = describe_devices(&devices)
        .into_iter()
        .map(|info| (info.id, info.name))
        .collect();
    assert_eq!(
        listed,
        [(0, "No Model".to_string()), (1, "GP-1200".to_string())]
    );
}

/// A cooled camera on the fake SDK, as `open` leaves it.
fn camera() -> TouptekCamera {
    let handle = TouptekHandle::open_with(&fake::API, &[0; 64]).unwrap();
    handle.set_bit_depth(true).unwrap();
    take_calls();
    let info = CameraInfo {
        name: "GP-1200".to_string(),
        max_width: fake::WIDTH as u32,
        max_height: fake::HEIGHT as u32,
        has_cooler: true,
        supported_bins: vec![1, 2],
        supported_formats: vec![ImageFormat::Raw16],
        min_gain: 100,
        max_gain: 1500,
        ..Default::default()
    };
    TouptekCamera { handle, info, cooler_on: false, exposure: ExposureLoop::new() }
}

fn single(bin: u8) -> CaptureConfig {
    CaptureConfig { exposure_us: 2_000_000, gain: 100, bin, ..Default::default() }
}

/// 1x1 is a value of the binning option like any other. Skipped, it left the camera binned
/// by the last capture's 2x2 until it was reconnected.
#[test]
fn going_back_to_no_binning_is_sent() {
    let mut camera = camera();
    camera.adapter().1.apply(&single(2)).unwrap();
    take_calls();

    camera.adapter().1.apply(&single(1)).unwrap();
    assert_eq!(
        take_calls(),
        ["put_ExpoTime(2000000)", "put_ExpoAGain(100)", "put_Option(0x17, 1)", "put_eSize(0)"]
    );
}

/// A model without the option at all still captures, unbinned.
#[test]
fn a_camera_without_binning_captures_at_one_by_one() {
    let mut camera = camera();
    fake::lacks_option(TOUPCAM_OPTION_BINNING);
    assert!(camera.adapter().1.apply(&single(1)).is_ok());
    assert!(camera.adapter().1.apply(&single(2)).is_err());
}

#[test]
fn the_cooler_switch_reaches_the_camera() {
    let mut camera = camera();
    camera.set_cooler(true).unwrap();
    camera.set_target_temperature(-10.0).unwrap();
    camera.set_cooler(false).unwrap();
    assert_eq!(take_calls(), ["put_Option(0x08, 1)", "put_Temperature(-100)", "put_Option(0x08, 0)"]);
    assert!(!camera.cooler_on);
}

/// The SDK's `get_Size`, which sizes the buffer, leaves binning out; the frame it writes does
/// not. Handed on with the buffer's length, every binned frame was refused downstream.
#[test]
fn a_binned_frame_holds_its_own_pixels_and_no_more() {
    let mut camera = camera();
    for (bin, width, height) in [(2u8, 320, 240), (1, 640, 480)] {
        let frame = camera.capture(&single(bin)).unwrap();
        assert_eq!((frame.width, frame.height), (width, height));
        assert_eq!(frame.data.len(), (width * height * 2) as usize, "at bin {bin}");
    }
}
