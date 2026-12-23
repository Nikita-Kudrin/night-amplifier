//! Finding INDI servers: the saved one, this machine, the hostnames astro Pi images ship
//! with and, only when asked, every host of the local /24.
//!
//! indiserver announces itself nowhere (no mDNS service type), so finding one means asking
//! likely addresses. Every candidate is probed at once and the whole run is bounded; what
//! was proven before the deadline is kept. Only a [`ProbeOutcome::Verified`] server is ever
//! chosen.

use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::time::Duration;

use tokio::task::JoinSet;
use tokio::time::Instant;

use crate::indi::probe::{probe, ProbeLimits, ProbeOutcome};

pub const INDI_PORT: u16 = 7624;

/// The hostnames StellarMate, Astroberry, AstroArch and Raspberry Pi OS boot with.
pub const WELL_KNOWN_HOSTS: [&str; 4] =
    ["stellarmate.local", "astroberry.local", "astroarch.local", "raspberrypi.local"];

/// Where a candidate came from, in priority order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CandidateSource {
    Saved,
    Localhost,
    WellKnownHost,
    Network,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub host: String,
    pub port: u16,
    pub source: CandidateSource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detected {
    pub candidate: Candidate,
    pub outcome: ProbeOutcome,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DetectionReport {
    /// Verified and unverified servers, in candidate priority order.
    pub detected: Vec<Detected>,
    /// The deadline ended the run with probes still in flight.
    pub timed_out: bool,
}

/// The subnet scan's pace: 253 hosts at 64 at a time is four rounds of `connect_timeout`.
#[derive(Debug, Clone, Copy)]
pub struct Scan {
    pub connect_timeout: Duration,
    pub concurrency: usize,
}

impl Default for Scan {
    fn default() -> Self {
        Self { connect_timeout: Duration::from_millis(300), concurrency: 64 }
    }
}

/// This machine, then the well-known hostnames: what is asked besides the saved server.
pub fn default_candidates() -> Vec<Candidate> {
    let localhost = Candidate { host: "127.0.0.1".into(), port: INDI_PORT, source: CandidateSource::Localhost };
    let well_known = WELL_KNOWN_HOSTS
        .map(|host| Candidate { host: host.into(), port: INDI_PORT, source: CandidateSource::WellKnownHost });
    std::iter::once(localhost).chain(well_known).collect()
}

/// Saved first (so two servers never swap on each start), then `defaults`, then scanned
/// hosts. One `host:port` is asked once.
pub fn candidates(saved: Option<(&str, u16)>, defaults: &[Candidate], network: &[Ipv4Addr]) -> Vec<Candidate> {
    let saved = saved
        .filter(|(host, _)| !host.trim().is_empty())
        .map(|(host, port)| Candidate { host: host.trim().into(), port, source: CandidateSource::Saved });
    let scanned = network
        .iter()
        .map(|ip| Candidate { host: ip.to_string(), port: INDI_PORT, source: CandidateSource::Network });
    let mut unique: Vec<Candidate> = Vec::new();
    for candidate in saved.into_iter().chain(defaults.iter().cloned()).chain(scanned) {
        if !unique.iter().any(|c| c.port == candidate.port && c.host.eq_ignore_ascii_case(&candidate.host)) {
            unique.push(candidate);
        }
    }
    unique
}

/// Probes every candidate at once. At `deadline` the probes still running are dropped and
/// the run reports what it had. Two names reaching one address are listed once, under the
/// higher-priority name.
pub async fn detect(candidates: Vec<Candidate>, limits: ProbeLimits, deadline: Duration) -> DetectionReport {
    let mut probes = JoinSet::new();
    for (order, candidate) in candidates.into_iter().enumerate() {
        probes.spawn(async move {
            let result = probe(&candidate.host, candidate.port, limits).await;
            (order, candidate, result)
        });
    }
    let mut finished = Vec::new();
    let timed_out = tokio::time::timeout(deadline, async {
        while let Some(joined) = probes.join_next().await {
            finished.extend(joined.ok());
        }
    })
    .await
    .is_err();
    probes.abort_all();

    finished.sort_by_key(|(order, ..)| *order);
    let mut seen: Vec<SocketAddr> = Vec::new();
    let mut detected = Vec::new();
    for (_, candidate, result) in finished {
        if !matches!(result.outcome, ProbeOutcome::Verified { .. } | ProbeOutcome::Unverified) {
            continue;
        }
        if let Some(peer) = result.peer.map(same_machine_as_loopback) {
            if seen.contains(&peer) {
                continue;
            }
            seen.push(peer);
        }
        detected.push(Detected { candidate, outcome: result.outcome });
    }
    DetectionReport { detected, timed_out }
}

/// The server to use: verified only, one with a camera over one without, then priority. A
/// telescope counts for nothing here: it must not outrank the saved server.
pub fn choose(detected: &[Detected]) -> Option<&Detected> {
    detected
        .iter()
        .filter(|d| d.outcome.is_verified())
        .min_by_key(|d| (d.outcome.cameras() == 0, d.candidate.source))
}

/// [`detect`] over the saved server and `defaults`, plus the local /24 when `scan` is
/// given. The scan counts against `deadline` too.
pub async fn detect_servers(
    saved: Option<(&str, u16)>,
    defaults: &[Candidate],
    scan: Option<Scan>,
    limits: ProbeLimits,
    deadline: Duration,
) -> DetectionReport {
    let started = Instant::now();
    let mut network = Vec::new();
    if let Some((scan, local)) = scan.zip(local_ipv4()) {
        let open = move |ip| tcp_open(ip, INDI_PORT, scan.connect_timeout);
        let scanned = scan_hosts(subnet_hosts(local), scan.concurrency, open);
        network = tokio::time::timeout(deadline, scanned).await.unwrap_or_default();
    }
    detect(candidates(saved, defaults, &network), limits, deadline.saturating_sub(started.elapsed())).await
}

/// The other hosts of `local`'s /24: not the network or broadcast address, not itself.
/// Empty for an address that has no LAN behind it.
pub fn subnet_hosts(local: Ipv4Addr) -> Vec<Ipv4Addr> {
    if local.is_loopback() || local.is_unspecified() || local.is_link_local() {
        return Vec::new();
    }
    let [a, b, c, own] = local.octets();
    (1..=254).filter(|&d| d != own).map(|d| Ipv4Addr::new(a, b, c, d)).collect()
}

/// The address this machine reaches the LAN from: a UDP "connect" picks the route and
/// sends nothing.
pub fn local_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), INDI_PORT)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) => Some(ip),
        IpAddr::V6(_) => None,
    }
}

