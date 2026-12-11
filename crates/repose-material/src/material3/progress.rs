#![allow(non_snake_case)]

use std::cell::RefCell;
use std::rc::Rc;

use web_time::Duration;

use repose_core::animation::{
    AnimationSpec, CubicBezier, Easing, KeyframesSpec, RepeatableSpec, SpringSpec,
};
use repose_core::*;
use repose_ui::{Box, anim::animate_f32_from};

use super::*;

/// Configuration for [`CircularProgressIndicator`].
#[derive(Clone, Debug)]
pub struct CircularProgressIndicatorConfig {
    pub size: Dp,
    pub spring_value: bool,
    pub modifier: Modifier,
    pub color: Color,
    pub track_color: Color,
    pub indeterminate_track_color: Color,
    pub stroke_width: Dp,
    pub stroke_cap: StrokeCap,
    pub gap_size: Dp,
    /// Optional two-colour angular gradient for the determinate indicator arc.
    pub arc_gradient: Option<(Color, Color)>,
}

impl Default for CircularProgressIndicatorConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            color: ProgressIndicatorDefaults::circular_color(),
            track_color: ProgressIndicatorDefaults::circular_track_color(),
            indeterminate_track_color:
                ProgressIndicatorDefaults::circular_indeterminate_track_color(),
            stroke_width: ProgressIndicatorDefaults::CIRCULAR_STROKE_WIDTH,
            stroke_cap: StrokeCap::Round,
            gap_size: ProgressIndicatorDefaults::CIRCULAR_TRACK_ACTIVE_SPACE,
            arc_gradient: None,
            size: ProgressIndicatorDefaults::CIRCULAR_INDICATOR_SIZE,
            spring_value: false,
        }
    }
}

fn progress_identity(modifier: &Modifier, kind: &str, instance_id: u64) -> String {
    match modifier.key {
        Some(key) => format!("progress:{kind}:key:{key}"),
        None => format!("progress:{kind}:instance:{instance_id}"),
    }
}

fn indeterminate_spec(duration: Duration) -> AnimationSpec {
    AnimationSpec::tween(duration, Easing::Linear).repeated(RepeatableSpec::infinite())
}

fn determinate_value(key: String, value: f32) -> f32 {
    animate_f32_from(
        key,
        value,
        value,
        AnimationSpec::spring(SpringSpec {
            settle_progress: 0.001,
            ..SpringSpec::new(1.0, 50.0)
        }),
    )
}

struct IndeterminateAnimation {
    value: Rc<RefCell<AnimatedValue<f32>>>,
}

impl IndeterminateAnimation {
    fn get(&self) -> f32 {
        *self.value.borrow().get()
    }
}

fn indeterminate_value(
    key: &str,
    initial: f32,
    spec: AnimationSpec,
    target: Option<f32>,
    keyframes: Option<KeyframesSpec<f32>>,
) -> IndeterminateAnimation {
    let animation_key = format!("progress:driver:{key}");
    let animation = remember_state_with_key(animation_key.clone(), move || {
        let mut animation = AnimatedValue::new(initial, spec);
        if let Some(keyframes) = keyframes {
            animation.set_keyframes(keyframes);
        } else if let Some(target) = target {
            animation.set_target(target);
        }
        animation
    });
    repose_core::animation_driver::touch(&animation_key);
    if !repose_core::animation_driver::is_registered(&animation_key) {
        let animation_for_driver = animation.clone();
        repose_core::animation_driver::register_tracked(
            animation_key.clone(),
            Rc::new(RefCell::new(move || {
                animation_for_driver.borrow_mut().update()
            })),
        );
    }
    let cleanup_key = format!("{animation_key}:cleanup");
    let cleanup_animation_key = animation_key.clone();
    effect_once_with_key(cleanup_key, move || {
        on_unmount(move || animation_driver::unregister(&cleanup_animation_key))
    });
    IndeterminateAnimation { value: animation }
}

const LINEAR_INDETERMINATE_DURATION_MS: f32 = 1750.0;

fn linear_progress_keyframe(delay_ms: f32, duration_ms: f32) -> KeyframesSpec<f32> {
    let start = (delay_ms / LINEAR_INDETERMINATE_DURATION_MS).clamp(0.0, 1.0);
    let end = ((delay_ms + duration_ms) / LINEAR_INDETERMINATE_DURATION_MS).clamp(0.0, 1.0);
    let easing = Easing::Custom(CubicBezier::new(0.3, 0.0, 0.8, 0.15));
    let mut keyframes = Vec::with_capacity(4);
    if start > 0.0 {
        keyframes.push((0.0, 0.0, None));
    }
    keyframes.push((start, 0.0, None));
    keyframes.push((end, 1.0, Some(easing)));
    if end < 1.0 {
        keyframes.push((1.0, 1.0, None));
    }
    KeyframesSpec { keyframes }
}

fn draw_linear_progress_segment(
    scene: &mut Scene,
    rect: Rect,
    start: f32,
    end: f32,
    color: Color,
    cap: StrokeCap,
) {
    let start = start.clamp(0.0, 1.0);
    let end = end.clamp(0.0, 1.0);
    if !start.is_finite() || !end.is_finite() || end <= start {
        return;
    }
    let cap_radius = rect.h * 0.5;
    let use_cap = cap != StrokeCap::Butt && rect.h <= rect.w;
    let (x0, x1, radius) = if use_cap {
        let min_x = rect.x + cap_radius;
        let max_x = rect.x + rect.w - cap_radius;
        let adjusted_start = (rect.x + start * rect.w).clamp(min_x, max_x);
        let adjusted_end = (rect.x + end * rect.w).clamp(min_x, max_x);
        match cap {
            StrokeCap::Round => (
                adjusted_start - cap_radius,
                adjusted_end + cap_radius,
                cap_radius,
            ),
            StrokeCap::Square => (adjusted_start - cap_radius, adjusted_end + cap_radius, 0.0),
            StrokeCap::Butt => (rect.x + start * rect.w, rect.x + end * rect.w, 0.0),
        }
    } else {
        (rect.x + start * rect.w, rect.x + end * rect.w, 0.0)
    };
    if x1 <= x0 {
        return;
    }
    scene.nodes.push(SceneNode::Rect {
        rect: Rect {
            x: x0,
            y: rect.y,
            w: x1 - x0,
            h: rect.h,
        },
        brush: Brush::Solid(color),
        radius: [Px(radius); 4],
    });
}

fn circular_additional_rotation_keyframes() -> KeyframesSpec<f32> {
    let easing = Easing::Custom(CubicBezier::new(0.05, 0.7, 0.1, 1.0));
    KeyframesSpec {
        keyframes: vec![
            (0.0, 0.0, None),
            (0.05, 90.0, None),
            (0.25, 90.0, Some(easing)),
            (0.30, 180.0, None),
            (0.50, 180.0, None),
            (0.55, 270.0, None),
            (0.75, 270.0, None),
            (0.80, 360.0, None),
            (1.0, 360.0, None),
        ],
    }
}

fn circular_sweep_keyframes() -> KeyframesSpec<f32> {
    let easing = Easing::Custom(CubicBezier::new(0.2, 0.0, 0.0, 1.0));
    KeyframesSpec {
        keyframes: vec![
            (0.0, 0.1, None),
            (0.5, 0.87, None),
            (1.0, 0.1, Some(easing)),
        ],
    }
}

