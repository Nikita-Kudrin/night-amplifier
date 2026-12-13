use crate::background::BackgroundConfig;
use crate::render::autostretch::AutoStretchConfig;
use crate::render::denoise::DenoiseConfig;
use crate::render::output::{ContrastConfig, DisplayOutput, ShadowFloorRequest};
use crate::plugins::Plugins;
use crate::render::planetary::DaylightBalance;
use crate::render::stretch::SaturationBoostConfig;

/// Which tone a frame gets: the deep-sky stretch solved on its sky, or Planetary's levels read
/// off the target ([`crate::render::planetary`]) with none of the spatial stages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToneProfile {
    #[default]
    DeepSky,
    Planetary,
}

/// Configuration for the unified render pipeline
#[derive(Debug, Clone)]
pub struct RenderPipelineConfig {
    /// The tone profile the stretch fields below serve; Planetary reads none of them.
    pub tone: ToneProfile,
    /// The camera balance a Planetary frame renders through, identity for every other tone.
    /// It travels with the frame: a calibration corrects the balance the frame was rendered
    /// with, which after a Stop is no longer the one saved.
    pub daylight_balance: DaylightBalance,

    /// Whether to neutralise the sky's colour cast (per-channel medians aligned) before
    /// the gradient is removed. Its own switch, not background subtraction's: the cast is
    /// Community's to take, the gradient model is Pro's.
    pub neutralize_background: bool,
    /// Whether to apply background subtraction. Runs only with a licensed background
    /// plugin in `plugins`; without one the stage is skipped.
    pub background_subtraction: bool,
    /// Configuration for background subtraction (if enabled)
    pub background_config: BackgroundConfig,

    /// Whether to apply auto-stretch
    pub auto_stretch: bool,
    /// Configuration for auto-stretch
    pub stretch_config: AutoStretchConfig,

    /// Whether to apply saturation boost
    pub saturation_boost: bool,
    /// Configuration for saturation boost
    pub saturation_config: SaturationBoostConfig,

    /// Whether to apply contrast adjustment
    pub contrast: bool,
    /// Configuration for contrast adjustment
    pub contrast_config: ContrastConfig,

    /// Whether to apply SCNR (Subtractive Chromatic Noise Reduction)
    pub scnr: bool,
    /// Amount of SCNR to apply (0.0 to 1.0)
    pub scnr_amount: f32,

    /// Black floor and dithering applied where the frame becomes 8-bit.
    ///
    /// Unlike every other field this one is not a pipeline *stage* — the fused
    /// streaming encoders apply it in the same traversal that writes the output
    /// bytes, because that is the only place the output pixel coordinate the
    /// dither needs actually exists.
    pub display: DisplayOutput,

    /// How far below the sky black sits, as the observer asked for it. Not yet a
    /// transform — it becomes one once the solver reports where the sky landed
    /// (after this config is built); the resolved curve travels on `StretchResult`.
    /// Applied immediately after contrast, wherever that runs: fused into the scale
    /// LUT when it carries the S-curve, or the encoder's row tail when saturation
    /// boost pushed contrast out of it.
    pub shadow_floor: ShadowFloorRequest,

    /// Spatial denoising, applied at **stream** resolution.
    ///
    /// Not a pipeline stage either, and for the same reason as `display`: the
    /// filters run in the encoders, between the resample and the tone curve.
    /// Denoising the sensor-resolution frame and then discarding three quarters
    /// of it costs 4.5x the memory traffic for no visible benefit, and the
    /// encoders' box downsample has already removed some of the noise by then.
    pub denoise: DenoiseConfig,

    /// The plugins the stages and the encoders run: the process's
    /// [installed](Plugins::installed) set unless the caller (the server) hands its own.
    pub plugins: Plugins,
}

impl Default for RenderPipelineConfig {
    fn default() -> Self {
        Self {
            tone: ToneProfile::DeepSky,
            daylight_balance: DaylightBalance::IDENTITY,
            neutralize_background: false,
            background_subtraction: false,
            background_config: BackgroundConfig::default(),
            auto_stretch: true,
            stretch_config: AutoStretchConfig::default(),
            saturation_boost: false,
            saturation_config: SaturationBoostConfig::default(),
            contrast: true,
            contrast_config: ContrastConfig::default(),
            scnr: false,
            scnr_amount: 1.0,
            display: DisplayOutput::PLAIN,
            shadow_floor: ShadowFloorRequest::NONE,
            denoise: DenoiseConfig::OFF,
            plugins: Plugins::installed(),
        }
    }
}

