//! A target picked with a telescope connected is a GoTo; everything else stays Push-To.

use super::*;
use night_amplifier_core::license;
use night_amplifier_core::mount::testing::FakeMount;
use night_amplifier_core::mount::{GotoOutcome, GotoPhase};
use night_amplifier_core::plugins::Plugins;
use night_amplifier_core::push_to::testing::FakePushTo;
use night_amplifier_core::push_to::{DirectionHint, PushToError};

use crate::capture::solving::{offer_plate_solve, solve_frame, SolveSource, Taken};
use crate::events::PushDirection;
use crate::services::{CaptureService, PushToState};
use night_amplifier_core::frame::Frame;
use std::time::Instant;

struct Rig {
    state: Arc<AppState>,
    mount: FakeMount,
    push_to: FakePushTo,
}

impl Rig {
    fn new() -> Self {
        Self::with(FakePushTo::default())
    }

    fn with(push_to: FakePushTo) -> Self {
        let mount = FakeMount::default();
        let plugins = push_to.installed_in(Plugins::none().with_mount(Arc::new(mount.clone())));
        let (mut state, _disk_writer) = AppState::new_for_testing();
        state.plugins = plugins.always_licensed();
        state.push_to = Some(PushToState::default());
        let state = Arc::new(state);
        MountService::init(&state);
        Self { state, mount, push_to }
    }

    async fn connected() -> Self {
        let rig = Self::new();
        MountService::connect(&rig.state, FakeMount::DEVICE, None).await.unwrap();
        rig
    }

    async fn picks_m31(&self) {
        PushToService::set_target_by_name(&self.state, "M31").await.unwrap();
    }

    async fn solves(&self, taken: Taken) {
        let frame = Arc::new(Frame::filled(8, 8, 1, 0.1).unwrap());
        solve_frame(&self.state, frame, SolveSource::Main, taken).await;
    }

    fn remembers(&self, device: Option<&str>) {
        self.state.settings.update(|settings| settings.mount.device = device.map(Into::into));
    }

    fn gotos(&self) -> usize {
        self.mount.calls().iter().filter(|call| call.starts_with("goto")).count()
    }
}

/// Lets the tasks the port spawned run.
async fn settle() {
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
}

/// Startup hands the port over once. Skipped without a licence, one pasted later opened a
/// telescope that never reported and never moved.
#[test]
fn an_unlicensed_start_hands_the_mount_its_port() {
    let mount = FakeMount::default();
    let (mut state, _disk_writer) = AppState::new_for_testing();
    state.plugins = Plugins::none().with_mount(Arc::new(mount.clone()));
    let state = Arc::new(state);

    MountService::init(&state);

    assert!(state.plugins.mount().is_none(), "the mount itself stays licensed");
    mount.events();
}

#[tokio::test]
async fn picking_a_target_goes_there_only_with_a_telescope_connected() {
    let rig = Rig::new();
    rig.picks_m31().await;
    assert_eq!(rig.gotos(), 0, "no telescope: Push-To as before");

    MountService::connect(&rig.state, FakeMount::DEVICE, None).await.unwrap();
    assert_eq!(rig.gotos(), 0, "connecting moved the telescope to a target set before");

    rig.picks_m31().await;
    assert_eq!(rig.mount.calls().last().unwrap(), "goto 10.68 41.27 sync true");
    PushToService::set_target_by_coords(&rig.state, 83.8, -5.4).await.unwrap();
    assert_eq!(rig.mount.calls().last().unwrap(), "goto 83.80 -5.40 sync true");
}

#[tokio::test]
async fn a_target_that_is_not_found_moves_nothing() {
    let rig = Rig::connected().await;
    let missing = PushToService::set_target_by_name(&rig.state, "nowhere").await;
    assert!(matches!(missing, Err(PushToError::TargetNotFound(_))));
    assert_eq!(rig.gotos(), 0);
}

/// Encoders on a hand-pushed mount: it connects, and Push-To goes on as it was.
#[tokio::test]
async fn a_telescope_without_motors_is_pushed() {
    let rig = Rig::connected().await;
    rig.mount.report(|status| status.can_slew = false);
    rig.picks_m31().await;
    assert_eq!(rig.gotos(), 0);
    assert!(rig.state.push_to.as_ref().unwrap().has_target());
}

