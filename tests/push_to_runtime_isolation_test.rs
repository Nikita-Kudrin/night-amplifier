//! Push-To's work must not run on the server's runtime. 2026-09-14: star detection,
//! the luminance projection, and the FITS write ran synchronously inside the plugin's
//! async calls, on the runtime workers every lock and socket of the server waits on —
//! guide camera stalls began during bursts of solves. `solving::offer_plate_solve` now
//! hands it to Push-To's own task threads (`push_to_tasks`); the fake plugin holds its
//! thread the way that work does and the test watches whether the server notices. The
//! plugin is the test state's own (`AppState::plugins`), so nothing process-wide changes.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use night_amplifier::frame::Frame;
use night_amplifier::plugins::Plugins;
use night_amplifier::push_to::testing::FakePushTo;
use night_amplifier::session::capture::solving::{offer_plate_solve, SolveSource, Taken};
use night_amplifier::session::services::PushToState;
use night_amplifier::session::state::AppState;

/// How long the fake plugin holds its thread: a detection plus a FITS write on the Pi.
const BLOCK: Duration = Duration::from_millis(600);

/// The server-side heartbeat's period.
const TICK: Duration = Duration::from_millis(20);

/// One worker on the server's side, so a single blocked task would show as a heartbeat
/// falling behind by the whole block.
#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn push_to_work_never_holds_the_servers_runtime() {
    // Pushed once the block is over, so a name here is a call that ended.
    let threads = Arc::new(Mutex::new(Vec::new()));
    let plugin = FakePushTo::default().with_target();
    let ran_on = Arc::clone(&threads);
    plugin.on_frame(move |_| {
        std::thread::sleep(BLOCK);
        ran_on.lock().unwrap().push(std::thread::current().name().unwrap_or("unnamed").to_string());
    });

    let (mut state, _disk_writer) = AppState::new_for_testing();
    state.plugins = plugin.installed_in(Plugins::none()).always_licensed();
    state.push_to = Some(PushToState::default());
    let state = Arc::new(state);

    let heartbeat = tokio::spawn(async {
        let mut worst = Duration::ZERO;
        let mut due = tokio::time::Instant::now();
        for _ in 0..(BLOCK * 2).as_millis() / TICK.as_millis() {
            due += TICK;
            tokio::time::sleep_until(due).await;
            worst = worst.max(tokio::time::Instant::now().saturating_duration_since(due));
        }
        worst
    });

    let frame = Arc::new(Frame::from_f32_vec(vec![0.1f32; 16], 4, 4, 1).unwrap());
    assert!(
        offer_plate_solve(&state, &tokio::runtime::Handle::current(), frame, SolveSource::Main, Taken::now()),
        "an idle Push-To task must take the frame"
    );

    let worst = heartbeat.await.expect("the heartbeat task");
    let deadline = Instant::now() + Duration::from_secs(5);
    while threads.lock().unwrap().is_empty() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let threads = threads.lock().unwrap().clone();
    assert_eq!(threads.len(), 1, "the offer must still reach the plugin");
    assert!(
        threads.iter().all(|name| name.starts_with("push-to")),
        "Push-To's work ran on {threads:?}"
    );
    assert!(
        worst < BLOCK / 2,
        "the server's runtime fell {worst:?} behind while Push-To worked"
    );
}
