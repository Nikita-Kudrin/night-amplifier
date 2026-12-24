//! INDI API handlers: the Settings section's Test and Detect buttons.

use std::sync::Arc;

use axum::{extract::State, Json};

use super::super::dto::{ApiResponse, IndiDetectRequest, IndiTestRequest};
use super::ApiReply;
use crate::session::services::{IndiDetectionResult, IndiServerProbe, IndiService};
use crate::session::state::AppState;

/// POST /api/indi/test
///
/// What one server proves: `verified` only when a libindi driver answered.
pub async fn test_connection(
    State(state): State<Arc<AppState>>,
    Json(request): Json<IndiTestRequest>,
) -> ApiReply<IndiServerProbe> {
    Ok(ApiResponse::ok(IndiService::test(&state, request.host, request.port).await?))
}

/// POST /api/indi/detect
///
/// Every INDI server found within the detection deadline. Adopts nothing.
pub async fn detect(
    State(state): State<Arc<AppState>>,
    Json(request): Json<IndiDetectRequest>,
) -> ApiReply<IndiDetectionResult> {
    Ok(ApiResponse::ok(IndiService::detect(&state, request.scan_network).await?))
}
