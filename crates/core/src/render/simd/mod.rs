//! SIMD-optimised render-pipeline ops using the `wide` crate, portable across x86_64 and
//! ARM. The luminance kernels take the encoders' interleaved rows. On x86-64 they show no
//! measurable gain over scalar (`render_benchmark`'s `scale_lut` group — overlapping
//! confidence intervals, since the per-lane LUT lookup stays a scalar gather), but are kept
//! for the Pi 5 target, where NEON's stride-3 gather/scatter may trade differently and
//! deleting on x86 evidence alone would be a guess.

use crate::render::stretch::{scale_lut_position, ScaleLut};
use wide::f32x4;

const SIMD_MIN_LEN: usize = 8;

/// Four Rec.709 luminances at once, in [`crate::frame::luminance`]'s summation order so
/// SIMD bodies and their scalar tails agree bit for bit.
#[inline(always)]
pub fn luminance_x4(r: f32x4, g: f32x4, b: f32x4) -> f32x4 {
    let [wr, wg, wb] = crate::frame::LUMA_REC709;
    f32x4::splat(wr) * r + f32x4::splat(wg) * g + f32x4::splat(wb) * b
}

mod interleaved;

pub use interleaved::{
    apply_luminance_preserving_simd, apply_luminance_scale_lut_scalar,
    apply_luminance_scale_lut_simd, apply_max_channel_scale_lut_scalar,
    apply_max_channel_scale_lut_simd,
};

/// An interleaved row through `scale_lut`, read by the brightness the table is indexed by.
/// `color_intensity` is the luminance kernel's alone.
#[inline]
pub fn apply_scale_lut_simd(data: &mut [f32], black_point: f32, scale_lut: &ScaleLut, color_intensity: f32) {
    match scale_lut.basis() {
        crate::render::stretch::ScaleBasis::Luminance => {
            apply_luminance_scale_lut_simd(data, black_point, scale_lut, color_intensity)
        }
        crate::render::stretch::ScaleBasis::MaxChannel => {
            apply_max_channel_scale_lut_simd(data, black_point, scale_lut)
        }
    }
}
/// SIMD-optimized scalar subtraction with clamping to [0, 1].
///
/// Equivalent to: `data[i] = (data[i] - scalar).clamp(0.0, 1.0)`
#[inline]
pub fn subtract_scalar_clamp_simd(data: &mut [f32], scalar: f32) {
    let len = data.len();
    if len < SIMD_MIN_LEN {
        for v in data.iter_mut() {
            *v = (*v - scalar).clamp(0.0, 1.0);
        }
        return;
    }

    let scalar_vec = f32x4::splat(scalar);
    let zero = f32x4::ZERO;
    let one = f32x4::ONE;
    let chunks = len / 4;

    for i in 0..chunks {
        let idx = i * 4;
        let v = f32x4::new([data[idx], data[idx + 1], data[idx + 2], data[idx + 3]]);
        let result = (v - scalar_vec).max(zero).min(one);
        let arr = result.to_array();
        data[idx] = arr[0];
        data[idx + 1] = arr[1];
        data[idx + 2] = arr[2];
        data[idx + 3] = arr[3];
    }

    for v in data[chunks * 4..].iter_mut() {
        *v = (*v - scalar).clamp(0.0, 1.0);
    }
}

/// SIMD-optimized scalar multiplication with clamping to [0, 1].
///
/// Equivalent to: `data[i] = (data[i] * scalar).clamp(0.0, 1.0)`
#[inline]
pub fn multiply_scalar_clamp_simd(data: &mut [f32], scalar: f32) {
    let len = data.len();
    if len < SIMD_MIN_LEN {
        for v in data.iter_mut() {
            *v = (*v * scalar).clamp(0.0, 1.0);
        }
        return;
    }

    let scalar_vec = f32x4::splat(scalar);
    let zero = f32x4::ZERO;
    let one = f32x4::ONE;
    let chunks = len / 4;

    for i in 0..chunks {
        let idx = i * 4;
        let v = f32x4::new([data[idx], data[idx + 1], data[idx + 2], data[idx + 3]]);
        let result = (v * scalar_vec).max(zero).min(one);
        let arr = result.to_array();
        data[idx] = arr[0];
        data[idx + 1] = arr[1];
        data[idx + 2] = arr[2];
        data[idx + 3] = arr[3];
    }

    for v in data[chunks * 4..].iter_mut() {
        *v = (*v * scalar).clamp(0.0, 1.0);
    }
}

/// Linearly interpolated lookup into a scale LUT, at [`scale_lut_position`]: entries
/// 0.39 % of the luminance apart at every level, so interpolation keeps the worst case
/// within 0.15 of an 8-bit level of the curve from 1e-9 to 1, at any curve the solver
/// returns (`stretch::tests`). Above 1.0 (calibration overshoot) and NaN read the last
/// entry.
#[inline(always)]
pub(crate) fn scale_lut_lookup(scale_lut: &ScaleLut, lum: f32) -> f32 {
    let (i, frac) = scale_lut_position(lum);
    let entries = scale_lut.entries();
    let lo = entries[i];
    lo + (entries[i + 1] - lo) * frac
}

