/// Inverse hyperbolic sine function
///
/// asinh(x) = ln(x + sqrt(x² + 1))
///
/// This is the core of the non-linear stretch. Properties:
/// - Linear near zero: asinh(x) ≈ x for small x
/// - Logarithmic for large x: asinh(x) ≈ ln(2x) for large x
/// - Preserves color ratios when applied to luminance
///
/// Under 0.01 the series `x - x³/6 + 3x⁵/40`, exact in f32 there: the logarithm's `1.0 +`
/// swallows a tiny `x`'s significand (off by half at 1e-7), and the scale table reads the
/// curve down to 2^-24.
#[inline]
pub fn asinh(x: f32) -> f32 {
    if x.abs() < 1e-2 {
        let x2 = x * x;
        return x * (1.0 - x2 * (1.0 / 6.0 - x2 * (3.0 / 40.0)));
    }
    (x + (x * x + 1.0).sqrt()).ln()
}

/// Apply asinh stretch to a single value
///
/// # Arguments
/// * `value` - Input value in [0, 1] range
/// * `stretch` - Stretch factor (higher = more aggressive)
///
/// # Returns
/// Stretched value normalized to [0, 1]
#[inline]
pub fn asinh_stretch(value: f32, stretch: f32) -> f32 {
    if stretch <= 0.0 {
        return value;
    }
    let norm = 1.0 / asinh(stretch);
    asinh(stretch * value) * norm
}

/// Estimate stretch factor to map input median to target output
pub(crate) fn estimate_stretch_factor(input_median: f32, target_output: f32) -> f32 {
    let mut low = 0.1f32;
    let mut high = 100.0f32;

    for _ in 0..20 {
        let mid = (low + high) / 2.0;
        let output = asinh_stretch(input_median, mid);

        if output < target_output {
            low = mid;
        } else {
            high = mid;
        }
    }

    (low + high) / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_asinh_properties() {
        assert!((asinh(0.0)).abs() < 1e-6);

        let x = 1.5;
        assert!((asinh(-x) + asinh(x)).abs() < 1e-6);

        let small = 0.01;
        assert!((asinh(small) - small).abs() < 0.001);

        assert!((asinh(1.0) - 0.8814).abs() < 0.001);
    }

    #[test]
    fn test_asinh_stretch_normalization() {
        for stretch in [0.5, 1.0, 2.0, 5.0, 10.0] {
            let result = asinh_stretch(1.0, stretch);
            assert!(
                (result - 1.0).abs() < 1e-5,
                "stretch={}, result={}",
                stretch,
                result
            );
        }

        assert!((asinh_stretch(0.0, 5.0)).abs() < 1e-6);
    }

    #[test]
    fn test_asinh_stretch_shadow_boost() {
        let dark_pixel = 0.1;

        let low_stretch = asinh_stretch(dark_pixel, 1.0);
        let high_stretch = asinh_stretch(dark_pixel, 10.0);

        assert!(
            high_stretch > low_stretch,
            "Higher stretch should boost shadows: {} vs {}",
            high_stretch,
            low_stretch
        );
    }

    #[test]
    fn test_estimate_stretch_factor() {
        let input = 0.1;
        let target = 0.25;

        let stretch = estimate_stretch_factor(input, target);
        let actual = asinh_stretch(input, stretch);

        assert!(
            (actual - target).abs() < 0.01,
            "Stretch estimation failed: got {} expected {}",
            actual,
            target
        );
    }
}
