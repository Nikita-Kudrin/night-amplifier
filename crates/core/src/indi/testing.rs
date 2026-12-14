//! Scripted INDI servers on real local sockets: [`FakeIndiServer`] answers probes and
//! detection, [`FakeCcd`] is a camera driver the client, XML and FITS decoding run against.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::prelude::BASE64_STANDARD;
use base64::Engine;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::time::Instant;

/// What the fake answers.
#[derive(Debug, Clone)]
pub enum FakeReply {
    /// `CONNECTION` and `DRIVER_INFO` per `(device, DRIVER_INTERFACE)`, as libindi drivers
    /// define them before they are connected (22 is a CCD, 5 a telescope).
    Drivers(Vec<(&'static str, u32)>),
    /// These bytes, once `getProperties` arrives.
    Raw(String),
    /// Reads, never writes: an indiserver running no driver.
    Silent,
    /// These bytes as soon as a client connects, before it sends anything (an SSH banner).
    Banner(&'static str),
    /// An element that is opened and never closed, filled for ever.
    Endless,
}

pub struct FakeIndiServer {
    pub port: u16,
    accepts: Arc<AtomicUsize>,
    first_accept: Arc<Mutex<Option<Instant>>>,
}

impl FakeIndiServer {
    pub async fn start(reply: FakeReply) -> Self {
        Self::start_delayed(reply, Duration::ZERO).await
    }

    /// Answers `delay` after `getProperties` arrives.
    pub async fn start_delayed(reply: FakeReply, delay: Duration) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind a local port");
        let port = listener.local_addr().expect("a bound address").port();
        let accepts = Arc::new(AtomicUsize::new(0));
        let first_accept = Arc::new(Mutex::new(None));
        let (counter, first) = (Arc::clone(&accepts), Arc::clone(&first_accept));
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                first.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Instant::now);
                counter.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(serve(socket, reply.clone(), delay));
            }
        });
        Self { port, accepts, first_accept }
    }

    /// Connections accepted so far.
    pub fn accepts(&self) -> usize {
        self.accepts.load(Ordering::SeqCst)
    }

    pub fn first_accept(&self) -> Option<Instant> {
        *self.first_accept.lock().unwrap_or_else(|e| e.into_inner())
    }
}

async fn serve(mut socket: TcpStream, reply: FakeReply, delay: Duration) {
    if let FakeReply::Banner(banner) = &reply {
        let _ = socket.write_all(banner.as_bytes()).await;
    }
    let mut received = String::new();
    let mut chunk = [0u8; 1024];
    while let Ok(n @ 1..) = socket.read(&mut chunk).await {
        received.push_str(&String::from_utf8_lossy(&chunk[..n]));
        if !received.contains("getProperties") {
            continue;
        }
        received.clear();
        tokio::time::sleep(delay).await;
        match &reply {
            FakeReply::Drivers(drivers) => drop(socket.write_all(libindi_definitions(drivers).as_bytes()).await),
            FakeReply::Raw(bytes) => drop(socket.write_all(bytes.as_bytes()).await),
            FakeReply::Endless => endless(&mut socket).await,
            FakeReply::Silent | FakeReply::Banner(_) => {}
        }
    }
}

async fn endless(socket: &mut TcpStream) {
    let _ = socket.write_all(b"<defTextVector device=\"x\" name=\"y\">").await;
    let filler = [b'a'; 4096];
    while socket.write_all(&filler).await.is_ok() {}
}

/// `CONNECTION` (off) and `DRIVER_INFO` for each driver, formatted as indiserver sends them.
pub fn libindi_definitions(drivers: &[(&str, u32)]) -> String {
    drivers
        .iter()
        .map(|(device, interface)| {
            format!(
                "<defSwitchVector device=\"{device}\" name=\"CONNECTION\" label=\"Connection\" group=\"Main Control\" state=\"Idle\" perm=\"rw\" rule=\"OneOfMany\" timeout=\"60\">\n\
                 \x20   <defSwitch name=\"CONNECT\" label=\"Connect\">\nOff\n    </defSwitch>\n\
                 \x20   <defSwitch name=\"DISCONNECT\" label=\"Disconnect\">\nOn\n    </defSwitch>\n\
                 </defSwitchVector>\n\
                 <defTextVector device=\"{device}\" name=\"DRIVER_INFO\" label=\"Driver Info\" group=\"General Info\" state=\"Idle\" perm=\"ro\" timeout=\"60\">\n\
                 \x20   <defText name=\"DRIVER_NAME\" label=\"Name\">\n{device}\n    </defText>\n\
                 \x20   <defText name=\"DRIVER_INTERFACE\" label=\"Interface\">\n{interface}\n    </defText>\n\
                 </defTextVector>\n"
            )
        })
        .collect()
}

