//! Capture control API handlers

use axum::{
    extract::State,
    http::header,
    response::{IntoResponse, Response},
    Json,
};
use std::sync::Arc;

use super::super::dto::{
    ApiResponse, CaptureStatusResponse, MessageResponse, StartCaptureRequest, StopCaptureRequest,
};
use crate::session::error::ApiError;
use crate::session::services::CaptureService;
use crate::session::state::{AppState, CameraRole};
use super::optional_body::OptionalBody;
use super::ApiFailure;

/// POST /api/capture/start
///
/// Start the camera the request names. The optional body `{"role": "main" | "guide"}`
/// says which one; no body means the imaging camera, so a client that predates roles
/// keeps working.
pub async fn start_capture(
    State(state): State<Arc<AppState>>,
    OptionalBody(request): OptionalBody<StartCaptureRequest>,
) -> Response {
    let role = request.role.unwrap_or(CameraRole::Main);

    match CaptureService::start(&state, request.camera_id, role).await {
        Ok(camera_id) => ApiResponse::ok(MessageResponse {
            message: match role {
                CameraRole::Main => "Capture started".to_string(),
                CameraRole::Guide => "Guide camera running".to_string(),
            },
            camera_id: Some(camera_id),
        })
        .into_response(),
        Err(e) => {
            let retry_after = matches!(e, ApiError::HardwareBenchmarkRunning)
                .then_some([(header::RETRY_AFTER, BENCHMARK_RETRY_AFTER_SECS)]);
            (retry_after, ApiFailure::from(e)).into_response()
        }
    }
}

/// A first-start benchmark takes seconds on a laptop and up to a minute on a Pi.
const BENCHMARK_RETRY_AFTER_SECS: &str = "5";

/// POST /api/capture/stop
///
/// Stop the camera the request names. See [`start_capture`] for `role`.
pub async fn stop_capture(
    State(state): State<Arc<AppState>>,
    OptionalBody(request): OptionalBody<StopCaptureRequest>,
) -> Json<ApiResponse<MessageResponse>> {
    let role = request.role.unwrap_or(CameraRole::Main);

    let was_running = CaptureService::stop(&state, role).await;

    let message = match (role, was_running) {
        (CameraRole::Main, true) => "Capture stopping",
        (CameraRole::Main, false) => "No capture in progress",
        (CameraRole::Guide, true) => "Guide camera stopping",
        (CameraRole::Guide, false) => "The guide camera is not running",
    };

    ApiResponse::ok(MessageResponse { message: message.to_string(), camera_id: None })
}

/// GET /api/capture/status
///
/// Get current capture status
pub async fn get_capture_status(State(state): State<Arc<AppState>>) -> Json<ApiResponse<CaptureStatusResponse>> {
    let capture_state = state.capture_state();
    let settings = state.settings.snapshot();
    ApiResponse::ok(CaptureStatusResponse::new(capture_state, &state.stats, &settings))
}
