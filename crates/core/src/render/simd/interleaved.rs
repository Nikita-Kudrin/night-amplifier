//! Interleaved-row luminance kernels.
//!
//! These take genuinely interleaved `[R, G, B, R, G, B, ...]` f32 rows, which is what
//! the streaming encoder assembles per row in `render::display`.

use super::{luminance_x4, scale_lut_lookup, scale_lut_lookup_x4};
use crate::render::stretch::{ScaleBasis, ScaleLut};
use crate::frame::luminance;
use wide::f32x4;

/// Runs `lanes` over the row four pixels at a time, each channel its own lane, and stores
/// what it returns clamped to `[0, 1]`; `tail` gets the up to three pixels left over. Always
/// inlined: the kernels below are this loop with their maths in it.
#[inline(always)]
pub fn map_rgb_x4(row: &mut [f32], lanes: impl Fn([f32x4; 3]) -> [f32x4; 3], tail: impl FnOnce(&mut [f32])) {
    let (body, rest) = row.as_chunks_mut::<12>();
    for px in body {
        let lane = |c: usize| f32x4::new([px[c], px[c + 3], px[c + 6], px[c + 9]]);
        let [r, g, b] = lanes([lane(0), lane(1), lane(2)]);
        let store = |v: f32x4| v.max(f32x4::ZERO).min(f32x4::ONE).to_array();
        let (r, g, b) = (store(r), store(g), store(b));
        for k in 0..4 {
            px[3 * k] = r[k];
            px[3 * k + 1] = g[k];
            px[3 * k + 2] = b[k];
        }
    }
    tail(rest);
}

/// Every channel scaled by the pixel's one `scale`, then pulled towards (`color_intensity`
/// under 1) or away from (over 1) its scaled luminance.
#[inline(always)]
fn scaled_x4(rgb: [f32x4; 3], lum: f32x4, scale: f32x4, color_intensity: f32) -> [f32x4; 3] {
    let base_add = lum * scale * f32x4::splat(1.0 - color_intensity);
    let channel_mul = scale * f32x4::splat(color_intensity);
    rgb.map(|v| v * channel_mul + base_add)
}

/// [`scaled_x4`] for one pixel, clamped as the lanes are when they are stored.
#[inline(always)]
fn scaled(pixel: &mut [f32; 3], rgb: [f32; 3], lum: f32, scale: f32, color_intensity: f32) {
    let base_add = lum * scale * (1.0 - color_intensity);
    let channel_mul = scale * color_intensity;
    *pixel = rgb.map(|v| (v * channel_mul + base_add).clamp(0.0, 1.0));
}

/// Tone mapping and contrast through `stretch::cached_scale_lut`'s table, the black point
/// taken off first: one lookup a pixel, by its luminance.
#[inline]
pub fn apply_luminance_scale_lut_simd(
    data: &mut [f32],
    black_point: f32,
    scale_lut: &ScaleLut,
    color_intensity: f32,
) {
    debug_assert_eq!(scale_lut.basis(), ScaleBasis::Luminance);
    let bp = f32x4::splat(black_point);
    map_rgb_x4(
        data,
        |rgb| {
            let rgb = rgb.map(|v| (v - bp).max(f32x4::ZERO));
            let lum = luminance_x4(rgb[0], rgb[1], rgb[2]);
            scaled_x4(rgb, lum, scale_lut_lookup_x4(scale_lut, lum), color_intensity)
        },
        |tail| apply_luminance_scale_lut_scalar(tail, black_point, scale_lut, color_intensity),
    );
}

/// The scalar body of [`apply_luminance_scale_lut_simd`], and its tail.
#[inline]
pub fn apply_luminance_scale_lut_scalar(
    data: &mut [f32],
    black_point: f32,
    scale_lut: &ScaleLut,
    color_intensity: f32,
) {
    debug_assert_eq!(scale_lut.basis(), ScaleBasis::Luminance);
    for pixel in data.as_chunks_mut::<3>().0 {
        let rgb = pixel.map(|v| (v - black_point).max(0.0));
        let lum = luminance(rgb[0], rgb[1], rgb[2]);
        scaled(pixel, rgb, lum, scale_lut_lookup(scale_lut, lum), color_intensity);
    }
}

