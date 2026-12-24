use super::*;
use crate::camera::error::CameraError;
use crate::CfaPattern;
use std::time::Duration;

#[test]
fn test_capture_config_defaults() {
    let config = CaptureConfig::default();
    assert_eq!(config.exposure_us, 1_000_000);
    assert_eq!(config.gain, 0);
    assert_eq!(config.bin, 1);
    assert_eq!(config.format, ImageFormat::Raw16);
    assert!(config.roi.is_none());
}

/// `Auto` keeps the long-standing rule; the overrides exist for field experiments on a
/// USB 2 guide camera whose video stream latched (2026-09-14).
#[test]
fn acquisition_mode_decides_between_video_and_single_exposures() {
    let continuous = |exposure_us, acquisition| {
        CaptureConfig {
            exposure_us,
            acquisition,
            ..Default::default()
        }
        .is_continuous()
    };
    assert!(continuous(500_000, AcquisitionMode::Auto));
    assert!(continuous(1_000_000, AcquisitionMode::Auto));
    assert!(!continuous(1_000_001, AcquisitionMode::Auto));
    assert!(!continuous(500_000, AcquisitionMode::Snap));
    assert!(continuous(5_000_000, AcquisitionMode::Video));
    assert_eq!(CaptureConfig::default().acquisition, AcquisitionMode::Auto);
}

#[test]
fn field_switches_parse_what_an_observer_types() {
    assert_eq!(AcquisitionMode::parse(" Snap "), Some(AcquisitionMode::Snap));
    assert_eq!(AcquisitionMode::parse("video"), Some(AcquisitionMode::Video));
    assert_eq!(AcquisitionMode::parse("AUTO"), Some(AcquisitionMode::Auto));
    assert_eq!(AcquisitionMode::parse("single"), None);

    assert_eq!(parse_usb_bandwidth_percent("80"), Some(80));
    assert_eq!(parse_usb_bandwidth_percent(" 100 "), Some(100));
    assert_eq!(parse_usb_bandwidth_percent("0"), None);
    assert_eq!(parse_usb_bandwidth_percent("101"), None);
    assert_eq!(parse_usb_bandwidth_percent("fast"), None);
}

/// The camera's advertised range decides, not the parser's 1-100: a refused value used to
/// log only "not applied".
#[test]
fn a_bandwidth_request_is_checked_against_the_cameras_range() {
    assert_eq!(usb_bandwidth_within(80, Some((35, 100))), Ok(80));
    assert_eq!(usb_bandwidth_within(35, Some((35, 100))), Ok(35));
    assert_eq!(usb_bandwidth_within(100, Some((35, 100))), Ok(100));
    assert_eq!(usb_bandwidth_within(20, Some((35, 100))), Err((35, 100)));
    assert_eq!(usb_bandwidth_within(20, None), Ok(20), "no range reported: the SDK decides");
}

#[test]
fn test_capture_config_builder() {
    let config = CaptureConfig::new()
        .with_exposure_us(500_000)
        .with_gain(100)
        .with_offset(20)
        .with_bin(2)
        .with_format(ImageFormat::Raw8)
        .with_roi(100, 100, 800, 600)
        .with_target_temp(-10.0);

    assert_eq!(config.exposure_us, 500_000);
    assert_eq!(config.gain, 100);
    assert_eq!(config.offset, 20);
    assert_eq!(config.bin, 2);
    assert_eq!(config.format, ImageFormat::Raw8);
    assert_eq!(config.roi, Some((100, 100, 800, 600)));
    assert_eq!(config.target_temp_c, Some(-10.0));
    assert!(config.cooler_enabled);
}

#[test]
fn test_capture_config_from_duration() {
    let config = CaptureConfig::new().with_exposure(Duration::from_secs(5));
    assert_eq!(config.exposure_us, 5_000_000);
}

#[test]
fn test_image_format_bytes_per_pixel() {
    assert_eq!(ImageFormat::Raw8.bytes_per_pixel(), 1);
    assert_eq!(ImageFormat::Raw16.bytes_per_pixel(), 2);
    assert_eq!(ImageFormat::Rgb24.bytes_per_pixel(), 3);
}

