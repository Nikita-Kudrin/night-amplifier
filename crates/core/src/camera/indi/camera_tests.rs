//! `IndiCamera` against a fake INDI driver over a real socket: the client, the XML and
//! the FITS decoding all run for real, only the driver is scripted.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use super::IndiCamera;
use crate::camera::{AcquisitionMode, Camera, CameraError, CaptureConfig, ImageFormat, IndiEndpoint, SensorType};
use crate::debayer::CfaPattern;
use crate::indi::testing::{fake_ccd_pixels, FakeCcd, FAKE_CCD, FAKE_CCD_HEIGHT as HEIGHT, FAKE_CCD_WIDTH as WIDTH};

/// The fake defines everything at once, so a short wait reads all of it.
fn endpoint(port: u16) -> IndiEndpoint {
    IndiEndpoint {
        definitions_wait: Duration::from_millis(100),
        named_device_wait: Duration::from_millis(500),
        ..IndiEndpoint::new("127.0.0.1", port)
    }
}

pub(in crate::camera::indi) async fn camera_on(driver: &Arc<FakeCcd>) -> IndiCamera {
    let port = driver.serve().await;
    let camera = IndiCamera::connect(&endpoint(port), 0).await.unwrap();
    assert_eq!(driver.settled().await.last().map(String::as_str), Some("enableBLOB CCD1"));
    driver.clear();
    camera
}

pub(in crate::camera::indi) fn config(acquisition: AcquisitionMode, exposure_us: u64) -> CaptureConfig {
    CaptureConfig {
        exposure_us,
        acquisition,
        format: ImageFormat::Raw16,
        ..Default::default()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_single_exposure_is_configured_once_and_returns_the_frame_it_triggered() {
    let driver = Arc::new(FakeCcd::default());
    let mut camera = camera_on(&driver).await;
    let snap = config(AcquisitionMode::Snap, 1_000);

    let frame = camera.capture(&snap).unwrap();
    assert_eq!((frame.width, frame.height), (WIDTH as u32, HEIGHT as u32));
    assert_eq!(frame.format, ImageFormat::Raw16);
    let pixels: Vec<u16> = frame.data.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    assert_eq!(pixels, fake_ccd_pixels(), "the driver's values, the one past half scale too");
    assert_eq!(
        driver.settled().await,
        [
            "newSwitchVector CCD_TRANSFER_FORMAT FORMAT_FITS",
            "newSwitchVector CCD_COMPRESSION INDI_DISABLED",
            "newSwitchVector CCD_FRAME_TYPE FRAME_LIGHT",
            "newNumberVector CCD_BINNING",
            "newNumberVector CCD_FRAME",
            "newNumberVector CCD_GAIN",
            "newNumberVector CCD_OFFSET",
            "newNumberVector CCD_EXPOSURE",
        ]
    );

    driver.clear();
    camera.capture(&snap).unwrap();
    assert_eq!(
        driver.settled().await,
        ["newNumberVector CCD_EXPOSURE"],
        "same config, not re-applied"
    );
}

/// A driver's video stream sends 8-bit `.stream` frames, not FITS: a continuous capture
/// takes exposures instead, and passes over another client's stream frames.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_video_stream_is_never_started_and_its_frames_are_passed_over() {
    let driver = Arc::new(FakeCcd::default().video());
    let mut camera = camera_on(&driver).await;

    for _ in 0..3 {
        let frame = camera.capture(&config(AcquisitionMode::Video, 1_000)).unwrap();
        assert_eq!((frame.width, frame.height), (WIDTH as u32, HEIGHT as u32));
        assert_eq!(&frame.data[..2], &[0xE8, 0x03], "the FITS frame, not the stream's");
    }
    let sent = driver.settled().await;
    assert_eq!(driver.count("newNumberVector CCD_EXPOSURE"), 3);
    assert!(!sent.iter().any(|sent| sent.contains("CCD_VIDEO_STREAM")), "{sent:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_frame_that_is_not_fits_is_an_error_that_names_its_format() {
    let driver = Arc::new(FakeCcd::default().compressed());
    let mut camera = camera_on(&driver).await;

    let error = camera.capture(&config(AcquisitionMode::Snap, 1_000)).unwrap_err();
    assert!(error.to_string().contains(".fits.fz"), "{error}");
}

/// A driver without a video stream takes the stream's frames one exposure at a time,
/// as it always did.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_a_video_stream_every_frame_is_its_own_exposure() {
    let driver = Arc::new(FakeCcd::default());
    let mut camera = camera_on(&driver).await;

    for _ in 0..3 {
        camera.capture(&config(AcquisitionMode::Video, 1_000)).unwrap();
    }
    let sent = driver.settled().await;
    assert_eq!(driver.count("newNumberVector CCD_EXPOSURE"), 3);
    assert!(!sent.iter().any(|sent| sent.contains("CCD_VIDEO_STREAM")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cancel_aborts_the_exposure_in_flight() {
    let driver = Arc::new(FakeCcd::default().silent());
    let mut camera = camera_on(&driver).await;
    let cancel = camera.cancel_token();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        cancel.store(true, Ordering::SeqCst);
    });

    let result = camera.capture(&config(AcquisitionMode::Snap, 30_000_000));
    assert!(matches!(result, Err(CameraError::Cancelled)), "{result:?}");
    assert_eq!(
        driver.settled().await.last().map(String::as_str),
        Some("newSwitchVector CCD_ABORT_EXPOSURE ABORT")
    );
}


/// No Ekos session connected the device first: the camera switches it on itself and
/// reads the sensor the driver defines only then.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_device_nothing_connected_yet_is_connected_before_it_is_read() {
    let driver = Arc::new(FakeCcd::default().unconnected());
    let port = driver.serve().await;
    let camera = IndiCamera::connect(&endpoint(port), 0).await.unwrap();
    assert_eq!(
        driver.settled().await,
        ["getProperties", "newSwitchVector CONNECTION CONNECT", "enableBLOB CCD1"]
    );
    assert_eq!((camera.info().max_width, camera.info().max_height), (WIDTH as u32, HEIGHT as u32));
}

/// The capture pipeline and the monitor call the camera from plain threads, which have no
/// runtime of their own: the camera blocks on the one it was opened on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_camera_opened_on_the_runtime_works_from_a_plain_thread() {
    let driver = Arc::new(FakeCcd::default());
    let mut camera = camera_on(&driver).await;
    let frame = std::thread::spawn(move || {
        camera.status().unwrap();
        let frame = camera.capture(&config(AcquisitionMode::Snap, 1_000));
        camera.close().unwrap();
        drop(camera);
        frame
    })
    .join()
    .expect("no panic off the runtime")
    .unwrap();
    assert_eq!((frame.width, frame.height), (WIDTH as u32, HEIGHT as u32));
}

