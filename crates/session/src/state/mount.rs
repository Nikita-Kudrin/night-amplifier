//! The connected mount as the session knows it: what clients were last told, when it last
//! slewed, and the Stop kept for it.
//!
//! The slew window is what the capture pipeline reads: a sub exposed while the mount moved
//! belongs to no stack, and a plate solve of one says where the scope no longer points.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tokio::sync::broadcast;

use night_amplifier_core::mount::{MountStatus, MountStop};

use crate::events::ServerEvent;

/// Clients hear of a position this often at most while the mount slews.
const POSITION_INTERVAL: Duration = Duration::from_millis(500);
/// An idle mount's position is news only past this: untracked, it drifts all night.
const IDLE_DRIFT_DEG: f64 = 0.05;

/// What becomes of a sub, given when the mount last slewed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubVerdict {
    Stack,
    /// Exposed, at least in part, while the mount was asked to move and may refuse: the
    /// stack waits.
    Hold,
    /// The same once it moved: the stack is finished.
    Leave,
    /// The first sub of where the mount went: the old stack is another field.
    Restart,
}

#[derive(Default)]
struct Slews {
    /// How many have moved the mount: one it refused leaves the stack as it was.
    count: u64,
    /// From the command to the end.
    under_way: bool,
    /// This one has moved it.
    moved: bool,
    ended: Option<Instant>,
    /// The observer cancelled: where it stops is not solved.
    cancelled: bool,
}

#[derive(Default)]
struct Announced {
    status: MountStatus,
    sent: MountStatus,
    sent_at: Option<Instant>,
}

