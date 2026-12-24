use std::sync::OnceLock;
use std::time::Duration;

use opentelemetry::trace::TracerProvider as _;
use opentelemetry_otlp::{MetricExporter, SpanExporter, WithExportConfig};
use opentelemetry_sdk::metrics::{PeriodicReader, SdkMeterProvider};
use opentelemetry_sdk::trace::{Sampler, SdkTracerProvider, Tracer};
use opentelemetry_sdk::Resource;
use tracing_opentelemetry::OpenTelemetryLayer;

use super::{TelemetryConfig, TelemetryError};

/// What [`metrics`](super::metrics) records through; unset, it records nothing.
pub(crate) static METER_PROVIDER: OnceLock<SdkMeterProvider> = OnceLock::new();

const METRIC_INTERVAL: Duration = Duration::from_secs(10);

/// Sends what is still pending when dropped, and shuts the exporters down.
pub struct TelemetryGuard {
    traces: SdkTracerProvider,
    metrics: SdkMeterProvider,
}

impl Drop for TelemetryGuard {
    fn drop(&mut self) {
        for (what, ended) in [("traces", self.traces.shutdown()), ("metrics", self.metrics.shutdown())] {
            if let Err(e) = ended {
                eprintln!("Error shutting down the export of {what}: {e:?}");
            }
        }
    }
}

/// The layer that feeds the traces, and the guard both exports run under.
pub type Started<S> = (OpenTelemetryLayer<S, Tracer>, TelemetryGuard);

/// Starts exporting traces and metrics alike; `None` when `config` turns telemetry off.
/// One way in for both: the metrics had a start of their own, which nothing called.
pub fn start<S>(config: &TelemetryConfig) -> Result<Option<Started<S>>, TelemetryError>
where
    S: tracing::Subscriber + for<'span> tracing_subscriber::registry::LookupSpan<'span>,
{
    if !config.enabled {
        return Ok(None);
    }
    let failed = |e: opentelemetry_otlp::ExporterBuildError| TelemetryError::InitFailed(e.to_string());
    let resource = Resource::builder().with_service_name(config.service_name.clone()).build();

    let spans = SpanExporter::builder().with_tonic().with_endpoint(&config.endpoint).build().map_err(failed)?;
    let traces = SdkTracerProvider::builder()
        .with_sampler(Sampler::AlwaysOn)
        .with_resource(resource.clone())
        .with_batch_exporter(spans)
        .build();

    let readings = MetricExporter::builder().with_tonic().with_endpoint(&config.endpoint).build().map_err(failed)?;
    let metrics = SdkMeterProvider::builder()
        .with_resource(resource)
        .with_reader(PeriodicReader::builder(readings).with_interval(METRIC_INTERVAL).build())
        .build();
    let _ = METER_PROVIDER.set(metrics.clone());

    let layer = tracing_opentelemetry::layer().with_tracer(traces.tracer(config.service_name.clone()));
    Ok(Some((layer, TelemetryGuard { traces, metrics })))
}
