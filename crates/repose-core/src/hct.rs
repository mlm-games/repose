//! CAM16 color appearance model, ported from Material's color utilities.
//!
//! Together with CIE L* this forms HCT: CAM16 hue and chroma, L* tone. The
//! viewing conditions are the sRGB-standard frame Material assumes (D65 white
//! point, 200 lux adapting field, L* 50 background, average surround).

use std::f64::consts::PI;
use std::sync::OnceLock;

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

/// Wrap degrees into `0..360`.
pub fn sanitize_degrees(degrees: f64) -> f64 {
    let degrees = degrees % 360.0;
    if degrees < 0.0 {
        degrees + 360.0
    } else {
        degrees
    }
}

/// XYZ to CAM16 cone responses.
const XYZ_TO_CAM16RGB: [[f64; 3]; 3] = [
    [0.401288, 0.650173, -0.051461],
    [-0.250268, 1.204414, 0.045854],
    [-0.002079, 0.048952, 0.953127],
];

/// D65 white point in XYZ.
const WHITE_POINT: [f64; 3] = [95.047, 100.0, 108.883];

/// Cached viewing conditions.
struct Frame {
    n: f64,
    aw: f64,
    nbb: f64,
    ncb: f64,
    c: f64,
    nc: f64,
    rgb_d: [f64; 3],
    fl: f64,
    z: f64,
}

fn frame() -> &'static Frame {
    static FRAME: OnceLock<Frame> = OnceLock::new();
    FRAME.get_or_init(|| {
        // sRGB-standard viewing conditions: 200 lux adapting field, mid-gray
        // background, average surround, no illuminant discounting.
        let adapting_luminance = 200.0 / PI * y_from_lstar(50.0) / 100.0;
        let background_lstar = 50.0;
        let surround = 2.0;

        let f = 0.8 + surround / 10.0;
        let c = if f >= 0.9 {
            lerp(0.59, 0.69, (f - 0.9) * 10.0)
        } else {
            lerp(0.525, 0.59, (f - 0.8) * 10.0)
        };
        let d = f * (1.0 - 1.0 / 3.6 * ((-adapting_luminance - 42.0) / 92.0).exp());
        let d = d.clamp(0.0, 1.0);
        let nc = f;
        let rgb_d = [
            d * (100.0 / WHITE_POINT[0]) + 1.0 - d,
            d * (100.0 / WHITE_POINT[1]) + 1.0 - d,
            d * (100.0 / WHITE_POINT[2]) + 1.0 - d,
        ];
        let k = 1.0 / (5.0 * adapting_luminance + 1.0);
        let k4 = k * k * k * k;
        let k4_f = 1.0 - k4;
        let fl = k4 * adapting_luminance + 0.1 * k4_f * k4_f * (5.0 * adapting_luminance).cbrt();
        let n = y_from_lstar(background_lstar) / WHITE_POINT[1];
        let z = 1.48 + n.sqrt();
        let nbb = 0.725 / n.powf(0.2);
        let ncb = nbb;
        let r_w = XYZ_TO_CAM16RGB[0][0] * WHITE_POINT[0]
            + XYZ_TO_CAM16RGB[0][1] * WHITE_POINT[1]
            + XYZ_TO_CAM16RGB[0][2] * WHITE_POINT[2];
        let g_w = XYZ_TO_CAM16RGB[1][0] * WHITE_POINT[0]
            + XYZ_TO_CAM16RGB[1][1] * WHITE_POINT[1]
            + XYZ_TO_CAM16RGB[1][2] * WHITE_POINT[2];
        let b_w = XYZ_TO_CAM16RGB[2][0] * WHITE_POINT[0]
            + XYZ_TO_CAM16RGB[2][1] * WHITE_POINT[1]
            + XYZ_TO_CAM16RGB[2][2] * WHITE_POINT[2];
        let r_a_factor = (fl * rgb_d[0] * r_w / 100.0).powf(0.42);
        let g_a_factor = (fl * rgb_d[1] * g_w / 100.0).powf(0.42);
        let b_a_factor = (fl * rgb_d[2] * b_w / 100.0).powf(0.42);
        let r_a = 400.0 * r_a_factor / (r_a_factor + 27.13);
        let g_a = 400.0 * g_a_factor / (g_a_factor + 27.13);
        let b_a = 400.0 * b_a_factor / (b_a_factor + 27.13);
        let aw = (2.0 * r_a + g_a + 0.05 * b_a) * nbb;
        Frame {
            n,
            aw,
            nbb,
            ncb,
            c,
            nc,
            rgb_d,
            fl,
            z,
        }
    })
}

