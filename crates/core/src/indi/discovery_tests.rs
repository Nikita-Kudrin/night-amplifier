//! Candidate order, choice and the bounded concurrent run, against local fake servers.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::indi::testing::{FakeIndiServer, FakeReply};

fn limits() -> ProbeLimits {
    ProbeLimits {
        connect: Duration::from_millis(500),
        reply_window: Duration::from_millis(400),
        quiet_after_proof: Duration::from_millis(100),
        byte_cap: 64 * 1024,
    }
}

fn local(port: u16, source: CandidateSource) -> Candidate {
    Candidate { host: "127.0.0.1".into(), port, source }
}

fn sources(candidates: &[Candidate]) -> Vec<(&str, u16, CandidateSource)> {
    candidates.iter().map(|c| (c.host.as_str(), c.port, c.source)).collect()
}

fn verified(cameras: usize) -> ProbeOutcome {
    ProbeOutcome::Verified { devices: vec!["Device".into()], cameras, telescopes: 0 }
}

fn found(source: CandidateSource, outcome: ProbeOutcome) -> Detected {
    Detected { candidate: Candidate { host: format!("{source:?}"), port: INDI_PORT, source }, outcome }
}

#[test]
fn candidates_come_saved_then_localhost_then_well_known_then_network() {
    use CandidateSource::*;
    let all = candidates(Some(("indi.lan", 7700)), &default_candidates(), &[Ipv4Addr::new(10, 0, 0, 9)]);
    assert_eq!(
        sources(&all),
        [
            ("indi.lan", 7700, Saved),
            ("127.0.0.1", INDI_PORT, Localhost),
            ("stellarmate.local", INDI_PORT, WellKnownHost),
            ("astroberry.local", INDI_PORT, WellKnownHost),
            ("astroarch.local", INDI_PORT, WellKnownHost),
            ("raspberrypi.local", INDI_PORT, WellKnownHost),
            ("10.0.0.9", INDI_PORT, Network),
        ]
    );
}

#[test]
fn a_saved_server_that_is_a_default_candidate_is_asked_once_as_saved() {
    let all = candidates(Some(("StellarMate.local", INDI_PORT)), &default_candidates(), &[]);
    assert_eq!(all.iter().filter(|c| c.host.eq_ignore_ascii_case("stellarmate.local")).count(), 1);
    assert_eq!(all[0].source, CandidateSource::Saved);

    let all = candidates(Some(("127.0.0.1", INDI_PORT)), &default_candidates(), &[]);
    assert_eq!((all[0].source, all[1].host.as_str()), (CandidateSource::Saved, "stellarmate.local"));
}

#[test]
fn an_empty_saved_host_and_no_scan_add_nothing() {
    let all = candidates(Some(("  ", INDI_PORT)), &default_candidates(), &[]);
    assert_eq!(all.len(), 1 + WELL_KNOWN_HOSTS.len());
    assert!(all.iter().all(|c| c.source != CandidateSource::Saved && c.source != CandidateSource::Network));
}

#[test]
fn a_subnet_scan_skips_the_network_broadcast_and_own_address() {
    let hosts = subnet_hosts(Ipv4Addr::new(192, 168, 1, 7));
    assert_eq!(hosts.len(), 253);
    for skipped in [0, 7, 255] {
        assert!(!hosts.contains(&Ipv4Addr::new(192, 168, 1, skipped)), "{skipped}");
    }
    assert!(hosts.contains(&Ipv4Addr::new(192, 168, 1, 1)) && hosts.contains(&Ipv4Addr::new(192, 168, 1, 254)));
    assert!(subnet_hosts(Ipv4Addr::LOCALHOST).is_empty());
    assert!(subnet_hosts(Ipv4Addr::new(169, 254, 3, 4)).is_empty());
}

#[test]
fn choose_takes_only_verified_servers_preferring_cameras_then_priority() {
    use CandidateSource::*;
    let cases: [(Vec<Detected>, Option<CandidateSource>); 5] = [
        (vec![], None),
        (vec![found(Saved, ProbeOutcome::Unverified)], None),
        (vec![found(Localhost, verified(0)), found(WellKnownHost, verified(1))], Some(WellKnownHost)),
        (vec![found(Saved, verified(1)), found(Localhost, verified(2))], Some(Saved)),
        (vec![found(Saved, ProbeOutcome::Unverified), found(Network, verified(0))], Some(Network)),
    ];
    for (detected, expected) in cases {
        assert_eq!(choose(&detected).map(|d| d.candidate.source), expected, "{detected:?}");
    }
}

