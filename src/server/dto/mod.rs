//! Data Transfer Objects (DTOs) for REST API
//!
//! This module contains request and response types used by the REST API handlers.

mod indi;
mod install;
mod mount;
mod push_to;

pub use crate::session::events::{CameraInfoResponse, CameraListEntry, CaptureStateDto, SensorModeDto};
pub use crate::session::services::UpdateSettingsRequest;

pub use indi::*;
pub use install::*;
pub use mount::*;
pub use push_to::*;

use serde::{Deserialize, Serialize};

use crate::session::state::{CameraRole, CaptureSettings, CaptureState, SessionStats};

// ============================================================================
// Response types
// ============================================================================

/// Standard API response wrapper
#[derive(Debug, Serialize)]
pub struct ApiResponse<T: Serialize> {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// What `GET /api/capabilities` answers: which plugins answer now, licence included.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct CapabilitiesResponse {
    pub has_pro: bool,
    pub deep_sky: DeepSkyCapabilities,
    pub planetary: PlanetaryCapabilities,
    pub push_to: PushToCapabilities,
    pub comet: CometCapabilities,
    pub debug_logging: bool,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct DeepSkyCapabilities {
    pub advanced_rejection: bool,
    /// Background removal, both algorithms; locked without it, as the boost is.
    pub background_subtraction: bool,
    pub saturation_boost: bool,
    /// The spatial denoisers and every control over them — Denoise, Background Grain,
    /// Structure strength, Detail. Without them the Noise Reduction section is locked
    /// and the render is the plain one.
    pub denoise: bool,
    /// The AI denoiser behind the "AI denoising" switch; locked without it.
    pub ai_denoise: bool,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct PlanetaryCapabilities {
    pub advanced_stacking: bool,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct PushToCapabilities {
    pub astap_solver: bool,
    /// A telescope mount can be connected, and a target is then a GoTo.
    pub goto: bool,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct CometCapabilities {
    pub pro_stacking: bool,
}

impl<T: Serialize> ApiResponse<T> {
    pub fn ok(data: T) -> axum::Json<Self> {
        axum::Json(Self {
            success: true,
            data: Some(data),
            error: None,
        })
    }
}

impl ApiResponse<()> {
    pub fn err<T: Serialize>(message: impl Into<String>) -> axum::Json<ApiResponse<T>> {
        axum::Json(ApiResponse {
            success: false,
            data: None,
            error: Some(message.into()),
        })
    }
}

/// Capture status response
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct CaptureStatusResponse {
    pub state: CaptureStateDto,
    pub frame_count: u64,
    pub stacked_count: u64,
    pub rejected_count: u64,
    /// Frames the pipeline's back-pressure dropped, out of `delivered_count`.
    pub dropped_count: u64,
    pub delivered_count: u64,
    /// Why the most recently rejected frame was kept out of the stack.
    pub last_rejection_reason: Option<String>,
    pub started_at: Option<u64>,
    pub exposure_us: u64,
    pub gain: i32,
}

impl CaptureStatusResponse {
    /// `exposure_us` and `gain` are the imaging camera's settings.
    pub fn new(state: CaptureState, stats: &SessionStats, settings: &CaptureSettings) -> Self {
        let counts = stats.counts();
        Self {
            state: state.into(),
            frame_count: counts.frames,
            stacked_count: counts.stacked,
            rejected_count: counts.rejected,
            dropped_count: counts.dropped,
            delivered_count: counts.delivered,
            last_rejection_reason: stats.last_rejection_reason(),
            started_at: stats.started_at(),
            exposure_us: settings.exposure_us,
            gain: settings.gain,
        }
    }
}

/// What `GET`/`POST /api/settings` answer: every setting, in `settings.json`'s shape.
///
/// Except the Focus/Finder snapshot: it is the server's record of what to restore, and a
/// client that could read it would be tempted to write it.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct SettingsResponse {
    #[serde(flatten)]
    pub settings: CaptureSettings,
}

impl From<&CaptureSettings> for SettingsResponse {
    fn from(settings: &CaptureSettings) -> Self {
        Self {
            settings: CaptureSettings {
                focus_mode_snapshot: None,
                ..settings.clone()
            },
        }
    }
}

/// Body of `POST /api/cameras/{id}/connect`.
///
/// Absent (or an empty body) means the imaging camera, so a client that has never heard
/// of roles keeps working.
#[derive(Debug, Default, Deserialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct ConnectCameraRequest {
    #[serde(default)]
    pub role: Option<CameraRole>,
}

/// Body and answer of `PUT /api/view/camera`: the camera the viewer pages show.
#[derive(Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct ViewedCameraBody {
    pub camera: CameraRole,
}

/// Body of `POST /api/cameras/{id}/disconnect`. Absent means an ordinary Disconnect.
#[derive(Debug, Default, Deserialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct DisconnectCameraRequest {
    /// Close at once instead of warming a cooled camera up first.
    #[serde(default)]
    pub skip_warmup: bool,
}

