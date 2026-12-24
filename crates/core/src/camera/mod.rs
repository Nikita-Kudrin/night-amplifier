//! Camera support for astronomical imaging: a unified interface over Player One, ZWO,
//! SVBony, Touptek, QHYCCD, and others, via a trait-based abstraction — [`Camera`]
//! (capture operations), [`CameraProvider`] (discovery/opening), [`CameraRegistry`]
//! (manages multiple providers).
//!
//! ```no_run
//! use night_amplifier_core::camera::{CameraRegistry, CaptureConfig};
//!
//! let mut registry = CameraRegistry::new();
//! registry.register_vendors();
//! let mut camera = registry.open_camera("PlayerOne", 0)?;
//! let config = CaptureConfig::default().with_exposure_us(1_000_000);
//! let frame = camera.capture(&config)?;
//! # Ok::<(), night_amplifier_core::camera::CameraError>(())
//! ```

mod catalog;
mod device_lease;
mod device_lost;
mod error;
pub(crate) mod exposure;
pub mod identity;
mod registry;
#[cfg(any(
    feature = "playerone",
    feature = "zwo",
    feature = "qhy",
    feature = "touptek",
    feature = "svbony"
))]
mod sdk_call;
mod simulated;
mod traits;
mod types;

#[cfg(all(test, any(feature = "touptek", feature = "zwo")))]
mod call_log;
#[cfg(test)]
mod sdk_loading_tests;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;

#[cfg(feature = "playerone")]
mod playerone;
#[cfg(feature = "zwo")]
mod zwo;
#[cfg(feature = "qhy")]
mod qhy;
#[cfg(feature = "touptek")]
mod touptek;
#[cfg(feature = "svbony")]
mod svbony;
#[cfg(not(all(
    feature = "playerone",
    feature = "zwo",
    feature = "qhy",
    feature = "touptek",
    feature = "svbony"
)))]
mod unavailable;

#[cfg(feature = "indi")]
mod indi;
#[cfg(not(feature = "indi"))]
mod indi_stub;

// Re-export everything
pub use catalog::{
    CatalogScope, DeviceCatalog, IndiEndpoint, OpenedCamera, RegistryCatalog, INDI_DEFINITIONS_WAIT,
};
pub use device_lease::DeviceLease;
pub use device_lost::{is_marked as is_device_lost_message, mark as mark_device_lost};
pub use error::{CameraError, CameraResult};
pub use registry::{CameraEntry, CameraRegistry};
pub use traits::{Camera, CameraProvider};
pub use identity::{CameraLocator, DeviceIdentity};
pub use types::{
    parse_usb_bandwidth_percent, usb_bandwidth_override, AcquisitionMode, BufferPool, CameraInfo,
    CameraStatus, CaptureConfig, DualSamplingMode, ImageFormat, PooledBuffer,
    RawFrame, SensorMode, SensorType, CameraLink, FRAME_STALL_ALLOWANCE, NETWORK_FLOOR_BYTES_PER_SEC,
    TRANSFER_FLOOR_BYTES_PER_SEC, usb_bandwidth_within, USB_BANDWIDTH_ENV,
};

#[cfg(feature = "playerone")]
pub use playerone::PlayerOneProvider;
#[cfg(not(feature = "playerone"))]
pub use unavailable::PlayerOneProvider;

#[cfg(feature = "zwo")]
pub use zwo::ZwoProvider;
#[cfg(not(feature = "zwo"))]
pub use unavailable::ZwoProvider;

#[cfg(feature = "qhy")]
pub use qhy::QhyProvider;
#[cfg(not(feature = "qhy"))]
pub use unavailable::QhyProvider;

#[cfg(feature = "touptek")]
pub use touptek::TouptekProvider;
#[cfg(not(feature = "touptek"))]
pub use unavailable::TouptekProvider;

#[cfg(feature = "svbony")]
pub use svbony::SvbonyProvider;
#[cfg(not(feature = "svbony"))]
pub use unavailable::SvbonyProvider;

#[cfg(feature = "indi")]
pub use indi::{IndiCamera, IndiProvider};
#[cfg(not(feature = "indi"))]
pub use indi_stub::{IndiCamera, IndiProvider};

// Simulated camera
pub use simulated::{
    add_simulated_directory, clear_simulated_directories, clear_simulated_directory, find_image_files,
    get_simulated_directories, get_simulated_directory, remove_simulated_directory,
    set_simulated_directory, SimulatedCamera, SimulatedProvider,
};
