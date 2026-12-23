//! Push-To Navigation Service
//!
//! Service layer for plate solving and telescope navigation guidance.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;

use super::super::events::{PushToTarget, ServerEvent, SolveStatus};
use super::super::state::AppState;
use super::MountService;
use night_amplifier_core::mount::SkyPosition;
use night_amplifier_core::push_to::{
    CatalogEntryResponse, CoordinateResponse, PushToDirectionResponse, PushToError, PushToResult,
    PushToStatusResponse, TelescopeSettings,
};

/// `GET /api/push-to/status`: the plugin's answer, plus what the sync snapshot restates.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct PushToStatus {
    /// Whether the solver database is loaded
    pub solver_ready: bool,
    /// Whether a plate solve is currently in progress
    pub is_solving: bool,
    pub current_target: Option<CatalogEntryResponse>,
    pub last_position: Option<CoordinateResponse>,
    pub direction: Option<PushToStatusDirection>,
    pub solve: SolveStatus,
    /// Why solving is idle, as `push_to_blocked` last said it.
    pub blocker: Option<String>,
}

/// The plugin's direction with the field of view the last announced one carried.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct PushToStatusDirection {
    #[serde(flatten)]
    pub direction: PushToDirectionResponse,
    pub fov_deg: Option<f64>,
}

/// Push-To navigation service
pub struct PushToService;

impl PushToService {
    /// Get the current Push-To status
    ///
    /// Read-only on purpose. `PushToState` mirrors the plugin so the stacking thread
    /// can gate plate solving without awaiting it, but a status poll is the wrong
    /// place to repair that mirror: `solving_in_progress` is a latch owned by
    /// `solve_frame`, and clearing it here would let a second solve start under one
    /// already in flight. The mirror is kept in sync by the target mutations below
    /// and `solve_frame`'s own authoritative read of the plugin.
    pub async fn get_status(state: &AppState) -> PushToStatus {
        let plugin = match state.plugins.push_to_solver() {
            Some(plugin) => plugin.get_status().await,
            None => PushToStatusResponse {
                solver_ready: false,
                is_solving: false,
                current_target: None,
                last_position: None,
                direction: None,
            },
        };
        let announced = &state.push_to_announcer;
        PushToStatus {
            solver_ready: plugin.solver_ready,
            is_solving: plugin.is_solving,
            current_target: plugin.current_target,
            last_position: plugin.last_position,
            direction: plugin.direction.map(|direction| PushToStatusDirection {
                direction,
                fov_deg: announced.direction().and_then(|d| d.fov_deg),
            }),
            solve: announced.solve(),
            blocker: announced.blocker(),
        }
    }

    /// Cancel the current plate solving process, and the GoTo it was for.
    ///
    /// The event is sent only when a solve was actually in flight. Announcing an
    /// unconditional `PositionSolveFailed` meant every settings save that touched
    /// the telescope block rendered as "Failed to find M31" in the status bar, and
    /// a cancel is not a failure in any case — reporting it as one made a still-good
    /// last position look untrustworthy.
    pub async fn cancel_solve(state: &AppState) -> PushToResult<bool> {
        // Before the licence is asked for: stopping a mount needs none.
        MountService::cancel_run(state).await;
        let Some(plugin) = state.plugins.push_to_solver() else {
            return Err(PushToError::PluginRequired);
        };

        let was_solving = plugin.cancel_solve().await?;
        if was_solving {
            state.push_to_announcer.announce(ServerEvent::plate_solving_cancelled());
        }
        Ok(was_solving)
    }

    /// Abandon any solve in flight and arm a fresh one.
    ///
    /// For changes that invalidate the solve rather than the pointing — focal length,
    /// sensor, binning. A bare cancel is not enough: the star field has not changed,
    /// so the movement detector would report `Idle` on every later frame and nothing
    /// would ever re-solve against the new optics.
    pub async fn restart_solve(state: &AppState, reason: &str) -> PushToResult<()> {
        let Some(plugin) = state.plugins.push_to_solver() else {
            return Ok(()); // No plugin available; nothing to restart.
        };

        plugin.restart_solve().await?;
        state
            .push_to_announcer
            .announce(ServerEvent::plate_solving_restarted(reason));
        Ok(())
    }

    /// [`Self::restart_solve`] once a mount has stopped: see
    /// [`PushToSolverPlugin::solve_at_rest`](night_amplifier_core::push_to::PushToSolverPlugin::solve_at_rest).
    pub async fn solve_at_rest(state: &AppState) {
        let Some(plugin) = state.plugins.push_to_solver() else { return };
        if plugin.solve_at_rest().await.is_ok() {
            state.push_to_announcer.announce(ServerEvent::plate_solving_restarted("The telescope arrived"));
        }
    }

    /// Keeps a cancel in force once the mount it stopped is still: see
    /// [`PushToSolverPlugin::cancel_at_rest`](night_amplifier_core::push_to::PushToSolverPlugin::cancel_at_rest).
    pub async fn cancel_at_rest(state: &AppState) {
        if let Some(plugin) = state.plugins.push_to_solver() {
            let _ = plugin.cancel_at_rest().await;
        }
    }

