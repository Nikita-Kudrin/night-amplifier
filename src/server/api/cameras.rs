//! Camera operations API handlers

use axum::{
    extract::{Path, Query, State},
    Json,
};
use std::sync::Arc;

use crate::session::camera::lifecycle::{DisconnectOutcome, WarmupPolicy};
use super::super::dto::{
    ApiResponse, CameraInfoResponse, CameraListEntry, ConnectCameraRequest, DisconnectCameraRequest,
    DisconnectResponse, MessageResponse, ViewedCameraBody,
};
use crate::session::services::CameraService;
use crate::session::state::{AppState, CameraRole};
use super::optional_body::OptionalBody;
use super::ApiReply;

#[derive(Debug, serde::Deserialize)]
pub struct ListCamerasQuery {
    /// `false` lists what the last enumeration found instead of enumerating again: what a
    /// client re-reads after a sync, which must not cost seconds of USB work each time.
    #[serde(default = "enumerate_by_default")]
    discover: bool,
}

fn enumerate_by_default() -> bool {
    true
}

/// GET /api/cameras[?discover=false]
///
/// List available cameras (both connected and discovered)
pub async fn list_cameras(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ListCamerasQuery>,
) -> Json<ApiResponse<Vec<CameraListEntry>>> {
    let cameras = if query.discover {
        CameraService::list_cameras(&state).await
    } else {
        CameraService::list_known_cameras(&state).await
    };

    ApiResponse::ok(cameras.into_iter().map(|cam| cam.entry()).collect())
}

/// GET /api/cameras/:camera_id
///
/// Get detailed info for a specific camera
pub async fn get_camera_info(
    State(state): State<Arc<AppState>>,
    Path(camera_id): Path<String>,
) -> ApiReply<CameraInfoResponse> {
    let camera = CameraService::get_camera_info(&state, &camera_id).await?;
    Ok(ApiResponse::ok(CameraInfoResponse::from_info(&camera.info, &camera_id)))
}

/// POST /api/cameras/:camera_id/connect
///
/// Connect to a camera. The optional body `{"role": "main" | "guide"}` says which
/// position it takes; no body means the imaging camera.
pub async fn connect_camera(
    State(state): State<Arc<AppState>>,
    Path(camera_id): Path<String>,
    body: Option<Json<ConnectCameraRequest>>,
) -> ApiReply<MessageResponse> {
    let role = body
        .and_then(|Json(req)| req.role)
        .unwrap_or(CameraRole::Main);

    // Read before connecting: `connect` is idempotent and returns the existing info, so
    // asking afterwards cannot tell the two apart.
    let was_already_connected = state.roster.contains(&camera_id);

    let camera = CameraService::connect_camera(&state, &camera_id, role).await?;
    let message = if was_already_connected {
        "Camera already connected".to_string()
    } else {
        format!("Camera '{}' connected as the {} camera", camera.info.name, role.label())
    };
    Ok(ApiResponse::ok(MessageResponse { message, camera_id: Some(camera_id) }))
}

/// POST /api/cameras/:camera_id/disconnect
///
/// Disconnect a camera: stops a capture running on it, and warms a cooled camera up first.
/// The optional body `{"skip_warmup": true}` closes it at once instead, including one
/// already warming up.
pub async fn disconnect_camera(
    State(state): State<Arc<AppState>>,
    Path(camera_id): Path<String>,
    OptionalBody(request): OptionalBody<DisconnectCameraRequest>,
) -> ApiReply<DisconnectResponse> {
    let warmup = if request.skip_warmup {
        WarmupPolicy::Skip
    } else {
        WarmupPolicy::WhenPossible
    };
    let (message, warming_up, remaining) =
        match CameraService::disconnect_camera(&state, &camera_id, warmup).await? {
            DisconnectOutcome::Disconnected => ("Camera disconnected", false, None),
            DisconnectOutcome::WarmingUp { remaining } => {
                ("Camera warming up; it disconnects once warm", true, remaining)
            }
        };
    Ok(ApiResponse::ok(DisconnectResponse {
        message: message.to_string(),
        camera_id,
        warming_up,
        warmup_remaining_s: remaining.map(|left| left.as_secs()),
    }))
}

/// DELETE /api/cameras/recovery/{role}
///
/// Dismiss the warning automatic recovery left when it gave up on `role`'s camera. The
/// server restates a give-up on every sync until a camera connects into the role, so a
/// dismissal only on the page came back after every reconnect.
pub async fn dismiss_recovery_failure(
    State(state): State<Arc<AppState>>,
    Path(role): Path<CameraRole>,
) -> Json<ApiResponse<MessageResponse>> {
    let message = if CameraService::dismiss_recovery_failure(&state, role) {
        "Recovery warning dismissed."
    } else {
        "No recovery warning to dismiss."
    };
    ApiResponse::ok(MessageResponse { message: message.to_string(), camera_id: None })
}

/// PUT /api/view/camera
///
/// The operator's Guide toggle on `/`: which camera `/guest` and `/eyepiece`
/// show. Every client hears the change as `viewed_camera_changed`.
pub async fn select_viewed_camera(
    State(state): State<Arc<AppState>>,
    Json(request): Json<ViewedCameraBody>,
) -> ApiReply<ViewedCameraBody> {
    CameraService::select_viewed_camera(&state, request.camera)?;
    Ok(ApiResponse::ok(ViewedCameraBody { camera: state.viewed_camera.get() }))
}
