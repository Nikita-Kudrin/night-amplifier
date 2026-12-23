//! Tests for settings persistence

use std::collections::HashMap;

use tempfile::NamedTempFile;

use night_amplifier_core::background::BackgroundExtractionAlgorithm;
use night_amplifier_core::cfa::SensorCorrectionSettings;
use night_amplifier_core::push_to::TelescopeSettings;
use night_amplifier_core::render::denoise::DenoiseSettings;
use night_amplifier_core::render::StretchAggressiveness;
use crate::settings_persistence::{SettingsFile, SettingsPersistence, SettingsWriter};
use crate::state::{
    CameraCaptureProfile, CaptureSettings, EyepieceSettings, EyepieceStreamResolution,
    FocusModeSnapshot, IndiServerMode, RawFrameSaving, Resolution,
};
use night_amplifier_core::stacking::{RejectionMethod, StackingType, WeightingPreset};

/// What `load` makes of a file holding `json`.
fn read(json: serde_json::Value) -> CaptureSettings {
    SettingsFile::from_json(json).expect("the file parses").settings
}

/// What `save` writes for `settings`.
fn written(settings: &CaptureSettings) -> serde_json::Value {
    let file = SettingsFile {
        settings: settings.clone(),
        simulated_directories: Vec::new(),
    };
    serde_json::from_str(&file.to_json().expect("settings serialise")).unwrap()
}

/// Settings with most fields off their defaults, so a field the file drops shows up.
fn non_default_settings() -> CaptureSettings {
    CaptureSettings {
        guide_camera: Default::default(),
        auto_reconnect: true,
        auto_resume_capture: true,
        exposure_us: 2_000_000,
        gain: 150,
        offset: 20,
        bin: 2,
        auto_stretch: false,
        stacking: false,
        rejection_sigma: 3.0,
        rejection_method: RejectionMethod::SigmaClip,
        background_subtraction: false,
        background_extraction_algorithm: BackgroundExtractionAlgorithm::default(),
        background_neutralization: false,
        raw_frame_saving: RawFrameSaving {
            live_view: true,
            wanderer: false,
            stacking: true,
            guide: false,
        },
        save_stacked_image: true,
        stacking_type: StackingType::Planetary,
        weighting_preset: WeightingPreset::Galaxies,
        stretch_aggressiveness: StretchAggressiveness::Low,
        auto_stretch_intensity: 0.3,
        saturation_boost: true,
        saturation_boost_strength: 0.7,
        use_simulated_camera: true,
        simulated_preload_images: 10,
        show_focus_image: true,
        force_focus_image_now: false,
        comet_roi: None,
        cooler_enabled: true,
        planetary_roi: None,
        planetary_auto_tracking: false,
        planetary_multi_point_alignment: true,
        dew_heater_enabled: true,
        dew_heater_power: 30,
        daylight_balance: night_amplifier_core::render::planetary::DaylightBalance { red: 1.2, green: 1.0, blue: 1.9 },
        daylight_balance_source: night_amplifier_core::render::planetary::DaylightBalanceSource::Moon,
        wanderer_mode: true,
        auto_crop: true,
        sensor_correction: SensorCorrectionSettings {
            hot_pixel_sigma: 7.5,
            fpn_removal: false,
            superpixel_debayer: true,
        },
        preview_resolution: Resolution::Qhd1440,
        streaming_resolution: Resolution::Uhd2160,
        denoise: DenoiseSettings {
            enabled: true,
            background_grain: 0.25,
            luma_strength: 0.5,
            detail: 0.8,
            ai: true,
            ai_compute: night_amplifier_core::render::AiComputePreference::IntegratedGpu,
        },
        eyepiece: EyepieceSettings {
            binoview: true,
            screen_width: 140.0,
            screen_height: 67.0,
            screen_measurement: "mm".to_string(),
            screen_resolution_x: 2880,
            screen_resolution_y: 1440,
            circular_view: true,
            intensity: 0.5,
            black_floor: 0.04,
            darker_sky: false,
            dither: true,
            stream_resolution: EyepieceStreamResolution::Native,
        },
        telescope: TelescopeSettings {
            focal_length_mm: Some(1000.0),
            pixel_size_x_um: Some(3.76),
            pixel_size_y_um: Some(3.76),
            sensor_width_px: Some(3008),
            sensor_height_px: Some(3008),
            barlow_coeff: Some(1.0),
        },
        camera_telescope_profiles: HashMap::from([(
            "Neptune-C II".to_string(),
            TelescopeSettings {
                focal_length_mm: Some(1000.0),
                pixel_size_x_um: Some(2.9),
                pixel_size_y_um: Some(2.9),
                sensor_width_px: Some(2712),
                sensor_height_px: Some(1538),
                barlow_coeff: Some(1.0),
            },
        )]),
        camera_profiles: HashMap::from([
            (
                "PlayerOne/Neptune-C II".to_string(),
                CameraCaptureProfile {
                    exposure_us: 500_000,
                    gain: 220,
                    offset: 8,
                    bin: 1,
                    cooler_enabled: false,
                    target_temp_c: None,
                    sensor_mode_override: None,
                    cooler_fast_mode: false,
                    dew_heater_enabled: true,
                    dew_heater_power: 15,
                    daylight_balance: night_amplifier_core::render::planetary::DaylightBalance { red: 1.06, green: 1.0, blue: 2.07 },
                    daylight_balance_source: night_amplifier_core::render::planetary::DaylightBalanceSource::Moon,
                },
            ),
            (
                "ZWO/ASI2600MC".to_string(),
                CameraCaptureProfile {
                    exposure_us: 10_000_000,
                    gain: 100,
                    offset: 50,
                    bin: 1,
                    cooler_enabled: true,
                    target_temp_c: Some(-10.0),
                    sensor_mode_override: None,
                    cooler_fast_mode: true,
                    dew_heater_enabled: false,
                    dew_heater_power: 0,
                    daylight_balance: night_amplifier_core::render::planetary::DaylightBalance::PRIOR,
                    daylight_balance_source: night_amplifier_core::render::planetary::DaylightBalanceSource::Prior,
                },
            ),
        ]),
        last_camera_name: Some("Neptune-C II".to_string()),
        target_temp_c: Some(-10.0),
        cooler_fast_mode: true,
        sensor_mode_override: Some(night_amplifier_core::camera::DualSamplingMode::LowReadoutNoise),
        eula_accepted: false,
        indi_server_mode: IndiServerMode::Manual,
        indi_server_host: "127.0.0.1".to_string(),
        indi_server_port: 7624,
        mount: night_amplifier_core::mount::MountSettings {
            device: Some("EQMod Mount".to_string()),
            sync: false,
            min_altitude_deg: 25.0,
        },
        // Focus/Finder mode live: the snapshot is the only record of what the five
        // managed settings were, so losing it in the file loses them for good.
        focus_mode: true,
        focus_mode_snapshot: Some(FocusModeSnapshot {
            background_subtraction: true,
            saturation_boost: false,
            fpn_removal: false,
            denoise_luma_strength: 1.0,
            dither: true,
        }),
    }
}

