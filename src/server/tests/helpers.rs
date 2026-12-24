//! Test helpers for server API tests

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;

use crate::camera::{CameraInfo, ImageFormat, SensorType};
use crate::server::api::{cameras::*, capabilities::*, capture::*, settings::*};
use crate::session::state::*;
use crate::CfaPattern;

/// Create a test app state with default configuration (no settings persistence)
pub fn create_test_state() -> Arc<AppState> {
    let (state, _disk_writer) = AppState::new_for_testing();
    Arc::new(state)
}

/// [`create_test_state`] with a licensed background plugin, for what only a build with
/// background removal can switch on.
pub fn create_test_state_with_background() -> Arc<AppState> {
    use crate::plugins::testing::FakeBackground;
    let (mut state, _disk_writer) = AppState::new_for_testing();
    state.plugins = crate::plugins::Plugins::none()
        .with_background(Arc::new(FakeBackground::flat(0.0)))
        .always_licensed();
    Arc::new(state)
}

/// Create a test router with the given state
pub fn create_test_router(state: Arc<AppState>) -> axum::Router {
    use axum::routing::{get, post};

    axum::Router::new()
        .route("/api/capabilities", get(get_capabilities))
        .route("/api/capture/start", post(start_capture))
        .route("/api/capture/stop", post(stop_capture))
        .route("/api/capture/status", get(get_capture_status))
        .route("/api/settings", get(get_settings))
        .route("/api/settings", post(update_settings))
        .route("/api/settings/reset", post(reset_settings))
        .route("/api/cameras", get(list_cameras))
        .route("/api/cameras/{camera_id}", get(get_camera_info))
        .route("/api/cameras/{camera_id}/connect", post(connect_camera))
        .route(
            "/api/cameras/{camera_id}/disconnect",
            post(disconnect_camera),
        )
        .route("/api/indi/test", post(crate::server::api::indi::test_connection))
        .route("/api/indi/detect", post(crate::server::api::indi::detect))
        .with_state(state)
}

/// Helper to make a GET request and return status + JSON body
pub async fn get_json(app: &axum::Router, uri: &str) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: Value = serde_json::from_slice(&body).unwrap_or(json!({}));

    (status, json)
}

/// Helper to make a POST request with JSON body
pub async fn post_json(app: &axum::Router, uri: &str, body: Value) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: Value = serde_json::from_slice(&body).unwrap_or(json!({}));

    (status, json)
}

/// Add a mock camera to the state for testing
pub async fn add_mock_camera(state: &Arc<AppState>, camera_id: &str) {
    let info = CameraInfo {
        name: "Test Camera".to_string(),
        id: 0,
        max_width: 1920,
        max_height: 1080,
        pixel_size_x_um: 2.9,
        pixel_size_y_um: 2.9,
        sensor_type: SensorType::Color,
        bayer_pattern: Some(CfaPattern::Rggb),
        has_cooler: true,
        has_dew_heater: false,
        min_temp_c: Some(-40.0),
        max_temp_c: Some(20.0),
        has_shutter: false,
        is_usb3: true,
        bit_depth: 12,
        supported_bins: vec![1, 2, 4],
        frame_step: (1, 1),
        supported_formats: vec![ImageFormat::Raw8, ImageFormat::Raw16],
        min_exposure_us: 100,
        max_exposure_us: 3_600_000_000,
        min_gain: 0,
        max_gain: 500,
        unity_gain: 100,
        hcg_gain: 120,
        sensor_modes: Vec::new(),
        serial: None,
        link: crate::camera::CameraLink::Usb,
    };

    let camera = ConnectedCameraInfo {
        id: camera_id.to_string(),
        provider: "Mock".to_string(),
        index: 0,
        role: CameraRole::Main,
        info,
    };
    state.roster.install(camera, true);
}
