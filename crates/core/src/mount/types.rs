//! What crosses the mount boundary.

use serde::{Deserialize, Serialize};

/// A J2000 position, in degrees.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct SkyPosition {
    pub ra_degrees: f64,
    pub dec_degrees: f64,
}

/// The INDI server the mount's driver runs on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MountServer {
    pub host: String,
    pub port: u16,
}

/// How the driver reaches the mount. Real mounts need one before they connect; the driver
/// remembers the one that worked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MountPort {
    /// A serial or USB port of the machine the INDI server runs on, e.g. `/dev/ttyUSB0`.
    Serial { path: String },
    Network { host: String, port: u16 },
}

/// Where the mount stands, in degrees, north and east positive.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct Site {
    pub latitude: f64,
    pub longitude: f64,
}

impl Site {
    /// A place on Earth other than 0, 0, which INDI drivers read as "not set".
    pub fn is_valid(&self) -> bool {
        let set = self.latitude != 0.0 || self.longitude != 0.0;
        set && self.latitude.abs() <= 90.0 && self.longitude.abs() <= 180.0
    }
}

/// A telescope driver on the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct MountDevice {
    pub name: String,
    /// Its driver holds the hardware open already.
    pub connected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum MountLink {
    #[default]
    Disconnected,
    Connecting,
    Connected,
    /// Lost, and being tried again.
    Reconnecting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum GotoPhase {
    Slewing,
    /// Arrived, waiting for Push-To's plate solve of where.
    Checking,
}

/// A GoTo under way.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct GotoRun {
    pub phase: GotoPhase,
    /// 0 for the first slew, then the correction it is on.
    pub correction: u32,
    pub max_corrections: u32,
    /// From the mount's reported position to where it was sent.
    pub remaining_deg: f64,
}

/// How the last run ended.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GotoOutcome {
    /// A plate solve found the target in the middle.
    Centred,
    /// Went as far as the mount's own aim: no solver, no camera, or no solve in time.
    Arrived { reason: String },
    /// Solved, but still this far off when it stopped correcting.
    OffTarget { error_deg: f64, reason: String },
    /// The observer or another program stopped it.
    Stopped,
    Failed { reason: String },
}

/// The mount as clients are told it.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct MountStatus {
    pub link: MountLink,
    pub device: Option<String>,
    /// `false` for encoders on a hand-pushed mount.
    pub can_slew: bool,
    pub parked: bool,
    /// The driver has a site and it reads 0, 0: its horizon and pier side are wrong.
    pub needs_site: bool,
    pub position: Option<SkyPosition>,
    pub run: Option<GotoRun>,
    pub outcome: Option<GotoOutcome>,
    /// Something to know that stops nothing: altitude not checked, the mount's clock wrong.
    pub notice: Option<String>,
}

impl MountStatus {
    pub fn is_slewing(&self) -> bool {
        self.run.is_some_and(|run| run.phase == GotoPhase::Slewing)
    }

    pub fn is_connected(&self) -> bool {
        self.link == MountLink::Connected
    }
}

/// The mount settings, saved with the rest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
#[serde(default)]
pub struct MountSettings {
    /// The telescope last connected, attached to again at startup while its driver still
    /// holds it open.
    pub device: Option<String>,
    /// A GoTo's first correction may sync the mount, which changes its own alignment.
    pub sync: bool,
    /// Targets lower than this are not slewed to.
    pub min_altitude_deg: f64,
}

impl Default for MountSettings {
    fn default() -> Self {
        Self { device: None, sync: true, min_altitude_deg: 10.0 }
    }
}

impl MountSettings {
    pub fn sanitized(self) -> Self {
        let min_altitude_deg = if self.min_altitude_deg.is_finite() { self.min_altitude_deg.clamp(0.0, 60.0) } else { 10.0 };
        Self { min_altitude_deg, ..self }
    }
}

/// What one GoTo may do, from [`MountSettings`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GotoOptions {
    pub sync: bool,
    pub min_altitude_deg: f64,
}

impl From<&MountSettings> for GotoOptions {
    fn from(settings: &MountSettings) -> Self {
        Self { sync: settings.sync, min_altitude_deg: settings.min_altitude_deg }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_is_a_place_on_earth_that_was_set() {
        let site = |latitude, longitude| Site { latitude, longitude }.is_valid();
        assert!(site(50.1, 19.9) && site(-33.9, -70.7) && site(0.0, 32.5) && site(51.5, 0.0));
        assert!(!site(0.0, 0.0), "drivers read 0, 0 as not set");
        assert!(!site(91.0, 10.0) && !site(10.0, 181.0) && !site(f64::NAN, 10.0));
    }

    #[test]
    fn the_altitude_limit_is_kept_in_range() {
        let limit = |v| MountSettings { min_altitude_deg: v, ..Default::default() }.sanitized().min_altitude_deg;
        assert_eq!((limit(-5.0), limit(15.0), limit(80.0), limit(f64::NAN)), (0.0, 15.0, 60.0, 10.0));
    }
}
