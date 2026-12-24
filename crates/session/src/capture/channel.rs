//! Channel message types for the decoupled capture pipeline
//!
//! The capture pipeline is decomposed into four independent tasks connected
//! by bounded MPSC channels:
//!
//! - **CaptureTask** → `CapturedFrame` → **StackingTask** and **StorageTask**
//! - **StackingTask** → `StackedFrame` → **RenderTask**
//!
//! `Arc<Frame>` is used to share frame data between the stacking and storage
//! channels without memory duplication.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, OnceLock};
use std::time::Instant;

use night_amplifier_core::camera::RawFrame;
use night_amplifier_core::frame::Frame;
use night_amplifier_core::telemetry::metrics as telemetry_metrics;
use crate::state::{CaptureSettings, ConnectedCameraInfo};

/// How many messages one pipeline channel holds that its consumer hasn't taken yet.
/// `SyncSender` exposes no length, so this tracks it: incremented *before* a send,
/// decremented per message taken — which [`depth_channel`]'s two ends do, so that no
/// producer or consumer can get the order wrong. Stacking→render reads it to decide whether to build
/// a display copy at all (`MasterStack::compute()`'s copy is 434MB read + 108MB
/// written on a 3008² colour stack); capture channels only *report* depth. Increment
/// leads the send so the count never sits below true depth: undercounting the render
/// channel is unrecoverable (`want_display` is `pending() == 0`, stalling the stacking
/// task forever), so overcounting is preferred — one skipped copy, corrected next iteration.
#[derive(Clone, Debug, Default)]
pub struct QueueDepth(Arc<AtomicUsize>);

impl QueueDepth {
    /// Messages queued on this channel and not yet picked up.
    pub fn pending(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }

    /// Claim a slot, before attempting the send that fills it.
    pub fn sent(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }

    /// Claim the only slot of a channel whose consumer takes one message at a time:
    /// succeeds only when nothing is queued or being handled. A compare-and-swap, so two
    /// producers racing for an idle consumer cannot both hand it a message.
    pub fn try_claim_idle(&self) -> bool {
        self.0
            .compare_exchange(0, 1, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
    }

    /// Give a slot back: one message taken off the channel, or one send that did not
    /// happen.
    ///
    /// Saturating, because the count is advisory and a decrement racing a reset must not
    /// wrap into billions and pin the stacking task into never computing again.
    pub fn taken(&self) {
        self.0
            .update(Ordering::Relaxed, Ordering::Relaxed, |n| n.saturating_sub(1));
    }
}

/// A bounded channel whose two ends keep its [`QueueDepth`]. `name` is what telemetry
/// calls it.
pub fn depth_channel<T>(name: &'static str, capacity: usize) -> (DepthSender<T>, DepthReceiver<T>) {
    let (tx, rx) = mpsc::sync_channel(capacity);
    let depth = QueueDepth::default();
    (DepthSender { tx, depth: depth.clone(), name, capacity }, DepthReceiver { rx, depth })
}

/// What became of a message offered without waiting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offered {
    Queued,
    /// The queue is full; the message is dropped.
    Full,
    /// The receiver is gone, and so is the message.
    Closed,
}

/// The sending end of a [`depth_channel`].
pub struct DepthSender<T> {
    tx: mpsc::SyncSender<T>,
    depth: QueueDepth,
    name: &'static str,
    capacity: usize,
}

impl<T> DepthSender<T> {
    /// Queues `message`, waiting for room; `false` once the receiver is gone.
    pub fn send(&self, message: T) -> bool {
        self.depth.sent();
        let sent = self.tx.send(message).is_ok();
        if !sent {
            self.depth.taken();
        }
        sent
    }

    /// Queues `message` if there is room. Counted *before* it is offered, and given back if
    /// it was not taken: `try_send` makes it visible at once, so counting after left a window
    /// where the receiver took it against a zero count, and the sender's own count then stood
    /// one above truth for the rest of the session. Over-counting costs at most one skipped
    /// display copy.
    pub fn offer(&self, message: T) -> Offered {
        self.depth.sent();
        let offered = match self.tx.try_send(message) {
            Ok(()) => return Offered::Queued,
            Err(mpsc::TrySendError::Full(_)) => Offered::Full,
            Err(mpsc::TrySendError::Disconnected(_)) => Offered::Closed,
        };
        self.depth.taken();
        offered
    }

