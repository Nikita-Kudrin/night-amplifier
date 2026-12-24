//! How sharp a planetary frame is, for [`super::selection`] to rank it by.

use crate::frame::{luminance, Frame};

/// Quality metric for frame selection
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QualityMetric {
    /// Laplacian variance (sharpness)
    Laplacian,
    /// Sobel gradient magnitude (edge strength)
    Sobel,
    /// Tenengrad (Sobel-based gradient)
    Tenengrad,
    /// Standard deviation (contrast)
    StdDev,
}

/// Computes frame quality using the specified metric
pub fn compute_quality(frame: &Frame, metric: QualityMetric) -> f32 {
    let lum = frame_to_luminance(frame);
    let width = frame.width();
    let height = frame.height();

    match metric {
        QualityMetric::Laplacian => compute_laplacian_variance(&lum, width, height),
        QualityMetric::Sobel => mean_gradient(&lum, width, height, f32::sqrt),
        QualityMetric::Tenengrad => mean_gradient(&lum, width, height, |squared| squared),
        QualityMetric::StdDev => compute_std_dev(&lum),
    }
}

/// Converts frame to luminance values
pub fn frame_to_luminance(frame: &Frame) -> Vec<f32> {
    let channels = frame.channels();
    let pixels = frame.width() * frame.height();

    if channels == 1 {
        return frame.data()[..pixels].to_vec();
    }

    if channels < 3 {
        // Not a colour frame in any meaningful sense; use the first plane.
        return frame.channel_data(0).to_vec();
    }

    // Rec. 709 luminance. Planar layout makes this three streaming reads and one
    // write, instead of the strided gather the interleaved version needed.
    let (r, g, b) = frame.planes();
    (0..pixels)
        .map(|i| luminance(r[i], g[i], b[i]))
        .collect()
}

/// Computes Laplacian variance (sharpness metric)
fn compute_laplacian_variance(lum: &[f32], width: usize, height: usize) -> f32 {
    let mut sum = 0.0f64;
    let mut sum_sq = 0.0f64;
    let mut count = 0usize;

    for y in 1..height - 1 {
        for x in 1..width - 1 {
            let idx = y * width + x;
            let laplacian =
                lum[idx - width] + lum[idx + width] + lum[idx - 1] + lum[idx + 1] - 4.0 * lum[idx];

            sum += laplacian as f64;
            sum_sq += (laplacian * laplacian) as f64;
            count += 1;
        }
    }

    if count == 0 {
        return 0.0;
    }

    let mean = sum / count as f64;
    let variance = sum_sq / count as f64 - mean * mean;
    variance.max(0.0) as f32
}

/// The mean over the frame of `of(squared Sobel gradient)`: its root for the edges' strength,
/// itself for Tenengrad, which a few strong edges weigh more in.
fn mean_gradient(lum: &[f32], width: usize, height: usize, of: impl Fn(f32) -> f32) -> f32 {
    let mut sum = 0.0f64;
    let mut count = 0usize;

    for y in 1..height - 1 {
        for x in 1..width - 1 {
            let idx = y * width + x;

            // Sobel X: [-1, 0, 1; -2, 0, 2; -1, 0, 1]
            let gx = -lum[idx - width - 1] + lum[idx - width + 1] - 2.0 * lum[idx - 1]
                + 2.0 * lum[idx + 1]
                - lum[idx + width - 1]
                + lum[idx + width + 1];

            // Sobel Y: [-1, -2, -1; 0, 0, 0; 1, 2, 1]
            let gy = -lum[idx - width - 1] - 2.0 * lum[idx - width] - lum[idx - width + 1]
                + lum[idx + width - 1]
                + 2.0 * lum[idx + width]
                + lum[idx + width + 1];

            sum += of(gx * gx + gy * gy) as f64;
            count += 1;
        }
    }

    if count == 0 {
        return 0.0;
    }

    (sum / count as f64) as f32
}

/// Computes standard deviation (contrast metric)
pub(crate) fn compute_std_dev(values: &[f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }

    let mean = values.iter().sum::<f32>() / values.len() as f32;
    let variance = values.iter().map(|&v| (v - mean).powi(2)).sum::<f32>() / values.len() as f32;
    variance.sqrt()
}