fn lerp(start: f64, stop: f64, amount: f64) -> f64 {
    (1.0 - amount) * start + amount * stop
}

/// CAM16 hue (degrees) and chroma of an sRGB color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cam16 {
    pub hue: f64,
    pub chroma: f64,
    pub j: f64,
}

impl Cam16 {
    /// CAM16 coordinates of an 8-bit sRGB color triple.
    pub fn from_rgb(red: u8, green: u8, blue: u8) -> Self {
        let (x, y, z) = xyz_from_linear_rgb(linearized(red), linearized(green), linearized(blue));
        Self::from_xyz(x, y, z)
    }

    /// CAM16 coordinates of a color given in XYZ.
    pub fn from_xyz(x: f64, y: f64, z: f64) -> Self {
        let frame = frame();
        let r_t = XYZ_TO_CAM16RGB[0][0] * x + XYZ_TO_CAM16RGB[0][1] * y + XYZ_TO_CAM16RGB[0][2] * z;
        let g_t = XYZ_TO_CAM16RGB[1][0] * x + XYZ_TO_CAM16RGB[1][1] * y + XYZ_TO_CAM16RGB[1][2] * z;
        let b_t = XYZ_TO_CAM16RGB[2][0] * x + XYZ_TO_CAM16RGB[2][1] * y + XYZ_TO_CAM16RGB[2][2] * z;

        let r_d = frame.rgb_d[0] * r_t;
        let g_d = frame.rgb_d[1] * g_t;
        let b_d = frame.rgb_d[2] * b_t;

        let r_a_f = (frame.fl * r_d.abs() / 100.0).powf(0.42);
        let g_a_f = (frame.fl * g_d.abs() / 100.0).powf(0.42);
        let b_a_f = (frame.fl * b_d.abs() / 100.0).powf(0.42);
        let r_a = r_d.signum() * 400.0 * r_a_f / (r_a_f + 27.13);
        let g_a = g_d.signum() * 400.0 * g_a_f / (g_a_f + 27.13);
        let b_a = b_d.signum() * 400.0 * b_a_f / (b_a_f + 27.13);

        let a = (11.0 * r_a - 12.0 * g_a + b_a) / 11.0;
        let b = (r_a + g_a - 2.0 * b_a) / 9.0;
        let u = (20.0 * r_a + 20.0 * g_a + 21.0 * b_a) / 20.0;
        let p2 = (40.0 * r_a + 20.0 * g_a + b_a) / 20.0;

        let atan_degrees = b.atan2(a) * 180.0 / PI;
        let hue = if atan_degrees < 0.0 {
            atan_degrees + 360.0
        } else if atan_degrees >= 360.0 {
            atan_degrees - 360.0
        } else {
            atan_degrees
        };

        let ac = p2 * frame.nbb;
        let j = 100.0 * (ac / frame.aw).powf(frame.c * frame.z);

        let hue_prime = if hue < 20.14 { hue + 360.0 } else { hue };
        let e_hue = 0.25 * ((hue_prime * PI / 180.0 + 2.0).cos() + 3.8);
        let p1 = 50000.0 / 13.0 * e_hue * frame.nc * frame.ncb;
        let t = p1 * (a * a + b * b).sqrt() / (u + 0.305);
        let alpha = t.powf(0.9) * (1.64 - 0.29f64.powf(frame.n)).powf(0.73);
        let chroma = alpha * (j / 100.0).sqrt();

        Self { hue, chroma, j }
    }