    /// Whether the receiver has taken everything queued.
    pub fn is_idle(&self) -> bool {
        self.depth.pending() == 0
    }

    /// Tells telemetry how full the queue is: a depth that sits at the ceiling says the stage
    /// behind it is slow, one that spikes and drains that it stalled once.
    pub fn report_depth(&self) {
        telemetry_metrics::record_pipeline_queue_depth(self.name, self.depth.pending() as u64, self.capacity as u64);
    }
}

/// The receiving end of a [`depth_channel`]. A message counts as taken once it is off the
/// channel, before any work on it.
pub struct DepthReceiver<T> {
    rx: mpsc::Receiver<T>,
    depth: QueueDepth,
}

impl<T> DepthReceiver<T> {
    /// The next message, waiting for one; `None` once every sender is gone and the queue empty.
    pub fn recv(&self) -> Option<T> {
        self.counted(self.rx.recv().ok())
    }

    /// [`Self::recv`], given up on after `patience`.
    #[cfg(test)]
    pub(crate) fn recv_timeout(&self, patience: std::time::Duration) -> Option<T> {
        self.counted(self.rx.recv_timeout(patience).ok())
    }

    /// The next message, if one is queued.
    pub fn try_recv(&self) -> Option<T> {
        self.counted(self.rx.try_recv().ok())
    }

    fn counted(&self, message: Option<T>) -> Option<T> {
        message.inspect(|_| self.depth.taken())
    }
}

/// Ceiling on the memory budget for in-flight frame queues, whatever the host has.
///
/// The budget itself is [`frame_queue_budget_bytes`]: the smaller of a fifth of RAM
/// and this. It used to be a flat 2 GB — a quarter of an 8 GB Pi 5, half of a 4 GB one
/// — and the queues aren't the only claim on that memory: a 3008x3008 colour stack
/// holds a 434 MB accumulator, allocates a 108 MB frame per `MasterStack::compute()`,
/// and the warp/denoise paths take their own scratch on top. On a 4 GB board with a
/// 9 MP sensor that combination is an OOM risk, not merely a swapping one.
pub const FRAME_QUEUE_BUDGET_CAP: usize = 1024 * 1024 * 1024;

/// Budget when the host's RAM cannot be determined.
///
/// Deliberately below the cap: an unknown host is more likely to be small than large,
/// and this is still half of the 2 GB constant it replaces.
const UNKNOWN_MEMORY_BUDGET: usize = 512 * 1024 * 1024;

/// Never go below this, whatever the host reports.
///
/// Mostly cosmetic — the `[2, 256]` clamp in [`capacity_within`] is the real floor —
/// but it keeps a misparsed or absurdly small `MemTotal` from being logged as a
/// zero-byte budget.
const MIN_BUDGET: usize = 64 * 1024 * 1024;

/// Fraction of installed RAM the queues may claim, as a divisor.
const BUDGET_DIVISOR: usize = 5;

/// The three channels the budget is shared across: capture→stacking,
/// capture→storage, stacking→render.
const PIPELINE_CHANNELS: usize = 3;

/// Memory budget for in-flight frame queues on this host.
///
/// `min(MemTotal / 5, 1 GiB)`, floored at 64 MiB, or 512 MiB when `MemTotal` cannot be
/// read. Resolved once, since the probe reads a file and the value cannot change for
/// the life of the process. `MemTotal` rather than `MemAvailable` on purpose: available
/// memory moves with whatever else is on the board, so two capture sessions started
/// minutes apart would size their channels differently and a field queue-depth report
/// would not be reproducible.
pub fn frame_queue_budget_bytes() -> usize {
    static BUDGET: OnceLock<usize> = OnceLock::new();
    *BUDGET.get_or_init(|| budget_for(read_mem_total_bytes()))
}

