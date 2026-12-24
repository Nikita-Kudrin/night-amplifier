//! ASTAP and OpenNGC catalog installation DTOs

use serde::Deserialize;

/// ASTAP installation request
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct AstapInstallRequest {
    /// Which databases to install (D80, G05, W08)
    #[serde(default)]
    pub database_types: Vec<String>,
}

impl AstapInstallRequest {
    /// The databases asked for: the general-purpose one when none is named.
    pub fn into_database_types(self) -> Vec<String> {
        if self.database_types.is_empty() {
            return vec!["D80".to_string()];
        }
        self.database_types
    }
}

/// Catalog installation request
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct CatalogInstallRequest {
    /// Whether to also download the HYG star database (~15MB compressed)
    #[serde(default)]
    pub include_stars: bool,
}
