//! The mount as use cases. A target picked while one is connected is a GoTo: there is no
//! separate command, so [`MountService::follow_target`] is called by `PushToService` alone.
//! Everything between slews (which camera solves, when, how far off) stays Push-To's.

use std::sync::{Arc, Weak};
use std::time::Duration;

use async_trait::async_trait;
use tracing::{debug, info, warn};

use night_amplifier_core::mount::{
    Centring, MountDevice, MountError, MountEvents, MountLink, MountPort, MountResult, MountServer, MountStatus, Site, SkyPosition,
};

use super::{IndiService, PushToService};
use crate::events::ServerEvent;
use crate::state::{AppState, CameraRole, CaptureState, IndiDetectionStatus, IndiServerMode};

/// How long a run waits for a plate solve, or three exposures if those are longer.
const FIX_WAIT: Duration = Duration::from_secs(120);
/// Startup's tries to attach to a telescope its driver still holds open, and their spacing.
const ATTACH_TRIES: usize = 6;
const ATTACH_INTERVAL: Duration = Duration::from_secs(5);

pub struct MountService;

impl MountService {
    /// Hands the plugin its port. No-op without the plugin.
    pub fn init(state: &Arc<AppState>) {
        if let Some(plugin) = state.plugins.mount() {
            plugin.init(Arc::new(SessionPort(Arc::downgrade(state))));
        }
    }

    /// The telescopes on the INDI server. In `Auto`, a server that does not answer is looked
    /// for first: it may have been started after Night Amplifier.
    pub async fn devices(state: &Arc<AppState>) -> MountResult<Vec<MountDevice>> {
        let plugin = state.plugins.mount().ok_or(MountError::PluginRequired)?;
        let listed = plugin.devices(&server(state)?).await;
        let auto = state.settings.snapshot().indi_server_mode == IndiServerMode::Auto;
        match listed {
            Err(MountError::ServerUnreachable(_)) if auto => {
                IndiService::detect_and_adopt(state).await;
                plugin.devices(&server(state)?).await
            }
            listed => listed,
        }
    }

    /// Opens `device` and remembers it. Never moves it, even with a target set.
    pub async fn connect(state: &Arc<AppState>, device: &str, port: Option<MountPort>) -> MountResult<()> {
        let plugin = state.plugins.mount().ok_or(MountError::PluginRequired)?;
        // Its run ends with the old link, and nothing would watch a mount still on its way.
        Self::end_run(state).await;
        let stop = plugin.connect(&server(state)?, device, port).await?;
        state.mount.keep_stop(stop);
        info!(device, "Telescope connected");
        remember(state, Some(device.to_string()));
        Ok(())
    }

    /// Ends any run and drops our link; the driver stays connected for other programs.
    pub async fn disconnect(state: &Arc<AppState>) -> MountResult<()> {
        Self::end_run(state).await;
        let plugin = state.plugins.mount().ok_or(MountError::PluginRequired)?;
        plugin.disconnect().await;
        state.mount.forget_stop();
        remember(state, None);
        Ok(())
    }

    pub async fn unpark(state: &AppState) -> MountResult<()> {
        state.plugins.mount().ok_or(MountError::PluginRequired)?.unpark().await
    }

    pub async fn set_site(state: &AppState, site: Site) -> MountResult<()> {
        let plugin = state.plugins.mount().ok_or(MountError::PluginRequired)?;
        if !site.is_valid() {
            return Err(MountError::InvalidRequest("Enter a latitude of -90 to 90 and a longitude of -180 to 180".into()));
        }
        plugin.set_site(site).await
    }

    /// Stops the mount whatever moves it. Works after the licence lapsed.
    pub async fn stop(state: &AppState) -> MountResult<()> {
        match state.mount.stop_handle() {
            Some(handle) => {
                handle.stop().await;
                Ok(())
            }
            None if state.plugins.mount().is_none() => Err(MountError::PluginRequired),
            None => Ok(()),
        }
    }

    /// [`Self::end_run`] for a cancel and a cleared target: where it stops is not solved.
    pub(super) async fn cancel_run(state: &AppState) {
        if state.mount.status().run.is_some() {
            state.mount.cancelled();
            Self::end_run(state).await;
        }
    }

    /// [`Self::stop`] if a GoTo is under way.
    pub async fn end_run(state: &AppState) {
        if state.mount.status().run.is_some() {
            let _ = Self::stop(state).await;
        }
    }

    /// Slews to a target just picked, if a telescope that can is connected. One that stays
    /// put says why in its status, and the target is still Push-To's: the arrow works.
    pub(super) async fn follow_target(state: &AppState, target: SkyPosition) {
        let Some(plugin) = state.plugins.mount() else { return };
        state.mount.target_picked();
        let status = state.mount.status();
        if !status.is_connected() || !status.can_slew {
            return;
        }
        let options = (&state.settings.snapshot().mount).into();
        match plugin.goto(target, options).await {
            Ok(()) => info!("GoTo started"),
            Err(e) => info!(reason = %e, "The telescope stays where it is"),
        }
    }