/// [`frame_queue_budget_bytes`] for a given `MemTotal`, split out so the policy can be
/// tested against hosts this machine is not.
fn budget_for(mem_total_bytes: Option<usize>) -> usize {
    let budget = match mem_total_bytes {
        Some(total) => (total / BUDGET_DIVISOR).min(FRAME_QUEUE_BUDGET_CAP),
        None => UNKNOWN_MEMORY_BUDGET,
    };
    budget.max(MIN_BUDGET)
}

/// Installed RAM in bytes, or `None` where it cannot be read.
///
/// No `cfg(target_os)`: a host without `/proc/meminfo` fails the read and lands on the
/// unknown-memory path, which is the same answer the cfg would have given.
fn read_mem_total_bytes() -> Option<usize> {
    parse_mem_total(&std::fs::read_to_string("/proc/meminfo").ok()?)
}

/// Pull `field` (`MemTotal`, `MemAvailable`…) out of `/proc/meminfo` content, in
/// bytes. Split out from the read so the parser is testable on any host.
///
/// The unit is checked rather than assumed: `/proc/meminfo` has always reported kB,
/// but silently treating an unrecognised suffix as kB would misread the budget by a
/// factor of 1024 in whichever direction the kernel moved, so reporting "unknown" is
/// the safe failure. The arithmetic runs in `u64` and saturates back to `usize`,
/// since a 32-bit ARM build cannot hold a large `kB` value scaled by 1024.
pub(crate) fn parse_meminfo_bytes(meminfo: &str, field: &str) -> Option<usize> {
    let line = meminfo
        .lines()
        .find_map(|line| line.strip_prefix(field)?.strip_prefix(':'))?;
    let mut fields = line.split_whitespace();
    let value: u64 = fields.next()?.parse().ok()?;
    match fields.next() {
        Some("kB") => Some(value.saturating_mul(1024).try_into().unwrap_or(usize::MAX)),
        _ => None,
    }
}

fn parse_mem_total(meminfo: &str) -> Option<usize> {
    parse_meminfo_bytes(meminfo, "MemTotal")
}

/// Frames that fit in one channel's share of `budget`, clamped to `[2, 256]`.
///
/// The lower clamp overrides the budget rather than respecting it, and has to: the
/// probe frame is sent into the stacking and storage channels before their consumer
/// threads are spawned, so a capacity that could reach zero would deadlock the start of
/// every session. Worst case on a 9 MP OSC sensor is two 18 MB raw frames in each of
/// the two capture channels plus two 108 MB display frames, ~288 MB, which every board
/// this runs on can hold.
fn capacity_within(budget: usize, frame_memory_bytes: usize) -> usize {
    let per_channel_budget = budget / PIPELINE_CHANNELS;
    let capacity = per_channel_budget / frame_memory_bytes.max(1);
    capacity.clamp(2, 256)
}

/// Longest the capture→stacking channel may hold buffered sky, in microseconds. Memory
/// budget alone answers "how many frames fit", not what an observer cares about: a
/// deeper queue doesn't fix a throughput deficit, it just runs the stack further behind
/// the shutter for the same drop rate (memory alone puts 19 frames / 2.9s of lag on a
/// 20-core, 62.5GiB host at 152ms exposures). Two seconds is what a live view can
/// absorb without visibly trailing the mount.
const MAX_STACKING_QUEUE_LATENCY_US: u64 = 2_000_000;

/// Channel depths for one capture session, one per channel the pipeline runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PipelineCapacities {
    /// Depth of the capture→stacking `CapturedFrame` channel.
    ///
    /// Bounded by [`MAX_STACKING_QUEUE_LATENCY_US`] as well as by memory: every frame
    /// queued here is a frame of lag between the shutter and the live view.
    pub stacking: usize,
    /// Depth of the capture→storage `CapturedFrame` channel.
    ///
    /// Memory only. Depth here is disk backlog, not lag — nobody is watching the FITS
    /// files land, and a frame dropped for want of a slot is lost sky that no amount of
    /// promptness recovers.
    pub storage: usize,
    /// Depth of the stacking→render `StackedFrame` channel.
    ///
    /// Memory only, and largely academic: `QueueDepth` gates the stacking task to one
    /// in-flight display frame, so this is a ceiling rather than an operating point.
    pub render: usize,
}