    /// HCT hue: the CAM16 hue.
    pub fn hct_hue(&self) -> f64 {
        self.hue
    }

    /// HCT chroma: the CAM16 chroma.
    pub fn hct_chroma(&self) -> f64 {
        self.chroma
    }
}

/// CAM16 cone responses back to XYZ.
const CAM16RGB_TO_XYZ: [[f64; 3]; 3] = [
    [1.8620678, -1.0112547, 0.14918678],
    [0.38752654, 0.62144744, -0.00897398],
    [-0.0158415, -0.03412294, 1.0499644],
];

impl Cam16 {
    /// XYZ from adapted cone responses - the inverse of the response stage
    /// the forward transform computes.
    pub fn xyz_from_responses(r_a: f64, g_a: f64, b_a: f64) -> (f64, f64, f64) {
        let frame = frame();
        let response = |a: f64, d: f64| -> f64 {
            let af = 27.13 * a.abs() / (400.0 - a.abs());
            let d_value = 100.0 / frame.fl * af.powf(1.0 / 0.42);
            a.signum() * d_value / d
        };
        let r = response(r_a, frame.rgb_d[0]);
        let g = response(g_a, frame.rgb_d[1]);
        let b = response(b_a, frame.rgb_d[2]);
        (
            CAM16RGB_TO_XYZ[0][0] * r + CAM16RGB_TO_XYZ[0][1] * g + CAM16RGB_TO_XYZ[0][2] * b,
            CAM16RGB_TO_XYZ[1][0] * r + CAM16RGB_TO_XYZ[1][1] * g + CAM16RGB_TO_XYZ[1][2] * b,
            CAM16RGB_TO_XYZ[2][0] * r + CAM16RGB_TO_XYZ[2][1] * g + CAM16RGB_TO_XYZ[2][2] * b,
        )
    }
}

impl Cam16 {
    /// Adapted cone responses from CAM16 lightness, chroma and hue.
    pub fn responses_from_jch(hue: f64, chroma: f64, j: f64) -> (f64, f64, f64) {
        let frame = frame();
        let alpha = if chroma == 0.0 || j == 0.0 {
            0.0
        } else {
            chroma / (j / 100.0).sqrt()
        };
        let t = (alpha / (1.64 - 0.29f64.powf(frame.n)).powf(0.73)).powf(1.0 / 0.9);
        let h_rad = hue.to_radians();
        let e_hue = 0.25 * ((h_rad + 2.0).cos() + 3.8);
        let ac = frame.aw * (j / 100.0).powf(1.0 / (frame.c * frame.z));
        let p1 = e_hue * (50000.0 / 13.0) * frame.nc * frame.ncb;
        // The forward model defines A = p2 * nbb without the CIECAM02
        // -0.305 term, so p2 is recovered directly.
        let p2 = ac / frame.nbb;
        let gamma = 23.0 * (p2 + 0.305) * t
            / (23.0 * p1 + 11.0 * t * h_rad.cos() + 108.0 * t * h_rad.sin());
        let a = gamma * h_rad.cos();
        let b = gamma * h_rad.sin();
        let r_a = (460.0 * p2 + 451.0 * a + 288.0 * b) / 1403.0;
        let g_a = (460.0 * p2 - 891.0 * a - 261.0 * b) / 1403.0;
        let b_a = (460.0 * p2 - 220.0 * a - 6300.0 * b) / 1403.0;
        (r_a, g_a, b_a)
    }

    /// XYZ from CAM16 lightness, chroma and hue.
    pub fn xyz_from_jch(hue: f64, chroma: f64, j: f64) -> (f64, f64, f64) {
        let (r_a, g_a, b_a) = Self::responses_from_jch(hue, chroma, j);
        Self::xyz_from_responses(r_a, g_a, b_a)
    }
}

/// CIE L* tone of an 8-bit sRGB color.
pub fn tone_of_rgb(red: u8, green: u8, blue: u8) -> f64 {
    let (_, y, _) = xyz_from_linear_rgb(linearized(red), linearized(green), linearized(blue));
    lstar_from_y(y)
}

