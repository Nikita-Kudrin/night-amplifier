//! The route table itself: a path or method the production router spells differently from
//! what clients call fails here, whether or not another test drives its handler.

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use tower::ServiceExt;

use super::helpers::*;

/// Every API route with the methods it takes, as the web client and the manual's kiosk
/// script call them.
const ROUTES: &[(&str, &str)] = &[
    ("/api/about/license", "GET,HEAD,POST"),
    ("/api/about/software-licenses", "GET,HEAD"),
    ("/api/about/credits", "GET,HEAD"),
    ("/api/capabilities", "GET,HEAD"),
    ("/api/ai-compute", "GET,HEAD"),
    ("/api/ai-compute/benchmark", "POST"),
    ("/api/capture/start", "POST"),
    ("/api/capture/stop", "POST"),
    ("/api/capture/status", "GET,HEAD"),
    ("/api/eyepiece/snapshot", "GET,HEAD"),
    ("/api/streams/viewers", "GET,HEAD"),
    ("/api/settings", "GET,HEAD,POST"),
    ("/api/settings/reset", "POST"),
    ("/api/settings/stacking-types", "GET,HEAD"),
    ("/api/cameras", "GET,HEAD"),
    ("/api/cameras/mock_0", "GET,HEAD"),
    ("/api/cameras/mock_0/connect", "POST"),
    ("/api/cameras/mock_0/disconnect", "POST"),
    ("/api/cameras/recovery/main", "DELETE"),
    ("/api/view/camera", "PUT"),
    ("/api/indi/test", "POST"),
    ("/api/indi/detect", "POST"),
    ("/api/simulator/configure", "POST"),
    ("/api/simulator/config", "GET,HEAD"),
    ("/api/simulator/0", "DELETE"),
    ("/api/push-to/status", "GET,HEAD"),
    ("/api/push-to/target", "DELETE,POST"),
    ("/api/push-to/cancel", "POST"),
    ("/api/push-to/config", "POST"),
    ("/api/push-to/catalog/search", "GET,HEAD"),
    ("/api/mount/status", "GET,HEAD"),
    ("/api/mount/devices", "GET,HEAD"),
    ("/api/mount/connect", "POST"),
    ("/api/mount/disconnect", "POST"),
    ("/api/mount/stop", "POST"),
    ("/api/mount/unpark", "POST"),
    ("/api/mount/site", "POST"),
    ("/api/astap/status", "GET,HEAD"),
    ("/api/astap/databases", "GET,HEAD"),
    ("/api/astap/install", "POST"),
    ("/api/catalog/status", "GET,HEAD"),
    ("/api/catalog/install", "POST"),
];

/// Asked with a method no route takes, so no handler runs: a known path answers 405 and
/// names its methods, an unknown one 404.
#[tokio::test]
async fn every_documented_route_is_served_with_its_methods() {
    let app = create_test_router(create_test_state());
    for (path, methods) in ROUTES {
        let request = Request::builder().method("PATCH").uri(*path).body(Body::empty()).unwrap();
        let response = app.clone().oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED, "{path} is not a route");
        let allowed = response.headers()[header::ALLOW].to_str().unwrap();
        let mut allowed: Vec<_> = allowed.split(',').collect();
        allowed.sort_unstable();
        assert_eq!(allowed.join(","), *methods, "{path}");
    }
}

#[tokio::test]
async fn an_unknown_path_is_a_404() {
    let app = create_test_router(create_test_state());
    assert_eq!(get_json(&app, "/api/no-such-route").await.0, StatusCode::NOT_FOUND);
}