/// Size each channel from the payload it actually carries, and the stacking channel
/// from the latency it would introduce too. Capture channels move `Arc<RawFrame>`
/// (18MB for 9MP 16-bit); the render channel moves a debayered f32 `Frame` (108MB
/// colour). Sizing all three from the display frame (the old approach) made the raw
/// channels 6x shallower than intended; sizing from the raw frame would overcommit
/// render by as much the other way. Both capture channels are charged the full raw
/// size despite sharing one `Arc`, so real footprint is at most what this budgets.
pub fn pipeline_capacities(
    raw_bytes: usize,
    display_bytes: usize,
    exposure_us: u64,
) -> PipelineCapacities {
    capacities_within(
        frame_queue_budget_bytes(),
        raw_bytes,
        display_bytes,
        exposure_us,
    )
}

/// [`pipeline_capacities`] against an explicit budget, for tests that must not depend
/// on the RAM of the machine they run on.
fn capacities_within(
    budget: usize,
    raw_bytes: usize,
    display_bytes: usize,
    exposure_us: u64,
) -> PipelineCapacities {
    let storage = capacity_within(budget, raw_bytes);
    PipelineCapacities {
        stacking: storage.min(frames_within_latency(exposure_us)).max(2),
        storage,
        render: capacity_within(budget, display_bytes),
    }
}

/// Frames that fit inside [`MAX_STACKING_QUEUE_LATENCY_US`] at this exposure.
///
/// A zero or missing exposure yields `usize::MAX` rather than zero: an unknown cadence
/// must fall back to the memory budget, not collapse the channel. The `[2, ..]` floor is
/// applied by the caller for the same reason [`capacity_within`] applies it — the probe
/// frame is sent before the consumer threads exist.
fn frames_within_latency(exposure_us: u64) -> usize {
    if exposure_us == 0 {
        return usize::MAX;
    }
    (MAX_STACKING_QUEUE_LATENCY_US / exposure_us)
        .try_into()
        .unwrap_or(usize::MAX)
}

/// A frame captured from the camera, sent through channels to downstream tasks.
///
/// Uses `Arc<Frame>` so the same allocation is shared between the stacking
/// and storage channels without cloning the pixel data.
pub struct CapturedFrame {
    /// The captured raw frame data (shared reference).
    pub frame: Arc<RawFrame>,
    /// Sequential frame number within the capture session.
    pub frame_number: u64,
    /// Snapshot of capture settings at the time of capture.
    pub settings: Arc<CaptureSettings>,
    /// Camera info for metadata (disk saving, etc.).
    pub camera_info: ConnectedCameraInfo,
    /// When the camera handed it over: with the exposure, when it began at the latest.
    pub delivered_at: Instant,
}