#[test]
fn test_persisted_settings_roundtrip() {
    let settings = non_default_settings();

    let restored = read(written(&settings));

    assert_eq!(restored.exposure_us, settings.exposure_us);
    assert_eq!(restored.gain, settings.gain);
    assert_eq!(restored.offset, settings.offset);
    assert_eq!(restored.bin, settings.bin);
    assert_eq!(restored.auto_stretch, settings.auto_stretch);
    assert_eq!(restored.stacking, settings.stacking);
    assert_eq!(restored.rejection_method, settings.rejection_method);
    assert!((restored.rejection_sigma - settings.rejection_sigma).abs() < f32::EPSILON);
    assert_eq!(
        restored.background_subtraction,
        settings.background_subtraction
    );
    assert_eq!(restored.raw_frame_saving, settings.raw_frame_saving);
    assert_eq!(restored.save_stacked_image, settings.save_stacked_image);
    assert_eq!(restored.stacking_type, settings.stacking_type);
    assert_eq!(restored.weighting_preset, settings.weighting_preset);
    assert_eq!(
        restored.stretch_aggressiveness,
        settings.stretch_aggressiveness
    );
    assert!(
        (restored.auto_stretch_intensity - settings.auto_stretch_intensity).abs()
            < f32::EPSILON
    );
    assert_eq!(restored.saturation_boost, settings.saturation_boost);
    assert!(
        (restored.saturation_boost_strength - settings.saturation_boost_strength).abs()
            < f32::EPSILON
    );
    assert_eq!(restored.use_simulated_camera, settings.use_simulated_camera);
    assert_eq!(restored.eyepiece.binoview, settings.eyepiece.binoview);
    assert_eq!(
        restored.eyepiece.screen_width,
        settings.eyepiece.screen_width
    );
    assert_eq!(
        restored.eyepiece.screen_height,
        settings.eyepiece.screen_height
    );
    assert_eq!(
        restored.eyepiece.screen_measurement,
        settings.eyepiece.screen_measurement
    );
    assert_eq!(
        restored.eyepiece.screen_resolution_x,
        settings.eyepiece.screen_resolution_x
    );
    assert_eq!(
        restored.eyepiece.screen_resolution_y,
        settings.eyepiece.screen_resolution_y
    );
    assert_eq!(
        restored.eyepiece.circular_view,
        settings.eyepiece.circular_view
    );
    assert_eq!(restored.eyepiece.intensity, settings.eyepiece.intensity);
    assert_eq!(restored.eyepiece.stream_resolution, EyepieceStreamResolution::Native);
    assert_eq!(restored.preview_resolution, Resolution::Qhd1440);
    assert_eq!(restored.streaming_resolution, Resolution::Uhd2160);
    assert_eq!(restored.sensor_correction, settings.sensor_correction);
    assert_eq!(restored.denoise, settings.denoise);
    assert_eq!(
        restored.telescope.focal_length_mm,
        settings.telescope.focal_length_mm
    );
    assert_eq!(
        restored.telescope.pixel_size_x_um,
        settings.telescope.pixel_size_x_um
    );
    assert_eq!(
        restored.telescope.barlow_coeff,
        settings.telescope.barlow_coeff
    );
    assert_eq!(
        restored.telescope.sensor_width_px,
        settings.telescope.sensor_width_px
    );
    assert_eq!(restored.camera_telescope_profiles.len(), 1);
    assert!(restored
        .camera_telescope_profiles
        .contains_key("Neptune-C II"));
    assert_eq!(restored.camera_profiles.len(), 2);
    let neptune_profile = restored
        .camera_profiles
        .get("PlayerOne/Neptune-C II")
        .expect("Neptune-C II profile should be persisted");
    assert_eq!(neptune_profile.exposure_us, 500_000);
    assert_eq!(neptune_profile.gain, 220);
    assert!(!neptune_profile.cooler_enabled);
    assert_eq!(neptune_profile.target_temp_c, None);
    let zwo_profile = restored
        .camera_profiles
        .get("ZWO/ASI2600MC")
        .expect("ASI2600MC profile should be persisted");
    assert_eq!(zwo_profile.gain, 100);
    assert!(zwo_profile.cooler_enabled);
    assert_eq!(zwo_profile.target_temp_c, Some(-10.0));
    assert_eq!(restored.last_camera_name, Some("Neptune-C II".to_string()));
    assert!(restored.cooler_enabled);
    assert_eq!(restored.target_temp_c, Some(-10.0));
    assert!(restored.dew_heater_enabled);
    assert_eq!(restored.dew_heater_power, 30);
    assert_eq!(
        restored.planetary_auto_tracking,
        settings.planetary_auto_tracking
    );
    assert_eq!(
        restored.planetary_multi_point_alignment,
        settings.planetary_multi_point_alignment
    );
    assert!(restored.focus_mode);
    assert_eq!(restored.focus_mode_snapshot, settings.focus_mode_snapshot);
}

