//! The INDI server setting's mode, how automatic detection runs, and what it last told
//! clients.
//!
//! The status is a topic: recorded and announced under one lock, restated on every sync, so
//! a page opened mid-detection still shows "searching" and a lost event costs nothing.

use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use crate::events::ServerEvent;

/// Who chooses the INDI server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum IndiServerMode {
    /// Detected 3 s after start; the saved server is the last one detected.
    #[default]
    Auto,
    /// The user's server, kept as typed: never detected over.
    Manual,
    /// No INDI: no detection and no INDI cameras.
    Off,
}

/// What automatic detection last did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum IndiDetectionStatus {
    /// None ran since start, or the mode is not `Auto`.
    #[default]
    Idle,
    Running,
    Found {
        host: String,
        port: u16,
        cameras: usize,
    },
    NotFound,
}

/// Where a candidate server came from, in priority order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum IndiServerSource {
    Saved,
    Localhost,
    WellKnownHost,
    Network,
}

/// How detection, and listing and opening INDI cameras, run. `Default` is production's;
/// tests shrink the times and leave out the default candidates, so no test probes a real
/// server on the developer's machine.
#[derive(Debug, Clone)]
pub struct IndiDetectionConfig {
    pub startup_delay: Duration,
    /// The whole run, DNS and the optional subnet scan included.
    pub deadline: Duration,
    /// How long one server may take to answer `getProperties`.
    pub reply_window: Duration,
    /// Asked besides the saved server: this machine, then the well-known hostnames.
    pub defaults: Vec<(String, u16, IndiServerSource)>,
    /// How long listing and opening INDI cameras wait for the server's definitions.
    pub definitions_wait: Duration,
}

pub const STARTUP_DETECTION_DELAY: Duration = Duration::from_secs(3);
pub const DETECTION_TIMEOUT: Duration = Duration::from_secs(10);

impl Default for IndiDetectionConfig {
    fn default() -> Self {
        Self {
            startup_delay: STARTUP_DETECTION_DELAY,
            deadline: DETECTION_TIMEOUT,
            reply_window: Duration::from_secs(3),
            defaults: default_candidates(),
            definitions_wait: night_amplifier_core::camera::INDI_DEFINITIONS_WAIT,
        }
    }
}

/// This machine, then the hostnames astro Pi images ship with (`indi::discovery`).
#[cfg(feature = "indi")]
fn default_candidates() -> Vec<(String, u16, IndiServerSource)> {
    let defaults = night_amplifier_core::indi::discovery::default_candidates();
    defaults.into_iter().map(|c| (c.host, c.port, c.source.into())).collect()
}

#[cfg(feature = "indi")]
impl From<night_amplifier_core::indi::discovery::CandidateSource> for IndiServerSource {
    fn from(source: night_amplifier_core::indi::discovery::CandidateSource) -> Self {
        use night_amplifier_core::indi::discovery::CandidateSource as C;
        match source {
            C::Saved => Self::Saved,
            C::Localhost => Self::Localhost,
            C::WellKnownHost => Self::WellKnownHost,
            C::Network => Self::Network,
        }
    }
}

#[cfg(feature = "indi")]
impl From<IndiServerSource> for night_amplifier_core::indi::discovery::CandidateSource {
    fn from(source: IndiServerSource) -> Self {
        match source {
            IndiServerSource::Saved => Self::Saved,
            IndiServerSource::Localhost => Self::Localhost,
            IndiServerSource::WellKnownHost => Self::WellKnownHost,
            IndiServerSource::Network => Self::Network,
        }
    }
}

#[cfg(not(feature = "indi"))]
fn default_candidates() -> Vec<(String, u16, IndiServerSource)> {
    Vec::new()
}

impl IndiDetectionConfig {
    /// Only the saved server is asked, and quickly.
    pub fn isolated() -> Self {
        Self {
            startup_delay: Duration::ZERO,
            deadline: Duration::from_secs(2),
            reply_window: Duration::from_millis(300),
            defaults: Vec::new(),
            definitions_wait: Duration::from_millis(50),
        }
    }
}

/// A host the INDI server setting takes, the same rule as the UI's `parseHostPort`: an
/// IPv6 address as `std` parses it, with an optional `%zone`, or dot-separated labels of
/// `[A-Za-z0-9_-]` (a host name or IPv4 address, one trailing dot allowed, ≤ 253 bytes).
/// `indi://pi:7624` and `pi lan` used to be saved as manual servers that never connected.
pub fn is_valid_indi_host(host: &str) -> bool {
    const MAX_LEN: usize = 253;
    let word = |part: &str, extra: &[u8]| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || extra.contains(&b));
    if host.is_empty() || host.len() > MAX_LEN {
        return false;
    }
    if host.contains(':') {
        let (address, zone) = match host.split_once('%') {
            Some((address, zone)) => (address, Some(zone)),
            None => (host, None),
        };
        return zone.is_none_or(|zone| word(zone, b"_.-")) && address.parse::<std::net::Ipv6Addr>().is_ok();
    }
    host.strip_suffix('.').unwrap_or(host).split('.').all(|label| word(label, b"_-"))
}