#[tokio::test]
async fn a_telescope_that_stays_put_leaves_a_push_to_target_and_its_reason() {
    let rig = Rig::connected().await;
    rig.mount.refuse(MountError::Parked);
    rig.picks_m31().await;

    assert!(rig.state.push_to.as_ref().unwrap().has_target(), "the arrow still works");
    let outcome = rig.state.mount.status().outcome;
    assert!(matches!(&outcome, Some(GotoOutcome::Failed { reason }) if reason.contains("unpark")), "{outcome:?}");
}

#[tokio::test]
async fn cancel_and_a_cleared_target_stop_the_mount_and_only_a_moving_one() {
    let rig = Rig::connected().await;
    rig.picks_m31().await;
    PushToService::cancel_solve(&rig.state).await.unwrap();
    assert_eq!(rig.mount.calls().last().unwrap(), "stop");

    PushToService::cancel_solve(&rig.state).await.unwrap();
    assert_eq!(rig.mount.calls().iter().filter(|call| *call == "stop").count(), 1, "nothing was under way");

    rig.picks_m31().await;
    PushToService::clear_target(&rig.state).await.unwrap();
    assert_eq!(rig.mount.calls().last().unwrap(), "stop");
}

/// Push-To calls a small shift drift and would never measure a small correction.
#[tokio::test]
async fn each_slew_is_solved_afresh_and_dates_the_arrow() {
    let rig = Rig::connected().await;
    let direction = PushDirection {
        angle_deg: 0.0,
        distance_deg: 12.0,
        direction_hint: DirectionHint::North,
        is_close: false,
        fov_deg: None,
        solved_camera: None,
        stale: false,
    };
    rig.picks_m31().await;
    rig.state.push_to_announcer.announce_direction(direction.clone());
    assert!(rig.state.push_to_announcer.direction().unwrap().stale, "where it was, not where it is");

    rig.mount.arrive();
    settle().await;
    assert_eq!(rig.push_to.restarts(), 1);
}

#[tokio::test]
async fn only_a_frame_begun_after_the_slew_is_a_fix() {
    let rig = Rig::connected().await;
    rig.push_to.solves_at(Some((10.5, 41.0)));
    rig.picks_m31().await;
    rig.mount.arrive();
    settle().await;
    let restarts = rig.push_to.restarts();

    let before = Taken { delivered_at: Instant::now(), exposure: Duration::from_secs(5) };
    rig.solves(before).await;
    assert!(!rig.mount.calls().iter().any(|call| call.starts_with("solved")), "{:?}", rig.mount.calls());
    assert_eq!(rig.push_to.restarts(), restarts + 1, "and the run still needs one");

    // `solve_frame` takes one frame a second.
    std::thread::sleep(crate::capture::solving::MIN_SOLVE_ATTEMPT_INTERVAL);
    rig.solves(Taken::now()).await;
    assert_eq!(rig.mount.calls().last().unwrap(), "solved 10.50 41.00");
}

#[tokio::test]
async fn a_run_waits_for_a_solve_only_when_one_can_come() {
    let rig = Rig::connected().await;
    let port = rig.mount.events();
    assert_eq!(port.centring().await, Centring::NoCamera);

    rig.state.settings.update(|settings| settings.exposure_us = 2_000_000);
    rig.state.set_capture_state(CaptureState::Capturing);
    assert_eq!(port.centring().await, Centring::Within(FIX_WAIT));

    rig.state.settings.update(|settings| settings.exposure_us = 300_000_000);
    assert_eq!(port.centring().await, Centring::Within(Duration::from_secs(900)), "three long subs");

    // The guide camera solves when one runs, as for Push-To, so its exposure counts.
    rig.state.settings.update(|settings| settings.guide_camera.exposure_us = 1_000_000);
    rig.state.set_guide_loop_running(true);
    assert_eq!(port.centring().await, Centring::Within(FIX_WAIT));

    let without = Rig::with(FakePushTo::default().without_a_solver());
    without.state.set_capture_state(CaptureState::Capturing);
    assert_eq!(without.mount.events().centring().await, Centring::NoSolver);
}

