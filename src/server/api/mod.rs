//! REST API router and handler re-exports
//!
//! This module organizes API handlers into resource-based submodules
//! and provides a unified router assembly.

pub mod about;
pub mod ai_compute;
pub mod cameras;
pub mod capabilities;
pub mod capture;
pub mod eyepiece;
mod failure_log;
pub mod indi;
pub mod install;
pub mod optional_body;
pub mod mount;
pub mod push_to;
pub mod settings;
pub mod simulator;
pub mod streams;

use crate::session::state::AppState;
use axum::routing::{delete, get, post, put};
use axum::Router;
use std::sync::Arc;

/// Assembles the full API router
pub fn create_router() -> Router<Arc<AppState>> {
    Router::new()
        // About & License
        .route(
            "/about/license",
            get(about::get_license).post(about::update_license),
        )
        .route(
            "/about/software-licenses",
            get(about::get_software_licenses),
        )
        .route("/about/credits", get(about::get_credits))
        // Capabilities
        .route("/capabilities", get(capabilities::get_capabilities))
        .route("/ai-compute", get(ai_compute::get_ai_compute))
        .route("/ai-compute/benchmark", post(ai_compute::remeasure))
        // Capture
        .route("/capture/start", post(capture::start_capture))
        .route("/capture/stop", post(capture::stop_capture))
        .route("/capture/status", get(capture::get_capture_status))
        // Eyepiece
        .route("/eyepiece/snapshot", get(eyepiece::get_snapshot))
        .route("/streams/viewers", get(streams::get_stream_viewers))
        // Settings
        .route(
            "/settings",
            get(settings::get_settings).post(settings::update_settings),
        )
        .route("/settings/reset", post(settings::reset_settings))
        .route(
            "/settings/stacking-types",
            get(settings::get_stacking_types),
        )
        // Cameras
        .route("/cameras", get(cameras::list_cameras))
        .route("/cameras/{camera_id}", get(cameras::get_camera_info))
        .route(
            "/cameras/{camera_id}/connect",
            post(cameras::connect_camera),
        )
        .route(
            "/cameras/{camera_id}/disconnect",
            post(cameras::disconnect_camera),
        )
        .route("/cameras/recovery/{role}", delete(cameras::dismiss_recovery_failure))
        .route("/view/camera", put(cameras::select_viewed_camera))
        // INDI
        .route("/indi/test", post(indi::test_connection))
        .route("/indi/detect", post(indi::detect))
        // Simulator
        .route("/simulator/configure", post(simulator::configure_simulator))
        .route("/simulator/config", get(simulator::get_simulator_config))
        .route("/simulator/{index}", delete(simulator::remove_simulator))
        // Push-To
        .route("/push-to/status", get(push_to::get_push_to_status))
        .route(
            "/push-to/target",
            post(push_to::set_push_to_target).delete(push_to::clear_push_to_target),
        )
        .route("/push-to/direction", get(push_to::get_push_to_direction))
        .route("/push-to/cancel", post(push_to::cancel_push_to_solve))
        .route("/push-to/catalog/search", get(push_to::search_catalog))
        .route(
            "/push-to/catalog/messier",
            get(push_to::get_messier_catalog),
        )
        .route("/push-to/catalog/ngc", get(push_to::get_ngc_catalog))
        .route("/push-to/catalog/ic", get(push_to::get_ic_catalog))
        .route("/push-to/config", post(push_to::update_push_to_config))
        // Telescope mount: a GoTo is `push-to/target` with one connected
        .route("/mount/status", get(mount::get_mount_status))
        .route("/mount/devices", get(mount::list_telescopes))
        .route("/mount/connect", post(mount::connect_telescope))
        .route("/mount/disconnect", post(mount::disconnect_telescope))
        .route("/mount/stop", post(mount::stop_telescope))
        .route("/mount/unpark", post(mount::unpark_telescope))
        .route("/mount/site", post(mount::set_telescope_site))
        // Installation
        .route("/astap/status", get(install::get_astap_status))
        .route("/astap/databases", get(install::get_astap_databases))
        .route("/astap/install", post(install::install_astap))
        .route("/catalog/status", get(install::get_catalog_status))
        .route("/catalog/install", post(install::install_catalog))
        .layer(axum::middleware::from_fn(failure_log::log_failures))
}