/// A processed frame ready for preview rendering and streaming.
///
/// Produced by the stacking task after registration, accumulation, and
/// compute. `display_frame` is an `Arc<Frame>` so the raw-fallback path (stacking
/// disabled or not yet initialised, wanderer reset) can share the captured
/// allocation instead of copying it, and so plate solving can hold the same
/// frame without a second copy. The render task takes ownership back with
/// `Arc::try_unwrap` when it holds the only handle, which is the common case.
pub struct StackedFrame {
    /// The frame to display (stacked result or raw fallback).
    pub display_frame: Arc<Frame>,
    /// Whether `display_frame` is the accumulated stack rather than a single sub.
    ///
    /// Distinct from `was_stacked`: a frame that fails registration leaves the
    /// stack untouched but still displayable, so the live view keeps showing it.
    pub showing_stack: bool,
    /// Whether this frame was successfully added to the stack.
    pub was_stacked: bool,
    /// Sequential frame number within the capture session.
    pub frame_number: u64,
    /// Snapshot of capture settings (for render pipeline configuration).
    pub settings: Arc<CaptureSettings>,
    /// Frames in the accumulated stack, or `0` when this is a single sub.
    ///
    /// The render task's analysis cache refreshes on proportional growth in this, not on
    /// elapsed frames, because the statistics it holds fall as `1/sqrt(N)`.
    pub stack_depth: u32,
    /// Counts the times the stack was rebuilt in place (a probation's commit, a re-base),
    /// which the render task's estimates must not outlive though the depth held. A stack
    /// emptied and begun again reads from the depth falling instead.
    pub stack_generation: u64,
    /// The stack's coverage map — see [`night_amplifier_core::frame::NoiseField`]. `None` whenever no
    /// accumulator stands behind the frame or its subs covered it completely.
    ///
    /// Not charged against the channel's memory budget: at 3008x3008 this is 0.57 MB
    /// beside a 108 MB display frame, within the slack `pipeline_capacities` already
    /// carries.
    pub noise: Option<night_amplifier_core::frame::NoiseField>,
    /// The part of `display_frame` and `noise` the render task keeps, in their pixels:
    /// `auto_crop`'s verdict on this snapshot (see `capture::stack_crop`). `None` shows the
    /// frame whole, as it always is with the setting off.
    pub crop: Option<night_amplifier_core::stacking::CropRect>,
    /// The session's typical star FWHM in `display_frame`'s pixels (`LiveStacker::star_fwhm`),
    /// raw fallback included: same sensor, same optics.
    pub star_fwhm: Option<f32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_counts_sends_and_takes() {
        let depth = QueueDepth::default();
        assert_eq!(depth.pending(), 0);
        depth.sent();
        depth.sent();
        assert_eq!(depth.pending(), 2);
        depth.taken();
        assert_eq!(depth.pending(), 1);
        depth.taken();
        assert_eq!(depth.pending(), 0);
    }

    /// The failure mode this guards is not a wrong number, it is a **frozen live view**.
    ///
    /// The stacking task only builds a display frame when `pending()` is zero. If a
    /// decrement ever wrapped below zero it would land on `usize::MAX`, the check would
    /// never pass again, and the preview would stop updating for the rest of the session
    /// with every other part of the pipeline still running normally.
    #[test]
    fn a_take_without_a_send_cannot_wrap_the_depth() {
        let depth = QueueDepth::default();
        depth.taken();
        depth.taken();
        assert_eq!(depth.pending(), 0, "depth must saturate at zero, not wrap");

        depth.sent();
        assert_eq!(depth.pending(), 1, "and must still count normally after");
    }

    /// The display gate reads the depth between sends, so it must read idle whenever the
    /// receiver has emptied the queue. Counted after the send, a receiver waking in between
    /// took against zero, and the gate latched shut after a handful of frames: the live view
    /// froze for the rest of the session with everything else running normally.
    #[test]
    fn the_gate_opens_again_after_every_message_taken() {
        let (tx, rx) = depth_channel::<u64>("test", 4);
        let receiver = std::thread::spawn(move || {
            // `run_render_task`: recv, then drain to the latest.
            while rx.recv().is_some() {
                while rx.try_recv().is_some() {}
            }
        });

        // The stacking task only produces a frame when the camera hands it one, so the sender
        // waits for the gate rather than spinning past it.
        const ITERATIONS: u64 = 2000;
        for n in 0..ITERATIONS {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !tx.is_idle() {
                assert!(std::time::Instant::now() < deadline, "latched shut after {n} of {ITERATIONS} frames");
                std::thread::yield_now();
            }
            assert_eq!(tx.offer(n), Offered::Queued);
        }
        drop(tx);
        receiver.join().unwrap();
    }

    /// A message that was not taken is not counted, whatever became of it.
    #[test]
    fn a_dropped_message_gives_its_place_back() {
        let (tx, rx) = depth_channel::<u64>("test", 1);
        assert_eq!(tx.offer(1), Offered::Queued);
        assert_eq!(tx.offer(2), Offered::Full);
        assert_eq!(tx.depth.pending(), 1);
        assert_eq!((rx.try_recv(), rx.try_recv()), (Some(1), None), "an empty queue gives nothing to count");
        assert!(tx.is_idle());

        drop(rx);
        assert_eq!(tx.offer(3), Offered::Closed);
        assert!(!tx.send(4));
        assert!(tx.is_idle());
    }

    const GIB: usize = 1024 * 1024 * 1024;
    const MIB: usize = 1024 * 1024;

