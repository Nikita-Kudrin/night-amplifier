//! Detection and adoption against scripted INDI servers on local sockets. Every state
//! is isolated (`IndiDetectionConfig::isolated`): only the servers a test names are asked.

use std::time::Duration;

use night_amplifier_core::indi::testing::{FakeIndiServer, FakeReply};
use tokio::sync::broadcast;
use tokio::time::Instant;

use super::*;
use crate::events::ServerEvent;
use crate::services::{SettingsService, UpdateSettingsRequest};
use crate::settings_persistence::SettingsPersistence;
use crate::state::IndiDetectionConfig;

fn closed_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

async fn ccd_server() -> FakeIndiServer {
    FakeIndiServer::start(FakeReply::Drivers(vec![("CCD Simulator", 22)])).await
}

/// A state whose only default candidate is each of `servers`, saving `mode` with a server
/// that does not answer.
fn rig(mode: IndiServerMode, servers: &[&FakeIndiServer], config: IndiDetectionConfig) -> Arc<AppState> {
    let (mut state, _disk_writer) = AppState::new_for_testing();
    let defaults = servers.iter().map(|s| ("127.0.0.1".to_string(), s.port, IndiServerSource::Localhost));
    state.indi_config = IndiDetectionConfig { defaults: defaults.collect(), ..config };
    state.settings.update(|settings| {
        settings.indi_server_mode = mode;
        settings.indi_server_host = "127.0.0.1".into();
        settings.indi_server_port = closed_port();
    });
    Arc::new(state)
}

fn server_of(state: &AppState) -> (IndiServerMode, String, u16) {
    let settings = state.settings.snapshot();
    (settings.indi_server_mode, settings.indi_server_host.clone(), settings.indi_server_port)
}

fn drain(events: &mut broadcast::Receiver<ServerEvent>) -> Vec<ServerEvent> {
    std::iter::from_fn(|| events.try_recv().ok()).collect()
}

fn found(port: u16, cameras: usize) -> IndiDetectionStatus {
    IndiDetectionStatus::Found { host: "127.0.0.1".into(), port, cameras }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn detection_in_auto_adopts_the_verified_server_saves_it_and_lists_its_camera() {
    let server = ccd_server().await;
    let file = tempfile::tempdir().unwrap().keep().join("settings.json");
    let (mut state, _disk_writer) = AppState::new_for_testing();
    state.persist_to(SettingsPersistence::new(&file));
    state.indi_config = IndiDetectionConfig {
        defaults: vec![("127.0.0.1".into(), server.port, IndiServerSource::Localhost)],
        ..IndiDetectionConfig::isolated()
    };
    state.settings.update(|settings| settings.indi_server_port = closed_port());
    let state = Arc::new(state);
    let mut events = state.subscribe_events();

    IndiService::detect_and_adopt(&state).await;

    assert_eq!(server_of(&state), (IndiServerMode::Auto, "127.0.0.1".into(), server.port));
    assert_eq!(state.indi_detection.status(), found(server.port, 1));
    let sent = drain(&mut events);
    let order: Vec<_> = sent
        .iter()
        .filter_map(|e| match e {
            ServerEvent::IndiDetection { status } => Some(format!("{status:?}")),
            ServerEvent::SettingsUpdated => Some("SettingsUpdated".into()),
            _ => None,
        })
        .collect();
    assert_eq!(order, ["Running", "SettingsUpdated", &format!("{:?}", found(server.port, 1))]);

    state.flush_settings();
    assert_eq!(SettingsPersistence::new(&file).load().map(|s| s.indi_server_port), Some(server.port));

    let discovered = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(ServerEvent::CameraDiscovered { camera }) = events.recv().await {
                return camera;
            }
        }
    })
    .await
    .expect("the detected server's camera was never listed");
    assert_eq!(discovered.name, "CCD Simulator");
}

#[tokio::test]
async fn startup_detection_waits_for_its_delay() {
    let server = ccd_server().await;
    let delay = Duration::from_millis(300);
    let state = rig(IndiServerMode::Auto, &[&server], IndiDetectionConfig { startup_delay: delay, ..IndiDetectionConfig::isolated() });

    let spawned = Instant::now();
    IndiService::spawn_startup_detection(&state).await.unwrap();

    let asked = server.first_accept().expect("never asked");
    assert!(asked.duration_since(spawned) >= delay, "asked {:?} after the spawn", asked.duration_since(spawned));
    assert_eq!(state.indi_detection.status(), found(server.port, 1));
}

