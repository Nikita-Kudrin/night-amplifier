//! The wiring only, through the real routes: the camera list names the simulator, Connect
//! and Start reach it, and its frames stream to a viewer. Behaviour is the session tests'.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use night_amplifier::server::{Server, ServerConfig};
use night_amplifier::session::encoding::JPEG_MAGIC;
use night_amplifier::session::state::AppState;
use serde_json::{json, Value};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;

use super::harness::{Driver, IndiSim};
use super::session_tests::{rig, teardown, CCD};

async fn serve(state: Arc<AppState>) -> SocketAddr {
    let app = Server::with_state(ServerConfig::new(), state).build_router();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).await.unwrap();
    });
    addr
}

async fn call(http: &reqwest::Client, method: reqwest::Method, url: String, body: Option<Value>) -> (u16, Value) {
    let request = http.request(method, url);
    let request = match body {
        Some(body) => request.header("content-type", "application/json").body(body.to_string()),
        None => request,
    };
    let response = request.send().await.expect("the server answers");
    let status = response.status().as_u16();
    let text = response.text().await.unwrap_or_default();
    (status, serde_json::from_str(&text).unwrap_or(Value::String(text)))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn the_simulator_is_listed_connected_and_streamed_through_the_api() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let state = rig(&sim);
    let addr = serve(Arc::clone(&state)).await;
    let http = reqwest::Client::new();
    let api = |path: &str| format!("http://{addr}/api{path}");

    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let (status, body) = call(&http, reqwest::Method::GET, api("/cameras"), None).await;
        assert_eq!(status, 200, "{body}");
        let listed = body["data"].as_array().into_iter().flatten().any(|c| c["id"] == "indi_0" && c["name"] == CCD);
        if listed {
            break;
        }
        assert!(Instant::now() < deadline, "indi_0 never listed: {body}");
        tokio::time::sleep(Duration::from_millis(500)).await;
    }

    let (status, body) = call(&http, reqwest::Method::POST, api("/cameras/indi_0/connect"), Some(json!({ "role": "main" }))).await;
    assert_eq!(status, 200, "{body}");
    let (mut viewer, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws/stream")).await.expect("the stream socket");
    let (status, body) = call(&http, reqwest::Method::POST, api("/capture/start"), Some(json!({}))).await;
    assert_eq!(status, 200, "{body}");

    let frame = tokio::time::timeout(Duration::from_secs(30), async {
        while let Some(message) = viewer.next().await {
            if let Ok(Message::Binary(payload)) = message {
                return payload;
            }
        }
        panic!("the stream closed");
    });
    let payload = frame.await.expect("no frame streamed");
    assert_eq!(u32::from_le_bytes(payload[0..4].try_into().unwrap()), JPEG_MAGIC);
    let size = (u32::from_le_bytes(payload[4..8].try_into().unwrap()), u32::from_le_bytes(payload[8..12].try_into().unwrap()));
    assert_eq!(size, (1280, 1024));

    let (status, body) = call(&http, reqwest::Method::POST, api("/capture/stop"), Some(json!({}))).await;
    assert_eq!(status, 200, "{body}");
    teardown(&state).await;
}
