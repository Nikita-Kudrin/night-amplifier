//! Tests for settings endpoints

use axum::http::StatusCode;
use serde_json::json;
use std::sync::Arc;

use super::helpers::*;
use crate::session::events::ServerEvent;
use crate::session::state::*;

#[tokio::test]
async fn test_get_settings_default() {
    let state = create_test_state();
    let app = create_test_router(state);

    let (status, json) = get_json(&app, "/api/settings").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["success"], true);
    assert_eq!(json["data"]["exposure_us"], 1_000_000);
    assert_eq!(json["data"]["gain"], 0);
    assert_eq!(json["data"]["offset"], 10);
    assert_eq!(json["data"]["bin"], 1);
    assert_eq!(json["data"]["auto_stretch"], true);
    assert_eq!(json["data"]["stacking"], true);
}

/// The wire names the settings panel relies on, and the defaults it promises.
#[tokio::test]
async fn test_streaming_resolutions_default_to_native() {
    let app = create_test_router(create_test_state());

    let (status, json) = get_json(&app, "/api/settings").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["data"]["preview_resolution"], "native");
    assert_eq!(json["data"]["streaming_resolution"], "native");
    assert_eq!(json["data"]["eyepiece"]["stream_resolution"], "native");
}

/// Streaming Resolution accepts every option; a partial update leaves the eyepiece
/// setting and Processing Resolution untouched.
#[tokio::test]
async fn test_update_streaming_resolution_leaves_the_other_resolutions_alone() {
    let state = create_test_state();
    let app = create_test_router(Arc::clone(&state));

    for value in ["native", "uhd2160", "hd1080", "qhd1440"] {
        let (status, json) =
            post_json(&app, "/api/settings", json!({"streaming_resolution": value})).await;
        assert_eq!(status, StatusCode::OK, "{value}: {json}");
        assert_eq!(json["data"]["streaming_resolution"], value);
        assert_eq!(json["data"]["eyepiece"]["stream_resolution"], "native");
        assert_eq!(json["data"]["preview_resolution"], "native");
    }

    let (status, _) =
        post_json(&app, "/api/settings", json!({"streaming_resolution": "8k"})).await;
    assert!(status.is_client_error(), "an unknown resolution was accepted");
    assert_eq!(state.settings.snapshot().streaming_resolution, Resolution::Qhd1440);
}

#[tokio::test]
async fn test_update_settings_single_field() {
    let state = create_test_state();
    let app = create_test_router(state);

    let (status, json) = post_json(&app, "/api/settings", json!({"exposure_us": 5_000_000})).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["success"], true);
    assert_eq!(json["data"]["exposure_us"], 5_000_000);
    // Other fields should remain default
    assert_eq!(json["data"]["gain"], 0);
}

#[tokio::test]
async fn test_update_settings_cooler_fields() {
    let state = create_test_state();
    let app = create_test_router(state);

    let (status, json) = post_json(
        &app,
        "/api/settings",
        json!({
            "cooler_enabled": true,
            "target_temp_c": -12.5,
        }),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["data"]["cooler_enabled"], true);
    assert_eq!(json["data"]["target_temp_c"], -12.5);
}

#[tokio::test]
async fn test_update_settings_sensor_mode_override_roundtrip() {
    let state = create_test_state();
    let app = create_test_router(state);

    let (status, json) = post_json(
        &app,
        "/api/settings",
        json!({ "sensor_mode_override": "low_readout_noise" }),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["data"]["sensor_mode_override"], "low_readout_noise");

    let (_, json) = get_json(&app, "/api/settings").await;
    assert_eq!(json["data"]["sensor_mode_override"], "low_readout_noise");
}

#[tokio::test]
async fn test_update_settings_target_temp_clamped() {
    let state = create_test_state();
    let app = create_test_router(state);

    let (_, json) = post_json(&app, "/api/settings", json!({"target_temp_c": -200.0})).await;
    assert_eq!(json["data"]["target_temp_c"], -60.0);

    let (_, json) = post_json(&app, "/api/settings", json!({"target_temp_c": 999.0})).await;
    assert_eq!(json["data"]["target_temp_c"], 30.0);
}

#[tokio::test]
async fn test_update_settings_multiple_fields() {
    let state = create_test_state();
    let app = create_test_router(state);

    let (status, json) = post_json(
        &app,
        "/api/settings",
        json!({
            "exposure_us": 2_000_000,
            "gain": 150,
            "offset": 20,
            "bin": 2,
            "auto_stretch": false,
            "stacking": false
        }),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["data"]["exposure_us"], 2_000_000);
    assert_eq!(json["data"]["gain"], 150);
    assert_eq!(json["data"]["offset"], 20);
    assert_eq!(json["data"]["bin"], 2);
    assert_eq!(json["data"]["auto_stretch"], false);
    assert_eq!(json["data"]["stacking"], false);
}

#[tokio::test]
async fn test_update_settings_rejection_sigma_clamped() {
    let state = create_test_state();
    let app = create_test_router(state);

    // Test upper bound clamping
    let (status, json) = post_json(&app, "/api/settings", json!({"rejection_sigma": 15.0})).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["data"]["rejection_sigma"], 10.0);

    // Test lower bound clamping
    let (status, json) = post_json(&app, "/api/settings", json!({"rejection_sigma": 0.1})).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["data"]["rejection_sigma"], 0.5);
}

