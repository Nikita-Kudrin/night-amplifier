use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use lz4_flex::decompress_size_prepended;
use night_amplifier::frame::Frame;
use night_amplifier::render::display::testing::to_ready_frame;
use night_amplifier::render::display::{frame_to_rgb8_downsampled, RenderReadyFrame};
use night_amplifier::session::state::CaptureSettings;
use night_amplifier::session::encoding::{encode_rgb8_lz4, encode_rgb8_lz4_chunked};
use night_amplifier::PixelFormat;
use serial_test::serial;

use crate::integration::common::FIXTURES_DIR;
use crate::integration::image_loading::load_tiff;

#[test]
#[serial]
#[ignore = "integration test - run with: cargo test --test integration_pipeline -- --ignored --test-threads=1"]
fn test_encode_imx464_no_downsample() {
    println!("\n=== Encoding Test: IMX464 No Downsample ===\n");
    let width = 2712;
    let height = 1538;
    let frame = Frame::zeros(width, height, 3).unwrap();

    let encoded = encode_rgb8_lz4(&to_ready_frame(&frame), 3840, 2160).unwrap();
    let enc_width = u32::from_le_bytes([encoded[4], encoded[5], encoded[6], encoded[7]]);
    let enc_height = u32::from_le_bytes([encoded[8], encoded[9], encoded[10], encoded[11]]);

    // IMX464 should not be downsampled since it is < 3840x2160
    assert_eq!(enc_width as usize, width);
    assert_eq!(enc_height as usize, height);

    let decompressed = decompress_size_prepended(&encoded[16..]).unwrap();
    assert_eq!(decompressed.len(), width * height * 3);
}

#[test]
#[serial]
#[ignore = "integration test - run with: cargo test --test integration_pipeline -- --ignored --test-threads=1"]
fn test_encode_8k_downsamples_to_4k() {
    println!("\n=== Encoding Test: 8K Downsamples to 4K ===\n");
    let width = 7680;
    let height = 4320;
    let mut frame = Frame::zeros(width, height, 3).unwrap();

    // Set a known pattern to verify downsampling math
    for y in 0..height {
        for x in 0..width {
            frame.set_pixel(x, y, 0, 0.5);
        }
    }

    let encoded = encode_rgb8_lz4(&to_ready_frame(&frame), 3840, 2160).unwrap();
    let enc_width = u32::from_le_bytes([encoded[4], encoded[5], encoded[6], encoded[7]]);
    let enc_height = u32::from_le_bytes([encoded[8], encoded[9], encoded[10], encoded[11]]);

    // 8K should be downsampled by 2x to 4K (3840x2160)
    assert_eq!(enc_width as usize, 3840);
    assert_eq!(enc_height as usize, 2160);

    let decompressed = decompress_size_prepended(&encoded[16..]).unwrap();
    assert_eq!(decompressed.len(), 3840 * 2160 * 3);

    // The average of 0 and 1 should be around 0.5 (which scales to ~128)
    let val = decompressed[0];
    assert!((val as i32 - 128).abs() <= 1);
}

#[test]
#[serial]
#[ignore = "integration test - run with: cargo test --test integration_pipeline -- --ignored --test-threads=1"]
fn test_lz4_payload_preserves_channel_order() {
    println!("\n=== Encoding Test: LZ4 payload channel order ===\n");
    let (width, height) = (64usize, 32usize);

    // Distinct constant channels: any layout mix-up shows up immediately.
    let mut frame = Frame::zeros(width, height, 3).unwrap();
    for y in 0..height {
        for x in 0..width {
            frame.set_pixel(x, y, 0, 0.0);
            frame.set_pixel(x, y, 1, 0.5);
            frame.set_pixel(x, y, 2, 1.0);
        }
    }

    let encoded = encode_rgb8_lz4(&to_ready_frame(&frame), 3840, 2160).unwrap();
    let decompressed = decompress_size_prepended(&encoded[16..]).unwrap();
    assert_eq!(decompressed.len(), width * height * 3);

    for i in 0..(width * height) {
        let px = (
            decompressed[i * 3],
            decompressed[i * 3 + 1],
            decompressed[i * 3 + 2],
        );
        assert_eq!(
            px,
            (0u8, 128u8, 255u8),
            "LZ4 payload pixel {i} is {px:?}; the SA08 payload must be interleaved RGB8"
        );
    }

    let spread = crate::integration::common::mean_chroma_spread_rgb8(&decompressed, width, height);
    crate::integration::common::assert_has_chroma(spread, "LZ4 payload");
    println!("  Channel order preserved, chroma spread {:.2}", spread);
}

