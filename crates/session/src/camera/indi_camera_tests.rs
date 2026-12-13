//! INDI cameras through Connect, against a scripted driver on a local socket: listed and
//! opened at the server the settings name, each on its own connection, as indiserver
//! serves them.

use std::sync::Arc;

use night_amplifier_core::camera::SensorType;
use night_amplifier_core::indi::testing::{FakeCcd, FAKE_CCD, FAKE_CCD_WIDTH};
use night_amplifier_core::CfaPattern;

use super::recovery_tests::teardown;
use crate::error::ApiError;
use crate::services::CameraService;
use crate::state::{AppState, CameraRole, IndiServerMode};

fn rig(mode: IndiServerMode, port: u16) -> Arc<AppState> {
    let (state, _disk_writer) = AppState::new_for_testing();
    state.settings.update(|settings| {
        settings.indi_server_mode = mode;
        settings.indi_server_host = "127.0.0.1".into();
        settings.indi_server_port = port;
    });
    Arc::new(state)
}

/// The camera list names INDI cameras `indi_<n>`; Connect used to answer "Camera provider
/// 'indi' not found" for every one, as the catalog it opens through had no INDI.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_indi_camera_connects_at_the_server_the_settings_name() {
    let driver = Arc::new(FakeCcd::default().unconnected());
    let state = rig(IndiServerMode::Manual, driver.serve().await);

    let connected = CameraService::connect_camera(&state, "indi_0", CameraRole::Main).await.unwrap();

    assert_eq!((connected.provider.as_str(), connected.info.name.as_str()), ("indi", FAKE_CCD));
    assert_eq!(connected.info.max_width, FAKE_CCD_WIDTH as u32, "read once the device is on");
    assert_eq!(driver.count("newSwitchVector CONNECTION CONNECT"), 1);
    assert_eq!(state.camera_in_role(CameraRole::Main).map(|c| c.id), Some("indi_0".to_string()));
    teardown(&state).await;
}

/// A colour INDI camera connects as colour, so its frames are debayered.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_colour_indi_camera_connects_with_its_pattern() {
    let driver = Arc::new(FakeCcd::default().unconnected().colour("BGGR"));
    let state = rig(IndiServerMode::Manual, driver.serve().await);

    let connected = CameraService::connect_camera(&state, "indi_0", CameraRole::Main).await.unwrap();

    assert_eq!(connected.info.sensor_type, SensorType::Color);
    assert_eq!(connected.info.bayer_pattern, Some(CfaPattern::Bggr));
    teardown(&state).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn with_the_indi_server_off_no_indi_camera_opens() {
    let driver = Arc::new(FakeCcd::default());
    let state = rig(IndiServerMode::Off, driver.serve().await);

    let refused = CameraService::connect_camera(&state, "indi_0", CameraRole::Main).await;

    assert!(matches!(refused, Err(ApiError::CameraOpenFailed(_))), "{refused:?}");
    assert!(driver.sent().is_empty(), "the server was never asked");
    assert!(state.camera_in_role(CameraRole::Main).is_none());
}