#[tokio::test]
async fn test_update_settings_empty_request() {
    let state = create_test_state();
    let app = create_test_router(state);

    // Empty object should not change anything
    let (status, json) = post_json(&app, "/api/settings", json!({})).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["data"]["exposure_us"], 1_000_000); // Default value
}

#[tokio::test]
async fn test_update_settings_broadcasts_event() {
    let state = create_test_state();
    let mut events_rx = state.subscribe_events();
    let app = create_test_router(Arc::clone(&state));

    post_json(&app, "/api/settings", json!({"gain": 100})).await;

    // Check that event was broadcast
    let event = tokio::time::timeout(tokio::time::Duration::from_millis(100), events_rx.recv())
        .await
        .expect("Timeout waiting for event")
        .expect("Failed to receive event");

    assert!(matches!(event, ServerEvent::SettingsUpdated));
}

#[tokio::test]
async fn test_settings_with_null_values() {
    let state = create_test_state();
    let app = create_test_router(state);

    // Null values should be ignored (fields are Optional)
    let (status, json) = post_json(
        &app,
        "/api/settings",
        json!({
            "exposure_us": null,
            "gain": 100
        }),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["data"]["gain"], 100);
    assert_eq!(json["data"]["exposure_us"], 1_000_000); // Default unchanged
}

#[tokio::test]
async fn test_settings_persist_across_requests() {
    let state = create_test_state();
    let app = create_test_router(state);

    // Update setting
    post_json(&app, "/api/settings", json!({"exposure_us": 5_000_000})).await;

    // Read it back
    let (_, json) = get_json(&app, "/api/settings").await;
    assert_eq!(json["data"]["exposure_us"], 5_000_000);

    // Update another setting
    post_json(&app, "/api/settings", json!({"gain": 200})).await;

    // Both should be set
    let (_, json) = get_json(&app, "/api/settings").await;
    assert_eq!(json["data"]["exposure_us"], 5_000_000);
    assert_eq!(json["data"]["gain"], 200);
}

