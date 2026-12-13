//! Quiet recovery and identity-checked reconnects, against a scripted USB bus.
//!
//! The fake catalog is the point: it lets a test unplug a device, bring it back, and
//! reorder the list in between — the three things the 2026-09-07 session did to the
//! real one.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::tests::eventually;
use super::{lifecycle, reconnect};
use night_amplifier_core::camera::testing::{CameraControls, FakeCamera};
use night_amplifier_core::camera::{
    CameraEntry, CameraError, CameraInfo, CameraResult, CatalogScope, DeviceCatalog, DeviceIdentity,
    ImageFormat, OpenedCamera, SensorType,
};
use crate::camera::lifecycle::DisconnectCause;
use crate::events::ServerEvent;
use crate::services::{CameraService, CaptureService};
use crate::state::{
    AppState, CameraPhase, CameraRole, CaptureState, Recovery, RecoveryStatus, SessionResumePlan,
};

const PROVIDER: &str = "Fake";

#[derive(Clone)]
pub(super) struct FakeDevice {
    pub(super) name: &'static str,
    serial: Option<&'static str>,
    device_id: i32,
}

pub(super) const NEPTUNE: FakeDevice = FakeDevice {
    name: "Neptune-C II",
    serial: Some("NEP123"),
    device_id: 10,
};
pub(super) const ARES: FakeDevice = FakeDevice {
    name: "Ares-C PRO",
    serial: Some("ARE456"),
    device_id: 11,
};

/// A USB bus a test can rearrange. `open` records every index it was asked for.
#[derive(Default)]
pub(super) struct FakeCatalog {
    devices: Mutex<Vec<FakeDevice>>,
    opened: Mutex<Vec<&'static str>>,
    /// Makes `open` hand back this device instead of the listed one, the way a list
    /// that reordered between enumeration and open would.
    impostor: Mutex<Option<FakeDevice>>,
    /// Opens of this device wait inside the "vendor SDK" until it is cleared, the way a
    /// real open takes seconds on a busy bus — or never returns.
    held: Mutex<Option<&'static str>>,
    pub(super) open_calls: AtomicUsize,
    /// Cameras this bus opens have a cooler.
    pub(super) cooled: AtomicBool,
    /// Shared by every camera this bus opens: a test scripts the next stall, failure,
    /// lost device or `status()` panic, and counts releases, whichever handle the server
    /// holds. `on_dew_heater` runs from inside `install_camera`.
    pub(super) camera: Arc<CameraControls>,
    /// Devices scripted apart from the rest (`controls_for`), by name.
    own_controls: Mutex<Vec<(&'static str, Arc<CameraControls>)>>,
}

impl FakeCatalog {
    pub(super) fn with(devices: &[FakeDevice]) -> Arc<Self> {
        let catalog = Self::default();
        *catalog.devices.lock().unwrap() = devices.to_vec();
        Arc::new(catalog)
    }

    pub(super) fn set(&self, devices: &[FakeDevice]) {
        *self.devices.lock().unwrap() = devices.to_vec();
    }

    pub(super) fn hold(&self, device: Option<&FakeDevice>) {
        *self.held.lock().unwrap() = device.map(|device| device.name);
    }

    /// Script `device` apart from the shared controls: every handle of it opened from now
    /// on shares these instead.
    pub(super) fn controls_for(&self, device: &FakeDevice) -> Arc<CameraControls> {
        let mut own = self.own_controls.lock().unwrap();
        if let Some((_, controls)) = own.iter().find(|(name, _)| *name == device.name) {
            return Arc::clone(controls);
        }
        let controls = Arc::new(CameraControls::default());
        own.push((device.name, Arc::clone(&controls)));
        controls
    }

    fn controls_of(&self, name: &str) -> Arc<CameraControls> {
        let own = self.own_controls.lock().unwrap();
        own.iter()
            .find(|(own, _)| *own == name)
            .map_or_else(|| Arc::clone(&self.camera), |(_, controls)| Arc::clone(controls))
    }

    fn opened(&self) -> Vec<&'static str> {
        self.opened.lock().unwrap().clone()
    }

    fn info_for(device: &FakeDevice) -> CameraInfo {
        CameraInfo {
            name: device.name.to_string(),
            id: device.device_id,
            serial: device.serial.map(str::to_string),
            max_width: 32,
            max_height: 24,
            sensor_type: SensorType::Mono,
            supported_formats: vec![ImageFormat::Raw8, ImageFormat::Raw16],
            has_dew_heater: true,
            ..Default::default()
        }
    }

    fn check_provider(provider: &str) -> CameraResult<()> {
        if provider.eq_ignore_ascii_case(PROVIDER) {
            return Ok(());
        }
        Err(CameraError::ProviderNotFound(provider.to_string()))
    }
}

impl DeviceCatalog for FakeCatalog {
    fn provider_names(&self, _scope: &CatalogScope) -> Vec<String> {
        vec![PROVIDER.to_string()]
    }

    fn list(&self, provider: &str, _scope: &CatalogScope) -> CameraResult<Vec<CameraEntry>> {
        Self::check_provider(provider)?;
        Ok(self
            .devices
            .lock()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(index, device)| CameraEntry {
                provider: PROVIDER.to_string(),
                index,
                info: Self::info_for(device),
            })
            .collect())
    }

    fn identities(&self, provider: &str, _scope: &CatalogScope) -> CameraResult<Vec<DeviceIdentity>> {
        Self::check_provider(provider)?;
        Ok(self
            .devices
            .lock()
            .unwrap()
            .iter()
            .map(|device| {
                DeviceIdentity::of(&Self::info_for(device)).with_device_id(device.device_id)
            })
            .collect())
    }

    fn open(&self, provider: &str, index: usize, _scope: &CatalogScope) -> CameraResult<OpenedCamera> {
        Self::check_provider(provider)?;
        self.open_calls.fetch_add(1, Ordering::SeqCst);
        let listed = self.devices.lock().unwrap().get(index).cloned();
        let Some(listed) = listed else {
            return Err(CameraError::InvalidCameraIndex { index, count: 0 });
        };
        while *self.held.lock().unwrap() == Some(listed.name) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let device = self.impostor.lock().unwrap().clone().unwrap_or(listed);
        self.opened.lock().unwrap().push(device.name);
        let mut info = Self::info_for(&device);
        info.has_cooler = self.cooled.load(Ordering::SeqCst);
        // Exposures are cut short by `cancel`, after the 20 ms every SDK call takes.
        let camera = FakeCamera::sharing(device.name, self.controls_of(device.name))
            .with_info(|camera_info| *camera_info = info)
            .provider(PROVIDER)
            .cancellable()
            .stuck_for(Duration::from_millis(20));
        Ok(OpenedCamera {
            camera: Box::new(camera),
            provider: PROVIDER.to_string(),
        })
    }
}

pub(super) fn rig(catalog: &Arc<FakeCatalog>) -> Arc<AppState> {
    build_rig(catalog, false, None, false)
}

/// A rig whose disk writer is running, for tests that look at the files a capture saves.
fn rig_with_disk_writer(catalog: &Arc<FakeCatalog>) -> Arc<AppState> {
    build_rig(catalog, true, None, false)
}

/// [`rig_with_disk_writer`] in debug mode, the only one that saves guide frames.
fn debug_rig_with_disk_writer(catalog: &Arc<FakeCatalog>) -> Arc<AppState> {
    build_rig(catalog, true, None, true)
}

/// [`rig_with_disk_writer`] running `plugins` instead of the installed set.
pub(super) fn saving_rig_with(catalog: &Arc<FakeCatalog>, plugins: night_amplifier_core::plugins::Plugins) -> Arc<AppState> {
    build_rig(catalog, true, Some(plugins), false)
}

fn build_rig(
    catalog: &Arc<FakeCatalog>,
    run_disk_writer: bool,
    plugins: Option<night_amplifier_core::plugins::Plugins>,
    debug_mode: bool,
) -> Arc<AppState> {
    let (mut state, disk_writer) = AppState::new_for_testing();
    state.set_debug_mode(debug_mode);
    if run_disk_writer {
        std::thread::spawn(move || disk_writer.run());
    }
    if let Some(plugins) = plugins {
        state.plugins = plugins;
    }
    state.device_catalog = Arc::clone(catalog) as Arc<dyn DeviceCatalog>;
    let state = Arc::new(state);
    let settings = Arc::clone(&state);
    tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(async {
            settings.settings.update(|settings| {
                settings.auto_reconnect = true;
                settings.indi_server_host.clear();
            });
        })
    });
    state
}

pub(super) fn id_of(device: &FakeDevice) -> String {
    night_amplifier_core::camera::identity::camera_id(PROVIDER, 0, device.serial)
}

pub(super) async fn connect(state: &Arc<AppState>, device: &FakeDevice, role: CameraRole) {
    lifecycle::connect(state, &id_of(device), role)
        .await
        .unwrap_or_else(|e| panic!("connecting {} failed: {e}", device.name));
}

pub(super) fn drain(events: &mut tokio::sync::broadcast::Receiver<ServerEvent>) -> Vec<ServerEvent> {
    use tokio::sync::broadcast::error::TryRecvError;
    let mut seen = Vec::new();
    loop {
        match events.try_recv() {
            Ok(event) => seen.push(event),
            Err(TryRecvError::Lagged(_)) => continue,
            Err(_) => return seen,
        }
    }
}

fn is_loud(event: &ServerEvent) -> bool {
    matches!(
        event,
        ServerEvent::CameraDisconnected { .. }
            | ServerEvent::Error { .. }
            | ServerEvent::CameraReconnecting { .. }
            | ServerEvent::CameraReconnectFailed { .. }
            | ServerEvent::CaptureResumed { .. }
            | ServerEvent::CameraRecoveryCleared { .. }
    )
}

async fn phase_of(state: &Arc<AppState>, role: CameraRole) -> CameraPhase {
    state.camera_phase(role)
}

/// Back, and finished coming back: the phase turns before the install has let go of
/// the slot's recovery state.
pub(super) async fn wait_recovered(state: &Arc<AppState>, role: CameraRole) -> bool {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while tokio::time::Instant::now() < deadline {
        let phase = phase_of(state, role).await;
        let back = !matches!(phase, CameraPhase::Recovering | CameraPhase::Disconnected);
        if back && !state.slot(role).is_recovering() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}

pub(super) async fn teardown(state: &Arc<AppState>) {
    for role in CameraRole::all() {
        if let Some(camera) = state.camera_in_role(role) {
            lifecycle::finalize_disconnect(state, role, &camera.info.name, DisconnectCause::Requested).await;
        }
    }
}

// --- Identity ------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn a_serial_id_opens_the_device_wherever_it_is_listed() {
    let catalog = FakeCatalog::with(&[ARES, NEPTUNE]);
    let state = rig(&catalog);

    connect(&state, &NEPTUNE, CameraRole::Main).await;

    assert_eq!(catalog.opened(), vec!["Neptune-C II"]);
    let main = state.camera_in_role(CameraRole::Main).unwrap();
    assert_eq!(main.id, "fake_sn-NEP123");
    assert_eq!(main.index, 1);
    teardown(&state).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_serial_that_opens_as_another_camera_is_refused_and_closed() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    *catalog.impostor.lock().unwrap() = Some(ARES);

    let result = lifecycle::connect(&state, &id_of(&NEPTUNE), CameraRole::Main).await;

    assert!(
        matches!(result, Err(crate::error::ApiError::CameraIdentityMismatch { .. })),
        "got {result:?}"
    );
    assert_eq!(catalog.camera.drops.load(Ordering::SeqCst), 1, "the wrong camera is closed again");
    assert!(state.roster.is_empty());
    assert!(!state.slot(CameraRole::Main).holds_handle());
}