/// The hosts `open` answers true for, sorted, never more than `concurrency` asked at once.
pub async fn scan_hosts<F, Fut>(hosts: Vec<Ipv4Addr>, concurrency: usize, open: F) -> Vec<Ipv4Addr>
where
    F: Fn(Ipv4Addr) -> Fut,
    Fut: Future<Output = bool> + Send + 'static,
{
    let permits = Arc::new(tokio::sync::Semaphore::new(concurrency.max(1)));
    let mut asks = JoinSet::new();
    for host in hosts {
        let Ok(permit) = Arc::clone(&permits).acquire_owned().await else { break };
        let ask = open(host);
        asks.spawn(async move {
            let answer = ask.await;
            drop(permit);
            answer.then_some(host)
        });
    }
    let mut found: Vec<Ipv4Addr> = asks.join_all().await.into_iter().flatten().collect();
    found.sort();
    found
}

async fn tcp_open(ip: Ipv4Addr, port: u16, timeout: Duration) -> bool {
    let connect = tokio::net::TcpStream::connect((ip, port));
    matches!(tokio::time::timeout(timeout, connect).await, Ok(Ok(_)))
}

/// Every loopback address is this machine: `raspberrypi.local` resolving to 127.0.1.1 on
/// the Pi itself is the localhost server again.
fn same_machine_as_loopback(peer: SocketAddr) -> SocketAddr {
    if peer.ip().is_loopback() {
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), peer.port())
    } else {
        peer
    }
}

#[cfg(test)]
#[path = "discovery_tests.rs"]
mod tests;