    /// A 9 MP OSC sensor, the shape this budget is sized for: 3008x3008 16-bit off the
    /// wire, the same frame debayered to three f32 planes.
    const RAW_9MP: usize = 3008 * 3008 * 2;
    const DISPLAY_9MP: usize = 3008 * 3008 * 3 * 4;
    /// Short enough that the latency bound never binds, so a test about the memory
    /// budget stays a test about the memory budget.
    const SHORT_EXPOSURE_US: u64 = 1_000;

    fn meminfo(mem_total_line: &str) -> String {
        format!(
            "MemTotal:{mem_total_line}\nMemFree:          123456 kB\nBuffers:            8888 kB\n"
        )
    }

    #[test]
    fn mem_total_parses_a_real_meminfo() {
        // Trimmed from a 8 GB Raspberry Pi 5.
        let meminfo = "MemTotal:        8244936 kB\n\
                       MemFree:         6119912 kB\n\
                       MemAvailable:    7548292 kB\n\
                       Buffers:           50692 kB\n";
        assert_eq!(parse_mem_total(meminfo), Some(8_244_936 * 1024));
    }

    /// The budget is deliberately independent of what else is running on the board, so
    /// a much lower `MemAvailable` sitting right beside it must not be picked up.
    #[test]
    fn mem_total_ignores_mem_available() {
        let meminfo = "MemAvailable:     512000 kB\nMemTotal:        4096000 kB\n";
        assert_eq!(parse_mem_total(meminfo), Some(4_096_000 * 1024));
    }

    /// Assuming kB would misread this by 1024x. "Unknown" is the safe answer.
    #[test]
    fn mem_total_rejects_an_unknown_unit() {
        assert_eq!(parse_mem_total(&meminfo("        4096 MB")), None);
        assert_eq!(parse_mem_total(&meminfo("        4096")), None);
    }

    #[test]
    fn mem_total_handles_input_it_cannot_read() {
        assert_eq!(parse_mem_total(""), None, "empty file");
        assert_eq!(
            parse_mem_total("MemFree: 123 kB\n"),
            None,
            "no MemTotal line"
        );
        assert_eq!(
            parse_mem_total(&meminfo("        abc kB")),
            None,
            "non-numeric value"
        );
        assert_eq!(parse_mem_total("MemTotal:\n"), None, "value missing");
        assert_eq!(
            parse_mem_total("MemTotalSwap:    4096 kB\n"),
            None,
            "MemTotal is a prefix of another key"
        );
    }

    /// `value * 1024` does not fit a 32-bit `usize`, and this runs on 32-bit ARM.
    #[test]
    fn mem_total_saturates_instead_of_overflowing() {
        let huge = format!("MemTotal: {} kB\n", u64::MAX);
        assert_eq!(parse_mem_total(&huge), Some(usize::MAX));
    }

    #[test]
    fn the_cap_wins_on_a_large_host() {
        assert_eq!(budget_for(Some(8 * GIB)), GIB);
        assert_eq!(budget_for(Some(32 * GIB)), GIB);
    }

    /// The case the flat 2 GB constant got wrong: half the board's RAM for queues alone.
    #[test]
    fn twenty_percent_wins_on_a_small_host() {
        assert_eq!(budget_for(Some(4 * GIB)), 4 * GIB / 5);
        assert!(budget_for(Some(4 * GIB)) < GIB);
    }

    #[test]
    fn a_tiny_host_lands_on_the_floor() {
        assert_eq!(budget_for(Some(256 * MIB)), 64 * MIB);
        assert_eq!(budget_for(Some(0)), 64 * MIB);
    }

    #[test]
    fn unknown_memory_falls_back_to_512_mib() {
        assert_eq!(budget_for(None), 512 * MIB);
    }

