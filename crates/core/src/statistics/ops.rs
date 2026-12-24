use rayon::prelude::*;
use wide::f32x4;

/// Scales a median absolute deviation to the sigma of a Gaussian with that MAD
/// (`1 / Φ⁻¹(3/4)`).
pub const MAD_TO_SIGMA: f32 = 1.4826;

/// SIMD-optimized min/max computation
#[inline]
pub(crate) fn min_max_simd(values: &[f32]) -> (f32, f32) {
    if values.is_empty() {
        return (0.0, 0.0);
    }

    if values.len() < 8 {
        // Scalar for small arrays
        let mut min_val = values[0];
        let mut max_val = values[0];
        for &v in &values[1..] {
            min_val = min_val.min(v);
            max_val = max_val.max(v);
        }
        return (min_val, max_val);
    }

    // SIMD for larger arrays
    let (chunks, remainder) = values.as_chunks::<4>();

    let mut min_vec = f32x4::splat(f32::MAX);
    let mut max_vec = f32x4::splat(f32::MIN);

    for &chunk in chunks {
        let v = f32x4::new(chunk);
        min_vec = min_vec.min(v);
        max_vec = max_vec.max(v);
    }

    // Reduce to scalars
    let min_arr = min_vec.to_array();
    let max_arr = max_vec.to_array();

    let mut min_val = min_arr[0].min(min_arr[1]).min(min_arr[2]).min(min_arr[3]);
    let mut max_val = max_arr[0].max(max_arr[1]).max(max_arr[2]).max(max_arr[3]);

    // Handle remainder
    for &v in remainder {
        min_val = min_val.min(v);
        max_val = max_val.max(v);
    }

    (min_val, max_val)
}

/// Compute absolute deviations in-place using SIMD
///
/// Transforms values[i] = |values[i] - median|
#[inline]
pub(crate) fn compute_mad_in_place_simd(values: &mut [f32], median: f32) {
    let len = values.len();

    if len < 4096 {
        // Sequential for small arrays
        if len < 8 {
            for v in values.iter_mut() {
                *v = (*v - median).abs();
            }
            return;
        }

        let median_vec = f32x4::splat(median);
        let chunks = len / 4;
        for i in 0..chunks {
            let idx = i * 4;
            let v = f32x4::new([
                values[idx],
                values[idx + 1],
                values[idx + 2],
                values[idx + 3],
            ]);
            let diff = v - median_vec;
            let abs_diff = diff.abs();
            let result = abs_diff.to_array();
            values[idx] = result[0];
            values[idx + 1] = result[1];
            values[idx + 2] = result[2];
            values[idx + 3] = result[3];
        }

        for v in values[chunks * 4..].iter_mut() {
            *v = (*v - median).abs();
        }
        return;
    }

    // Process in parallel chunks using SIMD
    let chunk_size = 4096;
    values.par_chunks_mut(chunk_size).for_each(|chunk| {
        let chunk_len = chunk.len();
        if chunk_len < 8 {
            for v in chunk.iter_mut() {
                *v = (*v - median).abs();
            }
            return;
        }

        let median_vec = f32x4::splat(median);
        let chunks = chunk_len / 4;
        for i in 0..chunks {
            let idx = i * 4;
            let v = f32x4::new([chunk[idx], chunk[idx + 1], chunk[idx + 2], chunk[idx + 3]]);
            let diff = v - median_vec;
            let abs_diff = diff.abs();
            let result = abs_diff.to_array();
            chunk[idx] = result[0];
            chunk[idx + 1] = result[1];
            chunk[idx + 2] = result[2];
            chunk[idx + 3] = result[3];
        }

        for v in chunk[chunks * 4..].iter_mut() {
            *v = (*v - median).abs();
        }
    });
}

/// The `n`-th smallest value, by selection, reordering `values`: an order statistic never
/// needs the sort, which cost a render stage 0.30 ms against 0.075 at 65 536 samples.
/// Returns `0.0` for an empty slice, clamps `n`.
#[inline]
pub fn select_nth(values: &mut [f32], n: usize) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let n = n.min(values.len() - 1);
    values.select_nth_unstable_by(n, |a: &f32, b: &f32| {
        a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Greater)
    });
    values[n]
}

/// The middle element by selection, the upper of the two for an even length: what the
/// wavelet and black point estimators have always used. [`fast_median`] averages the two.
#[inline]
pub fn select_median(values: &mut [f32]) -> f32 {
    select_nth(values, values.len() / 2)
}

/// The middle element, or the mean of the two middle ones for an even length, by selection,
/// reordering `values`. `0.0` for an empty slice.
pub fn fast_median(values: &mut [f32]) -> f32 {
    let len = values.len();
    if len == 0 {
        return 0.0;
    }
    let mid = len / 2;
    let upper = select_nth(values, mid);
    if len % 2 == 1 {
        return upper;
    }
    let lower = values[..mid].iter().copied().fold(f32::MIN, f32::max);
    (lower + upper) / 2.0
}

/// Median of a mutable slice by O(N) selection, the mean of the two middle elements for
/// an even length.
///
/// Distinct from [`fast_median`], which orders NaN differently. The background model's node
/// sampling (Pro) and Push-To's settling have always used this one; the two are not
/// interchangeable.
pub fn median(values: &mut [f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let mid = values.len() / 2;
    let cmp = |a: &f32, b: &f32| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal);
    values.select_nth_unstable_by(mid, cmp);
    let median_val = values[mid];
    if values.len().is_multiple_of(2) {
        // The element at mid-1 is the max of the lower partition
        let max_lower = values[..mid]
            .iter()
            .max_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
            .copied()
            .unwrap_or(median_val);
        (median_val + max_lower) / 2.0
    } else {
        median_val
    }
}

/// Median Absolute Deviation about `median_value`, reusing `deviations` as scratch.
pub fn mad_with_scratch(values: &[f32], median_value: f32, deviations: &mut Vec<f32>) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    deviations.clear();
    deviations.extend(values.iter().map(|&v| (v - median_value).abs()));
    median(deviations)
}

/// Median Absolute Deviation about `median_value`, allocating its own scratch.
pub fn mad(values: &[f32], median_value: f32) -> f32 {
    let mut deviations = Vec::new();
    mad_with_scratch(values, median_value, &mut deviations)
}
