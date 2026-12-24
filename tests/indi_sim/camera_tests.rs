//! `IndiProvider` and `IndiCamera` against `indi_simulator_ccd`: what the scripted fake
//! cannot tell us — the driver's own handshake, property names, timing and FITS encoding.
//! Every frame is compared with cfitsio's reading of the same BLOB, which a second client
//! receives alongside ours.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use night_amplifier::camera::{
    AcquisitionMode, Camera, CameraError, CaptureConfig, ImageFormat, IndiCamera, IndiProvider, RawFrame,
    SensorType,
};
use night_amplifier::indi::xml::{PropertyState, SwitchState};
use night_amplifier::CfaPattern;

use super::harness::{Driver, IndiSim, READY_WITHIN};
use super::oracle::{assert_decodes_as_cfitsio, fits_bytes, median, samples_16};
use super::sim_client::SimClient;

const CCD: &str = "CCD Simulator";
/// The simulator's sensor (`SIMULATOR_SETTINGS`' defaults).
const WIDTH: u32 = 1280;
const HEIGHT: u32 = 1024;

async fn opened(sim: &IndiSim) -> IndiCamera {
    IndiCamera::connect_named(&sim.endpoint(), CCD, 0).await.expect("the simulator opens")
}

fn snap(exposure_us: u64) -> CaptureConfig {
    CaptureConfig { exposure_us, acquisition: AcquisitionMode::Snap, format: ImageFormat::Raw16, ..Default::default() }
}

/// Captures with `config`, and asserts the frame is the one a watcher received, decoded
/// as cfitsio decodes it. Returns the frame's samples.
async fn capture_checked(camera: &mut IndiCamera, watcher: &SimClient, config: &CaptureConfig) -> (RawFrame, Vec<u16>) {
    let mut frames = watcher.watch_frames(CCD).await;
    let frame = camera.capture(config).expect("the simulator delivers a frame");
    let blob = frames.next(Duration::from_secs(10)).await;
    let expected = assert_decodes_as_cfitsio(&fits_bytes(&blob));
    let samples = samples_16(&frame);
    assert!(samples == expected, "our camera's frame is not the one the driver sent");
    (frame, samples)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn the_simulator_is_listed_then_opens_with_its_sensor() {
    let sim = IndiSim::with(&[Driver::Ccd, Driver::Telescope]).await;

    let listed = IndiProvider::at(sim.endpoint()).list_cameras_async().await.unwrap();
    let names: Vec<_> = listed.iter().map(|c| (c.id, c.name.as_str())).collect();
    assert_eq!(names, [(0, CCD)], "the CCD only, not the mount");

    let camera = opened(&sim).await;
    let watcher = sim.client().await;
    let device = watcher.wait_for(CCD, "connected", READY_WITHIN, |d| d.is_connected()).await;
    let info = camera.info();
    assert_eq!((info.max_width, info.max_height, info.bit_depth), (WIDTH, HEIGHT, 16));
    assert!((info.pixel_size_x_um - 5.2).abs() < 0.01, "{}", info.pixel_size_x_um);
    assert_eq!((info.sensor_type, info.bayer_pattern), (SensorType::Mono, None));
    assert_eq!(info.supported_bins, [1, 2, 3, 4]);
    let gain = device.get_number("CCD_GAIN", "GAIN").expect("CCD_GAIN");
    assert_eq!((info.min_gain, info.max_gain), (gain.min as i32, gain.max as i32));
    let exposure = device.get_number("CCD_EXPOSURE", "CCD_EXPOSURE_VALUE").expect("CCD_EXPOSURE");
    assert_eq!(info.min_exposure_us, (exposure.min * 1e6) as u64);
    assert!(info.has_cooler, "CCD_TEMPERATURE is defined");
}

/// libindi drivers define the CCD only once connected: opening switches `CONNECTION` on.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn opening_connects_the_device() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let watcher = sim.client().await;
    let before = watcher.wait_for(CCD, "defined", READY_WITHIN, |d| d.has_driver_identity()).await;
    assert!(!before.is_connected() && !before.properties.contains_key("CCD_INFO"));

    let _camera = opened(&sim).await;
    watcher.wait_for(CCD, "connected", READY_WITHIN, |d| d.is_connected() && d.properties.contains_key("CCD_INFO")).await;
}

