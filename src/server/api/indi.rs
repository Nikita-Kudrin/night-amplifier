//! INDI API handlers: the Settings section's Test and Detect buttons.

use std::sync::Arc;

use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use super::super::dto::{ApiResponse, IndiDetectRequest, IndiTestRequest};
use super::super::error::HttpStatus;
use crate::session::services::IndiService;
use crate::session::state::AppState;

/// POST /api/indi/test
///
/// What one server proves: `verified` only when a libindi driver answered.
pub async fn test_connection(
    State(state): State<Arc<AppState>>,
    Json(request): Json<IndiTestRequest>,
) -> axum::response::Response {
    match IndiService::test(&state, request.host, request.port).await {
        Ok(probe) => (StatusCode::OK, ApiResponse::ok(probe)).into_response(),
        Err(e) => (e.status_code(), ApiResponse::err::<()>(e.to_string())).into_response(),
    }
}

/// POST /api/indi/detect
///
/// Every INDI server found within the detection deadline. Adopts nothing.
pub async fn detect(
    State(state): State<Arc<AppState>>,
    Json(request): Json<IndiDetectRequest>,
) -> axum::response::Response {
    match IndiService::detect(&state, request.scan_network).await {
        Ok(result) => (StatusCode::OK, ApiResponse::ok(result)).into_response(),
        Err(e) => (e.status_code(), ApiResponse::err::<()>(e.to_string())).into_response(),
    }
}