/// A connected camera keeps the id it was connected under. After the list reorders,
/// discovery must still recognise it rather than offer it a second time.
#[tokio::test(flavor = "multi_thread")]
async fn discovery_does_not_offer_a_connected_camera_again_after_a_reorder() {
    let catalog = FakeCatalog::with(&[NEPTUNE, ARES]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;

    catalog.set(&[ARES, NEPTUNE]);
    let listed = CameraService::list_cameras(&state).await;

    let neptunes = listed.iter().filter(|c| c.name == NEPTUNE.name).count();
    assert_eq!(neptunes, 1, "listed: {:?}", listed.iter().map(|c| (&c.id, c.connected)).collect::<Vec<_>>());
    assert!(listed.iter().any(|c| c.name == ARES.name && !c.connected));
    teardown(&state).await;
}

/// The 2026-09-07 12:40:53 incident: the guide camera drops out, the list reorders,
/// and its old position now holds the imaging camera.
#[tokio::test(flavor = "multi_thread")]
async fn the_guide_camera_comes_back_as_itself_after_the_list_reorders() {
    let catalog = FakeCatalog::with(&[NEPTUNE, ARES]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Guide).await;
    connect(&state, &ARES, CameraRole::Main).await;
    let opened_before = catalog.opened().len();

    catalog.set(&[ARES, NEPTUNE]);
    lifecycle::finalize_disconnect(&state, CameraRole::Guide, NEPTUNE.name, DisconnectCause::DeviceFault).await;

    assert!(wait_recovered(&state, CameraRole::Guide).await, "guide camera never came back");
    assert_eq!(
        catalog.opened()[opened_before..],
        ["Neptune-C II"],
        "recovery must open only the guide camera's own device"
    );
    let guide = state.camera_in_role(CameraRole::Guide).unwrap();
    assert_eq!(guide.info.name, NEPTUNE.name);
    assert_eq!(guide.index, 1);
    let main = state.camera_in_role(CameraRole::Main).unwrap();
    assert_eq!(main.info.name, ARES.name, "the imaging camera is untouched");
    assert!(state.slot(CameraRole::Main).holds_handle());
    teardown(&state).await;
}

/// Without serials the model name is all there is; the SDK device id still tells the
/// other role's body apart, so recovery never steals it.
#[tokio::test(flavor = "multi_thread")]
async fn two_bodies_of_one_model_recover_without_swapping() {
    const MAIN_BODY: FakeDevice = FakeDevice { name: "ASI120MM", serial: None, device_id: 4 };
    const GUIDE_BODY: FakeDevice = FakeDevice { name: "ASI120MM", serial: None, device_id: 7 };
    let catalog = FakeCatalog::with(&[MAIN_BODY, GUIDE_BODY]);
    let state = rig(&catalog);
    lifecycle::connect(&state, "fake_0", CameraRole::Main).await.unwrap();
    lifecycle::connect(&state, "fake_1", CameraRole::Guide).await.unwrap();

    catalog.set(&[GUIDE_BODY, MAIN_BODY]);
    lifecycle::finalize_disconnect(&state, CameraRole::Guide, GUIDE_BODY.name, DisconnectCause::DeviceFault).await;

    assert!(
        eventually(
            || !state.slot(CameraRole::Guide).is_recovering(),
            Duration::from_secs(5)
        )
        .await
    );
    let guide = state.camera_in_role(CameraRole::Guide).unwrap();
    assert_eq!(guide.info.id, GUIDE_BODY.device_id);
    assert_eq!(guide.index, 0, "found at its new position");
    assert_eq!(guide.id, "fake_1", "but kept under its own id: `fake_0` is the imaging camera's key");
    let main = state.camera_in_role(CameraRole::Main).unwrap();
    assert_eq!(main.info.id, MAIN_BODY.device_id);
    assert_eq!(state.roster.len(), 2);
    teardown(&state).await;
}

// --- Quiet recovery ------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn a_fault_suspends_the_camera_instead_of_disconnecting_it() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    let mut events = state.subscribe_events();

    catalog.set(&[]);
    lifecycle::finalize_disconnect(&state, CameraRole::Main, NEPTUNE.name, DisconnectCause::DeviceFault).await;

    assert_eq!(phase_of(&state, CameraRole::Main).await, CameraPhase::Recovering);
    assert!(state.roster.contains(&id_of(&NEPTUNE)));
    assert_eq!(state.roster.selected().as_deref(), Some(id_of(&NEPTUNE).as_str()));
    assert!(state.slot(CameraRole::Main).is_recovering());
    assert!(!state.slot(CameraRole::Main).holds_handle());
    let loud: Vec<_> = drain(&mut events).into_iter().filter(is_loud).collect();
    assert!(loud.is_empty(), "nothing to tell the observer yet: {loud:?}");
    teardown(&state).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_quick_recovery_is_invisible() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    let mut events = state.subscribe_events();

    lifecycle::finalize_disconnect(&state, CameraRole::Main, NEPTUNE.name, DisconnectCause::DeviceFault).await;

    assert!(wait_recovered(&state, CameraRole::Main).await);
    assert!(state.slot(CameraRole::Main).holds_handle());
    assert!(!state.slot(CameraRole::Main).is_recovering());
    let loud: Vec<_> = drain(&mut events).into_iter().filter(is_loud).collect();
    assert!(loud.is_empty(), "a recovery inside the notice window must stay silent: {loud:?}");
    teardown(&state).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slow_recovery_tells_the_observer_once_it_is_worth_it() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    let mut events = state.subscribe_events();

    catalog.set(&[]);
    lifecycle::finalize_disconnect(&state, CameraRole::Main, NEPTUNE.name, DisconnectCause::DeviceFault).await;
    tokio::time::sleep(reconnect::NOTICE_AFTER / 2).await;
    assert!(
        !drain(&mut events).iter().any(|e| matches!(e, ServerEvent::CameraReconnecting { .. })),
        "too early to say anything"
    );

    tokio::time::sleep(reconnect::NOTICE_AFTER).await;
    catalog.set(&[NEPTUNE]);
    assert!(wait_recovered(&state, CameraRole::Main).await);

    let seen = drain(&mut events);
    assert!(seen.iter().any(|e| matches!(e, ServerEvent::CameraReconnecting { .. })));
    assert!(!seen.iter().any(|e| matches!(e, ServerEvent::CameraDisconnected { .. })));
    // A client that missed the clear is told on its next sync.
    assert!(seen.iter().any(|e| matches!(e, ServerEvent::CameraRecoveryCleared { role: CameraRole::Main })));
    assert_eq!(state.recovery_status.get(CameraRole::Main), RecoveryStatus::None);
    teardown(&state).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn giving_up_ends_the_session_and_says_why() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    let mut events = state.subscribe_events();

    catalog.set(&[]);
    lifecycle::finalize_disconnect(&state, CameraRole::Main, NEPTUNE.name, DisconnectCause::DeviceFault).await;

    assert!(
        eventually(
            || state.roster.is_empty(),
            reconnect::TOTAL_BUDGET + Duration::from_secs(3)
        )
        .await,
        "the session should end once the budget is spent"
    );
    assert!(
        eventually(
            || !state.slot(CameraRole::Main).reconnect_in_flight.load(Ordering::SeqCst),
            Duration::from_secs(2)
        )
        .await
    );
    let seen = drain(&mut events);
    assert!(seen.iter().any(|e| matches!(e, ServerEvent::CameraDisconnected { .. })));
    assert!(seen.iter().any(|e| matches!(e, ServerEvent::CameraReconnectFailed { .. })));
    assert!(!state.slot(CameraRole::Main).is_recovering());
    assert!(
        matches!(state.recovery_status.get(CameraRole::Main), RecoveryStatus::Failed { attempts, .. } if attempts > 0),
        "the give-up is restated to a client that missed it"
    );

    catalog.set(&[NEPTUNE]);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    assert_eq!(state.recovery_status.get(CameraRole::Main), RecoveryStatus::None, "a fresh connect ends it");
    teardown(&state).await;
}

/// Twice on 2026-09-07 the observer clicked Connect while a reconnect was waiting, and
/// that cancelled it. Now the click finds the camera still there.
#[tokio::test(flavor = "multi_thread")]
async fn connecting_during_recovery_joins_it() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;

    catalog.set(&[]);
    lifecycle::finalize_disconnect(&state, CameraRole::Main, NEPTUNE.name, DisconnectCause::DeviceFault).await;
    let answer = lifecycle::connect(&state, &id_of(&NEPTUNE), CameraRole::Main).await;
    assert!(answer.is_ok(), "{answer:?}");
    assert_eq!(phase_of(&state, CameraRole::Main).await, CameraPhase::Recovering);
    assert!(state.slot(CameraRole::Main).reconnect_in_flight.load(Ordering::SeqCst));

    catalog.set(&[NEPTUNE]);
    assert!(wait_recovered(&state, CameraRole::Main).await, "the supervisor must carry on");
    teardown(&state).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn disconnecting_during_recovery_stops_it_quietly() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    let opened_before = catalog.opened().len();

    catalog.set(&[]);
    lifecycle::finalize_disconnect(&state, CameraRole::Main, NEPTUNE.name, DisconnectCause::DeviceFault).await;
    let mut events = state.subscribe_events();
    lifecycle::disconnect(&state, &id_of(&NEPTUNE), lifecycle::WarmupPolicy::WhenPossible).await.unwrap();
    catalog.set(&[NEPTUNE]);

    assert!(
        eventually(
            || !state.slot(CameraRole::Main).reconnect_in_flight.load(Ordering::SeqCst),
            Duration::from_secs(3)
        )
        .await,
        "the supervisor should stop"
    );
    assert!(state.roster.is_empty());
    assert_eq!(catalog.opened().len(), opened_before, "nothing reopened after the disconnect");
    assert!(
        !drain(&mut events).iter().any(|e| matches!(e, ServerEvent::CameraReconnectFailed { .. })),
        "the observer ended it; there is no failure to report"
    );
    assert_eq!(state.recovery_status.get(CameraRole::Main), RecoveryStatus::None);
}

/// The disconnect clears the status while the attempt it waited for can still post
/// "Reconnecting" after it; the supervisor that stops on the disconnect takes that down too.
#[tokio::test(flavor = "multi_thread")]
async fn a_reconnect_notice_posted_past_a_disconnect_goes_with_the_supervisor() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;

    catalog.set(&[]);
    lifecycle::finalize_disconnect(&state, CameraRole::Main, NEPTUNE.name, DisconnectCause::DeviceFault).await;
    lifecycle::disconnect(&state, &id_of(&NEPTUNE), lifecycle::WarmupPolicy::WhenPossible).await.unwrap();
    let late = RecoveryStatus::Reconnecting { name: NEPTUNE.name.into(), attempt: 2, of: 9, next_attempt_in_s: 1 };
    state.recovery_status.set(CameraRole::Main, late);

    assert!(
        eventually(
            || !state.slot(CameraRole::Main).reconnect_in_flight.load(Ordering::SeqCst),
            Duration::from_secs(3)
        )
        .await,
        "the supervisor should stop"
    );
    assert_eq!(state.recovery_status.get(CameraRole::Main), RecoveryStatus::None);
}

async fn start_capture_plan(state: &Arc<AppState>, device: &FakeDevice) {
    state.resume.record(SessionResumePlan {
        camera_id: id_of(device),
        settings: (*state.settings.snapshot()).clone(),
        disk_session_dir: None,
        next_frame: 1,
    });
    for _ in 0..514 {
        state.stats.frame_captured(true, true);
    }
    state.set_capture_state(CaptureState::Capturing);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_capture_is_paused_through_recovery_and_resumed_after_it() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    start_capture_plan(&state, &NEPTUNE).await;
    let mut events = state.subscribe_events();

    catalog.set(&[]);
    lifecycle::finalize_disconnect(&state, CameraRole::Main, NEPTUNE.name, DisconnectCause::DeviceFault).await;
    let paused = state.capture_state();
    // The pipeline ending after the fault must not mark the session over.
    state.end_capture_state();
    let still_paused = state.capture_state();

    catalog.set(&[NEPTUNE]);
    let resumed = eventually(
        || matches!(state.capture_state(), CaptureState::Capturing),
        Duration::from_secs(5),
    )
    .await;
    let seen = drain(&mut events);

    // Stopped before asserting: a resumed pipeline left running would hang the runtime's
    // shutdown instead of reporting the failure.
    CaptureService::stop_capture(&state).await;
    let stopped = eventually(
        || matches!(state.capture_state(), CaptureState::Idle),
        Duration::from_secs(10),
    )
    .await;
    teardown(&state).await;

    assert_eq!(paused, CaptureState::Recovering);
    assert_eq!(still_paused, CaptureState::Recovering);
    assert!(resumed, "the capture should resume on its own");
    let loud: Vec<_> = seen.iter().filter(|e| is_loud(e)).collect();
    assert!(loud.is_empty(), "a quick recovery resumes without a word: {loud:?}");
    assert!(stopped);
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_during_recovery_leaves_nothing_to_resume() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    start_capture_plan(&state, &NEPTUNE).await;

    catalog.set(&[]);
    lifecycle::finalize_disconnect(&state, CameraRole::Main, NEPTUNE.name, DisconnectCause::DeviceFault).await;
    assert!(CaptureService::stop_capture(&state).await);
    assert_eq!(state.capture_state(), CaptureState::Idle, "no pipeline left to wind down");
    assert!(!state.resume.has_plan());

    catalog.set(&[NEPTUNE]);
    assert!(wait_recovered(&state, CameraRole::Main).await, "the camera still comes back");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(state.capture_state(), CaptureState::Idle, "but the capture does not");
    teardown(&state).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_capture_cannot_start_over_a_paused_one() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    start_capture_plan(&state, &NEPTUNE).await;

    catalog.set(&[]);
    lifecycle::finalize_disconnect(&state, CameraRole::Main, NEPTUNE.name, DisconnectCause::DeviceFault).await;

    let refused = CaptureService::start_capture(&state, None).await;
    assert!(matches!(refused, Err(crate::error::ApiError::CaptureInProgress)), "{refused:?}");
    CaptureService::stop_capture(&state).await;
    teardown(&state).await;
}

