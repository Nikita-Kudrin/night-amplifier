//! Tests for capabilities endpoint

use std::sync::Arc;

use axum::http::StatusCode;

use super::helpers::*;
use crate::mount::testing::FakeMount;
use crate::planetary::{AlignmentRoi, LuminancePyramid, PlanetaryStackerPlugin, Search};
use crate::plugins::Plugins;
use crate::push_to::testing::FakePushTo;
use crate::session::state::AppState;

async fn capabilities(plugins: Plugins) -> serde_json::Value {
    let (mut state, _disk_writer) = AppState::new_for_testing();
    state.plugins = plugins;
    let (status, json) = get_json(&create_test_router(Arc::new(state)), "/api/capabilities").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["success"], true);
    json["data"].clone()
}

struct MultiPoint;

impl PlanetaryStackerPlugin for MultiPoint {
    fn warp_frame(
        &self,
        frame: &crate::frame::Frame,
        _: &LuminancePyramid,
        _: &LuminancePyramid,
        _: &AlignmentRoi,
        _: Search,
    ) -> crate::error::Result<crate::frame::Frame> {
        Ok(frame.clone())
    }

    fn clear_cache(&self) {}
}

/// Multi-point alignment was reported available in every build, so its switch never showed
/// the lock while the settings route refused it.
#[tokio::test]
async fn multi_point_alignment_is_reported_as_the_settings_route_answers_it() {
    let plugins = || Plugins::none().with_planetary(Arc::new(MultiPoint));
    for (plugins, offered) in [(Plugins::none(), false), (plugins(), false), (plugins().always_licensed(), true)] {
        let data = capabilities(plugins.clone()).await;
        assert_eq!(data["planetary"]["advanced_stacking"], offered);
        assert_eq!(data["has_pro"], offered);

        let (mut state, _disk_writer) = AppState::new_for_testing();
        state.plugins = plugins;
        let request = serde_json::json!({"planetary_multi_point_alignment": true});
        let (status, _) = post_json(&create_test_router(Arc::new(state)), "/api/settings", request).await;
        assert_eq!(status == StatusCode::OK, offered, "{status}");
    }
}

/// The free edition: Push-To answers without a licence, which is not having Pro, and the
/// telescope beside it stays locked.
#[tokio::test]
async fn free_push_to_is_offered_without_counting_as_pro() {
    let plugins = FakePushTo::default()
        .installed_in(Plugins::none().with_mount(Arc::new(FakeMount::default())))
        .push_to_without_licence();

    let data = capabilities(plugins).await;

    assert_eq!(data["push_to"]["astap_solver"], true);
    assert_eq!(data["push_to"]["goto"], false);
    assert_eq!(data["has_pro"], false);
}

/// The UI shows its diagnostics, and offers guide-frame saving, on this flag; the server
/// saves guide frames on `AppState::debug_mode`. Reported from that one value, the two
/// cannot disagree the way two `tracing::enabled!` call sites in different crates could.
#[tokio::test]
async fn debug_logging_reports_the_state_s_debug_mode() {
    for debug_mode in [false, true] {
        let (mut state, _disk_writer) = AppState::new_for_testing();
        state.set_debug_mode(debug_mode);
        let app = create_test_router(Arc::new(state));

        let (status, json) = get_json(&app, "/api/capabilities").await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["data"]["debug_logging"], debug_mode);
    }
}
