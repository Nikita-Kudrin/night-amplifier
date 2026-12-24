//! Tests for auto-stretch and rendering pipeline.

use night_amplifier::render::testing::render_rgb8;
use night_amplifier::render::RenderPipelineConfig;
use night_amplifier::{AutoStretchConfig, Frame};
use serial_test::serial;

use crate::integration::image_loading::load_all_fixture_images;

/// Test just the stretching pipeline on a single image
#[test]
#[serial]
#[ignore = "integration test - run with: cargo test --test integration_pipeline -- --ignored --test-threads=1"]
fn test_stretch_pipeline_single_image() {
    println!("\n=== Single Image Stretch Test ===\n");

    let images = load_all_fixture_images();

    if images.is_empty() {
        println!("No test images found. Skipping test.\n");
        return;
    }

    let img = &images[0];
    println!(
        "Testing stretch on: {:?}\n",
        img.path.file_name().unwrap_or_default()
    );

    // Test different stretch presets
    let presets = [
        ("Default", AutoStretchConfig::default()),
        ("Dark Sky", AutoStretchConfig::dark_sky()),
        ("Preserve Faint", AutoStretchConfig::preserve_faint()),
        ("Light Polluted", AutoStretchConfig::light_polluted()),
    ];

    for (name, stretch) in presets {
        let config = RenderPipelineConfig::new().with_stretch_config(stretch).with_contrast(false);
        let rendered = render_rgb8(&img.frame, &config).unwrap_or_else(|e| panic!("{name} preset: {e}"));
        let solve = rendered.solve.expect("auto-stretch is on");
        let (sky, wanted) = (f32::from(rendered.median(1)) / 255.0, solve.target_background);
        println!("{name} preset: stretch factor {:.4}, sky {sky:.3} of {wanted:.3} wanted", solve.stretch_factor);
        assert!((sky - wanted).abs() < 0.06, "{name} preset: the sky is at {sky:.3}, {wanted:.3} was asked for");
    }

    println!("=== Stretch Test Complete ===\n");
}

/// Verify that the pipeline handles edge cases gracefully
#[test]
#[serial]
#[ignore = "integration test - run with: cargo test --test integration_pipeline -- --ignored --test-threads=1"]
fn test_pipeline_edge_cases() {
    println!("\n=== Edge Case Tests ===\n");

    // Test with synthetic data when no real images available
    println!("Testing with synthetic 100x100 image...");

    // Create a simple synthetic image with some structure
    let width = 100;
    let height = 100;
    let channels = 3;

    let mut frame = Frame::zeros(width, height, channels).expect("Failed to create test frame");

    // Add a gradient background
    for y in 0..height {
        for x in 0..width {
            let base = (y as f32 / height as f32) * 0.1; // Gradient
            frame.set_pixel(x, y, 0, base + 0.05);
            frame.set_pixel(x, y, 1, base + 0.04);
            frame.set_pixel(x, y, 2, base + 0.06);
        }
    }

    // Add a few synthetic "stars" (bright points)
    let star_positions = [(25, 25), (50, 50), (75, 75), (30, 70), (70, 30)];
    for (x, y) in star_positions {
        for c in 0..channels {
            frame.set_pixel(x, y, c, 0.8);
            // Add some blur around the star
            for dx in -1i32..=1 {
                for dy in -1i32..=1 {
                    let nx = (x as i32 + dx).clamp(0, width as i32 - 1) as usize;
                    let ny = (y as i32 + dy).clamp(0, height as i32 - 1) as usize;
                    let current = frame.get_pixel(nx, ny, c);
                    frame.set_pixel(nx, ny, c, current.max(0.4));
                }
            }
        }
    }

    // Test statistics
    let stats = night_amplifier::compute_image_stats(&frame).expect("Failed to compute stats");
    println!("  Stats computed - mean median: {:.4}", stats.mean_median());

    // Test star detection
    let detector = night_amplifier::StarDetector::new(
        night_amplifier::DetectionConfig::default().with_sigma(3.0),
    );
    let stars = detector.detect(&frame).expect("Failed to detect stars");
    println!("  Detected {} stars", stars.len());

    // Test rendering, stretched and as it is
    let stretched = render_rgb8(&frame, &RenderPipelineConfig::new()).expect("Failed to stretch");
    assert!(stretched.median(1) > 0 && stretched.median(1) < 255, "the sky is at {}", stretched.median(1));
    let plain = RenderPipelineConfig::new().with_auto_stretch(false).with_contrast(false);
    let rgb8 = render_rgb8(&frame, &plain).expect("Failed to render").rgb;

    assert_eq!(rgb8.len(), width * height * 3);

    // The synthetic background is B > R > G by construction. Rendering must preserve
    // that ordering; a planar-read-as-interleaved render flattens it, because each
    // output pixel becomes three adjacent samples of the same channel.
    let bg = (10usize, 10usize);
    let src = (
        frame.get_pixel(bg.0, bg.1, 0),
        frame.get_pixel(bg.0, bg.1, 1),
        frame.get_pixel(bg.0, bg.1, 2),
    );
    assert!(
        src.2 > src.0 && src.0 > src.1,
        "fixture invariant: expected B > R > G, got {src:?}"
    );

    let idx = (bg.1 * width + bg.0) * 3;
    let out = (rgb8[idx], rgb8[idx + 1], rgb8[idx + 2]);
    assert!(
        out.2 >= out.0 && out.0 >= out.1,
        "the render lost the channel ordering: frame {src:?} -> rgb8 {out:?}"
    );

    println!("\n=== Edge Case Tests Complete ===\n");
}

