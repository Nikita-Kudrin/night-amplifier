use std::collections::HashMap;

use serde_json::Value;

use super::*;
use crate::state::{CameraCaptureProfile, EyepieceSettings, IndiServerMode, RawFrameSaving, Resolution};
use night_amplifier_core::background::BackgroundExtractionAlgorithm;
use night_amplifier_core::camera::DualSamplingMode;
use night_amplifier_core::cfa::SensorCorrectionSettings;
use night_amplifier_core::planetary::AlignmentRoi;
use night_amplifier_core::push_to::TelescopeSettings;
use night_amplifier_core::render::denoise::AiComputePreference;
use night_amplifier_core::render::planetary::{DaylightBalance, DaylightBalanceSource};
use night_amplifier_core::render::StretchAggressiveness;
use night_amplifier_core::stacking::{RejectionMethod, StackingType, WeightingPreset};

/// The keys the Settings tab edits, which a reset puts back at their defaults.
const RESET: &[&str] = &[
    "sensor_correction",
    "denoise",
    "preview_resolution",
    "streaming_resolution",
    "auto_stretch_intensity",
    "background_subtraction",
    "background_extraction_algorithm",
    "background_neutralization",
    "saturation_boost",
    "saturation_boost_strength",
    "raw_frame_saving",
    "save_stacked_image",
    "auto_reconnect",
    "auto_resume_capture",
    "eyepiece",
    "weighting_preset",
    "rejection_method",
    "rejection_sigma",
    "auto_crop",
    "planetary_auto_tracking",
    "planetary_multi_point_alignment",
    "simulated_preload_images",
    "show_focus_image",
    "force_focus_image_now",
];

/// Every key changed away from its default.
fn edited() -> CaptureSettings {
    let defaults = CaptureSettings::default();
    let roi = AlignmentRoi {
        x: 10,
        y: 20,
        width: 64,
        height: 64,
    };
    let telescope = TelescopeSettings {
        focal_length_mm: Some(400.0),
        ..TelescopeSettings::default()
    };
    let hardware = CameraCaptureProfile {
        cooler_enabled: true,
        target_temp_c: Some(-10.0),
        ..CameraCaptureProfile::default()
    };
    CaptureSettings {
        exposure_us: 30_000_000,
        gain: 120,
        offset: 40,
        bin: 2,
        auto_stretch: false,
        stacking: false,
        wanderer_mode: true,
        stacking_type: StackingType::Planetary,
        stretch_aggressiveness: StretchAggressiveness::Low,
        cooler_enabled: true,
        target_temp_c: Some(-10.0),
        cooler_fast_mode: true,
        sensor_mode_override: Some(DualSamplingMode::LowReadoutNoise),
        dew_heater_enabled: !defaults.dew_heater_enabled,
        dew_heater_power: 60,
        daylight_balance: DaylightBalance {
            red: 1.2,
            green: 1.0,
            blue: 0.8,
        },
        daylight_balance_source: DaylightBalanceSource::Moon,
        guide_camera: hardware.clone(),
        camera_profiles: HashMap::from([("ZWO/ASI533MC Pro".to_string(), hardware)]),
        last_camera_name: Some("ZWO ASI533MC Pro".to_string()),
        telescope: telescope.clone(),
        camera_telescope_profiles: HashMap::from([("ZWO ASI533MC Pro".to_string(), telescope)]),
        comet_roi: Some(roi),
        planetary_roi: Some(roi),
        use_simulated_camera: true,
        indi_server_mode: IndiServerMode::Manual,
        indi_server_host: "10.0.0.2".to_string(),
        indi_server_port: 7625,
        mount: night_amplifier_core::mount::MountSettings {
            device: Some("EQMod Mount".to_string()),
            sync: false,
            min_altitude_deg: 25.0,
        },
        eula_accepted: true,
        sensor_correction: SensorCorrectionSettings {
            fpn_removal: !defaults.sensor_correction.fpn_removal,
            ..defaults.sensor_correction.clone()
        },
        denoise: DenoiseSettings {
            luma_strength: 0.9,
            detail: 0.9,
            ai_compute: AiComputePreference::Npu,
            ..defaults.denoise.clone()
        },
        preview_resolution: Resolution::Hd1080,
        streaming_resolution: Resolution::Qhd1440,
        auto_stretch_intensity: 0.7,
        background_subtraction: !defaults.background_subtraction,
        background_extraction_algorithm: match defaults.background_extraction_algorithm {
            BackgroundExtractionAlgorithm::Rbf => BackgroundExtractionAlgorithm::GridBilinear,
            _ => BackgroundExtractionAlgorithm::Rbf,
        },
        background_neutralization: !defaults.background_neutralization,
        saturation_boost: !defaults.saturation_boost,
        saturation_boost_strength: 0.6,
        raw_frame_saving: RawFrameSaving {
            live_view: true,
            wanderer: true,
            stacking: true,
            guide: true,
        },
        save_stacked_image: true,
        auto_reconnect: false,
        auto_resume_capture: false,
        eyepiece: EyepieceSettings {
            binoview: !defaults.eyepiece.binoview,
            circular_view: !defaults.eyepiece.circular_view,
            screen_width: 120.0,
            ..defaults.eyepiece.clone()
        },
        weighting_preset: WeightingPreset::Nebulae,
        rejection_method: RejectionMethod::MinMax,
        rejection_sigma: 4.0,
        auto_crop: false,
        planetary_auto_tracking: false,
        planetary_multi_point_alignment: true,
        simulated_preload_images: 12,
        show_focus_image: false,
        force_focus_image_now: true,
        focus_mode: false,
        focus_mode_snapshot: None,
    }
    .sanitized()
}