    /// At startup, attaches to the telescope last used if its driver still holds it open. One
    /// that is not is left alone: opening it can initialise hardware nobody is standing by.
    pub fn spawn_startup_attach(state: &Arc<AppState>) {
        let state = Arc::clone(state);
        tokio::spawn(async move {
            for _ in 0..ATTACH_TRIES {
                tokio::time::sleep(ATTACH_INTERVAL).await;
                let Some(device) = state.settings.snapshot().mount.device.clone() else { return };
                if state.mount.status().is_connected() {
                    return;
                }
                if state.indi_detection.status() != IndiDetectionStatus::Running && Self::attach(&state, &device).await {
                    return;
                }
            }
        });
    }

    /// Whether there is nothing more to try.
    pub async fn attach(state: &Arc<AppState>, device: &str) -> bool {
        let (Some(plugin), Ok(server)) = (state.plugins.mount(), server(state)) else { return true };
        let Ok(devices) = plugin.devices(&server).await else { return false };
        match devices.iter().find(|listed| listed.name == device) {
            // Listing takes seconds: the observer may have chosen for themselves meanwhile.
            Some(_) if !still_wanted(state, device) => true,
            Some(listed) if listed.connected => {
                if let Err(e) = Self::connect(state, device, None).await {
                    warn!(device, error = %e, "Could not attach to the telescope last used");
                }
                true
            }
            Some(_) => {
                debug!(device, "The telescope last used is not connected; leaving it so");
                true
            }
            None => false,
        }
    }
}

fn server(state: &AppState) -> MountResult<MountServer> {
    let settings = state.settings.snapshot();
    if settings.indi_server_mode == IndiServerMode::Off || settings.indi_server_host.is_empty() {
        return Err(MountError::NoServer);
    }
    Ok(MountServer { host: settings.indi_server_host.clone(), port: settings.indi_server_port })
}

fn remember(state: &AppState, device: Option<String>) {
    let changed = state.settings.update(|settings| std::mem::replace(&mut settings.mount.device, device.clone()) != device);
    if changed {
        state.save_settings();
        let _ = state.events.send(ServerEvent::SettingsUpdated);
    }
}

/// Whether startup may still attach to `device`: nothing was connected or forgotten since.
fn still_wanted(state: &AppState, device: &str) -> bool {
    state.mount.status().link == MountLink::Disconnected && state.settings.snapshot().mount.device.as_deref() == Some(device)
}

/// The exposure of the camera that solves, and whether it is running at all.
fn solving_exposure(state: &AppState) -> Option<Duration> {
    let settings = state.settings.snapshot();
    let capturing = matches!(state.capture_state(), CaptureState::Capturing | CaptureState::Starting);
    let exposure_us = if state.guide_holds_solving() {
        settings.profile_for(CameraRole::Guide).exposure_us
    } else if capturing {
        settings.exposure_us
    } else {
        return None;
    };
    Some(Duration::from_micros(exposure_us))
}

/// The plugin's port. Weak: the plugin outlives the state in a test process.
struct SessionPort(Weak<AppState>);

#[async_trait]
impl MountEvents for SessionPort {
    fn status(&self, status: MountStatus) {
        if let Some(state) = self.0.upgrade() {
            state.mount.report(status);
        }
    }

    fn slew_started(&self) {
        if let Some(state) = self.0.upgrade() {
            state.mount.slew_started();
        }
    }

    fn slew_moved(&self) {
        let Some(state) = self.0.upgrade() else { return };
        state.mount.slew_moved();
        state.push_to_announcer.fix_outdated();
    }

    /// Push-To takes a small shift for drift and would not solve again; and a solve still
    /// running is of the sky the mount left. After a cancel it takes the shift for a push,
    /// and would solve.
    fn slew_ended(&self) {
        let Some(state) = self.0.upgrade() else { return };
        let solve = state.mount.slew_ended();
        tokio::spawn(async move {
            if solve {
                PushToService::solve_at_rest(&state).await;
            } else {
                PushToService::cancel_at_rest(&state).await;
            }
        });
    }

    async fn centring(&self) -> Centring {
        let Some(state) = self.0.upgrade() else { return Centring::NoSolver };
        let ready = match state.plugins.push_to_solver() {
            Some(solver) => solver.get_status().await.solver_ready,
            None => false,
        };
        if !ready {
            return Centring::NoSolver;
        }
        match solving_exposure(&state) {
            Some(exposure) => Centring::Within(FIX_WAIT.max(exposure * 3)),
            None => Centring::NoCamera,
        }
    }

    fn may_move(&self) -> bool {
        self.0.upgrade().is_some_and(|state| state.plugins.licensed())
    }
}

#[cfg(test)]
#[path = "mount_service_tests.rs"]
mod tests;