/// M3 Circular Progress Indicator.
///
/// Determinate (`Some(0..1)`): draws arc from 12 o'clock clockwise.
/// Indeterminate (`None`): animates a spinning variable-length arc.
pub fn CircularProgressIndicator(
    value: Option<f32>,
    config: CircularProgressIndicatorConfig,
) -> View {
    let instance_id = remember(unique_component_id);
    let identity = progress_identity(&config.modifier, "circular", *instance_id);
    let sz = config.size;
    let val = value.map(|v| {
        let target = if v.is_nan() {
            f32::NAN
        } else {
            v.clamp(0.0, 1.0)
        };
        if config.spring_value {
            determinate_value(format!("{identity}:circular-value"), target)
        } else {
            target
        }
    });
    let (global_animation, add_animation, sweep_animation) = if value.is_none() {
        let spec = indeterminate_spec(Duration::from_millis(6000));
        let add_kf = remember_state_with_key(
            format!("{identity}:circular-add"),
            circular_additional_rotation_keyframes,
        );
        let sweep_kf = remember_state_with_key(
            format!("{identity}:circular-sweep"),
            circular_sweep_keyframes,
        );
        (
            Some(indeterminate_value(
                &format!("{identity}:circular-global"),
                0.0,
                spec,
                Some(1080.0),
                None,
            )),
            Some(indeterminate_value(
                &format!("{identity}:circular-add"),
                0.0,
                spec,
                None,
                Some(add_kf.borrow().clone()),
            )),
            Some(indeterminate_value(
                &format!("{identity}:circular-sweep"),
                0.1,
                spec,
                None,
                Some(sweep_kf.borrow().clone()),
            )),
        )
    } else {
        (None, None, None)
    };

    Box(Modifier::new().size(sz, sz).then(config.modifier).painter(
        move |scene: &mut Scene, rect: Rect, alpha: f32| {
            let stroke_px = config.stroke_width.to_px().0;
            let gap_px = config.gap_size.to_px().0;
            let outer_diameter_px = rect.w.max(1.0);
            let adjusted_gap_px = (if config.stroke_cap == StrokeCap::Butt || rect.h > rect.w {
                gap_px
            } else {
                gap_px + stroke_px
            })
            .max(0.0);
            let gap_sweep_rad = adjusted_gap_px / outer_diameter_px * 2.0;
            let (global_rotation, additional_rotation, sweep_val) =
                if let (Some(global), Some(additional), Some(sweep)) =
                    (&global_animation, &add_animation, &sweep_animation)
                {
                    (global.get(), additional.get(), sweep.get())
                } else {
                    (0.0, 0.0, 0.0)
                };
            let mul_c = |c: Color| {
                Color(
                    c.0,
                    c.1,
                    c.2,
                    ((c.3 as f32) * alpha).clamp(0.0, 255.0) as u8,
                )
            };
            let cx = rect.x + rect.w * 0.5;
            let cy = rect.y + rect.h * 0.5;
            let r = (rect.w.min(rect.h)) * 0.5 - stroke_px * 0.5;
            let circle = Rect {
                x: cx - r,
                y: cy - r,
                w: r * 2.0,
                h: r * 2.0,
            };

            match val {
                Some(p) => {
                    let sweep_rad = p * std::f32::consts::TAU;
                    let start_angle = -std::f32::consts::FRAC_PI_2;
                    let effective_gap = gap_sweep_rad.min(sweep_rad);

                    // Track arc (with gap from indicator)
                    let track_start = start_angle + sweep_rad + effective_gap;
                    let track_sweep = std::f32::consts::TAU - sweep_rad - 2.0 * effective_gap;
                    if config.track_color.3 > 0 && track_sweep.abs() > f32::EPSILON {
                        scene.nodes.push(SceneNode::Arc {
                            rect: circle,
                            start_angle: track_start,
                            sweep_angle: track_sweep,
                            stroke_width: Px(stroke_px),
                            brush: Brush::Solid(mul_c(config.track_color)),
                            cap: config.stroke_cap,
                        });
                    }

                    // Indicator arc
                    if p > 0.0 {
                        let brush = match config.arc_gradient {
                            Some((start, end)) => Brush::Sweep {
                                center: Vec2 { x: r, y: r },
                                start_color: mul_c(start),
                                end_color: mul_c(end),
                            },
                            None => Brush::Solid(mul_c(config.color)),
                        };
                        scene.nodes.push(SceneNode::Arc {
                            rect: circle,
                            start_angle,
                            sweep_angle: sweep_rad,
                            stroke_width: Px(stroke_px),
                            brush,
                            cap: config.stroke_cap,
                        });
                    }
                }
                None => {
                    let radians =
                        (global_rotation + additional_rotation) * std::f32::consts::PI / 180.0;
                    let start_angle = radians;
                    let sweep_rad = sweep_val * std::f32::consts::TAU;
                    let effective_gap = gap_sweep_rad.min(sweep_rad);

                    // Track arc (with gap from indicator)
                    let track_start = start_angle + sweep_rad + effective_gap;
                    let track_sweep = std::f32::consts::TAU - sweep_rad - 2.0 * effective_gap;
                    if config.indeterminate_track_color.3 > 0 && track_sweep.abs() > f32::EPSILON {
                        scene.nodes.push(SceneNode::Arc {
                            rect: circle,
                            start_angle: track_start,
                            sweep_angle: track_sweep,
                            stroke_width: Px(stroke_px),
                            brush: Brush::Solid(mul_c(config.indeterminate_track_color)),
                            cap: config.stroke_cap,
                        });
                    }

                    // Indicator arc
                    scene.nodes.push(SceneNode::Arc {
                        rect: circle,
                        start_angle,
                        sweep_angle: sweep_rad,
                        stroke_width: Px(stroke_px),
                        brush: Brush::Solid(mul_c(config.color)),
                        cap: config.stroke_cap,
                    });
                }
            }
        },
    ))
    .semantics(Semantics {
        role: Role::ProgressBar,
        value: val.map(|v| {
            let semantic = if v.is_finite() { v } else { 0.0 };
            format!("{}%", (semantic * 100.0).round() as i32)
        }),
        ..Default::default()
    })
}

/// Configuration for [`CircularWavyProgressIndicator`].
#[derive(Clone, Debug)]
pub struct CircularWavyProgressIndicatorConfig {
    pub size: Dp,
    pub spring_value: bool,
    pub modifier: Modifier,
    pub color: Color,
    pub track_color: Color,
    pub indeterminate_track_color: Color,
    pub stroke_width: Dp,
    pub stroke_cap: StrokeCap,
    pub gap_size: Dp,
    /// Wave amplitude factor from `0.0` (plain circle) to `1.0` (full wave). Default: `1.0`
    pub amplitude: f32,
    /// Preferred wavelength of one wave along the circumference. Default: `15.0` dp
    pub wavelength: Dp,
    /// Wave travel speed in dp per second. Default matches [`Self::wavelength`].
    pub wave_speed: Dp,
}

impl Default for CircularWavyProgressIndicatorConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            color: ProgressIndicatorDefaults::circular_color(),
            track_color: ProgressIndicatorDefaults::wavy_track_color(),
            indeterminate_track_color: ProgressIndicatorDefaults::wavy_track_color(),
            stroke_width: ProgressIndicatorDefaults::CIRCULAR_STROKE_WIDTH,
            stroke_cap: StrokeCap::Round,
            gap_size: ProgressIndicatorDefaults::CIRCULAR_TRACK_ACTIVE_SPACE,
            size: ProgressIndicatorDefaults::CIRCULAR_WAVE_SIZE,
            spring_value: false,
            amplitude: 1.0,
            wavelength: ProgressIndicatorDefaults::CIRCULAR_WAVE_WAVELENGTH,
            wave_speed: ProgressIndicatorDefaults::CIRCULAR_WAVE_WAVELENGTH,
        }
    }
}

type Pt = (f32, f32);

fn pt_add(a: Pt, b: Pt) -> Pt {
    (a.0 + b.0, a.1 + b.1)
}
fn pt_sub(a: Pt, b: Pt) -> Pt {
    (a.0 - b.0, a.1 - b.1)
}
fn pt_scale(a: Pt, s: f32) -> Pt {
    (a.0 * s, a.1 * s)
}
fn pt_dot(a: Pt, b: Pt) -> f32 {
    a.0 * b.0 + a.1 * b.1
}
fn pt_len(a: Pt) -> f32 {
    pt_dot(a, a).sqrt()
}
fn pt_unit(a: Pt) -> Pt {
    let l = pt_len(a);
    if l > f32::EPSILON {
        pt_scale(a, 1.0 / l)
    } else {
        (0.0, 0.0)
    }
}
fn pt_rot90(a: Pt) -> Pt {
    (-a.1, a.0)
}
fn pt_lerp(a: Pt, b: Pt, t: f32) -> Pt {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}
fn pt_rotate(a: Pt, cos: f32, sin: f32) -> Pt {
    (a.0 * cos - a.1 * sin, a.0 * sin + a.1 * cos)
}

#[derive(Clone, Copy)]
struct CubicBez {
    p0: Pt,
    c0: Pt,
    c1: Pt,
    p1: Pt,
}

impl CubicBez {
    fn straight(a: Pt, b: Pt) -> Self {
        Self {
            p0: a,
            c0: pt_lerp(a, b, 1.0 / 3.0),
            c1: pt_lerp(a, b, 2.0 / 3.0),
            p1: b,
        }
    }
    fn reversed(self) -> Self {
        Self {
            p0: self.p1,
            c0: self.c1,
            c1: self.c0,
            p1: self.p0,
        }
    }
    fn point(&self, t: f32) -> Pt {
        let u = 1.0 - t;
        let w0 = u * u * u;
        let w1 = 3.0 * u * u * t;
        let w2 = 3.0 * u * t * t;
        let w3 = t * t * t;
        (
            self.p0.0 * w0 + self.c0.0 * w1 + self.c1.0 * w2 + self.p1.0 * w3,
            self.p0.1 * w0 + self.c0.1 * w1 + self.c1.1 * w2 + self.p1.1 * w3,
        )
    }
    fn circular_arc(center: Pt, p0: Pt, p1: Pt) -> Self {
        let d0 = pt_sub(p0, center);
        let d1 = pt_sub(p1, center);
        let u0 = pt_unit(d0);
        let u1 = pt_unit(d1);
        let r0 = pt_rot90(u0);
        let r1 = pt_rot90(u1);
        let clockwise = pt_dot(r0, d1) >= 0.0;
        let cosa = pt_dot(u0, u1).clamp(-1.0, 1.0);
        if cosa > 0.999 {
            return Self::straight(p0, p1);
        }
        let k = pt_len(d0) * 4.0 / 3.0 * ((2.0 * (1.0 - cosa)).sqrt() - (1.0 - cosa * cosa).sqrt())
            / (1.0 - cosa)
            * if clockwise { 1.0 } else { -1.0 };
        Self {
            p0,
            c0: pt_add(p0, pt_scale(r0, k)),
            c1: pt_sub(p1, pt_scale(r1, k)),
            p1,
        }
    }
    fn transformed(&self, f: impl Fn(Pt) -> Pt) -> Self {
        Self {
            p0: f(self.p0),
            c0: f(self.c0),
            c1: f(self.c1),
            p1: f(self.p1),
        }
    }
}

