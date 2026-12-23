//! INDI Connection

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};
use tokio::task::{AbortHandle, JoinHandle};
use tracing::{error, warn};

use crate::indi::error::{IndiError, Result};
use crate::indi::xml::{serialize_message, IndiMessage, MessageParser};
use crate::indi::xml_stream::{text, ElementStream};

const READ_BUFFER_SIZE: usize = 65536; // 64KB chunks
/// What an element in flight may hold until a camera says its frames are larger
/// ([`BufferLimit::fit_frame`]).
pub const DEFAULT_BUFFER_LIMIT: usize = 100 * 1024 * 1024;
/// Elements above this are parsed on a blocking thread: a frame BLOB's base64 copy takes
/// tens of milliseconds, too long for a runtime worker.
const BLOCKING_PARSE_THRESHOLD: usize = 1 << 20;
/// Probes after this long without traffic, then every `KEEPALIVE_INTERVAL`: a link that went
/// half-open (Wi-Fi gone) fails its read within a minute instead of never.
const KEEPALIVE_IDLE: Duration = Duration::from_secs(10);
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(5);
/// The same for a link that died with a write unacknowledged, a capture's usual case: TCP
/// sends no keepalive probe then, it retransmits, for some 15 minutes by default.
#[cfg(any(target_os = "linux", target_os = "android"))]
const UNACKNOWLEDGED_LIMIT: Duration = Duration::from_secs(55);
/// How long a close may take to send what was queued before it: a cooler switched off or an
/// exposure aborted just before. A link that no longer takes data costs the close this long.
const CLOSE_DRAIN: Duration = Duration::from_secs(1);

/// How many bytes one element in flight may hold before the connection is dropped. Shared
/// with the client, which raises it to fit the frames of the camera it opened: a fixed
/// 100 MB dropped every frame of a 61 MP sensor (163 MB of base64).
#[derive(Debug, Clone)]
pub struct BufferLimit(Arc<AtomicUsize>);

impl Default for BufferLimit {
    fn default() -> Self {
        Self::new(DEFAULT_BUFFER_LIMIT)
    }
}

impl BufferLimit {
    pub fn new(bytes: usize) -> Self {
        Self(Arc::new(AtomicUsize::new(bytes)))
    }

    pub fn get(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }

    /// Raises the limit to hold one frame of `width`×`height` at `bits_per_pixel` as a
    /// base64 BLOB (4/3 of the bytes) with headroom for the FITS header and the XML.
    /// Never lowers it.
    pub fn fit_frame(&self, width: u32, height: u32, bits_per_pixel: u32) {
        self.0.fetch_max(frame_blob_bytes(width, height, bits_per_pixel), Ordering::Relaxed);
    }
}

pub fn frame_blob_bytes(width: u32, height: u32, bits_per_pixel: u32) -> usize {
    const HEADROOM: usize = 1 << 20;
    let bytes_per_pixel = bits_per_pixel.div_ceil(8).max(1) as usize;
    let raw = width as usize * height as usize * bytes_per_pixel;
    raw.div_ceil(3) * 4 + HEADROOM
}

/// One TCP connection to an INDI server, shared by its clones. [`Self::close`] (or dropping
/// the last clone) stops reading at once, sends what is still queued, then closes the socket:
/// a close that only dropped one clone's sender left the server streaming frames into a
/// reader nobody watched, and one that aborted the writer lost the last command before it.
#[derive(Debug, Clone)]
pub struct IndiConnection {
    shared: Arc<Shared>,
}

#[derive(Debug)]
struct Shared {
    /// `None` once closed. Dropping it ends the writer: at the end of its queue, or
    /// [`CLOSE_DRAIN`] later.
    outgoing: Mutex<Option<Outgoing>>,
    writer: Mutex<Option<JoinHandle<()>>>,
    readers: Mutex<Vec<AbortHandle>>,
}

#[derive(Debug)]
struct Outgoing {
    messages: mpsc::Sender<String>,
    /// Never sent on: its drop is what tells the writer the connection is closing.
    _open: oneshot::Sender<()>,
}

