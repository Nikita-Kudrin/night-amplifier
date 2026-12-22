//! Scripted INDI servers on real local sockets: [`FakeIndiServer`] answers probes and
//! detection, [`FakeCcd`] is a camera driver the client, XML and FITS decoding run against.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::Instant;

mod ccd;
mod frames;
pub mod shapes;
mod wire;
pub use ccd::*;
pub use frames::{fake_ccd_pixels, fits_frame};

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
