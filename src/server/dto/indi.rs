//! INDI server Test and Detect DTOs

use serde::Deserialize;

pub use crate::session::services::{DetectedIndiServer, IndiDetectionResult, IndiProbeOutcome, IndiServerProbe};

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct IndiTestRequest {
    pub host: String,
    pub port: u16,
}

#[derive(Debug, Default, Deserialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct IndiDetectRequest {
    /// Also probe every host of the local /24 on port 7624.
    #[serde(default)]
    pub scan_network: bool,
}