/// A colour sensor is read as one: its driver names the pattern in `CCD_CFA`. Every INDI
/// camera used to be mono, so an OSC camera's frames were never debayered.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_colour_sensor_reads_as_colour_with_the_driver_s_pattern() {
    let driver = Arc::new(FakeCcd::default().unconnected().colour("GRBG"));
    let port = driver.serve().await;
    let camera = IndiCamera::connect(&endpoint(port), 0).await.unwrap();
    assert_eq!(camera.info().sensor_type, SensorType::Color);
    assert_eq!(camera.info().bayer_pattern, Some(CfaPattern::Grbg));

    let mono = Arc::new(FakeCcd::default());
    let camera = IndiCamera::connect(&endpoint(mono.serve().await), 0).await.unwrap();
    assert_eq!((camera.info().sensor_type, camera.info().bayer_pattern), (SensorType::Mono, None));
}

/// Opened by the name it was listed under, wherever the server's list has it now: by
/// index, a driver answering late or restarting between listing and opening moved it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_camera_opens_by_its_listed_name_whatever_its_index_now() {
    let driver = Arc::new(FakeCcd::default().unconnected());
    let port = driver.serve().await;

    let moved = IndiCamera::connect(&endpoint(port), 1).await;
    assert!(matches!(moved, Err(CameraError::InvalidCameraIndex { index: 1, count: 1 })), "by index: {:?}", moved.err());
    let camera = IndiCamera::connect_named(&endpoint(port), FAKE_CCD, 1).await.unwrap();
    assert_eq!((camera.info().name.as_str(), camera.info().id), (FAKE_CCD, 1));
    assert_eq!(camera.info().max_width, WIDTH as u32);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_name_the_server_does_not_have_fails_once_the_wait_is_over() {
    let driver = Arc::new(FakeCcd::default());
    let port = driver.serve().await;
    let started = std::time::Instant::now();

    let missing = IndiCamera::connect_named(&endpoint(port), "Guide CCD", 0).await;
    assert!(matches!(&missing, Err(CameraError::OpenFailed(m)) if m.contains("Guide CCD")), "{:?}", missing.err());
    assert!(started.elapsed() < Duration::from_secs(2), "waited {:?}", started.elapsed());
}

