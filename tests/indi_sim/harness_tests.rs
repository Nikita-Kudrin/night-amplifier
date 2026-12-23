//! The harness itself: servers that start, keep to themselves, and crash as asked.

use std::time::Duration;

use night_amplifier::indi::probe::{probe, ProbeLimits, ProbeOutcome};

use super::harness::{Driver, IndiSim, GUIDE_CCD, READY_WITHIN};

async fn outcome(sim: &IndiSim) -> ProbeOutcome {
    probe("127.0.0.1", sim.port(), ProbeLimits::default()).await.outcome
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_simulator_is_verified_with_its_devices() {
    let sim = IndiSim::with(&[Driver::Ccd, Driver::Telescope]).await;

    let ProbeOutcome::Verified { mut devices, cameras, .. } = outcome(&sim).await else { panic!("{:?}", outcome(&sim).await) };
    devices.sort();
    assert_eq!((devices, cameras), (vec!["CCD Simulator".to_string(), "Telescope Simulator".to_string()], 1));
}

/// An indiserver running no driver answers nothing: unverified, never adopted.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs indiserver (indi-bin)"]
async fn an_idle_server_answers_nothing() {
    let sim = IndiSim::idle().await;
    assert_eq!(outcome(&sim).await, ProbeOutcome::Unverified);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs indiserver (indi-bin)"]
async fn two_simulators_run_side_by_side() {
    let (first, second) = tokio::join!(IndiSim::with(&[Driver::Ccd]), IndiSim::with(&[Driver::Ccd]));
    assert_ne!(first.port(), second.port());

    let watcher = second.client().await;
    let before = second.driver_pid(Driver::Ccd);
    first.kill_driver(Driver::Ccd);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(second.driver_pid(Driver::Ccd), before, "the other server's driver was hit");
    assert!(watcher.device("CCD Simulator").await.is_some());
}

/// A named second driver is a device of its own, and a crash takes only that one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_named_driver_is_a_device_of_its_own() {
    let sim = IndiSim::with(&[Driver::Ccd, GUIDE_CCD]).await;
    let main = sim.driver_pid(Driver::Ccd).expect("the main CCD runs");
    let guide = sim.driver_pid(GUIDE_CCD).expect("the guide CCD runs");
    assert_ne!(main, guide);
    let client = sim.client().await;
    let named = client.wait_for("Guide Simulator", "defined", READY_WITHIN, |d| d.has_driver_identity()).await;
    assert_eq!(named.get_text("DRIVER_INFO", "DRIVER_EXEC").map(|t| t.value.trim()), Some("indi_simulator_ccd"));

    sim.kill_driver(GUIDE_CCD);
    sim.restarted(GUIDE_CCD, guide).await;
    assert_eq!(sim.driver_pid(Driver::Ccd), Some(main));
}

/// A crashed driver comes back under a new process, its device defined again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_killed_driver_is_restarted_by_indiserver() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let client = sim.client().await;
    client.connect_device("CCD Simulator").await;
    let crashed = sim.driver_pid(Driver::Ccd).unwrap();

    sim.kill_driver(Driver::Ccd);
    let restarted = sim.restarted(Driver::Ccd, crashed).await;
    assert_ne!(restarted, crashed);
    client.wait_for("CCD Simulator", "back, unconnected", READY_WITHIN, |d| d.has_driver_identity() && !d.is_connected()).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_restarted_server_keeps_its_port() {
    let mut sim = IndiSim::with(&[Driver::Ccd]).await;
    let port = sim.port();

    sim.restart().await;
    assert_eq!(sim.port(), port);
    assert!(matches!(outcome(&sim).await, ProbeOutcome::Verified { cameras: 1, .. }));
}

/// Drivers save their configuration under `$HOME/.indi`: the server's own home, never the
/// developer's.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs indiserver (indi-bin)"]
async fn the_developer_s_indi_config_is_never_touched() {
    let real = std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".indi"));
    let listing = |dir: &Option<std::path::PathBuf>| {
        let entries = dir.as_ref().and_then(|d| std::fs::read_dir(d).ok());
        let mut names: Vec<_> = entries.into_iter().flatten().flatten().map(|e| (e.file_name(), e.metadata().ok().and_then(|m| m.modified().ok()))).collect();
        names.sort();
        names
    };
    let before = listing(&real);
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let client = sim.client().await;
    client.connect_device("CCD Simulator").await;

    client.switch_on("CCD Simulator", "CONFIG_PROCESS", "CONFIG_SAVE").await;
    let saved = sim.home().join(".indi").join("CCD Simulator_config.xml");
    let deadline = tokio::time::Instant::now() + READY_WITHIN;
    while !saved.exists() {
        assert!(tokio::time::Instant::now() < deadline, "the driver saved no config under its home");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(listing(&real), before, "~/.indi changed");
}

/// A driver stopped through the fifo, as INDI Web Manager stops one: its device goes,
/// and the others stay.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_stopped_driver_s_device_goes_and_the_others_stay() {
    let mut sim = IndiSim::with(&[Driver::Ccd, Driver::Telescope]).await;

    sim.stop_driver(Driver::Telescope).await;
    assert!(sim.driver_pid(Driver::Telescope).is_none());
    assert!(matches!(outcome(&sim).await, ProbeOutcome::Verified { cameras: 1, ref devices, .. } if devices == &["CCD Simulator"]));
}
