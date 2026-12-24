use super::channel::ChannelStats;

/// Complete image statistics for all channels
#[derive(Debug, Clone)]
pub struct ImageStats {
    /// Per-channel statistics (R, G, B or single luminance)
    pub channels: Vec<ChannelStats>,
    /// Number of pixels sampled
    pub sample_count: usize,
}

impl ImageStats {
    /// Get statistics for a specific channel
    pub fn channel(&self, index: usize) -> Option<&ChannelStats> {
        self.channels.get(index)
    }

    /// Get the average median across all channels (useful for luminance-based stretch)
    pub fn mean_median(&self) -> f32 {
        if self.channels.is_empty() {
            return 0.0;
        }
        self.channels.iter().map(|c| c.median).sum::<f32>() / self.channels.len() as f32
    }

    /// Get the average sigma across all channels
    pub fn mean_sigma(&self) -> f32 {
        if self.channels.is_empty() {
            return 0.0;
        }
        self.channels.iter().map(|c| c.sigma).sum::<f32>() / self.channels.len() as f32
    }

    /// The same statistics with every channel's spread (`mad`, `sigma`) scaled by
    /// `factor`, levels untouched — what a measurement would read after the noise alone
    /// changed.
    pub fn with_noise_scaled(&self, factor: f32) -> Self {
        let mut scaled = self.clone();
        for channel in &mut scaled.channels {
            channel.mad *= factor;
            channel.sigma *= factor;
        }
        scaled
    }

    /// Get the maximum of all channel maximums
    pub fn global_max(&self) -> f32 {
        self.channels.iter().map(|c| c.max).fold(f32::MIN, f32::max)
    }
}
