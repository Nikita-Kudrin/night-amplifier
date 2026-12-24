//! [`FakeCcd`]: a CCD driver behind indiserver, scripted over a real socket. It answers as
//! `indi_simulator_ccd` does (captured 2026-12-21): every setting it takes is echoed Ok, a
//! refused one comes back in Alert with its reason, an exposure goes Busy, sends a frame the
//! size `CCD_FRAME`/`CCD_BINNING` say with libindi's `EXPTIME`/`XBINNING`, then goes Ok.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

use super::frames::{blob_message, fits_frame_of, stream_frame, COMPRESSED_FORMAT, EXPOSURE_FORMAT};
use super::wire::{
    attribute, definitions, driver_identity, exposure_state, numbers, refusal, sensor_size, set_vector, summary, Defines,
};

/// The fake CCD's device name and sensor size.
pub const FAKE_CCD: &str = "CCD Simulator";
pub const FAKE_CCD_WIDTH: usize = 8;
pub const FAKE_CCD_HEIGHT: usize = 4;

/// Every message any of its clients sent it is kept. Every client is served: a Connect
/// lists on one and opens on another.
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
    unanswering: bool,
    refusal: Option<Refusal>,
    foreign_first: bool,
    ignores_roi: bool,
    truncated: bool,
    controls: bool,
    hangs_up: bool,
    trims: bool,
    unsized_yet: AtomicBool,
    fixed_region: bool,
    cooled: bool,
    interrupted: Option<Interruption>,
    connected: AtomicBool,
    readout: Mutex<Readout>,
    /// Properties whose last value was refused, still in Alert.
    in_alert: Mutex<HashSet<String>>,
    relented: AtomicBool,
    /// Aborts to leave unanswered until the next exposure has gone Busy.
    late_aborts: AtomicBool,
    received: Mutex<Vec<String>>,
}

/// A property the fake refuses, and whether it echoes the value Ok first, as the simulator
/// does for an out-of-range `CCD_FRAME`.
struct Refusal {
    property: &'static str,
    reason: &'static str,
    echoed_first: bool,
}

/// What ends an exposure the fake has said is running, instead of its frame.
#[derive(Clone, Copy)]
enum Interruption {
    Aborted,
    Crashed,
    Disconnected,
}

/// What the next exposure reads: unbinned crop size and binning, as the client set them.
#[derive(Clone, Copy)]
struct Readout {
    width: usize,
    height: usize,
    bin: usize,
}

impl Default for Readout {
    fn default() -> Self {
        Self { width: FAKE_CCD_WIDTH, height: FAKE_CCD_HEIGHT, bin: 1 }
    }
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

    /// Never sends an exposure's frame, so only a cancel or the stall budget ends one.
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

    /// Takes every setting without a word, as some third-party drivers do.
    pub fn unanswering(self) -> Self {
        Self { unanswering: true, ..self }
    }

    /// Puts `property` in Alert with `reason` whenever a client sets it (`CCD_EXPOSURE`
    /// too, after a `<message>` with the reason, as libindi does).
    pub fn refusing(self, property: &'static str, reason: &'static str) -> Self {
        Self { refusal: Some(Refusal { property, reason, echoed_first: false }), ..self }
    }

    /// [`Self::refusing`], after echoing the value Ok: the simulator's out-of-range `CCD_FRAME`.
    pub fn refusing_after_an_echo(self, property: &'static str, reason: &'static str) -> Self {
        Self { refusal: Some(Refusal { property, reason, echoed_first: true }), ..self }
    }

    /// Takes from now on what it was [`Self::refusing`]: what made it refuse is gone.
    pub fn relent(&self) {
        self.relented.store(true, Ordering::SeqCst);
    }

    /// Hangs through the first abort, and answers it only once the next exposure is asked for.
    pub fn answering_an_abort_late(self) -> Self {
        Self { silent: true, late_aborts: AtomicBool::new(true), ..self }
    }

    /// Sends a frame of another exposure (ten times as long) before each exposure's own:
    /// another client's, or one aborted before it.
    pub fn foreign_frame_first(self) -> Self {
        Self { foreign_first: true, ..self }
    }

    /// Takes a crop and reads the whole sensor anyway.
    pub fn ignoring_the_crop(self) -> Self {
        Self { ignores_roi: true, ..self }
    }

    /// Sends frames whose BLOB says more bytes than it holds.
    pub fn truncating(self) -> Self {
        Self { truncated: true, ..self }
    }

    /// Keeps gain and offset in `CCD_CONTROLS` (`Gain`, `Offset`), as the ZWO and Player One
    /// drivers do, and defines no `CCD_GAIN`/`CCD_OFFSET`.
    pub fn controls(self) -> Self {
        Self { controls: true, ..self }
    }