/// The fake CCD's device name and sensor size.
pub const FAKE_CCD: &str = "CCD Simulator";
pub const FAKE_CCD_WIDTH: usize = 8;
pub const FAKE_CCD_HEIGHT: usize = 4;

/// A CCD driver behind indiserver, scripted over a real socket, and every message any of
/// its clients sent it. Every client is served: a Connect lists on one and opens on another.
#[derive(Default)]
pub struct FakeCcd {
    video: bool,
    compressed: bool,
    silent: bool,
    unconnected: bool,
    cfa: Option<&'static str>,
    refuses: Option<&'static str>,
    late: bool,
    chatty: bool,
    connected: AtomicBool,
    received: Mutex<Vec<String>>,
}

impl FakeCcd {
    /// Defines `CCD_VIDEO_STREAM` and streams while it is on, as drivers do: 8-bit `.stream`
    /// BLOBs every 20 ms. Another client streams too, so one arrives before each exposure's.
    pub fn video(self) -> Self {
        Self { video: true, ..self }
    }

    /// Sends exposures as `.fits.fz`, as a driver with `CCD_COMPRESSION` left on does.
    pub fn compressed(self) -> Self {
        Self { compressed: true, ..self }
    }

    /// Never answers an exposure, so only a cancel ends one.
    pub fn silent(self) -> Self {
        Self { silent: true, ..self }
    }

    /// As libindi drivers do: only `CONNECTION` (off) and `DRIVER_INFO` until a client
    /// switches `CONNECT` on, and the CCD's properties after.
    pub fn unconnected(self) -> Self {
        Self { unconnected: true, ..self }
    }

    /// Answers `CONNECT` with `CONNECTION` in Alert and this reason, as a driver whose
    /// camera is unplugged or held by another program does.
    pub fn refuses(self, reason: &'static str) -> Self {
        Self { refuses: Some(reason), ..self }
    }

    /// Connected by another client a moment ago: `CONNECT` is on, but the CCD's
    /// properties arrive 300 ms after `getProperties` is answered.
    pub fn connecting(self) -> Self {
        Self { late: true, ..self }
    }

    /// Reports `CCD_TEMPERATURE` every 20 ms to every client from `getProperties` on, as a
    /// busy server (a cooler settling, another client's stream) never goes quiet.
    pub fn chatty(self) -> Self {
        Self { chatty: true, ..self }
    }

    /// A colour sensor: defines `CCD_CFA` with this `CFA_TYPE` once connected.
    pub fn colour(self, cfa: &'static str) -> Self {
        Self { cfa: Some(cfa), ..self }
    }