#[test]
fn best_raw_format_prefers_raw16() {
    let supported = vec![ImageFormat::Raw8, ImageFormat::Raw16, ImageFormat::Rgb24];
    assert_eq!(
        ImageFormat::best_raw_format(&supported),
        Some(ImageFormat::Raw16)
    );
}

#[test]
fn best_raw_format_falls_back_to_raw8() {
    let supported = vec![ImageFormat::Raw8, ImageFormat::Rgb24];
    assert_eq!(
        ImageFormat::best_raw_format(&supported),
        Some(ImageFormat::Raw8)
    );
}

#[test]
fn best_raw_format_returns_none_when_no_raw_format() {
    let supported = vec![ImageFormat::Rgb24];
    assert_eq!(ImageFormat::best_raw_format(&supported), None);
}

#[test]
fn test_capture_config_validation() {
    let info = CameraInfo {
        name: "Test Camera".to_string(),
        id: 0,
        max_width: 1920,
        max_height: 1080,
        pixel_size_x_um: 2.9,
        pixel_size_y_um: 2.9,
        sensor_type: SensorType::Color,
        bayer_pattern: Some(CfaPattern::Rggb),
        has_cooler: false,
        has_dew_heater: false,
        min_temp_c: None,
        max_temp_c: None,
        has_shutter: false,
        is_usb3: true,
        bit_depth: 12,
        supported_bins: vec![1, 2, 4],
        frame_step: (1, 1),
        supported_formats: vec![ImageFormat::Raw8, ImageFormat::Raw16],
        min_exposure_us: 100,
        max_exposure_us: 3_600_000_000,
        min_gain: 0,
        max_gain: 500,
        unity_gain: 100,
        hcg_gain: 120,
        sensor_modes: Vec::new(),
        serial: None,
        link: crate::camera::CameraLink::Usb,
    };

    // Valid config
    let config = CaptureConfig::default();
    assert!(config.validate(&info).is_ok());

    // Invalid exposure (too low)
    let config = CaptureConfig::new().with_exposure_us(1);
    assert!(matches!(
        config.validate(&info),
        Err(CameraError::InvalidParameter { name, .. }) if name == "exposure_us"
    ));

    // Invalid gain
    let config = CaptureConfig::new().with_gain(1000);
    assert!(matches!(
        config.validate(&info),
        Err(CameraError::InvalidParameter { name, .. }) if name == "gain"
    ));

    // Invalid binning
    let config = CaptureConfig::new().with_bin(3);
    assert!(matches!(
        config.validate(&info),
        Err(CameraError::InvalidParameter { name, .. }) if name == "bin"
    ));

    // Invalid format
    let config = CaptureConfig::new().with_format(ImageFormat::Rgb24);
    assert!(matches!(
        config.validate(&info),
        Err(CameraError::InvalidParameter { name, .. }) if name == "format"
    ));

    // Invalid ROI (out of bounds)
    let config = CaptureConfig::new().with_roi(1800, 1000, 200, 200);
    assert!(matches!(
        config.validate(&info),
        Err(CameraError::InvalidParameter { name, .. }) if name == "roi"
    ));

    // Invalid ROI (odd dimensions)
    let config = CaptureConfig::new().with_roi(0, 0, 801, 600);
    assert!(matches!(
        config.validate(&info),
        Err(CameraError::InvalidParameter { name, .. }) if name == "roi"
    ));

    // Cooler on camera without cooler
    let config = CaptureConfig::new().with_cooler(true);
    assert!(matches!(
        config.validate(&info),
        Err(CameraError::ParameterNotSupported(_))
    ));

    // Sensor mode on camera without mode selection
    let config = CaptureConfig::new().with_sensor_mode(DualSamplingMode::LowReadoutNoise);
    assert!(matches!(
        config.validate(&info),
        Err(CameraError::ParameterNotSupported(ref name)) if name == "sensor_mode"
    ));

    // Sensor mode on camera that advertises it
    let mut info_with_modes = info.clone();
    info_with_modes.sensor_modes = vec![SensorMode {
        index: 0,
        name: "Normal".to_string(),
        description: String::new(),
    }];
    let config = CaptureConfig::new().with_sensor_mode(DualSamplingMode::Normal);
    assert!(config.validate(&info_with_modes).is_ok());
}

