//! Push-To navigation API handlers

use axum::{
    extract::{Query, State},
    http::StatusCode,
    Json,
};
use serde::Serialize;
use std::sync::Arc;

use super::super::dto::{
    ApiResponse, MessageResponse, PushToConfigRequest, SearchCatalogRequest, SetTargetRequest,
};
use super::{ApiFailure, ApiReply};
use crate::push_to::{CatalogEntryResponse, CoordinateResponse};
use crate::session::services::{PushToService, PushToStatus};
use crate::session::state::AppState;

/// GET /api/push-to/status
///
/// Get the current Push-To navigation status
pub async fn get_push_to_status(State(state): State<Arc<AppState>>) -> Json<ApiResponse<PushToStatus>> {
    ApiResponse::ok(PushToService::get_status(&state).await)
}

/// The target that was set: the catalog's entry for a name, else the coordinates.
#[derive(Serialize)]
#[serde(untagged)]
pub enum TargetSet {
    Entry(Box<CatalogEntryResponse>),
    Coordinates(CoordinateResponse),
}

/// POST /api/push-to/target
///
/// Set the current target (by name or coordinates)
pub async fn set_push_to_target(
    State(state): State<Arc<AppState>>,
    Json(request): Json<SetTargetRequest>,
) -> ApiReply<TargetSet> {
    let target = match (&request.name, request.ra_degrees, request.dec_degrees) {
        (Some(name), ..) => TargetSet::Entry(Box::new(PushToService::set_target_by_name(&state, name).await?)),
        (None, Some(ra), Some(dec)) => {
            TargetSet::Coordinates(PushToService::set_target_by_coords(&state, ra, dec).await?)
        }
        _ => {
            return Err(ApiFailure::new(
                StatusCode::BAD_REQUEST,
                "Must provide either 'name' or both 'ra_degrees' and 'dec_degrees'",
            ))
        }
    };
    Ok(ApiResponse::ok(target))
}

/// DELETE /api/push-to/target
///
/// Clear the current target
pub async fn clear_push_to_target(State(state): State<Arc<AppState>>) -> ApiReply<MessageResponse> {
    PushToService::clear_target(&state).await?;
    Ok(ApiResponse::ok(MessageResponse { message: "Target cleared".to_string(), camera_id: None }))
}

/// POST /api/push-to/cancel
///
/// Cancel the current plate solving process
pub async fn cancel_push_to_solve(State(state): State<Arc<AppState>>) -> ApiReply<MessageResponse> {
    let message = match PushToService::cancel_solve(&state).await? {
        true => "Plate solve cancelled",
        false => "No plate solve was running",
    };
    Ok(ApiResponse::ok(MessageResponse { message: message.to_string(), camera_id: None }))
}

/// GET /api/push-to/catalog/search
///
/// Search the target catalog
pub async fn search_catalog(
    State(state): State<Arc<AppState>>,
    Query(params): Query<SearchCatalogRequest>,
) -> Json<ApiResponse<Vec<CatalogEntryResponse>>> {
    ApiResponse::ok(PushToService::search_catalog(&state, &params.query, params.bounded_limit()).await)
}

/// POST /api/push-to/config
///
/// Choose the solver's star database
pub async fn update_push_to_config(
    State(state): State<Arc<AppState>>,
    Json(request): Json<PushToConfigRequest>,
) -> ApiReply<PushToStatus> {
    if let Some(path) = &request.database_path {
        PushToService::load_database(&state, path).await?;
    }
    Ok(ApiResponse::ok(PushToService::get_status(&state).await))
}