#[tokio::test]
async fn test_update_settings_raw_frame_saving() {
    let state = create_test_state();
    let app = create_test_router(state.clone());

    let per_mode = |json: &serde_json::Value, mode: &str| {
        json["data"]["raw_frame_saving"][mode].as_bool().unwrap()
    };

    // Every mode starts off
    let (status, json) = get_json(&app, "/api/settings").await;
    assert_eq!(status, StatusCode::OK);
    assert!(!per_mode(&json, "live_view"));
    assert!(!per_mode(&json, "wanderer"));
    assert!(!per_mode(&json, "stacking"));

    // The whole group is sent at once, so one mode can be enabled without the others
    let (status, json) = post_json(
        &app,
        "/api/settings",
        json!({ "raw_frame_saving": {"live_view": true, "wanderer": false, "stacking": true} }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(per_mode(&json, "live_view"));
    assert!(!per_mode(&json, "wanderer"));
    assert!(per_mode(&json, "stacking"));

    // Verify the selection persists
    let (status, json) = get_json(&app, "/api/settings").await;
    assert_eq!(status, StatusCode::OK);
    assert!(per_mode(&json, "live_view"));
    assert!(per_mode(&json, "stacking"));

    // And that it can be cleared
    let (status, json) = post_json(
        &app,
        "/api/settings",
        json!({ "raw_frame_saving": {"live_view": false, "wanderer": false, "stacking": false} }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!per_mode(&json, "live_view"));
    assert!(!per_mode(&json, "stacking"));
}

/// `auto_crop` is on by default, takes a request on its own, and a request that does not
/// name it leaves it where it was.
#[tokio::test]
async fn test_update_settings_auto_crop() {
    let state = create_test_state();
    let app = create_test_router(state.clone());

    let (_, json) = get_json(&app, "/api/settings").await;
    assert_eq!(json["data"]["auto_crop"], json!(true));

    let (status, json) = post_json(&app, "/api/settings", json!({ "auto_crop": false })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["data"]["auto_crop"], json!(false));
    assert!(!state.settings.snapshot().auto_crop);

    post_json(&app, "/api/settings", json!({ "wanderer_mode": true })).await;
    let (_, json) = get_json(&app, "/api/settings").await;
    assert_eq!(json["data"]["auto_crop"], json!(false), "an unrelated request switched it on");

    let (_, json) = post_json(&app, "/api/settings", json!({ "auto_crop": true })).await;
    assert_eq!(json["data"]["auto_crop"], json!(true));
}

#[tokio::test]
async fn test_update_settings_save_stacked_image() {
    let state = create_test_state();
    let app = create_test_router(state.clone());

    // Initially save_stacked_image should be false (default)
    let (status, json) = get_json(&app, "/api/settings").await;
    assert_eq!(status, StatusCode::OK);
    assert!(!json["data"]["save_stacked_image"].as_bool().unwrap());

    // Enable save_stacked_image
    let (status, json) =
        post_json(&app, "/api/settings", json!({ "save_stacked_image": true })).await;
    assert_eq!(status, StatusCode::OK);
    assert!(json["data"]["save_stacked_image"].as_bool().unwrap());

    // Verify setting persists
    let (status, json) = get_json(&app, "/api/settings").await;
    assert_eq!(status, StatusCode::OK);
    assert!(json["data"]["save_stacked_image"].as_bool().unwrap());

    // Disable save_stacked_image
    let (status, json) = post_json(
        &app,
        "/api/settings",
        json!({ "save_stacked_image": false }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!json["data"]["save_stacked_image"].as_bool().unwrap());
}

#[test]
fn test_capture_settings_default_values() {
    let settings = CaptureSettings::default();

    assert_eq!(settings.exposure_us, 1_000_000);
    assert_eq!(settings.gain, 0);
    assert_eq!(settings.offset, 10);
    assert_eq!(settings.bin, 1);
    assert!(settings.auto_stretch);
    assert!(settings.stacking);
    assert_eq!(settings.rejection_sigma, 2.5);
    assert_eq!(
        settings.background_subtraction,
        crate::plugins::Plugins::installed().ships_background(),
        "on only where the build ships background removal"
    );
    assert!(settings.background_neutralization, "the sky's colour cast is taken by default");
}

#[test]
fn test_capture_settings_default_save_frames() {
    let settings = CaptureSettings::default();
    assert_eq!(settings.raw_frame_saving, RawFrameSaving::default()); // Off in every mode
    assert!(!settings.save_stacked_image); // Should be disabled by default
}

#[test]
fn test_capture_settings_to_capture_config() {
    let settings = CaptureSettings {
        exposure_us: 3_000_000,
        gain: 150,
        offset: 25,
        bin: 2,
        ..Default::default()
    };

    let config = settings.to_capture_config();

    assert_eq!(config.exposure_us, 3_000_000);
    assert_eq!(config.gain, 150);
    assert_eq!(config.offset, 25);
    assert_eq!(config.bin, 2);
}

#[test]
fn test_settings_response_from_settings() {
    use crate::server::SettingsResponse;

    let settings = CaptureSettings {
        exposure_us: 5_000_000,
        gain: 200,
        offset: 30,
        bin: 2,
        auto_stretch: false,
        stacking: false,
        rejection_sigma: 3.0,
        background_subtraction: false,
        raw_frame_saving: RawFrameSaving::default(),
        save_stacked_image: true,
        stacking_type: StackingType::DeepSky,
        ..Default::default()
    };

    let response = SettingsResponse::from(&settings);

    assert_eq!(response.settings.exposure_us, 5_000_000);
    assert_eq!(response.settings.gain, 200);
    assert_eq!(response.settings.offset, 30);
    assert_eq!(response.settings.bin, 2);
    assert!(!response.settings.auto_stretch);
    assert!(!response.settings.stacking);
    assert_eq!(response.settings.rejection_sigma, 3.0);
    assert!(!response.settings.background_subtraction);
    assert_eq!(response.settings.raw_frame_saving, RawFrameSaving::default());
    assert!(response.settings.save_stacked_image);
}

#[test]
fn test_settings_response_includes_save_options() {
    use crate::server::SettingsResponse;

    let raw_frame_saving = RawFrameSaving {
        live_view: true,
        wanderer: false,
        stacking: true,
        guide: false,
    };
    let settings = CaptureSettings {
        raw_frame_saving,
        save_stacked_image: false,
        ..Default::default()
    };

    let response = SettingsResponse::from(&settings);
    assert_eq!(response.settings.raw_frame_saving, raw_frame_saving);
    assert!(!response.settings.save_stacked_image);
}

/// Live view saves raw frames when Live view is one of the modes selected — the whole
/// point of the per-mode switches. This used to be unconditionally off.
#[tokio::test]
async fn test_disk_writer_enabled_in_live_view_when_live_view_is_selected() {
    let state = create_test_state();
    let app = create_test_router(state.clone());

    let (status, _) = post_json(
        &app,
        "/api/settings",
        json!({
            "stacking": false,
            "wanderer_mode": false,
            "raw_frame_saving": {"live_view": true, "wanderer": false, "stacking": false}
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    assert!(state.disk_writer.is_enabled());
}

/// Selecting a mode enables saving in that mode only. Stacking-only selection must
/// leave a Live view session writing nothing, or the switches mean nothing.
#[tokio::test]
async fn test_disk_writer_disabled_in_live_view_when_only_stacking_is_selected() {
    let state = create_test_state();
    let app = create_test_router(state.clone());

    let (status, _) = post_json(
        &app,
        "/api/settings",
        json!({
            "stacking": false,
            "wanderer_mode": false,
            "raw_frame_saving": {"live_view": false, "wanderer": false, "stacking": true}
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    assert!(!state.disk_writer.is_enabled());
}

#[tokio::test]
async fn test_disk_writer_enabled_in_wanderer_when_wanderer_is_selected() {
    let state = create_test_state();
    let app = create_test_router(state.clone());

    let (status, _) = post_json(
        &app,
        "/api/settings",
        json!({
            "stacking": true,
            "wanderer_mode": true,
            "raw_frame_saving": {"live_view": false, "wanderer": true, "stacking": false}
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    assert!(state.disk_writer.is_enabled());
}

/// Wanderer has a stack but throws it away on every move, so the stacked-image switch
/// must not bring the writer up there on its own.
#[tokio::test]
async fn test_stacked_image_alone_does_not_enable_the_writer_in_wanderer() {
    let state = create_test_state();
    let app = create_test_router(state.clone());

    let (status, _) = post_json(
        &app,
        "/api/settings",
        json!({ "stacking": true, "wanderer_mode": true, "save_stacked_image": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    assert!(!state.disk_writer.is_enabled());
}

#[tokio::test]
async fn test_disk_writer_enabled_in_stacking_mode() {
    let state = create_test_state();
    let app = create_test_router(state.clone());

    let (status, _) = post_json(
        &app,
        "/api/settings",
        json!({
            "stacking": true,
            "wanderer_mode": false,
            "raw_frame_saving": {"live_view": false, "wanderer": false, "stacking": true}
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    assert!(state.disk_writer.is_enabled());
}

/// Switching into a mode that saves nothing has to take the writer back down, or it
/// keeps a session directory open for frames that will never be queued.
#[tokio::test]
async fn test_disk_writer_disabled_when_switching_to_a_mode_that_saves_nothing() {
    let state = create_test_state();
    let app = create_test_router(state.clone());

    post_json(
        &app,
        "/api/settings",
        json!({
            "stacking": true,
            "wanderer_mode": false,
            "raw_frame_saving": {"live_view": false, "wanderer": false, "stacking": true}
        }),
    )
    .await;
    assert!(state.disk_writer.is_enabled());

    post_json(&app, "/api/settings", json!({ "stacking": false })).await;
    assert!(!state.disk_writer.is_enabled());
}

/// Flipping a switch between sessions must not open a directory: capture start opens the
/// right one, and doing it here left an empty dated folder behind on every toggle.
#[tokio::test]
async fn test_no_session_directory_is_opened_while_idle() {
    let state = create_test_state();
    let app = create_test_router(state.clone());

    let (status, _) = post_json(
        &app,
        "/api/settings",
        json!({
            "stacking": false,
            "raw_frame_saving": {"live_view": true, "wanderer": false, "stacking": false}
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    assert!(state.disk_writer.is_enabled());
    assert!(
        state.disk_writer.session_dir().is_none(),
        "an idle settings change opened a capture directory"
    );
}

/// The session directory records the mode that filled it. A mode change mid-capture has
/// to roll it, or stacked subs keep landing in a folder named `-live`.
#[tokio::test]
async fn test_session_directory_rolls_when_the_capture_mode_changes() {
    let state = create_test_state();
    let app = create_test_router(state.clone());
    state.set_capture_state(CaptureState::Capturing);

    post_json(
        &app,
        "/api/settings",
        json!({
            "stacking": false,
            "wanderer_mode": false,
            "raw_frame_saving": {"live_view": true, "wanderer": true, "stacking": true}
        }),
    )
    .await;

    let live_dir = state.disk_writer.session_dir().expect("a live session");
    assert_eq!(
        CaptureMode::from_session_dir_name(&state.disk_writer.session_name().unwrap()),
        Some(CaptureMode::LiveView)
    );

    post_json(&app, "/api/settings", json!({ "stacking": true })).await;

    let stacking_dir = state.disk_writer.session_dir().expect("a stacking session");
    assert_ne!(
        stacking_dir, live_dir,
        "the live-view folder was reused for a stacking capture"
    );
    assert_eq!(
        CaptureMode::from_session_dir_name(&state.disk_writer.session_name().unwrap()),
        Some(CaptureMode::Stacking)
    );
}

/// Rolling back into a mode already used this session, inside the same wall-clock
/// second, must still open a fresh folder. The timestamp alone does not distinguish
/// them, and `create_dir_all` succeeds silently on an existing directory — so the two
/// segments used to merge, and a Planetary `capture.ser` was truncated by the second.
#[tokio::test]
async fn rolling_back_within_a_second_opens_a_separate_directory() {
    let state = create_test_state();
    let app = create_test_router(state.clone());
    state.set_capture_state(CaptureState::Capturing);

    post_json(
        &app,
        "/api/settings",
        json!({
            "stacking": true,
            "wanderer_mode": false,
            "raw_frame_saving": {"live_view": true, "wanderer": true, "stacking": true}
        }),
    )
    .await;
    let first_stacking = state.disk_writer.session_dir().expect("a stacking session");

    post_json(&app, "/api/settings", json!({ "stacking": false })).await;
    let live = state.disk_writer.session_dir().expect("a live session");
    assert_ne!(first_stacking, live);

    post_json(&app, "/api/settings", json!({ "stacking": true })).await;
    let second_stacking = state.disk_writer.session_dir().expect("a stacking session");

    assert_ne!(
        second_stacking, first_stacking,
        "the second Stacking segment reopened the first segment's directory: FITS \
         frames merge into one folder and a Planetary capture.ser is truncated"
    );
}

/// Rolling must happen only on a real mode change. An unrelated settings update while
/// saving is on has to leave the open folder alone, or a session ends up scattered
/// across a folder per slider move.
#[tokio::test]
async fn test_unrelated_settings_updates_keep_the_same_session_directory() {
    let state = create_test_state();
    let app = create_test_router(state.clone());
    state.set_capture_state(CaptureState::Capturing);

    post_json(
        &app,
        "/api/settings",
        json!({
            "stacking": true,
            "wanderer_mode": false,
            "raw_frame_saving": {"live_view": false, "wanderer": false, "stacking": true}
        }),
    )
    .await;
    let first = state.disk_writer.session_dir();
    assert!(first.is_some());

    post_json(&app, "/api/settings", json!({ "gain": 120 })).await;

    assert_eq!(state.disk_writer.session_dir(), first);
}

#[tokio::test]
async fn test_settings_update_mirrors_to_active_profile() {
    let state = create_test_state();
    add_mock_camera(&state, "mock_0").await;
    let app = create_test_router(state.clone());

    let (status, _json) = post_json(
        &app,
        "/api/settings",
        json!({ "gain": 300, "exposure_us": 2_000_000, "cooler_enabled": true, "target_temp_c": -10.0 }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let settings = state.settings.snapshot();
    let profile = settings
        .camera_profiles
        .get("Mock/Test Camera")
        .expect("profile should be mirrored for the active camera");
    assert_eq!(profile.gain, 300);
    assert_eq!(profile.exposure_us, 2_000_000);
    assert!(profile.cooler_enabled);
    assert_eq!(profile.target_temp_c, Some(-10.0));
}

#[tokio::test]
async fn test_settings_update_with_no_camera_does_not_create_profile() {
    let state = create_test_state();
    let app = create_test_router(state.clone());

    let (status, _) = post_json(&app, "/api/settings", json!({ "gain": 250 })).await;
    assert_eq!(status, StatusCode::OK);

    let settings = state.settings.snapshot();
    assert!(
        settings.camera_profiles.is_empty(),
        "no camera connected → no profile should be created"
    );
}

/// The denoise block arrives over JSON like `sensor_correction` and is sanitised on the way
/// in like it. The plugin re-sanitises what it reads, but the settings file and every
/// client of `/api/settings` would otherwise carry the raw values.
#[tokio::test]
async fn test_denoise_settings_are_sanitised_on_the_way_in() {
    let app = create_test_router(create_test_state());
    let (status, json) = post_json(
        &app,
        "/api/settings",
        json!({ "denoise": {
            "enabled": true,
            "chroma": true,
            "chroma_strength": 3.0,
            "background_grain": 7.0,
            "luma_strength": -3.0,
            "detail": 5.0,
        }}),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["data"]["denoise"]["chroma_strength"], 1.0);
    assert_eq!(json["data"]["denoise"]["background_grain"], 1.0);
    assert_eq!(json["data"]["denoise"]["luma_strength"], 0.0);
    assert_eq!(json["data"]["denoise"]["detail"], 1.0);
}

/// JSON has no NaN, but it does have numbers past `f32::MAX`: serde narrows `1e39` from
/// f64 and lands on infinity, which is how a non-finite value reaches a settings struct.
#[tokio::test]
async fn test_an_overflowing_denoise_value_does_not_arrive_as_infinity() {
    let app = create_test_router(create_test_state());
    let (status, json) = post_json(
        &app,
        "/api/settings",
        json!({ "denoise": {
            "enabled": true,
            "chroma": true,
            "chroma_strength": 1.0,
            "background_grain": 1e39,
            "luma_strength": 1.0,
        }}),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{json}");
    assert_eq!(json["data"]["denoise"]["background_grain"], 0.5, "{json}");
}

/// The eyepiece block is assigned whole like the denoise block, so it takes the same
/// guard: a screen size typed as `1e39` must not become an infinity the file cannot hold.
/// Only non-finite values are replaced — ranges stay the renderer's business.
#[tokio::test]
async fn test_an_overflowing_eyepiece_value_does_not_arrive_as_infinity() {
    let app = create_test_router(create_test_state());
    let mut eyepiece = serde_json::to_value(EyepieceSettings::default()).unwrap();
    eyepiece["screen_width"] = json!(1e39);
    eyepiece["black_floor"] = json!(-1e39);
    eyepiece["screen_height"] = json!(80.0);

    let (status, json) = post_json(&app, "/api/settings", json!({ "eyepiece": eyepiece })).await;

    assert_eq!(status, StatusCode::OK, "{json}");
    let read = |key: &str| json["data"]["eyepiece"][key].as_f64().unwrap_or(f64::NAN);
    assert_eq!(read("screen_width"), 140.0, "{json}");
    assert!((read("black_floor") + 0.03).abs() < 1e-6, "{json}");
    assert_eq!(read("screen_height"), 80.0, "a finite value is the observer's: {json}");
}

// --- Focus/Finder mode ---------------------------------------------------------
//
// The mode is a snapshot-and-restore over six settings, so what these cover is the
// restore: the values the observer chose have to survive a toggle, a second toggle,
// and a write that arrives while the mode is on.

/// Seed the six managed settings to a mix of on and off, so a restore that blanket-sets
/// them either way fails rather than passing by luck. Returns nothing — read it back from
/// `/api/settings`.
async fn seed_managed_settings(app: &axum::Router) {
    let (status, _) = post_json(
        app,
        "/api/settings",
        json!({
            "background_subtraction": true,
            "sensor_correction": {
                "hot_pixel_sigma": 7.5,
                "fpn_removal": true,
                "superpixel_debayer": true,
            },
            "denoise": {
                "chroma": false,
                "chroma_strength": 0.25,
                "background_grain": 0.8,
                "luma_strength": 0.75,
            },
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

/// A client that sends back the value the server reported must not be refused: Community
/// has no saturation or background plugin, so its shipped defaults cannot be values its
/// own API rejects.
#[tokio::test]
async fn test_echoing_the_reported_pro_switches_is_accepted() {
    let state = create_test_state();
    let app = create_test_router(state);

    let (_, json) = get_json(&app, "/api/settings").await;
    for key in ["saturation_boost", "background_subtraction"] {
        let reported = json["data"][key].clone();
        let (status, json) = post_json(&app, "/api/settings", json!({ key: reported })).await;
        assert_eq!(status, StatusCode::OK, "{key}: {json}");
    }
}

/// Neutralisation of the sky's colour cast is Community's: reported on by default, and
/// switched either way without any plugin, the answer and the next read both saying so.
#[tokio::test]
async fn test_background_neutralisation_is_switchable_without_a_plugin() {
    let app = create_test_router(create_test_state());
    let (_, json) = get_json(&app, "/api/settings").await;
    assert_eq!(json["data"]["background_neutralization"], true, "on by default: {json}");

    for on in [false, true] {
        let (status, json) = post_json(&app, "/api/settings", json!({ "background_neutralization": on })).await;
        assert_eq!(status, StatusCode::OK, "{json}");
        assert_eq!(json["data"]["background_neutralization"], on, "{json}");
        let (_, json) = get_json(&app, "/api/settings").await;
        assert_eq!(json["data"]["background_neutralization"], on, "{json}");
    }
}

/// Background removal is Pro's: without the plugin the switch is refused (403, as the
/// boost is) and the capabilities say so, so the control shows locked; with the plugin
/// it is accepted.
#[tokio::test]
async fn test_background_subtraction_needs_the_plugin() {
    let app = create_test_router(create_test_state());
    let (_, json) = get_json(&app, "/api/capabilities").await;
    assert_eq!(json["data"]["deep_sky"]["background_subtraction"], false, "{json}");
    let (status, json) = post_json(&app, "/api/settings", json!({ "background_subtraction": true })).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{json}");
    let (_, json) = get_json(&app, "/api/settings").await;
    assert_eq!(json["data"]["background_subtraction"], false, "a refused request changes nothing");

    let app = create_test_router(create_test_state_with_background());
    let (_, json) = get_json(&app, "/api/capabilities").await;
    assert_eq!(json["data"]["deep_sky"]["background_subtraction"], true, "{json}");
    let (status, json) = post_json(&app, "/api/settings", json!({ "background_subtraction": true })).await;
    assert_eq!(status, StatusCode::OK, "{json}");
    assert_eq!(json["data"]["background_subtraction"], true);
}

#[tokio::test]
async fn test_focus_mode_disables_the_managed_settings() {
    let state = create_test_state_with_background();
    let app = create_test_router(state);
    seed_managed_settings(&app).await;

    let (status, json) = post_json(&app, "/api/settings", json!({ "focus_mode": true })).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["data"]["focus_mode"], true);
    assert_eq!(json["data"]["background_subtraction"], false);
    assert_eq!(json["data"]["saturation_boost"], false);
    assert_eq!(json["data"]["sensor_correction"]["fpn_removal"], false);
    assert_eq!(json["data"]["denoise"]["chroma"], false);
    assert_eq!(json["data"]["denoise"]["luma_strength"], 0.0);
    assert_eq!(json["data"]["eyepiece"]["dither"], false);
}

#[tokio::test]
async fn test_focus_mode_leaves_unmanaged_settings_alone() {
    let state = create_test_state_with_background();
    let app = create_test_router(state);
    seed_managed_settings(&app).await;

    let (_, json) = post_json(&app, "/api/settings", json!({ "focus_mode": true })).await;

    assert_eq!(json["data"]["sensor_correction"]["superpixel_debayer"], true);
    assert_eq!(json["data"]["sensor_correction"]["hot_pixel_sigma"], 7.5);
    assert_eq!(json["data"]["denoise"]["chroma_strength"], 0.25);
    // The dial moves the tone curve as well as the wavelet, so the mode leaves it be.
    assert_eq!(json["data"]["denoise"]["background_grain"], 0.8);
}

#[tokio::test]
async fn test_focus_mode_round_trip_restores_the_managed_settings() {
    let state = create_test_state_with_background();
    let app = create_test_router(state);
    seed_managed_settings(&app).await;

    let (_, _) = post_json(&app, "/api/settings", json!({ "focus_mode": true })).await;
    let (status, json) = post_json(&app, "/api/settings", json!({ "focus_mode": false })).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["data"]["focus_mode"], false);
    assert_eq!(json["data"]["background_subtraction"], true);
    assert_eq!(json["data"]["sensor_correction"]["fpn_removal"], true);
    assert_eq!(json["data"]["denoise"]["chroma"], false);
    assert_eq!(json["data"]["denoise"]["luma_strength"], 0.75);
    assert_eq!(json["data"]["eyepiece"]["dither"], true);
}

/// The one that destroys settings if it regresses: a second enter must not snapshot the
/// already-forced values over the observer's real ones.
#[tokio::test]
async fn test_focus_mode_enabled_twice_still_restores_the_originals() {
    let state = create_test_state_with_background();
    let app = create_test_router(state);
    seed_managed_settings(&app).await;

    for _ in 0..3 {
        let (status, _) = post_json(&app, "/api/settings", json!({ "focus_mode": true })).await;
        assert_eq!(status, StatusCode::OK);
    }
    let (_, json) = post_json(&app, "/api/settings", json!({ "focus_mode": false })).await;

    assert_eq!(json["data"]["background_subtraction"], true);
    assert_eq!(json["data"]["sensor_correction"]["fpn_removal"], true);
    assert_eq!(json["data"]["denoise"]["luma_strength"], 0.75);
    assert_eq!(json["data"]["eyepiece"]["dither"], true);
}

#[tokio::test]
async fn test_focus_mode_wins_over_a_managed_setting_in_the_same_request() {
    let state = create_test_state_with_background();
    let app = create_test_router(state);

    let (_, json) = post_json(
        &app,
        "/api/settings",
        json!({ "focus_mode": true, "background_subtraction": true }),
    )
    .await;

    assert_eq!(json["data"]["focus_mode"], true);
    assert_eq!(json["data"]["background_subtraction"], false);

    // ...and the value sent alongside it is what the snapshot restores.
    let (_, json) = post_json(&app, "/api/settings", json!({ "focus_mode": false })).await;
    assert_eq!(json["data"]["background_subtraction"], true);
}

/// A stale client writing a managed setting behind the mode's back must not have its write
/// silently reverted by the next toggle, and must not leak the forced value into the
/// restore either.
#[tokio::test]
async fn test_write_while_focus_mode_is_on_is_absorbed_into_the_snapshot() {
    let state = create_test_state_with_background();
    let app = create_test_router(state);
    seed_managed_settings(&app).await;
    let (_, _) = post_json(&app, "/api/settings", json!({ "focus_mode": true })).await;

    let (_, json) = post_json(
        &app,
        "/api/settings",
        json!({
            "denoise": {
                "chroma": true,
                "chroma_strength": 0.9,
                "background_grain": 0.8,
                "luma_strength": 0.75,
            },
        }),
    )
    .await;
    assert_eq!(
        json["data"]["denoise"]["chroma"], false,
        "the mode must re-force it off"
    );
    assert_eq!(
        json["data"]["denoise"]["chroma_strength"], 0.9,
        "an unmanaged sibling is not the mode's business"
    );

    let (_, json) = post_json(&app, "/api/settings", json!({ "focus_mode": false })).await;
    assert_eq!(
        json["data"]["denoise"]["chroma"], true,
        "the write must survive as the restored value"
    );
    assert_eq!(json["data"]["denoise"]["chroma_strength"], 0.9);
}

#[tokio::test]
async fn test_focus_mode_is_off_by_default() {
    let state = create_test_state();
    let app = create_test_router(state.clone());

    let (_, json) = get_json(&app, "/api/settings").await;

    assert_eq!(json["data"]["focus_mode"], false);
    assert!(state.settings.snapshot().focus_mode_snapshot.is_none());
}

/// Focus/Finder mode drops `fpn_removal`, which runs on the raw mosaic before demosaic —
/// so the frame the accumulator integrates loses it too. Row/column banding is exactly the
/// defect averaging cannot remove, so a stack integrated under the mode can never be
/// cleaned again. Refused, not warned.
#[tokio::test]
async fn test_focus_mode_is_refused_while_stacking() {
    let state = create_test_state();
    state.set_capture_state(CaptureState::Capturing);
    let app = create_test_router(state.clone());

    let (status, json) = post_json(&app, "/api/settings", json!({ "focus_mode": true })).await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(json["success"], false);
    let settings = state.settings.snapshot();
    assert!(!settings.focus_mode);
    assert!(
        settings.sensor_correction.fpn_removal,
        "the refusal must leave the stack's corrections in place"
    );
}

/// The guard is about the *accumulator*, not about the camera being busy. Live view
/// stacks nothing, and framing is exactly when the mode is wanted.
#[tokio::test]
async fn test_focus_mode_is_allowed_during_live_view() {
    let state = create_test_state();
    state.set_capture_state(CaptureState::Capturing);
    let app = create_test_router(state.clone());
    let (status, _) = post_json(&app, "/api/settings", json!({ "stacking": false })).await;
    assert_eq!(status, StatusCode::OK);

    let (status, json) = post_json(&app, "/api/settings", json!({ "focus_mode": true })).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["data"]["focus_mode"], true);
}

/// Wanderer resets its stack when the mount moves, but it still integrates between
/// resets, so it is guarded exactly as continuous stacking is.
#[tokio::test]
async fn test_focus_mode_is_refused_in_wanderer_mode() {
    let state = create_test_state();
    state.set_capture_state(CaptureState::Capturing);
    let app = create_test_router(state.clone());
    let (status, _) = post_json(
        &app,
        "/api/settings",
        json!({ "stacking": true, "wanderer_mode": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = post_json(&app, "/api/settings", json!({ "focus_mode": true })).await;

    assert_eq!(status, StatusCode::CONFLICT);
}

/// Never trap the observer in the mode: whatever the capture is doing, they can get their
/// settings back.
#[tokio::test]
async fn test_leaving_focus_mode_is_allowed_while_stacking() {
    let state = create_test_state();
    let app = create_test_router(state.clone());
    let (status, _) = post_json(&app, "/api/settings", json!({ "focus_mode": true })).await;
    assert_eq!(status, StatusCode::OK);

    state.set_capture_state(CaptureState::Capturing);
    let (status, json) = post_json(&app, "/api/settings", json!({ "focus_mode": false })).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["data"]["focus_mode"], false);
    assert_eq!(json["data"]["sensor_correction"]["fpn_removal"], true);
}

/// The refusal only guards *entering*. A request that leaves the mode where it is must not
/// be rejected just because a capture is running.
#[tokio::test]
async fn test_an_ordinary_settings_write_is_unaffected_while_stacking() {
    let state = create_test_state();
    state.set_capture_state(CaptureState::Capturing);
    let app = create_test_router(state);

    let (status, json) = post_json(&app, "/api/settings", json!({ "gain": 123 })).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["data"]["gain"], 123);
}

/// The guard keys on "not Idle", not on "Capturing", so the window between Start being
/// accepted and the first frame arriving is covered too — that is what stops a request
/// which read `Idle` a moment earlier from landing behind a starting session.
#[tokio::test]
async fn test_focus_mode_is_refused_while_a_capture_is_starting() {
    let state = create_test_state();
    state.set_capture_state(CaptureState::Starting);
    let app = create_test_router(state.clone());

    let (status, _) = post_json(&app, "/api/settings", json!({ "focus_mode": true })).await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert!(!state.settings.snapshot().focus_mode);
}

/// Hot-pixel rejection lost its switch. A client built before that still posts
/// `sensor_correction.hot_pixel_rejection`; the rest of that block must still apply, and
/// nothing may echo the removed key back as if it did anything.
#[tokio::test]
async fn test_a_stale_client_writing_hot_pixel_rejection_is_accepted_and_ignored() {
    let state = create_test_state();
    let app = create_test_router(state);

    let (status, json) = post_json(
        &app,
        "/api/settings",
        json!({
            "sensor_correction": {
                "hot_pixel_rejection": false,
                "hot_pixel_sigma": 6.5,
                "fpn_removal": false,
                "superpixel_debayer": false,
            },
        }),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["data"]["sensor_correction"]["hot_pixel_sigma"], 6.5);
    assert_eq!(json["data"]["sensor_correction"]["fpn_removal"], false);
    assert!(json["data"]["sensor_correction"]
        .get("hot_pixel_rejection")
        .is_none());
}

/// The hot-pixel stage has no switch, so its threshold is the only way to break it: at
/// sigma <= 0 it silently does nothing, and near 1 it replaces tens of thousands of
/// ordinary noise samples a frame. The slider stops at 3..12; the API must too.
#[tokio::test]
async fn test_hot_pixel_sigma_is_held_to_its_range() {
    let state = create_test_state();
    let app = create_test_router(state);

    for (sent, stored) in [(0.0, 3.0), (-1.0, 3.0), (0.5, 3.0), (7.5, 7.5), (100.0, 12.0)] {
        let (status, json) = post_json(
            &app,
            "/api/settings",
            json!({
                "sensor_correction": {
                    "hot_pixel_sigma": sent,
                    "fpn_removal": true,
                    "superpixel_debayer": false,
                },
            }),
        )
        .await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            json["data"]["sensor_correction"]["hot_pixel_sigma"], stored,
            "sent {sent}"
        );
    }
}

/// Reset answers the settings it left: the Settings tab at its defaults, the capture
/// controls and the camera hardware as they were.
#[tokio::test]
async fn test_reset_settings_resets_the_settings_tab_only() {
    let state = create_test_state();
    let app = create_test_router(Arc::clone(&state));
    let (status, _) = post_json(
        &app,
        "/api/settings",
        json!({
            "exposure_us": 5_000_000,
            "gain": 150,
            "cooler_enabled": true,
            "dew_heater_power": 70,
            "rejection_sigma": 5.0,
            "auto_crop": false,
            "save_stacked_image": true,
            "streaming_resolution": "hd1080",
            "eula_accepted": true,
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, json) = post_json(&app, "/api/settings/reset", json!({})).await;

    assert_eq!(status, StatusCode::OK, "{json}");
    let data = &json["data"];
    assert_eq!(data["rejection_sigma"], 2.5);
    assert_eq!(data["auto_crop"], true);
    assert_eq!(data["save_stacked_image"], false);
    assert_eq!(data["streaming_resolution"], "native");
    assert_eq!(data["exposure_us"], 5_000_000);
    assert_eq!(data["gain"], 150);
    assert_eq!(data["cooler_enabled"], true);
    assert_eq!(data["dew_heater_power"], 70);
    assert_eq!(data["eula_accepted"], true);

    let stored = state.settings.snapshot();
    assert_eq!(stored.rejection_sigma, 2.5);
    assert_eq!(stored.gain, 150);
}

#[tokio::test]
async fn test_reset_settings_broadcasts_the_change() {
    let state = create_test_state();
    let mut events_rx = state.subscribe_events();
    let app = create_test_router(Arc::clone(&state));

    post_json(&app, "/api/settings/reset", json!({})).await;

    let event = tokio::time::timeout(tokio::time::Duration::from_millis(100), events_rx.recv())
        .await
        .expect("Timeout waiting for event")
        .expect("Failed to receive event");
    assert!(matches!(event, ServerEvent::SettingsUpdated));
}
