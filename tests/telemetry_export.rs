//! Telemetry as `--telemetry` starts it: through [`init_logging`], against a local collector.
#![cfg(feature = "telemetry")]

use std::io::Read;
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::Duration;

use night_amplifier::logging::{init_logging, LogConfig};
use night_amplifier::telemetry::{metrics, TelemetryConfig};

/// The first bytes of every connection made to a port of ours. Each is then closed: an export
/// that reaches the collector is all this asks, and one left unanswered waits 10 s.
fn collector() -> (String, mpsc::Receiver<Vec<u8>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut preface = vec![0; 14];
            if stream.read_exact(&mut preface).is_ok() && tx.send(preface).is_err() {
                return;
            }
        }
    });
    (endpoint, rx)
}

/// Only a metric is recorded, no span, so whatever arrives is the metric's export: the
/// traces were set up and the meter was not, and every histogram and gauge went nowhere.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_recorded_metric_is_exported() {
    let (endpoint, exports) = collector();
    let config = LogConfig { console_output: false, file_output: false, ..LogConfig::default() }
        .with_telemetry(Some(TelemetryConfig::new().with_endpoint(endpoint).with_enabled(true)));
    let guard = init_logging(config).expect("the only subscriber of this process");

    metrics::record_frame_published();
    // The guard's drop flushes what is pending, as at the end of `app::run`.
    tokio::task::spawn_blocking(move || drop(guard)).await.unwrap();

    let first = exports.recv_timeout(Duration::from_secs(5)).expect("no metric reached the collector");
    assert_eq!(first, b"PRI * HTTP/2.0", "gRPC, as OTLP is sent");
}
