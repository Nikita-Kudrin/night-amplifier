//! Simulated camera configuration API handlers

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use std::path::PathBuf;
use std::sync::Arc;
use tracing::{info, warn};

use super::super::dto::{ApiResponse, ConfigureSimulatorRequest, SimulatorConfigResponse};
use super::{ApiFailure, ApiReply};
use crate::session::state::AppState;
use crate::camera::{
    add_simulated_directory, find_image_files, get_simulated_directories, remove_simulated_directory,
};

/// The simulated cameras as they stand, and the files they play. Counted off the async
/// worker: a session's folder can hold thousands, on a USB disk or a network mount.
async fn simulated_cameras() -> SimulatorConfigResponse {
    let dirs = get_simulated_directories();
    let (configured, camera_count) = (!dirs.is_empty(), dirs.len());
    let directory = dirs.first().map(|dir| dir.display().to_string());
    let count = move || dirs.iter().map(|dir| find_image_files(dir).len()).sum::<usize>();
    let files = tokio::task::spawn_blocking(count).await.unwrap_or_default();
    SimulatorConfigResponse {
        configured,
        directory,
        file_count: configured.then_some(files),
        camera_count: Some(camera_count),
        was_added: None,
        message: None,
    }
}

/// POST /api/simulator/configure
///
/// Add a simulated camera directory (supports multiple cameras)
pub async fn configure_simulator(
    State(state): State<Arc<AppState>>,
    Json(request): Json<ConfigureSimulatorRequest>,
) -> ApiReply<SimulatorConfigResponse> {
    let directory = request.directory;
    let was_added = add_simulated_directory(PathBuf::from(&directory)).map_err(|e| {
        warn!(%directory, error = %e, "Failed to add simulated camera");
        ApiFailure::new(StatusCode::BAD_REQUEST, format!("Failed to add simulator: {e}"))
    })?;
    let cameras = simulated_cameras().await;

    let message = if was_added {
        info!(%directory, camera_count = cameras.camera_count, "Simulated camera added");
        state.save_settings();
        "Simulated camera added"
    } else {
        info!(%directory, "Simulated camera directory already exists");
        "Camera with this directory already exists"
    };
    Ok(ApiResponse::ok(SimulatorConfigResponse {
        directory: Some(directory),
        was_added: Some(was_added),
        message: Some(message.to_string()),
        ..cameras
    }))
}

/// GET /api/simulator/config
///
/// Get the current simulated camera configuration
pub async fn get_simulator_config() -> Json<ApiResponse<SimulatorConfigResponse>> {
    ApiResponse::ok(simulated_cameras().await)
}

/// DELETE /api/simulator/:index
///
/// Remove a simulated camera by index
pub async fn remove_simulator(
    State(state): State<Arc<AppState>>,
    Path(index): Path<usize>,
) -> ApiReply<SimulatorConfigResponse> {
    let removed = remove_simulated_directory(index).map_err(|e| {
        warn!(index, error = %e, "Failed to remove simulated camera");
        ApiFailure::new(StatusCode::BAD_REQUEST, format!("Failed to remove simulator: {e}"))
    })?;
    info!(index, path = %removed.display(), "Simulated camera removed");
    state.save_settings();

    Ok(ApiResponse::ok(SimulatorConfigResponse {
        message: Some(format!("Removed simulated camera: {}", removed.display())),
        ..simulated_cameras().await
    }))
}
