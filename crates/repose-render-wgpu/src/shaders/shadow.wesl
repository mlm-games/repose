import super::common::G;

struct VSOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) xywh: vec4<f32>,
    @location(1) radii: vec4<f32>,
    @location(2) color: vec4<f32>,
    @location(3) fwd_mat: vec4<f32>,
    @location(4) half_px: vec2<f32>,
    @location(5) sigma_px: vec2<f32>,
    @location(6) pos_ndc: vec2<f32>,
};

@vertex
fn vs_main(
    @location(0) xywh: vec4<f32>,
    @location(1) radii: vec4<f32>,
    @location(2) color: vec4<f32>,
    @location(3) fwd_mat: vec4<f32>,
    @location(4) half_px: vec2<f32>,
    @location(5) sigma_px: vec2<f32>,
    @builtin(vertex_index) v: u32,
) -> VSOut {
    var positions = array<vec2<f32>, 6>(
        vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(1.0, 1.0),
        vec2(0.0, 0.0), vec2(1.0, 1.0), vec2(0.0, 1.0)
    );
    let p = positions[v];
    let half = 0.5 * xywh.zw;
    let corner = (p * 2.0 - 1.0) * half;
    let rotated = vec2(
        fwd_mat.x * corner.x + fwd_mat.y * corner.y,
        fwd_mat.z * corner.x + fwd_mat.w * corner.y,
    );
    let pos_ndc = xywh.xy + rotated;

    var out: VSOut;
    out.pos = vec4(pos_ndc, 0.0, 1.0);
    out.xywh = xywh;
    out.radii = radii;
    out.color = color;
    out.fwd_mat = fwd_mat;
    out.half_px = half_px;
    out.sigma_px = sigma_px;
    out.pos_ndc = pos_ndc;
    return out;
}

// Fast error-function approximation (Evan Wallace / Abramowitz & Stegun).
fn erf_vec4(x: vec4<f32>) -> vec4<f32> {
    let s = sign(x);
    let a = abs(x);
    let t = 1.0 + (0.278393 + (0.230389 + 0.078108 * a * a) * a) * a;
    let t2 = t * t;
    return s - s / (t2 * t2);
}

fn shadow_coverage(
    p: vec2<f32>,
    half: vec2<f32>,
    radii: vec4<f32>,
    sigma: vec2<f32>,
) -> f32 {
    let sx = max(sigma.x, 1e-4);
    let sy = max(sigma.y, 1e-4);
    let inv_sqrt2_sx = 0.70710678 / sx;
    let inv_sqrt2_sy = 0.70710678 / sy;

    if (all(radii <= vec4<f32>(0.0))) {
        let e = erf_vec4(vec4<f32>(
            (p.x + half.x) * inv_sqrt2_sx,
            (p.x - half.x) * inv_sqrt2_sx,
            (p.y + half.y) * inv_sqrt2_sy,
            (p.y - half.y) * inv_sqrt2_sy,
        ));
        return clamp(0.25 * (e.x - e.y) * (e.z - e.w), 0.0, 1.0);
    }

    let low = p.y - half.y;
    let high = p.y + half.y;
    let start = clamp(-3.0 * sy, low, high);
    let end = clamp(3.0 * sy, low, high);
    let span = end - start;
    if (span <= 1e-5) {
        return 0.0;
    }

    let step = span * 0.25;
    let inv_2sy2 = -0.5 / (sy * sy);
    var acc = 0.0;
    var w_sum = 0.0;
    for (var i = 0; i < 4; i = i + 1) {
        let q = start + (f32(i) + 0.5) * step;
        let box_y = p.y - q;
        let top = box_y >= 0.0;
        let r_l = select(radii.w, radii.x, top);
        let r_r = select(radii.z, radii.y, top);
        let dy_l = min(half.y - r_l - abs(box_y), 0.0);
        let dy_r = min(half.y - r_r - abs(box_y), 0.0);
        let left_w = half.x - r_l + sqrt(max(0.0, r_l * r_l - dy_l * dy_l));
        let right_w = half.x - r_r + sqrt(max(0.0, r_r * r_r - dy_r * dy_r));
        let ex = erf_vec4(vec4<f32>(
            (p.x + left_w) * inv_sqrt2_sx,
            (p.x - right_w) * inv_sqrt2_sx,
            0.0,
            0.0,
        ));
        let cov_x = 0.5 * (ex.x - ex.y);
        let w = exp(q * q * inv_2sy2);
        acc += cov_x * w;
        w_sum += w;
    }
    let ey = erf_vec4(vec4<f32>(
        end * inv_sqrt2_sy,
        start * inv_sqrt2_sy,
        0.0,
        0.0,
    ));
    let norm = max(0.5 * (ey.x - ey.y), 0.0);
    return clamp(acc * (norm / max(w_sum, 1e-6)), 0.0, 1.0);
}

@fragment
fn fs_main(in: VSOut) -> @location(0) vec4<f32> {
    let p_px = (in.pos_ndc - in.xywh.xy) * G.ndc_to_px;
    let det = max(
        in.fwd_mat.x * in.fwd_mat.w - in.fwd_mat.y * in.fwd_mat.z,
        1e-6,
    );
    let unrotated_px = vec2(
        (in.fwd_mat.w * p_px.x - in.fwd_mat.y * p_px.y) / det,
        (-in.fwd_mat.z * p_px.x + in.fwd_mat.x * p_px.y) / det,
    );
    let half = max(in.half_px, vec2<f32>(0.5));
    let rmax = min(half.x, half.y);
    let r = clamp(in.radii, vec4<f32>(0.0), vec4<f32>(rmax));
    let cov = shadow_coverage(unrotated_px, half, r, in.sigma_px);
    let a = in.color.a * cov;
    return vec4(in.color.rgb * a, a);
}
