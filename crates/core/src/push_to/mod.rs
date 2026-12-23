//! Push-To Navigation System (Pro feature). Plugin interfaces only, so Community
//! compiles safely while the functionality itself is gated. The ports speak this
//! module's own types ([`types`], [`events`]); the server maps them to the wire.
//!
//! Split into three sub-traits (Interface Segregation):
//! - [`PushToSolverPlugin`] — plate solving, position tracking, direction calculation
//! - [`PushToCatalogPlugin`] — catalog search, target selection, database loading
//! - [`PushToInstallerPlugin`] — ASTAP and catalog installation management

pub mod error;
pub mod events;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
mod types;

pub use error::{PushToError, PushToResult};
pub use events::{PushToEvent, PushToEvents};
pub use types::{
    AstapStatusResponse, CatalogEntryResponse, CatalogStatusResponse, CoordinateResponse,
    DatabaseTypeResponse, DirectionHint, InstalledDatabaseInfo, PushToDirectionResponse, PushToPositionResponse,
    PushToStatusResponse, TelescopeSettings,
};

use std::sync::Arc;

use crate::detection::StarDetector;
use crate::frame::Frame;
use async_trait::async_trait;

/// Where an ASTAP install stands, sent as `stage_id`: the UI names each stage itself and
/// branches on the id, never on wording.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum InstallStage {
    /// Downloading ASTAP CLI binary
    DownloadingCli,
    /// Extracting ASTAP CLI binary
    ExtractingCli,
    /// ASTAP CLI completed
    CliCompleted,
    /// Downloading star database
    DownloadingDatabase,
    /// Extracting star database
    ExtractingDatabase,
    /// Database completed (all done)
    DatabaseCompleted,
    /// Catalog files (used for OpenNGC catalog)
    CatalogFiles,
}

impl InstallStage {
    /// Get overall progress percentage for this stage (0-100)
    pub fn base_progress(&self) -> f32 {
        match self {
            Self::DownloadingCli => 0.0,
            Self::ExtractingCli => 15.0,
            Self::CliCompleted => 20.0,
            Self::DownloadingDatabase => 20.0,
            Self::ExtractingDatabase => 90.0,
            Self::DatabaseCompleted => 100.0,
            Self::CatalogFiles => 0.0,
        }
    }

    /// Get the weight of this stage in overall progress
    pub fn weight(&self) -> f32 {
        match self {
            Self::DownloadingCli => 15.0,      // 0-15%
            Self::ExtractingCli => 5.0,        // 15-20%
            Self::CliCompleted => 0.0,         // checkpoint
            Self::DownloadingDatabase => 70.0, // 20-90%
            Self::ExtractingDatabase => 10.0,  // 90-100%
            Self::DatabaseCompleted => 0.0,    // checkpoint
            Self::CatalogFiles => 100.0,       // independent process
        }
    }
}

/// What one call to [`PushToSolverPlugin::process_new_frame`] actually did.
///
/// The caller needs this to know whether the position it was handed is news. Without
/// it every frame that merely reuses the previous solve is announced as a fresh one:
/// the field log for 2026-08-22 carries ~1500 identical `Plate solve succeeded`
/// lines at one per second, and each of those also overwrites a genuine failure in
/// the UI on the very next frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SolveOutcome {
    /// A plate solve ran on this frame and succeeded.
    Solved,
    /// No solve ran; any position returned is the previous solve's.
    #[default]
    Cached,
    /// No solve ran and there is nothing cached to report.
    Idle,
}

/// The result of offering one frame to the Push-To system.
#[derive(Debug, Clone, Default)]
pub struct FrameOutcome {
    /// Whether `position` came from a solve on this frame or from the cache.
    pub outcome: SolveOutcome,
    /// Current pointing, freshly solved or cached.
    pub position: Option<PushToPositionResponse>,
    /// Direction to the current target, if both are known.
    pub direction: Option<PushToDirectionResponse>,
    /// Why no solve ran, when there is something worth saying. Reported through the
    /// caller's existing de-duplication rather than broadcast by the plugin, so a
    /// state that persists for a hundred frames still costs one event.
    pub blocker: Option<PushToBlocker>,
}

impl FrameOutcome {
    /// Nothing known and nothing done.
    pub fn idle() -> Self {
        Self {
            outcome: SolveOutcome::Idle,
            position: None,
            direction: None,
            blocker: None,
        }
    }