    /// Goes Busy on an exposure, then closes the connection: indiserver stopped or the link cut.
    pub fn hanging_up_on_exposure(self) -> Self {
        Self { hangs_up: true, ..self }
    }

    /// Reads binned widths in 4s and heights in 2s, as Player One's driver does (ZWO's in 8s),
    /// while `CCD_FRAME` reads back the size asked for: libindi writes it over the driver's.
    pub fn trimming(self) -> Self {
        Self { trims: true, ..self }
    }

    /// Does not know its sensor's size until it has read a frame, and refuses a 0x0 crop: a
    /// DSLR behind `indi_gphoto_ccd`.
    pub fn unsized_until_its_first_frame(self) -> Self {
        Self { unsized_yet: AtomicBool::new(true), ..self }
    }

    /// Defines `CCD_FRAME` read-only, as libindi does for a driver that cannot crop, and
    /// drops a value sent for it without a word.
    pub fn with_a_fixed_region(self) -> Self {
        Self { fixed_region: true, ..self }
    }

    /// Has a cooler, off, that takes `CCD_TEMPERATURE` and `CCD_COOLER`.
    pub fn cooled(self) -> Self {
        Self { cooled: true, ..self }
    }

    /// Another program aborts every exposure once it runs: Busy, then Idle.
    pub fn aborted_by_another_program(self) -> Self {
        Self { interrupted: Some(Interruption::Aborted), ..self }
    }

    /// Crashes once an exposure runs: indiserver deletes the device, the connection stays.
    pub fn crashing_on_exposure(self) -> Self {
        Self { interrupted: Some(Interruption::Crashed), ..self }
    }

    /// Another program switches `CONNECTION` off once an exposure runs: libindi takes the
    /// CCD's properties away one by one, and the device stays.
    pub fn disconnected_on_exposure(self) -> Self {
        Self { interrupted: Some(Interruption::Disconnected), ..self }
    }

    fn defines(&self) -> Defines {
        Defines {
            video: self.video,
            cfa: self.cfa,
            controls: self.controls,
            unsized_yet: self.unsized_yet.load(Ordering::SeqCst),
            fixed_region: self.fixed_region,
            cooled: self.cooled,
        }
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
        sent.map(|xml| numbers(xml)).unwrap_or_default()
    }