/// A driver that cannot open its camera says so at once (`CONNECTION` in Alert); the
/// open used to wait out all 15 s regardless.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_driver_that_refuses_to_connect_fails_the_open_at_once_with_its_reason() {
    let driver = Arc::new(FakeCcd::default().unconnected().refuses("No camera found"));
    let port = driver.serve().await;
    let started = std::time::Instant::now();

    let refused = IndiCamera::connect(&endpoint(port), 0).await;
    let Err(CameraError::OpenFailed(message)) = refused else { panic!("{:?}", refused.err()) };
    assert!(message.contains("refused to connect: No camera found"), "{message}");
    assert!(started.elapsed() < Duration::from_secs(2), "waited {:?}", started.elapsed());
}

/// Connected by another client a moment ago, its sensor not yet defined: the open waits
/// for it rather than reading a 0x0 camera.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_device_still_connecting_is_waited_for_before_it_is_read() {
    let driver = Arc::new(FakeCcd::default().connecting());
    let port = driver.serve().await;
    let camera = IndiCamera::connect(&endpoint(port), 0).await.unwrap();
    assert_eq!((camera.info().max_width, camera.info().max_height), (WIDTH as u32, HEIGHT as u32));
    assert_eq!(driver.count("newSwitchVector CONNECTION CONNECT"), 0, "already on");
}

/// A busy server keeps sending updates; only the device's own definitions hold the open
/// back, so it does not wait out its whole 15 s deadline.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_busy_server_does_not_hold_the_open_back() {
    let driver = Arc::new(FakeCcd::default().unconnected().chatty().colour("RGGB"));
    let port = driver.serve().await;

    let started = std::time::Instant::now();
    let camera = IndiCamera::connect(&endpoint(port), 0).await.unwrap();
    assert!(started.elapsed() < Duration::from_secs(2), "waited {:?}", started.elapsed());
    assert_eq!(camera.info().bayer_pattern, Some(CfaPattern::Rggb));
}

/// The fake, like the CCD simulator, defines no `CCD_COOLER`: switching the cooler sends
/// nothing, and the target temperature still goes out.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cooler_switch_the_driver_lacks_is_not_sent() {
    let driver = Arc::new(FakeCcd::default());
    let mut camera = camera_on(&driver).await;

    camera.set_cooler(true).unwrap();
    camera.set_target_temperature(-10.0).unwrap();
    assert_eq!(driver.settled().await, ["newNumberVector CCD_TEMPERATURE"]);
}

/// A capture owns the handle, so its config is the only way a cooler change reaches the
/// camera: the guide loop's ramp steps went nowhere, and the camera never cooled.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_ramp_step_during_a_capture_reaches_the_driver_and_nothing_else_does() {
    let driver = Arc::new(FakeCcd::default().cooled());
    let mut camera = camera_on(&driver).await;
    let at = |target_c: f64| config(AcquisitionMode::Snap, 1_000).with_target_temp(target_c);
    camera.capture(&at(5.0)).unwrap();
    driver.settled().await;
    assert_eq!(driver.last_numbers("CCD_TEMPERATURE"), [("CCD_TEMPERATURE_VALUE".to_string(), 5.0)]);

    driver.clear();
    camera.capture(&at(4.0)).unwrap();
    camera.capture(&at(4.0)).unwrap();
    let exposure = "newNumberVector CCD_EXPOSURE";
    assert_eq!(
        driver.settled().await,
        ["newNumberVector CCD_TEMPERATURE", "newSwitchVector CCD_COOLER COOLER_ON", exposure, exposure]
    );

    driver.clear();
    camera.capture(&at(4.0).with_cooler(false)).unwrap();
    assert_eq!(driver.settled().await, ["newSwitchVector CCD_COOLER COOLER_OFF", exposure]);
}