#[test]
#[serial]
#[ignore = "integration test - run with: cargo test --test integration_pipeline -- --ignored --test-threads=1"]
fn test_eyepiece_intensity_metrics() {
    println!("\n=== Eyepiece Intensity Metrics Test ===\n");

    let images = load_all_fixture_images();
    if images.is_empty() {
        println!("No test images found. Skipping test.\n");
        return;
    }

    // Find a deep sky image for realistic testing
    let img = images
        .iter()
        .find(|i| i.path.to_string_lossy().contains("deep_sky"))
        .unwrap_or(&images[0]);
    println!(
        "Testing metrics on: {:?}",
        img.path.file_name().unwrap_or_default()
    );

    // The preview at `intensity` as a viewer gets it, and the mean of its channel medians.
    let mean_median_at = |intensity: f32| {
        let mut settings = night_amplifier::session::state::CaptureSettings {
            auto_stretch: true,
            ..Default::default()
        };
        settings.eyepiece.intensity = intensity;

        let mut frame = img.frame.clone();
        if frame.channels() == 1 {
            frame = night_amplifier::debayer_auto(&frame).unwrap().0;
        }

        let plugins = night_amplifier::plugins::Plugins::installed();
        let ready = night_amplifier::session::capture::pipeline::process_preview_frame(&mut frame, &settings, &plugins)
            .unwrap()
            .into_ready(std::sync::Arc::new(frame), None, None);
        let (rgb, width, height) =
            night_amplifier::render::display::frame_to_rgb8_downsampled(&ready, u32::MAX, u32::MAX).unwrap();
        if intensity == 0.0 {
            // Darkening draws every difference in, the channels' included: only the plain
            // render has a spread to hold to.
            let spread = crate::integration::common::mean_chroma_spread_rgb8(&rgb, width as usize, height as usize);
            crate::integration::common::assert_has_chroma(spread, "the stretched preview");
        }

        (0..3)
            .map(|c| {
                let mut samples: Vec<u8> = rgb.as_chunks::<3>().0.iter().map(|px| px[c]).collect();
                let middle = samples.len() / 2;
                f32::from(*samples.select_nth_unstable(middle).1) / 3.0
            })
            .sum::<f32>()
    };

    let median_base = mean_median_at(0.0);
    let median_max = mean_median_at(1.0);

    println!("Base config - Median: {:.6}", median_base);
    println!("Max config  - Median: {:.6}", median_max);

    // Validate that background became darker
    assert!(
        median_max < median_base,
        "Expected darker background at max intensity ({} < {})",
        median_max,
        median_base
    );

    println!("=== Eyepiece Intensity Metrics Test Complete ===\n");
}