/// Reopening while an abandoned call is still inside the vendor SDK is the race the
/// wait exists for; the wait must also end as soon as the call does.
#[tokio::test(flavor = "multi_thread")]
async fn the_first_attempt_waits_for_an_abandoned_call_to_return() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    let opened_before = catalog.opened().len();

    let abandoned = state.slot(CameraRole::Main).sdk_calls.begin();
    lifecycle::finalize_disconnect(&state, CameraRole::Main, NEPTUNE.name, DisconnectCause::DeviceFault).await;
    tokio::time::sleep(reconnect::ABANDONED_CALL_WAIT / 2).await;
    assert_eq!(catalog.opened().len(), opened_before, "reopened while a call was still in the SDK");

    drop(abandoned);
    assert!(wait_recovered(&state, CameraRole::Main).await);
    teardown(&state).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_recovering_guide_camera_keeps_plate_solving() {
    let catalog = FakeCatalog::with(&[NEPTUNE, ARES]);
    let state = rig(&catalog);
    connect(&state, &ARES, CameraRole::Main).await;
    connect(&state, &NEPTUNE, CameraRole::Guide).await;
    assert!(eventually(|| state.guide_loop_running(), Duration::from_secs(3)).await);

    catalog.set(&[ARES]);
    lifecycle::finalize_disconnect(&state, CameraRole::Guide, NEPTUNE.name, DisconnectCause::DeviceFault).await;

    assert!(!state.guide_loop_running());
    assert!(
        state.guide_holds_solving(),
        "the imaging camera must not take solving over against the guide scope's optics"
    );
    teardown(&state).await;
    assert!(!state.guide_holds_solving(), "a disconnect hands it back");
}

// --- Review of 0d4e075: races and stranded recoveries ---------------------------------

/// `reopen_for_recovery` checks the camera is still being recovered before it opens the
/// device, never after, and `disconnect` does not take the connect lock. An observer's
/// Disconnect that lands while the open is inside the SDK is undone when it returns.
#[tokio::test(flavor = "multi_thread")]
async fn a_disconnect_during_a_reopen_is_not_undone() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    let opens_before = catalog.open_calls.load(Ordering::SeqCst);
    catalog.hold(Some(&NEPTUNE));

    lifecycle::finalize_disconnect(&state, CameraRole::Main, NEPTUNE.name, DisconnectCause::DeviceFault).await;
    assert!(
        eventually(|| catalog.open_calls.load(Ordering::SeqCst) > opens_before, Duration::from_secs(3)).await,
        "the supervisor never started reopening"
    );
    lifecycle::disconnect(&state, &id_of(&NEPTUNE), lifecycle::WarmupPolicy::WhenPossible).await.unwrap();
    catalog.hold(None);

    assert!(
        eventually(
            || !state.slot(CameraRole::Main).reconnect_in_flight.load(Ordering::SeqCst),
            Duration::from_secs(3)
        )
        .await
    );
    let still_registered = state.roster.len();
    let holds_handle = state.slot(CameraRole::Main).holds_handle();
    teardown(&state).await;
    assert_eq!(still_registered, 0, "the observer disconnected this camera; recovery brought it back");
    assert!(!holds_handle, "a disconnected camera's device was left open");
}

/// Phase is keyed by model name, and `is_recovering` reads it. With two bodies of one
/// model, the imaging camera starting and ending a capture rewrites the phase the
/// recovering guide camera is recognised by, the supervisor walks away, and the guide
/// slot stays `recovering` — holding plate solving — with nobody to bring it back.
#[tokio::test(flavor = "multi_thread")]
async fn a_twin_imaging_camera_does_not_strand_the_guide_recovery() {
    const MAIN_BODY: FakeDevice = FakeDevice { name: "ASI120MM", serial: None, device_id: 4 };
    const GUIDE_BODY: FakeDevice = FakeDevice { name: "ASI120MM", serial: None, device_id: 7 };
    let catalog = FakeCatalog::with(&[MAIN_BODY, GUIDE_BODY]);
    let state = rig(&catalog);
    lifecycle::connect(&state, "fake_0", CameraRole::Main).await.unwrap();
    lifecycle::connect(&state, "fake_1", CameraRole::Guide).await.unwrap();

    catalog.set(&[MAIN_BODY]);
    lifecycle::finalize_disconnect(&state, CameraRole::Guide, GUIDE_BODY.name, DisconnectCause::DeviceFault).await;
    let camera = lifecycle::take_for_capture(&state, CameraRole::Main, MAIN_BODY.name).await.unwrap();
    lifecycle::return_from_capture(&state, CameraRole::Main, MAIN_BODY.name, Some(camera)).await;
    catalog.set(&[MAIN_BODY, GUIDE_BODY]);

    let back = eventually(|| state.guide_loop_running(), Duration::from_secs(5)).await;
    let stranded = state.slot(CameraRole::Guide).is_recovering()
        && !state.slot(CameraRole::Guide).reconnect_in_flight.load(Ordering::SeqCst);
    teardown(&state).await;
    assert!(!stranded, "guide slot left recovering with no supervisor");
    assert!(back, "the guide camera was plugged back in but never reopened");
}

/// `suspend` starts a supervisor through `reconnect::spawn`, which refuses while the
/// previous supervisor is still in flight — finishing a resume, say. A device that fails
/// again inside that window must still get one when the previous supervisor ends; the old
/// flag left it suspended with nobody recovering it.
#[tokio::test(flavor = "multi_thread")]
async fn a_fault_while_the_previous_supervisor_winds_down_is_still_recovered() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;

    // The previous supervisor has reinstalled the camera but its task has not ended.
    state.slot(CameraRole::Main).reconnect_in_flight.store(true, Ordering::SeqCst);
    lifecycle::finalize_disconnect(&state, CameraRole::Main, NEPTUNE.name, DisconnectCause::DeviceFault).await;
    assert_eq!(state.slot(CameraRole::Main).recovery(), Recovery::Suspended);
    // ... and now it ends.
    reconnect::release_flight(&state, CameraRole::Main).await;

    let back = wait_recovered(&state, CameraRole::Main).await;
    teardown(&state).await;
    assert!(back, "suspended with no supervisor: the camera stays Recovering forever");
}

/// A reopened camera that fails again straight away — here the guide loop's first
/// exposure after the reinstall — belongs to whichever path the timing picks: deferred
/// mid-install, orphaned as the supervisor ends, or a fresh suspension. Every one of them
/// must end with the camera back once the device is.
#[tokio::test(flavor = "multi_thread")]
async fn a_camera_that_fails_again_right_after_its_reinstall_still_comes_back() {
    let catalog = FakeCatalog::with(&[NEPTUNE, ARES]);
    let state = rig(&catalog);
    connect(&state, &ARES, CameraRole::Main).await;
    connect(&state, &NEPTUNE, CameraRole::Guide).await;
    assert!(eventually(|| state.guide_loop_running(), Duration::from_secs(3)).await);

    // Two losses in a row: the running loop's exposure, then the reopened loop's first.
    catalog.camera.lost.store(2, Ordering::SeqCst);
    assert!(
        eventually(|| catalog.camera.lost.load(Ordering::SeqCst) == 0, Duration::from_secs(5)).await,
        "both losses should have been reported"
    );

    let back = eventually(
        || state.guide_loop_running() && !state.slot(CameraRole::Guide).is_recovering(),
        Duration::from_secs(5),
    )
    .await;
    let stranded = state.slot(CameraRole::Guide).is_recovering()
        && !state.slot(CameraRole::Guide).reconnect_in_flight.load(Ordering::SeqCst);
    teardown(&state).await;
    assert!(!stranded, "guide slot left recovering with no supervisor");
    assert!(back, "the guide camera never came back after failing twice");
}

/// The manual promises that a lost frame costs that frame. The first frame of a capture
/// is taken outside the stall ladder, so one stall there ends the session with an error
/// — and after a reopen, the first frame is the one most likely to be slow.
#[tokio::test(flavor = "multi_thread")]
async fn a_stalled_first_frame_does_not_end_the_capture() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    let mut events = state.subscribe_events();
    catalog.camera.stalls.store(1, Ordering::SeqCst);

    CaptureService::start_capture(&state, None).await.unwrap();
    let capturing = eventually(
        || {
            state.stats.delivered() >= 2
                && matches!(state.capture_state(), CaptureState::Capturing)
        },
        Duration::from_secs(5),
    )
    .await;
    let errors: Vec<_> = drain(&mut events)
        .into_iter()
        .filter(|e| matches!(e, ServerEvent::Error { .. }))
        .collect();

    CaptureService::stop_capture(&state).await;
    eventually(
        || matches!(state.capture_state(), CaptureState::Idle),
        Duration::from_secs(10),
    )
    .await;
    teardown(&state).await;
    assert!(capturing, "one stalled probe frame ended the capture");
    assert!(errors.is_empty(), "a restartable stall is not worth an error: {errors:?}");
}

/// The resume plan is cleared only by Stop and by a recovery that ends the session. A
/// capture that ends on its own — here its first frame fails outright — leaves it
/// behind, and the next quiet recovery of the now-idle camera starts that capture again
/// without the observer asking, into the old raw folder and on the old stack.
#[tokio::test(flavor = "multi_thread")]
async fn a_capture_that_ended_on_its_own_is_not_resumed_by_a_later_recovery() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    catalog.camera.failures.store(1, Ordering::SeqCst);

    CaptureService::start_capture(&state, None).await.unwrap();
    assert!(
        eventually(
            || matches!(state.capture_state(), CaptureState::Idle),
            Duration::from_secs(5)
        )
        .await,
        "the failed first frame should have ended the capture"
    );

    assert!(!state.resume.has_plan(), "an ended capture kept its resume plan");
    assert!(
        !state.resume.has_stack(),
        "an ended capture kept its parked stack"
    );

    lifecycle::finalize_disconnect(&state, CameraRole::Main, NEPTUNE.name, DisconnectCause::DeviceFault).await;
    assert!(wait_recovered(&state, CameraRole::Main).await);
    let restarted = eventually(
        || !matches!(state.capture_state(), CaptureState::Idle),
        Duration::from_millis(500),
    )
    .await;

    CaptureService::stop_capture(&state).await;
    eventually(
        || matches!(state.capture_state(), CaptureState::Idle),
        Duration::from_secs(10),
    )
    .await;
    teardown(&state).await;
    assert!(!restarted, "recovery restarted a capture that had already ended");
}

/// A fault on the reopened handle *while it is being installed* read as a duplicate of the
/// fault being recovered and was dropped, so the install finished over the handle that had
/// just failed. It must send recovery round again instead.
#[tokio::test(flavor = "multi_thread")]
async fn a_fault_during_the_reinstall_is_recovered_not_swallowed() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    let opened_before = catalog.opened().len();

    let fired = Arc::new(AtomicBool::new(false));
    {
        let (state, fired, rt) = (Arc::clone(&state), Arc::clone(&fired), tokio::runtime::Handle::current());
        *catalog.camera.on_dew_heater.lock().unwrap() = Some(Box::new(move || {
            // Reported from another thread, the way the new monitor or guide loop would.
            std::thread::spawn(move || {
                rt.block_on(lifecycle::finalize_disconnect(
                    &state,
                    CameraRole::Main,
                    NEPTUNE.name,
                    DisconnectCause::DeviceFault,
                ));
                fired.store(true, Ordering::SeqCst);
            })
            .join()
            .unwrap();
        }));
    }
    lifecycle::finalize_disconnect(&state, CameraRole::Main, NEPTUNE.name, DisconnectCause::DeviceFault).await;

    let back = wait_recovered(&state, CameraRole::Main).await;
    let reopened = catalog.opened().len() - opened_before;
    teardown(&state).await;
    assert!(fired.load(Ordering::SeqCst), "the fault never landed mid-install");
    assert!(back, "the camera never came back");
    assert_eq!(reopened, 2, "the handle that failed mid-install was kept instead of reopened");
}