/// [`apply_luminance_scale_lut_simd`] indexed by each pixel's brightest channel, every channel
/// scaled by that one entry: hue is kept exactly, and no channel passes the curve. No colour
/// intensity: there is no luminance for the channels to be pulled toward.
#[inline]
pub fn apply_max_channel_scale_lut_simd(data: &mut [f32], black_point: f32, scale_lut: &ScaleLut) {
    debug_assert_eq!(scale_lut.basis(), ScaleBasis::MaxChannel);
    let bp = f32x4::splat(black_point);
    map_rgb_x4(
        data,
        |rgb| {
            let [r, g, b] = rgb.map(|v| (v - bp).max(f32x4::ZERO));
            let scale = scale_lut_lookup_x4(scale_lut, r.max(g).max(b));
            [r * scale, g * scale, b * scale]
        },
        |tail| apply_max_channel_scale_lut_scalar(tail, black_point, scale_lut),
    );
}

/// The scalar body of [`apply_max_channel_scale_lut_simd`], and its tail.
#[inline]
pub fn apply_max_channel_scale_lut_scalar(data: &mut [f32], black_point: f32, scale_lut: &ScaleLut) {
    debug_assert_eq!(scale_lut.basis(), ScaleBasis::MaxChannel);
    for pixel in data.as_chunks_mut::<3>().0 {
        let [r, g, b] = pixel.map(|v| (v - black_point).max(0.0));
        let scale = scale_lut_lookup(scale_lut, r.max(g).max(b));
        *pixel = [r, g, b].map(|v| (v * scale).clamp(0.0, 1.0));
    }
}

/// Luminance under which a pixel has no scale to speak of: it comes out black.
const BLACK_LUMINANCE: f32 = 1e-8;

