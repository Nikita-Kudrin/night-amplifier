//! `IndiCamera` against a fake INDI driver over a real socket: the client, the XML and
//! the FITS decoding all run for real, only the driver is scripted.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use super::IndiCamera;
use crate::camera::{AcquisitionMode, Camera, CameraError, CaptureConfig, ImageFormat, IndiEndpoint};
use crate::indi::testing::{FakeCcd, FAKE_CCD_HEIGHT as HEIGHT, FAKE_CCD_WIDTH as WIDTH};

/// The fake defines everything at once, so a short wait reads all of it.
fn endpoint(port: u16) -> IndiEndpoint {
    IndiEndpoint { definitions_wait: Duration::from_millis(100), ..IndiEndpoint::new("127.0.0.1", port) }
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
    assert_eq!(&frame.data[..4], &[0xE8, 0x03, 0xE9, 0x03], "1000, 1001 little-endian");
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