/// A dying loop can report its camera lost after the observer has already replaced that
/// camera. The report named the old camera, but the teardown took the new one's handle.
#[tokio::test(flavor = "multi_thread")]
async fn a_late_fault_for_a_replaced_camera_leaves_the_replacement_alone() {
    let catalog = FakeCatalog::with(&[NEPTUNE, ARES]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    lifecycle::disconnect(&state, &id_of(&NEPTUNE), lifecycle::WarmupPolicy::WhenPossible).await.unwrap();
    connect(&state, &ARES, CameraRole::Main).await;

    lifecycle::finalize_disconnect(&state, CameraRole::Main, NEPTUNE.name, DisconnectCause::DeviceFault).await;

    let main = state.camera_in_role(CameraRole::Main).map(|c| c.info.name);
    let holds_handle = state.slot(CameraRole::Main).holds_handle();
    let phase = phase_of(&state, CameraRole::Main).await;
    teardown(&state).await;
    assert_eq!(main.as_deref(), Some(ARES.name));
    assert!(holds_handle, "the replacement camera's handle was closed");
    assert_ne!(phase, CameraPhase::Recovering);
}

/// A recovering slot refuses the guide loop's hand-back and closes the handle, so "the
/// slot holds a handle again" never comes true. `stop` still has to wait for the loop to
/// be gone — it used to return at once, with the loop still exposing on the handle.
#[tokio::test(flavor = "multi_thread")]
async fn stopping_the_guide_loop_of_a_recovering_slot_waits_for_the_loop() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Guide).await;
    assert!(eventually(|| state.guide_loop_running(), Duration::from_secs(3)).await);
    let released_before = catalog.camera.drops.load(Ordering::SeqCst);

    assert_eq!(state.slot(CameraRole::Guide).begin_suspend(), crate::state::SuspendVerdict::Suspended);
    let started = std::time::Instant::now();
    crate::capture::guide_task::stop(&state).await;
    let waited = started.elapsed();
    let released = catalog.camera.drops.load(Ordering::SeqCst) - released_before;

    teardown(&state).await;
    assert_eq!(released, 1, "stop returned while the loop still held its handle");
    assert!(waited < Duration::from_secs(2), "stop sat out its whole budget: {waited:?}");
}

/// Past `STALL_ESCALATION` stalls the first frame is a fault like any other: the capture
/// pauses for recovery, comes back, and resumes — without an error on the way.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_frame_that_never_comes_hands_the_capture_to_recovery() {
    use crate::capture::stall::STALL_ESCALATION;

    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    let mut events = state.subscribe_events();
    catalog.camera.stalls.store(STALL_ESCALATION as usize, Ordering::SeqCst);

    CaptureService::start_capture(&state, None).await.unwrap();
    let resumed = eventually(
        || {
            state.stats.delivered() >= 2
                && matches!(state.capture_state(), CaptureState::Capturing)
        },
        Duration::from_secs(5),
    )
    .await;
    let seen = drain(&mut events);
    let paused = seen.iter().any(|e| {
        matches!(e, ServerEvent::StateChanged { state: crate::events::CaptureStateDto::Recovering })
    });
    let errors: Vec<_> = seen.iter().filter(|e| matches!(e, ServerEvent::Error { .. })).collect();

    CaptureService::stop_capture(&state).await;
    eventually(
        || matches!(state.capture_state(), CaptureState::Idle),
        Duration::from_secs(10),
    )
    .await;
    teardown(&state).await;
    assert!(paused, "an unending first frame should pause the capture for recovery");
    assert!(resumed, "the capture should resume once the camera is back");
    assert!(errors.is_empty(), "recovery decides what the observer hears: {errors:?}");
}

/// A vendor open that never returns held the connect lock for good: every Connect hung
/// and the recovery budget never ran out. And since a late open takes the device lease,
/// nothing may open the device again until it has returned.
#[tokio::test(flavor = "multi_thread")]
async fn a_hung_reopen_neither_blocks_connect_nor_is_opened_past() {
    let catalog = FakeCatalog::with(&[NEPTUNE, ARES]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    let opens_before = catalog.open_calls.load(Ordering::SeqCst);
    catalog.hold(Some(&NEPTUNE));

    lifecycle::finalize_disconnect(&state, CameraRole::Main, NEPTUNE.name, DisconnectCause::DeviceFault).await;
    assert!(eventually(|| catalog.open_calls.load(Ordering::SeqCst) > opens_before, Duration::from_secs(3)).await);

    let other = tokio::time::timeout(
        reconnect::OPEN_TIMEOUT + Duration::from_secs(1),
        lifecycle::connect(&state, &id_of(&ARES), CameraRole::Guide),
    )
    .await;
    // Several retries' worth of time with the first open still hung: only ARES's own
    // connect may have reached the SDK besides it.
    tokio::time::sleep(reconnect::OPEN_TIMEOUT * 2).await;
    let opens_while_hung = catalog.open_calls.load(Ordering::SeqCst) - opens_before;
    catalog.hold(None);
    let connected_other = matches!(other, Ok(Ok(_)));

    let back = wait_recovered(&state, CameraRole::Main).await;
    teardown(&state).await;

    assert!(connected_other, "connecting another camera waited on a hung reopen: {other:?}");
    assert!(back, "recovery should carry on once the open returns");
    assert_eq!(opens_while_hung, 2, "reopened past a pending open");
}

/// Disconnect waits for a reopen that is inside the SDK. When that open then succeeds,
/// the camera is back — and the Disconnect still has to disconnect it.
#[tokio::test(flavor = "multi_thread")]
async fn a_disconnect_waiting_on_a_successful_reopen_still_disconnects() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    let opens_before = catalog.open_calls.load(Ordering::SeqCst);
    catalog.hold(Some(&NEPTUNE));

    lifecycle::finalize_disconnect(&state, CameraRole::Main, NEPTUNE.name, DisconnectCause::DeviceFault).await;
    assert!(eventually(|| catalog.open_calls.load(Ordering::SeqCst) > opens_before, Duration::from_secs(3)).await);
    let disconnect = tokio::spawn({
        let state = Arc::clone(&state);
        async move { lifecycle::disconnect(&state, &id_of(&NEPTUNE), lifecycle::WarmupPolicy::WhenPossible).await }
    });
    tokio::time::sleep(reconnect::OPEN_TIMEOUT / 4).await;
    catalog.hold(None);

    let answer = disconnect.await.unwrap();
    assert!(
        eventually(
            || !state.slot(CameraRole::Main).reconnect_in_flight.load(Ordering::SeqCst),
            Duration::from_secs(3)
        )
        .await
    );
    let registered = state.roster.len();
    let holds_handle = state.slot(CameraRole::Main).holds_handle();
    teardown(&state).await;
    assert!(answer.is_ok(), "{answer:?}");
    assert_eq!(registered, 0, "the reopened camera outlived the disconnect");
    assert!(!holds_handle);
}

// --- Review of bb229a5 ---------------------------------------------------------------

/// `OPEN_TIMEOUT` bounds the open and the probe, but the install that follows still
/// calls the vendor SDK — status, cooler, dew heater — inline, under the connect lock. A
/// device that answers the probe and then hangs holds every Connect, exactly as a hung
/// open used to.
#[tokio::test(flavor = "multi_thread")]
async fn a_hung_vendor_call_during_the_reinstall_does_not_block_connect() {
    let catalog = FakeCatalog::with(&[NEPTUNE, ARES]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;

    let (entered, release) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    {
        let (entered, release) = (Arc::clone(&entered), Arc::clone(&release));
        *catalog.camera.on_dew_heater.lock().unwrap() = Some(Box::new(move || {
            entered.store(true, Ordering::SeqCst);
            let deadline = std::time::Instant::now() + Duration::from_secs(10);
            while !release.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
        }));
    }
    lifecycle::finalize_disconnect(&state, CameraRole::Main, NEPTUNE.name, DisconnectCause::DeviceFault).await;
    assert!(
        eventually(|| entered.load(Ordering::SeqCst), Duration::from_secs(3)).await,
        "the reinstall never reached its vendor calls"
    );

    let other = tokio::time::timeout(
        reconnect::OPEN_TIMEOUT + Duration::from_secs(1),
        lifecycle::connect(&state, &id_of(&ARES), CameraRole::Guide),
    )
    .await;
    release.store(true, Ordering::SeqCst);

    wait_recovered(&state, CameraRole::Main).await;
    teardown(&state).await;
    assert!(matches!(other, Ok(Ok(_))), "connecting another camera waited on a hung reinstall: {other:?}");
}

const MAIN_BODY: FakeDevice = FakeDevice { name: "ASI294MC", serial: None, device_id: 0 };
const FREE_BODY: FakeDevice = FakeDevice { name: "ASI120MM", serial: None, device_id: 1 };

/// Two bodies without serials, the ZWO case. A reset device comes back with a new SDK id,
/// which sorts it after the free camera; the recovered entry keeps its old index id.
async fn recover_imaging_camera_past_a_free_one(catalog: &Arc<FakeCatalog>, state: &Arc<AppState>) {
    const MAIN_REENUMERATED: FakeDevice = FakeDevice { name: "ASI294MC", serial: None, device_id: 2 };
    lifecycle::connect(state, "fake_0", CameraRole::Main).await.unwrap();

    catalog.set(&[FREE_BODY, MAIN_REENUMERATED]);
    lifecycle::finalize_disconnect(state, CameraRole::Main, MAIN_BODY.name, DisconnectCause::DeviceFault).await;
    assert!(wait_recovered(state, CameraRole::Main).await, "the imaging camera never came back");
    let main = state.camera_in_role(CameraRole::Main).unwrap();
    assert_eq!((main.id.as_str(), main.index), ("fake_0", 1), "precondition: kept its id, moved its index");
}

/// Discovery matches serial-less cameras by id string. After the move above, `fake_0`
/// names the free camera's position and `fake_1` the imaging camera's, so the free camera
/// is hidden as "connected" and the imaging camera is offered for connecting.
#[tokio::test(flavor = "multi_thread")]
async fn discovery_after_a_serialless_camera_moved_offers_the_free_camera_not_the_connected_one() {
    let catalog = FakeCatalog::with(&[MAIN_BODY, FREE_BODY]);
    let state = rig(&catalog);
    recover_imaging_camera_past_a_free_one(&catalog, &state).await;

    let listed = CameraService::list_cameras(&state).await;
    let offered: Vec<_> = listed.iter().filter(|c| !c.connected).map(|c| (c.id.clone(), c.name.clone())).collect();
    teardown(&state).await;

    assert!(
        offered.iter().any(|(_, name)| name == FREE_BODY.name),
        "the free camera is hidden: offered {offered:?}"
    );
    assert!(
        !offered.iter().any(|(_, name)| name == MAIN_BODY.name),
        "the connected imaging camera is offered again: {offered:?}"
    );
}

/// What discovery offers is what the observer clicks: connecting it as the guide camera
/// must not open the device the imaging camera is capturing with.
#[tokio::test(flavor = "multi_thread")]
async fn connecting_the_offered_position_never_opens_the_other_roles_device() {
    let catalog = FakeCatalog::with(&[MAIN_BODY, FREE_BODY]);
    let state = rig(&catalog);
    recover_imaging_camera_past_a_free_one(&catalog, &state).await;
    let main_device = state.camera_in_role(CameraRole::Main).unwrap().info.id;

    let result = lifecycle::connect(&state, "fake_1", CameraRole::Guide).await;
    let guide_device = state.camera_in_role(CameraRole::Guide).map(|c| c.info.id);
    teardown(&state).await;

    assert_ne!(
        guide_device,
        Some(main_device),
        "one device installed in both roles (connect returned {result:?})"
    );
}

/// `resume_capture_if_planned` checks the slot once, then resumes. A reopened camera that
/// fails again in between is suspended over a capture already told to start: its
/// pipeline finds no handle and ends the session — plan and parked stack with it — so the
/// recovery that follows brings back a camera with nothing to resume.
#[tokio::test(flavor = "multi_thread")]
async fn a_resume_that_races_a_new_fault_leaves_the_capture_paused() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    start_capture_plan(&state, &NEPTUNE).await;

    // The supervisor has reinstalled the camera and passed its check; the new fault's own
    // supervisor is refused while it is still in flight.
    state.slot(CameraRole::Main).reconnect_in_flight.store(true, Ordering::SeqCst);
    lifecycle::finalize_disconnect(&state, CameraRole::Main, NEPTUNE.name, DisconnectCause::DeviceFault).await;
    let plan = state.resume.plan().expect("a paused capture has a plan");
    let mut events = state.subscribe_events();

    // ... and now makes the resume call it had already decided on.
    CaptureService::resume_capture(&state, &plan).await.unwrap();
    let settled = eventually(
        || {
            state.slot(CameraRole::Main).is_recovering()
                && matches!(state.capture_state(), CaptureState::Idle | CaptureState::Recovering)
        },
        Duration::from_secs(6),
    )
    .await;
    let after = state.capture_state();
    let plan_kept = state.resume.has_plan();

    reconnect::release_flight(&state, CameraRole::Main).await;
    wait_recovered(&state, CameraRole::Main).await;
    let resumed = eventually(
        || matches!(state.capture_state(), CaptureState::Capturing),
        Duration::from_secs(3),
    )
    .await;
    let errors: Vec<_> = drain(&mut events)
        .into_iter()
        .filter(|e| matches!(e, ServerEvent::Error { .. }))
        .collect();

    CaptureService::stop_capture(&state).await;
    eventually(
        || matches!(state.capture_state(), CaptureState::Idle),
        Duration::from_secs(10),
    )
    .await;
    teardown(&state).await;

    assert!(settled, "the resumed pipeline never gave up on the missing handle");
    assert_eq!(after, CaptureState::Recovering, "the paused capture was ended");
    assert!(plan_kept, "the resume plan was discarded");
    assert!(resumed, "the capture did not resume once the camera was back");
    assert!(errors.is_empty(), "recovery decides what the observer hears: {errors:?}");
}

