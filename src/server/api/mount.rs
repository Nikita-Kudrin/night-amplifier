//! Telescope mount handlers. There is none for a GoTo: a target picked through
//! `push-to/target` is one while a telescope is connected.

use std::sync::Arc;

use axum::{extract::State, Json};

use super::super::dto::{ApiResponse, ConnectTelescopeRequest};
use super::ApiReply;
use crate::mount::{MountDevice, MountError, MountResult, MountStatus, Site};
use crate::session::services::MountService;
use crate::session::state::AppState;

/// The mount as it stands after `result`.
fn status_after(state: &AppState, result: MountResult<()>) -> ApiReply<MountStatus> {
    result?;
    Ok(ApiResponse::ok(state.mount.status()))
}

/// GET /api/mount/status
pub async fn get_mount_status(State(state): State<Arc<AppState>>) -> ApiReply<MountStatus> {
    let licensed = state.plugins.mount().map(|_| ()).ok_or(MountError::PluginRequired);
    status_after(&state, licensed)
}

/// GET /api/mount/devices
///
/// The telescopes on the INDI server, connected or not.
pub async fn list_telescopes(State(state): State<Arc<AppState>>) -> ApiReply<Vec<MountDevice>> {
    Ok(ApiResponse::ok(MountService::devices(&state).await?))
}

/// POST /api/mount/connect
pub async fn connect_telescope(
    State(state): State<Arc<AppState>>,
    Json(request): Json<ConnectTelescopeRequest>,
) -> ApiReply<MountStatus> {
    let connected = MountService::connect(&state, &request.device, request.port).await;
    status_after(&state, connected)
}

/// POST /api/mount/disconnect
pub async fn disconnect_telescope(State(state): State<Arc<AppState>>) -> ApiReply<MountStatus> {
    status_after(&state, MountService::disconnect(&state).await)
}

/// POST /api/mount/stop
///
/// Aborts any motion. Works after the licence lapsed, for the telescope it connected.
pub async fn stop_telescope(State(state): State<Arc<AppState>>) -> ApiReply<MountStatus> {
    status_after(&state, MountService::stop(&state).await)
}

/// POST /api/mount/unpark
pub async fn unpark_telescope(State(state): State<Arc<AppState>>) -> ApiReply<MountStatus> {
    status_after(&state, MountService::unpark(&state).await)
}

/// POST /api/mount/site
///
/// Where a telescope without a site stands; its driver keeps it.
pub async fn set_telescope_site(State(state): State<Arc<AppState>>, Json(site): Json<Site>) -> ApiReply<MountStatus> {
    status_after(&state, MountService::set_site(&state, site).await)
}