    /// The property, not the three sampled points: whatever the host reports, the
    /// queues never claim more than a fifth of it and never more than the cap.
    #[test]
    fn the_budget_never_exceeds_a_fifth_of_ram_or_the_cap() {
        for total in [
            64 * MIB,
            512 * MIB,
            GIB,
            2 * GIB,
            4 * GIB,
            8 * GIB,
            64 * GIB,
            usize::MAX,
        ] {
            let budget = budget_for(Some(total));
            assert!(
                budget <= FRAME_QUEUE_BUDGET_CAP,
                "{total} bytes of RAM produced a {budget} byte budget, over the cap"
            );
            assert!(
                budget <= total / 5 || budget == 64 * MIB,
                "{total} bytes of RAM produced {budget}, over a fifth, without being the floor"
            );
        }
    }

    /// The host's own answer has to obey the same bounds — this is the only test that
    /// touches the real `/proc/meminfo`, and the only one whose input CI controls.
    #[test]
    fn the_resolved_budget_is_within_bounds_on_this_host() {
        let budget = frame_queue_budget_bytes();
        assert!((64 * MIB..=FRAME_QUEUE_BUDGET_CAP).contains(&budget));
        assert_eq!(
            budget,
            frame_queue_budget_bytes(),
            "the cache is not stable"
        );
    }

    /// The defect this split exists for.
    ///
    /// The two capture channels carry `Arc<RawFrame>` — 18 MB — and the render channel
    /// carries the debayered f32 frame at 108 MB. Sizing all three from the display
    /// frame made the capture channels 6x shallower than the budget intended, and a
    /// capture channel that fills is a dropped frame, which is lost sky.
    #[test]
    fn the_raw_channels_are_deeper_than_the_render_channel() {
        let caps = capacities_within(GIB, RAW_9MP, DISPLAY_9MP, SHORT_EXPOSURE_US);
        assert!(
            caps.storage > caps.render,
            "raw {} vs render {}: the raw channels are still sized off the display frame",
            caps.storage,
            caps.render
        );
        assert_eq!(caps.storage, capacity_within(GIB, RAW_9MP));
        assert_eq!(caps.stacking, caps.storage);
        assert_eq!(caps.render, capacity_within(GIB, DISPLAY_9MP));
    }

    /// Superpixel debayering makes the display frame a quarter of a full demosaic, so
    /// the render channel gets deeper — but the sensor still puts the same bytes on the
    /// wire and the capture channels must not move with it.
    #[test]
    fn a_smaller_display_frame_does_not_resize_the_raw_channels() {
        let full = capacities_within(GIB, RAW_9MP, DISPLAY_9MP, SHORT_EXPOSURE_US);
        let superpixel = capacities_within(GIB, RAW_9MP, DISPLAY_9MP / 4, SHORT_EXPOSURE_US);
        assert_eq!(full.storage, superpixel.storage);
        assert_eq!(full.stacking, superpixel.stacking);
        assert!(superpixel.render > full.render);
    }

    /// Not a nicety: the probe frame is sent into the stacking and storage channels
    /// before their consumer threads are spawned, so a capacity that could reach zero
    /// would deadlock the start of every session.
    #[test]
    fn capacity_is_never_below_two() {
        for budget in [0, 64 * MIB, 512 * MIB, GIB] {
            for frame_bytes in [0, 4, 24 * MIB, GIB, usize::MAX] {
                let capacity = capacity_within(budget, frame_bytes);
                assert!(
                    capacity >= 2,
                    "budget {budget} with {frame_bytes} byte frames gave {capacity}"
                );
                assert!(
                    capacity <= 256,
                    "budget {budget} with {frame_bytes} byte frames gave {capacity}"
                );
            }
        }
    }

    /// The claim the budget is for, checked as arithmetic rather than asserted in a
    /// comment: everything the three queues can hold at once on the smallest board this
    /// targets, plus the stacking allocations that share the board with them.
    ///
    /// The queues are not the whole picture — a 3008x3008 colour stack also holds a
    /// 434 MB accumulator and allocates a 108 MB frame per `MasterStack::compute()` —
    /// so the test that matters is the sum, against the RAM of a 4 GB Pi 5. The old
    /// 2 GB constant put the queues alone at half the board before any of this.
    #[test]
    fn the_worst_case_queue_footprint_fits_a_4gb_board() {
        let ram = 4 * GIB;
        let budget = budget_for(Some(ram));
        let caps = capacities_within(budget, RAW_9MP, DISPLAY_9MP, SHORT_EXPOSURE_US);

        // Both capture channels charged in full, though they share one `Arc` per frame,
        // and at the exposure that lets the stacking channel reach its memory ceiling.
        let queues = (caps.stacking + caps.storage) * RAW_9MP + caps.render * DISPLAY_9MP;
        assert!(
            queues <= budget,
            "{queues} bytes of queue against a {budget} byte budget"
        );

        const ACCUMULATOR: usize = 434 * MIB;
        let peak = queues + ACCUMULATOR + DISPLAY_9MP;
        assert!(
            peak < ram / 2,
            "{peak} bytes at peak on a 4 GB board leaves too little headroom"
        );
    }

