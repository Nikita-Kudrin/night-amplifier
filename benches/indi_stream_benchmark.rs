//! An INDI frame BLOB from socket to `RawFrame`, whole (`indi_socket`) and by stage
//! (`indi_stream`): cutting the element out of 64 KB reads (`indi::xml_stream`), parsing it
//! with its base64 decoded straight into a pooled buffer (`indi::blob`), and reading the FITS
//! (`FitsDecoder`, libindi's `BZERO`). A 26 MP 16-bit frame is ~70 MB of base64. Re-scanning
//! from the element's start on each read was quadratic (a 24 MB BLOB took 2.4 s, dev profile).
//! 2026-12-21, x86: the whole path 163 -> 75 ms once the split stopped copying the element and
//! the BLOB stopped passing through a `String` and a second decode buffer.

use criterion::{criterion_group, criterion_main, Criterion, SamplingMode, Throughput};
use night_amplifier::camera::BufferPool;
use night_amplifier::indi::fits_decoder::FitsDecoder;
use night_amplifier::indi::xml::MessageParser;
use night_amplifier::indi::xml_stream::ElementStream;
use std::hint::black_box;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::sync::mpsc;

/// 6248x4176 at 16 bits, an IMX571: the sensor size EAA's larger cameras ship with.
const FRAME_BYTES: usize = 6248 * 4176 * 2;
const READ: usize = 64 * 1024;
/// Repeats per iteration, so each case runs past ~100 ms (a split is ~25 ms, a parse ~29).
const SPLIT_REPS: usize = 4;
const PARSE_REPS: usize = 4;
/// A decode is ~7.3 ms (release, x86); 29 ms when every sample went through indexing.
const DECODE_REPS: usize = 14;
/// One frame over loopback, socket to `RawFrame`, is ~75 ms.
const SOCKET_REPS: usize = 2;

fn blob_xml() -> String {
    let base64_len = FRAME_BYTES.div_ceil(3) * 4;
    let payload: String = (0..base64_len).map(|i| char::from(b'A' + (i % 26) as u8)).collect();
    format!(
        r#"<setBLOBVector device="CCD" name="CCD1" state="Ok"><oneBLOB name="CCD1" size="{FRAME_BYTES}" format=".fits">{payload}</oneBLOB></setBLOBVector>"#
    )
}

/// The frame as libindi sends it: unsigned 16-bit pixels stored signed, `BZERO = 32768`.
fn fits_frame() -> Vec<u8> {
    let records = [
        "SIMPLE  =                    T".to_string(),
        "BITPIX  =                   16".to_string(),
        "NAXIS   =                    2".to_string(),
        format!("NAXIS1  = {:>20}", 6248),
        format!("NAXIS2  = {:>20}", 4176),
        "BZERO   =                32768".to_string(),
        "BSCALE  =                    1".to_string(),
        "END".to_string(),
    ];
    let header: String = records.iter().map(|record| format!("{record:<80}")).collect();
    let mut fits = format!("{header:<2880}").into_bytes();
    fits.extend((0..FRAME_BYTES / 2).flat_map(|i| ((i % 65536) as i32 - 32768).to_be_bytes()[2..].to_vec()));
    fits
}

