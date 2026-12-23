//! INDI server detection as use cases: the run that adopts a server in `Auto` (at start, and
//! on switching to `Auto`), the Detect button's run that adopts nothing, and Test's probe.
//!
//! Adoption is a compare-and-set on the settings: it lands only while the mode is still
//! `Auto` and the server is still the one the run started from, so a server the user typed
//! during the run is kept. Only a verified server is adopted (`indi::probe`).

use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tokio::task::JoinHandle;
use tracing::info;

use super::CameraService;
use crate::error::{ApiError, ApiResult};
use crate::events::ServerEvent;
use crate::state::{is_valid_indi_host, AppState, INVALID_INDI_HOST, IndiDetectionStatus, IndiServerMode, IndiServerSource};

/// What a probe of one server proved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IndiProbeOutcome {
    /// A libindi driver answered: its devices, and how many are cameras and telescopes.
    Verified { devices: Vec<String>, cameras: usize, telescopes: usize },
    /// The port is open, but no driver answered (an indiserver running none).
    Unverified,
    /// Something other than INDI answered.
    NotIndi,
    Unreachable,
}

/// `POST /api/indi/test`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct IndiServerProbe {
    pub host: String,
    pub port: u16,
    pub outcome: IndiProbeOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct DetectedIndiServer {
    pub host: String,
    pub port: u16,
    pub source: IndiServerSource,
    /// `verified` or `unverified`: servers that are not INDI are not listed.
    pub outcome: IndiProbeOutcome,
}

/// `POST /api/indi/detect`'s answer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct IndiDetectionResult {
    /// In priority order: the saved server, this machine, well-known names, the network.
    pub servers: Vec<DetectedIndiServer>,
    /// The deadline ended the run; servers still answering are missing.
    pub timed_out: bool,
}

/// A run's servers, and the one detection would choose.
struct Run {
    result: IndiDetectionResult,
    best: Option<DetectedIndiServer>,
}

/// The saved server, if the telescope connected last (Pro) is on it: a camera on another
/// server must not cost the observer the mount they chose.
fn remembered_telescopes_server(state: &AppState, found: &IndiDetectionResult) -> Option<DetectedIndiServer> {
    state.plugins.mount()?;
    let telescope = state.settings.snapshot().mount.device.clone()?;
    let has_it = |outcome: &IndiProbeOutcome| matches!(outcome, IndiProbeOutcome::Verified { devices, .. } if devices.contains(&telescope));
    found.servers.iter().find(|server| server.source == IndiServerSource::Saved && has_it(&server.outcome)).cloned()
}

pub struct IndiService;

impl IndiService {
    /// The startup run, `indi_config.startup_delay` after start.
    pub fn spawn_startup_detection(state: &Arc<AppState>) -> JoinHandle<()> {
        Self::spawn_detection(state, state.indi_config.startup_delay)
    }

    /// [`Self::detect_and_adopt`] after `delay`. The mode is read when the delay is over:
    /// a server typed in the meantime is not detected over.
    pub fn spawn_detection(state: &Arc<AppState>, delay: Duration) -> JoinHandle<()> {
        let state = Arc::clone(state);
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            Self::detect_and_adopt(&state).await;
        })
    }

    /// Detects and adopts the best verified server, if the mode is `Auto` and no run is
    /// going. Announces the run through `indi_detection` and lists the server's cameras.
    pub async fn detect_and_adopt(state: &Arc<AppState>) {
        let settings = state.settings.snapshot();
        if settings.indi_server_mode != IndiServerMode::Auto {
            return;
        }
        let saved = (settings.indi_server_host.clone(), settings.indi_server_port);
        drop(settings);
        if !state.indi_detection.try_begin() {
            return;
        }

        let Run { result, best } = run(state, Some(&saved), false).await;
        let Some(best) = remembered_telescopes_server(state, &result).or(best) else {
            info!("No INDI server found");
            state.indi_detection.finish(IndiDetectionStatus::NotFound);
            return;
        };
        let adopted = state.settings.try_update(|settings| {
            let unchanged = settings.indi_server_mode == IndiServerMode::Auto
                && (settings.indi_server_host.as_str(), settings.indi_server_port) == (saved.0.as_str(), saved.1);
            if !unchanged {
                return Err(());
            }
            settings.indi_server_host = best.host.clone();
            settings.indi_server_port = best.port;
            Ok((best.host.as_str(), best.port) != (saved.0.as_str(), saved.1))
        });
        let Ok(moved) = adopted else {
            info!("INDI server chosen during detection; keeping it");
            state.indi_detection.finish(IndiDetectionStatus::Idle);
            return;
        };
        if moved {
            state.save_settings();
            let _ = state.events.send(ServerEvent::SettingsUpdated);
        }
        let cameras = match best.outcome {
            IndiProbeOutcome::Verified { cameras, .. } => cameras,
            _ => 0,
        };
        info!(host = %best.host, port = best.port, cameras, "INDI server detected");
        state.indi_detection.finish(IndiDetectionStatus::Found { host: best.host, port: best.port, cameras });
        CameraService::spawn_indi_discovery(state);
    }

    /// The Detect button: every server found, the local /24 too when `scan_network`.
    /// Adopts nothing; the user picks.
    pub async fn detect(state: &Arc<AppState>, scan_network: bool) -> ApiResult<IndiDetectionResult> {
        ensure_supported()?;
        let settings = state.settings.snapshot();
        let saved = (settings.indi_server_mode != IndiServerMode::Off)
            .then(|| (settings.indi_server_host.clone(), settings.indi_server_port));
        drop(settings);
        Ok(run(state, saved.as_ref(), scan_network).await.result)
    }

    /// The Test button: what one server proves, with the same evidence detection needs.
    pub async fn test(state: &Arc<AppState>, host: String, port: u16) -> ApiResult<IndiServerProbe> {
        ensure_supported()?;
        let host = host.trim().to_string();
        if host.is_empty() {
            return Err(ApiError::InvalidIndiServer("a server needs a host"));
        }
        if !is_valid_indi_host(&host) {
            return Err(ApiError::InvalidIndiServer(INVALID_INDI_HOST));
        }
        if port == 0 {
            return Err(ApiError::InvalidIndiServer("the port must be 1-65535"));
        }
        let outcome = probe(state, &host, port).await;
        Ok(IndiServerProbe { host, port, outcome })
    }
}

