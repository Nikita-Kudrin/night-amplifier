//! What `indi_simulator_ccd` answers and how it fails, as a capture sees it: ranges it
//! reports once connected, values it refuses, a driver that hangs, a server that goes away,
//! and connections that must not outlive their camera.

use std::time::{Duration, Instant};

use night_amplifier::camera::{AcquisitionMode, Camera, CameraError, CaptureConfig, ImageFormat, IndiCamera};
use night_amplifier::indi::device::IndiDevice;
use night_amplifier::indi::xml::PropertyState;

use super::harness::{Driver, IndiSim, READY_WITHIN};

const CCD: &str = "CCD Simulator";

async fn opened(sim: &IndiSim) -> IndiCamera {
    IndiCamera::connect_named(&sim.endpoint(), CCD, 0).await.expect("the simulator opens")
}

fn snap(exposure_us: u64) -> CaptureConfig {
    CaptureConfig { exposure_us, acquisition: AcquisitionMode::Snap, format: ImageFormat::Raw16, ..Default::default() }
}

/// Established TCP connections to the server's port, every client's (`/proc/net/tcp`).
fn connections_to(port: u16) -> usize {
    let table = std::fs::read_to_string("/proc/net/tcp").expect("/proc/net/tcp");
    let remote = format!(":{port:04X}");
    table.lines().skip(1).filter(|line| {
        let fields: Vec<_> = line.split_whitespace().collect();
        fields.get(2).is_some_and(|address| address.ends_with(&remote)) && fields.get(3) == Some(&"01")
    })
    .count()
}

/// The simulator defines `CCD_FRAME` with a range of 0 and sends the sensor's once
/// connected, as `min`/`max` on a `setNumberVector`; read as values only, it stayed 0.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn the_frame_range_the_driver_reports_once_connected_is_read() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let watcher = sim.client().await;
    let _camera = opened(&sim).await;

    let device = watcher.wait_for(CCD, "ranged", READY_WITHIN, |d| d.get_number("CCD_FRAME", "WIDTH").is_some_and(|w| w.max > 0.0)).await;
    let width = device.get_number("CCD_FRAME", "WIDTH").unwrap();
    assert_eq!(width.max, 1280.0, "{width:?}");
}

/// The driver answers every setting a capture sends, so applying a config never waits out
/// the silence `FakeCcd::unanswering` models (2 s a config).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn every_setting_is_answered_so_a_new_config_costs_no_wait() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let mut camera = opened(&sim).await;
    camera.capture(&snap(10_000)).unwrap();

    for (n, config) in [
        CaptureConfig { bin: 2, gain: 40, offset: 10, ..snap(10_000) },
        CaptureConfig { roi: Some((64, 64, 320, 240)), gain: 50, offset: 20, ..snap(10_000) },
    ]
    .iter()
    .enumerate()
    {
        let started = Instant::now();
        camera.capture(config).unwrap();
        assert!(started.elapsed() < Duration::from_millis(1500), "config {n}: {:?}", started.elapsed());
    }
}

/// An offset past the driver's range is sent at its limit: the simulator refuses one past
/// it whole, and the capture used to go on at the old offset.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn an_offset_past_the_driver_s_range_is_sent_at_its_limit() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let mut camera = opened(&sim).await;
    let watcher = sim.client().await;

    camera.capture(&CaptureConfig { offset: 100_000, ..snap(100_000) }).unwrap();
    let device = watcher.wait_for(CCD, "offset", READY_WITHIN, |d| d.get_number("CCD_OFFSET", "OFFSET").is_some_and(|o| o.value == o.max)).await;
    assert!(device.get_number("CCD_OFFSET", "OFFSET").unwrap().max > 0.0);
}

/// Another client shrank the simulated sensor after we opened it: the driver refuses our
/// full-frame `CCD_FRAME` with its reason, and the capture fails at once saying so.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_frame_the_driver_refuses_fails_the_capture_with_its_reason() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let mut camera = opened(&sim).await;
    let panel = sim.client().await;
    panel.set_numbers(CCD, "SIMULATOR_SETTINGS", &[("SIM_XRES", 640.0), ("SIM_YRES", 512.0)]).await;
    panel.wait_for(CCD, "shrunk", READY_WITHIN, |d| d.get_number("CCD_FRAME", "WIDTH").is_some_and(|w| w.max == 640.0)).await;

    let started = Instant::now();
    let refused = camera.capture(&snap(10_000_000));
    let Err(CameraError::InvalidParameter { name, message }) = &refused else { panic!("{refused:?}") };
    assert_eq!(name, "CCD_FRAME", "{message}");
    assert!(message.contains("range"), "{message}");
    assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
}