fn keys(settings: &CaptureSettings) -> serde_json::Map<String, Value> {
    match serde_json::to_value(settings).unwrap() {
        Value::Object(map) => map,
        other => panic!("settings serialise to an object, not {other}"),
    }
}

#[test]
fn the_settings_tab_goes_back_to_its_defaults() {
    let before = edited();
    let reset = keys(&before.reset_to_defaults(&Plugins::none()));
    let defaults = keys(&CaptureSettings::default());
    let edited = keys(&before);

    for key in RESET.iter().filter(|key| **key != "denoise") {
        assert_ne!(edited[*key], defaults[*key], "the fixture leaves {key} at its default");
        assert_eq!(reset[*key], defaults[*key], "{key} was not reset");
    }
}

#[test]
fn everything_off_the_settings_tab_is_kept() {
    let before = edited();
    let reset = keys(&before.reset_to_defaults(&Plugins::none()));
    let defaults = keys(&CaptureSettings::default());

    for (key, value) in keys(&before) {
        if RESET.contains(&key.as_str()) || key == "focus_mode" {
            continue;
        }
        assert_ne!(Some(&value), defaults.get(&key), "the fixture leaves {key} at its default");
        assert_eq!(reset.get(&key), Some(&value), "{key} was not kept");
    }
}

/// The compute unit is the one denoise field kept: it names the observer's hardware.
#[test]
fn denoise_resets_but_keeps_the_chosen_ai_compute_unit() {
    let reset = edited().reset_to_defaults(&Plugins::none());

    assert_eq!(reset.denoise.ai_compute, AiComputePreference::Npu);
    assert_eq!(
        reset.denoise,
        DenoiseSettings {
            ai_compute: AiComputePreference::Npu,
            ..CaptureSettings::default().denoise
        }
    );
}

/// The mode stays on, holding the defaults: leaving it afterwards restores them, not the
/// values the observer had before the reset.
#[test]
fn focus_mode_stays_on_over_the_defaults() {
    let plugins = Plugins::none();
    let mut before = edited();
    focus_mode::set(&mut before, true, &plugins);

    let mut reset = before.reset_to_defaults(&plugins);
    assert!(reset.focus_mode);
    assert!(!reset.background_subtraction, "the mode no longer holds its settings off");

    focus_mode::set(&mut reset, false, &plugins);
    let defaults = CaptureSettings::default();
    assert_eq!(reset.background_subtraction, defaults.background_subtraction);
    assert_eq!(
        reset.sensor_correction.fpn_removal,
        defaults.sensor_correction.fpn_removal
    );
    assert_eq!(reset.eyepiece.dither, defaults.eyepiece.dither);
}

#[test]
fn focus_mode_off_stays_off() {
    let reset = edited().reset_to_defaults(&Plugins::none());

    assert!(!reset.focus_mode);
    assert!(reset.focus_mode_snapshot.is_none());
}