fn ensure_supported() -> ApiResult<()> {
    if cfg!(feature = "indi") { Ok(()) } else { Err(ApiError::IndiNotSupported) }
}

#[cfg(feature = "indi")]
mod network {
    use night_amplifier_core::indi::discovery::{self, Candidate, Detected, Scan};
    use night_amplifier_core::indi::probe::{ProbeLimits, ProbeOutcome};

    use super::*;

    impl From<ProbeOutcome> for IndiProbeOutcome {
        fn from(outcome: ProbeOutcome) -> Self {
            match outcome {
                ProbeOutcome::Verified { devices, cameras, telescopes } => Self::Verified { devices, cameras, telescopes },
                ProbeOutcome::Unverified => Self::Unverified,
                ProbeOutcome::NotIndi => Self::NotIndi,
                ProbeOutcome::Unreachable => Self::Unreachable,
            }
        }
    }

    fn server(detected: &Detected) -> DetectedIndiServer {
        DetectedIndiServer {
            host: detected.candidate.host.clone(),
            port: detected.candidate.port,
            source: detected.candidate.source.into(),
            outcome: detected.outcome.clone().into(),
        }
    }

    fn limits(state: &AppState) -> ProbeLimits {
        ProbeLimits { reply_window: state.indi_config.reply_window, ..ProbeLimits::default() }
    }

    pub(super) async fn run(state: &AppState, saved: Option<&(String, u16)>, scan: bool) -> Run {
        let config = &state.indi_config;
        let defaults: Vec<Candidate> = config
            .defaults
            .iter()
            .map(|(host, port, source)| Candidate { host: host.clone(), port: *port, source: (*source).into() })
            .collect();
        let saved = saved.map(|(host, port)| (host.as_str(), *port));
        let scan = scan.then(Scan::default);
        let report = discovery::detect_servers(saved, &defaults, scan, limits(state), config.deadline).await;
        Run {
            best: discovery::choose(&report.detected).map(server),
            result: IndiDetectionResult {
                servers: report.detected.iter().map(server).collect(),
                timed_out: report.timed_out,
            },
        }
    }

    pub(super) async fn probe(state: &AppState, host: &str, port: u16) -> IndiProbeOutcome {
        night_amplifier_core::indi::probe::probe(host, port, limits(state)).await.outcome.into()
    }
}

#[cfg(feature = "indi")]
use network::{probe, run};

#[cfg(not(feature = "indi"))]
async fn run(_state: &AppState, _saved: Option<&(String, u16)>, _scan: bool) -> Run {
    Run { result: IndiDetectionResult::default(), best: None }
}

#[cfg(not(feature = "indi"))]
async fn probe(_state: &AppState, _host: &str, _port: u16) -> IndiProbeOutcome {
    IndiProbeOutcome::Unreachable
}

#[cfg(all(test, feature = "indi"))]
#[path = "indi_service_tests.rs"]
mod tests;