    /// A position and direction reused from an earlier solve.
    pub fn cached(
        position: Option<PushToPositionResponse>,
        direction: Option<PushToDirectionResponse>,
    ) -> Self {
        Self {
            outcome: if position.is_none() {
                SolveOutcome::Idle
            } else {
                SolveOutcome::Cached
            },
            position,
            direction,
            blocker: None,
        }
    }

    /// A position solved on this frame.
    pub fn solved(
        position: PushToPositionResponse,
        direction: Option<PushToDirectionResponse>,
    ) -> Self {
        Self {
            outcome: SolveOutcome::Solved,
            position: Some(position),
            direction,
            blocker: None,
        }
    }

    /// Say why nothing happened on this frame.
    pub fn blocked_by(mut self, blocker: Option<PushToBlocker>) -> Self {
        self.blocker = blocker;
        self
    }
}

/// Why Push-To is not attempting to solve right now.
///
/// Reported so the UI can say *which* precondition is missing. Before this, every
/// one of these cases logged at `debug!` and returned, which is what "I installed
/// ASTAP and nothing happens" looks like from the outside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushToBlocker {
    /// No target has been selected.
    NoTarget,
    /// ASTAP binary or star database is missing.
    SolverNotReady,
    /// A solve failed recently; the next attempt is being held off.
    BackingOff,
    /// The view is changing: the scope is being pushed.
    TelescopeMoving,
    /// The view has stopped changing but has not been still long enough yet.
    Settling,
    /// The frame is too bare to say anything about — smeared past recognition by a
    /// fast slew, or clouded.
    NotEnoughStars,
    /// Stars are still soft or trailed, so a solve would fail on picture quality.
    StarsTrailing,
}

impl PushToBlocker {
    /// Human-readable explanation for the UI.
    ///
    /// These are the *ordinary* states of a manually pushed scope as much as they are
    /// faults — before them the UI went on showing "Found : M31" for the whole time the
    /// user was pushing away from M31, because nothing was emitted between one solve
    /// ending and the next beginning.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::NoTarget => "No target selected",
            Self::SolverNotReady => "ASTAP or its star database is not installed",
            Self::BackingOff => "Waiting before the next solve attempt",
            Self::TelescopeMoving => "Telescope is moving",
            Self::Settling => "Waiting for the view to settle",
            Self::NotEnoughStars => "Not enough stars in view",
            Self::StarsTrailing => "Waiting for the stars to sharpen",
        }
    }
}

/// Plate solving, position tracking, and direction calculation.
#[async_trait]
pub trait PushToSolverPlugin: Send + Sync {
    /// Hand the plugin the port its events go out through.
    fn init(&self, _events: Arc<dyn PushToEvents>) {}

    /// Process a new frame for plate solving.
    ///
    /// The returned [`FrameOutcome`] says whether a solve actually ran, so callers can
    /// tell a fresh position from a cached one.
    async fn process_new_frame(
        &self,
        frame: &Frame,
        detector: &StarDetector,
        wanderer_mode: bool,
    ) -> PushToResult<FrameOutcome>;

    /// Name the camera now producing frames, or `None` when none is connected.
    ///
    /// The solver remembers a field of view per optical configuration (keyed on focal
    /// length, pixel size, sensor height, Barlow) for a fast cold start — but that key
    /// can't tell two cameras sharing a sensor format apart, nor notice an unprofiled
    /// swap. A stale FOV *fails* an otherwise good hinted attempt, forcing the slow
    /// full-sky fallback, so the camera is named here and a remembered FOV from a
    /// different one is discarded before use. Default no-op: only the solver uses this.
    async fn set_active_camera(&self, _camera: Option<String>) {}

    /// Offer a frame while a solve is already running.
    ///
    /// Separate from [`PushToSolverPlugin::process_new_frame`]: that one may block for
    /// a whole ASTAP ladder, this one may not — without it the movement detector went
    /// blind for as long as a solve took (2026-09-01 log: a full-sky search ground for
    /// 223s on a frame whose sky the user had already pushed away from, every frame in between skipped unread — "it doesn't search when I move the scope").
    ///
    /// Returning [`FrameOutcome::cached`] with a blocker is normal; the real work is noticing a slew and abandoning a solve that can no longer be right.
    async fn observe_frame(
        &self,
        frame: &Frame,
        detector: &StarDetector,
        wanderer_mode: bool,
    ) -> PushToResult<FrameOutcome>;

    /// Get the current Push-To navigation status
    async fn get_status(&self) -> PushToStatusResponse;

