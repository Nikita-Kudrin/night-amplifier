use criterion::{criterion_group, criterion_main, BatchSize, Criterion, SamplingMode};
use night_amplifier::frame::Frame;
use night_amplifier::render::autostretch::prepare_auto_stretch_frame_with_stats;
use night_amplifier::render::display::frame_to_rgb8_downsampled;
use night_amplifier::render::display::testing::to_ready_frame_with_stretch;
use night_amplifier::render::stretch::cached_scale_lut;
use night_amplifier::render::{ShadowFloor, ToneMappingAlgorithm};
use night_amplifier::{compute_image_stats, AutoStretchConfig};
use std::hint::black_box;
use std::time::Duration;

// A kernel that mutates in place gets its input from `iter_batched_ref`, never cloned inside
// `b.iter`: a 2712x1538x3 `Frame::clone` costs ~14 ms alone. Each setup builds a `Vec` of
// `REPS` clones, sized to clear the ~100 ms floor (below that, thermal noise swamps a real
// regression); that setup cost is why `scale_lut_benchmark` has its own binary.
fn create_test_frame(width: usize, height: usize, channels: usize) -> Frame {
    let mut frame = Frame::zeros(width, height, channels).unwrap();
    // Fill with some gradient data
    for y in 0..height {
        for x in 0..width {
            for c in 0..channels {
                let value =
                    0.1 + (x as f32 / width as f32) * 0.2 + (y as f32 / height as f32) * 0.1;
                frame.set_pixel(x, y, c, value);
            }
        }
    }
    frame
}

/// What a fresh frame costs before the encoders: its statistics, the solve and the black point.
fn bench_auto_stretch(c: &mut Criterion) {
    let frame = create_test_frame(2712, 1538, 3);
    let stretch_config = AutoStretchConfig::default().with_tone_mapping(ToneMappingAlgorithm::Mtf);

    let mut group = c.benchmark_group("auto_stretch");
    // Every case here is >= 100 ms, and criterion's default linear scheme wants
    // 1+2+...+10 = 55 iterations per case. Flat keeps each inside its 2 s budget.
    group.sampling_mode(SamplingMode::Flat);
    group.sample_size(10);
    group.warm_up_time(Duration::from_millis(200));
    group.measurement_time(Duration::from_secs(2));

    const REPS: usize = 16;
    group.bench_function(format!("prepare_x{}", REPS), |b| {
        b.iter_batched_ref(
            || vec![frame.clone(); REPS],
            |frames| {
                for test_frame in frames.iter_mut() {
                    let stats = compute_image_stats(test_frame).unwrap();
                    prepare_auto_stretch_frame_with_stats(black_box(test_frame), stretch_config, &stats).unwrap();
                }
            },
            BatchSize::LargeInput,
        )
    });

    group.finish();
}

/// The tone curve as every viewer gets it: read from the table row by row while the encoder
/// expands the frame to RGB8 at its own size.
fn bench_tone_curve(c: &mut Criterion) {
    let frame = create_test_frame(2712, 1538, 3);
    let table = cached_scale_lut(ToneMappingAlgorithm::Mtf, 0.15, None, ShadowFloor::NONE);
    let ready = to_ready_frame_with_stretch(&frame, 0.05, table);

    let mut group = c.benchmark_group("tone_curve");
    group.sampling_mode(SamplingMode::Flat);
    group.sample_size(10);
    group.warm_up_time(Duration::from_millis(200));
    group.measurement_time(Duration::from_secs(2));

    const REPS: usize = 20;
    group.bench_function(format!("native_x{}", REPS), |b| {
        b.iter(|| {
            for _ in 0..REPS {
                black_box(frame_to_rgb8_downsampled(black_box(&ready), u32::MAX, u32::MAX).unwrap());
            }
        })
    });

    group.finish();
}

/// The stage that dominated the preview pipeline before it was made planar and parallel.
///
/// Unlike the groups above, this reads the frame rather than mutating it, using the cheap
/// `REPS`-repeat route (`debayer_benchmark`) instead of `iter_batched_ref` over clones — no
/// 50 MB of setup per sample, which is why a fourth group fits this binary's ~30 s budget.
///
/// Both configurations are kept because they're a real choice, not a before/after: exact is
/// what the pipeline calls today, sampled is what it would call if the drift is acceptable.
fn bench_white_balance_grid(c: &mut Criterion) {
    use night_amplifier::render::{compute_white_balance_grid_with_config, WhiteBalanceConfig};

    let frame = create_test_frame(2712, 1538, 3);

    let mut group = c.benchmark_group("white_balance_grid");
    group.sampling_mode(SamplingMode::Flat);
    group.sample_size(10);
    // 100 ms rather than the 200 ms above: these cases read the frame instead of cloning
    // it, so warm-up here is pure measurement and does not need to amortise a setup cost.
    // The four groups in this binary together sit right on the ~30 s budget.
    group.warm_up_time(Duration::from_millis(100));
    group.measurement_time(Duration::from_millis(1500));

    // ~27 ms per call, so 4 repeats clears ~108 ms.
    const EXACT_REPS: usize = 4;
    group.bench_function(format!("exact_x{}", EXACT_REPS), |b| {
        b.iter(|| {
            for _ in 0..EXACT_REPS {
                let _ = compute_white_balance_grid_with_config(
                    black_box(&frame),
                    16,
                    25.0,
                    WhiteBalanceConfig::exact(),
                );
            }
        })
    });

    // A 16x16 grid over 2712x1538 gives 169x96 blocks, so a 4096 budget is the first
    // power of two that actually forces a stride (2, for 85x48 = 4080 samples). 16_384
    // does not: it sits just above the 16_224-pixel block, takes the exact path, and
    // measured identically to the case above — which is how the constant got fixed.
    // ~2.0 ms per call, so 50 repeats clears ~100 ms.
    const SAMPLED_REPS: usize = 50;
    group.bench_function(format!("sampled_4k_x{}", SAMPLED_REPS), |b| {
        b.iter(|| {
            for _ in 0..SAMPLED_REPS {
                let _ = compute_white_balance_grid_with_config(
                    black_box(&frame),
                    16,
                    25.0,
                    WhiteBalanceConfig::sampled(4096),
                );
            }
        })
    });

    group.finish();
}

criterion_group!(
    benches,
    bench_auto_stretch,
    bench_tone_curve,
    bench_white_balance_grid
);
criterion_main!(benches);
