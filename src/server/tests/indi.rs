//! The INDI routes over scripted servers: the test state asks only the servers it saves
//! (`IndiDetectionConfig::isolated`), never this machine's 7624.

use axum::http::StatusCode;
use serde_json::json;

use super::helpers::*;
#[cfg(feature = "indi")]
use night_amplifier_core::indi::testing::{FakeIndiServer, FakeReply};

#[cfg(feature = "indi")]
fn closed_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

#[cfg(feature = "indi")]
#[tokio::test]
async fn detect_lists_the_saved_server_with_its_cameras() {
    let server = FakeIndiServer::start(FakeReply::Drivers(vec![("CCD Simulator", 22), ("Telescope Simulator", 5)])).await;
    let state = create_test_state();
    state.settings.update(|settings| settings.indi_server_port = server.port);
    let app = create_test_router(state);

    let (status, body) = post_json(&app, "/api/indi/detect", json!({"scan_network": false})).await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["data"],
        json!({
            "servers": [{
                "host": "127.0.0.1",
                "port": server.port,
                "source": "saved",
                "outcome": {"kind": "verified", "devices": ["CCD Simulator", "Telescope Simulator"], "cameras": 1, "telescopes": 1}
            }],
            "timed_out": false
        })
    );
}

#[cfg(feature = "indi")]
#[tokio::test]
async fn detect_lists_a_silent_server_as_unverified_and_hides_what_is_not_indi() {
    let silent = FakeIndiServer::start(FakeReply::Silent).await;
    let state = create_test_state();
    state.settings.update(|settings| settings.indi_server_port = silent.port);
    let app = create_test_router(state);

    let (_, body) = post_json(&app, "/api/indi/detect", json!({})).await;
    assert_eq!(body["data"]["servers"][0]["outcome"], json!({"kind": "unverified"}), "{body}");

    let http = FakeIndiServer::start(FakeReply::Raw("HTTP/1.1 400 Bad Request\r\n\r\n".into())).await;
    let state = create_test_state();
    state.settings.update(|settings| settings.indi_server_port = http.port);
    let (_, body) = post_json(&create_test_router(state), "/api/indi/detect", json!({})).await;
    assert_eq!(body["data"]["servers"], json!([]), "{body}");
}

#[cfg(feature = "indi")]
#[tokio::test]
async fn test_reports_each_outcome() {
    let verified = FakeIndiServer::start(FakeReply::Drivers(vec![("CCD Simulator", 22)])).await;
    let other = FakeIndiServer::start(FakeReply::Banner("SSH-2.0-OpenSSH_9.6\r\n")).await;
    let app = create_test_router(create_test_state());

    for (port, kind) in [(verified.port, "verified"), (other.port, "not_indi"), (closed_port(), "unreachable")] {
        let (status, body) = post_json(&app, "/api/indi/test", json!({"host": "127.0.0.1", "port": port})).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["data"]["outcome"]["kind"], kind, "{body}");
        assert_eq!(body["data"]["port"], port);
    }

    for refused in [json!({"host": " ", "port": 7624}), json!({"host": "pi", "port": 0}), json!({"host": "indi://pi", "port": 7624})] {
        let (status, body) = post_json(&app, "/api/indi/test", refused.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}: {body}");
    }
}

#[cfg(not(feature = "indi"))]
#[tokio::test]
async fn without_indi_support_both_routes_say_so() {
    let app = create_test_router(create_test_state());
    let (status, _) = post_json(&app, "/api/indi/detect", json!({})).await;
    assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
    let (status, _) = post_json(&app, "/api/indi/test", json!({"host": "pi", "port": 7624})).await;
    assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
}

/// Typing a server in the settings is the manual choice; one the server refuses changes nothing.
#[tokio::test]
async fn a_typed_server_is_manual_and_an_empty_manual_host_is_refused() {
    let state = create_test_state();
    let app = create_test_router(std::sync::Arc::clone(&state));

    let (status, body) = post_json(&app, "/api/settings", json!({"indi_server_host": "pi.lan", "indi_server_port": 7625})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        (&body["data"]["indi_server_mode"], &body["data"]["indi_server_host"], &body["data"]["indi_server_port"]),
        (&json!("manual"), &json!("pi.lan"), &json!(7625))
    );

    for refused in [json!({"indi_server_host": ""}), json!({"indi_server_host": "indi://pi.lan:7624"})] {
        let (status, body) = post_json(&app, "/api/settings", refused.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}: {body}");
        assert_eq!(state.settings.snapshot().indi_server_host, "pi.lan");
    }

    let (status, body) = post_json(&app, "/api/settings", json!({"indi_server_mode": "off"})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["indi_server_mode"], "off");
}