/// Full, binned and cropped frames, each the driver's own, sample for sample.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn frames_decode_as_cfitsio_reads_them() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let mut camera = opened(&sim).await;
    let watcher = sim.client().await;

    let (full, _) = capture_checked(&mut camera, &watcher, &snap(100_000)).await;
    assert_eq!((full.width, full.height, full.format), (WIDTH, HEIGHT, ImageFormat::Raw16));
    let binned = CaptureConfig { bin: 2, ..snap(100_000) };
    let (frame, _) = capture_checked(&mut camera, &watcher, &binned).await;
    assert_eq!((frame.width, frame.height), (WIDTH / 2, HEIGHT / 2));
    let cropped = CaptureConfig { roi: Some((100, 100, 400, 300)), ..snap(100_000) };
    let (frame, _) = capture_checked(&mut camera, &watcher, &cropped).await;
    assert_eq!((frame.width, frame.height), (400, 300));
}

/// Without stars (no GSC catalogue) a short frame is the sky's few ADU. Read as plain
/// `u16`, it was 32768 more: mid-grey.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_starless_frame_is_dark() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let mut camera = opened(&sim).await;

    let frame = camera.capture(&snap(100_000)).unwrap();
    let level = median(&samples_16(&frame));
    assert!(level < 1000, "median {level}");
}

/// A bright sky past half scale stays bright: read as plain `u16`, it wrapped to black.
/// The simulator renders sky glow only once it knows the scope's focal length, and scales
/// it by gain (90 is its own default; a config's is 0).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_bright_frame_does_not_wrap() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let mut camera = opened(&sim).await;
    let watcher = sim.client().await;
    watcher.set_numbers(CCD, "SCOPE_INFO", &[("FOCAL_LENGTH", 500.0), ("APERTURE", 200.0)]).await;
    watcher.set_numbers(CCD, "SIMULATOR_SETTINGS", &[("SIM_SKYGLOW", 5.0)]).await;
    watcher.wait_for(CCD, "glowing", READY_WITHIN, |d| d.get_number("SIMULATOR_SETTINGS", "SIM_SKYGLOW").is_some_and(|n| n.value == 5.0)).await;

    let bright = CaptureConfig { gain: 90, ..snap(4_000_000) };
    let (_, samples) = capture_checked(&mut camera, &watcher, &bright).await;
    let level = median(&samples);
    assert!(level > 32768 && level < 65000, "median {level}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn binning_roi_gain_and_offset_reach_the_driver() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let mut camera = opened(&sim).await;
    let watcher = sim.client().await;

    // Mid-range: the simulator's gain tops out at 100 on libindi 1.9.9 and 300 on 2.x. Not
    // its default (90), which would arrive without us.
    let gain = (camera.info().min_gain + camera.info().max_gain) / 2;
    assert_ne!(gain, 90, "the driver's default gain proves nothing");
    let config = CaptureConfig { bin: 2, roi: Some((32, 16, 320, 240)), gain, offset: 20, ..snap(100_000) };
    let frame = camera.capture(&config).unwrap();
    assert_eq!((frame.width, frame.height), (320, 240), "a binned crop");
    let device = watcher.wait_for(CCD, "configured", READY_WITHIN, |d| d.get_number("CCD_GAIN", "GAIN").is_some_and(|g| g.value == f64::from(gain))).await;
    let number = |property: &str, element: &str| device.get_number(property, element).map(|n| n.value);
    assert_eq!((number("CCD_BINNING", "HOR_BIN"), number("CCD_BINNING", "VER_BIN")), (Some(2.0), Some(2.0)));
    let frame_box = ["X", "Y", "WIDTH", "HEIGHT"].map(|element| number("CCD_FRAME", element));
    assert_eq!(frame_box, [Some(64.0), Some(32.0), Some(640.0), Some(480.0)], "the binned crop in unbinned pixels");
    assert_eq!(number("CCD_OFFSET", "OFFSET"), Some(20.0));
    assert!(watcher.is_on(CCD, "CCD_FRAME_TYPE", "FRAME_LIGHT").await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn an_exposure_lasts_as_long_as_asked() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let mut camera = opened(&sim).await;
    camera.capture(&snap(100_000)).unwrap();

    let started = Instant::now();
    camera.capture(&snap(1_500_000)).unwrap();
    let took = started.elapsed();
    assert!(took >= Duration::from_millis(1500) && took < Duration::from_secs(4), "{took:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_cancel_aborts_the_exposure_and_the_next_one_works() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let mut camera = opened(&sim).await;
    let watcher = sim.client().await;
    let cancel = camera.cancel_token();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(500)).await;
        cancel.store(true, Ordering::SeqCst);
    });

    let started = Instant::now();
    let cancelled = camera.capture(&snap(10_000_000));
    assert!(matches!(cancelled, Err(CameraError::Cancelled)), "{cancelled:?}");
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
    watcher.wait_for(CCD, "aborted", READY_WITHIN, |d| d.get_property_state("CCD_EXPOSURE") != Some(PropertyState::Busy)).await;

    camera.cancel_token().store(false, Ordering::SeqCst);
    let frame = camera.capture(&snap(100_000)).unwrap();
    assert_eq!((frame.width, frame.height), (WIDTH, HEIGHT));
}

