//! The vendors this build leaves out: each keeps its place in the registry under its own
//! name, with no SDK behind it, so the registry needs no `cfg` of its own.

use super::error::{CameraError, CameraResult};
use super::traits::{Camera, CameraProvider};
use super::types::CameraInfo;

macro_rules! unavailable_provider {
    ($provider:ident, $name:literal) => {
        #[derive(Default)]
        pub struct $provider;

        impl $provider {
            pub fn new() -> Self {
                Self
            }
        }

        impl CameraProvider for $provider {
            fn name(&self) -> &'static str {
                $name
            }

            fn is_available(&self) -> bool {
                false
            }

            fn camera_count(&self) -> CameraResult<usize> {
                Err(CameraError::SdkNotAvailable($name.to_string()))
            }

            fn list_cameras(&self) -> CameraResult<Vec<CameraInfo>> {
                Err(CameraError::SdkNotAvailable($name.to_string()))
            }

            fn open(&self, _index: usize) -> CameraResult<Box<dyn Camera>> {
                Err(CameraError::SdkNotAvailable($name.to_string()))
            }
        }
    };
}

#[cfg(not(feature = "playerone"))]
unavailable_provider!(PlayerOneProvider, "PlayerOne");
#[cfg(not(feature = "zwo"))]
unavailable_provider!(ZwoProvider, "ZWO");
#[cfg(not(feature = "qhy"))]
unavailable_provider!(QhyProvider, "QHY");
#[cfg(not(feature = "touptek"))]
unavailable_provider!(TouptekProvider, "ToupTek");
#[cfg(not(feature = "svbony"))]
unavailable_provider!(SvbonyProvider, "SVBony");