/// Compose `HctSolver.chromaticAdaptation`: cone response to adapted
/// response.
pub fn chromatic_adaptation(component: f64) -> f64 {
    let af = component.abs().powf(0.42);
    component.signum() * 400.0 * af / (af + 27.13)
}

/// Compose `HctSolver.inverseChromaticAdaptation`.
pub fn inverse_chromatic_adaptation(adapted: f64) -> f64 {
    let adapted_abs = adapted.abs();
    let base = (27.13 * adapted_abs / (400.0 - adapted_abs)).max(0.0);
    adapted.signum() * base.powf(1.0 / 0.42)
}

/// Largest critical plane below `x` (Compose `criticalPlaneBelow`).
pub fn critical_plane_below(x: f64) -> i32 {
    (x - 0.5).floor() as i32
}

/// Smallest critical plane above `x` (Compose `criticalPlaneAbove`).
pub fn critical_plane_above(x: f64) -> i32 {
    (x - 0.5).ceil() as i32
}

/// Whether a coordinate is inside the 0..100 gamut (Compose `isBounded`).
pub fn is_bounded(x: f64) -> bool {
    (0.0..=100.0).contains(&x)
}

/// Wrap radians into `0..2pi` (Compose `sanitizeRadians`).
pub fn sanitize_radians(angle: f64) -> f64 {
    (angle + PI * 8.0) % (PI * 2.0)
}

/// Linear-RGB weights of Y in XYZ.
const Y_FROM_LINRGB: [f64; 3] = [0.2126, 0.7152, 0.0722];

/// CAM16 scaled-discount responses back to linear RGB.
const LINRGB_FROM_SCALED_DISCOUNT: [f64; 9] = [
    1373.2198709594231,
    -1100.4251190754821,
    -7.278681089101213,
    -271.815969077903,
    559.6580465940733,
    -32.46047482791194,
    1.9622899599665666,
    -57.173814538844006,
    308.7233197812385,
];

/// Linear RGB to CAM16 scaled-discount responses.
const SCALED_DISCOUNT_FROM_LINRGB: [f64; 9] = [
    0.001200833568784504,
    0.002389694492170889,
    0.0002795742885861124,
    0.0005891086651375999,
    0.0029785502573438758,
    0.0003270666104008398,
    0.00010146692491640572,
    0.0005364214359186694,
    0.0032979401770712076,
];

/// `1 / (1.64 - 0.29^n)^0.73` for the default frame.
fn t_inner_coeff() -> f64 {
    let n = frame().n;
    1.0 / (1.64 - 0.29f64.powf(n)).powf(0.73)
}

/// `1 / (c * z)` for the default frame.
fn ac_exponent() -> f64 {
    let f = frame();
    1.0 / (f.c * f.z)
}

/// Midpoint linear-RGB values of the 8-bit channel boundaries, the critical
/// planes the solver bisects between.
fn critical_planes() -> &'static [f64; 256] {
    static PLANES: OnceLock<[f64; 256]> = OnceLock::new();
    PLANES.get_or_init(|| {
        let mut planes = [0.0; 256];
        for (i, plane) in planes.iter_mut().enumerate() {
            *plane = if i == 255 {
                100.0
            } else {
                // Same buckets as the reference: midpoint of each 8-bit step.
                let normalized = (i as f64 + 0.5) / 255.0;
                if normalized <= 0.040449936 {
                    normalized / 12.92 * 100.0
                } else {
                    ((normalized + 0.055) / 1.055).powf(2.4) * 100.0
                }
            };
        }
        planes
    })
}

fn signum(num: f64) -> f64 {
    if num < 0.0 {
        -1.0
    } else if num == 0.0 {
        0.0
    } else {
        1.0
    }
}

/// Delinearize a linear-RGB component on the 0..255 scale without rounding.
fn true_delinearized(component: f64) -> f64 {
    let normalized = component / 100.0;
    let delinearized = if normalized <= 0.0031308 {
        normalized * 12.92
    } else {
        1.055 * normalized.powf(1.0 / 2.4) - 0.055
    };
    delinearized * 255.0
}