/// A config's ROI is in binned pixels, `CCD_FRAME` in unbinned ones.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_binned_roi_is_sent_in_unbinned_pixels() {
    let driver = Arc::new(FakeCcd::default());
    let mut camera = camera_on(&driver).await;
    let binned = CaptureConfig { bin: 2, roi: Some((2, 0, 2, 2)), ..config(AcquisitionMode::Snap, 1_000) };

    camera.capture(&binned).unwrap();
    driver.settled().await;
    let frame: Vec<_> = driver.last_numbers("CCD_FRAME").into_iter().map(|(name, value)| (name, value as u32)).collect();
    let expected = [("X", 4), ("Y", 0), ("WIDTH", 4), ("HEIGHT", 4)].map(|(name, value)| (name.to_string(), value));
    assert_eq!(frame, expected);
}

/// A value the driver refuses (Alert, its reason in the message) fails the capture before
/// any exposure: an offset out of range used to capture on at the old offset.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_setting_the_driver_refuses_fails_the_capture_at_once_with_its_reason() {
    let driver = Arc::new(FakeCcd::default().refusing("CCD_OFFSET", "Offset out of range"));
    let mut camera = camera_on(&driver).await;
    let started = std::time::Instant::now();

    let refused = camera.capture(&config(AcquisitionMode::Snap, 30_000_000));
    let Err(CameraError::InvalidParameter { name, message }) = refused else { panic!("{refused:?}") };
    assert_eq!((name.as_str(), message.as_str()), ("CCD_OFFSET", "Offset out of range"));
    assert!(started.elapsed() < Duration::from_secs(1), "waited {:?}", started.elapsed());
    assert_eq!(driver.count("newNumberVector CCD_EXPOSURE"), 0);
}

/// The simulator echoes an out-of-range `CCD_FRAME` Ok, then puts it in Alert: the echo is
/// no verdict, and a capture refused after it applies its config again next time.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refusal_after_an_echo_fails_the_capture_and_is_tried_again_next_time() {
    let reason = "Error: Invalid range for Offset. Valid range is from 0 to 6000. Requested value is 9000";
    let driver = Arc::new(FakeCcd::default().refusing_after_an_echo("CCD_OFFSET", reason));
    let mut camera = camera_on(&driver).await;

    for attempt in 1..=2 {
        let refused = camera.capture(&config(AcquisitionMode::Snap, 30_000_000));
        let Err(CameraError::InvalidParameter { name, message }) = refused else { panic!("{refused:?}") };
        assert_eq!((name.as_str(), message.as_str()), ("CCD_OFFSET", reason));
        assert_eq!(driver.count("newNumberVector CCD_OFFSET"), attempt);
    }
}

/// libindi says why it refused an exposure in a `<message>` before the Alert, which itself
/// carries none; the capture used to wait out its whole stall budget.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_exposure_fails_at_once_with_the_driver_s_message() {
    let driver = Arc::new(FakeCcd::default().refusing("CCD_EXPOSURE", "Requested exposure value (30) seconds out of bounds"));
    let mut camera = camera_on(&driver).await;
    let started = std::time::Instant::now();

    let refused = camera.capture(&config(AcquisitionMode::Snap, 30_000_000));
    let Err(CameraError::ExposureFailed(message)) = refused else { panic!("{refused:?}") };
    assert!(message.contains("out of bounds"), "{message}");
    assert!(started.elapsed() < Duration::from_secs(1), "waited {:?}", started.elapsed());
}

/// Not every driver answers each setting: the capture waits a bounded time, then exposes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_driver_that_never_answers_its_settings_still_captures() {
    let driver = Arc::new(FakeCcd::default().unanswering());
    let mut camera = camera_on(&driver).await;
    let started = std::time::Instant::now();

    let frame = camera.capture(&config(AcquisitionMode::Snap, 1_000)).unwrap();
    assert_eq!((frame.width, frame.height), (WIDTH as u32, HEIGHT as u32));
    assert!(started.elapsed() < crate::camera::indi::exposure::ANSWER_WAIT + Duration::from_secs(1), "waited {:?}", started.elapsed());
}