impl Shared {
    fn stop_reading(&self) {
        for task in lock(&self.readers).drain(..) {
            task.abort();
        }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        self.stop_reading();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl IndiConnection {
    /// Connects and starts reading. Every message goes to `message_tx`; the connection's end
    /// (EOF, a read error, an element past `limit`) is its last item, an `Err`.
    pub async fn connect(
        host: &str,
        port: u16,
        timeout: Duration,
        message_tx: mpsc::Sender<Result<IndiMessage>>,
        limit: BufferLimit,
    ) -> Result<Self> {
        // A (host, port) pair, never "host:port": that string cannot name an IPv6 address.
        let stream = tokio::time::timeout(timeout, TcpStream::connect((host, port)))
            .await
            .map_err(|_| IndiError::Timeout(format!("Connection to {host} port {port}")))??;
        keep_alive(&stream);

        let (mut read_half, mut write_half) = stream.into_split();
        let (messages, mut queued) = mpsc::channel::<String>(100);
        let (open, closing) = oneshot::channel::<()>();

        let writer = tokio::spawn(async move {
            let write_queue = async {
                while let Some(mut msg) = queued.recv().await {
                    msg.push('\n');
                    if let Err(e) = write_half.write_all(msg.as_bytes()).await {
                        error!("INDI connection write error: {}", e);
                        break;
                    }
                }
            };
            let out_of_time = async {
                let _ = closing.await;
                tokio::time::sleep(CLOSE_DRAIN).await;
            };
            tokio::select! {
                () = write_queue => {}
                () = out_of_time => warn!("INDI connection closed with messages unsent"),
            }
        });

        let reader = tokio::spawn(async move {
            let mut stream = ElementStream::new();
            let parser = MessageParser::default();
            let mut read_buf = vec![0u8; READ_BUFFER_SIZE];
            let ended = loop {
                match read_half.read(&mut read_buf).await {
                    Ok(0) => break IndiError::Disconnected,
                    Ok(n) => {
                        stream.push(&read_buf[..n]);
                        Self::forward_elements(stream.drain(), &parser, &message_tx).await;
                        if stream.pending().len() > limit.get() {
                            error!(limit = limit.get(), "INDI element exceeded the buffer limit, dropping connection");
                            break IndiError::Disconnected;
                        }
                    }
                    Err(e) => {
                        warn!("INDI connection read error: {}", e);
                        break IndiError::Network(e);
                    }
                }
            };
            let _ = message_tx.send(Err(ended)).await;
        });

        let shared = Shared {
            outgoing: Mutex::new(Some(Outgoing { messages, _open: open })),
            writer: Mutex::new(Some(writer)),
            readers: Mutex::new(vec![reader.abort_handle()]),
        };
        Ok(Self { shared: Arc::new(shared) })
    }

    pub async fn send_message<T: serde::Serialize>(&self, msg: &T) -> Result<()> {
        let xml = serialize_message(msg)?;
        let messages = lock(&self.shared.outgoing).as_ref().map(|outgoing| outgoing.messages.clone());
        let Some(messages) = messages else { return Err(IndiError::Disconnected) };
        messages.send(xml).await.map_err(|_| IndiError::Disconnected)
    }

    /// Ends `task` with the connection: the client's task that reads this connection's messages.
    pub fn adopt(&self, task: AbortHandle) {
        lock(&self.shared.readers).push(task);
    }

    /// Closes the connection for every clone: no message arrives any more, and the socket is
    /// closed once those sent before have gone out, within [`CLOSE_DRAIN`].
    pub async fn close(&self) {
        self.shared.stop_reading();
        drop(lock(&self.shared.outgoing).take());
        let writer = lock(&self.shared.writer).take();
        if let Some(writer) = writer {
            let _ = writer.await;
        }
    }

    async fn forward_elements(
        elements: Vec<Vec<u8>>,
        parser: &MessageParser,
        message_tx: &mpsc::Sender<Result<IndiMessage>>,
    ) {
        for xml in elements.into_iter().filter(|xml| !is_another_clients(xml)) {
            let parsed = if xml.len() > BLOCKING_PARSE_THRESHOLD {
                let parser = parser.clone();
                tokio::task::spawn_blocking(move || parse(&parser, xml)).await
            } else {
                Ok(parse(parser, xml))
            };
            match parsed {
                Ok(Ok(msg)) => {
                    let _ = message_tx.send(Ok(msg)).await;
                }
                Ok(Err((e, xml))) => warn!("Failed to parse INDI message: {} (XML: {:.100})", e, xml),
                Err(e) => error!("INDI message parse task failed: {e}"),
            }
        }
    }
}

/// The element's message; the element itself only for the log when it does not parse, so a
/// frame's base64 is freed before the frame is handed on.
fn parse(parser: &MessageParser, xml: Vec<u8>) -> std::result::Result<IndiMessage, (quick_xml::DeError, String)> {
    let xml = text(xml);
    parser.parse(&xml).map_err(|e| (e, xml))
}

fn keep_alive(stream: &TcpStream) {
    let keepalive = socket2::TcpKeepalive::new().with_time(KEEPALIVE_IDLE).with_interval(KEEPALIVE_INTERVAL);
    if let Err(e) = socket2::SockRef::from(stream).set_tcp_keepalive(&keepalive) {
        warn!("INDI connection keepalive refused: {e}");
    }
    #[cfg(any(target_os = "linux", target_os = "android"))]
    if let Err(e) = socket2::SockRef::from(stream).set_tcp_user_timeout(Some(UNACKNOWLEDGED_LIMIT)) {
        warn!("INDI connection user timeout refused: {e}");
    }
}

/// A command: indiserver passes each client's to the others that watch the device. With a
/// camera and a mount open side by side every setting of one was a warning on the other.
fn is_another_clients(xml: &[u8]) -> bool {
    [b"<new".as_slice(), b"<getProperties", b"<enableBLOB"].iter().any(|command| xml.starts_with(command))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::indi::client::IndiClient;
    use crate::indi::testing::{FakeIndiServer, FakeReply};
    use crate::indi::xml::GetProperties;

    #[test]
    fn only_what_a_driver_says_is_parsed() {
        for command in ["<newNumberVector device=\"M\"/>", "<newSwitchVector/>", "<getProperties/>", "<enableBLOB/>"] {
            assert!(is_another_clients(command.as_bytes()), "{command}");
        }
        for said in ["<setNumberVector/>", "<defNumberVector/>", "<message/>", "<delProperty/>"] {
            assert!(!is_another_clients(said.as_bytes()), "{said}");
        }
    }

    fn blob(bytes: usize) -> String {
        let payload = "A".repeat(bytes);
        format!(r#"<setBLOBVector device="CCD" name="CCD1" state="Ok"><oneBLOB name="CCD1" size="{bytes}" format=".fits">{payload}</oneBLOB></setBLOBVector>"#)
    }

    #[test]
    fn a_frame_fits_as_base64_with_headroom_and_the_limit_only_rises() {
        // A 61 MP IMX455 frame is 122 MB, 163 MB as base64: past the 100 MB default.
        let imx455 = frame_blob_bytes(9576, 6388, 16);
        assert!(imx455 >= 9576 * 6388 * 2 / 3 * 4, "{imx455}");
        assert!(imx455 > DEFAULT_BUFFER_LIMIT, "{imx455}");
        assert_eq!(frame_blob_bytes(8, 4, 12), 64 / 3 * 4 + 4 + (1 << 20), "12 bits take two bytes");

        let limit = BufferLimit::default();
        limit.fit_frame(9576, 6388, 16);
        assert_eq!(limit.get(), imx455);
        limit.fit_frame(640, 480, 8);
        assert_eq!(limit.get(), imx455, "a smaller camera lowered it");
    }

    /// Past the limit the connection is dropped rather than buffering for ever; within it,
    /// the same element arrives, parsed off the runtime's workers since it is over 1 MB.
    #[tokio::test]
    async fn an_element_past_the_limit_drops_the_connection_and_one_within_it_arrives() {
        let server = FakeIndiServer::start(FakeReply::Raw(blob(2 << 20))).await;

        let mut small = IndiClient::with_buffer_limit(BufferLimit::new(256 * 1024));
        small.connect("127.0.0.1", server.port, Duration::from_secs(1)).await.unwrap();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while small.is_connected().await {
            assert!(tokio::time::Instant::now() < deadline, "a 2 MB element held past a 256 KB limit");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }

        let mut fitted = IndiClient::new();
        let mut blobs = fitted.watch_blobs("CCD", "CCD1");
        fitted.connect("127.0.0.1", server.port, Duration::from_secs(1)).await.unwrap();
        let delivered = blobs.next(Duration::from_secs(5)).await.unwrap().expect("the BLOB within the limit");
        assert_eq!(delivered.data.len(), (2 << 20) / 4 * 3, "2 MB of base64 decoded");
    }

    /// A close on a link that takes no more data (the server hung, its buffers full) gives up
    /// on the queue rather than hold a Disconnect for as long as TCP would.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn closing_a_link_that_takes_no_data_gives_up_on_the_queue() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, _rx) = mpsc::channel(1);
        let connection = IndiConnection::connect("127.0.0.1", port, Duration::from_secs(1), tx, BufferLimit::default()).await.unwrap();
        let (_never_read, _) = listener.accept().await.unwrap();
        let huge = GetProperties { version: "x".repeat(4 << 20), device: None, name: None };
        for _ in 0..20 {
            connection.send_message(&huge).await.unwrap();
        }

        let started = std::time::Instant::now();
        connection.close().await;
        let took = started.elapsed();
        assert!(took >= CLOSE_DRAIN && took < CLOSE_DRAIN + Duration::from_secs(1), "{took:?}");
        assert!(matches!(connection.send_message(&huge).await, Err(IndiError::Disconnected)));
    }

    /// Both ways a link goes quiet: idle (keepalive), and with a write in flight, when TCP
    /// sends no keepalive probe.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_dead_link_is_given_up_within_a_minute_idle_or_not() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let stream = TcpStream::connect(listener.local_addr().unwrap()).await.unwrap();
        keep_alive(&stream);
        let socket = socket2::SockRef::from(&stream);
        assert!(socket.keepalive().unwrap());
        let probing = KEEPALIVE_INTERVAL * socket.tcp_keepalive_retries().unwrap();
        assert!(KEEPALIVE_IDLE + probing <= Duration::from_secs(60), "{probing:?}");
        assert_eq!(socket.tcp_user_timeout().unwrap(), Some(UNACKNOWLEDGED_LIMIT));
    }

    /// `connect` takes a (host, port) pair: "host:port" cannot name an IPv6 address.
    #[tokio::test]
    async fn an_ipv6_address_connects() {
        // A host without IPv6 loopback (some CI containers) has nothing to connect to.
        let Ok(listener) = tokio::net::TcpListener::bind("[::1]:0").await else { return };
        let port = listener.local_addr().unwrap().port();
        let (tx, _rx) = mpsc::channel(1);
        let connected = IndiConnection::connect("::1", port, Duration::from_secs(1), tx, BufferLimit::default()).await;
        assert!(connected.is_ok(), "{:?}", connected.err());
    }
}