/// A file written before Focus/Finder mode existed carries neither key.
#[test]
fn test_load_settings_without_focus_mode_fields() {
    let json = serde_json::json!({
        "exposure_us": 1000,
        "gain": 100,
        "offset": 10,
        "bin": 1,
        "auto_stretch": true,
        "stacking": false,
        "rejection_sigma": 2.5,
        "background_subtraction": true,
        "save_stacked_image": false,
        "stacking_type": "deep_sky",
    });

    let restored = read(json);

    assert!(!restored.focus_mode);
    assert!(restored.focus_mode_snapshot.is_none());
}

/// The other half of `focus_mode == focus_mode_snapshot.is_some()`. A snapshot that
/// outlived its flag describes values already in force, and a later helper reaching for
/// `focus_mode_snapshot` without re-checking the flag would restore stale ones.
#[test]
fn test_a_snapshot_without_the_flag_is_discarded() {
    let json = serde_json::json!({
        "exposure_us": 1000,
        "gain": 100,
        "offset": 10,
        "bin": 1,
        "auto_stretch": true,
        "stacking": false,
        "rejection_sigma": 2.5,
        "background_subtraction": true,
        "save_stacked_image": false,
        "stacking_type": "deep_sky",
        "focus_mode": false,
        "focus_mode_snapshot": {
            "background_subtraction": true,
            "saturation_boost": false,
            "fpn_removal": true,
            "denoise_chroma": true,
            "denoise_luma": true,
            "dither": true,
        },
    });

    let restored = read(json);

    assert!(!restored.focus_mode);
    assert!(restored.focus_mode_snapshot.is_none());
}

/// A snapshot written before a setting joined the managed set is missing that key.
/// Defaulting it to `false` would silently disable a correction that is on by default, so
/// each field defaults to the setting's own default.
#[test]
fn test_a_snapshot_missing_a_field_restores_that_settings_default() {
    let snapshot: FocusModeSnapshot = serde_json::from_value(serde_json::json!({
        "dither": false,
    }))
    .unwrap();

    let defaults = CaptureSettings::default();
    assert!(!snapshot.dither);
    assert_eq!(snapshot.background_subtraction, defaults.background_subtraction);
    assert_eq!(snapshot.fpn_removal, defaults.sensor_correction.fpn_removal);
    assert_eq!(snapshot.denoise_luma_strength, defaults.denoise.luma_strength);
    assert_eq!(snapshot.saturation_boost, defaults.saturation_boost);
}

/// A flag with no snapshot has nothing to restore from, so it must not come back on —
/// otherwise the five settings are stuck off with no record of what they were.
#[test]
fn test_focus_mode_without_a_snapshot_loads_as_off() {
    let json = serde_json::json!({
        "exposure_us": 1000,
        "gain": 100,
        "offset": 10,
        "bin": 1,
        "auto_stretch": true,
        "stacking": false,
        "rejection_sigma": 2.5,
        "background_subtraction": true,
        "save_stacked_image": false,
        "stacking_type": "deep_sky",
        "focus_mode": true,
    });

    let restored = read(json);

    assert!(!restored.focus_mode);
}

