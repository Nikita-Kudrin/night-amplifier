//! Settings API handlers

use axum::{extract::State, Json};
use std::sync::Arc;

use super::super::dto::{ApiResponse, SettingsResponse, UpdateSettingsRequest};
use super::ApiReply;
use crate::session::services::SettingsService;
use crate::session::state::{AppState, StackingType, StackingTypeInfo};

fn current_settings(state: &AppState) -> Json<ApiResponse<SettingsResponse>> {
    ApiResponse::ok(SettingsResponse::from(&*state.settings.snapshot()))
}

/// GET /api/settings
///
/// Get current capture settings
pub async fn get_settings(State(state): State<Arc<AppState>>) -> Json<ApiResponse<SettingsResponse>> {
    current_settings(&state)
}

/// GET /api/settings/stacking-types
///
/// Get list of available stacking types with their capabilities
pub async fn get_stacking_types() -> Json<ApiResponse<Vec<StackingTypeInfo>>> {
    ApiResponse::ok(StackingType::all().iter().map(|t| t.info()).collect())
}

/// POST /api/settings
///
/// Update capture settings
pub async fn update_settings(
    State(state): State<Arc<AppState>>,
    Json(request): Json<UpdateSettingsRequest>,
) -> ApiReply<SettingsResponse> {
    SettingsService::update(&state, request).await?;
    Ok(current_settings(&state))
}

/// POST /api/settings/reset
///
/// Put every Settings-tab value back at its default; the capture controls, camera
/// hardware, equipment and simulated cameras are kept.
pub async fn reset_settings(State(state): State<Arc<AppState>>) -> Json<ApiResponse<SettingsResponse>> {
    SettingsService::reset(&state).await;
    current_settings(&state)
}