fn argb_from_linrgb(red: f64, green: f64, blue: f64) -> (u8, u8, u8) {
    (delinearized(red), delinearized(green), delinearized(blue))
}

/// CAM16 hue of a linear-RGB color, in radians.
fn hue_of(red: f64, green: f64, blue: f64) -> f64 {
    let m = SCALED_DISCOUNT_FROM_LINRGB;
    let r_d = red * m[0] + green * m[1] + blue * m[2];
    let g_d = red * m[3] + green * m[4] + blue * m[5];
    let b_d = red * m[6] + green * m[7] + blue * m[8];
    let r_a = chromatic_adaptation(r_d);
    let g_a = chromatic_adaptation(g_d);
    let b_a = chromatic_adaptation(b_d);
    let a = (11.0 * r_a - 12.0 * g_a + b_a) / 11.0;
    let b = (r_a + g_a - 2.0 * b_a) / 9.0;
    b.atan2(a)
}

fn are_in_cyclic_order(a: f64, b: f64, c: f64) -> bool {
    let delta_ab = sanitize_radians(b - a);
    let delta_ac = sanitize_radians(c - a);
    delta_ab < delta_ac
}

fn intercept(source: f64, mid: f64, target: f64) -> f64 {
    if target == source {
        return target;
    }
    (mid - source) / (target - source)
}

fn coordinate(axis: usize, red: f64, green: f64, blue: f64) -> f64 {
    match axis {
        0 => red,
        1 => green,
        _ => blue,
    }
}

/// Newton iteration for J given a hue, chroma and target Y; `None` when the
/// result leaves the sRGB cube.
fn find_result_by_j(hue_rad: f64, chroma: f64, y: f64) -> Option<(u8, u8, u8)> {
    let frame = frame();
    let mut j = y.sqrt() * 11.0;
    let e_hue = 0.25 * ((hue_rad + 2.0).cos() + 3.8);
    let p1 = e_hue * (50000.0 / 13.0) * frame.nc * frame.ncb;
    let h_sin = hue_rad.sin();
    let h_cos = hue_rad.cos();
    let t_inner = t_inner_coeff();
    let ac_exp = ac_exponent();
    let m = LINRGB_FROM_SCALED_DISCOUNT;
    for round in 0..5 {
        let j_normalized = j / 100.0;
        let alpha = if chroma == 0.0 || j == 0.0 {
            0.0
        } else {
            chroma / j_normalized.sqrt()
        };
        let t = (alpha * t_inner).powf(1.0 / 0.9);
        let ac = frame.aw * j_normalized.powf(ac_exp);
        let p2 = ac / frame.nbb;
        let gamma = 23.0 * (p2 + 0.305) * t / (23.0 * p1 + 11.0 * t * h_cos + 108.0 * t * h_sin);
        let a = gamma * h_cos;
        let b = gamma * h_sin;
        let r_a = (460.0 * p2 + 451.0 * a + 288.0 * b) / 1403.0;
        let g_a = (460.0 * p2 - 891.0 * a - 261.0 * b) / 1403.0;
        let b_a = (460.0 * p2 - 220.0 * a - 6300.0 * b) / 1403.0;
        let r_c = inverse_chromatic_adaptation(r_a);
        let g_c = inverse_chromatic_adaptation(g_a);
        let b_c = inverse_chromatic_adaptation(b_a);
        let lin_r = r_c * m[0] + g_c * m[1] + b_c * m[2];
        let lin_g = r_c * m[3] + g_c * m[4] + b_c * m[5];
        let lin_b = r_c * m[6] + g_c * m[7] + b_c * m[8];
        if lin_r < 0.0 || lin_g < 0.0 || lin_b < 0.0 {
            return None;
        }
        let fnj = Y_FROM_LINRGB[0] * lin_r + Y_FROM_LINRGB[1] * lin_g + Y_FROM_LINRGB[2] * lin_b;
        if fnj <= 0.0 {
            return None;
        }
        if round == 4 || (fnj - y).abs() < 0.002 {
            if lin_r > 100.01 || lin_g > 100.01 || lin_b > 100.01 {
                return None;
            }
            return Some(argb_from_linrgb(lin_r, lin_g, lin_b));
        }
        j -= (fnj - y) * j / (2.0 * fnj);
    }
    None
}