fn saved_frame_numbers(dir: &std::path::Path) -> Vec<u64> {
    let mut numbers: Vec<u64> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(|entry| {
                    let name = entry.ok()?.file_name().into_string().ok()?;
                    name.strip_prefix("frame_")?.strip_suffix(".fits")?.parse().ok()
                })
                .collect()
        })
        .unwrap_or_default();
    numbers.sort_unstable();
    numbers
}

/// The guide loop parks `next_frame` with its raw folder because the writer names files
/// `frame_{:06}.fits`. The imaging camera's resumed pipeline rejoins its folder the same
/// way but numbers from 1 again, and the FITS writer deletes an existing file before it
/// writes — every quiet recovery overwrites the subs the session started with.
#[tokio::test(flavor = "multi_thread")]
async fn a_resumed_capture_appends_to_the_raw_folder_it_rejoined() {
    use crate::state::RawFrameSaving;

    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig_with_disk_writer(&catalog);
    state.settings.update(|s| {
        s.raw_frame_saving = RawFrameSaving { live_view: true, wanderer: true, stacking: true, guide: false }
    });
    connect(&state, &NEPTUNE, CameraRole::Main).await;

    CaptureService::start_capture(&state, None).await.unwrap();
    let dir = {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(dir) = state.disk_writer.session_dir() {
                if saved_frame_numbers(&dir).len() >= 3 {
                    break dir;
                }
            }
            assert!(tokio::time::Instant::now() < deadline, "no raw frames were saved");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let first = dir.join("frame_000001.fits");
    let first_written = std::fs::metadata(&first).and_then(|m| m.modified()).unwrap();
    let before = state.stats.delivered();

    catalog.camera.lost.store(1, Ordering::SeqCst);
    let resumed = eventually(
        || {
            state.stats.delivered() >= before + 5
                && matches!(state.capture_state(), CaptureState::Capturing)
        },
        Duration::from_secs(8),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await;

    CaptureService::stop_capture(&state).await;
    eventually(
        || matches!(state.capture_state(), CaptureState::Idle),
        Duration::from_secs(10),
    )
    .await;
    teardown(&state).await;
    let rewritten = std::fs::metadata(&first).and_then(|m| m.modified()).unwrap() != first_written;
    let saved = saved_frame_numbers(&dir);
    let _ = std::fs::remove_dir_all(&dir);

    assert!(resumed, "the capture never resumed after the device loss");
    assert!(!rewritten, "frame_000001.fits was overwritten by the resumed run; saved {saved:?}");
}

/// The 2026-09-20 field settings end to end: guide subs and the stack saved, raw main
/// subs not. Each Live view run, and a switch to Stacking stopped before its first sub,
/// left an empty folder under `raw/` — 25 that night. In debug mode, where the guide
/// switch still holds the writer on with the imaging camera saving nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_capture_that_saves_no_raw_frame_leaves_raw_empty() {
    use crate::state::RawFrameSaving;

    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = debug_rig_with_disk_writer(&catalog);
    state.settings.update(|s| {
        s.stacking = false;
        s.save_stacked_image = true;
        s.raw_frame_saving = RawFrameSaving { live_view: false, wanderer: false, stacking: true, guide: true }
    });
    let raw = state.disk_writer.raw_dir();
    connect(&state, &NEPTUNE, CameraRole::Main).await;

    for _ in 0..2 {
        CaptureService::start_capture(&state, None).await.unwrap();
        let before = state.stats.delivered();
        assert!(eventually(|| state.stats.delivered() >= before + 3, Duration::from_secs(5)).await);
        CaptureService::stop_capture(&state).await;
        assert!(eventually(|| matches!(state.capture_state(), CaptureState::Idle), Duration::from_secs(10)).await);
    }

    // A switch to Stacking mid-capture, stopped before a sub could be saved.
    CaptureService::start_capture(&state, None).await.unwrap();
    assert!(eventually(|| matches!(state.capture_state(), CaptureState::Capturing), Duration::from_secs(5)).await);
    let stacking = state.settings.update(|s| {
        s.stacking = true;
        s.clone()
    });
    crate::capture::storage::sync_disk_session(&state, &stacking, true).await;
    let named = state.disk_writer.session_dir();
    CaptureService::stop_capture(&state).await;
    assert!(eventually(|| matches!(state.capture_state(), CaptureState::Idle), Duration::from_secs(10)).await);
    teardown(&state).await;

    // The roll can race a sub in before the Stop; that folder holds it and is fine.
    let empty: Vec<_> = std::fs::read_dir(&raw)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|dir| std::fs::read_dir(dir).is_ok_and(|mut d| d.next().is_none()))
                .collect()
        })
        .unwrap_or_default();
    let _ = std::fs::remove_dir_all(&raw);
    assert!(named.is_some(), "Stacking with raw saving on opened no session");
    assert!(empty.is_empty(), "raw/ holds empty folders: {empty:?}");
}

/// 2026-10-16: the Orange Pi lost power seconds after a Stop and kept a 0-byte stack and
/// three 0-byte subs, all written "successfully" into the OS's cache. A Stop now says the
/// files are on the device — counting every one the session saved — before the capture
/// reads Idle, which is when an observer reaches for the power switch.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_says_the_saved_files_are_on_disk_before_the_capture_reads_idle() {
    use crate::state::{RawFrameSaving, StorageSyncState};

    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig_with_disk_writer(&catalog);
    state.settings.update(|s| {
        s.raw_frame_saving = RawFrameSaving { live_view: true, wanderer: true, stacking: true, guide: false }
    });
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    let mut events = state.subscribe_events();

    CaptureService::start_capture(&state, None).await.unwrap();
    assert!(eventually(|| state.stats.delivered() >= 3, Duration::from_secs(5)).await);
    let dir = state.disk_writer.session_dir().unwrap();
    CaptureService::stop_capture(&state).await;
    assert!(eventually(|| matches!(state.capture_state(), CaptureState::Idle), Duration::from_secs(10)).await);
    let seen = drain(&mut events);
    let synced = state.storage_sync.status(CameraRole::Main);

    // The next capture's files are not covered by the last one's verdict.
    CaptureService::start_capture(&state, None).await.unwrap();
    assert!(eventually(|| matches!(state.capture_state(), CaptureState::Capturing), Duration::from_secs(5)).await);
    let while_capturing = state.storage_sync.status(CameraRole::Main).state;
    CaptureService::stop_capture(&state).await;
    assert!(eventually(|| matches!(state.capture_state(), CaptureState::Idle), Duration::from_secs(10)).await);
    teardown(&state).await;
    let saved: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
    let empty: Vec<_> = saved.iter().filter(|path| std::fs::metadata(path).unwrap().len() == 0).collect();
    let _ = std::fs::remove_dir_all(state.disk_writer.raw_dir());

    let position = |wanted: &dyn Fn(&ServerEvent) -> bool| seen.iter().position(wanted);
    let syncing = position(&|e| matches!(e, ServerEvent::StorageSync { role: CameraRole::Main, state: StorageSyncState::Syncing, .. }));
    let on_disk = position(&|e| matches!(e, ServerEvent::StorageSync { role: CameraRole::Main, state: StorageSyncState::Synced, .. }));
    let idle = position(&|e| matches!(e, ServerEvent::StateChanged { state: crate::events::CaptureStateDto::Idle }));
    assert!(syncing.is_some() && syncing < on_disk, "no sync announced before its outcome: {seen:?}");
    assert!(on_disk.is_some() && on_disk < idle, "Idle came before the files were on disk: {seen:?}");
    assert_eq!(synced.state, StorageSyncState::Synced);
    assert!(synced.files >= 3, "only {} files synced", synced.files);
    assert_eq!(synced.files, saved.len(), "the sync missed some of {saved:?}");
    assert!(empty.is_empty(), "empty files: {empty:?}");
    assert_eq!(while_capturing, StorageSyncState::Idle, "a running capture was still called safe");
}

/// The first verdict `role`'s sync announces — `(state, files)` — waiting up to 10 s. Read
/// from the events, not the status: after a fault the reopened camera resets it at once.
async fn storage_verdict(
    events: &mut tokio::sync::broadcast::Receiver<ServerEvent>,
    role: CameraRole,
) -> Option<(crate::state::StorageSyncState, usize)> {
    use crate::state::StorageSyncState;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while tokio::time::Instant::now() < deadline {
        let verdict = drain(events).into_iter().find_map(|event| match event {
            ServerEvent::StorageSync { role: r, state, files, .. }
                if r == role && matches!(state, StorageSyncState::Synced | StorageSyncState::Failed) =>
            {
                Some((state, files))
            }
            _ => None,
        });
        if verdict.is_some() {
            return verdict;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    None
}

fn files_and_empties(dir: &std::path::Path) -> (usize, Vec<std::path::PathBuf>) {
    let saved: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    let empty = saved.iter().filter(|path| std::fs::metadata(path).unwrap().len() == 0).cloned().collect();
    (saved.len(), empty)
}

/// Disconnect stops a running capture before closing its camera; the frames that capture
/// saved are synced on the way out, as a Stop's are — the cable is the next thing pulled.
#[tokio::test(flavor = "multi_thread")]
async fn disconnecting_the_imaging_camera_mid_capture_syncs_what_it_saved() {
    use crate::state::{RawFrameSaving, StorageSyncState};

    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig_with_disk_writer(&catalog);
    state.settings.update(|s| {
        s.raw_frame_saving = RawFrameSaving { live_view: true, wanderer: true, stacking: true, guide: false }
    });
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    let mut events = state.subscribe_events();
    CaptureService::start_capture(&state, None).await.unwrap();
    assert!(eventually(|| state.stats.delivered() >= 3, Duration::from_secs(5)).await);
    let dir = state.disk_writer.session_dir().unwrap();

    lifecycle::disconnect(&state, &id_of(&NEPTUNE), lifecycle::WarmupPolicy::Skip).await.unwrap();
    let verdict = storage_verdict(&mut events, CameraRole::Main).await;
    let (saved, empty) = files_and_empties(&dir);
    let _ = std::fs::remove_dir_all(state.disk_writer.raw_dir());

    assert!(state.camera_in_role(CameraRole::Main).is_none(), "the camera stayed connected");
    assert!(saved >= 3, "only {saved} frames were saved");
    assert_eq!(verdict, Some((StorageSyncState::Synced, saved)), "the disconnect did not sync every saved frame");
    assert!(empty.is_empty(), "empty files: {empty:?}");
}

/// The guide loop syncs its own frames whichever way it ends: a disconnect, and a device
/// loss that recovery reopens — the reopened loop then writes on into the same folder.
#[tokio::test(flavor = "multi_thread")]
async fn the_guide_camera_syncs_its_frames_on_a_disconnect_and_on_a_device_loss() {
    use crate::state::StorageSyncState;

    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = debug_rig_with_disk_writer(&catalog);
    state.settings.update(|s| s.raw_frame_saving.guide = true);
    let mut events = state.subscribe_events();
    connect(&state, &NEPTUNE, CameraRole::Guide).await;
    let guide_dir = || state.slot(CameraRole::Guide).raw_session().map(|r| r.dir);
    let saved_by_guide = || guide_dir().map_or(0, |dir| files_and_empties(&dir).0);
    assert!(eventually(|| saved_by_guide() >= 2, Duration::from_secs(5)).await, "the guide saved no frames");
    let dir = guide_dir().unwrap();

    let before_loss = saved_by_guide();
    // Recovery reopens the camera while the lost loop's sync is still out, and a restart
    // that overtakes a sync drops its verdict by design (`StorageSync`). Under disk load
    // that fsync took 0.4-0.6 s and lost the race, so the reopen's install waits for it.
    let syncing = Arc::clone(&state);
    *catalog.camera.on_dew_heater.lock().unwrap() = Some(Box::new(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let done = || {
            let verdict = syncing.storage_sync.status(CameraRole::Guide).state;
            matches!(verdict, StorageSyncState::Synced | StorageSyncState::Failed)
        };
        while !done() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
    }));
    drain(&mut events);
    catalog.camera.lost.store(1, Ordering::SeqCst);
    let after_loss = storage_verdict(&mut events, CameraRole::Guide).await;
    assert!(wait_recovered(&state, CameraRole::Guide).await, "the guide camera never came back");
    assert!(eventually(|| saved_by_guide() > before_loss, Duration::from_secs(5)).await);

    drain(&mut events);
    lifecycle::disconnect(&state, &id_of(&NEPTUNE), lifecycle::WarmupPolicy::Skip).await.unwrap();
    let after_disconnect = storage_verdict(&mut events, CameraRole::Guide).await;
    let (saved, empty) = files_and_empties(&dir);
    teardown(&state).await;
    let _ = std::fs::remove_dir_all(state.disk_writer.raw_dir());

    let (state_after_loss, synced_after_loss) = after_loss.expect("a device loss synced nothing");
    assert_eq!(state_after_loss, StorageSyncState::Synced);
    assert!(synced_after_loss >= before_loss, "{synced_after_loss} synced of {before_loss} saved");
    // The reopened loop's frames only: the ones before the loss were synced already.
    let (state_after_disconnect, synced_after_disconnect) = after_disconnect.expect("a disconnect synced nothing");
    assert_eq!(state_after_disconnect, StorageSyncState::Synced);
    assert_eq!(synced_after_loss + synced_after_disconnect, saved, "the two syncs missed some of {saved} frames");
    assert!(empty.is_empty(), "empty files: {empty:?}");
}

/// The imaging camera is back but its paused capture has not resumed yet. Disconnect
/// used to refuse only `Capturing`/`Starting`, so it went ahead and left the pause behind
/// — for the resume to restart the capture on the camera being disconnected.
#[tokio::test(flavor = "multi_thread")]
async fn disconnecting_the_camera_of_a_paused_capture_ends_the_capture() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    start_capture_plan(&state, &NEPTUNE).await;
    state.set_capture_state(CaptureState::Recovering);

    let answer = lifecycle::disconnect(&state, &id_of(&NEPTUNE), lifecycle::WarmupPolicy::WhenPossible).await;
    let capture = state.capture_state();
    let plan_left = state.resume.has_plan();
    teardown(&state).await;

    assert!(answer.is_ok(), "{answer:?}");
    assert_eq!(capture, CaptureState::Idle, "the disconnect left the capture paused");
    assert!(!plan_left, "a resume plan outlived the disconnect that ended its capture");
}