/// Answer to a Disconnect.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct DisconnectResponse {
    pub message: String,
    pub camera_id: String,
    /// The camera is warming up and disconnects on its own once warm.
    pub warming_up: bool,
    /// Seconds until a warm-up is cut short, at the latest.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warmup_remaining_s: Option<u64>,
}

/// Simple message response
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct MessageResponse {
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera_id: Option<String>,
}

/// Simulated camera configuration response
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct SimulatorConfigResponse {
    pub configured: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub was_added: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

// ============================================================================
// Request types
// ============================================================================

/// Body of `POST /api/capture/start`.
///
/// `role` says which camera the button was pressed for, mirroring
/// [`ConnectCameraRequest`]: the panel edits whichever camera is selected in the list,
/// so Start has to address the same one. Absent means the imaging camera, so a client
/// that has never heard of roles keeps working.
#[derive(Debug, Deserialize, Default)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct StartCaptureRequest {
    #[serde(default)]
    pub camera_id: Option<String>,
    #[serde(default)]
    pub role: Option<CameraRole>,
}

/// Body of `POST /api/capture/stop`. See [`StartCaptureRequest`] for `role`.
#[derive(Debug, Deserialize, Default)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct StopCaptureRequest {
    #[serde(default)]
    pub role: Option<CameraRole>,
}

/// Configure simulated camera request
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct ConfigureSimulatorRequest {
    /// Path to directory containing image files
    pub directory: String,
}

/// Body of `POST /api/about/license`.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct UpdateLicenseRequest {
    pub token: String,
}

/// The build's version and core licence, which the EULA gate and About both show.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct CoreLicense {
    pub version: String,
    /// The core licence's name, shown on About's folded section and as the EULA's heading.
    pub core_title: String,
    pub core_license: String,
}

/// What `GET /api/about/software-licenses` answers: the EULA gate's texts.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct SoftwareLicensesResponse {
    #[serde(flatten)]
    pub core: CoreLicense,
    /// The whole notice as generated.
    pub third_party_licenses: String,
}