fn indi_stream_benchmark(c: &mut Criterion) {
    let mut group = c.benchmark_group("indi_stream");
    group.sampling_mode(SamplingMode::Flat);
    group.sample_size(10);
    group.warm_up_time(Duration::from_millis(500));
    group.measurement_time(Duration::from_secs(2));

    let xml = blob_xml();
    group.throughput(Throughput::Bytes((xml.len() * SPLIT_REPS) as u64));
    group.bench_function(format!("split_26mp_blob_in_64k_reads_x{SPLIT_REPS}"), |b| {
        b.iter(|| {
            for _ in 0..SPLIT_REPS {
                let mut stream = ElementStream::new();
                let mut elements = Vec::new();
                for read in xml.as_bytes().chunks(READ) {
                    stream.push(read);
                    elements.extend(stream.drain());
                }
                assert_eq!(elements.len(), 1);
                black_box(elements);
            }
        });
    });
    group.throughput(Throughput::Bytes((xml.len() * PARSE_REPS) as u64));
    let parser = MessageParser::default();
    group.bench_function(format!("parse_and_decode_26mp_blob_x{PARSE_REPS}"), |b| {
        b.iter(|| {
            for _ in 0..PARSE_REPS {
                black_box(parser.parse(black_box(&xml)).expect("a setBLOBVector"));
            }
        });
    });
    let fits = fits_frame();
    let mut pool = BufferPool::new();
    group.throughput(Throughput::Bytes((fits.len() * DECODE_REPS) as u64));
    group.bench_function(format!("decode_26mp_fits_x{DECODE_REPS}"), |b| {
        b.iter(|| {
            for _ in 0..DECODE_REPS {
                let frame = FitsDecoder::parse_fits_buffer(black_box(&fits), &mut pool).expect("a FITS frame");
                black_box(&frame);
            }
        });
    });
    group.finish();
}

/// A server on loopback that writes `frame` once per request, as a driver sends a BLOB.
async fn frame_server(frame: Arc<Vec<u8>>) -> (u16, mpsc::Sender<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a local port");
    let port = listener.local_addr().expect("a bound address").port();
    let (send, mut requests) = mpsc::channel::<()>(1);
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.expect("the client");
        while requests.recv().await.is_some() {
            socket.write_all(&frame).await.expect("the frame written");
        }
    });
    (port, send)
}

/// The whole client path a frame pays after the driver sent it: loopback socket, framing,
/// parse, hand-off to the watcher, base64 and FITS decode into a `RawFrame`.
fn socket_to_raw_frame(c: &mut criterion::BenchmarkGroup<'_, criterion::measurement::WallTime>) {
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("a runtime");
    let message = blob_message(&fits_frame());
    c.throughput(Throughput::Bytes((message.len() * SOCKET_REPS) as u64));
    let (port, request) = runtime.block_on(frame_server(Arc::new(message.into_bytes())));
    let mut client = night_amplifier::indi::IndiClient::new();
    client.fit_frame(6248, 4176, 16);
    runtime.block_on(client.connect("127.0.0.1", port, Duration::from_secs(1))).expect("connected");
    let mut pool = BufferPool::new();
    c.bench_function(format!("socket_to_raw_frame_26mp_x{SOCKET_REPS}"), |b| {
        b.iter(|| {
            for _ in 0..SOCKET_REPS {
                let mut blobs = client.watch_blobs("CCD", "CCD1");
                let blob = runtime.block_on(async {
                    request.send(()).await.expect("the server");
                    blobs.next(Duration::from_secs(10)).await.expect("connected").expect("a frame")
                });
                black_box(FitsDecoder::parse_fits_buffer(blob.data.as_bytes(), &mut pool).expect("a FITS frame"));
            }
        });
    });
}

fn blob_message(fits: &[u8]) -> String {
    use base64::Engine;
    let payload = base64::prelude::BASE64_STANDARD.encode(fits);
    format!(
        "<setBLOBVector device='CCD' name='CCD1' state='Ok'>\n<oneBLOB name='CCD1' size='{}' format='.fits'>\n{payload}\n</oneBLOB>\n</setBLOBVector>\n",
        fits.len()
    )
}

fn indi_socket_benchmark(c: &mut Criterion) {
    let mut group = c.benchmark_group("indi_socket");
    group.sampling_mode(SamplingMode::Flat);
    group.sample_size(10);
    group.warm_up_time(Duration::from_millis(500));
    group.measurement_time(Duration::from_secs(3));
    socket_to_raw_frame(&mut group);
    group.finish();
}

criterion_group!(benches, indi_stream_benchmark, indi_socket_benchmark);
criterion_main!(benches);