/// A resume only ever continues a pause. Once a Stop or a Disconnect has ended it, the
/// supervisor's resume — decided a moment earlier — must find nothing to restart.
#[tokio::test(flavor = "multi_thread")]
async fn a_resume_finds_nothing_to_restart_once_the_pause_was_ended() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    start_capture_plan(&state, &NEPTUNE).await;
    let plan = state.resume.plan().unwrap();
    state.set_capture_state(CaptureState::Idle);

    let resumed = CaptureService::resume_capture(&state, &plan).await;
    let capture = state.capture_state();
    teardown(&state).await;

    assert!(
        matches!(resumed, Err(crate::error::ApiError::CaptureNotPaused)),
        "{resumed:?}"
    );
    assert_eq!(capture, CaptureState::Idle, "an ended capture was restarted");
}

/// The resume restores the plan's settings. Snapshotted at capture start, the plan undid an
/// exposure changed mid-session — or during the pause itself — without a word to the UI.
#[tokio::test(flavor = "multi_thread")]
async fn a_settings_edit_during_the_pause_is_what_the_capture_resumes_with() {
    use crate::services::{SettingsService, UpdateSettingsRequest};

    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    start_capture_plan(&state, &NEPTUNE).await;
    let started_with = state.settings.snapshot().exposure_us;
    let edited = started_with + 250_000;

    catalog.set(&[]);
    lifecycle::finalize_disconnect(&state, CameraRole::Main, NEPTUNE.name, DisconnectCause::DeviceFault).await;
    let request = UpdateSettingsRequest {
        exposure_us: Some(edited),
        ..Default::default()
    };
    let _ = SettingsService::update(&state, request).await;
    let mut events = state.subscribe_events();

    catalog.set(&[NEPTUNE]);
    let resumed = eventually(
        || matches!(state.capture_state(), CaptureState::Capturing),
        Duration::from_secs(5),
    )
    .await;
    let exposure = state.settings.snapshot().exposure_us;
    let announced = drain(&mut events).iter().any(|e| matches!(e, ServerEvent::SettingsUpdated));

    CaptureService::stop_capture(&state).await;
    eventually(
        || matches!(state.capture_state(), CaptureState::Idle),
        Duration::from_secs(10),
    )
    .await;
    teardown(&state).await;

    assert!(resumed, "the capture never resumed");
    assert_eq!(exposure, edited, "the resume put back the exposure the capture started with");
    assert!(announced, "restoring the session's settings must tell the clients");
}

// --- Restart history across a manual reconnect ---------------------------------------

/// Failed in-place restarts describe one cable and one hub. An observer who disconnects
/// and connects again — typically after reseating that cable — must get the ordinary
/// ladder back, not ten minutes of reopen-at-first-stall (or, with auto-reconnect off, a
/// disconnect at the first lost frame).
#[tokio::test(flavor = "multi_thread")]
async fn a_manual_reconnect_forgets_restarts_that_did_not_work() {
    use crate::camera::health::{
        distrusted_restarts, record_restart_outcome, RESTART_DISTRUST_AFTER,
    };

    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Guide).await;
    for _ in 0..RESTART_DISTRUST_AFTER {
        record_restart_outcome(&state, CameraRole::Guide, NEPTUNE.name, false);
    }
    assert!(distrusted_restarts(&state, CameraRole::Guide, NEPTUNE.name).is_some(), "precondition");

    lifecycle::disconnect(&state, &id_of(&NEPTUNE), lifecycle::WarmupPolicy::WhenPossible).await.expect("disconnect");
    connect(&state, &NEPTUNE, CameraRole::Guide).await;
    let distrusted = distrusted_restarts(&state, CameraRole::Guide, NEPTUNE.name);
    teardown(&state).await;

    assert_eq!(distrusted, None, "a reconnect the observer asked for starts with a clean record");
}


// --- Disconnect as a must, and the 2026-09-20 reopen ----------------------------------

async fn wait_idle(state: &Arc<AppState>) -> bool {
    eventually(
        || matches!(state.capture_state(), CaptureState::Idle),
        Duration::from_secs(10),
    )
    .await
}

/// Disconnect during a capture used to be refused. It stops the capture — the pipeline
/// winds down and hands its handle back — and then disconnects.
#[tokio::test(flavor = "multi_thread")]
async fn disconnecting_a_capturing_camera_stops_the_capture_and_disconnects() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    CaptureService::start_capture(&state, None).await.unwrap();
    assert!(
        eventually(|| state.stats.delivered() >= 2, Duration::from_secs(5)).await,
        "the capture never got going"
    );

    let outcome = lifecycle::disconnect(&state, &id_of(&NEPTUNE), lifecycle::WarmupPolicy::WhenPossible)
        .await
        .expect("disconnect during a capture");

    assert_eq!(outcome, lifecycle::DisconnectOutcome::Disconnected);
    assert_eq!(state.capture_state(), CaptureState::Idle);
    assert!(state.camera_in_role(CameraRole::Main).is_none());
    assert_eq!(phase_of(&state, CameraRole::Main).await, CameraPhase::Disconnected);
}

/// The 14:05 sequence on a cooled camera: a stall escalates to a reopen, the reopened
/// handle's first status read is slow and reports nothing usable, the monitor seeds its
/// cooling ramp from it while the resumed capture waits for the handle. The capture must
/// get it and run. On 2026-09-20 it never did, and the camera could be neither started
/// nor disconnected afterwards.
#[tokio::test(flavor = "multi_thread")]
async fn a_cooled_camera_resumes_after_a_stall_reopen_with_a_slow_first_status() {
    let catalog = FakeCatalog::with(&[ARES]);
    catalog.cooled.store(true, Ordering::SeqCst);
    let state = rig(&catalog);
    state.settings.update(|settings| {
        settings.cooler_enabled = true;
        settings.target_temp_c = Some(0.0);
    });
    connect(&state, &ARES, CameraRole::Main).await;
    // Under the scaled-down OPEN_TIMEOUT, so the reopen's own probe still passes.
    catalog.camera.status_delay_ms.store(150, Ordering::SeqCst);
    // The first frame's stall reopens at once (`EscalationReason::FirstFrame`).
    catalog.camera.stalls.store(1, Ordering::SeqCst);

    CaptureService::start_capture(&state, None).await.unwrap();
    let delivered_before = state.stats.delivered();
    let resumed = eventually(
        || {
            state.stats.delivered() >= delivered_before + 2
                && matches!(state.capture_state(), CaptureState::Capturing)
        },
        Duration::from_secs(8),
    )
    .await;
    let phase = phase_of(&state, CameraRole::Main).await;

    CaptureService::stop_capture(&state).await;
    let stopped = wait_idle(&state).await;
    let disconnected = lifecycle::disconnect(&state, &id_of(&ARES), lifecycle::WarmupPolicy::Skip).await;
    teardown(&state).await;

    assert!(resumed, "the capture never ran again after the reopen");
    assert_eq!(phase, CameraPhase::Capturing);
    assert!(stopped);
    assert_eq!(disconnected.ok(), Some(lifecycle::DisconnectOutcome::Disconnected));
}


// --- Review of 6abd7de -----------------------------------------------------------------

/// The deep-sky case: a cooled camera on long subs. Stop lets the sub in flight finish, so
/// a Disconnect that only asks the capture to stop outwaits `CAPTURE_STOP_WAIT`, finds the
/// handle still out, takes that for "no handle to command" and disconnects without a
/// warm-up; the capture closes the handle, cooler still on, when the sub finally ends.
#[tokio::test(flavor = "multi_thread")]
async fn disconnecting_during_a_long_exposure_still_warms_the_camera_up() {
    let catalog = FakeCatalog::with(&[ARES]);
    catalog.cooled.store(true, Ordering::SeqCst);
    let state = rig(&catalog);
    state.settings.update(|settings| {
        settings.cooler_enabled = true;
        settings.target_temp_c = Some(-10.0);
    });
    connect(&state, &ARES, CameraRole::Main).await;
    CaptureService::start_capture(&state, None).await.unwrap();
    assert!(
        eventually(|| state.stats.delivered() >= 2, Duration::from_secs(5)).await,
        "the capture never got going"
    );
    // Every sub from here on is a minute long, and the watchdog knows it.
    state.settings.update(|s| s.exposure_us = 60_000_000);
    catalog.camera.exposure_ms.store(60_000, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(300)).await;

    let started = std::time::Instant::now();
    let outcome = lifecycle::disconnect(&state, &id_of(&ARES), lifecycle::WarmupPolicy::WhenPossible)
        .await
        .expect("disconnect during a capture");
    let took = started.elapsed();

    // Let a sub still running end now, so the test does not wait it out.
    catalog.camera.exposure_ms.store(0, Ordering::SeqCst);
    let _ = lifecycle::disconnect(&state, &id_of(&ARES), lifecycle::WarmupPolicy::Skip).await;
    wait_idle(&state).await;
    teardown(&state).await;

    assert!(
        matches!(outcome, lifecycle::DisconnectOutcome::WarmingUp { .. }),
        "a cooled, answering camera was disconnected without a warm-up after {took:?}: {outcome:?}"
    );
}