/// Ekos left compression on: we ask for plain FITS, the only frames we decode.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn compression_another_client_left_on_is_turned_off() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let ekos = sim.client().await;
    ekos.connect_device(CCD).await;
    ekos.switch_on(CCD, "CCD_COMPRESSION", "INDI_ENABLED").await;
    ekos.wait_for(CCD, "compressing", READY_WITHIN, |d| d.get_switch("CCD_COMPRESSION", "INDI_ENABLED").is_some_and(|s| s.value == SwitchState::On)).await;

    let mut camera = opened(&sim).await;
    let (frame, _) = capture_checked(&mut camera, &ekos, &snap(100_000)).await;
    assert_eq!((frame.width, frame.height), (WIDTH, HEIGHT));
    assert!(ekos.is_on(CCD, "CCD_COMPRESSION", "INDI_DISABLED").await);
}

/// Another client's video stream shares the frame BLOB: its `.stream` frames are passed
/// over, and our exposures still arrive.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn another_client_s_video_stream_does_not_stop_our_frames() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let mut camera = opened(&sim).await;
    let streamer = sim.client().await;
    streamer.switch_on(CCD, "CCD_VIDEO_STREAM", "STREAM_ON").await;
    streamer.wait_for(CCD, "streaming", READY_WITHIN, |d| d.get_property_state("CCD_VIDEO_STREAM") == Some(PropertyState::Busy)).await;

    for _ in 0..3 {
        let (frame, _) = capture_checked(&mut camera, &streamer, &snap(100_000)).await;
        assert_eq!((frame.width, frame.height), (WIDTH, HEIGHT));
    }
    streamer.switch_on(CCD, "CCD_VIDEO_STREAM", "STREAM_OFF").await;
}

/// The simulator's Bayer mode defines `CCD_CFA` when the device connects (not when the
/// switch flips), so it is set on a connection that is then closed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_simulated_colour_sensor_opens_as_colour() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let panel = sim.client().await;
    panel.connect_device(CCD).await;
    panel.simulate_bayer(CCD).await;
    panel.disconnect_device(CCD).await;

    let mut camera = opened(&sim).await;
    assert_eq!((camera.info().sensor_type, camera.info().bayer_pattern), (SensorType::Color, Some(CfaPattern::Rggb)));
    let (frame, _) = capture_checked(&mut camera, &panel, &snap(100_000)).await;
    assert_eq!((frame.width, frame.height), (WIDTH, HEIGHT));
}

