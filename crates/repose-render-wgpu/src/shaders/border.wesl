import super::common::{G, eval_brush_px, sdf_round_box_px};

struct VSOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color0: vec4<f32>,
    @location(1) color1: vec4<f32>,
    @location(2) xywh: vec4<f32>,
    @location(3) radii: vec4<f32>,
    @location(4) fwd_mat: vec4<f32>,
    @location(5) grad: vec4<f32>,
    // Flat data packed into one vector: dash.xy, bits, stroke_px. Separate
    // varyings exceeded WebGL's packing limit on GL-backed browsers.
    @location(7) @interpolate(flat) misc: vec4<u32>,
};

@vertex
fn vs_main(
    @location(0) xywh: vec4<f32>,
    @location(1) radii: vec4<f32>,
    @location(2) color0: vec4<f32>,
    @location(3) color1: vec4<f32>,
    @location(4) fwd_mat: vec4<f32>,
    @location(5) grad: vec4<f32>,
    @location(6) bits: u32,
    @location(7) stroke_px: f32,
    @location(8) dash: vec2<f32>,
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
        fwd_mat.z * corner.x + fwd_mat.w * corner.y
    );
    let pos_ndc = xywh.xy + rotated;

    var out: VSOut;
    out.pos = vec4(pos_ndc, 0.0, 1.0);
    out.color0 = color0;
    out.color1 = color1;
    out.xywh = xywh;
    out.radii = radii;
    out.fwd_mat = fwd_mat;
    out.grad = grad;
    out.misc = vec4<u32>(
        bitcast<u32>(dash.x),
        bitcast<u32>(dash.y),
        bits,
        bitcast<u32>(stroke_px),
    );
    return out;
}