/// Bisect the edge of the Y-plane/RGB-cube intersection with the target hue
/// along the critical planes, giving the most saturated in-gamut color.
fn bisect_to_limit(y: f64, target_hue: f64) -> (u8, u8, u8) {
    let planes = critical_planes();
    let (mut left_r, mut left_g, mut left_b) = (-1.0, -1.0, -1.0);
    let mut left_hue = 0.0;
    let (mut right_r, mut right_g, mut right_b) = (-1.0, -1.0, -1.0);
    let mut right_hue = 0.0;
    let mut initialized = false;
    let mut uncut = true;
    for n in 0..12 {
        let coord_a = if n % 4 <= 1 { 0.0 } else { 100.0 };
        let coord_b = if n % 2 == 0 { 0.0 } else { 100.0 };
        let (mid_r, mid_g, mid_b);
        if n < 4 {
            mid_r =
                (y - coord_a * Y_FROM_LINRGB[1] - coord_b * Y_FROM_LINRGB[2]) / Y_FROM_LINRGB[0];
            mid_g = coord_a;
            mid_b = coord_b;
            if !is_bounded(mid_r) {
                continue;
            }
        } else if n < 8 {
            mid_r = coord_b;
            mid_g =
                (y - coord_b * Y_FROM_LINRGB[0] - coord_a * Y_FROM_LINRGB[2]) / Y_FROM_LINRGB[1];
            mid_b = coord_a;
            if !is_bounded(mid_g) {
                continue;
            }
        } else {
            mid_r = coord_a;
            mid_g = coord_b;
            mid_b =
                (y - coord_a * Y_FROM_LINRGB[0] - coord_b * Y_FROM_LINRGB[1]) / Y_FROM_LINRGB[2];
            if !is_bounded(mid_b) {
                continue;
            }
        }
        let mid_hue = hue_of(mid_r, mid_g, mid_b);
        if !initialized {
            left_r = mid_r;
            left_g = mid_g;
            left_b = mid_b;
            left_hue = mid_hue;
            right_r = mid_r;
            right_g = mid_g;
            right_b = mid_b;
            right_hue = mid_hue;
            initialized = true;
            continue;
        }
        if uncut || are_in_cyclic_order(left_hue, mid_hue, right_hue) {
            uncut = false;
            if are_in_cyclic_order(left_hue, target_hue, mid_hue) {
                right_r = mid_r;
                right_g = mid_g;
                right_b = mid_b;
                right_hue = mid_hue;
            } else {
                left_r = mid_r;
                left_g = mid_g;
                left_b = mid_b;
                left_hue = mid_hue;
            }
        }
    }

    for axis in 0..3 {
        let left = coordinate(axis, left_r, left_g, left_b);
        let right = coordinate(axis, right_r, right_g, right_b);
        if left == right {
            continue;
        }
        let (mut l_plane, mut r_plane) = if left < right {
            (
                critical_plane_below(true_delinearized(left)),
                critical_plane_above(true_delinearized(right)),
            )
        } else {
            (
                critical_plane_above(true_delinearized(left)),
                critical_plane_below(true_delinearized(right)),
            )
        };
        for _ in 0..8 {
            if (r_plane - l_plane).abs() <= 1 {
                break;
            }
            let m_plane = (l_plane + r_plane).div_euclid(2);
            let t = intercept(
                coordinate(axis, left_r, left_g, left_b),
                planes[m_plane.clamp(0, 255) as usize],
                coordinate(axis, right_r, right_g, right_b),
            );
            let mid_r = left_r + (right_r - left_r) * t;
            let mid_g = left_g + (right_g - left_g) * t;
            let mid_b = left_b + (right_b - left_b) * t;
            let mid_hue = hue_of(mid_r, mid_g, mid_b);
            if are_in_cyclic_order(left_hue, target_hue, mid_hue) {
                right_r = mid_r;
                right_g = mid_g;
                right_b = mid_b;
                r_plane = m_plane;
            } else {
                left_r = mid_r;
                left_g = mid_g;
                left_b = mid_b;
                left_hue = mid_hue;
                l_plane = m_plane;
            }
        }
    }
    argb_from_linrgb(
        (left_r + right_r) / 2.0,
        (left_g + right_g) / 2.0,
        (left_b + right_b) / 2.0,
    )
}