#[tokio::test]
async fn a_manual_or_disabled_server_is_never_detected_at_start() {
    for mode in [IndiServerMode::Manual, IndiServerMode::Off] {
        let server = ccd_server().await;
        let state = rig(mode, &[&server], IndiDetectionConfig::isolated());
        let before = server_of(&state);

        IndiService::spawn_startup_detection(&state).await.unwrap();

        assert_eq!(server.accepts(), 0, "{mode:?} asked a server");
        assert_eq!(server_of(&state), before);
        assert_eq!(state.indi_detection.status(), IndiDetectionStatus::Idle);
    }
}

#[tokio::test]
async fn a_server_typed_during_the_delay_cancels_detection() {
    let server = ccd_server().await;
    let config = IndiDetectionConfig { startup_delay: Duration::from_millis(300), ..IndiDetectionConfig::isolated() };
    let state = rig(IndiServerMode::Auto, &[&server], config);

    let startup = IndiService::spawn_startup_detection(&state);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let typed = UpdateSettingsRequest { indi_server_port: Some(closed_port()), ..Default::default() };
    SettingsService::update(&state, typed).await.unwrap();
    startup.await.unwrap();

    assert_eq!(server.accepts(), 0);
    assert_eq!(server_of(&state).0, IndiServerMode::Manual);
}

#[tokio::test]
async fn a_server_typed_during_detection_is_kept() {
    let server = FakeIndiServer::start_delayed(FakeReply::Drivers(vec![("CCD Simulator", 22)]), Duration::from_millis(500)).await;
    let config = IndiDetectionConfig { reply_window: Duration::from_secs(2), ..IndiDetectionConfig::isolated() };
    let state = rig(IndiServerMode::Auto, &[&server], config);

    let detection = IndiService::spawn_detection(&state, Duration::ZERO);
    tokio::time::sleep(Duration::from_millis(100)).await;
    let typed_port = closed_port();
    let typed = UpdateSettingsRequest { indi_server_port: Some(typed_port), ..Default::default() };
    SettingsService::update(&state, typed).await.unwrap();
    detection.await.unwrap();

    assert_eq!(server.accepts(), 1, "the run had started");
    assert_eq!(server_of(&state), (IndiServerMode::Manual, "127.0.0.1".into(), typed_port));
    assert_eq!(state.indi_detection.status(), IndiDetectionStatus::Idle);
}

#[tokio::test]
async fn nothing_found_keeps_the_saved_server_and_writes_nothing() {
    let state = rig(IndiServerMode::Auto, &[], IndiDetectionConfig::isolated());
    let before = server_of(&state);
    let mut events = state.subscribe_events();

    IndiService::detect_and_adopt(&state).await;

    assert_eq!(server_of(&state), before);
    assert_eq!(state.indi_detection.status(), IndiDetectionStatus::NotFound);
    assert!(!drain(&mut events).iter().any(|e| matches!(e, ServerEvent::SettingsUpdated)));
}

/// An idle INDI Web Manager: the port is open, no driver answers, nothing proves INDI.
#[tokio::test]
async fn an_unverified_server_is_never_adopted() {
    let silent = FakeIndiServer::start(FakeReply::Silent).await;
    let state = rig(IndiServerMode::Auto, &[&silent], IndiDetectionConfig::isolated());
    let before = server_of(&state);

    IndiService::detect_and_adopt(&state).await;

    assert_eq!(silent.accepts(), 1);
    assert_eq!(server_of(&state), before);
    assert_eq!(state.indi_detection.status(), IndiDetectionStatus::NotFound);
}

#[tokio::test]
async fn detection_ends_within_its_deadline() {
    let silent = FakeIndiServer::start(FakeReply::Silent).await;
    let config = IndiDetectionConfig {
        deadline: Duration::from_millis(500),
        reply_window: Duration::from_secs(5),
        ..IndiDetectionConfig::isolated()
    };
    let state = rig(IndiServerMode::Auto, &[&silent], config);

    let started = Instant::now();
    IndiService::detect_and_adopt(&state).await;

    assert!(started.elapsed() < Duration::from_millis(800), "{:?}", started.elapsed());
    assert_eq!(state.indi_detection.status(), IndiDetectionStatus::NotFound);
}

/// The saved server is asked first and kept when it still answers: two servers on one
/// network never swap places from one start to the next.
#[tokio::test]
async fn a_saved_server_that_still_answers_is_kept_without_a_save() {
    let (saved, other) = (ccd_server().await, ccd_server().await);
    let state = rig(IndiServerMode::Auto, &[&other], IndiDetectionConfig::isolated());
    state.settings.update(|settings| settings.indi_server_port = saved.port);
    let mut events = state.subscribe_events();

    IndiService::detect_and_adopt(&state).await;

    assert_eq!(server_of(&state).2, saved.port);
    assert_eq!(state.indi_detection.status(), found(saved.port, 1));
    assert!(!drain(&mut events).iter().any(|e| matches!(e, ServerEvent::SettingsUpdated)));
}