    /// Tell the solver the whole rig at once — which camera, through which optics.
    ///
    /// Called on connect and disconnect, not only on a settings change: two cameras sharing
    /// a sensor format leave the telescope profile identical, and the camera name lets the
    /// solver notice a remembered field of view was measured through something else. The
    /// two together are one fact; see [`PushToSolverPlugin::set_rig`].
    ///
    /// No-op without the Pro plugin.
    pub async fn set_rig(state: &AppState, camera: Option<String>, telescope: TelescopeSettings) {
        if let Some(plugin) = state.plugins.push_to_solver() {
            plugin.set_rig(camera, telescope).await;
        }
    }

    /// Search the catalog
    pub async fn search_catalog(
        state: &AppState,
        query: &str,
        limit: usize,
    ) -> Vec<CatalogEntryResponse> {
        if let Some(plugin) = state.plugins.push_to_catalog() {
            plugin.search_catalog(query, limit).await
        } else {
            vec![]
        }
    }

    /// Get all catalog entries of a specific type
    pub async fn get_catalog_by_type(
        state: &AppState,
        catalog_type_str: &str,
    ) -> Vec<CatalogEntryResponse> {
        if let Some(plugin) = state.plugins.push_to_catalog() {
            plugin.get_catalog_by_type(catalog_type_str).await
        } else {
            vec![]
        }
    }

    /// Set target by name; with a telescope connected, go there.
    pub async fn set_target_by_name(
        state: &AppState,
        name: &str,
    ) -> PushToResult<CatalogEntryResponse> {
        if let Some(plugin) = state.plugins.push_to_catalog() {
            let result = plugin.set_target_by_name(name).await?;
            state.set_push_to_has_target(true);
            state.push_to_announcer.target_changed(PushToTarget {
                name: result.name.clone(),
                designation: Some(result.designation.clone()),
                ra_degrees: result.ra_degrees,
                dec_degrees: result.dec_degrees,
            });
            let target = SkyPosition { ra_degrees: result.ra_degrees, dec_degrees: result.dec_degrees };
            MountService::follow_target(state, target).await;
            Ok(result)
        } else {
            Err(PushToError::PluginRequired)
        }
    }

    /// Set target by coordinates; with a telescope connected, go there.
    pub async fn set_target_by_coords(
        state: &AppState,
        ra_degrees: f64,
        dec_degrees: f64,
    ) -> PushToResult<CoordinateResponse> {
        if let Some(plugin) = state.plugins.push_to_catalog() {
            let result = plugin.set_target_by_coords(ra_degrees, dec_degrees).await?;
            state.set_push_to_has_target(true);
            state.push_to_announcer.target_changed(PushToTarget {
                name: Some(result.ra_string.clone() + " " + &result.dec_string),
                designation: None,
                ra_degrees: result.ra_degrees,
                dec_degrees: result.dec_degrees,
            });
            let target = SkyPosition { ra_degrees: result.ra_degrees, dec_degrees: result.dec_degrees };
            MountService::follow_target(state, target).await;
            Ok(result)
        } else {
            Err(PushToError::PluginRequired)
        }
    }

    /// Clear the current target
    pub async fn clear_target(state: &AppState) -> PushToResult<()> {
        MountService::cancel_run(state).await;
        if let Some(plugin) = state.plugins.push_to_catalog() {
            let result = plugin.clear_target().await;
            // Only a clear that actually happened — a failed clear leaves the plugin
            // holding the target, and claiming otherwise would stop plate solving (and
            // tell every client) for a target that is still set.
            if result.is_ok() {
                state.set_push_to_has_target(false);
                state.push_to_announcer.target_cleared();
            }
            result
        } else {
            Err(PushToError::PluginRequired)
        }
    }

    /// Get the push direction (if position and target are both set)
    pub async fn get_direction(state: &AppState) -> Option<PushToDirectionResponse> {
        if let Some(plugin) = state.plugins.push_to_solver() {
            plugin.get_direction().await
        } else {
            None
        }
    }

    /// Update the FOV hint for the solver
    pub async fn set_fov(state: &AppState, fov_degrees: f32) -> PushToResult<()> {
        if let Some(plugin) = state.plugins.push_to_solver() {
            plugin.set_fov(fov_degrees).await
        } else {
            Err(PushToError::PluginRequired)
        }
    }

    /// Update telescope settings on the solver for precise FOV calculation
    pub async fn set_telescope_settings(
        state: &AppState,
        settings: TelescopeSettings,
    ) -> PushToResult<()> {
        if let Some(plugin) = state.plugins.push_to_solver() {
            plugin.set_telescope_settings(settings).await
        } else {
            Ok(()) // No plugin available; not an error
        }
    }

    /// Load a solver database
    pub async fn load_database(state: &AppState, path: &str) -> PushToResult<()> {
        if let Some(plugin) = state.plugins.push_to_catalog() {
            plugin.load_database(path).await
        } else {
            Err(PushToError::PluginRequired)
        }
    }
}