/// The cooler switch and the target reach the driver, and `status()` reports what the
/// driver says: its sensor as it cools (0.5 °C/s), and its switch, which the simulator
/// turns off itself once the target is reached. A driver without `CCD_COOLER` is the fake's.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn cooling_reaches_the_driver_and_is_reported_as_it_says() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let mut camera = opened(&sim).await;
    let watcher = sim.client().await;
    watcher.wait_for(CCD, "connected", READY_WITHIN, |d| d.properties.contains_key("CCD_COOLER")).await;
    let cooler_is = |on: bool| move |d: &night_amplifier::indi::device::IndiDevice| {
        let element = if on { "COOLER_ON" } else { "COOLER_OFF" };
        d.get_switch("CCD_COOLER", element).is_some_and(|s| s.value == SwitchState::On)
    };

    camera.set_cooler(true).unwrap();
    watcher.wait_for(CCD, "cooling", READY_WITHIN, cooler_is(true)).await;
    assert!(camera.status().unwrap().cooler_on);
    camera.set_target_temperature(-2.0).unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    while (camera.status().unwrap().temperature_c + 2.0).abs() > 0.01 {
        assert!(Instant::now() < deadline, "still at {} °C", camera.status().unwrap().temperature_c);
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let driver_on = watcher.is_on(CCD, "CCD_COOLER", "COOLER_ON").await;
    assert_eq!(camera.status().unwrap().cooler_on, driver_on);

    camera.set_cooler(true).unwrap();
    watcher.wait_for(CCD, "cooling again", READY_WITHIN, cooler_is(true)).await;
    camera.set_cooler(false).unwrap();
    watcher.wait_for(CCD, "not cooling", READY_WITHIN, cooler_is(false)).await;
}

/// A capture owns the handle, so a ramp's setpoints reach the driver through its config.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_camera_cools_while_it_captures() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let mut camera = opened(&sim).await;
    let started_at = camera.status().unwrap().temperature_c;

    let deadline = Instant::now() + Duration::from_secs(20);
    for step in 1.. {
        let setpoint = started_at - f64::from(step.min(4));
        camera.capture(&snap(100_000).with_target_temp(setpoint)).unwrap();
        let temperature_c = camera.status().unwrap().temperature_c;
        if (temperature_c - (started_at - 4.0)).abs() < 0.01 {
            break;
        }
        assert!(Instant::now() < deadline, "at {temperature_c} °C, from {started_at}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn thirty_short_exposures_in_a_row() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let mut camera = opened(&sim).await;
    let config = CaptureConfig { roi: Some((0, 0, 320, 240)), ..snap(10_000) };

    let started = Instant::now();
    for n in 0..30 {
        let frame = camera.capture(&config).unwrap_or_else(|e| panic!("frame {n}: {e}"));
        assert_eq!((frame.width, frame.height), (320, 240), "frame {n}");
    }
    assert!(started.elapsed() < Duration::from_secs(30), "{:?}", started.elapsed());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_camera_closed_and_opened_again_captures() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let mut camera = opened(&sim).await;
    camera.capture(&snap(100_000)).unwrap();
    camera.close().unwrap();
    drop(camera);

    let mut again = opened(&sim).await;
    let frame = again.capture(&snap(100_000)).unwrap();
    assert_eq!((frame.width, frame.height), (WIDTH, HEIGHT));
}

/// Listed, then its driver crashed and came back before Connect: opened by name, it is
/// waited for and connected afresh.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_driver_that_restarted_since_listing_opens_by_name() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let listed = IndiProvider::at(sim.endpoint()).list_cameras_async().await.unwrap();
    assert_eq!(listed.len(), 1);

    sim.kill_driver(Driver::Ccd);
    let mut camera = opened(&sim).await;
    let frame = camera.capture(&snap(100_000)).unwrap();
    assert_eq!((frame.width, frame.height), (WIDTH, HEIGHT));
}

/// The driver dies mid-exposure: indiserver deletes its device, and the capture is a lost
/// camera at once rather than after the exposure and its stall budget (24 s of a 20 s one).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_driver_crash_mid_exposure_fails_the_capture() {
    let mut sim = IndiSim::with(&[Driver::Ccd]).await;
    let mut camera = opened(&sim).await;
    let pid = sim.driver_pid(Driver::Ccd).unwrap();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        // SAFETY: `kill` takes a pid and a signal; the pid is the simulator's driver.
        unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
    });

    let started = Instant::now();
    let lost = camera.capture(&snap(20_000_000));
    assert!(matches!(lost, Err(CameraError::Disconnected)), "{lost:?}");
    assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    sim.kill().await;
}
