//! OpenTelemetry configuration module
//!
//! Provides optional OpenTelemetry integration for distributed tracing and metrics.

#[cfg(feature = "telemetry")]
mod export;
pub mod metrics;

#[cfg(feature = "telemetry")]
pub use export::{start, TelemetryGuard};
#[cfg(feature = "telemetry")]
pub(crate) use export::METER_PROVIDER;

/// Configuration for OpenTelemetry
#[derive(Debug, Clone)]
pub struct TelemetryConfig {
    /// OTLP endpoint URL
    pub endpoint: String,
    /// Service name for traces
    pub service_name: String,
    /// Whether telemetry is enabled
    pub enabled: bool,
}

impl Default for TelemetryConfig {
    fn default() -> Self {
        Self {
            endpoint: "http://localhost:4317".to_string(),
            service_name: "night-amplifier".to_string(),
            enabled: Self::default_enabled(),
        }
    }
}

impl TelemetryConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn default_enabled() -> bool {
        cfg!(debug_assertions)
    }

    pub fn with_endpoint<S: Into<String>>(mut self, endpoint: S) -> Self {
        self.endpoint = endpoint.into();
        self
    }

    pub fn with_service_name<S: Into<String>>(mut self, name: S) -> Self {
        self.service_name = name.into();
        self
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn from_env() -> Self {
        let mut config = Self::default();
        if let Ok(endpoint) = std::env::var("OTEL_EXPORTER_OTLP_ENDPOINT") {
            config.endpoint = endpoint;
        }
        if let Ok(name) = std::env::var("OTEL_SERVICE_NAME") {
            config.service_name = name;
        }
        if let Ok(enabled) = std::env::var("OTEL_ENABLED") {
            config.enabled = enabled.to_lowercase() == "true" || enabled == "1";
        }
        config
    }
}

/// Error type for telemetry initialization
#[derive(Debug, Clone)]
pub enum TelemetryError {
    InitFailed(String),
}

impl std::fmt::Display for TelemetryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TelemetryError::InitFailed(e) => write!(f, "Failed to initialize telemetry: {}", e),
        }
    }
}

impl std::error::Error for TelemetryError {}

pub const fn is_telemetry_available() -> bool {
    cfg!(feature = "telemetry")
}

pub const fn is_telemetry_default_enabled() -> bool {
    cfg!(debug_assertions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_builder() {
        let config = TelemetryConfig::new()
            .with_endpoint("http://localhost:9999")
            .with_service_name("test-service")
            .with_enabled(true);

        assert_eq!(config.endpoint, "http://localhost:9999");
        assert_eq!(config.service_name, "test-service");
        assert!(config.enabled);
    }
}
