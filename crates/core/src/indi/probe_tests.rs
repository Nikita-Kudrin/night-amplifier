//! `probe` against scripted servers on real local sockets.

use std::time::Duration;

use tokio::time::Instant;

use super::*;
use crate::indi::testing::{FakeIndiServer, FakeReply};

const WINDOW: Duration = Duration::from_millis(400);

fn limits() -> ProbeLimits {
    ProbeLimits {
        connect: Duration::from_millis(500),
        reply_window: WINDOW,
        quiet_after_proof: Duration::from_millis(100),
        byte_cap: 64 * 1024,
    }
}

async fn probe_reply(reply: FakeReply) -> (ProbeOutcome, Duration) {
    let server = FakeIndiServer::start(reply).await;
    let started = Instant::now();
    let result = probe("127.0.0.1", server.port, limits()).await;
    (result.outcome, started.elapsed())
}

fn raw(xml: &str) -> FakeReply {
    FakeReply::Raw(xml.to_string())
}

#[tokio::test]
async fn a_libindi_reply_is_verified_with_its_devices_and_cameras() {
    let server = FakeIndiServer::start(FakeReply::Drivers(vec![("Telescope Simulator", 5), ("CCD Simulator", 22)])).await;
    let result = probe("127.0.0.1", server.port, limits()).await;
    assert_eq!(
        result.outcome,
        ProbeOutcome::Verified { devices: vec!["CCD Simulator".into(), "Telescope Simulator".into()], cameras: 1, telescopes: 1 }
    );
    assert_eq!(result.peer.map(|p| p.port()), Some(server.port));
}

#[tokio::test]
async fn driver_info_alone_is_proof() {
    let xml = r#"<defTextVector device="Focuser" name="DRIVER_INFO" state="Idle"><defText name="DRIVER_INTERFACE">8</defText></defTextVector>"#;
    let (outcome, _) = probe_reply(raw(xml)).await;
    assert_eq!(outcome, ProbeOutcome::Verified { devices: vec!["Focuser".into()], cameras: 0, telescopes: 0 });
}

#[tokio::test]
async fn connection_alone_is_proof() {
    let xml = r#"<defSwitchVector device="Mount" name="CONNECTION" state="Idle" rule="OneOfMany"><defSwitch name="CONNECT">Off</defSwitch></defSwitchVector>"#;
    let (outcome, _) = probe_reply(raw(xml)).await;
    assert!(outcome.is_verified(), "{outcome:?}");
}

/// INDI-shaped, but no driver identity: nothing a libindi driver always defines.
#[tokio::test]
async fn def_vectors_without_connection_or_driver_info_are_unverified() {
    let xml = r#"<defNumberVector device="CCD" name="CCD_EXPOSURE" state="Idle"><defNumber name="CCD_EXPOSURE_VALUE" min="0" max="3600" step="1">1</defNumber></defNumberVector>"#;
    let (outcome, _) = probe_reply(raw(xml)).await;
    assert_eq!(outcome, ProbeOutcome::Unverified);
}

#[tokio::test]
async fn a_silent_server_is_unverified_after_the_reply_window() {
    let (outcome, elapsed) = probe_reply(FakeReply::Silent).await;
    assert_eq!(outcome, ProbeOutcome::Unverified);
    assert!(elapsed >= WINDOW && elapsed < WINDOW + Duration::from_millis(300), "{elapsed:?}");
}

#[tokio::test]
async fn an_http_server_is_not_indi_before_the_window_ends() {
    let (outcome, elapsed) = probe_reply(raw("HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n")).await;
    assert_eq!(outcome, ProbeOutcome::NotIndi);
    assert!(elapsed < WINDOW / 2, "{elapsed:?}");
}

#[tokio::test]
async fn an_ssh_banner_is_not_indi_before_the_window_ends() {
    let (outcome, elapsed) = probe_reply(FakeReply::Banner("SSH-2.0-OpenSSH_9.6\r\n")).await;
    assert_eq!(outcome, ProbeOutcome::NotIndi);
    assert!(elapsed < WINDOW / 2, "{elapsed:?}");
}

#[tokio::test]
async fn well_formed_xml_that_is_not_indi_is_not_indi() {
    let (outcome, _) = probe_reply(raw("<html><body>Router login</body></html>")).await;
    assert_eq!(outcome, ProbeOutcome::NotIndi);
}

#[tokio::test]
async fn an_endless_stream_stops_at_the_byte_cap() {
    let (outcome, elapsed) = probe_reply(FakeReply::Endless).await;
    assert_eq!(outcome, ProbeOutcome::NotIndi);
    assert!(elapsed < WINDOW, "read past the cap until the window: {elapsed:?}");
}

#[tokio::test]
async fn a_closed_port_is_unreachable_at_once() {
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let started = Instant::now();
    let result = probe("127.0.0.1", port, limits()).await;
    assert_eq!(result, ProbeResult { outcome: ProbeOutcome::Unreachable, peer: None });
    assert!(started.elapsed() < Duration::from_millis(300), "{:?}", started.elapsed());
}

/// `.invalid` never resolves (RFC 6761); the connect timeout bounds a slow resolver.
#[tokio::test]
async fn an_unresolvable_host_is_unreachable() {
    let started = Instant::now();
    let result = probe("indi.invalid", 7624, limits()).await;
    assert_eq!(result.outcome, ProbeOutcome::Unreachable);
    assert!(started.elapsed() < Duration::from_millis(800), "{:?}", started.elapsed());
}

/// The server keeps the socket open as indiserver does; the probe leaves once it went quiet.
#[tokio::test]
async fn the_probe_stops_shortly_after_the_last_definition() {
    let server = FakeIndiServer::start(FakeReply::Drivers(vec![("CCD Simulator", 22)])).await;
    let started = Instant::now();
    let long_window = ProbeLimits { reply_window: Duration::from_secs(5), ..limits() };
    let result = probe("127.0.0.1", server.port, long_window).await;
    assert!(result.outcome.is_verified(), "{:?}", result.outcome);
    assert!(started.elapsed() < Duration::from_secs(1), "{:?}", started.elapsed());
}