/// Solve for the sRGB color with the given CAM16 hue/chroma at a target tone,
/// following Material's `HctSolver.solveToInt`: an exact Newton solve first,
/// then a bisection along the gamut boundary.
pub fn solve_rgb(hue: f64, chroma: f64, tone: f64) -> (u8, u8, u8) {
    if chroma < 0.0001 || tone < 0.0001 || tone > 99.9999 {
        let gray = delinearized(y_from_lstar(tone.clamp(0.0, 100.0)));
        return (gray, gray, gray);
    }
    let hue_rad = sanitize_degrees(hue).to_radians();
    let y = y_from_lstar(tone);
    if let Some(rgb) = find_result_by_j(hue_rad, chroma, y) {
        return rgb;
    }
    bisect_to_limit(y, hue_rad)
}

/// One hue/chroma family of colors at every tone
/// (Compose `TonalPalette`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TonalPalette {
    pub hue: f64,
    pub chroma: f64,
}

impl TonalPalette {
    pub fn new(hue: f64, chroma: f64) -> Self {
        Self { hue, chroma }
    }

    /// Palette of a color: its CAM16 hue and chroma.
    pub fn of_color(red: u8, green: u8, blue: u8) -> Self {
        let cam = Cam16::from_rgb(red, green, blue);
        Self::new(cam.hue, cam.chroma)
    }