    /// The elements of every `newNumberVector` sent for `property`, in order.
    pub fn all_numbers(&self, property: &str) -> Vec<(String, f64)> {
        let log = self.log();
        let sent = log.iter().filter(|xml| summary(xml) == format!("newNumberVector {property}"));
        sent.flat_map(|xml| numbers(xml)).collect()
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

    fn log(&self) -> MutexGuard<'_, Vec<String>> {
        self.received.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn readout(&self) -> MutexGuard<'_, Readout> {
        self.readout.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The answer to a `new*Vector` for `property`: echoed Ok, or refused.
    fn answer(&self, xml: &str, property: &str) -> String {
        let mut in_alert = self.in_alert.lock().unwrap_or_else(|e| e.into_inner());
        let refusing = !self.relented.load(Ordering::SeqCst);
        let refused = self.refusal.as_ref().filter(|refusal| refusing && refusal.property == property);
        if let Some(refusal) = refused {
            let standing = if in_alert.contains(property) { "Alert" } else { "Ok" };
            let echo = if refusal.echoed_first { set_vector(xml, standing, None) } else { String::new() };
            in_alert.insert(property.to_string());
            return echo + &set_vector(xml, "Alert", Some(refusal.reason));
        }
        // As the simulator does for `CCD_FRAME`: the state it is in, then the verdict.
        let restated = if in_alert.remove(property) { set_vector(xml, "Alert", None) } else { String::new() };
        if self.fixed_region && property == "CCD_FRAME" {
            return String::new();
        }
        let values = numbers(xml);
        if property == "CCD_FRAME" && values.iter().any(|(name, v)| matches!(name.as_str(), "WIDTH" | "HEIGHT") && *v <= 0.0) {
            return set_vector(xml, "Alert", None);
        }
        let value = |name: &str| values.iter().find(|(n, _)| n == name).map(|(_, v)| *v as usize);
        let mut readout = self.readout();
        match property {
            "CCD_BINNING" => readout.bin = value("HOR_BIN").unwrap_or(1).max(1),
            "CCD_FRAME" => {
                readout.width = value("WIDTH").unwrap_or(FAKE_CCD_WIDTH);
                readout.height = value("HEIGHT").unwrap_or(FAKE_CCD_HEIGHT);
            }
            _ => {}
        }
        restated + &set_vector(xml, "Ok", None)
    }

    /// What an exposure of `seconds` sends: Busy, the frame (another exposure's first, a video
    /// frame first while streaming), then Ok; or the refusal.
    fn exposure(&self, xml: &str, seconds: f64) -> String {
        if self.refusal.as_ref().is_some_and(|refusal| refusal.property == "CCD_EXPOSURE") {
            let reason = self.refusal.as_ref().map_or("", |refusal| refusal.reason);
            let said = format!("<message device='{FAKE_CCD}' message='[ERROR] {reason}'/>\n");
            return said + &set_vector(xml, "Alert", None);
        }
        let mut sent = exposure_state("Busy", seconds);
        if self.late_aborts.load(Ordering::SeqCst) && self.count("newSwitchVector CCD_ABORT_EXPOSURE ABORT") > 0 {
            self.late_aborts.store(false, Ordering::SeqCst);
            sent = exposure_state("Busy", 30.0) + &exposure_state("Idle", 0.0) + &sent;
            return sent + &self.frame(*self.readout(), seconds) + &exposure_state("Ok", 0.0);
        }
        if self.silent || self.hangs_up {
            return sent;
        }
        if let Some(interruption) = self.interrupted {
            return sent
                + &match interruption {
                    Interruption::Aborted => exposure_state("Idle", 0.0),
                    Interruption::Crashed => format!("<delProperty device='{FAKE_CCD}'/>\n"),
                    Interruption::Disconnected => format!("<delProperty device='{FAKE_CCD}' name='CCD_EXPOSURE'/>\n"),
                };
        }
        if self.video {
            sent += &stream_frame();
        }
        let readout = if self.ignores_roi { Readout { bin: self.readout().bin, ..Readout::default() } } else { *self.readout() };
        if self.foreign_first {
            sent += &self.frame(readout, seconds * 10.0 + 1.0);
        }
        if self.unsized_yet.swap(false, Ordering::SeqCst) {
            sent += &sensor_size();
        }
        sent += &self.frame(readout, seconds);
        sent + &exposure_state("Ok", 0.0)
    }

    fn frame(&self, readout: Readout, seconds: f64) -> String {
        let (mut width, mut height) = (readout.width / readout.bin, readout.height / readout.bin);
        if self.trims {
            (width, height) = (width - width % 4, height - height % 2);
        }
        let fits = fits_frame_of(width, height, seconds, readout.bin);
        let format = if self.compressed { COMPRESSED_FORMAT } else { EXPOSURE_FORMAT };
        let claimed = if self.truncated { fits.len() + 2880 } else { fits.len() };
        blob_message(format, &fits, claimed)
    }
}

/// Serves one client: definitions on `getProperties`, an answer to each setting, an
/// exposure's states and frame, and a frame every 20 ms while the stream is on.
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
            respond(&driver, &xml, &out, &streaming);
            if driver.hangs_up && summary(&xml) == "newNumberVector CCD_EXPOSURE" {
                return;
            }
        }
    }
}

fn respond(driver: &Arc<FakeCcd>, xml: &str, out: &mpsc::UnboundedSender<String>, streaming: &Arc<AtomicBool>) {
    let send = |reply: String| drop(out.send(reply));
    let property = attribute(xml, "name").unwrap_or_default();
    match summary(xml).as_str() {
        "getProperties" if driver.late => {
            send(driver_identity(true));
            let (out, late) = (out.clone(), definitions(&driver.defines()));
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(300)).await;
                drop(out.send(late));
            });
        }
        "getProperties" if driver.defines_ccd() => send(definitions(&driver.defines())),
        "getProperties" => send(driver_identity(false)),
        "newSwitchVector CONNECTION CONNECT" if driver.refuses.is_some() => send(refusal(driver.refuses.unwrap_or_default())),
        "newSwitchVector CONNECTION CONNECT" => {
            driver.connected.store(true, Ordering::SeqCst);
            send(definitions(&driver.defines()));
        }
        "newNumberVector CCD_EXPOSURE" => {
            let seconds = numbers(xml).first().map_or(1.0, |(_, seconds)| *seconds);
            send(driver.exposure(xml, seconds));
        }
        "newSwitchVector CCD_VIDEO_STREAM STREAM_ON" => {
            streaming.store(true, Ordering::SeqCst);
            stream_blobs(Arc::clone(streaming), out.clone());
        }
        "newSwitchVector CCD_VIDEO_STREAM STREAM_OFF" => streaming.store(false, Ordering::SeqCst),
        "newSwitchVector CCD_ABORT_EXPOSURE ABORT" if driver.late_aborts.load(Ordering::SeqCst) => {}
        "newSwitchVector CCD_ABORT_EXPOSURE ABORT" => send(exposure_state("Idle", 0.0)),
        _ if xml.starts_with("<new") && !driver.unanswering => send(driver.answer(xml, property)),
        _ => {}
    }
}

/// A temperature report every 20 ms until the client goes away.
fn chatter(out: mpsc::UnboundedSender<String>) {
    let report = super::shapes::temperature_report();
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
