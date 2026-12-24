use super::MAD_TO_SIGMA;

/// Statistics for a single color channel
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChannelStats {
    /// Median value (robust center estimate)
    pub median: f32,
    /// Median Absolute Deviation (raw, before scaling)
    pub mad: f32,
    /// MAD scaled to Gaussian sigma equivalent (σ = [`MAD_TO_SIGMA`] × MAD)
    pub sigma: f32,
    /// Minimum value in sampled data
    pub min: f32,
    /// Maximum value in sampled data
    pub max: f32,
}

impl ChannelStats {
    /// Create new channel statistics
    pub fn new(median: f32, mad: f32, min: f32, max: f32) -> Self {
        let sigma = mad * MAD_TO_SIGMA;
        Self {
            median,
            mad,
            sigma,
            min,
            max,
        }
    }
}