/// Another client's frame, or one of an exposure aborted before this one, shares the BLOB;
/// its `EXPTIME` gives it away, and the capture waits for its own.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_frame_of_another_exposure_is_passed_over() {
    let driver = Arc::new(FakeCcd::default().foreign_frame_first());
    let mut camera = camera_on(&driver).await;

    let frame = camera.capture(&config(AcquisitionMode::Snap, 1_000)).unwrap();
    assert_eq!((frame.width, frame.height), (WIDTH as u32, HEIGHT as u32));
    assert_eq!(driver.count("newNumberVector CCD_EXPOSURE"), 1);
}

/// A driver that read the whole sensor for a crop fails the capture rather than hand the
/// stack a frame of another size.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_frame_of_another_size_fails_the_capture() {
    let driver = Arc::new(FakeCcd::default().ignoring_the_crop());
    let mut camera = camera_on(&driver).await;
    let cropped = CaptureConfig { roi: Some((0, 0, 4, 2)), ..config(AcquisitionMode::Snap, 1_000) };

    let failed = camera.capture(&cropped);
    let Err(CameraError::ExposureFailed(message)) = failed else { panic!("{failed:?}") };
    assert!(message.contains("8x4 frame for a 4x2 one"), "{message}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_frame_shorter_than_its_blob_says_fails_the_capture() {
    let driver = Arc::new(FakeCcd::default().truncating());
    let mut camera = camera_on(&driver).await;

    let failed = camera.capture(&config(AcquisitionMode::Snap, 1_000));
    let Err(CameraError::ExposureFailed(message)) = failed else { panic!("{failed:?}") };
    assert!(message.contains("bytes arrived as"), "{message}");
}

/// The server going away mid-exposure is a lost camera at once, not a 30 s stall.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_server_that_hangs_up_mid_exposure_is_a_disconnect_at_once() {
    let driver = Arc::new(FakeCcd::default().hanging_up_on_exposure());
    let mut camera = camera_on(&driver).await;
    let started = std::time::Instant::now();

    let lost = camera.capture(&config(AcquisitionMode::Snap, 30_000_000));
    assert!(matches!(lost, Err(CameraError::Disconnected)), "{lost:?}");
    assert!(started.elapsed() < Duration::from_secs(2), "waited {:?}", started.elapsed());
    let again = camera.capture(&config(AcquisitionMode::Snap, 1_000));
    assert!(matches!(again, Err(CameraError::Disconnected)), "{again:?}");
}

/// An offset is held to the range the driver reports: libindi refuses one past it whole.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_offset_past_the_driver_s_range_is_sent_at_its_limit() {
    let driver = Arc::new(FakeCcd::default());
    let mut camera = camera_on(&driver).await;

    camera.capture(&CaptureConfig { offset: 9_000, ..config(AcquisitionMode::Snap, 1_000) }).unwrap();
    assert_eq!(driver.last_numbers("CCD_OFFSET"), [("OFFSET".to_string(), 6000.0)]);
}

/// ZWO's and Player One's drivers keep gain and offset in `CCD_CONTROLS`: the camera reads
/// its gain range there and sets both there, clamped like any other.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn gain_and_offset_kept_in_ccd_controls_are_read_and_set_there() {
    let driver = Arc::new(FakeCcd::default().controls());
    let mut camera = camera_on(&driver).await;
    assert_eq!(camera.info().max_gain, 570);

    camera.capture(&CaptureConfig { gain: 400, offset: 200, ..config(AcquisitionMode::Snap, 1_000) }).unwrap();
    driver.settled().await;
    let sent = [("Gain".to_string(), 400.0), ("Offset".to_string(), 80.0)];
    assert_eq!(driver.all_numbers("CCD_CONTROLS"), sent);
    assert_eq!(driver.count("newNumberVector CCD_GAIN") + driver.count("newNumberVector CCD_OFFSET"), 0);
    let status = camera.status().unwrap();
    assert_eq!((status.current_gain, status.current_offset), (400, 80));
}

/// Disconnect switches the cooler off and closes at once (`disconnect_without_warmup`): the
/// close aborted the writer first, and 49 in 50 such commands never left.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_last_command_before_a_close_reaches_the_driver() {
    for round in 0..20 {
        let driver = Arc::new(FakeCcd::default());
        let mut camera = camera_on(&driver).await;
        std::thread::spawn(move || {
            camera.set_target_temperature(20.0).unwrap();
            camera.close().unwrap();
        })
        .join()
        .expect("no panic");
        assert_eq!(driver.settled().await, ["newNumberVector CCD_TEMPERATURE"], "round {round}");
    }
}
