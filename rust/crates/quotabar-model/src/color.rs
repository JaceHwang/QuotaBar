//! HSB color scale and gradient stops for remaining quota percentages.

use serde::{Deserialize, Serialize};

/// HSB (hue, saturation, brightness) color components in normalized `0.0..=1.0` range.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaColorComponents {
    /// Hue (`0.0..=1.0`).
    pub hue: f64,
    /// Saturation (`0.0..=1.0`).
    pub saturation: f64,
    /// Brightness (`0.0..=1.0`).
    pub brightness: f64,
}

impl QuotaColorComponents {
    /// Creates HSB color components.
    #[must_use]
    pub const fn new(hue: f64, saturation: f64, brightness: f64) -> Self {
        Self {
            hue,
            saturation,
            brightness,
        }
    }
}

/// Positioned stop in the quota progress bar gradient.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaGradientStop {
    /// Gradient stop position (`0.0..=1.0`).
    pub location: f64,
    /// HSB color at this stop.
    pub components: QuotaColorComponents,
}

/// Deterministic quota percentage-to-HSB color scale.
pub struct QuotaColorScale;

impl QuotaColorScale {
    const GREEN: QuotaColorComponents = QuotaColorComponents::new(0.36, 0.78, 0.82);
    const ORANGE: QuotaColorComponents = QuotaColorComponents::new(0.078, 0.96, 1.0);
    const RED: QuotaColorComponents = QuotaColorComponents::new(0.0, 0.86, 1.0);
    const CRITICAL_RED: QuotaColorComponents = QuotaColorComponents::new(0.0, 0.96, 0.76);

    /// Fixed progress-bar gradient stops from `0%` (critical red) to `100%` (green).
    pub const PROGRESS_GRADIENT_STOPS: [QuotaGradientStop; 4] = [
        QuotaGradientStop {
            location: 0.0,
            components: Self::CRITICAL_RED,
        },
        QuotaGradientStop {
            location: 0.10,
            components: Self::RED,
        },
        QuotaGradientStop {
            location: 0.49,
            components: Self::ORANGE,
        },
        QuotaGradientStop {
            location: 1.0,
            components: Self::GREEN,
        },
    ];

    /// Computes interpolated HSB color components for `remaining_percent` (`0..=100`).
    #[must_use]
    pub fn components(remaining_percent: i32) -> QuotaColorComponents {
        let value = f64::from(remaining_percent.clamp(0, 100));
        if value >= 49.0 {
            return Self::interpolate(Self::ORANGE, Self::GREEN, (value - 49.0) / 51.0);
        }
        if value >= 10.0 {
            return Self::interpolate(Self::RED, Self::ORANGE, (value - 10.0) / 39.0);
        }
        Self::interpolate(Self::CRITICAL_RED, Self::RED, value / 10.0)
    }

    fn interpolate(
        start: QuotaColorComponents,
        end: QuotaColorComponents,
        progress: f64,
    ) -> QuotaColorComponents {
        let amount = progress.clamp(0.0, 1.0);
        QuotaColorComponents {
            hue: start.hue + (end.hue - start.hue) * amount,
            saturation: start.saturation + (end.saturation - start.saturation) * amount,
            brightness: start.brightness + (end.brightness - start.brightness) * amount,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::QuotaColorScale;

    #[test]
    fn boundary_percents_match_exact_stops() {
        assert_eq!(
            QuotaColorScale::components(0),
            QuotaColorScale::PROGRESS_GRADIENT_STOPS[0].components
        );
        assert_eq!(
            QuotaColorScale::components(10),
            QuotaColorScale::PROGRESS_GRADIENT_STOPS[1].components
        );
        assert_eq!(
            QuotaColorScale::components(49),
            QuotaColorScale::PROGRESS_GRADIENT_STOPS[2].components
        );
        assert_eq!(
            QuotaColorScale::components(100),
            QuotaColorScale::PROGRESS_GRADIENT_STOPS[3].components
        );
        assert_eq!(
            QuotaColorScale::components(-20),
            QuotaColorScale::components(0)
        );
        assert_eq!(
            QuotaColorScale::components(150),
            QuotaColorScale::components(100)
        );
    }
}
