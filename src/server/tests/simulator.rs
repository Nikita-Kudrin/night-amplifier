//! What the simulated-camera routes say about the folders they are given.

use axum::http::StatusCode;
use serde_json::json;

use super::helpers::*;

/// A SER recording is one file the simulator plays, but the count left it out: "0 files"
/// beside a camera that works.
#[tokio::test]
async fn a_folder_with_a_ser_recording_counts_it() {
    let dir = tempfile::tempdir().unwrap();
    let frame = crate::frame::Frame::filled(16, 16, 1, 0.5).unwrap();
    let header = crate::SerHeader::new(16, 16, crate::SerColorId::Mono, 16);
    let mut recording = crate::SerWriter::create(dir.path().join("jupiter.ser"), header).unwrap();
    recording.write_frame(&frame, None).unwrap();
    recording.finalize().unwrap();
    let app = create_test_router(create_test_state());

    let (status, body) = post_json(&app, "/api/simulator/configure", json!({"directory": dir.path()})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["file_count"], 1);

    let (_, body) = get_json(&app, "/api/simulator/config").await;
    assert_eq!(body["data"]["file_count"], 1);
}