/// Nothing here activates the process licence, so this set answers nothing: as after a lapse.
#[tokio::test]
async fn stop_reaches_the_mount_after_the_licence_lapses() {
    let mut rig = Rig::connected().await;
    rig.picks_m31().await;

    let lapsed = rig.push_to.installed_in(Plugins::none().with_mount(Arc::new(rig.mount.clone())));
    let port = rig.mount.events();
    // The port holds the state weakly, so it can be taken apart and lapse.
    let mut state = Arc::try_unwrap(rig.state).unwrap_or_else(|_| panic!("the port kept the state alive"));
    state.plugins = lapsed;
    rig.state = Arc::new(state);
    MountService::init(&rig.state);
    assert!(!license::is_pro_active() && rig.state.plugins.mount().is_none(), "precondition: lapsed");

    assert!(!port.may_move(), "no more corrections");
    let unpark = MountService::unpark(&rig.state).await;
    assert_eq!(unpark, Err(MountError::PluginRequired));
    MountService::stop(&rig.state).await.unwrap();
    assert_eq!(rig.mount.calls().last().unwrap(), "stop");
}

#[tokio::test]
async fn community_refuses_every_use_and_stop_too() {
    let (state, _disk_writer) = AppState::new_for_testing();
    let state = Arc::new(state);
    let refused = Err(MountError::PluginRequired);
    assert_eq!(MountService::devices(&state).await, Err(MountError::PluginRequired));
    assert_eq!(MountService::connect(&state, "x", None).await, refused);
    assert_eq!(MountService::disconnect(&state).await, refused);
    assert_eq!(MountService::unpark(&state).await, refused);
    assert_eq!(MountService::set_site(&state, Site { latitude: 50.0, longitude: 20.0 }).await, refused);
    assert_eq!(MountService::stop(&state).await, refused);
}

#[tokio::test]
async fn the_telescope_is_remembered_until_it_is_disconnected() {
    let rig = Rig::connected().await;
    let remembered = || rig.state.settings.snapshot().mount.device.clone();
    assert_eq!(remembered().as_deref(), Some(FakeMount::DEVICE));

    rig.picks_m31().await;
    MountService::disconnect(&rig.state).await.unwrap();
    assert_eq!(rig.mount.calls()[2..], ["stop", "disconnect"], "a moving mount is stopped first");
    assert_eq!(remembered(), None);
    assert!(rig.state.mount.stop_handle().is_none());
}

#[tokio::test]
async fn startup_attaches_only_to_a_telescope_its_driver_still_holds() {
    let rig = Rig::new();
    rig.remembers(Some(FakeMount::DEVICE));
    assert!(MountService::attach(&rig.state, FakeMount::DEVICE).await);
    assert!(rig.mount.calls().is_empty(), "opening hardware nobody is standing by");

    rig.mount.held_by_its_driver();
    assert!(MountService::attach(&rig.state, FakeMount::DEVICE).await);
    assert_eq!(rig.mount.calls(), ["connect Fake Mount"]);
    assert!(!MountService::attach(&rig.state, "Another").await, "its driver may start later");
}

#[tokio::test]
async fn without_an_indi_server_it_says_where_to_choose_one() {
    let rig = Rig::new();
    rig.state.settings.update(|settings| settings.indi_server_mode = IndiServerMode::Off);
    assert_eq!(MountService::devices(&rig.state).await, Err(MountError::NoServer));
}

#[tokio::test]
async fn a_site_off_the_globe_is_not_sent() {
    let rig = Rig::connected().await;
    let refused = MountService::set_site(&rig.state, Site { latitude: 0.0, longitude: 0.0 }).await;
    assert!(matches!(refused, Err(MountError::InvalidRequest(_))));
    MountService::set_site(&rig.state, Site { latitude: 50.1, longitude: 19.9 }).await.unwrap();
    assert_eq!(rig.mount.calls().last().unwrap(), "site 50.1 19.9");
}

/// Nobody is left to stop a mount this process sent somewhere.
#[tokio::test]
async fn a_shutdown_stops_a_goto() {
    let rig = Rig::connected().await;
    rig.picks_m31().await;
    assert_eq!(rig.state.mount.status().run.unwrap().phase, GotoPhase::Slewing);
    CaptureService::shut_down(&rig.state, Duration::from_millis(100)).await;
    assert_eq!(rig.mount.calls().last().unwrap(), "stop");
}

