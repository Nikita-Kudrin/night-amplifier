use crate::statistics::{fast_median, MAD_TO_SIGMA};

/// Background statistics for the image
#[derive(Debug, Clone, Copy)]
pub struct BackgroundStats {
    /// Estimated background level (median)
    pub median: f32,
    /// Estimated noise level (MAD-based sigma)
    pub sigma: f32,
    /// Detection threshold (median + n*sigma)
    pub threshold: f32,
}

impl BackgroundStats {
    /// Estimates background level and noise using robust statistics
    ///
    /// Uses median for background (robust to stars) and MAD for noise
    /// (Median Absolute Deviation, scaled to match Gaussian sigma)
    pub fn estimate(data: &[f32], sigma_threshold: f32) -> Self {
        let sample_size = 100_000.min(data.len());
        let step = data.len() / sample_size;

        let mut sample: Vec<f32> = data.iter().step_by(step.max(1)).copied().collect();
        let median = fast_median(&mut sample);
        sample.iter_mut().for_each(|v| *v = (*v - median).abs());
        let sigma = (fast_median(&mut sample) * MAD_TO_SIGMA).max(1e-6);
        let threshold = median + sigma_threshold * sigma;

        Self {
            median,
            sigma,
            threshold,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_background_estimation() {
        let data = vec![0.1f32; 10000];
        let stats = BackgroundStats::estimate(&data, 5.0);

        assert!((stats.median - 0.1).abs() < 0.01);
        assert!(stats.sigma < 0.01);
    }

    /// The median and the MAD of a full sort, bit for bit, for odd and even samples alike.
    #[test]
    fn the_selection_agrees_with_a_sort() {
        let mut seed = 77u32;
        for len in [1usize, 2, 5, 4095, 4096, 30_001] {
            let data: Vec<f32> = (0..len)
                .map(|_| {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    (seed >> 8) as f32 / 16_777_216.0
                })
                .collect();
            let middle = |mut v: Vec<f32>| {
                v.sort_by(f32::total_cmp);
                if v.len().is_multiple_of(2) { (v[v.len() / 2 - 1] + v[v.len() / 2]) / 2.0 } else { v[v.len() / 2] }
            };
            let median = middle(data.clone());
            let spread = middle(data.iter().map(|v| (v - median).abs()).collect());
            let stats = BackgroundStats::estimate(&data, 5.0);
            assert_eq!(stats.median, median, "{len} samples");
            assert_eq!(stats.sigma, (spread * MAD_TO_SIGMA).max(1e-6), "{len} samples");
        }
    }
}