/// A Disconnect landing while the first frame of a long-exposure capture runs: before the
/// capture had a token to cut it with, or during the probe. Neither may wait the exposure
/// out, nor tell the observer the first frame failed.
#[tokio::test(flavor = "multi_thread")]
async fn disconnecting_during_the_first_long_exposure_neither_waits_it_out_nor_reports_it() {
    let catalog = FakeCatalog::with(&[ARES]);
    catalog.cooled.store(true, Ordering::SeqCst);
    let state = rig(&catalog);
    state.settings.update(|settings| {
        settings.cooler_enabled = true;
        settings.target_temp_c = Some(-10.0);
        settings.exposure_us = 60_000_000;
    });
    connect(&state, &ARES, CameraRole::Main).await;
    catalog.camera.exposure_ms.store(60_000, Ordering::SeqCst);
    let mut events = state.subscribe_events();

    CaptureService::start_capture(&state, None).await.unwrap();
    let started = std::time::Instant::now();
    let outcome = lifecycle::disconnect(&state, &id_of(&ARES), lifecycle::WarmupPolicy::WhenPossible)
        .await
        .expect("disconnect while the capture starts");
    let took = started.elapsed();

    catalog.camera.exposure_ms.store(0, Ordering::SeqCst);
    let _ = lifecycle::disconnect(&state, &id_of(&ARES), lifecycle::WarmupPolicy::Skip).await;
    wait_idle(&state).await;
    teardown(&state).await;
    let errors: Vec<_> = drain(&mut events)
        .into_iter()
        .filter(|event| matches!(event, ServerEvent::Error { .. }))
        .collect();

    assert!(
        matches!(outcome, lifecycle::DisconnectOutcome::WarmingUp { .. }),
        "{outcome:?} after {took:?}"
    );
    assert!(took < lifecycle::CAPTURE_STOP_WAIT, "the stop waited out the first exposure: {took:?}");
    assert!(errors.is_empty(), "a requested stop was reported as a failure: {errors:?}");
}

/// The capture loop's own hand-off finds the handle gone with nothing holding it. It hands
/// back nothing, like a capture that lost the handle mid-run: the capture pauses, the
/// camera is reopened, and the capture resumes.
#[tokio::test(flavor = "multi_thread")]
async fn a_capture_started_on_a_lost_handle_is_recovered_and_resumed() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    let lost = lifecycle::take_camera(&state, CameraRole::Main).await.expect("a handle to lose");

    CaptureService::start_capture(&state, None).await.unwrap();
    let resumed = eventually(
        || {
            state.stats.delivered() >= 2
                && matches!(state.capture_state(), CaptureState::Capturing)
        },
        Duration::from_secs(15),
    )
    .await;
    let opens = catalog.open_calls.load(Ordering::SeqCst);

    CaptureService::stop_capture(&state).await;
    wait_idle(&state).await;
    teardown(&state).await;
    drop(lost);

    assert!(resumed, "the capture never ran on the reopened camera");
    assert_eq!(opens, 2, "the camera was not reopened exactly once");
}

/// A panic on the guide loop's own thread used to end it still registered, the slot
/// `Guiding` with no handle, for good. It is a lost handle like any other: the camera is
/// reopened and its loop runs again.
#[tokio::test(flavor = "multi_thread")]
async fn a_guide_loop_that_panics_is_reopened_and_runs_again() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Guide).await;
    assert!(eventually(|| state.guide_loop_running(), Duration::from_secs(3)).await);
    let opens = catalog.open_calls.load(Ordering::SeqCst);

    catalog.camera.status_panics.store(1, Ordering::SeqCst);
    let back = eventually(
        || {
            catalog.open_calls.load(Ordering::SeqCst) > opens
                && state.guide_loop_running()
                && !state.slot(CameraRole::Guide).is_recovering()
        },
        Duration::from_secs(10),
    )
    .await;
    let phase = phase_of(&state, CameraRole::Guide).await;
    teardown(&state).await;

    assert_eq!(catalog.camera.status_panics.load(Ordering::SeqCst), 0, "the loop never sampled the sensor");
    assert!(back, "the guide loop did not come back after its panic");
    assert_eq!(phase, CameraPhase::Guiding);
}

/// A Stop that lands while the capture loop is still opening its session leaves the
/// state at `Stopping`. The loop's way out must not pass through `Capturing`: every
/// client would show a running capture for a session the observer already stopped.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_during_startup_never_reports_capturing() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    let camera_id = state.camera_in_role(CameraRole::Main).unwrap().id;
    // Where Start leaves the state, then the Stop, both before the loop runs a line.
    state.transition_capture_state(|_| Some(CaptureState::Starting)).unwrap();
    assert!(CaptureService::stop_capture(&state).await);
    let mut events = state.subscribe_events();

    crate::capture::run_capture_loop(Arc::clone(&state), camera_id, None).await;

    let reported: Vec<String> = drain(&mut events)
        .into_iter()
        .filter_map(|event| match event {
            ServerEvent::StateChanged { state } => Some(format!("{state:?}")),
            _ => None,
        })
        .collect();
    let ended = state.capture_state();
    teardown(&state).await;
    assert_eq!(ended, CaptureState::Idle);
    assert!(!reported.iter().any(|s| s == "Capturing"), "reported {reported:?}");
}

/// A Start while a Stop winds down — the stopping pipeline is still finishing its sub —
/// used to reset the cancel flag that pipeline polls. The new loop could not take the
/// handle and reported `Idle`, and the old pipeline captured on unseen: Stop answered "no
/// capture in progress" from then on, and only a Disconnect ended it.
#[tokio::test(flavor = "multi_thread")]
async fn a_start_while_stopping_leaves_no_pipeline_running_behind_an_idle_state() {
    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let state = rig(&catalog);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    catalog.camera.exposure_ms.store(300, Ordering::SeqCst);

    CaptureService::start_capture(&state, None).await.unwrap();
    let capturing = eventually(
        || state.stats.delivered() >= 1 && state.capture_state() == CaptureState::Capturing,
        Duration::from_secs(5),
    )
    .await;
    assert!(capturing, "the first capture never got going");
    assert!(CaptureService::stop_capture(&state).await);
    // A second client whose page still shows the capture stopped.
    let second = CaptureService::start_capture(&state, None).await;

    let stopped = eventually(|| state.capture_state() == CaptureState::Idle, Duration::from_secs(6)).await;
    let before = catalog.camera.frames.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let delivered = catalog.camera.frames.load(Ordering::SeqCst) - before;
    let ended = state.capture_state();

    state.request_cancel();
    teardown(&state).await;
    assert!(
        matches!(second, Err(crate::error::ApiError::CaptureStillStopping)),
        "{second:?}"
    );
    assert!(stopped, "the stopped capture never reached Idle");
    assert_eq!(ended, CaptureState::Idle);
    assert_eq!(delivered, 0, "the camera kept delivering frames behind an Idle state");
}

// --- Opens that never frame ----------------------------------------------------------

/// What the live view still shows of the session before.
fn last_session_picture(state: &AppState) {
    let frame = night_amplifier_core::frame::Frame::filled(32, 24, 3, 0.25).unwrap();
    let ready = night_amplifier_core::render::display::testing::to_ready_frame(&frame);
    state.main_stream.set_latest_raw_frame(Arc::new(ready));
}

async fn stop_and_wait_idle(state: &Arc<AppState>) {
    CaptureService::stop_capture(state).await;
    eventually(|| matches!(state.capture_state(), CaptureState::Idle), Duration::from_secs(10)).await;
}

/// 2026-10-12: the Ares-C PRO reopened 20 times in three minutes, each reopen counted as
/// a recovery and none delivered a frame. The observer was told nothing, and the live view
/// showed the previous session's last frame throughout. A camera that keeps opening but
/// never frames is given up on by count, and says why.
#[tokio::test(flavor = "multi_thread")]
async fn a_camera_that_opens_but_never_frames_is_given_up_on_and_says_why() {
    use crate::camera::health::FRAMELESS_GIVE_UP_AT;

    let catalog = FakeCatalog::with(&[ARES]);
    let state = rig(&catalog);
    connect(&state, &ARES, CameraRole::Main).await;
    last_session_picture(&state);
    let opens_before = catalog.open_calls.load(Ordering::SeqCst);
    let mut events = state.subscribe_events();
    catalog.camera.stalls.store(usize::MAX, Ordering::SeqCst);

    CaptureService::start_capture(&state, None).await.unwrap();
    let cleared = !state.main_stream.holds_frame();
    let gave_up = eventually(|| state.roster.is_empty(), Duration::from_secs(20)).await;
    let seen = drain(&mut events);
    let reopens = catalog.open_calls.load(Ordering::SeqCst) - opens_before;
    let status = state.recovery_status.get(CameraRole::Main);
    stop_and_wait_idle(&state).await;
    teardown(&state).await;

    assert!(cleared, "the previous session's picture stayed up as the new capture's");
    assert!(gave_up, "a camera that never frames was reopened for good");
    assert!(
        reopens >= FRAMELESS_GIVE_UP_AT as usize - 1,
        "at least one reopen per frameless open short of the give-up: {reopens}"
    );
    assert!(
        matches!(&status, RecoveryStatus::Failed { reason, .. } if reason.contains("no frame")),
        "the give-up is restated to clients, with its reason: {status:?}"
    );
    assert!(
        seen.iter().any(|e| matches!(e, ServerEvent::Error { message } if message.contains("no frame"))),
        "the observer must hear why the camera went"
    );
    assert!(!state.main_stream.holds_frame(), "a camera that left keeps no picture");
}

/// The same night's cure, made deliberate: the Ares-C PRO streamed the moment the
/// Neptune-C II on its SDK was closed. The second frameless open reopens the camera with
/// its sibling closed, and both come back — the sibling through its own recovery.
#[tokio::test(flavor = "multi_thread")]
async fn a_frameless_camera_is_reopened_with_its_sibling_closed_and_both_come_back() {
    let catalog = FakeCatalog::with(&[ARES, NEPTUNE]);
    let state = rig(&catalog);
    let ares = catalog.controls_for(&ARES);
    connect(&state, &ARES, CameraRole::Main).await;
    connect(&state, &NEPTUNE, CameraRole::Guide).await;
    let mut events = state.subscribe_events();

    // Wedged for as long as the Neptune stays open.
    ares.stalls.store(usize::MAX, Ordering::SeqCst);
    let neptune_closes = catalog.camera.closes.load(Ordering::SeqCst);
    let unwedge = {
        let catalog = Arc::clone(&catalog);
        let ares = Arc::clone(&ares);
        tokio::spawn(async move {
            while catalog.camera.closes.load(Ordering::SeqCst) == neptune_closes {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            ares.stalls.store(0, Ordering::SeqCst);
        })
    };

    CaptureService::start_capture(&state, None).await.unwrap();
    let capturing = eventually(
        || ares.frames.load(Ordering::SeqCst) >= 2 && matches!(state.capture_state(), CaptureState::Capturing),
        Duration::from_secs(10),
    )
    .await;
    let guide_back = wait_recovered(&state, CameraRole::Guide).await;
    let seen = drain(&mut events);
    let opened = catalog.opened();
    unwedge.abort();
    stop_and_wait_idle(&state).await;
    teardown(&state).await;

    assert!(capturing, "the imaging camera should stream once reopened alone: {opened:?}");
    assert!(guide_back, "the guide camera must come back after making way");
    let last = |name| opened.iter().rposition(|opened| *opened == name).unwrap();
    assert!(last(ARES.name) < last(NEPTUNE.name), "the Ares reopened alone, the Neptune after it: {opened:?}");
    assert!(
        !seen.iter().any(|e| matches!(e, ServerEvent::CameraReconnectFailed { .. })),
        "nothing was given up on"
    );
}

/// The guide camera's loop counts the same way, but never at the price of the imaging
/// camera's session: a capturing sibling is not closed for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_frameless_guide_camera_is_given_up_on_without_closing_a_capturing_imaging_camera() {
    let catalog = FakeCatalog::with(&[ARES, NEPTUNE]);
    let state = rig(&catalog);
    let neptune = catalog.controls_for(&NEPTUNE);
    connect(&state, &ARES, CameraRole::Main).await;
    CaptureService::start_capture(&state, None).await.unwrap();
    assert!(
        eventually(|| matches!(state.capture_state(), CaptureState::Capturing), Duration::from_secs(5)).await
    );
    let ares_opens = catalog.opened().iter().filter(|name| **name == ARES.name).count();
    neptune.stalls.store(usize::MAX, Ordering::SeqCst);

    connect(&state, &NEPTUNE, CameraRole::Guide).await;
    let gave_up = eventually(|| state.camera_in_role(CameraRole::Guide).is_none(), Duration::from_secs(20)).await;
    let status = state.recovery_status.get(CameraRole::Guide);
    let still_capturing = matches!(state.capture_state(), CaptureState::Capturing);
    let ares_reopened = catalog.opened().iter().filter(|name| **name == ARES.name).count() > ares_opens;
    stop_and_wait_idle(&state).await;
    teardown(&state).await;

    assert!(gave_up, "a guide camera that never frames was reopened for good");
    assert!(matches!(&status, RecoveryStatus::Failed { reason, .. } if reason.contains("no frame")), "{status:?}");
    assert!(still_capturing, "the imaging session was interrupted for the guide camera");
    assert!(!ares_reopened, "the capturing imaging camera was closed to make way");
}