fn line_intersection(p0: Pt, d0: Pt, p1: Pt, d1: Pt) -> Option<Pt> {
    let rd1 = pt_rot90(d1);
    let den = pt_dot(d0, rd1);
    if den.abs() < 1e-4 {
        return None;
    }
    let num = pt_dot(pt_sub(p1, p0), rd1);
    if den.abs() < 1e-4 * num.abs() {
        return None;
    }
    Some(pt_add(p0, pt_scale(d0, num / den)))
}

#[allow(clippy::too_many_arguments)]
fn flanking_curve(
    round_cut: f32,
    smoothing: f32,
    corner: Pt,
    side_start: Pt,
    seg_intersect: Pt,
    other_intersect: Pt,
    center: Pt,
    radius: f32,
) -> CubicBez {
    let side_dir = pt_unit(pt_sub(side_start, corner));
    let curve_start = pt_add(corner, pt_scale(side_dir, round_cut * (1.0 + smoothing)));
    let mid = pt_scale(pt_add(seg_intersect, other_intersect), 0.5);
    let p = pt_lerp(seg_intersect, mid, smoothing);
    let curve_end = pt_add(center, pt_scale(pt_unit(pt_sub(p, center)), radius));
    let tangent = pt_rot90(pt_sub(curve_end, center));
    let anchor_end =
        line_intersection(side_start, side_dir, curve_end, tangent).unwrap_or(seg_intersect);
    let anchor_start = pt_scale(pt_add(curve_start, pt_scale(anchor_end, 2.0)), 1.0 / 3.0);
    CubicBez {
        p0: curve_start,
        c0: anchor_start,
        c1: anchor_end,
        p1: curve_end,
    }
}

fn corner_expected_cuts(prev: Pt, v: Pt, next: Pt, radius: f32, smoothing: f32) -> (f32, f32) {
    let d1v = pt_sub(prev, v);
    let d2v = pt_sub(next, v);
    let (l1, l2) = (pt_len(d1v), pt_len(d2v));
    if l1 <= 0.0 || l2 <= 0.0 {
        return (0.0, 0.0);
    }
    let d1 = pt_scale(d1v, 1.0 / l1);
    let d2 = pt_scale(d2v, 1.0 / l2);
    let cos_a = pt_dot(d1, d2).clamp(-1.0, 1.0);
    let sin_a = (1.0 - cos_a * cos_a).max(0.0).sqrt();
    let round_cut = if sin_a > 1e-3 {
        radius * (1.0 + cos_a) / sin_a
    } else {
        0.0
    };
    (round_cut, (1.0 + smoothing) * round_cut)
}

#[allow(clippy::too_many_arguments)]
fn rounded_corner_cubics(
    prev: Pt,
    v: Pt,
    next: Pt,
    radius: f32,
    smoothing: f32,
    expected_round: f32,
    allowed0: f32,
    allowed1: f32,
) -> Vec<CubicBez> {
    let d1v = pt_sub(prev, v);
    let d2v = pt_sub(next, v);
    let (l1, l2) = (pt_len(d1v), pt_len(d2v));
    let allowed = allowed0.min(allowed1);
    if l1 <= 0.0 || l2 <= 0.0 || expected_round < 1e-4 || allowed < 1e-4 || radius < 1e-4 {
        return vec![CubicBez::straight(v, v)];
    }
    let d1 = pt_scale(d1v, 1.0 / l1);
    let d2 = pt_scale(d2v, 1.0 / l2);
    let actual_round = allowed.min(expected_round);
    let expected_cut = (1.0 + smoothing) * expected_round;
    let actual_smoothing = |a: f32| {
        if a > expected_cut {
            smoothing
        } else if a > expected_round && expected_cut > expected_round {
            smoothing * (a - expected_round) / (expected_cut - expected_round)
        } else {
            0.0
        }
    };
    let actual_r = radius * actual_round / expected_round;
    let center_dist = (actual_r * actual_r + actual_round * actual_round).sqrt();
    let center = pt_add(v, pt_scale(pt_unit(pt_add(d1, d2)), center_dist));
    let c0 = pt_add(v, pt_scale(d1, actual_round));
    let c2 = pt_add(v, pt_scale(d2, actual_round));
    let f0 = flanking_curve(
        actual_round,
        actual_smoothing(allowed0),
        v,
        prev,
        c0,
        c2,
        center,
        actual_r,
    );
    let f2 = flanking_curve(
        actual_round,
        actual_smoothing(allowed1),
        v,
        next,
        c2,
        c0,
        center,
        actual_r,
    )
    .reversed();
    let arc = CubicBez::circular_arc(center, f0.p1, f2.p0);
    vec![f0, arc, f2]
}

/// Sampled closed loop for the Compose star polygon at the given amplitude
/// morph, normalized and scaled into `rect` like Compose's `processPath`,
/// starting at 12 o'clock like Compose's `toPath(startAngle = 270)`.
struct StarLoop {
    pts: Vec<Pt>,
    cum: Vec<f32>,
    total: f32,
}

#[derive(PartialEq)]
struct StarLoopKey {
    waves: usize,
    inner_bits: u32,
    rect_bits: [u32; 4],
    stroke_bits: u32,
}