/// Why [`is_valid_indi_host`] refused a host.
pub const INVALID_INDI_HOST: &str = "not a host name or address (e.g. pi.lan, 192.168.1.20, fe80::1)";

pub struct IndiDetection {
    status: Mutex<IndiDetectionStatus>,
    events: broadcast::Sender<ServerEvent>,
}

impl IndiDetection {
    pub fn new(events: broadcast::Sender<ServerEvent>) -> Self {
        Self { status: Mutex::default(), events }
    }

    fn lock(&self) -> MutexGuard<'_, IndiDetectionStatus> {
        self.status.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn status(&self) -> IndiDetectionStatus {
        self.lock().clone()
    }

    pub fn event(&self) -> ServerEvent {
        ServerEvent::IndiDetection { status: self.status() }
    }

    /// Marks a run started, unless one is running: a second would race the first's adoption.
    pub fn try_begin(&self) -> bool {
        let mut status = self.lock();
        if *status == IndiDetectionStatus::Running {
            return false;
        }
        *status = IndiDetectionStatus::Running;
        let _ = self.events.send(ServerEvent::IndiDetection { status: status.clone() });
        true
    }

    /// Records how the run ended and announces it from under the lock.
    pub fn finish(&self, outcome: IndiDetectionStatus) {
        let mut status = self.lock();
        *status = outcome;
        let _ = self.events.send(ServerEvent::IndiDetection { status: status.clone() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_run_at_a_time_each_change_announced_after_it_is_recorded() {
        let (tx, mut rx) = broadcast::channel(8);
        let detection = IndiDetection::new(tx);
        assert_eq!(detection.status(), IndiDetectionStatus::Idle);

        assert!(detection.try_begin());
        assert!(!detection.try_begin(), "a second run started beside the first");
        assert!(matches!(rx.try_recv(), Ok(ServerEvent::IndiDetection { status: IndiDetectionStatus::Running })));
        assert!(rx.try_recv().is_err(), "the refused run announced itself");

        detection.finish(IndiDetectionStatus::NotFound);
        assert_eq!(detection.status(), IndiDetectionStatus::NotFound);
        assert!(matches!(rx.try_recv(), Ok(ServerEvent::IndiDetection { status: IndiDetectionStatus::NotFound })));
        assert!(detection.try_begin(), "a finished run blocks the next");
    }

    /// The UI's `hostPort.test.ts` holds `parseHostPort` to the same table.
    #[test]
    fn hosts_are_names_ipv4_or_ipv6_addresses_and_nothing_else() {
        let valid = [
            "pi.lan", "stellarmate.local", "192.168.1.20", "localhost", "my_pi-4", "pi.lan.", "127.0.0.1",
            "::1", "fe80::1", "fe80::1%eth0", "::ffff:192.168.1.2", "1:2:3:4:5:6:7:8", "1:2:3:4:5:6:7::", "::",
        ];
        let invalid = [
            "", "indi://pi", "pi lan", "pi/x", "user@pi", "pi..lan", ".pi", "pi:7624", "a:b:c", ":::", "1::2::3",
            "1:2:3:4:5:6:7:8:9", "12345::", "::ffff:01.2.3.4", "fe80::1%", "fe80::1%e th0", "[::1]",
        ];
        for host in valid {
            assert!(is_valid_indi_host(host), "{host:?} refused");
        }
        for host in invalid {
            assert!(!is_valid_indi_host(host), "{host:?} accepted");
        }
        assert!(is_valid_indi_host(&"a".repeat(253)));
        assert!(!is_valid_indi_host(&"a".repeat(254)));
    }

    #[test]
    fn the_isolated_config_asks_no_default_server() {
        assert!(IndiDetectionConfig::isolated().defaults.is_empty());
        let production = IndiDetectionConfig::default();
        assert_eq!((production.startup_delay, production.deadline), (Duration::from_secs(3), Duration::from_secs(10)));
        #[cfg(feature = "indi")]
        assert_eq!(production.defaults[0], ("127.0.0.1".to_string(), 7624, IndiServerSource::Localhost));
    }
}