/// Its run would end with the old link, and nothing would watch, or stop, what still moves.
#[tokio::test]
async fn connecting_again_stops_a_mount_on_its_way() {
    let rig = Rig::connected().await;
    rig.picks_m31().await;
    MountService::connect(&rig.state, FakeMount::DEVICE, None).await.unwrap();
    assert_eq!(rig.mount.calls()[2..], ["stop", "connect Fake Mount"]);
}

/// The listing takes seconds, and the observer does not wait for it.
#[tokio::test]
async fn startup_does_not_attach_over_what_the_observer_did_meanwhile() {
    let rig = Rig::new();
    rig.mount.held_by_its_driver();
    rig.remembers(None);
    assert!(MountService::attach(&rig.state, FakeMount::DEVICE).await, "forgotten by a Disconnect");
    assert!(rig.mount.calls().is_empty());

    MountService::connect(&rig.state, FakeMount::DEVICE, None).await.unwrap();
    assert!(MountService::attach(&rig.state, FakeMount::DEVICE).await);
    assert_eq!(rig.mount.calls(), ["connect Fake Mount"], "once, by hand");
}

/// The slew ends after the cancel: arming the solver then undid it, and locked the search
/// field again under an observer who had just freed it to pick something else.
#[tokio::test]
async fn a_cancelled_goto_does_not_start_solving_again() {
    let rig = Rig::connected().await;
    rig.picks_m31().await;
    PushToService::cancel_solve(&rig.state).await.unwrap();
    settle().await;
    assert_eq!(rig.push_to.restarts(), 0);
    assert_eq!(rig.push_to.cancels(), 2, "again at rest, where the shift reads as a push");

    rig.picks_m31().await;
    rig.mount.arrive();
    settle().await;
    assert_eq!(rig.push_to.restarts(), 1, "the next GoTo is solved as ever");
}

/// Stopping hardware is no Pro feature, whichever button asks for it.
#[tokio::test]
async fn cancel_and_disconnect_stop_the_mount_after_the_licence_lapses() {
    for disconnects in [false, true] {
        let mut rig = Rig::connected().await;
        rig.picks_m31().await;
        let lapsed = rig.push_to.installed_in(Plugins::none().with_mount(Arc::new(rig.mount.clone())));
        let mut state = Arc::try_unwrap(rig.state).unwrap_or_else(|_| panic!("the port kept the state alive"));
        state.plugins = lapsed;
        rig.state = Arc::new(state);
        if disconnects {
            let _ = MountService::disconnect(&rig.state).await;
        } else {
            let _ = PushToService::cancel_solve(&rig.state).await;
        }
        assert_eq!(rig.mount.calls().iter().filter(|call| *call == "stop").count(), 1, "disconnects: {disconnects}");
    }
}

/// The status bar's Stop: the observer finishes by hand, along an arrow from here.
#[tokio::test]
async fn a_stopped_goto_is_solved_where_it_stopped() {
    let rig = Rig::connected().await;
    rig.picks_m31().await;
    MountService::stop(&rig.state).await.unwrap();
    settle().await;
    assert_eq!((rig.push_to.restarts(), rig.push_to.cancels()), (1, 0));
}

/// Its moving stars would lift a cancel, and a solve of it is no fix.
#[tokio::test]
async fn a_frame_from_the_way_there_is_not_offered_to_the_solver() {
    let rig = Rig::connected().await;
    rig.state.set_push_to_has_target(true);
    let rt = tokio::runtime::Handle::current();
    let offer = |taken| {
        let frame = Arc::new(Frame::filled(8, 8, 1, 0.1).unwrap());
        offer_plate_solve(&rig.state, &rt, frame, SolveSource::Main, taken)
    };
    rig.picks_m31().await;
    assert!(!offer(Taken::now()), "moving");
    rig.mount.arrive();
    assert!(!offer(Taken { delivered_at: Instant::now(), exposure: Duration::from_secs(5) }), "begun on the way");
    assert!(offer(Taken::now()));
}