/// Applies `transform_fn` to each pixel's luminance and scales its channels by the same
/// factor, so a curve moves brightness and not hue. The transform itself runs per lane; the
/// maths around it is vectorised.
#[inline]
pub fn apply_luminance_preserving_simd(
    data: &mut [f32],
    color_intensity: f32,
    transform_fn: impl Fn(f32) -> f32,
) {
    let scale_of = |lum: f32| if lum > BLACK_LUMINANCE { transform_fn(lum) / lum } else { 0.0 };
    map_rgb_x4(
        data,
        |rgb| {
            let lum = luminance_x4(rgb[0], rgb[1], rgb[2]);
            scaled_x4(rgb, lum, f32x4::new(lum.to_array().map(scale_of)), color_intensity)
        },
        |tail| {
            for pixel in tail.as_chunks_mut::<3>().0 {
                let rgb = *pixel;
                let lum = luminance(rgb[0], rgb[1], rgb[2]);
                scaled(pixel, rgb, lum, scale_of(lum), color_intensity);
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::stretch::scale_lut_from;

    #[test]
    fn test_luminance_preserving_identity() {
        let mut data = vec![0.4, 0.2, 0.1, 0.8, 0.7, 0.6, 0.0, 0.0, 0.0, 0.3, 0.5, 0.2];
        let original = data.clone();
        apply_luminance_preserving_simd(&mut data, 1.0, |l| l);
        for (a, b) in data.iter().zip(original.iter()) {
            // Dark pixels get zeroed, others stay the same
            if *b < 1e-6 {
                assert!(a.abs() < 1e-5);
            } else {
                assert!(
                    (a - b).abs() < 1e-4,
                    "identity transform changed value: {} -> {}",
                    b,
                    a
                );
            }
        }
    }

    #[test]
    fn test_luminance_preserving_color_ratios() {
        let r = 0.4f32;
        let g = 0.2;
        let b = 0.1;
        let mut data = vec![r, g, b];
        let orig_rg = r / g;
        let orig_rb = r / b;

        apply_luminance_preserving_simd(&mut data, 1.0, |l| l * 2.0);

        let new_rg = data[0] / data[1];
        let new_rb = data[0] / data[2];
        assert!((orig_rg - new_rg).abs() < 1e-4);
        assert!((orig_rb - new_rb).abs() < 1e-4);
    }

    #[test]
    fn test_luminance_preserving_color_intensity_simd() {
        let r = 0.5f32;
        let g = 0.3;
        let b = 0.7;

        let mut data_1 = vec![r, g, b, r, g, b, r, g, b, r, g, b];
        let mut data_2 = data_1.clone();
        let mut data_0 = data_1.clone();

        // Intensity = 1.0 (normal)
        apply_luminance_preserving_simd(&mut data_1, 1.0, |l| l * 2.0);

        // Intensity = 2.0 (boosted)
        apply_luminance_preserving_simd(&mut data_2, 2.0, |l| l * 2.0);

        // Intensity = 0.0 (monochrome)
        apply_luminance_preserving_simd(&mut data_0, 0.0, |l| l * 2.0);

        let l_out_1 = luminance(data_1[0], data_1[1], data_1[2]);
        let dr_1 = data_1[0] - l_out_1;

        let l_out_2 = luminance(data_2[0], data_2[1], data_2[2]);
        let dr_2 = data_2[0] - l_out_2;

        // Boosted intensity should have channels further from luminance
        assert!(dr_2.abs() > dr_1.abs());

        // Zero intensity should make channels equal (grayscale)
        assert!((data_0[0] - data_0[1]).abs() < 1e-4);
        assert!((data_0[0] - data_0[2]).abs() < 1e-4);
    }
    #[test]
    fn test_luminance_scale_lut_simd() {
        // 5 pixels: 4 go through the SIMD block, the 5th through the scalar tail.
        let mut data = vec![
            0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.8, 0.9, 0.7, 0.2, 0.3, 0.4, 0.05, 0.05, 0.05,
        ];

        let black_point = 0.1;
        let scale_lut = scale_lut_from(|_| 2.0);

        apply_luminance_scale_lut_simd(&mut data, black_point, &scale_lut, 1.0);

        // Pixel 1: [0.1, 0.2, 0.3] -> sub bp -> [0.0, 0.1, 0.2]. Scale = 2.0. Out = [0.0, 0.2, 0.4]
        assert!((data[0] - 0.0).abs() < 1e-5);
        assert!((data[1] - 0.2).abs() < 1e-5);
        assert!((data[2] - 0.4).abs() < 1e-5);

        // Pixel 2: [0.4, 0.5, 0.6] -> sub bp -> [0.3, 0.4, 0.5]. Scale = 2.0. Out = [0.6, 0.8, 1.0]
        assert!((data[3] - 0.6).abs() < 1e-5);
        assert!((data[4] - 0.8).abs() < 1e-5);
        assert!((data[5] - 1.0).abs() < 1e-5);

        // Pixel 3: [0.8, 0.9, 0.7] -> sub bp -> [0.7, 0.8, 0.6]. Out = min([1.4, 1.6, 1.2], 1.0)
        assert!((data[6] - 1.0).abs() < 1e-5);
        assert!((data[7] - 1.0).abs() < 1e-5);
        assert!((data[8] - 1.0).abs() < 1e-5);

        // Pixel 4: [0.2, 0.3, 0.4] -> sub bp -> [0.1, 0.2, 0.3]. Out = [0.2, 0.4, 0.6]
        assert!((data[9] - 0.2).abs() < 1e-5);
        assert!((data[10] - 0.4).abs() < 1e-5);
        assert!((data[11] - 0.6).abs() < 1e-5);

        // Pixel 5 (scalar tail): [0.05, 0.05, 0.05] -> sub bp -> [0.0, 0.0, 0.0]
        assert!((data[12] - 0.0).abs() < 1e-5);
        assert!((data[13] - 0.0).abs() < 1e-5);
        assert!((data[14] - 0.0).abs() < 1e-5);
    }

    /// A ramp LUT makes truncation visible: with truncation every luminance inside a bin
    /// collapses to that bin's entry, so a mid-bin sample reads back the bin's left edge
    /// instead of the interpolated value.
    #[test]
    fn test_luminance_scale_lut_interpolates_between_entries() {
        use crate::render::stretch::{scale_lut_luminance, SCALE_LUT_SIZE};
        let scale_lut = ScaleLut::from_entries(|i| i as f32 / SCALE_LUT_SIZE as f32);

        // Halfway between entries 5000 and 5001, in luminance (0.05 % apart there).
        let lum = (scale_lut_luminance(5000) + scale_lut_luminance(5001)) / 2.0;
        // A grey pixel has luminance equal to its channel value (weights sum to 1.0).
        let mut data = vec![lum; 3];
        apply_luminance_scale_lut_simd(&mut data, 0.0, &scale_lut, 1.0);

        let interpolated = lum * 5000.5 / SCALE_LUT_SIZE as f32;
        let truncated = lum * 5000.0 / SCALE_LUT_SIZE as f32;
        assert!(
            (data[0] / interpolated - 1.0).abs() < 1e-5,
            "expected interpolated {interpolated}, got {} (truncated would be {truncated})",
            data[0]
        );
    }

    /// Regression guard for the shadow-crush bug: `scale_lut[0]` must carry the `L -> 0`
    /// limit of the curve, not 0.0, or every pixel below one bin width goes pure black.
    #[test]
    fn test_luminance_scale_lut_does_not_crush_faint_signal() {
        // A steep MTF-like scale curve: large near zero, falling to 1.0 at white.
        let scale_lut = scale_lut_from(|l| (0.02f32 / l).clamp(1.0, 200.0));

        // Under the first entry's luminance, which every darker pixel reads.
        let lum = 0.5 * crate::render::stretch::scale_lut_luminance(0);
        let mut data = vec![lum; 3];
        apply_luminance_scale_lut_simd(&mut data, 0.0, &scale_lut, 1.0);

        assert!(
            data[0] > 0.0,
            "sub-bin luminance was crushed to pure black: {}",
            data[0]
        );
        assert!((data[0] - data[1]).abs() < 1e-9 && (data[1] - data[2]).abs() < 1e-9);
    }

    /// The fused kernel is driven over `par_chunks_mut` of whole rows, so it has to give
    /// the same answer whether it sees the buffer whole or split. This is the guard for the
    /// parallelisation of the encoders.
    #[test]
    fn test_luminance_scale_lut_is_invariant_to_row_splitting() {
        let scale_lut = scale_lut_from(|l| 1.0 + l * 3.0);

        // 7 pixels per row exercises both the 4-pixel SIMD block and the scalar tail.
        let row_pixels = 7;
        let rows = 5;
        let mut seed = 0x9E37_79B9u32;
        let base: Vec<f32> = (0..row_pixels * rows * 3)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 8) as f32 / 16_777_216.0
            })
            .collect();

        let mut whole = base.clone();
        apply_luminance_scale_lut_simd(&mut whole, 0.05, &scale_lut, 1.0);

        let mut split = base.clone();
        for row in split.chunks_mut(row_pixels * 3) {
            apply_luminance_scale_lut_simd(row, 0.05, &scale_lut, 1.0);
        }

        assert_eq!(whole, split, "row splitting changed the result");
    }

    /// Out-of-range and NaN luminance must saturate inside the table rather than
    /// extrapolate off the end or wrap to index 0.
    #[test]
    fn test_luminance_scale_lut_handles_out_of_range_input() {
        let scale_lut = scale_lut_from(|l| 1.0 + 255.0 * l);

        // Luminance well above 1.0 must clamp to the last entry, not extrapolate.
        let mut data = vec![5.0f32; 3];
        apply_luminance_scale_lut_simd(&mut data, 0.0, &scale_lut, 1.0);
        for v in &data {
            assert!(v.is_finite() && *v <= 1.0, "got {v}");
        }

        // NaN must not panic or index out of bounds.
        let mut data = vec![f32::NAN, 0.5, 0.5, 0.1, 0.1, 0.1];
        apply_luminance_scale_lut_simd(&mut data, 0.0, &scale_lut, 1.0);
        assert!(data[3].is_finite());
    }
}
