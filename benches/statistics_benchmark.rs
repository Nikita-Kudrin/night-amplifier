//! Benchmark for `compute_image_stats` — the robust per-channel median/MAD, run at least
//! once per frame before the stretch is solved. Unbenchmarked, it stayed invisible
//! at 13.3 ms of a 300 ms `render_iteration` in production traces; uncontended it's
//! **3.3 ms** — the traced mean is contention from sharing one rayon pool with stacking,
//! not a slower stage. Separate binary: `render_benchmark` already fills ~28/30 s budget.
//! Cases bracket `max_samples` (shipped 100k / quarter / none) and `full_precision`
//! (**42x** the samples, no gather) — comparing it to `default_100k` isolates the gather
//! from the two `select_nth` passes; the gather was assumed to dominate and does not.

use criterion::{criterion_group, criterion_main, Criterion, SamplingMode, Throughput};
use night_amplifier::{compute_image_stats_with_config, StatsConfig};
use std::hint::black_box;
use std::time::Duration;

mod common;
use common::{create_sky_frame, HEIGHT, WIDTH};

/// The shipped pass is ~0.74 ms, so 144 repeats clear the ~100 ms floor.
const DEFAULT_REPS: usize = 144;

/// A quarter of the samples is ~0.24 ms a pass.
const QUARTER_REPS: usize = 432;

/// `full_precision` reads all 4.2 M pixels of all three planes at ~20 ms a pass.
const FULL_REPS: usize = 6;

fn bench_image_stats(c: &mut Criterion) {
    let frame = create_sky_frame();

    let mut group = c.benchmark_group("image_stats");
    group.sampling_mode(SamplingMode::Flat);
    group.sample_size(10);
    group.warm_up_time(Duration::from_millis(300));
    group.measurement_time(Duration::from_millis(1500));

    let default = StatsConfig::default();

    for (name, config, reps) in [
        ("default_100k", default, DEFAULT_REPS),
        ("sampled_25k", default.with_max_samples(25_000), QUARTER_REPS),
        (
            "full_precision",
            StatsConfig::default().full_precision(),
            FULL_REPS,
        ),
    ] {
        group.throughput(Throughput::Elements((reps * WIDTH * HEIGHT * 3) as u64));
        group.bench_function(format!("{}_x{}", name, reps), |b| {
            b.iter(|| {
                for _ in 0..reps {
                    black_box(compute_image_stats_with_config(black_box(&frame), config).unwrap());
                }
            })
        });
    }

    group.finish();
}

criterion_group!(benches, bench_image_stats);
criterion_main!(benches);