// ============================================================================
// Live-view streaming baseline on real fixtures
// ============================================================================

/// Fixture sets used for the streaming baseline (raw mono Bayer frames).
const BASELINE_FIXTURE_PREFIXES: &[&str] = &["35mm", "130mm", "250mm"];

/// Assumed effective network throughput for the implied-fps column (megabits/s).
const BASELINE_NETWORK_MBPS: f64 = 60.0;

const ENCODE_TIMING_ITERATIONS: u32 = 5;

fn baseline_fixture_dirs() -> Vec<PathBuf> {
    // Ensure fixtures are downloaded from Google Drive. Under nextest
    // partitioning this file may run in a shard with no other test that
    // downloads fixtures first, so it has to do it itself.
    crate::integration::common::ensure_fixtures_sync();

    let fixtures = Path::new(FIXTURES_DIR);
    let mut dirs: Vec<PathBuf> = fs::read_dir(fixtures)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .map(|name| {
                    BASELINE_FIXTURE_PREFIXES
                        .iter()
                        .any(|p| name.starts_with(p))
                })
                .unwrap_or(false)
        })
        .collect();
    dirs.sort();
    dirs
}

/// Loads a grayscale PNG as a raw Bayer frame, matching the simulated-camera loader.
fn load_png_mono(path: &Path) -> Result<Frame, String> {
    let file = fs::File::open(path).map_err(|e| format!("open {:?}: {}", path, e))?;
    let decoder = png::Decoder::new(std::io::BufReader::new(file));
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("read PNG info {:?}: {}", path, e))?;
    let mut buf = vec![0u8; reader.output_buffer_size().unwrap()];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("decode PNG {:?}: {}", path, e))?;

    let (width, height) = (info.width as usize, info.height as usize);
    let bytes = &buf[..info.buffer_size()];
    match (info.color_type, info.bit_depth) {
        (png::ColorType::Grayscale, png::BitDepth::Sixteen) => {
            Frame::from_raw(bytes, width, height, 1, PixelFormat::Bayer16Be)
        }
        (png::ColorType::Grayscale, png::BitDepth::Eight) => {
            Frame::from_raw(bytes, width, height, 1, PixelFormat::Bayer8)
        }
        (ct, bd) => {
            return Err(format!(
                "unsupported PNG format {:?}/{:?} in {:?}",
                ct, bd, path
            ))
        }
    }
    .map_err(|e| format!("create frame from {:?}: {}", path, e))
}

/// Loads the first frame (sorted by name) of a fixture directory.
fn load_first_fixture_frame(dir: &Path) -> Option<(PathBuf, Frame)> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            matches!(
                path.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_lowercase())
                    .as_deref(),
                Some("png") | Some("tif") | Some("tiff")
            )
        })
        .collect();
    files.sort();
    let path = files.into_iter().next()?;

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase());
    let frame = match ext.as_deref() {
        Some("png") => load_png_mono(&path),
        _ => load_tiff(&path).map(|img| img.frame),
    };

    match frame {
        Ok(frame) => Some((path, frame)),
        Err(e) => {
            println!("  Failed to load {:?}: {}", path, e);
            None
        }
    }
}

/// `frame` as the render task hands a live view frame to the encoders, at `settings`.
fn live_ready(frame: &Frame, settings: &CaptureSettings) -> RenderReadyFrame {
    let mut frame = frame.clone();
    let plugins = night_amplifier::plugins::Plugins::installed();
    night_amplifier::session::capture::pipeline::process_preview_frame(&mut frame, settings, &plugins)
        .expect("preview render failed")
        .into_ready(std::sync::Arc::new(frame), None, None)
}

/// Encodes once for size, then times `ENCODE_TIMING_ITERATIONS` runs.
/// Returns (avg_ms, encoded_wire_bytes).
fn time_encode(ready: &RenderReadyFrame, chunks: usize) -> (f64, usize) {
    let encoded = encode_rgb8_lz4_chunked(ready, chunks, 3840, 2160).expect("encode failed");
    let size = encoded.len();

    let start = Instant::now();
    for _ in 0..ENCODE_TIMING_ITERATIONS {
        let _ = encode_rgb8_lz4_chunked(ready, chunks, 3840, 2160).expect("encode failed");
    }
    let avg_ms = start.elapsed().as_secs_f64() * 1000.0 / ENCODE_TIMING_ITERATIONS as f64;
    (avg_ms, size)
}

