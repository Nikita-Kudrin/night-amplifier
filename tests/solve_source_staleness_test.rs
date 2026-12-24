//! Whether a plate-solve dispatch survives a rig switch after `plate_solve_available` approved the frame.
//!
//! Review of `656e367`/`1c8fa0e` (2026-09-05): the shared `MovementDetector` doesn't
//! know which camera's frame it's scoring, so a frame in flight during a guide
//! connect/disconnect read as the new rig having moved, aborting a fresh solve.
//! `solve_frame`/`watch_frame` now re-check `SolveSource::is_active` before dispatch,
//! not just once at the gate. The plugin is handed to each test state
//! (`AppState::plugins`), so nothing process-wide changes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use night_amplifier::frame::Frame;
use night_amplifier::plugins::Plugins;
use night_amplifier::push_to::testing::FakePushTo;
use night_amplifier::session::capture::solving::{solve_frame, watch_frame, SolveSource, Taken};
use night_amplifier::session::services::PushToState;
use night_amplifier::session::state::AppState;

fn tiny_frame() -> Arc<Frame> {
    Arc::new(Frame::from_f32_vec(vec![0.1f32; 4 * 4], 4, 4, 1).unwrap())
}

/// A fresh app state with a `PushToState` claiming the solve slot, so `watch_frame`
/// finds a solve to watch.
async fn state_mid_solve(plugins: &Plugins) -> Arc<AppState> {
    // No raw frames are queued in this test, so the writer half can simply drop —
    // nothing needs it running.
    let (mut state, _disk_writer) = AppState::new_for_testing();
    state.plugins = plugins.clone();

    let push_to = PushToState::default();
    let latch = push_to
        .try_begin_solve(Instant::now(), Duration::ZERO)
        .expect("a fresh state has nothing to contend with");
    // Leaked rather than bound to a variable this function keeps: `SolveLatch::drop`
    // releases the slot, and this state must read as "solving" for as long as the
    // test holds onto it, which outlives this function's own scope.
    std::mem::forget(latch);
    state.push_to = Some(push_to);
    Arc::new(state)
}

/// A fresh app state with nothing running yet, so `solve_frame` starts a solve.
async fn state_ready_to_solve(plugins: &Plugins) -> Arc<AppState> {
    let (mut state, _disk_writer) = AppState::new_for_testing();
    state.plugins = plugins.clone();
    state.push_to = Some(PushToState::default());
    Arc::new(state)
}

/// Poll for up to a second for the solve to reach the plugin.
async fn wait_for_an_offer(plugin: &FakePushTo) {
    for _ in 0..100 {
        if plugin.offered() > 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("no frame reached the plugin");
}

#[tokio::test]
async fn a_rig_switch_between_the_gate_and_the_dispatch_drops_the_stale_frame() {
    let plugin = FakePushTo::default().with_target();
    let plugins = plugin.installed_in(Plugins::none()).always_licensed();

    let frame = tiny_frame();

    // ---- watch arm: the source is still active — dispatch reaches the plugin ------
    let state = state_mid_solve(&plugins).await;
    state.set_guide_loop_running(false); // Main is the active source

    watch_frame(&state, Arc::clone(&frame), SolveSource::Main).await;
    assert_eq!(
        plugin.watched(),
        1,
        "the active source's frame must still reach the watch"
    );

    // ---- watch arm: the source went stale before watch_frame even started ---------
    let state = state_mid_solve(&plugins).await;
    // The guide camera connects in the gap between the caller's `plate_solve_available`
    // check and this call — exactly the race the fix closes.
    state.set_guide_loop_running(true);

    watch_frame(&state, Arc::clone(&frame), SolveSource::Main).await;
    assert_eq!(
        plugin.watched(),
        1,
        "a frame from the outgoing camera must not reach the watch once the rig has \
         changed underneath it"
    );

    // ---- solve arm: the source is active throughout — dispatch reaches the plugin -
    let state = state_ready_to_solve(&plugins).await;
    state.set_guide_loop_running(false);

    solve_frame(&state, Arc::clone(&frame), SolveSource::Main, Taken::now()).await;
    wait_for_an_offer(&plugin).await;

    // ---- solve arm: the rig changes while `get_status` is in flight ---------------
    // The gap unique to this arm: claiming the slot and dispatching into
    // `process_new_frame` cross `get_status().await`, which can outlast a rig switch that
    // lands in between.
    let state = state_ready_to_solve(&plugins).await;
    state.set_guide_loop_running(false);
    let flip_state = Arc::clone(&state);
    plugin.on_status(move || flip_state.set_guide_loop_running(true));

    solve_frame(&state, Arc::clone(&frame), SolveSource::Main, Taken::now()).await;
    assert_eq!(
        plugin.offered(),
        1,
        "a rig change discovered while `get_status` was in flight must still drop the \
         frame instead of dispatching it"
    );
}