#[tokio::test]
async fn switching_to_auto_detects_at_once() {
    let server = ccd_server().await;
    let config = IndiDetectionConfig { startup_delay: Duration::from_secs(60), ..IndiDetectionConfig::isolated() };
    let state = rig(IndiServerMode::Manual, &[&server], config);

    let to_auto = UpdateSettingsRequest { indi_server_mode: Some(IndiServerMode::Auto), ..Default::default() };
    SettingsService::update(&state, to_auto).await.unwrap();

    let deadline = Instant::now() + Duration::from_secs(3);
    while state.indi_detection.status() != found(server.port, 1) {
        assert!(Instant::now() < deadline, "still {:?}", state.indi_detection.status());
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(server_of(&state), (IndiServerMode::Auto, "127.0.0.1".into(), server.port));
}

#[tokio::test]
async fn the_detect_button_lists_servers_and_adopts_nothing() {
    let (server, silent) = (ccd_server().await, FakeIndiServer::start(FakeReply::Silent).await);
    let state = rig(IndiServerMode::Manual, &[&server, &silent], IndiDetectionConfig::isolated());
    let before = server_of(&state);

    let result = IndiService::detect(&state, false).await.unwrap();

    let listed: Vec<_> = result.servers.iter().map(|s| (s.port, s.outcome.clone())).collect();
    assert_eq!(
        listed,
        [
            (server.port, IndiProbeOutcome::Verified { devices: vec!["CCD Simulator".into()], cameras: 1, telescopes: 0 }),
            (silent.port, IndiProbeOutcome::Unverified),
        ]
    );
    assert!(!result.timed_out);
    assert_eq!(server_of(&state), before);
    assert_eq!(state.indi_detection.status(), IndiDetectionStatus::Idle);
}

#[tokio::test]
async fn the_test_button_reports_what_the_server_proves() {
    let state = rig(IndiServerMode::Manual, &[], IndiDetectionConfig::isolated());
    let server = ccd_server().await;

    let probe = IndiService::test(&state, " 127.0.0.1 ".into(), server.port).await.unwrap();
    assert_eq!(probe.host, "127.0.0.1");
    assert!(matches!(probe.outcome, IndiProbeOutcome::Verified { cameras: 1, .. }), "{probe:?}");

    let closed = IndiService::test(&state, "127.0.0.1".into(), closed_port()).await.unwrap();
    assert_eq!(closed.outcome, IndiProbeOutcome::Unreachable);

    assert!(matches!(IndiService::test(&state, " ".into(), 7624).await, Err(ApiError::InvalidIndiServer(_))));
    assert!(matches!(IndiService::test(&state, "pi".into(), 0).await, Err(ApiError::InvalidIndiServer(_))));
    assert!(matches!(IndiService::test(&state, "indi://pi".into(), 7624).await, Err(ApiError::InvalidIndiServer(_))));
}

/// What the observer chose stays: only Pro remembers a telescope, so Community goes by cameras.
#[tokio::test]
async fn a_saved_server_with_the_remembered_telescope_is_kept_over_a_camera_elsewhere() {
    use night_amplifier_core::mount::testing::FakeMount;
    use night_amplifier_core::plugins::Plugins;

    let mounts = || FakeReply::Drivers(vec![("EQMod Mount", 5)]);
    for (pro, remembered, kept) in
        [(true, Some("EQMod Mount"), true), (true, Some("Another"), false), (true, None, false), (false, Some("EQMod Mount"), false)]
    {
        let (saved, other) = (FakeIndiServer::start(mounts()).await, ccd_server().await);
        let mut state = Arc::try_unwrap(rig(IndiServerMode::Auto, &[&other], IndiDetectionConfig::isolated()))
            .unwrap_or_else(|_| panic!("nobody else holds it yet"));
        if pro {
            state.plugins = Plugins::none().with_mount(Arc::new(FakeMount::default())).always_licensed();
        }
        state.settings.update(|settings| {
            settings.indi_server_port = saved.port;
            settings.mount.device = remembered.map(Into::into);
        });
        let state = Arc::new(state);
        IndiService::detect_and_adopt(&state).await;
        let expected = if kept { saved.port } else { other.port };
        assert_eq!(server_of(&state).2, expected, "pro {pro}, remembered {remembered:?}");
    }
}