/// Server-side mirror of the Push-To plugin, so the stacking thread can decide whether
/// a plate solve is worth preparing a frame for without awaiting the plugin's own
/// locks. `has_target` is a cache, not the source of truth (the plugin is) — it exists
/// only to keep `capture::solving::plate_solve_available` synchronous and cheap; every
/// consequential check repeats against the plugin inside `solve_frame`. What clients were
/// told is `AppState::push_to_announcer`'s.
///
/// Synchronized field by field, so `AppState` holds it without a lock: the capture
/// threads read it per frame and never wait.
#[derive(Default)]
pub struct PushToState {
    /// Latch owned by `solve_frame`: raised before a solve is dispatched, cleared
    /// when it finishes.
    ///
    /// An `Arc<AtomicBool>` rather than a plain field so [`SolveLatch`] can release
    /// it from `Drop`. As a plain field it was a set/clear pair straddling an
    /// `.await`, and any panic in between left it raised for the life of the
    /// process — with plate solving silently dead from that point on.
    solving: Arc<AtomicBool>,
    /// The same, for the cheap movement watch that runs *while* a solve does — see
    /// [`PushToState::try_begin_watch`]. A second latch rather than a second use of
    /// `solving`, because their whole point is that one of them is raised for minutes
    /// and the other for milliseconds.
    watching: Arc<AtomicBool>,
    /// When a frame was last offered to the solver — see
    /// [`PushToState::try_begin_solve`].
    last_attempt: std::sync::Mutex<Option<Instant>>,
    /// When a frame was last offered to the movement watch.
    last_watch: std::sync::Mutex<Option<Instant>>,
    /// Whether the plugin currently holds a target. Written by the target
    /// mutations in [`PushToService`] and re-synced from `solve_frame`.
    has_target: AtomicBool,
}

impl PushToState {
    /// Whether a solve is running right now.
    pub fn is_solving(&self) -> bool {
        self.solving.load(Ordering::SeqCst)
    }

    pub fn has_target(&self) -> bool {
        self.has_target.load(Ordering::SeqCst)
    }

    pub fn set_has_target(&self, has_target: bool) {
        self.has_target.store(has_target, Ordering::SeqCst);
    }

    /// Claim the solve slot, or `None` if one is already running or the previous
    /// offer was too recent. The compare-and-swap makes this a claim, not a
    /// check-then-set — two frames arriving together would both pass a bare read.
    /// `min_interval` bounds the movement check's cost: every offered frame runs a
    /// full sensitive star detection over the whole sensor (3008x3008x3 in the field
    /// log) just to decide the view hasn't changed (almost always true) — a no-op at
    /// ~1fps deep-sky, but stops a short-exposure run from paying it per frame.
    pub fn try_begin_solve(&self, now: Instant, min_interval: Duration) -> Option<SolveLatch> {
        if let Some(previous) = *self.last_attempt.lock().unwrap() {
            if now.saturating_duration_since(previous) < min_interval {
                return None;
            }
        }

        let latch = self
            .solving
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| SolveLatch(Arc::clone(&self.solving)))?;

        *self.last_attempt.lock().unwrap() = Some(now);
        Some(latch)
    }

    /// Whether offering a frame right now could possibly do anything, given how
    /// recently the last one was.
    ///
    /// Advisory, not a claim: the compare-and-swap in the `try_begin_*` pair is still
    /// what decides. This exists so `plate_solve_available` can decline *before* the
    /// caller clones a frame handle and spawns a task for an offer that the cadence
    /// floor is about to drop — a live handle at the wrong moment makes the render
    /// task's `Arc::try_unwrap` fail and copy a full-resolution frame instead.
    pub fn offer_is_due(&self, now: Instant, solve_floor: Duration, watch_floor: Duration) -> bool {
        let (last, floor) = if self.is_solving() {
            (self.last_watch.lock().unwrap(), watch_floor)
        } else {
            (self.last_attempt.lock().unwrap(), solve_floor)
        };
        match *last {
            Some(previous) => now.saturating_duration_since(previous) >= floor,
            None => true,
        }
    }

    /// Claim the *watch* slot: permission to run the movement check on this frame
    /// while a solve is in flight, or `None` if one is already running or the last
    /// was too recent.
    ///
    /// Rate-limited on its own clock. `last_attempt` belongs to the solve path and is
    /// stamped once per ladder, so sharing it would let the watch run flat out for the
    /// minutes a full-sky search takes — each run costing a full sensitive detection
    /// over the whole sensor.
    pub fn try_begin_watch(&self, now: Instant, min_interval: Duration) -> Option<WatchLatch> {
        if let Some(previous) = *self.last_watch.lock().unwrap() {
            if now.saturating_duration_since(previous) < min_interval {
                return None;
            }
        }

        let latch = self
            .watching
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| WatchLatch(Arc::clone(&self.watching)))?;

        *self.last_watch.lock().unwrap() = Some(now);
        Some(latch)
    }
}

/// Holds the solve latch raised for as long as it lives.
pub struct SolveLatch(Arc<AtomicBool>);

impl Drop for SolveLatch {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Holds the watch latch raised for as long as it lives.
pub struct WatchLatch(Arc<AtomicBool>);

impl Drop for WatchLatch {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}
