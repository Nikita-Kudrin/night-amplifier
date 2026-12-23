//! Telescope mount handlers. There is none for a GoTo: a target picked through
//! `push-to/target` is one while a telescope is connected.

use std::sync::Arc;

use axum::{extract::State, http::StatusCode, response::{IntoResponse, Response}, Json};
use serde::Serialize;

use super::super::dto::{ApiResponse, ConnectTelescopeRequest};
use super::super::error::HttpStatus;
use crate::mount::{MountError, MountResult, Site};
use crate::session::services::MountService;
use crate::session::state::AppState;

fn answer<T: Serialize>(result: MountResult<T>) -> Response {
    match result {
        Ok(data) => (StatusCode::OK, ApiResponse::ok(data)).into_response(),
        Err(e) => (e.status_code(), ApiResponse::err::<()>(e.to_string())).into_response(),
    }
}

/// The mount as it stands after `result`.
fn status_after(state: &AppState, result: MountResult<()>) -> Response {
    answer(result.map(|()| state.mount.status()))
}

/// GET /api/mount/status
pub async fn get_mount_status(State(state): State<Arc<AppState>>) -> Response {
    let licensed = state.plugins.mount().map(|_| ()).ok_or(MountError::PluginRequired);
    status_after(&state, licensed)
}

/// GET /api/mount/devices
///
/// The telescopes on the INDI server, connected or not.
pub async fn list_telescopes(State(state): State<Arc<AppState>>) -> Response {
    answer(MountService::devices(&state).await)
}

/// POST /api/mount/connect
pub async fn connect_telescope(
    State(state): State<Arc<AppState>>,
    Json(request): Json<ConnectTelescopeRequest>,
) -> Response {
    let connected = MountService::connect(&state, &request.device, request.port).await;
    status_after(&state, connected)
}

/// POST /api/mount/disconnect
pub async fn disconnect_telescope(State(state): State<Arc<AppState>>) -> Response {
    status_after(&state, MountService::disconnect(&state).await)
}

/// POST /api/mount/stop
///
/// Aborts any motion. Works after the licence lapsed, for the telescope it connected.
pub async fn stop_telescope(State(state): State<Arc<AppState>>) -> Response {
    status_after(&state, MountService::stop(&state).await)
}

/// POST /api/mount/unpark
pub async fn unpark_telescope(State(state): State<Arc<AppState>>) -> Response {
    status_after(&state, MountService::unpark(&state).await)
}

/// POST /api/mount/site
///
/// Where a telescope without a site stands; its driver keeps it.
pub async fn set_telescope_site(State(state): State<Arc<AppState>>, Json(site): Json<Site>) -> Response {
    status_after(&state, MountService::set_site(&state, site).await)
}