#[test]
fn test_save_and_load_settings() {
    let temp_file = NamedTempFile::new().unwrap();
    let persistence = SettingsPersistence::new(temp_file.path());

    let settings = CaptureSettings {
        guide_camera: Default::default(),
        auto_reconnect: true,
        auto_resume_capture: true,
        exposure_us: 3_000_000,
        gain: 200,
        offset: 15,
        bin: 1,
        auto_stretch: true,
        stacking: true,
        rejection_sigma: 2.8,
        rejection_method: RejectionMethod::WinsorizedSigmaClip,
        background_subtraction: true,
        background_extraction_algorithm: BackgroundExtractionAlgorithm::Rbf,
        background_neutralization: false,
        raw_frame_saving: RawFrameSaving::default(),
        save_stacked_image: true,
        stacking_type: StackingType::DeepSky,
        weighting_preset: WeightingPreset::Nebulae,
        stretch_aggressiveness: StretchAggressiveness::Low,
        auto_stretch_intensity: 0.3,
        saturation_boost: true,
        saturation_boost_strength: 0.6,
        use_simulated_camera: true,
        simulated_preload_images: 2,
        show_focus_image: false,
        force_focus_image_now: false,
        comet_roi: None,
        wanderer_mode: true,
        auto_crop: true,
        planetary_roi: None,
        planetary_auto_tracking: true,
        planetary_multi_point_alignment: false,
        sensor_correction: SensorCorrectionSettings::default(),
        denoise: DenoiseSettings::default(),
        preview_resolution: Resolution::Native,
        streaming_resolution: Resolution::Qhd1440,
        eyepiece: EyepieceSettings {
            binoview: true,
            screen_width: 140.0,
            screen_height: 67.0,
            screen_measurement: "mm".to_string(),
            screen_resolution_x: 2880,
            screen_resolution_y: 1440,
            circular_view: true,
            intensity: 0.5,
            black_floor: 0.04,
            darker_sky: false,
            dither: true,
            stream_resolution: EyepieceStreamResolution::Qhd1440,
        },
        telescope: TelescopeSettings::default(),
        camera_telescope_profiles: HashMap::new(),
        camera_profiles: HashMap::new(),
        last_camera_name: None,
        cooler_enabled: false,
        target_temp_c: None,
        cooler_fast_mode: false,
        sensor_mode_override: None,
        dew_heater_enabled: false,
        dew_heater_power: 0,
        daylight_balance: night_amplifier_core::render::planetary::DaylightBalance { red: 1.0, green: 1.3, blue: 2.5 },
        daylight_balance_source: night_amplifier_core::render::planetary::DaylightBalanceSource::Moon,
        eula_accepted: false,
        indi_server_mode: IndiServerMode::Manual,
        indi_server_host: "127.0.0.1".to_string(),
        indi_server_port: 7624,
        mount: night_amplifier_core::mount::MountSettings {
            device: Some("EQMod Mount".to_string()),
            sync: false,
            min_altitude_deg: 25.0,
        },
        focus_mode: false,
        focus_mode_snapshot: None,
    };

    persistence.save(&settings).unwrap();
    let loaded = persistence.load().unwrap();

    assert_eq!(loaded.exposure_us, settings.exposure_us);
    assert_eq!(loaded.rejection_method, settings.rejection_method);
    assert_eq!(loaded.gain, settings.gain);
    assert_eq!(loaded.stacking_type, settings.stacking_type);
    assert_eq!(loaded.weighting_preset, settings.weighting_preset);
    assert_eq!(
        loaded.stretch_aggressiveness,
        settings.stretch_aggressiveness
    );
    assert_eq!(loaded.saturation_boost, settings.saturation_boost);
    assert!(
        (loaded.saturation_boost_strength - settings.saturation_boost_strength).abs()
            < f32::EPSILON
    );
    assert_eq!(loaded.use_simulated_camera, settings.use_simulated_camera);
    assert_eq!(loaded.eyepiece.binoview, settings.eyepiece.binoview);
    assert_eq!(
        loaded.eyepiece.circular_view,
        settings.eyepiece.circular_view
    );
    assert_eq!(loaded.eyepiece.intensity, settings.eyepiece.intensity);
    assert_eq!(
        loaded.planetary_auto_tracking,
        settings.planetary_auto_tracking
    );
    assert_eq!(
        loaded.planetary_multi_point_alignment,
        settings.planetary_multi_point_alignment
    );
}

#[test]
fn test_load_settings_without_planetary_fields() {
    // Verify backward compatibility: a settings.json from before the planetary
    // tracking commits (missing the fields) deserializes with correct defaults.
    // `save_raw_frames` is the legacy raw-saving key such a file still carries —
    // see `legacy_save_raw_frames_migrates_to_the_stacking_switch`.
    let json = serde_json::json!({
        "exposure_us": 1000,
        "gain": 100,
        "offset": 10,
        "bin": 1,
        "auto_stretch": true,
        "stacking": false,
        "rejection_sigma": 2.5,
        "rejection_method": "None",
        "background_subtraction": true,
        "background_extraction_algorithm": "grid_bilinear",
        "save_raw_frames": false,
        "save_stacked_image": false,
        "stacking_type": "deep_sky",
        "weighting_preset": "balanced",
        "stretch_aggressiveness": "medium",
        "saturation_boost": false,
        "saturation_boost_strength": 0.5,
        "use_simulated_camera": false,
        "simulated_preload_images": 5,
        "wanderer_mode": false
    });

    let persisted = read(json);
    assert!(
        persisted.planetary_auto_tracking,
        "Missing field should default to true"
    );
    assert!(
        !persisted.planetary_multi_point_alignment,
        "Missing field should default to false"
    );
}

/// A settings.json written before the per-mode switches carries `save_raw_frames`
/// and no `raw_frame_saving`. Read as an unknown field it is silently dropped, and
/// the first save writes the loss back out — the observer comes back from a night
/// with nothing on the card and no error anywhere.
#[test]
fn legacy_save_raw_frames_migrates_to_the_stacking_switch() {
    let json = serde_json::json!({
        "exposure_us": 1000,
        "gain": 100,
        "offset": 10,
        "bin": 1,
        "auto_stretch": true,
        "stacking": true,
        "rejection_sigma": 2.5,
        "rejection_method": "None",
        "background_subtraction": true,
        "background_extraction_algorithm": "grid_bilinear",
        "save_raw_frames": true,
        "save_stacked_image": false,
        "stacking_type": "deep_sky",
        "weighting_preset": "balanced",
        "stretch_aggressiveness": "medium",
        "saturation_boost": false,
        "saturation_boost_strength": 0.5,
        "use_simulated_camera": false,
        "simulated_preload_images": 5,
        "wanderer_mode": false
    });

    let settings = read(json);

    assert!(
        settings.raw_frame_saving.stacking,
        "legacy save_raw_frames=true was dropped: the user's raw saving silently \
         turned off on upgrade"
    );
    assert!(settings.saves_raw_frames());
    assert!(
        !settings.raw_frame_saving.live_view && !settings.raw_frame_saving.wanderer,
        "the legacy switch only ever saved in Stacking: migrating it into another \
         mode starts writing frames the user never asked for"
    );
}