    /// Listen on a local port and serve every client that connects.
    pub async fn serve(self: &Arc<Self>) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind a local port");
        let port = listener.local_addr().expect("a bound address").port();
        let driver = Arc::clone(self);
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(serve_ccd(Arc::clone(&driver), socket));
            }
        });
        port
    }

    fn defines_ccd(&self) -> bool {
        !self.unconnected || self.connected.load(Ordering::SeqCst)
    }

    /// `newNumberVector CCD_EXPOSURE`, `newSwitchVector CCD_VIDEO_STREAM STREAM_ON`, …:
    /// the tag, the property and the switch turned on, in the order they arrived.
    pub fn sent(&self) -> Vec<String> {
        self.log().iter().map(|xml| summary(xml)).collect()
    }

    /// The elements of the last `newNumberVector` sent for `property`, as `(name, value)`.
    pub fn last_numbers(&self, property: &str) -> Vec<(String, f64)> {
        let log = self.log();
        let sent = log.iter().rev().find(|xml| summary(xml) == format!("newNumberVector {property}"));
        let Some(sent) = sent else { return Vec::new() };
        sent.split("<oneNumber ")
            .skip(1)
            .filter_map(|element| {
                let name = attribute(element, "name")?.to_string();
                let value = element.split_once('>')?.1.split('<').next()?.trim().parse().ok()?;
                Some((name, value))
            })
            .collect()
    }

    pub fn count(&self, summary: &str) -> usize {
        self.sent().iter().filter(|sent| *sent == summary).count()
    }

    /// What was sent, once nothing more has arrived for 50 ms: the socket is read on
    /// its own task, so a capture can return before its last message is.
    pub async fn settled(&self) -> Vec<String> {
        loop {
            let seen = self.log().len();
            tokio::time::sleep(Duration::from_millis(50)).await;
            if self.log().len() == seen {
                return self.sent();
            }
        }
    }

    pub fn clear(&self) {
        self.log().clear();
    }

    fn log(&self) -> std::sync::MutexGuard<'_, Vec<String>> {
        self.received.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn attribute<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let start = xml.find(&format!("{name}=\""))? + name.len() + 2;
    Some(&xml[start..start + xml[start..].find('"')?])
}

fn summary(xml: &str) -> String {
    let tag = xml.trim_start_matches('<').split([' ', '>', '/']).next().unwrap_or("");
    let mut summary = format!("{tag} {}", attribute(xml, "name").unwrap_or(""));
    let switched_on = xml
        .split("<oneSwitch ")
        .skip(1)
        .find(|element| element.contains(">On<"))
        .and_then(|element| attribute(element, "name"));
    if let Some(on) = switched_on {
        summary.push(' ');
        summary.push_str(on);
    }
    summary.trim_end().to_string()
}

/// The fake's pixels: counting up from 1000, the last one past half scale.
pub fn fake_ccd_pixels() -> Vec<u16> {
    let mut pixels: Vec<u16> = (0..(FAKE_CCD_WIDTH * FAKE_CCD_HEIGHT) as u16).map(|i| 1000 + i).collect();
    if let Some(last) = pixels.last_mut() {
        *last = 60000;
    }
    pixels
}

/// A FITS file of the fake's pixels, encoded as libindi encodes 16-bit frames (cfitsio's
/// unsigned type): stored signed, `BZERO = 32768`.
pub fn fits_frame() -> Vec<u8> {
    let mut header = String::new();
    for record in [
        "SIMPLE  =                    T".to_string(),
        "BITPIX  =                   16 / number of bits per data pixel".to_string(),
        "NAXIS   =                    2 / number of data axes".to_string(),
        format!("NAXIS1  = {FAKE_CCD_WIDTH:>20} / length of data axis 1"),
        format!("NAXIS2  = {FAKE_CCD_HEIGHT:>20} / length of data axis 2"),
        "BZERO   =                32768 / offset data range to that of unsigned short".to_string(),
        "BSCALE  =                    1 / default scaling factor".to_string(),
        "END".to_string(),
    ] {
        header.push_str(&format!("{record:<80}"));
    }
    let mut fits = format!("{header:<2880}").into_bytes();
    for value in fake_ccd_pixels() {
        fits.extend_from_slice(&((i32::from(value) - 32768) as i16).to_be_bytes());
    }
    fits.resize(2880 * 2, 0);
    fits
}

/// The BLOB formats the fake sends: an exposure, one with `CCD_COMPRESSION` on, a video frame.
const EXPOSURE_FORMAT: &str = ".fits";
const COMPRESSED_FORMAT: &str = ".fits.fz";
const STREAM_FORMAT: &str = ".stream";

/// Formatted as indiserver writes it: single quotes, each value on a line of its own.
fn blob_message(format: &str, bytes: &[u8]) -> String {
    format!(
        "<setBLOBVector device='{FAKE_CCD}' name='CCD1' state='Ok'>\n  <oneBLOB\n    name='CCD1'\n    size='{}'\n    format='{format}'>\n{}\n  </oneBLOB>\n</setBLOBVector>\n",
        bytes.len(),
        BASE64_STANDARD.encode(bytes)
    )
}