struct BaselineRow {
    name: String,
    width: usize,
    height: usize,
    raw_rgb8_bytes: usize,
    linear_wire_bytes: usize,
    stretched_wire_bytes: usize,
    render_ms: f64,
    encode_ms_live: f64,
    encode_ms_stacking: f64,
}

/// Baseline for the current live-view streaming path on real capture data.
///
/// The production render task's calls at default settings: preview render, then
/// `encode_rgb8_lz4_chunked` (tone curve + f32→RGB8 + LZ4 inside). Reports wire size, compression ratio and implied fps on a saturated link.
#[test]
#[serial]
#[ignore = "integration test - run with: cargo test --release --test integration_pipeline -- --ignored --test-threads=1"]
fn baseline_live_view_stream_encoding() {
    println!("\n=== Live View Streaming Baseline (current RGB8+LZ4 approach) ===\n");

    let dirs = baseline_fixture_dirs();
    if dirs.is_empty() {
        println!(
            "No baseline fixture sets found in {}. Skipping.",
            FIXTURES_DIR
        );
        return;
    }

    // Mirror render_task chunk selection: max parallelism live, 1 while stacking
    let live_chunks = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(2, 8);

    let mut rows: Vec<BaselineRow> = Vec::new();

    for dir in dirs {
        let name = dir
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let Some((path, frame)) = load_first_fixture_frame(&dir) else {
            println!("{}: no loadable frame, skipping", name);
            continue;
        };
        println!(
            "{} ({:?}, {}x{}, {} ch)",
            name,
            path.file_name().unwrap_or_default(),
            frame.width(),
            frame.height(),
            frame.channels()
        );

        // Encode of the *linear* (unstretched) frame — isolates how much the
        // stretch costs in LZ4 compressibility.
        let linear_encoded =
            encode_rgb8_lz4_chunked(&to_ready_frame(&frame), live_chunks, 3840, 2160).expect("linear encode");

        // Preview render with default capture settings (live-view path): the measuring and the
        // linear stages. The tone curve is the encoders'.
        let render_start = Instant::now();
        let preview = live_ready(&frame, &CaptureSettings::default());
        let render_ms = render_start.elapsed().as_secs_f64() * 1000.0;

        let (encode_ms_live, stretched_wire_bytes) = time_encode(&preview, live_chunks);
        let (encode_ms_stacking, _) = time_encode(&preview, 1);

        rows.push(BaselineRow {
            name,
            width: frame.width(),
            height: frame.height(),
            raw_rgb8_bytes: frame.width() * frame.height() * 3,
            linear_wire_bytes: linear_encoded.len(),
            stretched_wire_bytes,
            render_ms,
            encode_ms_live,
            encode_ms_stacking,
        });
    }

    if rows.is_empty() {
        println!("No fixture sets produced results.");
        return;
    }

    let network_bytes_per_sec = BASELINE_NETWORK_MBPS * 1e6 / 8.0;
    println!(
        "\n--- Baseline Summary ({} chunks live / 1 chunk stacking) ---\n",
        live_chunks
    );
    println!(
        "{:<38} {:>10} {:>11} {:>11} {:>7} {:>9} {:>9} {:>10} {:>9}",
        "fixture",
        "dims",
        "rawRGB8 MB",
        "wire MB",
        "ratio",
        "linear MB",
        "render ms",
        "encode ms",
        "fps@60Mb"
    );
    for r in &rows {
        let mb = |b: usize| b as f64 / 1e6;
        println!(
            "{:<38} {:>10} {:>11.2} {:>11.2} {:>7.2} {:>9.2} {:>9.1} {:>10.1} {:>9.2}",
            r.name,
            format!("{}x{}", r.width, r.height),
            mb(r.raw_rgb8_bytes),
            mb(r.stretched_wire_bytes),
            r.raw_rgb8_bytes as f64 / r.stretched_wire_bytes as f64,
            mb(r.linear_wire_bytes),
            r.render_ms,
            r.encode_ms_live,
            network_bytes_per_sec / r.stretched_wire_bytes as f64,
        );
    }
    println!(
        "\nencode ms = SA09 encode (tone curve + f32→RGB8 + LZ4), avg of {} runs, live chunk count.",
        ENCODE_TIMING_ITERATIONS
    );
    for r in &rows {
        println!(
            "{:<38} 1-chunk (stacking) encode: {:.1} ms",
            r.name, r.encode_ms_stacking
        );
    }
    println!(
        "\nfps@60Mb = frames/s that fit through a {} Mb/s link at the measured wire size.",
        BASELINE_NETWORK_MBPS
    );
    println!("=== Baseline Complete ===\n");
}