fn star_loop(waves: usize, inner_radius: f32, rect: Rect, stroke_px: f32) -> StarLoop {
    let n = waves * 2;
    let mut verts: Vec<Pt> = Vec::with_capacity(n);
    for i in 0..waves {
        let a = std::f32::consts::TAU * i as f32 / waves as f32;
        verts.push((a.cos(), a.sin()));
        let b = a + std::f32::consts::PI / waves as f32;
        verts.push((b.cos() * inner_radius, b.sin() * inner_radius));
    }
    let rounding = |i: usize| -> (f32, f32) { if i % 2 == 0 { (0.35, 0.4) } else { (0.5, 0.0) } };
    let mut expected: Vec<(f32, f32)> = Vec::with_capacity(n);
    for i in 0..n {
        let (radius, smoothing) = rounding(i);
        expected.push(corner_expected_cuts(
            verts[(i + n - 1) % n],
            verts[i],
            verts[(i + 1) % n],
            radius,
            smoothing,
        ));
    }
    let mut edge_ratios: Vec<(f32, f32)> = Vec::with_capacity(n);
    for i in 0..n {
        let j = (i + 1) % n;
        let round_sum = expected[i].0 + expected[j].0;
        let cut_sum = expected[i].1 + expected[j].1;
        let side = pt_len(pt_sub(verts[j], verts[i]));
        edge_ratios.push(if round_sum > side {
            (side / round_sum, 0.0)
        } else if cut_sum > side {
            (1.0, (side - round_sum) / (cut_sum - round_sum))
        } else {
            (1.0, 1.0)
        });
    }
    let mut corners: Vec<Vec<CubicBez>> = Vec::with_capacity(n);
    let mut arc_mid_unit: Option<Pt> = None;
    for i in 0..n {
        let (radius, smoothing) = rounding(i);
        let prev_ratio = edge_ratios[(i + n - 1) % n];
        let next_ratio = edge_ratios[i];
        let allowed0 =
            expected[i].0 * prev_ratio.0 + (expected[i].1 - expected[i].0) * prev_ratio.1;
        let allowed1 =
            expected[i].0 * next_ratio.0 + (expected[i].1 - expected[i].0) * next_ratio.1;
        let corner = rounded_corner_cubics(
            verts[(i + n - 1) % n],
            verts[i],
            verts[(i + 1) % n],
            radius,
            smoothing,
            expected[i].0,
            allowed0,
            allowed1,
        );
        if i == 0 && corner.len() == 3 {
            arc_mid_unit = Some(corner[1].point(0.5));
        }
        corners.push(corner);
    }
    let mut cubics: Vec<CubicBez> = Vec::new();
    for i in 0..n {
        let last = corners[i].last().map(|c| c.p1).unwrap_or(verts[i]);
        let first_next = corners[(i + 1) % n]
            .first()
            .map(|c| c.p0)
            .unwrap_or(verts[(i + 1) % n]);
        cubics.extend(corners[i].iter().copied());
        cubics.push(CubicBez::straight(last, first_next));
    }
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for c in &cubics {
        for p in [c.p0, c.c0, c.c1, c.p1] {
            min_x = min_x.min(p.0);
            min_y = min_y.min(p.1);
            max_x = max_x.max(p.0);
            max_y = max_y.max(p.1);
        }
    }
    let (w, h) = (max_x - min_x, max_y - min_y);
    let side = w.max(h).max(1e-6);
    let off_x = (side - w) / 2.0 - min_x;
    let off_y = (side - h) / 2.0 - min_y;
    let scale_x = (rect.w - stroke_px).max(1.0);
    let scale_y = (rect.h - stroke_px).max(1.0);
    let xf = |p: Pt| -> Pt {
        (
            (p.0 + off_x) / side * scale_x,
            (p.1 + off_y) / side * scale_y,
        )
    };
    let mut pts: Vec<Pt> = Vec::new();
    for cubic in &cubics {
        let cubic = cubic.transformed(xf);
        let est = pt_len(pt_sub(cubic.c0, cubic.p0))
            + pt_len(pt_sub(cubic.c1, cubic.c0))
            + pt_len(pt_sub(cubic.p1, cubic.c1));
        let steps = ((est / 1.5).ceil() as usize).clamp(1, 40);
        for s in 0..steps {
            let p = cubic.point(s as f32 / steps as f32);
            if pts
                .last()
                .is_some_and(|last: &Pt| pt_len(pt_sub(p, *last)) < 1e-4)
            {
                continue;
            }
            pts.push(p);
        }
    }
    if pts.len() > 1 && pt_len(pt_sub(*pts.last().unwrap(), pts[0])) < 1e-3 {
        pts.pop();
    }
    let (mut bmin_x, mut bmin_y, mut bmax_x, mut bmax_y) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in &pts {
        bmin_x = bmin_x.min(p.0);
        bmin_y = bmin_y.min(p.1);
        bmax_x = bmax_x.max(p.0);
        bmax_y = bmax_y.max(p.1);
    }
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    let tx = cx - (bmin_x + bmax_x) * 0.5;
    let ty = cy - (bmin_y + bmax_y) * 0.5;
    for p in &mut pts {
        *p = (p.0 + tx, p.1 + ty);
    }
    if let Some(mid) = arc_mid_unit {
        let mid = pt_add(xf(mid), (tx, ty));
        let mid_angle = (mid.1 - cy).atan2(mid.0 - cx);
        let delta = -std::f32::consts::FRAC_PI_2 - mid_angle;
        let (sin, cos) = delta.sin_cos();
        let mut best = 0usize;
        let mut best_dist = f32::MAX;
        for (i, p) in pts.iter().enumerate() {
            let d = pt_len(pt_sub(*p, mid));
            if d < best_dist {
                best_dist = d;
                best = i;
            }
        }
        for p in &mut pts {
            let d = pt_sub(*p, (cx, cy));
            *p = pt_add((cx, cy), pt_rotate(d, cos, sin));
        }
        pts.rotate_left(best);
    }
    let mut cum = vec![0.0f32];
    for i in 0..pts.len() {
        let next = pts[(i + 1) % pts.len()];
        cum.push(cum[i] + pt_len(pt_sub(next, pts[i])));
    }
    let total = *cum.last().unwrap_or(&0.0);
    StarLoop { pts, cum, total }
}

fn wavy_wave_count(radius_px: f32, wavelength_px: f32) -> usize {
    if wavelength_px > 0.0 {
        ((std::f32::consts::TAU * radius_px) / wavelength_px)
            .round()
            .max(5.0) as usize
    } else {
        5
    }
}

fn wavy_wave_duration_ms(wavelength_px: f32, wave_speed_px: f32, waves: usize) -> u64 {
    ((wavelength_px / wave_speed_px) * 1000.0 * waves as f32)
        .round()
        .max(50.0) as u64
}

fn loop_point_at(loop_: &StarLoop, dist: f32) -> Pt {
    if loop_.pts.is_empty() || loop_.total <= f32::EPSILON {
        return (0.0, 0.0);
    }
    let d = dist.rem_euclid(loop_.total);
    let idx = loop_
        .cum
        .partition_point(|&c| c <= d)
        .saturating_sub(1)
        .min(loop_.pts.len() - 1);
    let seg_len = loop_.cum[idx + 1] - loop_.cum[idx];
    let t = if seg_len > f32::EPSILON {
        (d - loop_.cum[idx]) / seg_len
    } else {
        0.0
    };
    pt_lerp(loop_.pts[idx], loop_.pts[(idx + 1) % loop_.pts.len()], t)
}

fn loop_segment(loop_: &StarLoop, start_dist: f32, seg_len: f32) -> Vec<Pt> {
    if seg_len <= f32::EPSILON || loop_.total <= f32::EPSILON {
        return Vec::new();
    }
    let start_mod = start_dist.rem_euclid(loop_.total);
    let n = loop_.pts.len();
    let start_idx = loop_
        .cum
        .partition_point(|&c| c <= start_mod)
        .saturating_sub(1)
        .min(n - 1);
    let mut out = Vec::with_capacity(n.min(64) + 2);
    out.push(loop_point_at(loop_, start_dist));
    let mut last_offset = 0.0f32;
    for step in 1..=n {
        let j = (start_idx + step) % n;
        let mut offset = loop_.cum[j] - start_mod;
        if offset <= 0.0 {
            offset += loop_.total;
        }
        if offset >= seg_len - 1e-6 {
            break;
        }
        if offset <= 1e-6 || offset - last_offset < 1e-6 {
            continue;
        }
        out.push(loop_.pts[j]);
        last_offset = offset;
    }
    out.push(loop_point_at(loop_, start_dist + seg_len));
    out
}

fn draw_wavy_track(
    scene: &mut Scene,
    cx: f32,
    cy: f32,
    r: f32,
    end_progress: f32,
    progress_len: f32,
    rotation_rad: f32,
    stroke_px: f32,
    gap_px: f32,
    size_w: f32,
    size_h: f32,
    brush: Brush,
    cap: StrokeCap,
) {
    let track_len = std::f32::consts::TAU * r;
    if track_len <= f32::EPSILON {
        return;
    }
    let p_stop = end_progress * progress_len;
    let cap_width = if cap == StrokeCap::Butt || size_h > size_w {
        0.0
    } else {
        stroke_px * 0.5
    };
    let spacing = 2.0 * p_stop.min(cap_width) + p_stop.min(gap_px);
    let t_start = end_progress * track_len + spacing;
    let t_stop = track_len - spacing;
    if t_stop <= t_start {
        return;
    }
    scene.nodes.push(SceneNode::Arc {
        rect: Rect {
            x: cx - r,
            y: cy - r,
            w: r * 2.0,
            h: r * 2.0,
        },
        start_angle: -std::f32::consts::FRAC_PI_2
            + rotation_rad
            + t_start / track_len * std::f32::consts::TAU,
        sweep_angle: (t_stop - t_start) / track_len * std::f32::consts::TAU,
        stroke_width: Px(stroke_px),
        brush,
        cap,
    });
}

fn push_polyline_arcs(
    scene: &mut Scene,
    cx: f32,
    cy: f32,
    pts: &[Pt],
    stroke_px: f32,
    brush: Brush,
    cap: StrokeCap,
) {
    if pts.len() < 2 {
        return;
    }
    let last = pts.len() - 2;
    for i in 0..last + 1 {
        let a = pts[i];
        let b = pts[i + 1];
        let da = (a.1 - cy).atan2(a.0 - cx);
        let db = (b.1 - cy).atan2(b.0 - cx);
        let mut dang = (db - da).rem_euclid(std::f32::consts::TAU);
        if dang > std::f32::consts::PI {
            dang -= std::f32::consts::TAU;
        }
        if dang.abs() <= 1e-6 {
            continue;
        }
        let mid = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
        let rad = pt_len(pt_sub(mid, (cx, cy)));
        if rad <= f32::EPSILON {
            continue;
        }
        let cap_pad = if cap == StrokeCap::Butt {
            0.0
        } else {
            stroke_px * 0.5 / rad
        };
        let start_pad = dang * 0.5 + if i == 0 { cap_pad } else { 0.0 };
        let end_pad = dang * 0.5 + if i == last { cap_pad } else { 0.0 };
        scene.nodes.push(SceneNode::Arc {
            rect: Rect {
                x: cx - rad,
                y: cy - rad,
                w: rad * 2.0,
                h: rad * 2.0,
            },
            start_angle: da - start_pad,
            sweep_angle: dang + start_pad + end_pad,
            stroke_width: Px(stroke_px),
            brush: brush.clone(),
            cap,
        });
    }
}