/// The saved server is the observer's: a mount elsewhere must not take them to another
/// machine at the next start, least of all in Community, which has no use for one.
#[test]
fn a_telescope_elsewhere_does_not_outrank_the_saved_server() {
    let with = |cameras, telescopes| ProbeOutcome::Verified { devices: vec!["Device".into()], cameras, telescopes };
    let chosen = |saved, other| {
        let detected = [found(CandidateSource::Saved, saved), found(CandidateSource::WellKnownHost, other)];
        choose(&detected).map(|d| d.candidate.source)
    };
    assert_eq!(chosen(with(1, 0), with(1, 1)), Some(CandidateSource::Saved));
    assert_eq!(chosen(with(0, 0), with(0, 1)), Some(CandidateSource::Saved));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn candidates_are_probed_concurrently() {
    let delay = Duration::from_millis(600);
    let mut servers = Vec::new();
    for _ in 0..3 {
        servers.push(FakeIndiServer::start_delayed(FakeReply::Drivers(vec![("CCD", 22)]), delay).await);
    }
    let all = servers.iter().map(|s| local(s.port, CandidateSource::Network)).collect();
    let started = Instant::now();
    let report = detect(all, ProbeLimits { reply_window: Duration::from_secs(2), ..limits() }, Duration::from_secs(5)).await;
    assert_eq!(report.detected.len(), 3, "{report:?}");
    assert!(!report.timed_out);
    assert!(started.elapsed() < delay * 2, "probed one after another: {:?}", started.elapsed());
}

#[tokio::test]
async fn the_deadline_keeps_what_was_already_verified() {
    let fast = FakeIndiServer::start(FakeReply::Drivers(vec![("CCD", 22)])).await;
    let silent = FakeIndiServer::start(FakeReply::Silent).await;
    let all = vec![local(silent.port, CandidateSource::Saved), local(fast.port, CandidateSource::Localhost)];
    let slow_window = ProbeLimits { reply_window: Duration::from_secs(5), ..limits() };
    let started = Instant::now();
    let report = detect(all, slow_window, Duration::from_millis(500)).await;
    assert!(report.timed_out);
    assert_eq!(report.detected.len(), 1, "{report:?}");
    assert_eq!(report.detected[0].candidate.port, fast.port);
    assert!(started.elapsed() < Duration::from_millis(700), "{:?}", started.elapsed());
}

#[tokio::test]
async fn two_names_of_one_server_are_listed_once_under_the_higher_priority() {
    let server = FakeIndiServer::start(FakeReply::Drivers(vec![("CCD", 22)])).await;
    let all = vec![
        local(server.port, CandidateSource::Saved),
        Candidate { host: "localhost".into(), port: server.port, source: CandidateSource::WellKnownHost },
    ];
    let report = detect(all, limits(), Duration::from_secs(3)).await;
    assert_eq!(report.detected.len(), 1, "{report:?}");
    assert_eq!(report.detected[0].candidate.source, CandidateSource::Saved);
}

#[tokio::test]
async fn servers_that_are_not_indi_or_unreachable_are_not_listed() {
    let http = FakeIndiServer::start(FakeReply::Raw("HTTP/1.1 400 Bad Request\r\n\r\n".into())).await;
    let silent = FakeIndiServer::start(FakeReply::Silent).await;
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let all = vec![
        local(http.port, CandidateSource::Saved),
        local(closed, CandidateSource::Localhost),
        local(silent.port, CandidateSource::Network),
    ];
    let report = detect(all, limits(), Duration::from_secs(3)).await;
    let listed: Vec<_> = report.detected.iter().map(|d| (d.candidate.port, d.outcome.clone())).collect();
    assert_eq!(listed, [(silent.port, ProbeOutcome::Unverified)]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_scan_asks_at_most_its_concurrency_at_once() {
    let (asking, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let hosts = subnet_hosts(Ipv4Addr::new(10, 1, 2, 3));
    let open = |ip: Ipv4Addr| {
        let (asking, most) = (Arc::clone(&asking), Arc::clone(&most));
        async move {
            let now = asking.fetch_add(1, Ordering::SeqCst) + 1;
            most.fetch_max(now, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(5)).await;
            asking.fetch_sub(1, Ordering::SeqCst);
            ip.octets()[3].is_multiple_of(50)
        }
    };
    let found = scan_hosts(hosts, 8, open).await;
    assert_eq!(found, [50, 100, 150, 200, 250].map(|d| Ipv4Addr::new(10, 1, 2, d)));
    assert_eq!(most.load(Ordering::SeqCst), 8);
}