/// Nebulae was removed: a file that chose it must still load (an unknown variant would
/// fail the whole file and reset every setting), as Deep Sky.
#[test]
fn the_removed_nebulae_stretch_loads_as_deep_sky() {
    let mut json = serde_json::to_value(CaptureSettings::default()).unwrap();
    json["stretch_aggressiveness"] = serde_json::json!("high");
    json["gain"] = serde_json::json!(321);
    let settings = read(json);
    assert_eq!(settings.stretch_aggressiveness, StretchAggressiveness::Medium);
    assert_eq!(settings.gain, 321, "the rest of the file must survive");
}

/// The legacy key must not resurface once migrated, or the next load would keep
/// re-applying it over a selection the user has since changed.
#[test]
fn a_migrated_selection_is_written_back_without_the_legacy_key() {
    let settings = CaptureSettings {
        raw_frame_saving: RawFrameSaving {
            live_view: true,
            ..Default::default()
        },
        ..CaptureSettings::default()
    };

    let json = written(&settings);

    assert!(json.get("save_raw_frames").is_none());
    assert_eq!(json["raw_frame_saving"]["live_view"], true);
}

/// A file this version wrote states the selection outright, so an all-off group
/// must stay all-off rather than falling through to the legacy default.
#[test]
fn an_explicit_all_off_selection_is_not_treated_as_a_legacy_file() {
    let json = serde_json::json!({
        "exposure_us": 1000,
        "gain": 100,
        "offset": 10,
        "bin": 1,
        "auto_stretch": true,
        "stacking": true,
        "rejection_sigma": 2.5,
        "rejection_method": "None",
        "background_subtraction": true,
        "background_extraction_algorithm": "grid_bilinear",
        "raw_frame_saving": {"live_view": false, "wanderer": false, "stacking": false},
        "save_raw_frames": true,
        "save_stacked_image": false,
        "stacking_type": "deep_sky",
        "weighting_preset": "balanced",
        "stretch_aggressiveness": "medium",
        "saturation_boost": false,
        "saturation_boost_strength": 0.5,
        "use_simulated_camera": false,
        "simulated_preload_images": 5,
        "wanderer_mode": false
    });

    let settings = read(json);

    assert_eq!(settings.raw_frame_saving, RawFrameSaving::default());
}

/// A save that cannot finish keeps the settings the last one wrote, rather than the
/// truncated file an in-place write leaves for the next start to discard.
#[test]
fn a_save_that_cannot_finish_keeps_the_previous_settings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let persistence = SettingsPersistence::new(&path);
    let saved = CaptureSettings { gain: 123, ..CaptureSettings::default() };
    persistence.save(&saved).unwrap();
    // A directory where the save stages its file: the write fails, as a full disk would.
    std::fs::create_dir(dir.path().join("settings.json.tmp")).unwrap();

    let refused = persistence.save(&CaptureSettings { gain: 7, ..CaptureSettings::default() });

    assert!(refused.is_err());
    assert_eq!(persistence.load().unwrap().gain, 123);
}

/// `save_settings` runs from the settings service, a reconnect, an install and Focus
/// mode at once: whichever edit came last must be the one on disk.
#[test]
fn racing_saves_leave_the_newest_settings_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let store = crate::state::SettingsStore::new(CaptureSettings { gain: 0, ..CaptureSettings::default() });
    let writer = SettingsWriter::new(SettingsPersistence::new(&path));

    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                for _ in 0..10 {
                    store.update(|s| s.gain += 1);
                    writer.save(|| store.snapshot());
                }
            });
        }
    });
    writer.flush();

    assert_eq!(SettingsPersistence::new(&path).load().unwrap().gain, 80);
}

/// From an async handler the write goes to a blocking thread: the request does not wait
/// for the device, and a burst of edits still ends with the last one on disk.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_from_the_runtime_is_written_off_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let writer = std::sync::Arc::new(SettingsWriter::new(SettingsPersistence::new(&path)));

    for gain in 1..=50 {
        let settings = std::sync::Arc::new(CaptureSettings { gain, ..CaptureSettings::default() });
        writer.save(|| settings);
    }
    let flushing = std::sync::Arc::clone(&writer);
    tokio::task::spawn_blocking(move || flushing.flush()).await.unwrap();

    assert_eq!(SettingsPersistence::new(&path).load().unwrap().gain, 50);
}

#[test]
fn test_load_nonexistent_file() {
    let persistence = SettingsPersistence::new("/nonexistent/path/settings.json");
    assert!(persistence.load().is_none());
}

#[test]
fn test_load_invalid_json() {
    let temp_file = NamedTempFile::new().unwrap();
    std::fs::write(temp_file.path(), "invalid json content").unwrap();

    let persistence = SettingsPersistence::new(temp_file.path());
    assert!(persistence.load().is_none());
}

#[test]
fn test_json_format() {
    let temp_file = NamedTempFile::new().unwrap();
    let persistence = SettingsPersistence::new(temp_file.path());

    let settings = CaptureSettings::default();
    persistence.save(&settings).unwrap();

    let contents = std::fs::read_to_string(temp_file.path()).unwrap();
    assert!(contents.contains("exposure_us"));
    assert!(contents.contains("gain"));
    assert!(contents.contains("stacking_type"));
    assert!(contents.contains("weighting_preset"));
    assert!(contents.contains("use_simulated_camera"));

    // Verify it's valid JSON
    let _: serde_json::Value = serde_json::from_str(&contents).unwrap();
}