/// A video stream's frame: raw 8-bit pixels, no header.
fn stream_frame() -> String {
    blob_message(STREAM_FORMAT, &[0x80; FAKE_CCD_WIDTH * FAKE_CCD_HEIGHT])
}

impl FakeCcd {
    fn exposure(&self) -> String {
        let format = if self.compressed { COMPRESSED_FORMAT } else { EXPOSURE_FORMAT };
        let frame = blob_message(format, &fits_frame());
        if self.video { stream_frame() + &frame } else { frame }
    }
}

fn definitions(video: bool, cfa: Option<&str>) -> String {
    let number = |name: &str, value: usize| {
        format!("  <defNumber name='{name}' min='0' max='10000' step='1'>\n{value}\n  </defNumber>\n")
    };
    let bin = |name: &str| format!("  <defNumber name='{name}' min='1' max='4' step='1'>\n1\n  </defNumber>\n");
    let mut xml = format!(
        "<defNumberVector device='{FAKE_CCD}' name='CCD_EXPOSURE' state='Idle'>\n{}</defNumberVector>\n\
         <defNumberVector device='{FAKE_CCD}' name='CCD_INFO' state='Idle'>\n{}{}</defNumberVector>\n\
         <defNumberVector device='{FAKE_CCD}' name='CCD_BINNING' state='Idle'>\n{}{}</defNumberVector>\n",
        number("CCD_EXPOSURE_VALUE", 1),
        number("CCD_MAX_X", FAKE_CCD_WIDTH),
        number("CCD_MAX_Y", FAKE_CCD_HEIGHT),
        bin("HOR_BIN"),
        bin("VER_BIN"),
    );
    if let Some(cfa) = cfa {
        xml.push_str(&format!(
            "<defTextVector device='{FAKE_CCD}' name='CCD_CFA' state='Idle'>\n  \
             <defText name='CFA_OFFSET_X'>\n0\n  </defText>\n  <defText name='CFA_OFFSET_Y'>\n0\n  </defText>\n  \
             <defText name='CFA_TYPE'>\n{cfa}\n  </defText>\n</defTextVector>\n"
        ));
    }
    if video {
        xml.push_str(&format!(
            "<defSwitchVector device='{FAKE_CCD}' name='CCD_VIDEO_STREAM' state='Idle' rule='OneOfMany'>\n  \
             <defSwitch name='STREAM_ON'>\nOff\n  </defSwitch>\n  \
             <defSwitch name='STREAM_OFF'>\nOn\n  </defSwitch>\n</defSwitchVector>\n"
        ));
    }
    xml
}

/// `CONNECTION` and a CCD's `DRIVER_INFO`, as `indi_simulator_ccd` defines them.
fn driver_identity(connected: bool) -> String {
    let (connect, disconnect) = if connected { ("On", "Off") } else { ("Off", "On") };
    format!(
        "<defSwitchVector device='{FAKE_CCD}' name='CONNECTION' state='Idle' rule='OneOfMany'>\n  \
         <defSwitch name='CONNECT'>\n{connect}\n  </defSwitch>\n  \
         <defSwitch name='DISCONNECT'>\n{disconnect}\n  </defSwitch>\n</defSwitchVector>\n\
         <defTextVector device='{FAKE_CCD}' name='DRIVER_INFO' state='Idle'>\n  \
         <defText name='DRIVER_INTERFACE'>\n22\n  </defText>\n</defTextVector>\n"
    )
}

/// A failed `Connect()`: libindi puts `CONNECTION` back off, in Alert, with the reason.
fn refusal(reason: &str) -> String {
    format!(
        "<setSwitchVector device='{FAKE_CCD}' name='CONNECTION' state='Alert' message='{reason}'>\n  \
         <oneSwitch name='CONNECT'>\nOff\n  </oneSwitch>\n  \
         <oneSwitch name='DISCONNECT'>\nOn\n  </oneSwitch>\n</setSwitchVector>\n"
    )
}

