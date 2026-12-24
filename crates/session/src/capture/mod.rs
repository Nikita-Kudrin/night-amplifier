//! Decoupled asynchronous capture pipeline: four dedicated-thread tasks connected by
//! bounded MPSC channels — **CaptureTask** (acquires), **StorageTask** (saves raw),
//! **StackingTask** (registration + accumulation), **RenderTask** (preview + encode).
//! `Arc<Frame>` gives zero-copy sharing; capacities derive from a memory budget over
//! actual frame size. The threads read shared state synchronously; only stacking holds a
//! `tokio::runtime::Handle`, to offer frames to Push-To. **Push-To** is two more thread
//! tasks over one-slot channels that drop rather than queue (`push_to_tasks`). The guide
//! camera bypasses all this: **GuideTask** is one thread, no channels — nothing it
//! produces is stacked or queued.

pub mod analysis;
pub(crate) mod capture_thread;
mod cfa_stage;
pub mod field_solve;
pub mod channel;
mod context;
mod daylight_tracker;
mod drop_log;
mod frame_gate;
pub mod guide_task;
pub mod pipeline;
mod planetary_preview;
pub(crate) mod push_to_tasks;
mod refusals;
mod render_task;
/// For the server's stream tests, which drive frames through the real render task.
#[cfg(any(test, feature = "test-support"))]
pub use render_task::{cut_for_render, preview_bin, run_render_task};
pub mod solving;
pub mod stack_crop;
mod stacking_task;
mod stage_config;
pub(crate) mod stall;
mod stop_drain;
pub use stop_drain::STOP_DRAIN;
pub mod storage;
mod stream_encoding;
mod wanderer;

pub mod config_overrides;
pub mod task;
pub mod watchdog;

#[cfg(test)]
pub mod watchdog_tests;

pub use analysis::{AnalysisContext, PreviewAnalysis, ProbeRows, WindowProbe};
pub use context::{
    LiveStackError, LiveStacker, PlanetaryStackingContext, StackSettings, StackingCarryover, PROBATION_SUBS,
    StackingContext,
};
pub use drop_log::DropLog;
pub use frame_gate::{FrameAdmission, FrameGate, RejectionReason, Restacked};
pub use stage_config::BLACK_FLOOR_RANGE;
pub use task::run_capture_loop;
