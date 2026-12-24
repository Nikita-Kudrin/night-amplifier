/// Midtones Transfer Function (MTF)
///
/// `m` is the midtone balance parameter (0.0 to 1.0).
/// m = 0.5 results in no change (linear).
/// m < 0.5 boosts shadows (astrophotography standard).
#[inline]
pub fn mtf(x: f32, m: f32) -> f32 {
    if m == 0.5 {
        return x;
    }
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    // Rational MTF formula used by PixInsight / Siril
    ((m - 1.0) * x) / ((2.0 * m - 1.0) * x - m)
}

/// Solves for the MTF midtone parameter `m` algebraically
/// (No iterative solver needed like Asinh)
pub fn solve_mtf_midtone(input_median: f32, target_output: f32) -> f32 {
    let x = input_median;
    let t = target_output;

    if x <= 0.0 || t <= 0.0 {
        return 0.5;
    }

    // Algebraic solution to: t = (m-1)x / ((2m-1)x - m)
    let denominator = 2.0 * t * x - t - x;
    if denominator.abs() < 1e-6 {
        return 0.5;
    }

    let m = (x * (t - 1.0)) / denominator;
    m.clamp(0.0001, 0.9999)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mtf_values() {
        let m = 0.2; // Shadow boost
        assert!((mtf(0.0, m) - 0.0).abs() < 1e-6);
        assert!((mtf(1.0, m) - 1.0).abs() < 1e-6);

        let mid = mtf(0.1, m);
        assert!(mid > 0.1); // Shadows boosted

        let no_stretch = mtf(0.5, 0.5);
        assert!((no_stretch - 0.5).abs() < 1e-6);
    }

    /// The midtone solved for a sky lands it on the target.
    #[test]
    fn the_solved_midtone_maps_the_sky_to_its_target() {
        for (sky, target) in [(0.002, 0.1), (0.03, 0.15), (0.3, 0.1)] {
            let m = solve_mtf_midtone(sky, target);
            assert!((mtf(sky, m) - target).abs() < 1e-3, "{sky} went to {} for {target}", mtf(sky, m));
        }
    }
}