/// M3 expressive circular wavy progress indicator — a circular indicator whose
/// active arc undulates like Compose's `CircularWavyProgressIndicator`.
pub fn CircularWavyProgressIndicator(
    value: Option<f32>,
    config: CircularWavyProgressIndicatorConfig,
) -> View {
    let instance_id = remember(unique_component_id);
    let identity = progress_identity(&config.modifier, "circular-wavy", *instance_id);
    let sz = config.size;
    let val = value.map(|v| {
        let target = if v.is_nan() {
            f32::NAN
        } else {
            v.clamp(0.0, 1.0)
        };
        if config.spring_value {
            determinate_value(format!("{identity}:circular-value"), target)
        } else {
            target
        }
    });
    let wavelength_px = config.wavelength.to_px().0;
    let wave_speed_px = config.wave_speed.to_px().0;
    let wave_driver = if wavelength_px > 0.0 && wave_speed_px > 0.0 && config.amplitude > 0.0 {
        let radius_px =
            (config.size.to_px().0 * 0.5 - config.stroke_width.to_px().0 * 0.5).max(0.0);
        let duration_ms = wavy_wave_duration_ms(
            wavelength_px,
            wave_speed_px,
            wavy_wave_count(radius_px, wavelength_px),
        );
        Some(indeterminate_value(
            &format!("{identity}:wavy-phase"),
            0.0,
            indeterminate_spec(Duration::from_millis(duration_ms)),
            Some(1.0),
            None,
        ))
    } else {
        None
    };
    let (global_animation, add_animation, sweep_animation) = if value.is_none() {
        let spec = indeterminate_spec(Duration::from_millis(6000));
        let add_kf = remember_state_with_key(
            format!("{identity}:circular-add"),
            circular_additional_rotation_keyframes,
        );
        let sweep_kf = remember_state_with_key(
            format!("{identity}:circular-sweep"),
            circular_sweep_keyframes,
        );
        (
            Some(indeterminate_value(
                &format!("{identity}:circular-global"),
                0.0,
                spec,
                Some(1080.0),
                None,
            )),
            Some(indeterminate_value(
                &format!("{identity}:circular-add"),
                0.0,
                spec,
                None,
                Some(add_kf.borrow().clone()),
            )),
            Some(indeterminate_value(
                &format!("{identity}:circular-sweep"),
                0.1,
                spec,
                None,
                Some(sweep_kf.borrow().clone()),
            )),
        )
    } else {
        (None, None, None)
    };
    let amp_target = match val {
        Some(p) => {
            if p <= 0.1 || p >= 0.95 {
                0.0
            } else {
                config.amplitude.clamp(0.0, 1.0)
            }
        }
        None => config.amplitude.clamp(0.0, 1.0),
    };
    let amp_last = remember_state_with_key(format!("{identity}:wavy-amp-last"), || f32::NAN);
    let amp_increasing = {
        let last = *amp_last.borrow();
        last.is_nan() || amp_target >= last
    };
    let amp_easing = if amp_increasing {
        CubicBezier::new(0.2, 0.0, 0.0, 1.0)
    } else {
        CubicBezier::new(0.3, 0.0, 0.8, 0.15)
    };
    let animated_amp = animate_f32_from(
        format!("{identity}:wavy-amp"),
        amp_target,
        amp_target,
        AnimationSpec::tween(Duration::from_millis(500), Easing::Custom(amp_easing)),
    );
    *amp_last.borrow_mut() = amp_target;
    let star_cache = remember_state_with_key(
        format!("{identity}:wavy-star"),
        || -> Option<(StarLoopKey, StarLoop)> { None },
    );

    Box(Modifier::new().size(sz, sz).then(config.modifier).painter(
        move |scene: &mut Scene, rect: Rect, alpha: f32| {
            let stroke_px = config.stroke_width.to_px().0;
            let gap_px = config.gap_size.to_px().0;
            let (global_rotation, additional_rotation, sweep_val) =
                if let (Some(global), Some(additional), Some(sweep)) =
                    (&global_animation, &add_animation, &sweep_animation)
                {
                    (global.get(), additional.get(), sweep.get())
                } else {
                    (0.0, 0.0, 0.0)
                };
            let wave_offset = wave_driver.as_ref().map(|driver| driver.get());
            let mul_c = |c: Color| {
                Color(
                    c.0,
                    c.1,
                    c.2,
                    ((c.3 as f32) * alpha).clamp(0.0, 255.0) as u8,
                )
            };
            let cx = rect.x + rect.w * 0.5;
            let cy = rect.y + rect.h * 0.5;
            let r = (rect.w.min(rect.h)) * 0.5 - stroke_px * 0.5;
            let circle = Rect {
                x: cx - r,
                y: cy - r,
                w: r * 2.0,
                h: r * 2.0,
            };
            let base_amp = animated_amp;
            let waves = wavy_wave_count(r, wavelength_px);
            let mut cache = star_cache.borrow_mut();
            let star: Option<&StarLoop> = if base_amp > f32::EPSILON {
                let inner_radius = 1.0 - 0.25 * base_amp.clamp(0.0, 1.0);
                let key = StarLoopKey {
                    waves,
                    inner_bits: inner_radius.to_bits(),
                    rect_bits: [
                        rect.x.to_bits(),
                        rect.y.to_bits(),
                        rect.w.to_bits(),
                        rect.h.to_bits(),
                    ],
                    stroke_bits: stroke_px.to_bits(),
                };
                if !matches!(&*cache, Some((k, _)) if *k == key) {
                    *cache = Some((key, star_loop(waves, inner_radius, rect, stroke_px)));
                }
                cache.as_ref().map(|(_, lp)| lp)
            } else {
                None
            };
            let progress_len = star.map(|s| s.total).unwrap_or(std::f32::consts::TAU * r);
            let draw_segment = |scene: &mut Scene,
                                end_progress: f32,
                                rotation_rad: f32,
                                brush: Brush| {
                if let Some(star) = star {
                    let shift = wave_offset.map(|o| o * star.total).unwrap_or(0.0);
                    let mut pts = loop_segment(star, shift, end_progress * star.total);
                    if let Some(off) = wave_offset {
                        let (sin, cos) = (-off * std::f32::consts::TAU).sin_cos();
                        for p in &mut pts {
                            let d = pt_sub(*p, (cx, cy));
                            *p = pt_add((cx, cy), pt_rotate(d, cos, sin));
                        }
                    }
                    if rotation_rad.abs() > f32::EPSILON {
                        let (sin, cos) = rotation_rad.sin_cos();
                        for p in &mut pts {
                            let d = pt_sub(*p, (cx, cy));
                            *p = pt_add((cx, cy), pt_rotate(d, cos, sin));
                        }
                    }
                    push_polyline_arcs(scene, cx, cy, &pts, stroke_px, brush, config.stroke_cap);
                }
            };

            match val {
                Some(p) => {
                    if config.track_color.3 > 0 {
                        draw_wavy_track(
                            scene,
                            cx,
                            cy,
                            r,
                            p,
                            progress_len,
                            0.0,
                            stroke_px,
                            gap_px,
                            rect.w,
                            rect.h,
                            Brush::Solid(mul_c(config.track_color)),
                            config.stroke_cap,
                        );
                    }

                    if p > 0.0 {
                        let brush = Brush::Solid(mul_c(config.color));
                        if base_amp <= f32::EPSILON {
                            scene.nodes.push(SceneNode::Arc {
                                rect: circle,
                                start_angle: -std::f32::consts::FRAC_PI_2,
                                sweep_angle: p * std::f32::consts::TAU,
                                stroke_width: Px(stroke_px),
                                brush,
                                cap: config.stroke_cap,
                            });
                        } else {
                            draw_segment(scene, p, 0.0, brush);
                        }
                    }
                }
                None => {
                    let rotation_rad = (global_rotation + additional_rotation + 90.0)
                        * std::f32::consts::PI
                        / 180.0;
                    if config.indeterminate_track_color.3 > 0 {
                        draw_wavy_track(
                            scene,
                            cx,
                            cy,
                            r,
                            sweep_val,
                            progress_len,
                            rotation_rad,
                            stroke_px,
                            gap_px,
                            rect.w,
                            rect.h,
                            Brush::Solid(mul_c(config.indeterminate_track_color)),
                            config.stroke_cap,
                        );
                    }

                    let brush = Brush::Solid(mul_c(config.color));
                    if base_amp <= f32::EPSILON {
                        scene.nodes.push(SceneNode::Arc {
                            rect: circle,
                            start_angle: -std::f32::consts::FRAC_PI_2 + rotation_rad,
                            sweep_angle: sweep_val * std::f32::consts::TAU,
                            stroke_width: Px(stroke_px),
                            brush,
                            cap: config.stroke_cap,
                        });
                    } else {
                        draw_segment(scene, sweep_val, rotation_rad, brush);
                    }
                }
            }
        },
    ))
    .semantics(Semantics {
        role: Role::ProgressBar,
        value: val.map(|v| {
            let semantic = if v.is_finite() { v } else { 0.0 };
            format!("{}%", (semantic * 100.0).round() as i32)
        }),
        ..Default::default()
    })
}

