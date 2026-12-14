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

async fn camera_on(driver: &Arc<FakeCcd>) -> IndiCamera {
    let port = driver.serve().await;
    let camera = IndiCamera::connect(&endpoint(port), 0).await.unwrap();
    assert_eq!(driver.settled().await.last().map(String::as_str), Some("enableBLOB CCD1"));
    driver.clear();
    camera
}

fn config(acquisition: AcquisitionMode, exposure_us: u64) -> CaptureConfig {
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