#[test]
fn settings_written_by_an_older_version_still_load() {
    // `push_to_fov` was removed when Push-To moved its solver state into the Pro
    // plugin's own file. Every existing installation has that key on disk, so
    // loading must ignore it rather than fall back to defaults and silently wipe
    // the user's configuration. This is the guarantee to keep if `CaptureSettings`
    // ever gains `#[serde(deny_unknown_fields)]`.
    let temp_file = NamedTempFile::new().unwrap();
    let persistence = SettingsPersistence::new(temp_file.path());
    persistence.save(&CaptureSettings::default()).unwrap();

    let mut json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(temp_file.path()).unwrap()).unwrap();
    json["push_to_fov"] = serde_json::json!(0.2032);
    json["some_future_unknown_key"] = serde_json::json!("whatever");
    json["exposure_us"] = serde_json::json!(1_234_567u64);
    std::fs::write(
        temp_file.path(),
        serde_json::to_string_pretty(&json).unwrap(),
    )
    .unwrap();

    let loaded = persistence
        .load()
        .expect("settings containing a removed key must still load");
    assert_eq!(loaded.exposure_us, 1_234_567);
}

/// Files written before the streaming resolution settings existed carry neither key.
/// They must load with both at Native and every other value intact — falling back to
/// defaults would silently wipe the observer's configuration.
#[test]
fn a_file_without_streaming_resolutions_loads_them_at_native() {
    let temp_file = NamedTempFile::new().unwrap();
    let persistence = SettingsPersistence::new(temp_file.path());
    let mut settings = CaptureSettings {
        preview_resolution: Resolution::Hd1080,
        ..Default::default()
    };
    settings.eyepiece.intensity = 0.7;
    persistence.save(&settings).unwrap();

    let mut json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(temp_file.path()).unwrap()).unwrap();
    json.as_object_mut().unwrap().remove("streaming_resolution");
    json["eyepiece"].as_object_mut().unwrap().remove("stream_resolution");
    std::fs::write(temp_file.path(), serde_json::to_string_pretty(&json).unwrap()).unwrap();

    let loaded = persistence.load().expect("an older file must still load");
    assert_eq!(loaded.streaming_resolution, Resolution::Native);
    assert_eq!(loaded.eyepiece.stream_resolution, EyepieceStreamResolution::Native);
    assert_eq!(loaded.preview_resolution, Resolution::Hd1080);
    assert!((loaded.eyepiece.intensity - 0.7).abs() < f32::EPSILON);
}

/// Auto crop is on by default: a file from before it existed, and a fresh install, load
/// with it on, and the observer's choice to turn it off survives a save.
#[test]
fn auto_crop_is_on_unless_the_file_says_otherwise() {
    assert!(CaptureSettings::default().auto_crop);

    let mut older = written(&CaptureSettings { wanderer_mode: true, ..CaptureSettings::default() });
    older.as_object_mut().unwrap().remove("auto_crop");
    let loaded = read(older);
    assert!(loaded.auto_crop);
    assert!(loaded.wanderer_mode, "the rest of the file was lost");

    let off = CaptureSettings { auto_crop: false, ..CaptureSettings::default() };
    assert!(!read(written(&off)).auto_crop);
}

/// The defaults the UI promises: processing and both streams at Native.
#[test]
fn resolution_defaults() {
    let settings = CaptureSettings::default();
    assert_eq!(settings.preview_resolution, Resolution::Native);
    assert_eq!(settings.streaming_resolution, Resolution::Native);
    assert_eq!(settings.eyepiece.stream_resolution, EyepieceStreamResolution::Native);
}

/// Hot-pixel rejection lost its switch, and Focus/Finder mode stopped managing it. Every
/// file written before that carries the key — in `sensor_correction` and, if the mode
/// was on, in its snapshot. An observer who had it off, or who quit mid-focus, must
/// still get the rest of their settings and the mode back intact.
#[test]
fn a_file_that_switched_hot_pixel_rejection_off_still_loads() {
    let json = serde_json::json!({
        "exposure_us": 1000,
        "gain": 100,
        "offset": 10,
        "bin": 1,
        "auto_stretch": true,
        "stacking": false,
        "rejection_sigma": 2.5,
        "background_subtraction": false,
        "save_stacked_image": false,
        "stacking_type": "deep_sky",
        "sensor_correction": {
            "hot_pixel_rejection": false,
            "hot_pixel_sigma": 7.5,
            "fpn_removal": false,
            "superpixel_debayer": true,
        },
        "focus_mode": true,
        "focus_mode_snapshot": {
            "background_subtraction": true,
            "saturation_boost": false,
            "hot_pixel_rejection": true,
            "fpn_removal": true,
            "denoise_chroma": true,
            "denoise_luma": true,
            "dither": true,
        },
    });

    let mut restored = read(json);

    assert_eq!(restored.sensor_correction.hot_pixel_sigma, 7.5);
    assert!(restored.sensor_correction.superpixel_debayer);
    assert!(restored.focus_mode);
    assert!(restored.focus_mode_snapshot.is_some());

    // Leaving the mode with the background plugin the file's install had, so its
    // snapshot's `background_subtraction` is handed back (a Pro stage, gated on it).
    let plugins = night_amplifier_core::plugins::Plugins::none()
        .with_background(std::sync::Arc::new(night_amplifier_core::plugins::testing::FakeBackground::flat(0.0)))
        .always_licensed();
    crate::state::focus_mode::set(&mut restored, false, &plugins);
    assert!(restored.sensor_correction.fpn_removal);
    assert!(restored.background_subtraction);

    let saved = written(&restored).to_string();
    assert!(
        !saved.contains("hot_pixel_rejection"),
        "the removed switch must not be written back"
    );
}