/// Configuration for [`LinearProgressIndicator`].
#[derive(Clone, Debug)]
pub struct LinearProgressIndicatorConfig {
    pub spring_value: bool,
    pub modifier: Modifier,
    pub color: Color,
    pub track_color: Color,
    /// Stroke cap style for the indicator ends. Default: `StrokeCap::Round`
    pub stroke_cap: StrokeCap,
    /// Gap between indicator and track, in [`Dp`].
    pub gap_size: Dp,
    /// Diameter of the stop indicator dot, in [`Dp`].
    pub stop_size: Dp,
}

impl Default for LinearProgressIndicatorConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            color: ProgressIndicatorDefaults::linear_color(),
            track_color: ProgressIndicatorDefaults::linear_track_color(),
            stroke_cap: StrokeCap::Round,
            gap_size: ProgressIndicatorDefaults::LINEAR_INDICATOR_GAP_SIZE,
            spring_value: false,
            stop_size: ProgressIndicatorDefaults::LINEAR_TRACK_STOP_SIZE,
        }
    }
}

/// M3 Linear Progress Indicator.
///
/// Determinate (`Some(0..1)`): active track + gap + stop indicator (M3).
/// Indeterminate (`None`): sliding indicator matching Compose Material3 timing.
pub fn LinearProgressIndicator(value: Option<f32>, config: LinearProgressIndicatorConfig) -> View {
    let instance_id = remember(unique_component_id);
    let identity = progress_identity(&config.modifier, "linear", *instance_id);
    let value = value.map(|v| {
        let target = if v.is_nan() {
            f32::NAN
        } else {
            v.clamp(0.0, 1.0)
        };
        if config.spring_value {
            determinate_value(format!("{identity}:linear-value"), target)
        } else {
            target
        }
    });
    let motion = if value.is_none() {
        let spec = indeterminate_spec(Duration::from_millis(1750));
        Some((
            indeterminate_value(
                &format!("{identity}:linear-head-1"),
                0.0,
                spec,
                None,
                Some(linear_progress_keyframe(0.0, 1000.0)),
            ),
            indeterminate_value(
                &format!("{identity}:linear-tail-1"),
                0.0,
                spec,
                None,
                Some(linear_progress_keyframe(250.0, 1000.0)),
            ),
            indeterminate_value(
                &format!("{identity}:linear-head-2"),
                0.0,
                spec,
                None,
                Some(linear_progress_keyframe(650.0, 850.0)),
            ),
            indeterminate_value(
                &format!("{identity}:linear-tail-2"),
                0.0,
                spec,
                None,
                Some(linear_progress_keyframe(900.0, 850.0)),
            ),
        ))
    } else {
        None
    };

    let rtl = repose_core::locals::text_direction() == repose_core::locals::TextDirection::Rtl;
    Box(Modifier::new()
        .width(ProgressIndicatorDefaults::LINEAR_INDICATOR_WIDTH)
        .height(ProgressIndicatorDefaults::LINEAR_INDICATOR_HEIGHT)
        .then(config.modifier)
        .painter(move |scene: &mut Scene, rect: Rect, alpha: f32| {
            let seg = |scene: &mut Scene, s: f32, e: f32, c: Color, cap: StrokeCap| {
                if rtl {
                    draw_linear_progress_segment(scene, rect, 1.0 - e, 1.0 - s, c, cap);
                } else {
                    draw_linear_progress_segment(scene, rect, s, e, c, cap);
                }
            };
            let (first_head, first_tail, second_head, second_tail) = motion
                .as_ref()
                .map(|(head_1, tail_1, head_2, tail_2)| {
                    (head_1.get(), tail_1.get(), head_2.get(), tail_2.get())
                })
                .unwrap_or((0.0, 0.0, 0.0, 0.0));
            let mul_c = |c: Color| {
                Color(
                    c.0,
                    c.1,
                    c.2,
                    ((c.3 as f32) * alpha).clamp(0.0, 255.0) as u8,
                )
            };
            let track_h = rect.h;
            let cy = rect.y + rect.h * 0.5;
            let stop_size = config.stop_size.to_px().0.min(track_h).max(0.0);
            let stop_offset = ((track_h - stop_size) * 0.5).min(Dp(6.0).to_px().0);
            let gap_px = config.gap_size.to_px().0.max(0.0);

            let gap_fraction = if config.stroke_cap == StrokeCap::Butt || track_h > rect.w {
                gap_px / rect.w.max(1.0)
            } else {
                (gap_px + track_h) / rect.w.max(1.0)
            }
            .clamp(0.0, 1.0);
            let track = mul_c(config.track_color);
            let indicator = mul_c(config.color);

            if let Some(t) = value {
                let track_start = t + t.min(gap_fraction);
                seg(scene, track_start, 1.0, track, config.stroke_cap);
                seg(scene, 0.0, t, indicator, config.stroke_cap);

                let stop_x = if rtl {
                    rect.x + stop_offset
                } else {
                    rect.x + rect.w - stop_size - stop_offset
                };
                let stop_rect = Rect {
                    x: stop_x,
                    y: cy - stop_size * 0.5,
                    w: stop_size,
                    h: stop_size,
                };
                if config.stroke_cap == StrokeCap::Round {
                    scene.nodes.push(SceneNode::Ellipse {
                        rect: stop_rect,
                        brush: Brush::Solid(indicator),
                    });
                } else {
                    scene.nodes.push(SceneNode::Rect {
                        rect: stop_rect,
                        brush: Brush::Solid(indicator),
                        radius: [Px(0.0); 4],
                    });
                }
            } else {
                if first_head < 1.0 - gap_fraction {
                    let start = if first_head > 0.0 {
                        first_head + gap_fraction
                    } else {
                        0.0
                    };
                    seg(scene, start, 1.0, track, config.stroke_cap);
                }
                seg(scene, first_tail, first_head, indicator, config.stroke_cap);
                if first_tail > gap_fraction {
                    let start = if second_head > 0.0 {
                        second_head + gap_fraction
                    } else {
                        0.0
                    };
                    let end = if first_tail < 1.0 {
                        first_tail - gap_fraction
                    } else {
                        1.0
                    };
                    seg(scene, start, end, track, config.stroke_cap);
                }
                seg(
                    scene,
                    second_tail,
                    second_head,
                    indicator,
                    config.stroke_cap,
                );
                if second_tail > gap_fraction {
                    let end = if second_tail < 1.0 {
                        second_tail - gap_fraction
                    } else {
                        1.0
                    };
                    seg(scene, 0.0, end, track, config.stroke_cap);
                }
            }
        }))
    .semantics(Semantics {
        role: Role::ProgressBar,
        value: value.map(|v| {
            let v = if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            };
            format!("{}%", (v * 100.0).round() as i32)
        }),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use repose_core::locals::{Density, with_density};
    use repose_core::runtime::ComposeGuard;
    use repose_core::scope::Scope;

    #[test]
    fn circular_indeterminate_track_defaults_to_transparent() {
        assert_eq!(
            CircularProgressIndicatorConfig::default().indeterminate_track_color,
            Color::TRANSPARENT
        );
    }

    #[test]
    fn wavy_indeterminate_track_defaults_to_theme_track_color() {
        let config = CircularWavyProgressIndicatorConfig::default();
        assert_eq!(config.size, Dp(48.0));
        assert_eq!(config.indeterminate_track_color, config.track_color);
        assert_ne!(config.indeterminate_track_color, Color::TRANSPARENT);
    }

    #[test]
    fn wavy_star_loop_radius_extremes_and_top_start() {
        let rect = Rect {
            x: 0.0,
            y: 0.0,
            w: 48.0,
            h: 48.0,
        };
        let lp = star_loop(9, 0.75, rect, 4.0);
        let (cx, cy) = (24.0, 24.0);
        let (mut min_r, mut max_r) = (f32::MAX, 0.0f32);
        for p in &lp.pts {
            let r = pt_len(pt_sub(*p, (cx, cy)));
            min_r = min_r.min(r);
            max_r = max_r.max(r);
        }
        assert!(max_r > 19.0 && max_r < 22.5, "outer radius {max_r}");
        assert!(min_r > 16.0 && min_r < 19.5, "inner radius {min_r}");
        assert!(min_r < max_r * 0.92, "wave depth {min_r} vs {max_r}");
        assert!(lp.total > 100.0, "perimeter {}", lp.total);
        assert!(
            (lp.pts[0].0 - cx).abs() < 2.5 && lp.pts[0].1 < cy - 17.0,
            "loop starts at top, got {:?}",
            lp.pts[0]
        );
        let mid = loop_point_at(&lp, lp.total * 0.25);
        assert!(pt_len(pt_sub(mid, (cx, cy))) > 10.0);
    }

    #[test]
    fn wavy_wave_count_and_duration_match_compose_formula() {
        assert_eq!(wavy_wave_count(22.0, 15.0), 9);
        assert_eq!(wavy_wave_count(22.0, 28.0), 5);
        assert_eq!(wavy_wave_count(22.0, 0.0), 5);
        assert_eq!(wavy_wave_duration_ms(15.0, 15.0, 9), 9000);
        assert_eq!(wavy_wave_duration_ms(28.0, 218.75, 5), 640);
        assert_eq!(wavy_wave_duration_ms(1.0, 1000.0, 5), 50);
    }

    #[test]
    fn loop_segment_walks_vertices_in_travel_order() {
        let rect = Rect {
            x: 0.0,
            y: 0.0,
            w: 48.0,
            h: 48.0,
        };
        let lp = star_loop(5, 0.75, rect, 4.0);
        let n = lp.pts.len();
        for (start_frac, len_frac) in [(0.0f32, 1.0f32), (0.37, 0.5), (0.99, 0.1), (0.5, 1.0)] {
            let start = lp.total * start_frac;
            let seg_len = lp.total * len_frac;
            let seg = loop_segment(&lp, start, seg_len);
            assert!(seg.len() >= 2, "segment for {start_frac}/{len_frac}");
            assert!(
                pt_len(pt_sub(seg[0], loop_point_at(&lp, start))) < 1e-4,
                "segment start for {start_frac}/{len_frac}"
            );
            assert!(
                pt_len(pt_sub(
                    *seg.last().unwrap(),
                    loop_point_at(&lp, start + seg_len)
                )) < 1e-4,
                "segment end for {start_frac}/{len_frac}"
            );
            let mut prev: Option<usize> = None;
            for p in &seg[1..seg.len() - 1] {
                let mut best = 0usize;
                let mut best_d = f32::MAX;
                for (j, v) in lp.pts.iter().enumerate() {
                    let d = pt_len(pt_sub(*p, *v));
                    if d < best_d {
                        best_d = d;
                        best = j;
                    }
                }
                assert!(best_d < 1e-4, "interior point off loop: {best_d}");
                if let Some(prev_idx) = prev {
                    assert_eq!(
                        best,
                        (prev_idx + 1) % n,
                        "interior vertices out of travel order for {start_frac}/{len_frac}"
                    );
                }
                prev = Some(best);
            }
            if len_frac == 1.0 {
                assert!(
                    seg.len() >= n,
                    "full-loop segment has {} points for {} vertices",
                    seg.len(),
                    n
                );
            }
        }
    }

    #[test]
    fn circular_wavy_wave_matches_compose_over_sixty_frames() {
        use repose_core::runtime::Frame;
        use repose_ui_test::{UiTest, scene_fingerprint};

        let active = Color::from_rgb(9, 8, 7);
        let track = Color::from_rgb(200, 0, 0);
        let config = CircularWavyProgressIndicatorConfig {
            color: active,
            track_color: track,
            indeterminate_track_color: track,
            wavelength: Dp(28.0),
            wave_speed: Dp(218.75),
            ..CircularWavyProgressIndicatorConfig::default()
        };
        let ui = UiTest::new((200, 200), move || {
            CircularWavyProgressIndicator(Some(0.5), config.clone())
        });

        let mut frames = vec![ui.frame()];
        frames.extend(ui.advance_frames(60));
        assert_eq!(frames.len(), 61);

        let active_arcs = |frame: &Frame| -> Vec<(Rect, f32, f32)> {
            frame
                .scene
                .nodes
                .iter()
                .filter_map(|node| match node {
                    SceneNode::Arc {
                        rect,
                        start_angle,
                        sweep_angle,
                        brush: Brush::Solid(color),
                        ..
                    } if *color == active => Some((*rect, *start_angle, *sweep_angle)),
                    _ => None,
                })
                .collect()
        };
        let arc_diff = |a: &[(Rect, f32, f32)], b: &[(Rect, f32, f32)]| -> f32 {
            let mut m = 0.0f32;
            for (x, y) in a.iter().zip(b) {
                m = m
                    .max((x.0.x - y.0.x).abs())
                    .max((x.0.y - y.0.y).abs())
                    .max((x.0.w - y.0.w).abs())
                    .max((x.0.h - y.0.h).abs())
                    .max((x.2 - y.2).abs());
                let da = (x.1 - y.1).rem_euclid(std::f32::consts::TAU);
                m = m.max(da.min(std::f32::consts::TAU - da));
            }
            m
        };

        let arcs: Vec<Vec<(Rect, f32, f32)>> = frames.iter().map(|f| active_arcs(f)).collect();
        assert!(arcs[0].len() > 1, "expected wavy active arcs");
        for (i, frame_arcs) in arcs.iter().enumerate() {
            assert!(
                frame_arcs.len().abs_diff(arcs[0].len()) <= 2,
                "active arc count drifted at frame {i}: {} vs {}",
                frame_arcs.len(),
                arcs[0].len()
            );
        }
        let prints: Vec<u64> = frames.iter().map(|f| scene_fingerprint(f)).collect();
        let stuck: Vec<String> = prints
            .windows(2)
            .enumerate()
            .filter(|(_, p)| p[0] == p[1])
            .map(|(i, _)| {
                format!(
                    "frames {i}-{} arc_diff={} counts={}/{}",
                    i + 1,
                    arc_diff(&arcs[i + 1], &arcs[i]),
                    arcs[i].len(),
                    arcs[i + 1].len()
                )
            })
            .collect();
        assert!(stuck.is_empty(), "wave did not move: {}", stuck.join("; "));
        assert!(
            arc_diff(&arcs[4], &arcs[0]) > 0.5,
            "half visual period (64ms) should differ from frame 0"
        );
        assert_eq!(arcs[8].len(), arcs[0].len(), "frame 8 arc count");
        assert!(
            arc_diff(&arcs[8], &arcs[0]) < 0.05,
            "frame 8 (128ms) should repeat frame 0: {}",
            arc_diff(&arcs[8], &arcs[0])
        );
        assert_eq!(arcs[40].len(), arcs[0].len(), "frame 40 arc count");
        assert!(
            arc_diff(&arcs[40], &arcs[0]) < 0.05,
            "frame 40 (640ms full wave cycle) should repeat frame 0: {}",
            arc_diff(&arcs[40], &arcs[0])
        );
    }

    #[test]
    fn circular_indeterminate_painter_omits_transparent_track() {
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        scope.run(|| {
            let view = CircularProgressIndicator(None, CircularProgressIndicatorConfig::default());
            let painter = view.modifier.painter.as_ref().expect("progress painter");
            let mut scene = Scene::default();
            painter(
                &mut scene,
                Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 40.0,
                    h: 40.0,
                },
                1.0,
            );
            let has_transparent_track = scene.nodes.iter().any(|node| {
                matches!(
                    node,
                    SceneNode::Arc {
                        brush: Brush::Solid(color),
                        ..
                    } if *color == Color::TRANSPARENT
                )
            });
            assert!(!has_transparent_track);
        });
        drop(guard);
        scope.dispose();
    }

    #[test]
    fn circular_motion_uses_compose_keyframe_intervals() {
        let additional = circular_additional_rotation_keyframes();
        assert!((additional.evaluate(0.025) - 45.0).abs() < 0.001);
        assert_eq!(additional.evaluate(0.05), 90.0);

        let sweep = circular_sweep_keyframes();
        assert!((sweep.evaluate(0.25) - 0.485).abs() < 0.001);
        assert!((sweep.evaluate(0.5) - 0.87).abs() < 0.001);
        assert!(sweep.evaluate(0.75) < 0.485);
    }

    #[test]
    fn linear_motion_uses_compose_delays() {
        let first_head = linear_progress_keyframe(0.0, 1000.0);
        let first_tail = linear_progress_keyframe(250.0, 1000.0);
        let second_head = linear_progress_keyframe(650.0, 850.0);
        let second_tail = linear_progress_keyframe(900.0, 850.0);
        let total = LINEAR_INDETERMINATE_DURATION_MS;
        assert_eq!(first_head.evaluate(0.0), 0.0);
        assert!(first_head.evaluate(500.0 / total) < 0.5);
        assert_eq!(first_tail.evaluate(250.0 / total), 0.0);
        assert!(first_tail.evaluate(1250.0 / total) > 0.0);
        assert_eq!(second_head.evaluate(650.0 / total), 0.0);
        assert!(second_head.evaluate(1500.0 / total) > 0.0);
        assert_eq!(second_tail.evaluate(900.0 / total), 0.0);
        assert!(second_tail.evaluate(1750.0 / total) > 0.0);
    }

    #[test]
    fn circular_full_progress_preserves_reverse_track_sweep() {
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        scope.run(|| {
            let view =
                CircularProgressIndicator(Some(1.0), CircularProgressIndicatorConfig::default());
            let painter = view.modifier.painter.as_ref().expect("progress painter");
            let mut scene = Scene::default();
            painter(
                &mut scene,
                Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 40.0,
                    h: 40.0,
                },
                1.0,
            );
            assert!(scene.nodes.iter().any(|node| {
                matches!(
                    node,
                    SceneNode::Arc {
                        sweep_angle,
                        brush: Brush::Solid(color),
                        ..
                    } if *sweep_angle < 0.0 && *color != Color::TRANSPARENT
                )
            }));
        });
        drop(guard);
        scope.dispose();
    }

    #[test]
    fn linear_round_segment_uses_compose_cap_extents() {
        let mut scene = Scene::default();
        draw_linear_progress_segment(
            &mut scene,
            Rect {
                x: 10.0,
                y: 20.0,
                w: 240.0,
                h: 4.0,
            },
            0.0,
            1.0,
            Color::WHITE,
            StrokeCap::Round,
        );
        let rect = scene
            .nodes
            .iter()
            .find_map(|node| match node {
                SceneNode::Rect { rect, .. } => Some(*rect),
                _ => None,
            })
            .expect("progress segment");
        assert_eq!(rect.x, 10.0);
        assert_eq!(rect.w, 240.0);
    }

    #[test]
    fn circular_progress_uses_material_track_active_space() {
        assert_eq!(
            CircularProgressIndicatorConfig::default().gap_size,
            ProgressIndicatorDefaults::CIRCULAR_TRACK_ACTIVE_SPACE
        );
    }

    #[test]
    fn circular_progress_keeps_dp_size_until_layout() {
        let (view, stroke) = with_density(Density { scale: 2.0 }, || {
            let view =
                CircularProgressIndicator(Some(0.5), CircularProgressIndicatorConfig::default());
            let painter = view.modifier.painter.as_ref().expect("progress painter");
            let mut scene = Scene::default();
            painter(
                &mut scene,
                Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 80.0,
                    h: 80.0,
                },
                1.0,
            );
            let stroke = scene
                .nodes
                .iter()
                .find_map(|node| match node {
                    SceneNode::Arc { stroke_width, .. } => Some(*stroke_width),
                    _ => None,
                })
                .expect("progress arc");
            (view, stroke)
        });
        assert_eq!(
            view.modifier.size,
            Some(DpSize {
                width: ProgressIndicatorDefaults::CIRCULAR_INDICATOR_SIZE,
                height: ProgressIndicatorDefaults::CIRCULAR_INDICATOR_SIZE,
            })
        );
        assert_eq!(stroke, Px(8.0));
    }

    #[test]
    fn circular_progress_preserves_caller_size() {
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        scope.run(|| {
            let view = CircularProgressIndicator(
                Some(0.5),
                CircularProgressIndicatorConfig {
                    modifier: Modifier::new().size(Dp(80.0), Dp(32.0)),
                    ..Default::default()
                },
            );
            assert_eq!(view.modifier.size, Some(DpSize::new(Dp(80.0), Dp(32.0))));
        });
        drop(guard);
        scope.dispose();
    }
}

