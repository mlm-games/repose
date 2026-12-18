//! Color-space primitives from Material's color utilities, the base of HCT
//! (hue/chroma from CAM16, tone from CIE L*).
//!
//! Values follow the reference implementation: linear RGB and XYZ are on a
//! 0..100 scale, and tone is CIE L*.

/// D65 white point Y, on the 0..100 scale.
pub const WHITE_POINT_Y: f64 = 100.0;

const KAPPA: f64 = 24389.0 / 27.0;
const EPSILON: f64 = 216.0 / 24389.0;

/// Compose `ColorUtils.linearized`: an 8-bit sRGB channel to linear RGB.
pub fn linearized(channel: u8) -> f64 {
    let normalized = channel as f64 / 255.0;
    if normalized <= 0.040449936 {
        normalized / 12.92 * 100.0
    } else {
        ((normalized + 0.055) / 1.055).powf(2.4) * 100.0
    }
}

/// Compose `ColorUtils.delinearized`: linear RGB back to an 8-bit channel.
pub fn delinearized(linear: f64) -> u8 {
    let normalized = linear / 100.0;
    let delinearized = if normalized <= 0.0031308 {
        normalized * 12.92
    } else {
        1.055 * normalized.powf(1.0 / 2.4) - 0.055
    };
    (delinearized * 255.0).clamp(0.0, 255.0).round() as u8
}

/// Linear RGB (0..100) to XYZ (0..100).
pub fn xyz_from_linear_rgb(red: f64, green: f64, blue: f64) -> (f64, f64, f64) {
    let x = 0.41233895 * red + 0.35762064 * green + 0.18051042 * blue;
    let y = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
    let z = 0.01932141 * red + 0.11916382 * green + 0.95034478 * blue;
    (x, y, z)
}

/// XYZ (0..100) to linear RGB (0..100).
pub fn linear_rgb_from_xyz(x: f64, y: f64, z: f64) -> (f64, f64, f64) {
    let red = 3.2413774792388685 * x - 1.5376652402851851 * y - 0.49885366846268053 * z;
    let green = -0.9691452513005321 * x + 1.8758853451067872 * y + 0.04156585616912061 * z;
    let blue = 0.05562093689691305 * x - 0.20395524564742123 * y + 1.0571799111220335 * z;
    (red, green, blue)
}

/// Compose `ColorUtils.lstarFromY`: relative luminance (0..100) to tone.
pub fn lstar_from_y(y: f64) -> f64 {
    let normalized = y / WHITE_POINT_Y;
    if normalized <= EPSILON {
        normalized * KAPPA
    } else {
        normalized.cbrt() * 116.0 - 16.0
    }
}

/// Compose `ColorUtils.yFromLstar`: tone to relative luminance (0..100).
pub fn y_from_lstar(lstar: f64) -> f64 {
    if lstar > 8.0 {
        let cube = (lstar + 16.0) / 116.0;
        cube * cube * cube * WHITE_POINT_Y
    } else {
        lstar / KAPPA * WHITE_POINT_Y
    }
}

/// Euclidean distance in CAM16-adjacent `(a, b)` coordinates.
pub fn sanitize_degrees(degrees: f64) -> f64 {
    let degrees = degrees % 360.0;
    if degrees < 0.0 {
        degrees + 360.0
    } else {
        degrees
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_and_black_hit_the_tone_ends() {
        assert!((lstar_from_y(100.0) - 100.0).abs() < 1e-6);
        assert!(lstar_from_y(0.0).abs() < 1e-6);
        assert!((y_from_lstar(100.0) - 100.0).abs() < 1e-3);
        assert!(y_from_lstar(0.0).abs() < 1e-6);
    }

    #[test]
    fn tone_round_trips() {
        for tone in [1.0, 8.0, 10.0, 25.0, 50.0, 75.0, 90.0, 99.0] {
            let y = y_from_lstar(tone);
            assert!(
                (lstar_from_y(y) - tone).abs() < 1e-6,
                "tone {tone} did not round-trip"
            );
        }
    }

    #[test]
    fn srgb_and_xyz_round_trip() {
        for channel in [0u8, 1, 64, 128, 200, 255] {
            let linear = linearized(channel);
            assert!(
                (delinearized(linear) as i32 - channel as i32).abs() <= 1,
                "channel {channel} did not round-trip"
            );
        }
        let (x, y, z) = xyz_from_linear_rgb(50.0, 20.0, 80.0);
        let (r, g, b) = linear_rgb_from_xyz(x, y, z);
        assert!((r - 50.0).abs() < 1e-3 && (g - 20.0).abs() < 1e-3 && (b - 80.0).abs() < 1e-3);
    }

    #[test]
    fn degrees_are_sanitized() {
        assert!((sanitize_degrees(-90.0) - 270.0).abs() < 1e-6);
        assert!((sanitize_degrees(450.0) - 90.0).abs() < 1e-6);
    }
}