/// A hand-edited or older file is the other way a threshold that disables the
/// always-on hot-pixel stage could arrive, so it is held to the same range as the API.
#[test]
fn an_out_of_range_hot_pixel_sigma_in_a_file_loads_inside_the_range() {
    for (on_disk, loaded) in [(0.5, 3.0), (-2.0, 3.0), (40.0, 12.0), (6.0, 6.0)] {
        let json = serde_json::json!({
            "exposure_us": 1000,
            "gain": 100,
            "offset": 10,
            "bin": 1,
            "auto_stretch": true,
            "stacking": false,
            "rejection_sigma": 2.5,
            "background_subtraction": true,
            "save_stacked_image": false,
            "stacking_type": "deep_sky",
            "sensor_correction": { "hot_pixel_sigma": on_disk },
        });

        let restored = read(json);

        assert_eq!(
            restored.sensor_correction.hot_pixel_sigma, loaded,
            "on disk {on_disk}"
        );
    }
}

#[test]
fn saved_settings_no_longer_carry_push_to_fov() {
    let temp_file = NamedTempFile::new().unwrap();
    let persistence = SettingsPersistence::new(temp_file.path());
    persistence.save(&CaptureSettings::default()).unwrap();

    let contents = std::fs::read_to_string(temp_file.path()).unwrap();
    assert!(
        !contents.contains("push_to_fov"),
        "Pro solver state must not leak back into the Community settings file"
    );
}

/// A settings block holding a non-finite value must not cost the observer the whole
/// file. serde_json writes infinity as `null`, which no `f32` reads back, and `load`
/// then answers "Using defaults" for every camera, telescope and eyepiece setting.
#[test]
fn a_non_finite_denoise_value_does_not_lose_the_settings_file() {
    let temp_file = NamedTempFile::new().unwrap();
    let persistence = SettingsPersistence::new(temp_file.path());

    let settings = CaptureSettings {
        gain: 222,
        denoise: DenoiseSettings {
            background_grain: f32::INFINITY,
            ..Default::default()
        },
        ..Default::default()
    };
    persistence.save(&settings).unwrap();

    let loaded = persistence
        .load()
        .expect("one non-finite dial reset every setting in the file to its default");
    assert_eq!(loaded.gain, 222);
}

/// A file an earlier build already wrote with `null` in it — saved before anything
/// sanitised the value — loads with that field at its default and every other
/// setting intact, rather than the whole file falling back to defaults.
#[test]
fn a_null_already_in_the_file_costs_only_its_own_field() {
    let temp_file = NamedTempFile::new().unwrap();
    let settings = CaptureSettings {
        gain: 222,
        ..Default::default()
    };
    let mut json = written(&settings);
    json["denoise"]["background_grain"] = serde_json::Value::Null;
    json["denoise"]["detail"] = serde_json::Value::Null;
    json["eyepiece"]["black_floor"] = serde_json::Value::Null;
    std::fs::write(temp_file.path(), json.to_string()).unwrap();

    let loaded = SettingsPersistence::new(temp_file.path())
        .load()
        .expect("a null in one field reset every setting in the file");
    assert_eq!(loaded.gain, 222);
    assert_eq!(
        loaded.denoise.background_grain,
        night_amplifier_core::render::denoise::DEFAULT_BACKGROUND_GRAIN
    );
    assert_eq!(loaded.denoise.detail, night_amplifier_core::render::denoise::DEFAULT_DETAIL);
    assert_eq!(loaded.eyepiece.black_floor, EyepieceSettings::default().black_floor);
}

/// Keys an older build required — a file missing one used to fail to parse, and
/// `load` then answered with defaults for every camera, telescope and eyepiece
/// setting. Now the one missing key takes its default and the rest load.
#[test]
fn a_file_missing_a_once_required_key_keeps_everything_else() {
    let mut json = written(&CaptureSettings {
        gain: 222,
        telescope: TelescopeSettings {
            focal_length_mm: Some(400.0),
            ..Default::default()
        },
        ..Default::default()
    });
    for key in ["exposure_us", "stacking_type", "rejection_sigma"] {
        json.as_object_mut().unwrap().remove(key);
    }

    let loaded = read(json);

    assert_eq!(loaded.gain, 222);
    assert_eq!(loaded.telescope.focal_length_mm, Some(400.0));
    let defaults = CaptureSettings::default();
    assert_eq!(loaded.exposure_us, defaults.exposure_us);
    assert_eq!(loaded.stacking_type, defaults.stacking_type);
}

/// A file from before `rejection_method` existed starts where a fresh install does:
/// the best method the build runs. It used to load `None` even in Pro, where a fresh
/// install got sigma clipping. Community registers no plugin, so `None` here; Pro's
/// `rejection_defaults` checks the other half.
#[test]
fn a_file_without_a_rejection_method_loads_the_builds_best_method() {
    let mut json = written(&CaptureSettings::default());
    json["rejection_method"] = serde_json::json!("WinsorizedSigmaClip");
    assert_eq!(read(json.clone()).rejection_method, RejectionMethod::WinsorizedSigmaClip);

    json.as_object_mut().unwrap().remove("rejection_method");
    assert_eq!(read(json).rejection_method, RejectionMethod::best_available());
    assert_eq!(RejectionMethod::best_available(), RejectionMethod::None);
    assert_eq!(CaptureSettings::default().rejection_method, RejectionMethod::None);
}