#[derive(Clone, Debug)]
pub struct LoadingIndicatorConfig {
    pub modifier: Modifier,
    pub color: Color,
    pub dot_count: usize,
    pub diameter: Dp,
}

impl Default for LoadingIndicatorConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            color: ProgressIndicatorDefaults::circular_color(),
            dot_count: 5,
            diameter: ProgressIndicatorDefaults::CIRCULAR_INDICATOR_SIZE,
        }
    }
}

pub fn LoadingIndicator(progress: Option<f32>, config: LoadingIndicatorConfig) -> View {
    let instance_id = remember(unique_component_id);
    let identity = progress_identity(&config.modifier, "loading", *instance_id);
    let driver = if progress.is_none() {
        Some(indeterminate_value(
            &format!("{identity}:loading-t"),
            0.0,
            indeterminate_spec(Duration::from_millis(1200)),
            Some(1.0),
            None,
        ))
    } else {
        None
    };
    let dots = config.dot_count.clamp(3, 12);
    let color = config.color;
    Box(Modifier::new()
        .size(config.diameter, config.diameter)
        .then(config.modifier)
        .semantics(Semantics {
            role: Role::ProgressBar,
            value: progress.map(|v| format!("{:.0}%", v.clamp(0.0, 1.0) * 100.0)),
            progress: progress.map(|v| ProgressRangeInfo {
                current: v.clamp(0.0, 1.0),
                min: 0.0,
                max: 1.0,
                step: None,
            }),
            ..Default::default()
        })
        .painter(move |scene: &mut Scene, rect: Rect, alpha: f32| {
            let t = driver.as_ref().map(|d| d.get()).unwrap_or(0.0);
            let cx = rect.x + rect.w * 0.5;
            let cy = rect.y + rect.h * 0.5;
            let radius = (rect.w.min(rect.h) * 0.5 - 4.0).max(1.0);
            let shown = progress.map(|v| (v.clamp(0.0, 1.0) * dots as f32).round() as usize);
            for i in 0..dots {
                let frac = i as f32 / dots as f32;
                let phase = (t - frac).rem_euclid(1.0);
                let pulse = if progress.is_none() {
                    0.4 + 0.6 * (0.5 + 0.5 * (phase * std::f32::consts::TAU).cos())
                } else {
                    1.0
                };
                let a = if shown.is_some_and(|n| i < n) || progress.is_none() {
                    alpha * pulse as f32
                } else {
                    alpha * 0.25
                };
                let r = 3.0 * (0.6 + 0.4 * pulse) as f32;
                let ang = frac * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                scene.nodes.push(SceneNode::Ellipse {
                    rect: Rect {
                        x: cx + radius * ang.cos() - r,
                        y: cy + radius * ang.sin() - r,
                        w: r * 2.0,
                        h: r * 2.0,
                    },
                    brush: Brush::Solid(Color(
                        color.0,
                        color.1,
                        color.2,
                        ((color.3 as f32) * a).clamp(0.0, 255.0) as u8,
                    )),
                });
            }
        }))
}

