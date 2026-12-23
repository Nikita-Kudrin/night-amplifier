//! Telescope mount DTOs

use serde::Deserialize;

use crate::mount::MountPort;

/// Body of `POST /api/mount/connect`.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct ConnectTelescopeRequest {
    pub device: String,
    /// Left out, the driver connects as it is configured.
    #[serde(default)]
    pub port: Option<MountPort>,
}
