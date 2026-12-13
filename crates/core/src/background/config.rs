use std::sync::Arc;

use super::protection::FieldProtection;
use serde::{Deserialize, Serialize};

/// Algorithm used for background extraction
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[derive(Default)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub enum BackgroundExtractionAlgorithm {
    /// Grid nodes joined by monotone cubic interpolation (fast, stable; the wire name keeps
    /// the bilinear it replaced)
    #[default]
    GridBilinear,
    /// Radial Basis Function with Thin-Plate Splines (high quality, nebula-safe)
    Rbf,
}

impl BackgroundExtractionAlgorithm {
    /// What a session asks for by default: RBF in a build that ships the background plugin,
    /// Grid otherwise. Keyed on the build, not the licence, as
    /// [`crate::stacking::RejectionMethod::best_available`] is; the choice is kept while a
    /// lapsed licence holds the stage off.
    pub fn best_available() -> Self {
        if crate::plugins::Plugins::installed().ships_background() {
            Self::Rbf
        } else {
            Self::GridBilinear
        }
    }
}

impl std::fmt::Display for BackgroundExtractionAlgorithm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::GridBilinear => write!(f, "Grid-based"),
            Self::Rbf => write!(f, "RBF"),
        }
    }
}

/// What the session hands the background plugin for one frame. The model's own tuning
/// (node grid, reference level) is the plugin's: one config for every stretch mode, since
/// the plugin masks the target itself and every mode subtracts the whole gradient.
#[derive(Debug, Clone)]
pub struct BackgroundConfig {
    /// Algorithm to use for background extraction
    pub algorithm: BackgroundExtractionAlgorithm,
    /// Catalog objects in this frame, from the session's plate solve, never fitted as sky.
    pub protection: Option<Arc<FieldProtection>>,
    /// Measure what the grid leaves along the frame's edges. Off for a single sub: its
    /// noise buries a band a stack shows, and it re-estimates every frame.
    pub edge_profiles: bool,
}

impl Default for BackgroundConfig {
    fn default() -> Self {
        Self {
            algorithm: BackgroundExtractionAlgorithm::default(),
            protection: None,
            edge_profiles: true,
        }
    }
}

impl BackgroundConfig {
    /// Set the extraction algorithm
    pub fn with_algorithm(mut self, algorithm: BackgroundExtractionAlgorithm) -> Self {
        self.algorithm = algorithm;
        self
    }

    /// Catalog objects to keep out of the model.
    pub fn with_protection(mut self, protection: Option<Arc<FieldProtection>>) -> Self {
        self.protection = protection;
        self
    }

    /// Whether to measure the edges' profiles on top of the grid.
    pub fn with_edge_profiles(mut self, edge_profiles: bool) -> Self {
        self.edge_profiles = edge_profiles;
        self
    }
}