    /// Cancel the current plate solving process.
    ///
    /// Returns `true` if a solve was actually in flight. Callers use this to avoid
    /// announcing a cancellation that never happened — an unconditional
    /// `PositionSolveFailed` on every settings save reads as "Failed to find M31" in
    /// the status bar.
    async fn cancel_solve(&self) -> PushToResult<bool>;

    /// Cancel any solve in flight and arm the system to solve again on the next
    /// settled frame.
    ///
    /// This is what an equipment change needs: the in-flight solve was computed
    /// against the old focal length or sensor and is worthless, but the user still
    /// wants a position. A bare cancel leaves the movement detector reporting `Idle`
    /// for an unchanged star field, so nothing would ever restart it.
    async fn restart_solve(&self) -> PushToResult<()>;

    /// [`Self::restart_solve`] for a mount that has just stopped: it is known to be still, so
    /// whether the stars look as if they moved is not asked until a solve lands. A growing
    /// stack's star set churns enough for Wanderer's strict check to say "moving" for ever.
    async fn solve_at_rest(&self) -> PushToResult<()> {
        self.restart_solve().await
    }

    /// [`Self::cancel_solve`] for a mount that has just stopped: the field it moved to is not
    /// the movement that would lift the cancel again.
    async fn cancel_at_rest(&self) -> PushToResult<()> {
        self.cancel_solve().await.map(|_| ())
    }

    /// Get the current push direction to target
    async fn get_direction(&self) -> Option<PushToDirectionResponse>;

    /// Update the field-of-view hint for the solver
    async fn set_fov(&self, fov: f32) -> PushToResult<()>;

    /// Update telescope settings for FOV calculation.
    /// The solver will compute the precise image-height FOV from these parameters.
    async fn set_telescope_settings(&self, settings: TelescopeSettings) -> PushToResult<()>;

    /// Name the camera *and* the optics it is looking through, as one change.
    ///
    /// The pair is the solver's rig identity — applying half of it (a new camera behind
    /// the old focal length) never physically existed. Resolving the FOV is a
    /// *mutating* read: an entry whose recorded camera contradicts the one asked about
    /// is discarded, not skipped, so a mismatched pair can permanently delete a
    /// hard-won measurement for the rig being replaced.
    /// Default body applies optics first (least harmful): the only resolve seeing an inconsistent pair sees the *old* camera against *new* optics, which has nothing to discard yet — override to apply both before resolving if possible.
    async fn set_rig(&self, camera: Option<String>, telescope: TelescopeSettings) {
        let _ = self.set_telescope_settings(telescope).await;
        self.set_active_camera(camera).await;
    }
}

/// Plate solves a stack once and lists the catalog objects inside it, so the background
/// model keeps them out (`background::FieldProtection`). Pro: ASTAP and OpenNGC.
///
/// Its own port, not a `PushToSolverPlugin` method: background protection is a consumer
/// of the solver, and a fake for one need not fake the other. It must leave Push-To's
/// state alone (its progress, last fix, scale and blind-rung records): a field solve
/// once showed in the UI as a Push-To solve that never ended, and its failures sent
/// Push-To's next bad frame to the blind rung.
#[async_trait]
pub trait FieldObjectsPlugin: Send + Sync {
    /// Footprints, in `frame`'s pixels, of the catalog objects inside it. `camera` and
    /// `telescope` are the rig the stack came through — the imaging camera's, which is
    /// not the solver's while a guide camera holds Push-To. Gives up after `budget`.
    /// Push-To takes precedence: a Push-To solve starting cancels this one
    /// ([`PushToError::Cancelled`], worth retrying), as does [`Self::cancel`]. A
    /// frame-quality error ([`PushToError::is_frame_quality`]) is worth retrying deeper.
    async fn objects_in_field(
        &self,
        frame: &Frame,
        camera: Option<&str>,
        telescope: &TelescopeSettings,
        detector: &StarDetector,
        budget: std::time::Duration,
    ) -> PushToResult<Vec<crate::background::ProtectedRegion>>;

    /// Abandon the solve in flight, if any (the capture stopped). `true` if one was.
    fn cancel(&self) -> bool;
}

/// Catalog search, target selection, and database operations.
#[async_trait]
pub trait PushToCatalogPlugin: Send + Sync {
    /// Search the catalog for targets matching a query
    async fn search_catalog(&self, query: &str, limit: usize) -> Vec<CatalogEntryResponse>;

    /// Get all catalog entries of a specific type (e.g. "Messier", "NGC", "IC")
    async fn get_catalog_by_type(&self, catalog_type: &str) -> Vec<CatalogEntryResponse>;

