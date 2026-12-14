//! Cutting an INDI frame BLOB out of the socket's 64 KB reads (`indi::xml_stream`), the
//! cost every INDI frame pays before it is decoded. A 26 MP 16-bit frame is ~70 MB of
//! base64. Re-scanning from the element's start on each read made this quadratic: a 24 MB
//! BLOB took 2.4 s (dev profile) against 58 ms in one read; resumed, it is linear. Parsing
//! the element (`parse_message`) is measured apart, as it runs once a frame either way, and so
//! is reading the decoded FITS into a frame (`FitsDecoder`), which applies libindi's `BZERO`.

use criterion::{criterion_group, criterion_main, Criterion, SamplingMode, Throughput};
use night_amplifier::camera::BufferPool;
use night_amplifier::indi::fits_decoder::FitsDecoder;
use night_amplifier::indi::xml::parse_message;
use night_amplifier::indi::xml_stream::ElementStream;
use std::hint::black_box;
use std::time::Duration;

/// 6248x4176 at 16 bits, an IMX571: the sensor size EAA's larger cameras ship with.
const FRAME_BYTES: usize = 6248 * 4176 * 2;
const READ: usize = 64 * 1024;
/// Repeats per iteration, so each case runs past ~100 ms (one split is ~65 ms, a parse ~40).
const SPLIT_REPS: usize = 2;
const PARSE_REPS: usize = 3;
/// A decode is ~7.3 ms (release, x86); 29 ms when every sample went through indexing.
const DECODE_REPS: usize = 14;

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
    group.bench_function(format!("parse_26mp_blob_x{PARSE_REPS}"), |b| {
        b.iter(|| {
            for _ in 0..PARSE_REPS {
                black_box(parse_message(black_box(&xml)).expect("a setBLOBVector"));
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

criterion_group!(benches, indi_stream_benchmark);
criterion_main!(benches);
