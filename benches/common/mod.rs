//! The synthetic sky the statistics and preview benchmarks share.

use night_amplifier::frame::Frame;

/// IMX464 resolution — the sensor the rest of the suite is sized against.
pub const WIDTH: usize = 2712;
pub const HEIGHT: usize = 1538;

/// A light-pollution gradient with a colour cast, read noise and a bright object, so every
/// stage has something real to do: a cast to neutralise, a gradient to model, a signal the
/// percentile rejections protect. A constant frame would make `select_nth_unstable`
/// degenerate and measure the wrong thing.
pub fn create_sky_frame() -> Frame {
    let mut frame = Frame::zeros(WIDTH, HEIGHT, 3).unwrap();
    let mut seed = 0xC0FF_EE11u32;
    let mut rand = move || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / 16_777_216.0
    };

    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let grad = 0.02 + 0.06 * (x as f32 / WIDTH as f32) + 0.03 * (y as f32 / HEIGHT as f32);
            let noise = (rand() - 0.5) * 0.01;
            frame.set_pixel(x, y, 0, grad * 1.25 + noise);
            frame.set_pixel(x, y, 1, grad + noise);
            frame.set_pixel(x, y, 2, grad * 0.85 + noise);
        }
    }

    for y in HEIGHT / 3..HEIGHT / 2 {
        for x in WIDTH / 3..WIDTH / 2 {
            for c in 0..3 {
                frame.set_pixel(x, y, c, 0.85);
            }
        }
    }

    frame
}
