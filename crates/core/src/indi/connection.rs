//! INDI Connection

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tracing::{error, warn};

use crate::indi::error::{IndiError, Result};
use crate::indi::xml::{parse_message, serialize_message, IndiMessage};
use crate::indi::xml_stream::ElementStream;

const READ_BUFFER_SIZE: usize = 65536; // 64KB chunks
/// What an element in flight may hold until a camera says its frames are larger
/// ([`BufferLimit::fit_frame`]).
pub const DEFAULT_BUFFER_LIMIT: usize = 100 * 1024 * 1024;
/// Elements above this are parsed on a blocking thread: a frame BLOB's base64 copy takes
/// tens of milliseconds, too long for a runtime worker.
const BLOCKING_PARSE_THRESHOLD: usize = 1 << 20;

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

#[derive(Debug, Clone)]
pub struct IndiConnection {
    sender: mpsc::Sender<String>,
}

impl IndiConnection {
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

        let (mut read_half, mut write_half) = stream.into_split();
        let (tx, mut rx) = mpsc::channel::<String>(100);

        // Writer task
        tokio::spawn(async move {
            while let Some(msg) = rx.recv().await {
                if let Err(e) = write_half.write_all(msg.as_bytes()).await {
                    error!("INDI connection write error: {}", e);
                    break;
                }
                if let Err(e) = write_half.write_all(b"\n").await {
                    error!("INDI connection write error: {}", e);
                    break;
                }
            }
        });

        // Reader task
        tokio::spawn(async move {
            let mut stream = ElementStream::new();
            let mut read_buf = [0u8; READ_BUFFER_SIZE];

            loop {
                match read_half.read(&mut read_buf).await {
                    Ok(0) => {
                        // EOF
                        let _ = message_tx.send(Err(IndiError::Disconnected)).await;
                        break;
                    }
                    Ok(n) => {
                        stream.push(&read_buf[..n]);
                        Self::forward_elements(stream.drain(), &message_tx).await;
                        if stream.pending().len() > limit.get() {
                            error!(limit = limit.get(), "INDI element exceeded the buffer limit, dropping connection");
                            let _ = message_tx.send(Err(IndiError::Disconnected)).await;
                            break;
                        }
                    }
                    Err(e) => {
                        error!("INDI connection read error: {}", e);
                        let _ = message_tx.send(Err(IndiError::Network(e))).await;
                        break;
                    }
                }
            }
        });

        Ok(Self { sender: tx })
    }

    pub async fn send_message<T: serde::Serialize>(&self, msg: &T) -> Result<()> {
        let xml = serialize_message(msg)?;
        self.sender
            .send(xml)
            .await
            .map_err(|_| IndiError::Disconnected)?;
        Ok(())
    }

    async fn forward_elements(elements: Vec<String>, message_tx: &mpsc::Sender<Result<IndiMessage>>) {
        for xml in elements {
            let parsed = if xml.len() > BLOCKING_PARSE_THRESHOLD {
                tokio::task::spawn_blocking(move || (parse_message(&xml), xml)).await
            } else {
                Ok((parse_message(&xml), xml))
            };
            match parsed {
                Ok((Ok(msg), _)) => {
                    let _ = message_tx.send(Ok(msg)).await;
                }
                Ok((Err(e), xml)) => warn!("Failed to parse INDI message: {} (XML: {:.100})", e, xml),
                Err(e) => error!("INDI message parse task failed: {e}"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::indi::client::IndiClient;
    use crate::indi::testing::{FakeIndiServer, FakeReply};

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
        assert_eq!(delivered.value.trim().len(), 2 << 20);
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
