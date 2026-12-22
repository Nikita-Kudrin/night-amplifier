//! What a capture makes of a driver that trims, cannot crop, does not know its sensor yet, or
//! loses the exposure to a crash or another program.

use std::sync::Arc;
use std::time::{Duration, Instant};

use super::super::camera::tests::{camera_on, config};
use super::{is_trimmed, ANSWER_WAIT};
use crate::camera::{AcquisitionMode, Camera, CameraError, CaptureConfig};
use crate::indi::testing::{FakeCcd, FAKE_CCD_HEIGHT as HEIGHT, FAKE_CCD_WIDTH as WIDTH};

fn snap(exposure_us: u64) -> CaptureConfig {
    config(AcquisitionMode::Snap, exposure_us)
}

/// The sizes real drivers cut a binned frame to, and those that are another client's crop or
/// a driver ignoring ours.
#[test]
fn a_frame_cut_to_a_driver_s_alignment_is_told_from_one_of_another_size() {
    let asked_and_sent = [
        ("IMX571 at bin 2, ZWO's 8s", (3124, 2088), (3120, 2088)),
        ("IMX464 at bin 2, Player One's 2 rows", (1356, 769), (1356, 768)),
        ("IMX533 at bin 3", (1002, 1002), (1000, 1002)),
        ("uncut", (3008, 3008), (3008, 3008)),
    ];
    for (case, asked, sent) in asked_and_sent {
        assert!(is_trimmed(sent, asked), "{case}: {sent:?} for {asked:?}");
    }
    let others = [
        ("the whole sensor for a crop", (400, 300), (1280, 1024)),
        ("one pixel more", (3120, 2088), (3121, 2088)),
        ("a crop for the whole sensor", (1280, 1024), (640, 512)),
        ("a whole step narrower", (3128, 2088), (3120, 2088)),
        ("two rows shorter", (1356, 770), (1356, 768)),
    ];
    for (case, asked, sent) in others {
        assert!(!is_trimmed(sent, asked), "{case}: {sent:?} for {asked:?}");
    }
}

/// Checked against `CCD_FRAME`, which libindi sets back to the size asked for, every bin 2
/// frame of an ASI2600 failed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_frame_the_driver_trimmed_is_taken_at_the_size_it_came() {
    let driver = Arc::new(FakeCcd::default().trimming());
    let mut camera = camera_on(&driver).await;
    let cropped = CaptureConfig { roi: Some((0, 0, 6, 4)), ..snap(1_000) };

    for _ in 0..2 {
        let frame = camera.capture(&cropped).unwrap();
        assert_eq!((frame.width, frame.height), (4, 4));
    }
}

/// A DSLR reads 0x0 until its first frame. Sent as a 0x0 crop, that was refused, and with it
/// every capture. The size its driver then reports is the camera's, and sent from then on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dslr_captures_before_its_size_is_known_and_learns_it() {
    let driver = Arc::new(FakeCcd::default().unsized_until_its_first_frame());
    let mut camera = camera_on(&driver).await;
    assert!(!camera.info().has_sensor_size());
    let unknown = snap(1_000).frame_bytes(camera.info());
    assert!(unknown > 100_000_000, "budgeted for {unknown} bytes");

    let frame = camera.capture(&snap(1_000)).unwrap();
    assert_eq!((frame.width, frame.height), (WIDTH as u32, HEIGHT as u32));
    assert_eq!(driver.count("newNumberVector CCD_FRAME"), 0);
    assert_eq!((camera.info().max_width, camera.info().max_height), (WIDTH as u32, HEIGHT as u32));
    assert_eq!(snap(1_000).frame_bytes(camera.info()), WIDTH * HEIGHT * 2);

    for _ in 0..2 {
        camera.capture(&snap(1_000)).unwrap();
    }
    driver.settled().await;
    assert_eq!(driver.count("newNumberVector CCD_FRAME"), 1, "sent once it is known");
    assert_eq!(driver.last_numbers("CCD_FRAME")[2], ("WIDTH".to_string(), WIDTH as f64));
}