pub struct MountControl {
    announced: Mutex<Announced>,
    slews: Mutex<Slews>,
    /// Outlives a lapsed licence, unlike the plugin: see [`MountStop`].
    stop: Mutex<Option<Arc<dyn MountStop>>>,
    events: broadcast::Sender<ServerEvent>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl MountControl {
    pub fn new(events: broadcast::Sender<ServerEvent>) -> Self {
        Self { announced: Mutex::default(), slews: Mutex::default(), stop: Mutex::default(), events }
    }

    pub fn status(&self) -> MountStatus {
        lock(&self.announced).status.clone()
    }

    pub fn event(&self) -> ServerEvent {
        ServerEvent::MountStatus { status: self.status() }
    }

    /// Records `status` and announces it from under the lock, unless only the position
    /// changed and clients heard of one a moment ago.
    pub fn report(&self, status: MountStatus) {
        let mut announced = lock(&self.announced);
        announced.status = status;
        if !is_news(&announced) {
            return;
        }
        announced.sent = announced.status.clone();
        announced.sent_at = Some(Instant::now());
        let _ = self.events.send(ServerEvent::MountStatus { status: announced.status.clone() });
    }

    pub fn slew_started(&self) {
        let mut slews = lock(&self.slews);
        slews.under_way = true;
        slews.moved = false;
        slews.cancelled = false;
    }

    pub fn slew_moved(&self) {
        let mut slews = lock(&self.slews);
        slews.count += u64::from(!slews.moved);
        slews.moved = true;
    }

    /// Whether where it stopped is to be solved: not after a [`Self::cancelled`].
    pub fn slew_ended(&self) -> bool {
        let mut slews = lock(&self.slews);
        slews.under_way = false;
        slews.moved = false;
        slews.ended = Some(Instant::now());
        !std::mem::take(&mut slews.cancelled)
    }

    /// The observer cancelled the GoTo under way, rather than only stopping it.
    pub fn cancelled(&self) {
        lock(&self.slews).cancelled = true;
    }

    /// A target was picked: whatever was cancelled before it, this one is to be solved.
    pub fn target_picked(&self) {
        lock(&self.slews).cancelled = false;
    }

    /// Whether a sub handed over at `delivered_at` began after the last slew had ended. The
    /// end is stamped once the mount has been still for a second, which covers the readout
    /// between the exposure's end and its delivery.
    pub fn exposed_since_slew(&self, delivered_at: Instant, exposure: Duration) -> bool {
        exposed_since(&lock(&self.slews), delivered_at, exposure)
    }

    /// The slews a stack starting now has behind it, for [`Self::verdict`].
    pub fn slews_seen(&self) -> u64 {
        let slews = lock(&self.slews);
        slews.count - u64::from(slews.moved)
    }

    /// What a sub is to the stack that has `seen` this many slews; a restart catches up.
    pub fn verdict(&self, seen: &mut u64, delivered_at: Instant, exposure: Duration) -> SubVerdict {
        let slews = lock(&self.slews);
        if slews.count == *seen {
            return if slews.under_way { SubVerdict::Hold } else { SubVerdict::Stack };
        }
        if !exposed_since(&slews, delivered_at, exposure) {
            return SubVerdict::Leave;
        }
        *seen = slews.count;
        SubVerdict::Restart
    }

    pub fn keep_stop(&self, stop: Arc<dyn MountStop>) {
        *lock(&self.stop) = Some(stop);
    }

    pub fn forget_stop(&self) {
        *lock(&self.stop) = None;
    }

    pub fn stop_handle(&self) -> Option<Arc<dyn MountStop>> {
        lock(&self.stop).clone()
    }
}

fn exposed_since(slews: &Slews, delivered_at: Instant, exposure: Duration) -> bool {
    !slews.under_way && slews.ended.is_none_or(|ended| delivered_at >= ended + exposure)
}

fn is_news(announced: &Announced) -> bool {
    let (now, sent) = (&announced.status, &announced.sent);
    let still = |status: &MountStatus| {
        let run = status.run.map(|run| (run.phase, run.correction));
        (run, MountStatus { position: None, run: None, ..status.clone() })
    };
    if still(now) != still(sent) {
        return true;
    }
    if now.run.is_some() {
        return now != sent && announced.sent_at.is_none_or(|at| at.elapsed() >= POSITION_INTERVAL);
    }
    match (now.position, sent.position) {
        (Some(now), Some(sent)) => {
            let ra = (now.ra_degrees - sent.ra_degrees + 540.0).rem_euclid(360.0) - 180.0;
            ra.abs() > IDLE_DRIFT_DEG || (now.dec_degrees - sent.dec_degrees).abs() > IDLE_DRIFT_DEG
        }
        (now, sent) => now != sent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use night_amplifier_core::mount::{GotoPhase, GotoRun, MountLink, SkyPosition};

    const SUB: Duration = Duration::from_millis(100);

    fn control() -> (MountControl, broadcast::Receiver<ServerEvent>) {
        let (tx, rx) = broadcast::channel(16);
        (MountControl::new(tx), rx)
    }

    #[test]
    fn without_a_slew_every_sub_stacks() {
        let (mount, _rx) = control();
        let mut seen = mount.slews_seen();
        assert!(mount.exposed_since_slew(Instant::now(), SUB));
        assert_eq!(mount.verdict(&mut seen, Instant::now(), SUB), SubVerdict::Stack);
    }

    /// A long sub begun before a short correction was delivered after it: taken as the new
    /// reference, the stack and the next solve would sit on the old position.
    #[test]
    fn only_a_sub_begun_after_the_slew_restarts_the_stack() {
        let (mount, _rx) = control();
        let mut seen = mount.slews_seen();
        mount.slew_started();
        assert_eq!(mount.verdict(&mut seen, Instant::now(), SUB), SubVerdict::Hold, "it may refuse yet");
        mount.slew_moved();
        assert_eq!(mount.verdict(&mut seen, Instant::now(), SUB), SubVerdict::Leave, "moving");
        mount.slew_ended();
        let ended = Instant::now();

        assert_eq!(mount.verdict(&mut seen, ended + SUB / 2, SUB), SubVerdict::Leave, "begun before the end");
        assert!(!mount.exposed_since_slew(ended + SUB / 2, SUB));
        assert_eq!(mount.verdict(&mut seen, ended + SUB * 2, SUB), SubVerdict::Restart);
        assert_eq!(mount.verdict(&mut seen, ended + SUB * 3, SUB), SubVerdict::Stack, "once a slew");
    }

    #[test]
    fn a_slew_wholly_between_two_subs_still_restarts_the_stack() {
        let (mount, _rx) = control();
        let mut seen = mount.slews_seen();
        mount.slew_started();
        mount.slew_moved();
        mount.slew_ended();
        assert_eq!(mount.verdict(&mut seen, Instant::now() + SUB * 2, SUB), SubVerdict::Restart);
    }

    /// Behind a limit only the mount knows of: an hour of stack was ended for it.
    #[test]
    fn a_slew_the_mount_refused_leaves_the_stack() {
        let (mount, _rx) = control();
        let mut seen = mount.slews_seen();
        mount.slew_started();
        assert_eq!(mount.verdict(&mut seen, Instant::now(), SUB), SubVerdict::Hold);
        mount.slew_ended();
        assert_eq!(mount.verdict(&mut seen, Instant::now(), SUB), SubVerdict::Stack);
    }

    /// The second takes over without an end between: it moved, whatever the second does.
    #[test]
    fn a_slew_that_took_over_from_one_that_moved_still_restarts_the_stack() {
        let (mount, _rx) = control();
        let mut seen = mount.slews_seen();
        mount.slew_started();
        mount.slew_moved();
        mount.slew_started();
        assert_eq!(mount.verdict(&mut seen, Instant::now(), SUB), SubVerdict::Leave);
        mount.slew_ended();
        assert_eq!(mount.verdict(&mut seen, Instant::now() + SUB * 2, SUB), SubVerdict::Restart);
    }

    #[test]
    fn only_a_cancelled_slew_ends_unsolved_and_a_new_pick_forgets_it() {
        let (mount, _rx) = control();
        mount.slew_started();
        assert!(mount.slew_ended());
        mount.slew_started();
        mount.cancelled();
        assert!(!mount.slew_ended());
        mount.slew_started();
        mount.cancelled();
        mount.target_picked();
        assert!(mount.slew_ended());
    }

    #[test]
    fn a_stack_starting_during_a_slew_waits_for_its_end() {
        let (mount, _rx) = control();
        mount.slew_started();
        mount.slew_moved();
        let mut seen = mount.slews_seen();
        assert_ne!(mount.verdict(&mut seen, Instant::now(), SUB), SubVerdict::Stack);
        mount.slew_ended();
        assert_eq!(mount.verdict(&mut seen, Instant::now() + SUB * 2, SUB), SubVerdict::Restart);
    }

    fn at(ra_degrees: f64) -> Option<SkyPosition> {
        Some(SkyPosition { ra_degrees, dec_degrees: 40.0 })
    }

    #[test]
    fn an_idle_mount_is_announced_when_it_changes_not_as_it_drifts() {
        let (mount, mut rx) = control();
        let status = MountStatus { link: MountLink::Connected, position: at(359.99), ..Default::default() };
        mount.report(status.clone());
        assert!(matches!(rx.try_recv(), Ok(ServerEvent::MountStatus { .. })));

        mount.report(MountStatus { position: at(0.01), ..status.clone() });
        assert!(rx.try_recv().is_err(), "0.02 degrees across RA 0 is no news");
        assert_eq!(mount.status().position, at(0.01), "but is recorded for a sync");
        mount.report(MountStatus { position: at(0.2), ..status.clone() });
        assert!(rx.try_recv().is_ok());
        mount.report(MountStatus { parked: true, position: at(0.2), ..status });
        assert!(rx.try_recv().is_ok());
    }

    #[test]
    fn a_slew_is_announced_twice_a_second_and_its_phases_at_once() {
        let (mount, mut rx) = control();
        let run = |phase, remaining_deg| MountStatus {
            run: Some(GotoRun { phase, correction: 0, max_corrections: 3, remaining_deg }),
            ..Default::default()
        };
        mount.report(run(GotoPhase::Slewing, 12.0));
        mount.report(run(GotoPhase::Slewing, 11.0));
        mount.report(run(GotoPhase::Checking, 0.0));
        let mut sent = 0;
        while rx.try_recv().is_ok() {
            sent += 1;
        }
        assert_eq!(sent, 2, "the start and the arrival, not the position between");
    }
}