    /// Set the current target by catalog name (e.g. "M31", "NGC 7000")
    async fn set_target_by_name(&self, name: &str) -> PushToResult<CatalogEntryResponse>;

    /// Set the current target by RA/Dec coordinates
    async fn set_target_by_coords(&self, ra: f64, dec: f64) -> PushToResult<CoordinateResponse>;

    /// Clear the current target
    async fn clear_target(&self) -> PushToResult<()>;

    /// Load a solver database from the given path
    async fn load_database(&self, path: &str) -> PushToResult<()>;
}

/// ASTAP binary and catalog installation management.
#[async_trait]
pub trait PushToInstallerPlugin: Send + Sync {
    /// Get ASTAP installation status
    async fn get_astap_status(&self) -> AstapStatusResponse;

    /// Get available database types for installation
    async fn get_astap_databases(&self) -> Vec<DatabaseTypeResponse>;

    /// Start ASTAP installation (binary and selected databases). The install is over when
    /// the plugin drops `events`: the session reports it completed if its last event was a
    /// completed component, else failed.
    async fn install_astap(
        &self,
        database_types: &[String],
        events: Arc<dyn PushToEvents>,
    ) -> PushToResult<()>;

    /// Get OpenNGC catalog installation status
    async fn get_catalog_status(&self) -> CatalogStatusResponse;

    /// Start OpenNGC catalog installation. Dropping `events` before its completed or
    /// failed event fails the install.
    async fn install_catalog(
        &self,
        include_stars: bool,
        events: Arc<dyn PushToEvents>,
    ) -> PushToResult<()>;
}

#[cfg(test)]
mod set_rig_tests {
    use super::*;
    use std::sync::Mutex;

    /// Records the order in which the rig's two halves arrive.
    #[derive(Default)]
    struct RecordingPlugin {
        calls: Mutex<Vec<&'static str>>,
    }

    #[async_trait]
    impl PushToSolverPlugin for RecordingPlugin {
        async fn process_new_frame(
            &self,
            _frame: &Frame,
            _detector: &StarDetector,
            _wanderer_mode: bool,
        ) -> PushToResult<FrameOutcome> {
            unreachable!("not exercised by these tests")
        }

        async fn observe_frame(
            &self,
            _frame: &Frame,
            _detector: &StarDetector,
            _wanderer_mode: bool,
        ) -> PushToResult<FrameOutcome> {
            unreachable!("not exercised by these tests")
        }

        async fn get_status(&self) -> PushToStatusResponse {
            PushToStatusResponse {
                solver_ready: false,
                is_solving: false,
                current_target: None,
                last_position: None,
                direction: None,
            }
        }

        async fn cancel_solve(&self) -> PushToResult<bool> {
            Ok(false)
        }

        async fn restart_solve(&self) -> PushToResult<()> {
            Ok(())
        }

        async fn get_direction(&self) -> Option<PushToDirectionResponse> {
            None
        }

        async fn set_fov(&self, _fov: f32) -> PushToResult<()> {
            Ok(())
        }

        async fn set_telescope_settings(&self, _settings: TelescopeSettings) -> PushToResult<()> {
            self.calls.lock().unwrap().push("telescope");
            Ok(())
        }

        async fn set_active_camera(&self, _camera: Option<String>) {
            self.calls.lock().unwrap().push("camera");
        }
    }

    /// The default body has to apply the optics first. Resolving the remembered FOV is
    /// a mutating read that discards an entry whose recorded camera disagrees, so the
    /// only inconsistent pair it may ever see is the *outgoing* camera against the
    /// *incoming* optics — a rig key with no entry, and so nothing to destroy. The
    /// other order asks about the incoming camera against the outgoing optics, which is
    /// a live entry belonging to the rig being replaced.
    #[tokio::test]
    async fn the_default_set_rig_applies_the_optics_before_the_camera() {
        let plugin = RecordingPlugin::default();
        plugin
            .set_rig(Some("Ares-C Pro".into()), TelescopeSettings::default())
            .await;
        assert_eq!(
            *plugin.calls.lock().unwrap(),
            vec!["telescope", "camera"],
            "naming the camera first exposes the FOV cache to a pair that never existed"
        );
    }

    /// Both halves are always applied, including the "no camera connected" case that a
    /// disconnect produces.
    #[tokio::test]
    async fn the_default_set_rig_applies_both_halves_even_with_no_camera() {
        let plugin = RecordingPlugin::default();
        plugin.set_rig(None, TelescopeSettings::default()).await;
        assert_eq!(*plugin.calls.lock().unwrap(), vec!["telescope", "camera"]);
    }
}