@fragment
fn fs_main(in: VSOut) -> @location(0) vec4<f32> {
    let center_ndc = in.xywh.xy;
    // Same value `pos_ndc` carried before: rebuilt from the fragment
    // position so the varying interface fits WebGL's packing limit.
    // px_x = (ndc_x + 1) * half, px_y = (1 - ndc_y) * half.
    // GL measures the fragment position from the bottom, WebGPU from the top.
    let p_top_down = vec2(
        in.pos.x - (center_ndc.x + 1.0) * G.ndc_to_px.x,
        (1.0 - center_ndc.y) * G.ndc_to_px.y - in.pos.y,
    );
    let p_bottom_up = vec2(
        in.pos.x - (center_ndc.x + 1.0) * G.ndc_to_px.x,
        in.pos.y - (center_ndc.y + 1.0) * G.ndc_to_px.y,
    );
    let p_px = select(p_top_down, p_bottom_up, G.frag.y > 0.5);
    let half_px = 0.5 * in.xywh.zw * G.ndc_to_px;

    let det = max(
        in.fwd_mat.x * in.fwd_mat.w - in.fwd_mat.y * in.fwd_mat.z,
        1e-6,
    );
    let unrotated_px = vec2(
        (in.fwd_mat.w * p_px.x - in.fwd_mat.y * p_px.y) / det,
        (-in.fwd_mat.z * p_px.x + in.fwd_mat.x * p_px.y) / det,
    );

    let dash = vec2(bitcast<f32>(in.misc.x), bitcast<f32>(in.misc.y));
    let stroke = max(bitcast<f32>(in.misc.w), 0.0);
    let radii_clamped = max(in.radii, vec4<f32>(0.0));

    let d_outer = sdf_round_box_px(unrotated_px, half_px, radii_clamped);

    let half_inner = max(half_px - vec2<f32>(stroke, stroke), vec2<f32>(0.0));
    let r_inner = max(radii_clamped - vec4<f32>(stroke), vec4<f32>(0.0));
    let d_inner = sdf_round_box_px(unrotated_px, half_inner, r_inner);

    let w0 = max(fwidth(d_outer), 1e-4);
    let w1 = max(fwidth(d_inner), 1e-4);

    let taps = array<vec2<f32>, 4>(
        vec2(-0.25, -0.25),
        vec2(0.25, -0.25),
        vec2(-0.25, 0.25),
        vec2(0.25, 0.25),
    );
    var ring_sum = 0.0;
    for (var i = 0; i < 4; i++) {
        let p_tap = unrotated_px + taps[i] * vec2(w0, w1);
        let d_o = sdf_round_box_px(p_tap, half_px, radii_clamped);
        let d_i = sdf_round_box_px(p_tap, half_inner, r_inner);
        let c_o = 1.0 - smoothstep(-w0, w0, d_o);
        let c_i = 1.0 - smoothstep(-w1, w1, d_i);
        ring_sum += max(c_o - c_i, 0.0);
    }
    let ring = ring_sum * 0.25;

    let scale_px = vec2(length(vec2(in.fwd_mat.x, in.fwd_mat.z)), length(vec2(in.fwd_mat.y, in.fwd_mat.w)));
    // Brush coordinates are shape-local: recenter so (0,0) is top-left.
    // `half_px` is scaled but `unrotated_px` is un-scaled by the inverse
    // fwd_mat: re-apply the scale magnitude so both live in the same space.
    let local_px = vec2(
        unrotated_px.x * scale_px.x,
        -unrotated_px.y * scale_px.y,
    ) + half_px;
    let base = eval_brush_px(in.color0, in.color1, in.grad, in.misc.z, local_px);

    var dash_factor = 1.0;
    let period = dash.x + dash.y;
    let p_screen = vec2(unrotated_px.x * scale_px.x, -unrotated_px.y * scale_px.y);
    // Take the derivative in uniform control flow: WGSL forbids `fwidth` inside
    // the dash branch (Android's validator enforces it). Estimating from
    // `p_screen` avoids paying the perimeter `atan2` math on solid borders.
    let fw_p = fwidth(p_screen);
    let aa = clamp(max(fw_p.x, fw_p.y), 0.5, 2.0);
    if (period > 0.0 && dash.x > 0.0) {
        let hx = half_px.x;
        let hy = half_px.y;
        let rmax = min(hx, hy);
        let r_tl = min(radii_clamped.x, rmax);
        let r_tr = min(radii_clamped.y, rmax);
        let r_br = min(radii_clamped.z, rmax);
        let r_bl = min(radii_clamped.w, rmax);
        let lt = 2.0 * hx - r_tl - r_tr;
        let arc_tr = r_tr * 1.5707963;
        let lr = 2.0 * hy - r_tr - r_br;
        let arc_br = r_br * 1.5707963;
        let lb = 2.0 * hx - r_br - r_bl;
        let arc_bl = r_bl * 1.5707963;
        let ll = 2.0 * hy - r_bl - r_tl;
        var s = 0.0;
        if (p_screen.x > hx - r_tr && p_screen.y < -hy + r_tr) {
            let v = p_screen - vec2(hx - r_tr, -hy + r_tr);
            s = lt + r_tr * atan2(v.x, -v.y);
        } else if (p_screen.x > hx - r_br && p_screen.y > hy - r_br) {
            let v = p_screen - vec2(hx - r_br, hy - r_br);
            s = lt + arc_tr + lr + r_br * atan2(v.y, v.x);
        } else if (p_screen.x < -hx + r_bl && p_screen.y > hy - r_bl) {
            let v = p_screen - vec2(-hx + r_bl, hy - r_bl);
            s = lt + arc_tr + lr + arc_br + lb + r_bl * atan2(-v.x, v.y);
        } else if (p_screen.x < -hx + r_tl && p_screen.y < -hy + r_tl) {
            let v = p_screen - vec2(-hx + r_tl, -hy + r_tl);
            s = lt + arc_tr + lr + arc_br + lb + arc_bl + ll + r_tl * atan2(-v.y, -v.x);
        } else {
            let d_top = abs(p_screen.y + hy);
            let d_right = abs(p_screen.x - hx);
            let d_bottom = abs(p_screen.y - hy);
            let d_left = abs(p_screen.x + hx);
            if (d_top <= d_right && d_top <= d_bottom && d_top <= d_left) {
                s = p_screen.x + hx - r_tl;
            } else if (d_right <= d_bottom && d_right <= d_left) {
                s = lt + arc_tr + p_screen.y + hy - r_tr;
            } else if (d_bottom <= d_left) {
                s = lt + arc_tr + lr + arc_br + (hx - r_br) - p_screen.x;
            } else {
                s = lt + arc_tr + lr + arc_br + lb + arc_bl + (hy - r_bl) - p_screen.y;
            }
        }
        let d = s - period * floor(s / period);
        dash_factor = 1.0 - smoothstep(dash.x - aa, dash.x + aa, d);
    }

    let a = base.a * ring * dash_factor;
    return vec4(base.rgb * a, a);
}