// ============================================================================
// Candidate probe: lossy JPEG vs the LZ4 baseline on the same fixtures
// ============================================================================

/// 2x2 box downsample of an RGB8 buffer (probe-only, approximates a
/// phone-resolution stream at half linear resolution).
fn downsample_rgb8_2x2(rgb8: &[u8], width: usize, height: usize) -> (Vec<u8>, usize, usize) {
    let out_w = width / 2;
    let out_h = height / 2;
    let mut out = vec![0u8; out_w * out_h * 3];
    for y in 0..out_h {
        for x in 0..out_w {
            for c in 0..3 {
                let sum: u32 = [(0, 0), (1, 0), (0, 1), (1, 1)]
                    .iter()
                    .map(|&(dx, dy)| rgb8[((y * 2 + dy) * width + x * 2 + dx) * 3 + c] as u32)
                    .sum();
                out[(y * out_w + x) * 3 + c] = (sum / 4) as u8;
            }
        }
    }
    (out, out_w, out_h)
}

/// Encodes RGB8 as JPEG at `quality`, returns (avg_ms, bytes).
fn time_jpeg(rgb8: &[u8], width: usize, height: usize, quality: u8) -> (f64, usize) {
    use image::codecs::jpeg::JpegEncoder;
    use image::ExtendedColorType;

    let encode = || {
        let mut out = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(&mut out, quality);
        encoder
            .encode(rgb8, width as u32, height as u32, ExtendedColorType::Rgb8)
            .expect("jpeg encode failed");
        out
    };

    let size = encode().len();
    let start = Instant::now();
    for _ in 0..ENCODE_TIMING_ITERATIONS {
        let _ = encode();
    }
    let avg_ms = start.elapsed().as_secs_f64() * 1000.0 / ENCODE_TIMING_ITERATIONS as f64;
    (avg_ms, size)
}

/// Probes lossy JPEG (already a dependency via the `image` crate) against the
/// LZ4 baseline on the same rendered fixtures: full resolution at q90/q80 and
/// half resolution at q80 (phone-screen scenario).
#[test]
#[serial]
#[ignore = "integration test - run with: cargo test --release --test integration_pipeline -- --ignored --test-threads=1"]
fn probe_jpeg_encoding_candidates() {
    println!("\n=== Candidate Probe: JPEG vs RGB8+LZ4 baseline ===\n");

    let dirs = baseline_fixture_dirs();
    if dirs.is_empty() {
        println!(
            "No baseline fixture sets found in {}. Skipping.",
            FIXTURES_DIR
        );
        return;
    }

    let live_chunks = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(2, 8);
    let network_bytes_per_sec = BASELINE_NETWORK_MBPS * 1e6 / 8.0;

    println!(
        "{:<38} {:>16} {:>10} {:>10} {:>9}",
        "fixture", "candidate", "size MB", "enc ms", "fps@60Mb"
    );

    for dir in dirs {
        let name = dir
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let Some((_, frame)) = load_first_fixture_frame(&dir) else {
            println!("{}: no loadable frame, skipping", name);
            continue;
        };

        let preview = live_ready(&frame, &CaptureSettings::default());
        let (rgb8, w, h) = frame_to_rgb8_downsampled(&preview, u32::MAX, u32::MAX).expect("render failed");
        let (w, h) = (w as usize, h as usize);

        let (lz4_ms, lz4_size) = time_encode(&preview, live_chunks);
        let (half_rgb8, half_w, half_h) = downsample_rgb8_2x2(&rgb8, w, h);

        let candidates: Vec<(String, f64, usize)> = vec![
            (format!("LZ4 {}x{}", w, h), lz4_ms, lz4_size),
            {
                let (ms, size) = time_jpeg(&rgb8, w, h, 90);
                (format!("JPEG q90 {}x{}", w, h), ms, size)
            },
            {
                let (ms, size) = time_jpeg(&rgb8, w, h, 80);
                (format!("JPEG q80 {}x{}", w, h), ms, size)
            },
            {
                let (ms, size) = time_jpeg(&half_rgb8, half_w, half_h, 80);
                (format!("JPEG q80 {}x{}", half_w, half_h), ms, size)
            },
        ];

        for (label, ms, size) in candidates {
            println!(
                "{:<38} {:>16} {:>10.2} {:>10.1} {:>9.2}",
                name,
                label,
                size as f64 / 1e6,
                ms,
                network_bytes_per_sec / size as f64,
            );
        }
        println!();
    }

    println!(
        "JPEG = single-threaded `image` crate encoder (pure Rust); libjpeg-turbo would be faster."
    );
    println!("=== Probe Complete ===\n");
}