#[test]
fn test_sensor_type() {
    assert_ne!(SensorType::Mono, SensorType::Color);
}

#[test]
fn test_gain_presets_struct() {
    let presets = GainPresets {
        highest_dr: 0,
        hcg: 120,
        unity: 100,
        lowest_rn: 300,
        offset_highest_dr: 10,
        offset_hcg: 30,
        offset_unity: 20,
        offset_lowest_rn: 50,
    };

    assert_eq!(presets.unity, 100);
    assert_eq!(presets.hcg, 120);
}

#[test]
fn should_reapply_true_when_no_cache() {
    assert!(CaptureConfig::default().should_reapply(None));
}

#[test]
fn should_reapply_false_when_identical() {
    let config = CaptureConfig::default()
        .with_exposure_us(2_000_000)
        .with_gain(50);
    let cached = config.clone();
    assert!(!config.should_reapply(Some(&cached)));
}

#[test]
fn should_reapply_true_on_any_change_but_the_cooler() {
    let cached = CaptureConfig::default();
    assert!(cached
        .clone()
        .with_gain(cached.gain + 1)
        .should_reapply(Some(&cached)));
    assert!(!cached
        .clone()
        .with_target_temp(-10.0)
        .should_reapply(Some(&cached)));
    assert!(cached
        .clone()
        .with_sensor_mode(DualSamplingMode::LowReadoutNoise)
        .should_reapply(Some(&cached)));
}

#[test]
fn test_buffer_pool_recycling() {
    let pool = BufferPool::new();
    
    // Get a buffer, capacity should be at least 100
    let buf1 = pool.get(100);
    assert_eq!(buf1.len(), 100);
    
    // Drop it to return it to the pool
    drop(buf1);
    
    // Get another buffer, should reuse the pooled one and resize to 200
    let buf2 = pool.get(200);
    assert_eq!(buf2.len(), 200);
    
    // Clone it - should create a new buffer but also be pooled when both are dropped
    let buf3 = buf2.clone();
    assert_eq!(buf3.len(), 200);
    
    drop(buf2);
    drop(buf3);
}

#[test]
fn test_pooled_buffer_deref() {
    let pool = BufferPool::new();
    let mut buf = pool.get(5);
    
    buf[0] = 42;
    buf[4] = 99;
    
    assert_eq!(buf[0], 42);
    assert_eq!(buf[4], 99);
    assert_eq!(buf.len(), 5);
}

fn test_camera_info(sensor_type: SensorType, bayer_pattern: Option<CfaPattern>) -> CameraInfo {
    CameraInfo {
        name: "Test Camera".to_string(),
        id: 0,
        max_width: 64,
        max_height: 48,
        pixel_size_x_um: 2.9,
        pixel_size_y_um: 2.9,
        sensor_type,
        bayer_pattern,
        has_cooler: false,
        has_dew_heater: false,
        min_temp_c: None,
        max_temp_c: None,
        has_shutter: false,
        is_usb3: true,
        bit_depth: 16,
        supported_bins: vec![1],
        frame_step: (1, 1),
        supported_formats: vec![ImageFormat::Raw16],
        min_exposure_us: 100,
        max_exposure_us: 3_600_000_000,
        min_gain: 0,
        max_gain: 500,
        unity_gain: 100,
        hcg_gain: 120,
        sensor_modes: Vec::new(),
        serial: None,
        link: crate::camera::CameraLink::Usb,
    }
}

