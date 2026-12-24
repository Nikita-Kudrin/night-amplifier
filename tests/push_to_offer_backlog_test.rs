//! Frames offered to Push-To must never queue, and a long solve must not starve the watch.
//!
//! Review of a2f89e5 (2026-09-16): offers were spawned as tasks on a two-worker runtime,
//! and cadence floors stamped only when an offer ran `try_begin_*`. With a solve and a
//! watch both inside synchronous detection, every offer past a floor queued with a full
//! frame — 2026-09-14's guide frames are ~50 MB — 27 of 32 alive at once, the oldest 5.7s
//! stale by the time it reached the plugin. `push_to_tasks` now hands a frame only to an
//! idle consumer. One test, in its own binary, mirrors `push_to_runtime_isolation_test`.

use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use night_amplifier::frame::Frame;
use night_amplifier::plugins::Plugins;
use night_amplifier::push_to::testing::FakePushTo;
use night_amplifier::session::capture::solving::{
    offer_plate_solve, plate_solve_available, SolveSource, Taken,
};
use night_amplifier::session::services::PushToState;
use night_amplifier::session::state::AppState;

/// Slow detection on a busy board: longer than both cadence floors.
const BLOCK: Duration = Duration::from_millis(2500);

/// A 0.1 s guide exposure.
const FRAME_INTERVAL: Duration = Duration::from_millis(100);

const RUN_FOR: Duration = Duration::from_secs(8);

/// Offer times, indexed by the value every pixel of that offer's frame carries.
type OfferTimes = Arc<Mutex<Vec<Instant>>>;

/// The guide loop's offer, exactly: check availability, then offer a fresh frame.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn offers_never_queue_behind_busy_push_to_tasks() {
    let offered_at: OfferTimes = Arc::default();
    let worst_age = Arc::new(Mutex::new(Duration::ZERO));
    let plugin = FakePushTo::default().with_target();
    let (offers, worst) = (Arc::clone(&offered_at), Arc::clone(&worst_age));
    plugin.on_frame(move |frame| {
        let age = offers.lock().unwrap()[frame.data()[0] as usize].elapsed();
        {
            let mut worst = worst.lock().unwrap();
            *worst = (*worst).max(age);
        }
        std::thread::sleep(BLOCK);
    });

    let (mut state, _disk_writer) = AppState::new_for_testing();
    state.plugins = plugin.installed_in(Plugins::none()).always_licensed();
    state.push_to = Some(PushToState::default());
    let state = Arc::new(state);
    state.set_push_to_has_target(true);

    let rt = tokio::runtime::Handle::current();
    let mut live: Vec<Weak<Frame>> = Vec::new();
    let mut peak_live = 0;
    let started = Instant::now();
    while started.elapsed() < RUN_FOR {
        if plate_solve_available(&state, SolveSource::Main) {
            let index = {
                let mut offered = offered_at.lock().unwrap();
                offered.push(Instant::now());
                offered.len() - 1
            };
            let frame = Arc::new(Frame::from_f32_vec(vec![index as f32; 16], 4, 4, 1).unwrap());
            live.push(Arc::downgrade(&frame));
            offer_plate_solve(&state, &rt, frame, SolveSource::Main, Taken::now());
        }
        live.retain(|frame| frame.strong_count() > 0);
        peak_live = peak_live.max(live.len());
        tokio::time::sleep(FRAME_INTERVAL).await;
    }

    let worst_age = *worst_age.lock().unwrap();
    eprintln!(
        "offers={} peak live frames={peak_live} worst age at the plugin={worst_age:?}",
        offered_at.lock().unwrap().len()
    );
    // One frame in the solve, one in the watch.
    assert!(peak_live <= 2, "{peak_live} offered frames were alive at once");
    assert!(
        worst_age < Duration::from_secs(1),
        "the plugin was handed a frame {worst_age:?} after it was offered"
    );
    assert!(
        plugin.watched() >= 1,
        "the movement watch never saw a frame while the solve held its task"
    );
}
