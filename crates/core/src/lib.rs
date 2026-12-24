//! Night Amplifier's domain: frames, debayering, detection, registration,
//! stacking, background, rendering, cameras and the plugin traits Pro implements.
//!
//! The bottom layer. It depends on neither the application layer
//! (`night_amplifier_session`) nor the server, and Cargo enforces that.

// No crate-wide lint allows. `dead_code` is allowed only on the two modules wrapping vendored
// SDK bindings, where the 200-odd unused items live: a blanket allow once let the raw-CFA
// migration leave a live-looking `buffer_to_frame` in two camera shims, still debayering with
// no caller. A blanket `unused_variables` let the planar migration ship three half-converted
// call sites whose only symptom was a local never read. An import only a `#[cfg(test)] use
// super::*` child needs belongs in that child, or the non-test build warns.

pub mod background;
#[allow(dead_code)] // vendored SDK bindings: most of each is unused by this crate
pub mod camera;
pub mod cfa;
pub mod debayer;
pub mod detection;
pub mod disk_writer;
pub mod durable;
pub mod error;
pub mod ffi_safety;
pub mod fits;
pub mod frame;
#[cfg(feature = "indi")]
#[allow(dead_code)] // vendored INDI protocol surface, likewise
pub mod indi;
pub mod logging;
pub mod mount;
pub mod native_library;
pub mod parallel;
pub mod planetary;
pub mod plugins;
pub mod process;
pub mod push_to;
pub mod registration;
pub mod render;
pub mod ser;
pub mod stacking;
pub mod statistics;
pub mod system_info;
pub mod telemetry;

pub mod license;

pub use cfa::CfaFrame;
pub use debayer::{
    debayer_with_config, debayer_with_pattern, CfaPattern, DebayerAlgorithm, DebayerConfig,
};
#[cfg(any(test, feature = "test-support"))]
pub use debayer::{debayer_auto, detect_cfa_pattern};
pub use detection::{DetectionConfig, StarDetector};
pub use frame::{Frame, NoiseField, PixelFormat, NOISE_REDUCTION};
pub use registration::{AffineTransform, ImageRegistration};
pub use render::{AutoStretchConfig, WhiteBalanceConfig};
pub use stacking::{warp_frame, RejectionMethod, Stacker, StackingConfig};
pub use statistics::{compute_image_stats, compute_image_stats_with_config, StatsConfig};
pub use camera::{CameraInfo, ImageFormat, SensorType};
pub use fits::FitsMetadata;
pub use disk_writer::{DiskWriter, DiskWriterConfig};
pub use ser::{SerColorId, SerHeader, SerWriter};