/// A deterministic 16-bit mosaic with structure in both axes, so a routing
/// mistake in the new seam shows up rather than averaging out.
fn raw16_frame(width: u32, height: u32) -> RawFrame {
    let pool = BufferPool::new();
    let mut data = pool.get((width * height * 2) as usize);
    for y in 0..height {
        for x in 0..width {
            let value = (x * 977 + y * 613 + (x & 1) * 9_000 + (y & 1) * 4_000) as u16;
            let i = ((y * width + x) * 2) as usize;
            data[i..i + 2].copy_from_slice(&value.to_le_bytes());
        }
    }
    RawFrame {
        data,
        width,
        height,
        format: ImageFormat::Raw16,
    }
}

/// The T1.1 seam guarantee: opening a raw-CFA stage must not change a single
/// sample while no stage is registered. `to_frame` is the pre-seam behaviour,
/// kept as one call so this comparison is possible at all.
#[test]
fn the_raw_stage_with_no_registered_corrections_is_bit_identical() {
    use crate::cfa::CfaPipeline;
    use crate::debayer::DebayerAlgorithm;

    for (sensor_type, pattern) in [
        (SensorType::Color, Some(CfaPattern::Rggb)),
        (SensorType::Color, Some(CfaPattern::Gbrg)),
        // A colour sensor that reports no pattern: this path has always
        // assumed RGGB, and the seam must not quietly change that.
        (SensorType::Color, None),
        (SensorType::Mono, None),
    ] {
        let info = test_camera_info(sensor_type, pattern);
        let raw = raw16_frame(64, 48);

        let direct = raw.to_frame(&info).unwrap();

        let mut cfa = raw.to_cfa_frame(&info).unwrap();
        CfaPipeline::new().apply(&mut cfa);
        let staged = cfa.debayer(DebayerAlgorithm::Bilinear).unwrap();

        assert_eq!(direct.channels(), staged.channels(), "{sensor_type:?}");
        assert_eq!(
            direct.data(),
            staged.data(),
            "{sensor_type:?} / {pattern:?} diverged across the raw stage"
        );
    }
}

#[test]
fn a_colour_sensor_reaches_the_raw_stage_still_mosaiced() {
    let info = test_camera_info(SensorType::Color, Some(CfaPattern::Bggr));
    let cfa = raw16_frame(64, 48).to_cfa_frame(&info).unwrap();

    assert!(cfa.is_mosaic());
    assert_eq!(cfa.pattern(), Some(CfaPattern::Bggr));
    assert_eq!(cfa.frame().channels(), 1);
    assert_eq!(cfa.step(), 2);
}

#[test]
fn a_mono_sensor_reaches_the_raw_stage_with_no_pattern() {
    let info = test_camera_info(SensorType::Mono, None);
    let cfa = raw16_frame(64, 48).to_cfa_frame(&info).unwrap();

    assert!(!cfa.is_mosaic());
    assert_eq!(cfa.pattern(), None);
    assert_eq!(cfa.frame().channels(), 1);
    assert_eq!(cfa.step(), 1);
}

/// What each SDK's header takes, for sensors that do not divide evenly by their bin.
#[test]
fn a_frame_is_cut_to_the_steps_its_sdk_takes() {
    let frame = |sensor: (u32, u32), frame_step, config: CaptureConfig| {
        let info = CameraInfo { max_width: sensor.0, max_height: sensor.1, frame_step, ..Default::default() };
        let (width, height) = config.frame_dimensions(&info);
        assert_eq!(config.frame_bytes(&info), (width * height * 2) as usize);
        (width, height)
    };
    let bin = |bin| CaptureConfig::default().with_bin(bin);
    assert_eq!(frame((6248, 4176), (8, 2), bin(2)), (3120, 2088), "IMX571, ZWO");
    assert_eq!(frame((2712, 1538), (4, 2), bin(2)), (1356, 768), "IMX464, Player One");
    assert_eq!(frame((3008, 3008), (8, 2), bin(3)), (1000, 1002), "IMX533 at bin 3");
    assert_eq!(frame((6248, 4176), (8, 2), bin(1)), (6248, 4176), "unbinned");
    assert_eq!(frame((6248, 4176), (1, 1), bin(2)), (3124, 2088), "no steps to keep");
    assert_eq!(frame((6248, 4176), (8, 2), bin(1).with_roi(10, 20, 644, 480)), (640, 480));
}