/// Serves one client: definitions on `getProperties`, a frame per `CCD_EXPOSURE`, and
/// a frame every 20 ms while the stream is on.
async fn serve_ccd(driver: Arc<FakeCcd>, socket: TcpStream) {
    let (mut read, mut write) = socket.into_split();
    let (out, mut outgoing) = mpsc::unbounded_channel::<String>();
    tokio::spawn(async move {
        while let Some(xml) = outgoing.recv().await {
            if write.write_all(xml.as_bytes()).await.is_err() {
                break;
            }
        }
    });
    let streaming = Arc::new(AtomicBool::new(false));
    let mut pending = String::new();
    let mut chunk = [0u8; 4096];
    while let Ok(n @ 1..) = read.read(&mut chunk).await {
        pending.push_str(&String::from_utf8_lossy(&chunk[..n]));
        while let Some(end) = pending.find('\n') {
            let xml = pending[..end].trim().to_string();
            pending.drain(..=end);
            driver.log().push(xml.clone());
            if driver.chatty && summary(&xml) == "getProperties" {
                chatter(out.clone());
            }
            match summary(&xml).as_str() {
                "getProperties" if driver.late => {
                    drop(out.send(driver_identity(true)));
                    let (out, late) = (out.clone(), definitions(driver.video, driver.cfa));
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(300)).await;
                        drop(out.send(late));
                    });
                }
                "getProperties" if driver.defines_ccd() => drop(out.send(definitions(driver.video, driver.cfa))),
                "getProperties" => drop(out.send(driver_identity(false))),
                "newSwitchVector CONNECTION CONNECT" if driver.refuses.is_some() => {
                    drop(out.send(refusal(driver.refuses.unwrap_or_default())))
                }
                "newSwitchVector CONNECTION CONNECT" => {
                    driver.connected.store(true, Ordering::SeqCst);
                    drop(out.send(definitions(driver.video, driver.cfa)))
                }
                "newNumberVector CCD_EXPOSURE" if !driver.silent => drop(out.send(driver.exposure())),
                "newSwitchVector CCD_VIDEO_STREAM STREAM_ON" => {
                    streaming.store(true, Ordering::SeqCst);
                    stream_blobs(Arc::clone(&streaming), out.clone());
                }
                "newSwitchVector CCD_VIDEO_STREAM STREAM_OFF" => streaming.store(false, Ordering::SeqCst),
                _ => {}
            }
        }
    }
}

/// A temperature report every 20 ms until the client goes away.
fn chatter(out: mpsc::UnboundedSender<String>) {
    let report = shapes::temperature_report();
    tokio::spawn(async move {
        while out.send(report.clone()).is_ok() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
}

/// A video stream: a frame every 20 ms until `streaming` drops or the client goes away.
fn stream_blobs(streaming: Arc<AtomicBool>, out: mpsc::UnboundedSender<String>) {
    tokio::spawn(async move {
        while streaming.load(Ordering::SeqCst) && out.send(stream_frame()).is_ok() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
}

/// What the fake sends, for `tests/indi_sim/fake_contract_tests.rs` to hold against
/// `indi_simulator_ccd`: a fake that invents a property or a format passes tests a real
/// driver fails (its FITS once lacked the `BZERO` every libindi frame carries).
pub mod shapes {
    use super::{definitions, driver_identity, fits_frame, COMPRESSED_FORMAT, EXPOSURE_FORMAT, FAKE_CCD, STREAM_FORMAT};

    /// Every property the fake defines once connected: its identity, the CCD, colour, video.
    pub fn connected_definitions() -> String {
        driver_identity(true) + &definitions(true, Some("RGGB"))
    }

    /// What it defines before a client connects it.
    pub fn unconnected_definitions() -> String {
        driver_identity(false)
    }

    /// A cooler report, as `FakeCcd::chatty` sends them.
    pub fn temperature_report() -> String {
        format!(
            "<setNumberVector device='{FAKE_CCD}' name='CCD_TEMPERATURE' state='Busy'>\n  \
             <oneNumber name='CCD_TEMPERATURE_VALUE'>\n-10\n  </oneNumber>\n</setNumberVector>\n"
        )
    }

    /// An exposure's FITS, as sent (base64 aside).
    pub fn exposure_fits() -> Vec<u8> {
        fits_frame()
    }

    /// The BLOB formats it sends: `(exposure, compressed exposure, video frame)`.
    pub fn blob_formats() -> (&'static str, &'static str, &'static str) {
        (EXPOSURE_FORMAT, COMPRESSED_FORMAT, STREAM_FORMAT)
    }
}