/// A driver that stops answering (`SIGSTOP`: deadlocked, swapping) costs the capture its
/// stall budget, no more, and captures again once it answers.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_hung_driver_costs_the_stall_budget_and_captures_once_it_answers() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let mut camera = opened(&sim).await;
    camera.capture(&snap(100_000)).unwrap();
    let pid = sim.driver_pid(Driver::Ccd).unwrap() as libc::pid_t;

    // SAFETY: `kill` takes a pid and a signal; the pid is this test's simulator driver.
    assert_eq!(unsafe { libc::kill(pid, libc::SIGSTOP) }, 0);
    let config = CaptureConfig { gain: 30, ..snap(200_000) };
    let budget = config.stall_budget_over(camera.info().link, config.frame_bytes(camera.info()));
    let started = Instant::now();
    let stalled = camera.capture(&config);
    let took = started.elapsed();
    // SAFETY: as above.
    assert_eq!(unsafe { libc::kill(pid, libc::SIGCONT) }, 0);
    assert!(matches!(stalled, Err(CameraError::ExposureTimeout(_))), "{stalled:?}");
    assert!(took >= budget && took < budget + Duration::from_secs(1), "{took:?} for a budget of {budget:?}");

    let frame = camera.capture(&snap(300_000)).unwrap();
    assert_eq!((frame.width, frame.height), (1280, 1024));
}

/// The server going away mid-exposure is a lost camera at once, not a stall budget later.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_server_gone_mid_exposure_is_a_disconnect_at_once() {
    let mut sim = IndiSim::with(&[Driver::Ccd]).await;
    let mut camera = opened(&sim).await;
    camera.capture(&snap(100_000)).unwrap();
    let killer = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(500)).await;
        sim.kill().await;
        Instant::now()
    });

    let lost = camera.capture(&snap(30_000_000));
    let noticed = Instant::now();
    assert!(matches!(lost, Err(CameraError::Disconnected)), "{lost:?}");
    let killed = killer.await.unwrap();
    assert!(noticed.saturating_duration_since(killed) < Duration::from_secs(1), "noticed {:?} late", noticed - killed);
}

/// Each open is a connection of its own: a close must end it, from whichever clone of the
/// client, or a reconnecting session piles them up on the server all night.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_closed_camera_leaves_no_connection_behind() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    for _ in 0..5 {
        let mut camera = opened(&sim).await;
        camera.capture(&snap(10_000)).unwrap();
        camera.close().unwrap();
        // Kept, not dropped: a drop also disconnects, and would hide a close that did not.
        std::mem::forget(camera);
    }

    let deadline = Instant::now() + Duration::from_secs(5);
    while connections_to(sim.port()) > 0 {
        assert!(Instant::now() < deadline, "{} connections still open", connections_to(sim.port()));
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Another program aborts our exposure (`CCD_EXPOSURE` Busy, then Idle): the capture says so
/// at once, and the camera captures again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn an_abort_from_another_program_fails_the_capture_at_once() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let mut camera = opened(&sim).await;
    let panel = sim.client().await;
    let aborter = tokio::spawn(async move {
        let exposing = |d: &IndiDevice| d.get_property_state("CCD_EXPOSURE") == Some(PropertyState::Busy);
        panel.wait_for(CCD, "exposing", READY_WITHIN, exposing).await;
        panel.switch_on(CCD, "CCD_ABORT_EXPOSURE", "ABORT").await;
        panel
    });

    let started = Instant::now();
    let aborted = camera.capture(&snap(20_000_000));
    let Err(CameraError::ExposureFailed(message)) = &aborted else { panic!("{aborted:?}") };
    assert!(message.contains("another program aborted"), "{message}");
    assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    let _panel = aborter.await.unwrap();
    camera.capture(&snap(100_000)).unwrap();
}

/// The driver ends our own abort before the next capture starts, so a cancelled exposure is
/// never taken for another program's abort of the next one.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_capture_after_a_cancelled_one_gets_its_own_frame() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let mut camera = opened(&sim).await;
    camera.capture(&snap(100_000)).unwrap();
    for round in 0..5 {
        let cancel = camera.cancel_token();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        let cancelled = camera.capture(&snap(20_000_000));
        assert!(matches!(cancelled, Err(CameraError::Cancelled)), "round {round}: {cancelled:?}");
        let next = camera.capture(&snap(100_000));
        assert!(next.is_ok(), "round {round}: {:?}", next.err());
    }
}

/// What a Disconnect does last: a command, then the close. The driver has it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn the_last_command_before_a_close_reaches_the_driver() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let mut camera = opened(&sim).await;
    let watcher = sim.client().await;
    watcher.wait_for(CCD, "defined", READY_WITHIN, |d| d.properties.contains_key("CCD_TEMPERATURE")).await;
    let untouched = watcher.device(CCD).await.and_then(|d| d.get_property_state("CCD_TEMPERATURE"));
    assert_eq!(untouched, Some(PropertyState::Idle));

    camera.set_target_temperature(-10.0).unwrap();
    camera.close().unwrap();
    let regulating = |d: &IndiDevice| d.get_property_state("CCD_TEMPERATURE") == Some(PropertyState::Busy);
    watcher.wait_for(CCD, "regulating", Duration::from_secs(5), regulating).await;
}
