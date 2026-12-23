//! Telescope mounts (Pro feature): the boundary only, so a target can be a GoTo when a
//! mount is connected. Pro's plugin owns every command a mount is sent; the session tells
//! it where to go and what Push-To's plate solves found, and hears back through
//! [`MountEvents`].
//!
//! GoTo is Push-To with a motor: which camera solves, when, and what "on target" means
//! stay Push-To's. Positions here are J2000, as the catalog and the solver have them.

mod error;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
mod types;

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;

pub use error::{MountError, MountResult};
pub use types::{
    GotoOptions, GotoOutcome, GotoPhase, GotoRun, MountDevice, MountLink, MountPort, MountServer, MountSettings,
    MountStatus, Site, SkyPosition,
};

/// Whether a run may wait for a plate solve, asked on arrival and while it waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Centring {
    /// A solve can come: wait at most this long after the slew. A mount must not start
    /// moving by itself when a cloud clears half an hour later.
    Within(Duration),
    NoSolver,
    NoCamera,
}

/// What the plugin asks and tells the session.
#[async_trait]
pub trait MountEvents: Send + Sync {
    /// The mount's state, whenever it changed. Sent as often as the driver reports: the
    /// session thins it out for clients.
    fn status(&self, status: MountStatus);
    /// A slew is asked for. A sub exposed from here on may show moving sky.
    fn slew_started(&self);
    /// The mount is on its way, or may be: told once a slew, and never of one it refused.
    fn slew_moved(&self);
    /// It has ended, whether it arrived or not, and the mount has been still for a moment.
    fn slew_ended(&self);
    async fn centring(&self) -> Centring;
    /// Read before every command that moves or syncs the mount: the licence may lapse in
    /// the middle of a run.
    fn may_move(&self) -> bool;
}

/// Not licence-gated: stopping hardware is never a Pro feature. The session keeps the one
/// [`MountPlugin::connect`] returned.
#[async_trait]
pub trait MountStop: Send + Sync {
    /// Ends the run and aborts any motion. Safe to call at any time.
    async fn stop(&self);
}

#[async_trait]
pub trait MountPlugin: Send + Sync {
    /// Hand the plugin the port it reports through.
    fn init(&self, _events: Arc<dyn MountEvents>) {}

    /// The telescopes `server`'s drivers are for, connected or not.
    async fn devices(&self, server: &MountServer) -> MountResult<Vec<MountDevice>>;

    /// Opens `device`, switching its driver on at `port` (or as it is configured).
    async fn connect(
        &self,
        server: &MountServer,
        device: &str,
        port: Option<MountPort>,
    ) -> MountResult<Arc<dyn MountStop>>;

    /// Drops our link. The driver stays connected: other programs may be using it.
    async fn disconnect(&self);

    async fn unpark(&self) -> MountResult<()>;

    /// For a mount that has none; its driver keeps it.
    async fn set_site(&self, site: Site) -> MountResult<()>;

    /// Starts a run to `target`, ending any other. Returns once the mount is told to go, or
    /// says why it stays.
    async fn goto(&self, target: SkyPosition, options: GotoOptions) -> MountResult<()>;

    /// Push-To solved a frame exposed wholly after the last slew. Ignored without a run.
    fn field_solved(&self, position: SkyPosition, fov_deg: f64);

    /// Whether a run waits for that solve.
    fn awaits_solve(&self) -> bool;
}