#[derive(Clone, Debug)]
pub struct WavyProgressIndicatorConfig {
    pub modifier: Modifier,
    pub color: Color,
    pub track_color: Color,
    pub amplitude: Dp,
    pub wavelength: Dp,
}

impl Default for WavyProgressIndicatorConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            color: ProgressIndicatorDefaults::circular_color(),
            track_color: ProgressIndicatorDefaults::circular_track_color(),
            amplitude: Dp(3.0),
            wavelength: Dp(40.0),
        }
    }
}

pub fn WavyProgressIndicator(value: Option<f32>, config: WavyProgressIndicatorConfig) -> View {
    let instance_id = remember(unique_component_id);
    let identity = progress_identity(&config.modifier, "wavy", *instance_id);
    let driver = if value.is_none() {
        Some(indeterminate_value(
            &format!("{identity}:wavy-t"),
            0.0,
            indeterminate_spec(Duration::from_millis(1600)),
            Some(1.0),
            None,
        ))
    } else {
        None
    };
    let color = config.color;
    let track = config.track_color;
    let amp = config.amplitude.to_px().0.max(1.0);
    let wave = config.wavelength.to_px().0.max(8.0);
    Box(Modifier::new()
        .width(Dp(240.0))
        .height(config.amplitude * 2.0 + Dp(4.0))
        .then(config.modifier)
        .semantics(Semantics {
            role: Role::ProgressBar,
            value: value.map(|v| format!("{:.0}%", v.clamp(0.0, 1.0) * 100.0)),
            progress: value.map(|v| ProgressRangeInfo {
                current: v.clamp(0.0, 1.0),
                min: 0.0,
                max: 1.0,
                step: None,
            }),
            ..Default::default()
        })
        .painter(move |scene: &mut Scene, rect: Rect, alpha: f32| {
            let t = driver.as_ref().map(|d| d.get()).unwrap_or(0.0);
            let n = ((rect.w / 7.0) as usize).clamp(8, 96);
            let cy = rect.y + rect.h * 0.5;
            let paint = |c: Color, a: f32| {
                Brush::Solid(Color(
                    c.0,
                    c.1,
                    c.2,
                    ((c.3 as f32) * a).clamp(0.0, 255.0) as u8,
                ))
            };
            for i in 0..n {
                let x = rect.x + (i as f32 + 0.5) / n as f32 * rect.w;
                let y = cy + amp * ((x / wave - t).rem_euclid(1.0) * std::f32::consts::TAU).sin();
                let active = match value {
                    Some(v) => x <= rect.x + v.clamp(0.0, 1.0) * rect.w,
                    None => true,
                };
                scene.nodes.push(SceneNode::Ellipse {
                    rect: Rect {
                        x: x - 2.0,
                        y: y - 2.0,
                        w: 4.0,
                        h: 4.0,
                    },
                    brush: paint(if active { color } else { track }, alpha),
                });
            }
        }))
}