/// libindi drops a value sent to a read-only property without an answer: waited for, it cost
/// every config change the whole of `ANSWER_WAIT`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_only_crop_is_neither_sent_nor_waited_for() {
    let driver = Arc::new(FakeCcd::default().with_a_fixed_region());
    let mut camera = camera_on(&driver).await;
    let started = Instant::now();

    camera.capture(&snap(1_000)).unwrap();
    assert!(started.elapsed() < ANSWER_WAIT / 2, "waited {:?}", started.elapsed());
    driver.settled().await;
    assert_eq!(driver.count("newNumberVector CCD_FRAME"), 0);
}

/// Each once waited out the exposure and its stall budget: 300 s and more of a long sub.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_exposure_another_program_aborts_fails_at_once() {
    let driver = Arc::new(FakeCcd::default().aborted_by_another_program());
    let mut camera = camera_on(&driver).await;
    let started = Instant::now();

    let aborted = camera.capture(&snap(30_000_000));
    let Err(CameraError::ExposureFailed(message)) = &aborted else { panic!("{aborted:?}") };
    assert!(message.contains("another program aborted"), "{message}");
    assert!(started.elapsed() < Duration::from_secs(1), "waited {:?}", started.elapsed());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_driver_that_crashes_or_is_disconnected_mid_exposure_is_a_lost_camera_at_once() {
    for (case, driver) in [
        ("crashed", FakeCcd::default().crashing_on_exposure()),
        ("disconnected", FakeCcd::default().disconnected_on_exposure()),
    ] {
        let mut camera = camera_on(&Arc::new(driver)).await;
        let started = Instant::now();
        let lost = camera.capture(&snap(30_000_000));
        assert!(matches!(lost, Err(CameraError::Disconnected)), "{case}: {lost:?}");
        assert!(started.elapsed() < Duration::from_secs(1), "{case}: waited {:?}", started.elapsed());
    }
}

/// Our own abort sets the exposure Idle as another program's does. Waited for where it was
/// sent, it does not reach the next capture.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn our_own_abort_does_not_read_as_another_program_s_in_the_next_capture() {
    let driver = Arc::new(FakeCcd::default().silent());
    let mut camera = camera_on(&driver).await;
    for _ in 0..5 {
        let cancel = camera.cancel_token();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        let started = Instant::now();
        let cancelled = camera.capture(&snap(30_000_000));
        assert!(matches!(cancelled, Err(CameraError::Cancelled)), "{cancelled:?}");
        assert!(started.elapsed() < Duration::from_millis(400), "the abort's answer: {:?}", started.elapsed());
    }
}

/// A driver that hung through our abort answers it once it wakes, in the middle of the next
/// capture: a Busy and an Idle that are the last one's.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_abort_answered_late_does_not_fail_the_next_capture() {
    let driver = Arc::new(FakeCcd::default().answering_an_abort_late());
    let mut camera = camera_on(&driver).await;
    let cancel = camera.cancel_token();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        cancel.store(true, std::sync::atomic::Ordering::SeqCst);
    });
    let started = Instant::now();
    assert!(matches!(camera.capture(&snap(30_000_000)), Err(CameraError::Cancelled)));
    assert!(started.elapsed() < Duration::from_secs(1), "the wait for its answer is bounded: {:?}", started.elapsed());

    let next = camera.capture(&snap(1_000));
    assert!(next.is_ok(), "{:?}", next.err());
}

/// libindi restates the Alert a refusal left before it takes the next value: read as a
/// verdict, one refused setting refused every capture until the driver was restarted.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_setting_refused_once_is_taken_when_the_driver_relents() {
    let reason = "Invalid range for Width";
    for driver in [FakeCcd::default().refusing("CCD_FRAME", reason), FakeCcd::default().refusing_after_an_echo("CCD_FRAME", reason)] {
        let driver = Arc::new(driver);
        let mut camera = camera_on(&driver).await;
        for _ in 0..2 {
            let refused = camera.capture(&snap(1_000));
            let Err(CameraError::InvalidParameter { message, .. }) = &refused else { panic!("{refused:?}") };
            assert_eq!(message, reason, "its own reason each time");
        }

        driver.relent();
        let started = Instant::now();
        let taken = camera.capture(&snap(1_000));
        assert!(taken.is_ok(), "{:?}", taken.err());
        assert!(started.elapsed() < ANSWER_WAIT / 2, "waited {:?}", started.elapsed());
    }
}