/// The background algorithm defaults the same way: RBF only where the build ships it, since
/// Community's extractor refuses every RBF frame. Pro's `plugin_defaults` checks the other half.
#[test]
fn a_file_without_a_background_algorithm_loads_the_builds_best_one() {
    let mut json = written(&CaptureSettings::default());
    json.as_object_mut().unwrap().remove("background_extraction_algorithm");
    assert_eq!(
        read(json).background_extraction_algorithm,
        BackgroundExtractionAlgorithm::GridBilinear
    );
    assert_eq!(
        CaptureSettings::default().background_extraction_algorithm,
        BackgroundExtractionAlgorithm::GridBilinear
    );
}

/// Neutralisation used to ride on the Background Subtraction toggle; a file from before it
/// had a switch of its own loads with it on, whatever that toggle says, so a Community
/// observer who had background subtraction off does not lose the cast's correction.
#[test]
fn a_file_without_a_neutralisation_switch_loads_it_on() {
    for background_subtraction in [false, true] {
        let mut json = written(&CaptureSettings {
            background_subtraction,
            background_neutralization: false,
            ..CaptureSettings::default()
        });
        json.as_object_mut().unwrap().remove("background_neutralization");
        assert!(read(json).background_neutralization, "subtraction {background_subtraction}");
    }
    assert!(CaptureSettings::default().background_neutralization);
}

/// A hand-edited file is held to the same ranges the API holds a request to, in every
/// profile it carries.
#[test]
fn out_of_range_values_in_a_file_load_inside_their_range() {
    let mut json = written(&CaptureSettings::default());
    json["rejection_sigma"] = serde_json::json!(100.0);
    json["auto_stretch_intensity"] = serde_json::json!(-3.0);
    json["simulated_preload_images"] = serde_json::json!(0);
    json["target_temp_c"] = serde_json::json!(-273.0);
    json["dew_heater_power"] = serde_json::json!(500);
    json["guide_camera"]["dew_heater_power"] = serde_json::json!(-5);
    json["camera_profiles"] = serde_json::json!({
        "ZWO/ASI2600MC": { "exposure_us": 1000, "gain": 0, "offset": 0, "bin": 1,
                           "cooler_enabled": true, "target_temp_c": 99.0,
                           "sensor_mode_override": null },
    });

    let loaded = read(json);

    assert_eq!(loaded.rejection_sigma, 10.0);
    assert_eq!(loaded.auto_stretch_intensity, 0.0);
    assert_eq!(loaded.simulated_preload_images, 1);
    assert_eq!(loaded.target_temp_c, Some(-60.0));
    assert_eq!(loaded.dew_heater_power, 100);
    assert_eq!(loaded.guide_camera.dew_heater_power, 0);
    assert_eq!(loaded.camera_profiles["ZWO/ASI2600MC"].target_temp_c, Some(30.0));
}

/// The simulated-camera directories ride along in the file but belong to the camera
/// registry: they come back out beside the settings, never as one of them.
#[test]
fn simulated_directories_travel_beside_the_settings() {
    let file = SettingsFile {
        settings: CaptureSettings::default(),
        simulated_directories: vec!["/data/m42".to_string()],
    };
    let json: serde_json::Value = serde_json::from_str(&file.to_json().unwrap()).unwrap();
    assert_eq!(json["simulated_directories"], serde_json::json!(["/data/m42"]));

    let back = SettingsFile::from_json(json).unwrap();
    assert_eq!(back.simulated_directories, vec!["/data/m42".to_string()]);
}

/// `null` where the per-mode group belongs reads as "no group", so the legacy
/// switch still migrates and the rest of the file survives.
#[test]
fn a_null_raw_frame_saving_falls_back_to_the_legacy_switch() {
    let mut json = written(&CaptureSettings {
        gain: 222,
        ..Default::default()
    });
    json["raw_frame_saving"] = serde_json::Value::Null;
    json["save_raw_frames"] = serde_json::json!(true);

    let loaded = read(json);

    assert_eq!(loaded.gain, 222);
    assert!(loaded.raw_frame_saving.stacking);
}

#[test]
fn a_file_that_is_not_an_object_is_refused() {
    assert!(SettingsFile::from_json(serde_json::json!([1, 2, 3])).is_err());
}

/// A file from before the mode: the default server may be replaced by detection, a server
/// set by hand (or `--indi-host`) is kept, and an empty host meant INDI was off.
#[test]
fn a_file_without_the_indi_mode_migrates_by_its_server() {
    let cases = [
        (serde_json::json!({}), IndiServerMode::Auto),
        (serde_json::json!({"indi_server_host": "127.0.0.1", "indi_server_port": 7624}), IndiServerMode::Auto),
        (serde_json::json!({"indi_server_host": "stellarmate.local", "indi_server_port": 7624}), IndiServerMode::Manual),
        (serde_json::json!({"indi_server_host": "127.0.0.1", "indi_server_port": 7625}), IndiServerMode::Manual),
        (serde_json::json!({"indi_server_host": "  "}), IndiServerMode::Off),
        (serde_json::json!({"indi_server_mode": "auto", "indi_server_host": "pi.lan"}), IndiServerMode::Auto),
    ];
    for (file, mode) in cases {
        assert_eq!(SettingsFile::from_json(file.clone()).unwrap().settings.indi_server_mode, mode, "{file}");
    }
}

#[test]
fn the_indi_mode_round_trips() {
    for mode in [IndiServerMode::Auto, IndiServerMode::Manual, IndiServerMode::Off] {
        let settings = CaptureSettings { indi_server_mode: mode, ..CaptureSettings::default() };
        let back = SettingsFile::from_json(written(&settings)).unwrap().settings;
        assert_eq!(back.indi_server_mode, mode);
    }
}