// ============================================================================
// Render-task stage breakdown
// ============================================================================

/// Times each stage the render task runs per frame, to locate the live-view FPS
/// ceiling once bandwidth is no longer the constraint (e.g. ethernet).
///
/// Production live view: debayered 3-channel frame → `process_preview_frame` (background
/// subtraction off) → per-tier JPEG encode, which applies the tone curve as it resamples.
#[test]
#[serial]
#[ignore = "integration test - run with: cargo test --release --test integration_pipeline -- --ignored --test-threads=1"]
fn probe_render_task_stage_breakdown() {
    use night_amplifier::session::encoding::encode_rgb8_jpeg_bounded;

    println!("\n=== Render Task Stage Breakdown (live view, per frame) ===\n");

    let live_settings = CaptureSettings { background_subtraction: false, ..Default::default() };

    let time_ms = |mut f: Box<dyn FnMut()>| {
        f();
        let start = Instant::now();
        for _ in 0..ENCODE_TIMING_ITERATIONS {
            f();
        }
        start.elapsed().as_secs_f64() * 1000.0 / ENCODE_TIMING_ITERATIONS as f64
    };

    for dir in baseline_fixture_dirs() {
        let name = dir
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let Some((_, bayer)) = load_first_fixture_frame(&dir) else {
            continue;
        };
        let Ok((rgb, _)) = night_amplifier::debayer::debayer_auto(&bayer) else {
            println!("{}: debayer failed, skipping", name);
            continue;
        };

        println!(
            "{} — {}x{} x{} ch",
            name,
            rgb.width(),
            rgb.height(),
            rgb.channels()
        );

        let render_ms = time_ms(Box::new({
            let (rgb, settings) = (rgb.clone(), live_settings.clone());
            move || {
                let _ = live_ready(&rgb, &settings);
            }
        }));
        let clone_ms = time_ms(Box::new({
            let rgb = rgb.clone();
            move || {
                let _ = rgb.clone();
            }
        }));
        let rendered = live_ready(&rgb, &live_settings);

        println!(
            "  preview render (analysis + black point)  {:>8.1} ms   (frame clone alone {:.1} ms)",
            render_ms - clone_ms,
            clone_ms
        );

        for (label, (bw, bh)) in [
            ("Hd1080  (S22)", (1920u32, 1080u32)),
            ("Qhd1440", (2560, 1440)),
            ("Uhd2160 (native here)", (3840, 2160)),
        ] {
            let payload = encode_rgb8_jpeg_bounded(&rendered, bw, bh).unwrap();
            let w = u32::from_le_bytes(payload[4..8].try_into().unwrap());
            let h = u32::from_le_bytes(payload[8..12].try_into().unwrap());
            let ms = time_ms(Box::new({
                let rendered = rendered.clone();
                move || {
                    let _ = encode_rgb8_jpeg_bounded(&rendered, bw, bh).unwrap();
                }
            }));
            let mbits = payload.len() as f64 * 8.0 / 1e6;
            println!(
                "  tier {:<22} {:>4}x{:<4} {:>7.1} ms  {:>6.2} MB   link-bound {:>5.1} fps @ {} Mb/s",
                label,
                w,
                h,
                ms,
                payload.len() as f64 / 1e6,
                BASELINE_NETWORK_MBPS / mbits,
                BASELINE_NETWORK_MBPS as u32
            );
        }
    }

    println!("=== Breakdown Complete ===\n");
}