/// [`scale_lut_lookup`] for four luminances. A gather either way: per lane it costs what the
/// evenly spread table's multiply and convert did.
#[inline(always)]
pub(crate) fn scale_lut_lookup_x4(scale_lut: &ScaleLut, lum: f32x4) -> f32x4 {
    let [a, b, c, d] = lum.to_array();
    f32x4::new([
        scale_lut_lookup(scale_lut, a),
        scale_lut_lookup(scale_lut, b),
        scale_lut_lookup(scale_lut, c),
        scale_lut_lookup(scale_lut, d),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::stretch::scale_lut_from;

    /// Deterministic pseudo-random samples in [0, 1).
    fn noise(n: usize, seed_init: u32) -> Vec<f32> {
        let mut seed = seed_init;
        (0..n)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 8) as f32 / 16_777_216.0
            })
            .collect()
    }

    #[test]
    fn luminance_x4_matches_the_scalar_luminance_bit_for_bit() {
        let samples = noise(4 * 3 * 64, 7);
        for [r, g, b] in samples.as_chunks::<4>().0.as_chunks::<3>().0 {
            let lanes = luminance_x4(f32x4::new(*r), f32x4::new(*g), f32x4::new(*b)).to_array();
            for j in 0..4 {
                assert_eq!(lanes[j].to_bits(), crate::frame::luminance(r[j], g[j], b[j]).to_bits());
            }
        }
    }

    fn assert_close(a: &[f32], b: &[f32], ctx: &str) {
        assert_eq!(a.len(), b.len(), "{ctx}: length mismatch");
        for (i, (x, y)) in a.iter().zip(b.iter()).enumerate() {
            assert!((x - y).abs() < 1e-6, "{ctx}: index {i} differs: {x} vs {y}");
        }
    }

    fn max_channel_lut() -> ScaleLut {
        scale_lut_from(|v| crate::render::planetary::curve(v / 0.6) / v)
            .with_basis(crate::render::stretch::ScaleBasis::MaxChannel)
    }

    #[test]
    fn the_max_channel_kernel_matches_its_scalar_body_bit_for_bit() {
        let lut = max_channel_lut();
        for pixels in [1usize, 3, 4, 7, 64, 4099] {
            let base = noise(pixels * 3, 0x5EED_0001);
            let (mut simd, mut scalar) = (base.clone(), base);
            apply_max_channel_scale_lut_simd(&mut simd, 0.01, &lut);
            apply_max_channel_scale_lut_scalar(&mut scalar, 0.01, &lut);
            let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
            assert_eq!(bits(&simd), bits(&scalar), "{pixels} px");
        }
    }

    /// Every channel takes the one scale its brightest reads: hue exactly, and that channel
    /// lands on the curve, where luminance scaling ran an H-alpha red off it.
    #[test]
    fn the_max_channel_kernel_keeps_hue_and_puts_the_brightest_channel_on_the_curve() {
        let lut = max_channel_lut();
        let mut row = vec![0.30, 0.03, 0.015, 0.2, 0.25, 0.1, 0.0, 0.0, 0.0, 0.55, 0.5, 0.45];
        let input = row.clone();
        apply_scale_lut_simd(&mut row, 0.0, &lut, 1.7);
        for (out, px) in row.as_chunks::<3>().0.iter().zip(input.as_chunks::<3>().0) {
            let brightest = px[0].max(px[1]).max(px[2]);
            if brightest == 0.0 {
                assert_eq!(*out, [0.0; 3]);
                continue;
            }
            let expected = crate::render::planetary::curve(brightest / 0.6);
            assert!((out[0].max(out[1]).max(out[2]) - expected).abs() < 2e-3, "{px:?} -> {out:?}");
            for c in 0..3 {
                assert!((out[c] * brightest - px[c] * expected).abs() < 2e-3, "{px:?} -> {out:?}: hue moved");
            }
        }
    }

    /// The dispatcher sends a luminance table where the encoder always sent it.
    #[test]
    fn a_luminance_table_reads_through_the_dispatcher_as_it_did_directly() {
        let lut = scale_lut_from(|l| 1.0 + l * 3.0);
        let base = noise(4099 * 3, 0xC0FF_EE00);
        let (mut direct, mut dispatched) = (base.clone(), base);
        apply_luminance_scale_lut_simd(&mut direct, 0.05, &lut, 1.2);
        apply_scale_lut_simd(&mut dispatched, 0.05, &lut, 1.2);
        assert_eq!(direct, dispatched);
    }

    #[test]
    fn test_subtract_scalar_clamp_simd() {
        let mut data = vec![0.5f32, 0.3, 0.1, 0.05, 0.8, 0.0, 0.02, 0.9];
        subtract_scalar_clamp_simd(&mut data, 0.1);
        assert!((data[0] - 0.4).abs() < 1e-5);
        assert!((data[1] - 0.2).abs() < 1e-5);
        assert!((data[2] - 0.0).abs() < 1e-5);
        assert!((data[3] - 0.0).abs() < 1e-5);
        assert!((data[4] - 0.7).abs() < 1e-5);
    }

    #[test]
    fn test_multiply_scalar_clamp_simd_matches_scalar() {
        for len in [1usize, 4, 7, 8, 4099] {
            let base = noise(len, 0xABCD_1234);
            let mut simd = base.clone();
            multiply_scalar_clamp_simd(&mut simd, 1.9);
            let expected: Vec<f32> = base.iter().map(|v| (v * 1.9).clamp(0.0, 1.0)).collect();
            assert_close(
                &simd,
                &expected,
                &format!("multiply_scalar_clamp len {len}"),
            );
        }
    }
}