    /// The color at the given tone (0 black .. 100 white).
    pub fn tone(&self, tone: f64) -> crate::Color {
        let (r, g, b) = solve_rgb(self.hue, self.chroma, tone);
        crate::Color::from_rgba(r, g, b, 255)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grays_are_achromatic() {
        for gray in [0u8, 64, 128, 192, 255] {
            let cam = Cam16::from_rgb(gray, gray, gray);
            assert!(cam.chroma < 1.0, "gray {gray} has chroma {}", cam.chroma);
        }
    }

    #[test]
    fn pure_hues_land_in_their_quadrants() {
        let red = Cam16::from_rgb(255, 0, 0);
        let green = Cam16::from_rgb(0, 255, 0);
        let blue = Cam16::from_rgb(0, 0, 255);
        assert!((20.0..35.0).contains(&red.hue), "red hue {}", red.hue);
        assert!(
            (130.0..150.0).contains(&green.hue),
            "green hue {}",
            green.hue
        );
        assert!((270.0..295.0).contains(&blue.hue), "blue hue {}", blue.hue);
    }

    #[test]
    fn saturation_raises_chroma() {
        let muted = Cam16::from_rgb(120, 100, 110);
        let vivid = Cam16::from_rgb(220, 20, 120);
        assert!(vivid.chroma > muted.chroma);
    }

    #[test]
    fn jch_round_trips_through_the_forward_model() {
        for rgb in [
            (255u8, 0u8, 0u8),
            (0, 128, 255),
            (40, 200, 90),
            (180, 120, 60),
        ] {
            let cam = Cam16::from_rgb(rgb.0, rgb.1, rgb.2);
            let (x, y, z) =
                xyz_from_linear_rgb(linearized(rgb.0), linearized(rgb.1), linearized(rgb.2));
            let (rx, ry, rz) = Cam16::xyz_from_jch(cam.hue, cam.chroma, cam.j);
            assert!(
                (rx - x).abs() < 0.5 && (ry - y).abs() < 0.5 && (rz - z).abs() < 0.5,
                "{rgb:?}: got ({rx}, {ry}, {rz}) from ({x}, {y}, {z})"
            );
        }
    }

    #[test]
    fn adapted_responses_invert_back_to_xyz() {
        let frame = frame();
        let (x, y, z) = xyz_from_linear_rgb(50.0, 20.0, 80.0);
        let cone = |row: usize| {
            XYZ_TO_CAM16RGB[row][0] * x + XYZ_TO_CAM16RGB[row][1] * y + XYZ_TO_CAM16RGB[row][2] * z
        };
        let response = |t: f64, d: f64| {
            let value = frame.fl * (d * t).abs() / 100.0;
            let af = value.powf(0.42);
            (d * t).signum() * 400.0 * af / (af + 27.13)
        };
        let r_a = response(cone(0), frame.rgb_d[0]);
        let g_a = response(cone(1), frame.rgb_d[1]);
        let b_a = response(cone(2), frame.rgb_d[2]);
        let (rx, ry, rz) = Cam16::xyz_from_responses(r_a, g_a, b_a);
        assert!(
            (rx - x).abs() < 1e-2 && (ry - y).abs() < 1e-2 && (rz - z).abs() < 1e-2,
            "got ({rx}, {ry}, {rz}) from ({x}, {y}, {z})"
        );
    }

    #[test]
    fn chromatic_adaptation_round_trips() {
        assert_eq!(chromatic_adaptation(0.0), 0.0);
        for component in [-100.0, -42.5, -1.0, 1.0, 17.0, 60.0, 99.9] {
            let adapted = chromatic_adaptation(component);
            let back = inverse_chromatic_adaptation(adapted);
            assert!(
                (back - component).abs() < 1e-6,
                "{component} -> {adapted} -> {back}"
            );
        }
    }

    #[test]
    fn critical_planes_bracket_the_value() {
        for x in [0.0, 1.2, 7.5, 42.9, 100.0] {
            let below = critical_plane_below(x) as f64 + 0.5;
            let above = critical_plane_above(x) as f64 + 0.5;
            assert!(below <= x && x <= above, "{x} not bracketed");
            assert!(above - below <= 1.0 + 1e-9, "{x} planes too far apart");
        }
    }

    #[test]
    fn bounded_checks_the_gamut() {
        assert!(is_bounded(0.0) && is_bounded(100.0));
        assert!(!is_bounded(-0.1) && !is_bounded(100.1));
        assert!((sanitize_radians(-PI / 2.0) - 1.5 * PI).abs() < 1e-9);
    }

    #[test]
    fn solved_colors_hit_the_requested_tone() {
        for tone in [10.0, 30.0, 50.0, 70.0, 90.0] {
            let (r, g, b) = solve_rgb(27.4, 60.0, tone);
            let actual = tone_of_rgb(r, g, b);
            assert!(
                (actual - tone).abs() < 1.5,
                "tone {tone} solved to {actual} ({r}, {g}, {b})"
            );
        }
    }

    #[test]
    fn palette_is_monotonic_and_anchored() {
        let palette = TonalPalette::of_color(200, 40, 40);
        let black = palette.tone(0.0);
        let white = palette.tone(100.0);
        assert!(black.0 < 20 && black.1 < 20 && black.2 < 20, "{black:?}");
        assert!(white.0 > 235 && white.1 > 235 && white.2 > 235, "{white:?}");
        let mut last = -1.0;
        for tone in [10.0, 30.0, 50.0, 70.0, 90.0] {
            let c = palette.tone(tone);
            let luminance =
                xyz_from_linear_rgb(linearized(c.0), linearized(c.1), linearized(c.2)).1;
            assert!(luminance > last, "tone {tone} is not brighter");
            last = luminance;
        }
    }

    #[test]
    fn tone_matches_lstar() {
        assert!((tone_of_rgb(255, 255, 255) - 100.0).abs() < 1e-3);
        assert!(tone_of_rgb(0, 0, 0).abs() < 1e-6);
        assert!((tone_of_rgb(128, 128, 128) - 53.585).abs() < 0.5);
    }
}
