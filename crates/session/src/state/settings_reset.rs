//! "Reset settings": what the Settings tab edits goes back to its default, the rest stays.
//!
//! The list is a destructuring with no `..`, so a new `CaptureSettings` field does not
//! compile until it is classified here. Kept is anything outside the Settings tab (the
//! capture panel, Equipment, the EULA) and the observer's per-camera record: cooler, dew
//! heater and binning are hardware a reset mid-night must not switch off, and the
//! Moon-measured daylight balance cannot be measured again on demand. The simulated
//! cameras live in the camera registry, not here, so a reset never reaches them.

use night_amplifier_core::plugins::Plugins;
use night_amplifier_core::render::denoise::DenoiseSettings;

use super::{focus_mode, CaptureSettings};

impl CaptureSettings {
    /// These settings with every Settings-tab value at its default. Focus/Finder mode stays
    /// as it was; if on, it is entered again over the defaults, which are then what leaving
    /// it restores.
    pub fn reset_to_defaults(&self, plugins: &Plugins) -> Self {
        let CaptureSettings {
            // Capture panel
            exposure_us,
            gain,
            offset,
            stacking,
            wanderer_mode,
            stacking_type,
            stretch_aggressiveness,
            auto_stretch,
            focus_mode,
            // Camera hardware, live and remembered per camera
            bin,
            cooler_enabled,
            target_temp_c,
            cooler_fast_mode,
            sensor_mode_override,
            dew_heater_enabled,
            dew_heater_power,
            daylight_balance,
            daylight_balance_source,
            guide_camera,
            camera_profiles,
            last_camera_name,
            // Equipment, targets and connections
            telescope,
            camera_telescope_profiles,
            comet_roi,
            planetary_roi,
            use_simulated_camera,
            indi_server_mode,
            indi_server_host,
            indi_server_port,
            mount,
            eula_accepted,
            // Reset, except the AI compute unit the observer picked for their hardware
            denoise,
            sensor_correction: _,
            preview_resolution: _,
            streaming_resolution: _,
            auto_stretch_intensity: _,
            background_subtraction: _,
            background_extraction_algorithm: _,
            background_neutralization: _,
            saturation_boost: _,
            saturation_boost_strength: _,
            raw_frame_saving: _,
            save_stacked_image: _,
            auto_reconnect: _,
            auto_resume_capture: _,
            eyepiece: _,
            weighting_preset: _,
            rejection_method: _,
            rejection_sigma: _,
            auto_crop: _,
            planetary_auto_tracking: _,
            planetary_multi_point_alignment: _,
            simulated_preload_images: _,
            show_focus_image: _,
            force_focus_image_now: _,
            focus_mode_snapshot: _,
        } = self.clone();

        let defaults = CaptureSettings::default();
        let mut reset = CaptureSettings {
            exposure_us,
            gain,
            offset,
            stacking,
            wanderer_mode,
            stacking_type,
            stretch_aggressiveness,
            auto_stretch,
            bin,
            cooler_enabled,
            target_temp_c,
            cooler_fast_mode,
            sensor_mode_override,
            dew_heater_enabled,
            dew_heater_power,
            daylight_balance,
            daylight_balance_source,
            guide_camera,
            camera_profiles,
            last_camera_name,
            telescope,
            camera_telescope_profiles,
            comet_roi,
            planetary_roi,
            use_simulated_camera,
            indi_server_mode,
            indi_server_host,
            indi_server_port,
            mount,
            eula_accepted,
            denoise: DenoiseSettings {
                ai_compute: denoise.ai_compute,
                ..defaults.denoise.clone()
            },
            // The default is what the build ships, licence aside. A reset is not a request
            // the Pro check saw, so a lapsed licence must not get the stage back on through
            // it (as `FocusModeSnapshot::restore_into` holds for leaving the mode).
            background_subtraction: defaults.background_subtraction && plugins.background().is_some(),
            saturation_boost: defaults.saturation_boost && plugins.saturation().is_some(),
            ..defaults
        };
        focus_mode::set(&mut reset, focus_mode, plugins);
        reset.sanitized()
    }
}

#[cfg(test)]
#[path = "settings_reset_tests.rs"]
mod tests;