    /// The trade the capacity split does not make on its own.
    ///
    /// Sizing the capture channels from memory alone put 19 frames in front of the
    /// stacking thread on this host — 2.9 s of buffered sky at the 152 ms exposure the
    /// production traces were taken at. A deeper queue does not raise throughput; it
    /// delays the drop and pays for the delay in preview lag.
    #[test]
    fn the_stacking_channel_is_bounded_by_lag_as_well_as_by_memory() {
        let memory_bound = capacity_within(GIB, RAW_9MP);
        assert!(
            memory_bound > 2,
            "fixture must have memory headroom for the latency bound to bite"
        );

        // 152 ms — the exposure the traces this bound came from were taken at.
        let caps = capacities_within(GIB, RAW_9MP, DISPLAY_9MP, 152_000);
        assert!(
            caps.stacking < memory_bound,
            "{} frames of stacking queue at 152 ms is {} ms of lag",
            caps.stacking,
            caps.stacking * 152
        );
        assert!(
            caps.stacking as u64 * 152_000 <= MAX_STACKING_QUEUE_LATENCY_US,
            "{} frames at 152 ms exceeds the latency bound",
            caps.stacking
        );

        // Disk backlog is not lag: the storage channel keeps its memory-sized depth,
        // because a frame dropped there is sky that never reaches the FITS files.
        assert_eq!(caps.storage, memory_bound);
    }

    /// A long exposure must not be starved by the latency bound, and a short one must
    /// not be uncapped by it.
    #[test]
    fn the_latency_bound_never_takes_the_stacking_channel_below_two() {
        for exposure_us in [0, 1, 1_000, 152_000, 2_000_000, 300_000_000, u64::MAX] {
            let caps = capacities_within(GIB, RAW_9MP, DISPLAY_9MP, exposure_us);
            assert!(
                caps.stacking >= 2,
                "exposure {exposure_us} us gave {} slots",
                caps.stacking
            );
            assert!(
                caps.stacking <= capacity_within(GIB, RAW_9MP),
                "exposure {exposure_us} us exceeded the memory budget"
            );
        }
        // An unknown cadence falls back to the memory budget rather than collapsing.
        assert_eq!(
            capacities_within(GIB, RAW_9MP, DISPLAY_9MP, 0).stacking,
            capacity_within(GIB, RAW_9MP)
        );
    }

    #[test]
    fn a_frame_larger_than_the_budget_gets_the_minimum() {
        assert_eq!(capacity_within(GIB, GIB), 2);
        assert_eq!(capacity_within(GIB, usize::MAX), 2);
    }

    /// Division by `max(1)` rather than a panic; a zero-byte frame is a bug upstream,
    /// but it must not take the capture session down.
    #[test]
    fn a_zero_byte_frame_clamps_rather_than_dividing_by_zero() {
        assert_eq!(capacity_within(GIB, 0), 256);
        assert_eq!(capacity_within(0, 0), 2);
    }

    #[test]
    fn a_typical_frame_divides_the_channel_share() {
        // 1920x1080 RGB f32, ~24 MB, against a 1 GiB budget: 341 MB per channel.
        let frame_bytes = 1920 * 1080 * 3 * 4;
        assert_eq!(capacity_within(GIB, frame_bytes), 14);
    }

    #[test]
    fn a_tiny_frame_clamps_to_the_upper_bound() {
        assert_eq!(capacity_within(GIB, 64 * 64 * 4), 256);
    }
}