/// What `GET /api/about/credits` answers: About's Credits & Legal tab, the notice by component
/// and not whole, since both forms in one answer doubled it (Pro's to ~660 KB of JSON).
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct CreditsResponse {
    #[serde(flatten)]
    pub core: CoreLicense,
    /// The cards with their licence texts, the rest by section.
    #[serde(flatten)]
    pub third_party: crate::notice::ThirdParty,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::DualSamplingMode;
    use crate::planetary::AlignmentRoi;

    #[test]
    fn test_settings_response_from_capture_settings() {
        let settings = CaptureSettings {
            exposure_us: 2_000_000,
            gain: 100,
            ..Default::default()
        };

        let response = SettingsResponse::from(&settings);
        assert_eq!(response.settings.exposure_us, 2_000_000);
        assert_eq!(response.settings.gain, 100);
    }

    /// The keys the frontend reads, pinned: the answer is `CaptureSettings` serialised,
    /// so a serde attribute added for `settings.json` would otherwise change it unseen.
    /// Optional values and empty maps are left out rather than sent as `null`.
    #[test]
    fn the_settings_answer_keeps_its_wire_shape() {
        const ALWAYS: &[&str] = &[
            "auto_crop", "auto_reconnect", "auto_resume_capture", "auto_stretch", "auto_stretch_intensity",
            "background_extraction_algorithm", "background_neutralization", "background_subtraction", "bin",
            "cooler_enabled", "cooler_fast_mode", "daylight_balance", "daylight_balance_source", "denoise", "dew_heater_enabled",
            "dew_heater_power", "eula_accepted", "exposure_us", "eyepiece", "focus_mode",
            "force_focus_image_now", "gain", "guide_camera", "indi_server_host", "indi_server_mode",
            "indi_server_port", "mount", "offset", "planetary_auto_tracking",
            "planetary_multi_point_alignment", "preview_resolution", "raw_frame_saving",
            "rejection_method", "rejection_sigma", "saturation_boost",
            "saturation_boost_strength", "save_stacked_image", "sensor_correction",
            "show_focus_image", "simulated_preload_images", "stacking", "stacking_type",
            "streaming_resolution", "stretch_aggressiveness", "telescope",
            "use_simulated_camera", "wanderer_mode", "weighting_preset",
        ];
        const WHEN_SET: &[&str] = &[
            "camera_profiles", "camera_telescope_profiles", "comet_roi", "last_camera_name",
            "planetary_roi", "sensor_mode_override", "target_temp_c",
        ];
        let keys = |settings: &CaptureSettings| -> Vec<String> {
            let value = serde_json::to_value(SettingsResponse::from(settings)).unwrap();
            let mut keys: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
            keys.sort();
            keys
        };

        assert_eq!(keys(&CaptureSettings::default()), ALWAYS);

        let roi = AlignmentRoi { x: 1, y: 2, width: 30, height: 40 };
        let mut everything = CaptureSettings {
            comet_roi: Some(roi),
            planetary_roi: Some(roi),
            last_camera_name: Some("Ares-C PRO".into()),
            target_temp_c: Some(-10.0),
            sensor_mode_override: Some(DualSamplingMode::Normal),
            ..Default::default()
        };
        everything.camera_telescope_profiles.insert("Ares-C PRO".into(), Default::default());
        everything.camera_profiles.insert("PlayerOne/Ares-C PRO".into(), Default::default());
        crate::session::state::focus_mode::set(&mut everything, true, &crate::plugins::Plugins::none());

        let mut expected: Vec<&str> = ALWAYS.iter().chain(WHEN_SET).copied().collect();
        expected.sort();
        assert_eq!(keys(&everything), expected, "and never the Focus/Finder snapshot");
        assert!(everything.focus_mode_snapshot.is_some(), "the snapshot was there to leak");
    }

    /// The counters as the stats hold them, and the exposure and gain the imaging camera
    /// is set to — the answer once carried a default 1 s and gain 0 nothing ever updated.
    #[test]
    fn the_capture_status_reports_the_counters_and_the_cameras_settings() {
        let stats = SessionStats::default();
        for stacked in [true, true, false] {
            stats.frame_captured(stacked, true);
            stats.frame_delivered();
        }
        stats.frame_dropped();
        stats.record_rejection("trailed stars");
        let settings = CaptureSettings {
            exposure_us: 30_000_000,
            gain: 120,
            ..CaptureSettings::default()
        };

        let response = CaptureStatusResponse::new(CaptureState::Capturing, &stats, &settings);
        assert_eq!(response.state, CaptureStateDto::Capturing);
        assert_eq!((response.frame_count, response.stacked_count, response.rejected_count), (3, 2, 1));
        assert_eq!((response.exposure_us, response.gain), (30_000_000, 120));
        assert_eq!((response.dropped_count, response.delivered_count), (1, 3));
        assert_eq!(response.last_rejection_reason.as_deref(), Some("trailed stars"));
    }
}
