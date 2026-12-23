//! Proving that a `host:port` is an INDI server.
//!
//! An open port proves nothing, so the probe sends `getProperties` and needs a device to
//! define `CONNECTION` or `DRIVER_INFO`, which every libindi driver does before it is
//! connected. An indiserver running no driver (an idle INDI Web Manager) answers nothing
//! at all: it stays [`ProbeOutcome::Unverified`]. Reads are capped in time and bytes, so a
//! service streaming something else costs at most `BYTE_CAP`.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::Instant;

use crate::indi::client::apply_message;
use crate::indi::device::IndiDevice;
use crate::indi::xml_stream::{Element, ElementStream};

const GET_PROPERTIES: &[u8] = b"<getProperties version=\"1.7\"/>\n";

#[derive(Debug, Clone, Copy)]
pub struct ProbeLimits {
    /// DNS lookup and TCP connect together.
    pub connect: Duration,
    /// How long a server may take to answer `getProperties`.
    pub reply_window: Duration,
    /// Once proven, how long without new bytes means every driver has defined itself.
    pub quiet_after_proof: Duration,
    pub byte_cap: usize,
}

impl Default for ProbeLimits {
    fn default() -> Self {
        Self {
            connect: Duration::from_millis(1500),
            reply_window: Duration::from_secs(3),
            quiet_after_proof: Duration::from_millis(500),
            byte_cap: 1 << 20,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeOutcome {
    /// A libindi driver answered: its devices, and how many of them are cameras and telescopes.
    Verified { devices: Vec<String>, cameras: usize, telescopes: usize },
    /// The port is open, but nothing INDI came back within the reply window.
    Unverified,
    /// The port answered with something else: HTTP, an SSH banner, other XML.
    NotIndi,
    /// No connection: refused, timed out, or the name did not resolve.
    Unreachable,
}

impl ProbeOutcome {
    pub fn cameras(&self) -> usize {
        match self {
            Self::Verified { cameras, .. } => *cameras,
            _ => 0,
        }
    }

    pub fn telescopes(&self) -> usize {
        match self {
            Self::Verified { telescopes, .. } => *telescopes,
            _ => 0,
        }
    }

    pub fn is_verified(&self) -> bool {
        matches!(self, Self::Verified { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeResult {
    pub outcome: ProbeOutcome,
    /// The address the connection reached, for telling two names of one server apart.
    pub peer: Option<SocketAddr>,
}

pub async fn probe(host: &str, port: u16, limits: ProbeLimits) -> ProbeResult {
    let unreachable = ProbeResult { outcome: ProbeOutcome::Unreachable, peer: None };
    let Ok(Ok(mut stream)) = tokio::time::timeout(limits.connect, TcpStream::connect((host, port))).await else {
        tracing::debug!(host, port, "INDI probe: unreachable");
        return unreachable;
    };
    let peer = stream.peer_addr().ok();
    if stream.write_all(GET_PROPERTIES).await.is_err() {
        return unreachable;
    }
    let outcome = read_reply(&mut stream, limits).await;
    tracing::debug!(host, port, ?outcome, "INDI probe");
    ProbeResult { outcome, peer }
}

/// What came back so far.
#[derive(Default)]
struct Evidence {
    devices: HashMap<String, IndiDevice>,
    /// Something that is not INDI arrived: an element INDI lacks, or `BYTE_CAP` bytes
    /// without one complete element that proves anything.
    foreign: bool,
}

impl Evidence {
    fn proven(&self) -> bool {
        self.devices.values().any(IndiDevice::has_driver_identity)
    }

    fn outcome(self) -> ProbeOutcome {
        if self.proven() {
            let cameras = self.devices.values().filter(|d| d.is_ccd()).count();
            let telescopes = self.devices.values().filter(|d| d.is_telescope()).count();
            let mut devices: Vec<String> = self.devices.into_keys().collect();
            devices.sort();
            return ProbeOutcome::Verified { devices, cameras, telescopes };
        }
        if self.foreign { ProbeOutcome::NotIndi } else { ProbeOutcome::Unverified }
    }
}

async fn read_reply<R: AsyncRead + Unpin>(stream: &mut R, limits: ProbeLimits) -> ProbeOutcome {
    let window_end = Instant::now() + limits.reply_window;
    let mut evidence = Evidence::default();
    let mut elements = ElementStream::new();
    let mut chunk = [0u8; 8192];
    let mut total = 0;
    let mut last_read = Instant::now();
    loop {
        let deadline = if evidence.proven() { window_end.min(last_read + limits.quiet_after_proof) } else { window_end };
        let n = match tokio::time::timeout_at(deadline, stream.read(&mut chunk)).await {
            Ok(Ok(n)) if n > 0 => n,
            _ => break,
        };
        last_read = Instant::now();
        total += n;
        elements.push(&chunk[..n]);
        let nothing_parsed_yet = evidence.devices.is_empty() && !evidence.foreign;
        if nothing_parsed_yet && starts_with_non_xml(elements.pending()) {
            return ProbeOutcome::NotIndi;
        }
        for element in elements.drain().into_iter().map(Element::parse) {
            match element.message {
                Ok(message) => apply_message(&mut evidence.devices, &message),
                Err(_) => evidence.foreign = true,
            }
        }
        if total >= limits.byte_cap {
            evidence.foreign |= !evidence.proven();
            break;
        }
    }
    evidence.outcome()
}

/// An HTTP status line or an SSH banner: the first byte that is not whitespace is no `<`.
fn starts_with_non_xml(buffer: &[u8]) -> bool {
    buffer.iter().find(|b| !b.is_ascii_whitespace()).is_some_and(|&b| b != b'<')
}

#[cfg(test)]
#[path = "probe_tests.rs"]
mod tests;