/// A camera the observer disconnected stays registered while it warms up (`WarmingUp`):
/// isolation took it for a live sibling, which stopped the warm-up, and its supervisor
/// reopened and cooled again a camera the observer had let go.
#[tokio::test(flavor = "multi_thread")]
async fn isolation_does_not_reopen_a_sibling_the_observer_disconnected() {
    let catalog = FakeCatalog::with(&[ARES, NEPTUNE]);
    catalog.cooled.store(true, Ordering::SeqCst);
    let state = rig(&catalog);
    state.settings.update(|settings| {
        settings.cooler_enabled = true;
        settings.target_temp_c = Some(-10.0);
    });
    let neptune = catalog.controls_for(&NEPTUNE);
    connect(&state, &ARES, CameraRole::Main).await;
    let outcome = lifecycle::disconnect(&state, &id_of(&ARES), lifecycle::WarmupPolicy::WhenPossible)
        .await
        .expect("disconnect");
    assert!(matches!(outcome, lifecycle::DisconnectOutcome::WarmingUp { .. }), "{outcome:?}");
    let ares_opens = catalog.opened().iter().filter(|name| **name == ARES.name).count();

    neptune.stalls.store(usize::MAX, Ordering::SeqCst);
    connect(&state, &NEPTUNE, CameraRole::Guide).await;
    let gave_up = eventually(|| state.camera_in_role(CameraRole::Guide).is_none(), Duration::from_secs(20)).await;
    let ares_reopened = catalog.opened().iter().filter(|name| **name == ARES.name).count() > ares_opens;
    let ares_phase = state.camera_phase(CameraRole::Main);
    let _ = lifecycle::disconnect(&state, &id_of(&ARES), lifecycle::WarmupPolicy::Skip).await;
    teardown(&state).await;

    assert!(gave_up, "the frameless guide camera should be given up on");
    assert!(!ares_reopened, "a camera the observer disconnected was reopened: phase {ares_phase:?}");
}

/// A frameless run outlived the capture that counted it: with auto-resume off, two Starts
/// that faulted on their first frame left it at 2 on an idle camera, and the next fault —
/// a status call, a USB blip, nothing to do with frames — closed the healthy guide camera.
/// A reopen no capture judges, and the observer's own Start, both leave no run behind.
#[tokio::test(flavor = "multi_thread")]
async fn a_stale_frameless_run_does_not_isolate_on_an_unrelated_fault() {
    use crate::camera::health::frameless_opens;

    let catalog = FakeCatalog::with(&[ARES, NEPTUNE]);
    let state = rig(&catalog);
    state.settings.update(|settings| settings.auto_resume_capture = false);
    let ares = catalog.controls_for(&ARES);
    connect(&state, &ARES, CameraRole::Main).await;
    connect(&state, &NEPTUNE, CameraRole::Guide).await;
    let ares_opens = || catalog.opened().iter().filter(|name| **name == ARES.name).count();

    ares.stalls.store(usize::MAX, Ordering::SeqCst);
    for start in 1..=2 {
        let opens = ares_opens();
        CaptureService::start_capture(&state, None).await.unwrap();
        let reopened = eventually(|| ares_opens() > opens, Duration::from_secs(10)).await;
        assert!(reopened, "start {start} should fault on its first frame and be reopened");
        assert!(wait_recovered(&state, CameraRole::Main).await);
        stop_and_wait_idle(&state).await;
        assert_eq!(frameless_opens(&state, CameraRole::Main, ARES.name), 0, "a reopen nothing judged left a run");
    }
    ares.stalls.store(0, Ordering::SeqCst);
    let neptune_closes = catalog.camera.closes.load(Ordering::SeqCst);

    // A fault no frame was involved in, on the idle imaging camera.
    assert!(super::recovery::suspend(&state, CameraRole::Main, ARES.name).await);
    let back = wait_recovered(&state, CameraRole::Main).await;
    let neptune_closed = catalog.camera.closes.load(Ordering::SeqCst) > neptune_closes;
    teardown(&state).await;

    assert!(back);
    assert!(!neptune_closed, "an unrelated fault closed the healthy guide camera on a stale count");
}

/// Isolation lasts until the first frame, not the open. Released on the open, the
/// sibling's supervisor reopened it (a bus rescan included) while the isolated camera's
/// first frame was still exposing; a camera that needs its SDK to itself until it streams
/// — the 2026-10-12 cure — was then given up on. Once it streams, the sibling may return.
#[tokio::test(flavor = "multi_thread")]
async fn the_sibling_stays_closed_until_the_isolated_camera_frames() {
    let catalog = FakeCatalog::with(&[ARES, NEPTUNE]);
    let state = rig(&catalog);
    let ares = catalog.controls_for(&ARES);
    // Any real sub outlasts the sibling supervisor's first-attempt wait.
    ares.exposure_ms.store(400, Ordering::SeqCst);
    state.settings.update(|settings| settings.exposure_us = 400_000);
    connect(&state, &ARES, CameraRole::Main).await;
    connect(&state, &NEPTUNE, CameraRole::Guide).await;

    // Until it first streams, wedged whenever the Neptune is open as an exposure starts.
    let neptune_open = {
        let catalog = Arc::clone(&catalog);
        move || {
            let opens = catalog.opened().iter().filter(|name| **name == NEPTUNE.name).count();
            opens > catalog.camera.closes.load(Ordering::SeqCst)
        }
    };
    let wedge = {
        let ares = Arc::clone(&ares);
        tokio::spawn(async move {
            while ares.frames.load(Ordering::SeqCst) == 0 {
                let stalls = if neptune_open() { usize::MAX } else { 0 };
                ares.stalls.store(stalls, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            ares.stalls.store(0, Ordering::SeqCst);
        })
    };

    CaptureService::start_capture(&state, None).await.unwrap();
    let capturing = eventually(
        || ares.frames.load(Ordering::SeqCst) >= 2 && matches!(state.capture_state(), CaptureState::Capturing),
        Duration::from_secs(10),
    )
    .await;
    wedge.abort();
    ares.stalls.store(0, Ordering::SeqCst);
    let guide_back = wait_recovered(&state, CameraRole::Guide).await;
    let opened = catalog.opened();
    stop_and_wait_idle(&state).await;
    teardown(&state).await;

    assert!(capturing, "the isolated camera never framed: the sibling was back first: {opened:?}");
    assert!(guide_back, "the guide camera must come back after the imaging camera frames");
}

/// The observer's Start is a fresh attempt, as their Connect is: a run left by earlier
/// frameless opens does not make its one stalled first frame the give-up, nor close the
/// guide camera.
#[tokio::test(flavor = "multi_thread")]
async fn the_observers_start_is_a_fresh_attempt() {
    use crate::camera::health::record_frameless_open;

    let catalog = FakeCatalog::with(&[ARES, NEPTUNE]);
    let state = rig(&catalog);
    let ares = catalog.controls_for(&ARES);
    connect(&state, &ARES, CameraRole::Main).await;
    connect(&state, &NEPTUNE, CameraRole::Guide).await;
    for _ in 0..crate::camera::health::FRAMELESS_GIVE_UP_AT {
        record_frameless_open(&state, CameraRole::Main, ARES.name);
    }
    tokio::time::sleep(crate::camera::health::FRAMELESS_GIVE_UP_AFTER).await;
    let neptune_closes = catalog.camera.closes.load(Ordering::SeqCst);

    ares.stalls.store(1, Ordering::SeqCst);
    CaptureService::start_capture(&state, None).await.unwrap();
    let capturing = eventually(
        || ares.frames.load(Ordering::SeqCst) >= 2 && matches!(state.capture_state(), CaptureState::Capturing),
        Duration::from_secs(10),
    )
    .await;
    let neptune_closed = catalog.camera.closes.load(Ordering::SeqCst) > neptune_closes;
    stop_and_wait_idle(&state).await;
    teardown(&state).await;

    assert!(capturing, "one stalled first frame after a fresh Start ended the camera");
    assert!(!neptune_closed, "the guide camera was closed for a run the Start had ended");
}

/// A frameless camera whose recovery ends without a frame — given up on here — lets the
/// sibling it isolated come back at once, not at the hold's deadline.
#[tokio::test(flavor = "multi_thread")]
async fn a_give_up_releases_the_isolated_sibling() {
    let catalog = FakeCatalog::with(&[ARES, NEPTUNE]);
    let state = rig(&catalog);
    let ares = catalog.controls_for(&ARES);
    connect(&state, &ARES, CameraRole::Main).await;
    connect(&state, &NEPTUNE, CameraRole::Guide).await;
    ares.stalls.store(usize::MAX, Ordering::SeqCst);

    CaptureService::start_capture(&state, None).await.unwrap();
    let gave_up = eventually(|| state.camera_in_role(CameraRole::Main).is_none(), Duration::from_secs(20)).await;
    let held = state.slot(CameraRole::Guide).reopen_hold.is_held();
    let guide_back = wait_recovered(&state, CameraRole::Guide).await;
    stop_and_wait_idle(&state).await;
    teardown(&state).await;

    assert!(gave_up);
    assert!(!held, "the give-up left the guide camera held");
    assert!(guide_back, "the isolated guide camera must come back after the give-up");
}

/// A Stop hands the camera back before the sync: the sync needs only the disk, while a
/// Disconnect's warm-up waits on the handle, and every second a slow card took came out of
/// its budget. The capture still reads `Stopping` until the files are on the device.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_hands_the_camera_back_before_its_files_are_synced() {
    use crate::state::StorageSyncState;

    let catalog = FakeCatalog::with(&[NEPTUNE]);
    let (mut state, disk_writer) = AppState::new_for_testing();
    state.device_catalog = Arc::clone(&catalog) as Arc<dyn DeviceCatalog>;
    let state = Arc::new(state);
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    CaptureService::start_capture(&state, None).await.unwrap();
    assert!(eventually(|| state.stats.delivered() >= 2, Duration::from_secs(5)).await, "no frames arrived");

    // The writer is not running yet, so the capture's sync waits for it.
    CaptureService::stop_capture(&state).await;
    let handed_back = eventually(|| state.slot(CameraRole::Main).holds_handle(), Duration::from_secs(5)).await;
    let while_syncing = (state.capture_state(), state.storage_sync.status(CameraRole::Main).state);
    std::thread::spawn(move || disk_writer.run());
    let idle = eventually(|| state.capture_state() == CaptureState::Idle, Duration::from_secs(10)).await;
    teardown(&state).await;

    assert!(handed_back, "the camera was held for the sync");
    assert_eq!(while_syncing, (CaptureState::Stopping, StorageSyncState::Syncing));
    assert!(idle, "the capture never finished stopping");
}

/// A `systemctl stop` mid-capture: both cameras stop, the imaging camera's files are synced
/// before the process may exit, and the guide loop is not left exposing.
#[tokio::test(flavor = "multi_thread")]
async fn shutting_down_stops_both_cameras_and_syncs_what_they_saved() {
    use crate::state::{RawFrameSaving, StorageSyncState};

    let catalog = FakeCatalog::with(&[NEPTUNE, ARES]);
    let state = rig_with_disk_writer(&catalog);
    state.settings.update(|s| {
        s.stacking = true;
        s.raw_frame_saving = RawFrameSaving { stacking: true, ..Default::default() };
    });
    connect(&state, &NEPTUNE, CameraRole::Main).await;
    connect(&state, &ARES, CameraRole::Guide).await;
    CaptureService::start_capture(&state, None).await.unwrap();
    let saving = eventually(
        || state.disk_writer.session_dir().is_some_and(|dir| saved_frame_numbers(&dir).len() >= 2),
        Duration::from_secs(5),
    )
    .await;
    assert!(saving, "no raw frames were saved");
    assert!(state.guide_loop_running(), "the guide camera starts its loop on connect");

    CaptureService::shut_down(&state, Duration::from_secs(10)).await;
    let main = state.storage_sync.status(CameraRole::Main);
    let (capture, guiding) = (state.capture_state(), state.guide_loop_running());
    teardown(&state).await;

    assert_eq!(capture, CaptureState::Idle);
    assert!(!guiding, "the guide loop was left running");
    assert_eq!(main.state, StorageSyncState::Synced, "{main:?}");
    assert!(main.files >= 2, "{main:?}");
}
