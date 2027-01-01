//! The telescope routes over a scripted mount: gating, what each answers, and that a target
//! picked with one connected is the GoTo.

use axum::http::StatusCode;
use axum::Router;
use serde_json::{json, Value};
use std::sync::Arc;

use super::helpers::*;
use crate::mount::testing::FakeMount;
use crate::mount::MountError;
use crate::plugins::Plugins;
use crate::push_to::testing::FakePushTo;
use crate::server::{Server, ServerConfig};
use crate::session::events::{ServerEvent, Topic};
use crate::session::state::AppState;

fn served(plugins: Plugins) -> (Router, Arc<AppState>) {
    let (mut state, _disk_writer) = AppState::new_for_testing();
    state.plugins = plugins;
    let state = Arc::new(state);
    (Server::with_state(ServerConfig::default(), Arc::clone(&state)).build_router(), state)
}

fn pro() -> (Router, Arc<AppState>, FakeMount) {
    let mount = FakeMount::default();
    let plugins = FakePushTo::default().installed_in(Plugins::none().with_mount(Arc::new(mount.clone())));
    let (app, state) = served(plugins.always_licensed());
    (app, state, mount)
}

#[tokio::test]
async fn community_answers_403_on_every_telescope_route() {
    // With the plugin but no licence as without the plugin.
    for plugins in [Plugins::none(), Plugins::none().with_mount(Arc::new(FakeMount::default()))] {
        let (app, _state) = served(plugins);
        for uri in ["/api/mount/status", "/api/mount/devices"] {
            assert_eq!(get_json(&app, uri).await.0, StatusCode::FORBIDDEN, "{uri}");
        }
        let site = json!({"latitude": 50.0, "longitude": 20.0});
        for (uri, body) in [
            ("/api/mount/connect", json!({"device": "Fake Mount"})),
            ("/api/mount/disconnect", json!({})),
            ("/api/mount/stop", json!({})),
            ("/api/mount/unpark", json!({})),
            ("/api/mount/site", site),
        ] {
            let (status, body) = post_json(&app, uri, body).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
            assert!(body["error"].as_str().unwrap().contains("Pro"), "{uri}: {body}");
        }
        let (_, body) = get_json(&app, "/api/capabilities").await;
        assert_eq!(body["data"]["push_to"]["goto"], false);
    }
}

/// The free edition: a picked target is Push-To's alone, and no command reaches the mount.
#[tokio::test]
async fn without_a_licence_a_picked_target_is_push_tos_and_moves_nothing() {
    let mount = FakeMount::default();
    let plugins = FakePushTo::default().installed_in(Plugins::none().with_mount(Arc::new(mount.clone())));
    let (app, _state) = served(plugins.push_to_without_licence());

    let (status, body) = post_json(&app, "/api/push-to/target", json!({"name": "M31"})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = get_json(&app, "/api/push-to/status").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["current_target"]["messier"], "M31", "{body}");

    assert_eq!(get_json(&app, "/api/mount/status").await.0, StatusCode::FORBIDDEN);
    assert!(mount.calls().is_empty(), "{:?}", mount.calls());
}

#[tokio::test]
async fn a_telescope_connects_and_a_picked_target_sends_it_there() {
    let (app, state, mount) = pro();
    let (_, body) = get_json(&app, "/api/mount/devices").await;
    assert_eq!(body["data"], json!([{"name": "Fake Mount", "connected": false}]));

    let (status, body) = post_json(&app, "/api/mount/connect", json!({"device": "Fake Mount"})).await;
    assert_eq!((status, &body["data"]["link"], &body["data"]["can_slew"]), (StatusCode::OK, &json!("connected"), &json!(true)));

    let (status, body) = post_json(&app, "/api/push-to/target", json!({"name": "M31"})).await;
    assert_eq!((status, &body["data"]["designation"]), (StatusCode::OK, &json!("NGC 224")));
    assert_eq!(mount.calls().last().unwrap(), "goto 10.68 41.27 sync true");
    let (_, body) = get_json(&app, "/api/mount/status").await;
    assert_eq!(body["data"]["run"]["phase"], "slewing");

    // What a page opened now is sent: the slew, and with it the way to stop it.
    let restated: Vec<Value> = state
        .sync_snapshot()
        .iter()
        .filter(|event| event.topic() == Some(Topic::Mount))
        .map(|event| serde_json::from_str(&ServerEvent::to_json(event)).unwrap())
        .collect();
    assert_eq!(restated.len(), 1);
    assert_eq!(restated[0]["status"], body["data"]);

    let (status, _) = post_json(&app, "/api/push-to/cancel", json!({})).await;
    assert_eq!((status, mount.calls().last().unwrap().as_str()), (StatusCode::OK, "stop"));
}

#[tokio::test]
async fn the_connection_and_its_refusals_reach_the_client() {
    let (app, _state, _mount) = pro();
    let network = json!({"device": "Fake Mount", "port": {"kind": "network", "host": "192.168.4.1", "port": 4030}});
    assert_eq!(post_json(&app, "/api/mount/connect", network).await.0, StatusCode::OK);
    let serial = json!({"device": "Fake Mount", "port": {"kind": "serial", "path": "/dev/ttyUSB1"}});
    assert_eq!(post_json(&app, "/api/mount/connect", serial).await.0, StatusCode::OK);

    let (status, body) = post_json(&app, "/api/mount/connect", json!({"device": "Another"})).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body["error"].as_str().unwrap().contains("Another"), "{body}");
    let (status, _) = post_json(&app, "/api/mount/site", json!({"latitude": 0.0, "longitude": 0.0})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

/// The request was for a target, and that worked: the mount's refusal is its own news.
#[tokio::test]
async fn a_target_the_mount_refuses_is_still_set() {
    let (app, state, mount) = pro();
    post_json(&app, "/api/mount/connect", json!({"device": "Fake Mount"})).await;
    mount.refuse(MountError::TooLow { altitude_deg: 4.6, limit_deg: 10.0 });

    let (status, _) = post_json(&app, "/api/push-to/target", json!({"ra_degrees": 83.8, "dec_degrees": -5.4})).await;
    assert_eq!(status, StatusCode::OK);
    let status = serde_json::to_value(state.mount.status()).unwrap();
    assert_eq!(status["outcome"]["kind"], "failed");
    assert_eq!(status["outcome"]["reason"], "The target is 5° high, below the 10° limit");
}

#[tokio::test]
async fn the_settings_keep_the_telescope_a_client_does_not_send() {
    let (_, state, _mount) = pro();
    state.settings.update(|settings| settings.mount.device = Some("EQMod Mount".into()));
    let app = create_test_router(Arc::clone(&state));
    let (status, body) = post_json(&app, "/api/settings", json!({"mount_sync": false, "mount_min_altitude_deg": 95.0})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let saved = state.settings.snapshot().mount.clone();
    assert_eq!((saved.device.as_deref(), saved.sync, saved.min_altitude_deg), (Some("EQMod Mount"), false, 60.0));
}