impl RenderPipelineConfig {
    /// Create a new pipeline config with default settings
    pub fn new() -> Self {
        Self::default()
    }

    /// Enable or disable the sky's colour neutralisation.
    pub fn with_background_neutralization(mut self, enabled: bool) -> Self {
        self.neutralize_background = enabled;
        self
    }

    /// Enable or disable background subtraction
    pub fn with_background_subtraction(mut self, enabled: bool) -> Self {
        self.background_subtraction = enabled;
        self
    }

    /// Set the background subtraction config
    pub fn with_background_config(mut self, config: BackgroundConfig) -> Self {
        self.background_config = config;
        self.background_subtraction = true;
        self
    }

    /// Enable or disable auto-stretch
    pub fn with_auto_stretch(mut self, enabled: bool) -> Self {
        self.auto_stretch = enabled;
        self
    }

    /// Set the auto-stretch config
    pub fn with_stretch_config(mut self, config: AutoStretchConfig) -> Self {
        self.stretch_config = config;
        self.auto_stretch = true;
        self
    }

    /// Enable or disable saturation boost
    pub fn with_saturation_boost(mut self, enabled: bool) -> Self {
        self.saturation_boost = enabled;
        self
    }

    /// Set the saturation boost config (also enables saturation boost)
    pub fn with_saturation_config(mut self, config: SaturationBoostConfig) -> Self {
        self.saturation_config = config;
        self.saturation_boost = config.enabled;
        self
    }

    /// Enable or disable contrast adjustment
    pub fn with_contrast(mut self, enabled: bool) -> Self {
        self.contrast = enabled;
        self
    }

    /// Set the contrast config
    pub fn with_contrast_config(mut self, config: ContrastConfig) -> Self {
        self.contrast_config = config;
        self.contrast = true;
        self
    }

    /// Enable or disable SCNR
    pub fn with_scnr(mut self, enabled: bool) -> Self {
        self.scnr = enabled;
        self
    }

    /// Set the SCNR amount
    pub fn with_scnr_amount(mut self, amount: f32) -> Self {
        self.scnr_amount = amount;
        self.scnr = true;
        self
    }

    /// Set the black floor and dithering used at the 8-bit conversion.
    pub fn with_display(mut self, display: DisplayOutput) -> Self {
        self.display = display;
        self
    }

    /// Set the shadow floor applied after contrast.
    pub fn with_shadow_floor(mut self, floor: ShadowFloorRequest) -> Self {
        self.shadow_floor = floor;
        self
    }

    /// Set the spatial denoising the encoders apply at stream resolution.
    pub fn with_denoise(mut self, denoise: DenoiseConfig) -> Self {
        self.denoise = denoise;
        self
    }

    pub fn with_plugins(mut self, plugins: Plugins) -> Self {
        self.plugins = plugins;
        self
    }

    /// Preset for deep sky imaging (nebulae, galaxies)
    pub fn deep_sky() -> Self {
        Self {
            tone: ToneProfile::DeepSky,
            daylight_balance: DaylightBalance::IDENTITY,
            neutralize_background: true,
            background_subtraction: true,
            background_config: BackgroundConfig::default(),
            auto_stretch: true,
            stretch_config: AutoStretchConfig::default(),
            saturation_boost: true,
            saturation_config: SaturationBoostConfig {
                enabled: true,
                strength: 0.5,
                shadow_peak: 0.15,
                upper_limit: 0.4,
            },
            contrast: true,
            contrast_config: ContrastConfig::default(),
            scnr: true,
            scnr_amount: 1.0,
            display: DisplayOutput::PLAIN,
            shadow_floor: ShadowFloorRequest::NONE,
            denoise: DenoiseConfig::OFF,
            plugins: Plugins::installed(),
        }
    }

    /// Preset for preview mode (fast, less aggressive)
    pub fn preview() -> Self {
        Self {
            tone: ToneProfile::DeepSky,
            daylight_balance: DaylightBalance::IDENTITY,
            neutralize_background: false,
            background_subtraction: false,
            background_config: BackgroundConfig::default(),
            auto_stretch: true,
            stretch_config: AutoStretchConfig::default(),
            saturation_boost: false,
            saturation_config: SaturationBoostConfig::default(),
            contrast: true,
            contrast_config: ContrastConfig::default(),
            scnr: false,
            scnr_amount: 1.0,
            display: DisplayOutput::PLAIN,
            shadow_floor: ShadowFloorRequest::NONE,
            denoise: DenoiseConfig::OFF,
            plugins: Plugins::installed(),
        }
    }
}
