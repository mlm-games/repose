#![allow(non_snake_case)]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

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
    let last_indeterminate = remember_state_with_key(format!("{identity}:wavy-last-indet"), || {
        None::<(f32, f32, u64)>
    });
    let handoff_state = remember_state_with_key(format!("{identity}:wavy-handoff"), || {
        None::<(f32, f32, u64, u64)>
    });
    let handoff_epoch = remember_state_with_key(format!("{identity}:wavy-handoff-epoch"), || 0u64);
    let mut handoff_fraction = 1.0f32;
    let mut handoff_start: Option<(f32, f32)> = None;
    if value.is_none() {
        if handoff_state.borrow().is_some() {
            *last_indeterminate.borrow_mut() = None;
        }
        *handoff_state.borrow_mut() = None;
        if let (Some(global), Some(additional), Some(sweep)) =
            (&global_animation, &add_animation, &sweep_animation)
        {
            let mut epoch = handoff_epoch.borrow_mut();
            let stored = last_indeterminate.borrow().map(|v| v.2);
            if stored.is_none() {
                *epoch = epoch.wrapping_add(1);
            }
            let epoch = stored.unwrap_or(*epoch);
            *last_indeterminate.borrow_mut() =
                Some((sweep.get(), global.get() + additional.get() + 90.0, epoch));
        }
    } else {
        if handoff_state.borrow().is_none() {
            if let Some((start_sweep, start_rotation, epoch)) = *last_indeterminate.borrow() {
                let start_mod = start_rotation.rem_euclid(360.0);
                let start_mod = if start_mod == 0.0 { 360.0 } else { start_mod };
                let remaining = (360.0 - start_mod) / 360.0;
                let duration_ms = (300.0 + 300.0 * remaining).round() as u64;
                *handoff_state.borrow_mut() = Some((start_sweep, start_mod, duration_ms, epoch));
            }
        }
        let handoff = *handoff_state.borrow();
        if let Some((start_sweep, start_mod, duration_ms, epoch)) = handoff {
            handoff_fraction = animate_f32_from(
                format!("{identity}:wavy-handoff:{epoch}"),
                0.0,
                1.0,
                AnimationSpec::tween(
                    Duration::from_millis(duration_ms.max(1)),
                    Easing::Custom(CubicBezier::new(0.05, 0.7, 0.1, 1.0)),
                ),
            );
            handoff_start = Some((start_sweep, start_mod));
            if handoff_fraction >= 1.0 {
                *handoff_state.borrow_mut() = None;
                *last_indeterminate.borrow_mut() = None;
                handoff_start = None;
                handoff_fraction = 1.0;
            }
        }
    }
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
    // Direction of travel comes from the target, not the last animated
    // sample, which lags a frame and can invert the easing curve.
    let amp_prev_target =
        remember_state_with_key(format!("{identity}:wavy-amp-target"), || f32::NAN);
    let amp_increasing = {
        let prev = *amp_prev_target.borrow();
        prev.is_nan() || amp_target >= prev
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
    *amp_prev_target.borrow_mut() = amp_target;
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
                    let (p, rotation_rad) =
                        if let Some((start_sweep, start_rotation)) = handoff_start {
                            (
                                start_sweep + (p - start_sweep) * handoff_fraction,
                                ((start_rotation + (360.0 - start_rotation) * handoff_fraction)
                                    % 360.0)
                                    .to_radians(),
                            )
                        } else {
                            (p, 0.0)
                        };
                    if config.track_color.3 > 0 {
                        draw_wavy_track(
                            scene,
                            cx,
                            cy,
                            r,
                            p,
                            progress_len,
                            rotation_rad,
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
                                start_angle: -std::f32::consts::FRAC_PI_2 + rotation_rad,
                                sweep_angle: p * std::f32::consts::TAU,
                                stroke_width: Px(stroke_px),
                                brush,
                                cap: config.stroke_cap,
                            });
                        } else {
                            draw_segment(scene, p, rotation_rad, brush);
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
    let mut base = Modifier::new();
    if config.modifier.width.is_none()
        && config.modifier.size.is_none()
        && config.modifier.fill_max.is_none()
        && config.modifier.fill_max_w.is_none()
    {
        base = base.width(ProgressIndicatorDefaults::LINEAR_INDICATOR_WIDTH);
    }
    if config.modifier.height.is_none()
        && config.modifier.size.is_none()
        && config.modifier.fill_max.is_none()
        && config.modifier.fill_max_h.is_none()
    {
        base = base.height(ProgressIndicatorDefaults::LINEAR_INDICATOR_HEIGHT);
    }
    Box(base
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
        let stuck: Vec<usize> = prints
            .windows(2)
            .enumerate()
            .filter(|(_, p)| p[0] == p[1])
            .map(|(i, _)| i)
            .collect();
        assert!(
            stuck.is_empty(),
            "wave did not move between frames: {stuck:?}"
        );
        assert!(
            arc_diff(&arcs[4], &arcs[0]) > 0.5,
            "half visual period (64ms) should differ from frame 0"
        );
        assert!(
            arc_diff(&arcs[8], &arcs[0]) > 0.5,
            "frame 8 (128ms) should differ from frame 0: {}",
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
    fn circular_wavy_handoff_lerps_sweep_and_rotation() {
        use repose_core::runtime::Frame;
        use repose_ui_test::UiTest;
        use std::cell::Cell;

        let active = Color::from_rgb(9, 8, 7);
        let config = CircularWavyProgressIndicatorConfig {
            color: active,
            amplitude: 0.0,
            ..CircularWavyProgressIndicatorConfig::default()
        };
        let progress = Rc::new(Cell::new(None::<f32>));
        let cell = progress.clone();
        let ui = UiTest::new((200, 200), move || {
            CircularWavyProgressIndicator(cell.get(), config.clone())
        });
        let arc_of = |frame: &Frame| -> (f32, f32) {
            let (start, sweep) = frame
                .scene
                .nodes
                .iter()
                .find_map(|node| match node {
                    SceneNode::Arc {
                        start_angle,
                        sweep_angle,
                        brush: Brush::Solid(color),
                        ..
                    } if *color == active => Some((*start_angle, *sweep_angle)),
                    _ => None,
                })
                .expect("active arc");
            (start.to_degrees().rem_euclid(360.0), sweep.to_degrees())
        };

        let _ = ui.frame();
        ui.advance_time_by(Duration::from_millis(2000));
        let (start, sweep) = arc_of(&ui.frame());
        assert!(
            sweep > 200.0 && sweep < 250.0,
            "indeterminate sweep at 2000ms should be ~0.61*360, got start={start} sweep={sweep}"
        );

        progress.set(Some(0.25));
        let (start, sweep) = arc_of(&ui.frame());
        assert!(
            sweep > 180.0,
            "handoff must start from the captured indeterminate sweep, got {sweep}"
        );
        assert!(
            (start - 180.0).abs() < 30.0,
            "handoff must start from the captured rotation (270deg -> start 180deg), got {start}"
        );

        ui.advance_time_by(Duration::from_millis(40));
        let (start, sweep) = arc_of(&ui.frame());
        assert!(
            sweep > 100.0 && sweep < 280.0,
            "mid-handoff sweep must be lerping toward 90deg, got {sweep}"
        );
        assert!(
            (start - 180.0).abs() > 20.0 && (start - 270.0).abs() > 20.0,
            "mid-handoff rotation must be between start and determinate, got {start}"
        );

        ui.advance_time_by(Duration::from_millis(350));
        let (start, sweep) = arc_of(&ui.frame());
        assert!(
            (sweep - 90.0).abs() < 3.0,
            "handoff completes within 390ms (upstream 300-600ms window), got sweep {sweep}"
        );
        assert!(
            (start - 270.0).abs() < 3.0,
            "determinate arc starts at -90deg once settled, got {start}"
        );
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
    fn loading_shapes_have_expected_extremes_and_morph_ease_overshoots() {
        for shape in [
            LoadingShape::Circle,
            LoadingShape::SoftBurst,
            LoadingShape::Cookie9,
            LoadingShape::Pentagon,
            LoadingShape::Pill,
            LoadingShape::Sunny,
            LoadingShape::Cookie4,
            LoadingShape::Oval,
        ] {
            let radii = loading_shape_samples(shape);
            assert!(
                radii.iter().all(|r| r.is_finite() && *r > 0.0),
                "{shape:?} radii {radii:?}"
            );
        }
        let circle = loading_shape_samples(LoadingShape::Circle);
        assert!(circle.iter().all(|r| (*r - 0.5).abs() < 1e-6));
        let burst = loading_shape_samples(LoadingShape::SoftBurst);
        let burst_max = burst.iter().copied().fold(0.0f32, f32::max);
        let burst_min = burst.iter().copied().fold(f32::MAX, f32::min);
        assert!(
            burst_max > 0.48 && burst_min / burst_max < 0.82,
            "{burst_min}/{burst_max}"
        );
        let ratio = |shape: LoadingShape| {
            let radii = loading_shape_samples(shape);
            radii.iter().copied().fold(0.0f32, f32::max)
                / radii.iter().copied().fold(f32::MAX, f32::min)
        };
        assert!(
            ratio(LoadingShape::Oval) > 1.5 && ratio(LoadingShape::Oval) < 1.65,
            "oval axis ratio {}",
            ratio(LoadingShape::Oval)
        );
        assert!(
            ratio(LoadingShape::Cookie4) > 1.25,
            "cookie4 outer/inner ratio {}",
            ratio(LoadingShape::Cookie4)
        );
        assert!(
            ratio(LoadingShape::Pentagon) > 1.15,
            "pentagon vertex/edge ratio {}",
            ratio(LoadingShape::Pentagon)
        );
        for shape in [
            LoadingShape::SoftBurst,
            LoadingShape::Cookie9,
            LoadingShape::Pentagon,
            LoadingShape::Pill,
            LoadingShape::Sunny,
            LoadingShape::Cookie4,
        ] {
            let sampled = loading_shape_samples(shape);
            let (vertices, _) = loading_exact_shape(shape);
            let mut exact = [0.0f32; LOADING_SAMPLES];
            for (i, radius) in exact.iter_mut().enumerate() {
                let angle = i as f32 * std::f32::consts::TAU / LOADING_SAMPLES as f32;
                *radius = loading_polygon_radius(&vertices, angle);
            }
            let exact_max = exact.iter().copied().fold(0.0f32, f32::max);
            let sampled_max = sampled.iter().copied().fold(0.0f32, f32::max);
            let dev_dp = exact
                .iter()
                .zip(sampled.iter())
                .map(|(e, s)| (s / sampled_max - e / exact_max).abs() * 19.0)
                .fold(0.0f32, f32::max);
            let bound = match shape {
                LoadingShape::Cookie4 => 7.0,
                LoadingShape::Pill => 3.5,
                _ => 2.5,
            };
            assert!(
                dev_dp < bound,
                "{shape:?} rounded samples deviate {dev_dp}dp from exact upstream vertices at 48dp"
            );
        }
        assert_eq!(loading_morph_ease(0.0), 0.0);
        assert!(loading_morph_ease(0.7) > 1.0);
        assert_eq!(loading_morph_ease(1.0), 1.0);
        assert_eq!(
            LoadingIndicatorConfig::default().diameter,
            ProgressIndicatorDefaults::LOADING_INDICATOR_SIZE
        );
    }

    #[test]
    fn loading_indicator_morphs_across_frames_and_determinate_is_stable() {
        use repose_ui_test::{UiTest, scene_fingerprint};

        let ui = UiTest::new((200, 200), || {
            LoadingIndicator(None, LoadingIndicatorConfig::default())
        });
        let mut frames = vec![ui.frame()];
        frames.extend(ui.advance_frames(90));
        for frame in &frames {
            assert!(
                frame.scene.nodes.iter().any(|node| matches!(
                    node,
                    SceneNode::ShapeRect {
                        resolved: ResolvedShape::Path { .. },
                        ..
                    }
                )),
                "indeterminate loading indicator must draw a filled morph path"
            );
            assert!(
                !frame
                    .scene
                    .nodes
                    .iter()
                    .any(|node| matches!(node, SceneNode::Ellipse { .. })),
                "loading indicator must not draw placeholder dots"
            );
        }
        let prints: Vec<u64> = frames.iter().map(|f| scene_fingerprint(f)).collect();
        assert!(
            prints.windows(2).any(|w| w[0] != w[1]),
            "indeterminate loading indicator must morph across frames"
        );
        assert_ne!(
            prints[0], prints[45],
            "morph halfway through the sequence differs"
        );

        let ui = UiTest::new((200, 200), || {
            LoadingIndicator(Some(0.5), LoadingIndicatorConfig::default())
        });
        let first = ui.frame();
        assert!(
            first.scene.nodes.iter().any(|node| matches!(
                node,
                SceneNode::ShapeRect {
                    resolved: ResolvedShape::Path { .. },
                    ..
                }
            )),
            "determinate loading indicator must draw a filled morph path"
        );
        let second = ui.frame();
        assert_eq!(
            scene_fingerprint(&first),
            scene_fingerprint(&second),
            "determinate loading indicator is static at fixed progress"
        );
    }

    #[test]
    fn loading_morph_matching_tracks_polar_mid_morph() {
        let radii_of = |points: &[(f32, f32)]| {
            let mut radii = [0.0f32; LOADING_SAMPLES];
            for (i, radius) in radii.iter_mut().enumerate() {
                let angle = i as f32 * std::f32::consts::TAU / LOADING_SAMPLES as f32;
                *radius = loading_polygon_radius(points, angle);
            }
            radii
        };
        let dev_dp = |a: &[f32; LOADING_SAMPLES], b: &[f32; LOADING_SAMPLES]| {
            let max_a = a.iter().copied().fold(0.0f32, f32::max);
            let max_b = b.iter().copied().fold(0.0f32, f32::max);
            a.iter()
                .zip(b.iter())
                .map(|(x, y)| (x / max_a - y / max_b).abs() * 19.0)
                .fold(0.0f32, f32::max)
        };
        for (start, end) in [
            (LoadingShape::Circle, LoadingShape::SoftBurst),
            (LoadingShape::SoftBurst, LoadingShape::Cookie9),
            (LoadingShape::Cookie9, LoadingShape::Pentagon),
            (LoadingShape::Pill, LoadingShape::Sunny),
            (LoadingShape::Sunny, LoadingShape::Cookie4),
            (LoadingShape::Cookie4, LoadingShape::Oval),
            (LoadingShape::Oval, LoadingShape::SoftBurst),
        ] {
            let pairs = loading_morph_match(start, end);
            assert!(
                !pairs.is_empty(),
                "{start:?}->{end:?} produced no matched cubics"
            );
            let start_radii = loading_shape_samples(start);
            let end_radii = loading_shape_samples(end);

            let at_start = radii_of(&loading_morph_sample(&pairs, 0.0));
            let dev_start = dev_dp(&at_start, &start_radii);
            assert!(
                dev_start < 0.75,
                "{start:?}->{end:?} morph start deviates {dev_start}dp from start shape"
            );
            let at_end = radii_of(&loading_morph_sample(&pairs, 1.0));
            let dev_end = dev_dp(&at_end, &end_radii);
            assert!(
                dev_end < 0.75,
                "{start:?}->{end:?} morph end deviates {dev_end}dp from end shape"
            );

            let mid = radii_of(&loading_morph_sample(&pairs, 0.5));
            let mut polar = [0.0f32; LOADING_SAMPLES];
            for i in 0..LOADING_SAMPLES {
                polar[i] = start_radii[i] + (end_radii[i] - start_radii[i]) * 0.5;
            }
            let dev_mid = dev_dp(&mid, &polar);
            assert!(
                dev_mid < 2.0,
                "{start:?}->{end:?} mid-morph deviates {dev_mid}dp from polar lerp"
            );
        }

        let golden90: [f32; 90] = [
            0.8980, 0.9066, 0.9193, 0.9329, 0.9467, 0.9622, 0.9781, 0.9902, 0.9974, 1.0000, 0.9969,
            0.9892, 0.9773, 0.9619, 0.9466, 0.9327, 0.9194, 0.9066, 0.8980, 0.8949, 0.8959, 0.9016,
            0.9131, 0.9267, 0.9403, 0.9552, 0.9714, 0.9839, 0.9925, 0.9962, 0.9931, 0.9837, 0.9633,
            0.9431, 0.9240, 0.9079, 0.8957, 0.8972, 0.9050, 0.9213, 0.9408, 0.9618, 0.9817, 0.9945,
            0.9995, 0.9918, 0.9741, 0.9521, 0.9302, 0.9108, 0.8953, 0.8919, 0.8966, 0.9085, 0.9256,
            0.9437, 0.9624, 0.9787, 0.9871, 0.9870, 0.9820, 0.9723, 0.9582, 0.9425, 0.9284, 0.9150,
            0.9018, 0.8929, 0.8896, 0.8904, 0.8956, 0.9066, 0.9200, 0.9332, 0.9475, 0.9635, 0.9779,
            0.9889, 0.9957, 0.9974, 0.9932, 0.9844, 0.9708, 0.9550, 0.9403, 0.9269, 0.9132, 0.9021,
            0.8960, 0.8949,
        ];
        let pairs = loading_morph_match(LoadingShape::Circle, LoadingShape::SoftBurst);
        let mid = radii_of(&loading_morph_sample(&pairs, 0.5));
        let mid_max = mid.iter().copied().fold(0.0f32, f32::max);
        let dev_golden = mid
            .iter()
            .enumerate()
            .map(|(i, r)| (r / mid_max - golden90[i % 90]).abs() * 19.0)
            .fold(0.0f32, f32::max);
        assert!(
            dev_golden < 1.0,
            "Circle->SoftBurst mid-morph deviates {dev_golden}dp from upstream Morph golden"
        );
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoadingShape {
    Circle,
    SoftBurst,
    Cookie9,
    Pentagon,
    Pill,
    Sunny,
    Cookie4,
    Oval,
}

const LOADING_SAMPLES: usize = 180;
const LOADING_INDETERMINATE_SHAPES: [LoadingShape; 7] = [
    LoadingShape::SoftBurst,
    LoadingShape::Cookie9,
    LoadingShape::Pentagon,
    LoadingShape::Pill,
    LoadingShape::Sunny,
    LoadingShape::Cookie4,
    LoadingShape::Oval,
];

fn loading_do_repeat(
    points: &[(f32, f32, f32)],
    reps: usize,
    mirroring: bool,
) -> (Vec<(f32, f32)>, Vec<f32>) {
    let mut vertices = Vec::new();
    let mut roundings = Vec::new();
    if mirroring {
        let angles: Vec<f32> = points
            .iter()
            .map(|p| (p.1 - 0.5).atan2(p.0 - 0.5).to_degrees())
            .collect();
        let distances: Vec<f32> = points
            .iter()
            .map(|p| ((p.0 - 0.5).powi(2) + (p.1 - 0.5).powi(2)).sqrt())
            .collect();
        let actual_reps = reps * 2;
        let section = 360.0 / actual_reps as f32;
        for it in 0..actual_reps {
            for index in 0..points.len() {
                let i = if it % 2 == 0 {
                    index
                } else {
                    points.len() - 1 - index
                };
                if i > 0 || it % 2 == 0 {
                    let a_deg = section * it as f32
                        + if it % 2 == 0 {
                            angles[i]
                        } else {
                            section - angles[i] + 2.0 * angles[0]
                        };
                    let a = a_deg.to_radians();
                    vertices.push((a.cos() * distances[i], a.sin() * distances[i]));
                    roundings.push(points[i].2);
                }
            }
        }
    } else {
        let np = points.len();
        for it in 0..np * reps {
            let pt = points[it % np];
            let rel = (pt.0 - 0.5, pt.1 - 0.5);
            let rot = ((it / np) as f32 * 360.0 / reps as f32).to_radians();
            let (s, c) = rot.sin_cos();
            vertices.push((rel.0 * c - rel.1 * s, rel.0 * s + rel.1 * c));
            roundings.push(pt.2);
        }
    }
    (vertices, roundings)
}

fn loading_exact_shape(kind: LoadingShape) -> (Vec<(f32, f32)>, Vec<f32>) {
    let polar = |degrees: f32, radius: f32| {
        let a = degrees.to_radians();
        (a.cos() * radius, a.sin() * radius)
    };
    let star = |peaks: u32, inner: f32, phase: f32, rounding: f32| {
        let mut vertices = Vec::new();
        let mut roundings = Vec::new();
        for k in 0..peaks {
            let base = phase + 360.0 * k as f32 / peaks as f32;
            vertices.push(polar(base, 1.0));
            roundings.push(rounding);
            vertices.push(polar(base + 180.0 / peaks as f32, inner));
            roundings.push(rounding);
        }
        (vertices, roundings)
    };
    match kind {
        LoadingShape::SoftBurst => {
            loading_do_repeat(&[(0.193, 0.277, 0.053), (0.176, 0.055, 0.053)], 10, false)
        }
        LoadingShape::Pentagon => loading_do_repeat(
            &[
                (0.5, -0.009, 0.172),
                (1.03, 0.365, 0.172),
                (0.828, 0.970, 0.169),
            ],
            1,
            true,
        ),
        LoadingShape::Pill => loading_do_repeat(
            &[
                (0.961, 0.039, 0.426),
                (1.001, 0.428, 0.0),
                (1.0, 0.609, 1.0),
            ],
            2,
            true,
        ),
        LoadingShape::Cookie4 => {
            loading_do_repeat(&[(1.237, 1.236, 0.258), (0.5, 0.918, 0.233)], 4, false)
        }
        LoadingShape::Cookie9 => star(9, 0.8, -90.0, 0.5),
        LoadingShape::Sunny => star(8, 0.8, 0.0, 0.15),
        LoadingShape::Circle | LoadingShape::Oval => (Vec::new(), Vec::new()),
    }
}

fn loading_rounded_polyline(vertices: &[(f32, f32)], roundings: &[f32]) -> Vec<(f32, f32)> {
    let n = vertices.len();
    if n < 3 {
        return vertices.to_vec();
    }
    let sub = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0, a.1 - b.1);
    let len = |v: (f32, f32)| (v.0 * v.0 + v.1 * v.1).sqrt();
    let unit = |v: (f32, f32)| {
        let l = len(v);
        if l > 1e-9 {
            (v.0 / l, v.1 / l)
        } else {
            (0.0, 0.0)
        }
    };
    let mut expected_cut = vec![0.0f32; n];
    let mut dirs = vec![((0.0f32, 0.0f32), (0.0f32, 0.0f32)); n];
    for i in 0..n {
        let v = vertices[i];
        let d1 = unit(sub(vertices[(i + n - 1) % n], v));
        let d2 = unit(sub(vertices[(i + 1) % n], v));
        dirs[i] = (d1, d2);
        let cos = (d1.0 * d2.0 + d1.1 * d2.1).clamp(-1.0, 1.0);
        let sin = (1.0 - cos * cos).max(0.0).sqrt();
        if sin > 1e-3 {
            expected_cut[i] = roundings[i] * (cos + 1.0) / sin;
        }
    }
    let mut edge_ratio = vec![1.0f32; n];
    for i in 0..n {
        let side = len(sub(vertices[(i + 1) % n], vertices[i]));
        let expected = expected_cut[i] + expected_cut[(i + 1) % n];
        if expected > side && expected > 0.0 {
            edge_ratio[i] = side / expected;
        }
    }
    let mut points = Vec::new();
    for i in 0..n {
        let v = vertices[i];
        let (d1, d2) = dirs[i];
        let allowed =
            (expected_cut[i] * edge_ratio[(i + n - 1) % n]).min(expected_cut[i] * edge_ratio[i]);
        let actual_cut = allowed.min(expected_cut[i]);
        if actual_cut < 1e-6 || roundings[i] < 1e-6 || expected_cut[i] <= 0.0 {
            points.push(v);
            continue;
        }
        let actual_r = roundings[i] * actual_cut / expected_cut[i];
        let bisector = unit(((d1.0 + d2.0) * 0.5, (d1.1 + d2.1) * 0.5));
        if len(bisector) < 1e-6 {
            points.push(v);
            continue;
        }
        let center_dist = (actual_r * actual_r + actual_cut * actual_cut).sqrt();
        let center = (
            v.0 + bisector.0 * center_dist,
            v.1 + bisector.1 * center_dist,
        );
        let c0 = (v.0 + d1.0 * actual_cut, v.1 + d1.1 * actual_cut);
        let c2 = (v.0 + d2.0 * actual_cut, v.1 + d2.1 * actual_cut);
        points.push(c0);
        let p0d = unit(sub(c0, center));
        let p1d = unit(sub(c2, center));
        let rotated_p0 = (-p0d.1, p0d.0);
        let clockwise = rotated_p0.0 * (c2.0 - center.0) + rotated_p0.1 * (c2.1 - center.1) >= 0.0;
        let cosa = (p0d.0 * p1d.0 + p0d.1 * p1d.1).clamp(-1.0, 1.0);
        let delta = cosa.acos();
        let sign = if clockwise { 1.0 } else { -1.0 };
        let a0 = (c0.1 - center.1).atan2(c0.0 - center.0);
        for s in 1..6 {
            let a = a0 + sign * delta * s as f32 / 6.0;
            points.push((center.0 + a.cos() * actual_r, center.1 + a.sin() * actual_r));
        }
        points.push(c2);
    }
    points
}

fn loading_polygon_radius(vertices: &[(f32, f32)], angle: f32) -> f32 {
    let dir = (angle.cos(), angle.sin());
    let cross = |a: (f32, f32), b: (f32, f32)| a.0 * b.1 - a.1 * b.0;
    let mut best = 0.0f32;
    for i in 0..vertices.len() {
        let a = vertices[i];
        let b = vertices[(i + 1) % vertices.len()];
        let e = (b.0 - a.0, b.1 - a.1);
        let denom = cross(dir, e);
        if denom.abs() < 1e-9 {
            continue;
        }
        let t = cross(a, e) / denom;
        let u = cross(a, dir) / denom;
        if t > 0.0 && (0.0..=1.0).contains(&u) {
            best = best.max(t);
        }
    }
    best
}

fn loading_shape_samples(kind: LoadingShape) -> [f32; LOADING_SAMPLES] {
    let mut radii = [0.5f32; LOADING_SAMPLES];
    let polyline = match kind {
        LoadingShape::Circle | LoadingShape::Oval => Vec::new(),
        _ => {
            let (vertices, roundings) = loading_exact_shape(kind);
            loading_rounded_polyline(&vertices, &roundings)
        }
    };
    for (i, radius) in radii.iter_mut().enumerate() {
        let angle = i as f32 * std::f32::consts::TAU / LOADING_SAMPLES as f32;
        *radius = match kind {
            LoadingShape::Circle => 0.5,
            LoadingShape::Oval => {
                let a = 1.0f32;
                let b = 0.64f32;
                let d = angle - (-45.0f32).to_radians();
                (a * b) / ((b * d.cos()).powi(2) + (a * d.sin()).powi(2)).sqrt()
            }
            _ => loading_polygon_radius(&polyline, angle),
        };
    }
    radii
}

fn loading_morph_ease(phase: f32) -> f32 {
    let x = phase.clamp(0.0, 1.0);
    let c1 = 1.70158f32;
    let c3 = c1 + 1.0;
    1.0 + c3 * (x - 1.0).powi(3) + c1 * (x - 1.0).powi(2)
}

#[derive(Clone)]
enum LoadingFeature {
    Corner(Vec<CubicBez>, bool),
    Edge(CubicBez),
}

fn loading_features_from_vertices(
    vertices: &[(f32, f32)],
    roundings: &[f32],
) -> Vec<LoadingFeature> {
    let n = vertices.len();
    let mut expected = Vec::with_capacity(n);
    for i in 0..n {
        expected.push(
            corner_expected_cuts(
                vertices[(i + n - 1) % n],
                vertices[i],
                vertices[(i + 1) % n],
                roundings[i],
                0.0,
            )
            .0,
        );
    }
    let mut edge_ratio = vec![1.0f32; n];
    for i in 0..n {
        let j = (i + 1) % n;
        let sum = expected[i] + expected[j];
        let side = pt_len(pt_sub(vertices[j], vertices[i]));
        if sum > side && sum > 0.0 {
            edge_ratio[i] = side / sum;
        }
    }
    let mut corners: Vec<Vec<CubicBez>> = Vec::with_capacity(n);
    for i in 0..n {
        corners.push(rounded_corner_cubics(
            vertices[(i + n - 1) % n],
            vertices[i],
            vertices[(i + 1) % n],
            roundings[i],
            0.0,
            expected[i],
            expected[i] * edge_ratio[(i + n - 1) % n],
            expected[i] * edge_ratio[i],
        ));
    }
    let mut features = Vec::with_capacity(n * 2);
    for i in 0..n {
        let prev = vertices[(i + n - 1) % n];
        let v = vertices[i];
        let next = vertices[(i + 1) % n];
        let e1 = pt_sub(v, prev);
        let e2 = pt_sub(next, v);
        let convex = e1.0 * e2.1 - e1.1 * e2.0 > 0.0;
        let last = corners[i].last().map(|c| c.p1).unwrap_or(v);
        let first_next = corners[(i + 1) % n].first().map(|c| c.p0).unwrap_or(next);
        features.push(LoadingFeature::Corner(corners[i].clone(), convex));
        features.push(LoadingFeature::Edge(CubicBez::straight(last, first_next)));
    }
    features
}

fn loading_transform_features(
    features: Vec<LoadingFeature>,
    f: &dyn Fn(Pt) -> Pt,
) -> Vec<LoadingFeature> {
    features
        .into_iter()
        .map(|feat| match feat {
            LoadingFeature::Corner(cs, convex) => {
                LoadingFeature::Corner(cs.iter().map(|c| c.transformed(f)).collect(), convex)
            }
            LoadingFeature::Edge(c) => LoadingFeature::Edge(c.transformed(f)),
        })
        .collect()
}

fn loading_normalize_features(features: Vec<LoadingFeature>) -> Vec<LoadingFeature> {
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    let mut visit = |p: Pt| {
        min_x = min_x.min(p.0);
        min_y = min_y.min(p.1);
        max_x = max_x.max(p.0);
        max_y = max_y.max(p.1);
    };
    for feat in &features {
        match feat {
            LoadingFeature::Corner(cs, _) => {
                for c in cs {
                    for p in [c.p0, c.c0, c.c1, c.p1] {
                        visit(p);
                    }
                }
            }
            LoadingFeature::Edge(c) => {
                for p in [c.p0, c.c0, c.c1, c.p1] {
                    visit(p);
                }
            }
        }
    }
    let side = (max_x - min_x).max(max_y - min_y).max(1e-9);
    let center = ((min_x + max_x) * 0.5, (min_y + max_y) * 0.5);
    loading_transform_features(features, &move |p: Pt| {
        ((p.0 - center.0) / side, (p.1 - center.1) / side)
    })
}

fn loading_circle_features() -> Vec<LoadingFeature> {
    let polygon_radius = 1.0 / (std::f32::consts::FRAC_PI_8).cos();
    let vertices: Vec<Pt> = (0..8)
        .map(|k| {
            let a = 45.0f32.to_radians() * k as f32;
            (a.cos() * polygon_radius, a.sin() * polygon_radius)
        })
        .collect();
    loading_features_from_vertices(&vertices, &vec![1.0f32; 8])
}

fn loading_exact_features(kind: LoadingShape) -> Vec<LoadingFeature> {
    match kind {
        LoadingShape::Circle => {
            let rot = 18.0f32.to_radians();
            let (s, c) = rot.sin_cos();
            let rotated = loading_transform_features(loading_circle_features(), &move |p: Pt| {
                (p.0 * c - p.1 * s, p.0 * s + p.1 * c)
            });
            loading_normalize_features(rotated)
        }
        LoadingShape::Oval => {
            let (s, c) = (-45.0f32).to_radians().sin_cos();
            let transformed =
                loading_transform_features(loading_circle_features(), &move |p: Pt| {
                    let q = (p.0, p.1 * 0.64);
                    (q.0 * c - q.1 * s, q.0 * s + q.1 * c)
                });
            loading_normalize_features(transformed)
        }
        _ => {
            let (vertices, roundings) = loading_exact_shape(kind);
            loading_normalize_features(loading_features_from_vertices(&vertices, &roundings))
        }
    }
}

const LOADING_DIST_EPS: f32 = 1e-4;
const LOADING_ANGLE_EPS: f32 = 1e-6;

fn loading_posmod(v: f32) -> f32 {
    let m = v % 1.0;
    if m < 0.0 { m + 1.0 } else { m }
}

fn loading_closest_progress(c: &CubicBez, threshold: f32) -> (f32, f32) {
    let segments = 3.0f32;
    let mut total = 0.0f32;
    let mut remainder = threshold;
    let mut prev = c.p0;
    for i in 1..=3 {
        let progress = i as f32 / segments;
        let point = c.point(progress);
        let segment = pt_len(pt_sub(point, prev));
        if segment >= remainder {
            return (progress - (1.0 - remainder / segment) / segments, threshold);
        }
        remainder -= segment;
        total += segment;
        prev = point;
    }
    (1.0, total)
}

fn loading_cubic_measure(c: &CubicBez) -> f32 {
    loading_closest_progress(c, f32::INFINITY).1
}

fn loading_cubic_split(c: &CubicBez, t: f32) -> (CubicBez, CubicBez) {
    let u = 1.0 - t;
    let on_curve = c.point(t);
    let lerp2 = |a: Pt, b: Pt, w: f32| (a.0 * w + b.0 * (1.0 - w), a.1 * w + b.1 * (1.0 - w));
    let _ = lerp2;
    (
        CubicBez {
            p0: c.p0,
            c0: (c.p0.0 * u + c.c0.0 * t, c.p0.1 * u + c.c0.1 * t),
            c1: (
                c.p0.0 * u * u + c.c0.0 * (2.0 * u * t) + c.c1.0 * (t * t),
                c.p0.1 * u * u + c.c0.1 * (2.0 * u * t) + c.c1.1 * (t * t),
            ),
            p1: on_curve,
        },
        CubicBez {
            p0: on_curve,
            c0: (
                c.c0.0 * u * u + c.c1.0 * (2.0 * u * t) + c.p1.0 * (t * t),
                c.c0.1 * u * u + c.c1.1 * (2.0 * u * t) + c.p1.1 * (t * t),
            ),
            c1: (c.c1.0 * u + c.p1.0 * t, c.c1.1 * u + c.p1.1 * t),
            p1: c.p1,
        },
    )
}

#[derive(Clone)]
struct LoadingMeasuredCubic {
    cubic: CubicBez,
    start: f32,
    end: f32,
    size: f32,
}

impl LoadingMeasuredCubic {
    fn cut_at(&self, cut: f32) -> (Self, Self) {
        let bounded = cut.clamp(self.start, self.end);
        let rel = if self.end > self.start {
            (bounded - self.start) / (self.end - self.start)
        } else {
            0.0
        };
        let t = loading_closest_progress(&self.cubic, rel * self.size).0;
        let (c1, c2) = loading_cubic_split(&self.cubic, t);
        (
            Self {
                cubic: c1,
                start: self.start,
                end: bounded,
                size: loading_cubic_measure(&c1),
            },
            Self {
                cubic: c2,
                start: bounded,
                end: self.end,
                size: loading_cubic_measure(&c2),
            },
        )
    }
}

#[derive(Clone)]
struct LoadingMeasured {
    cubics: Vec<LoadingMeasuredCubic>,
    features: Vec<(f32, (f32, f32), bool)>,
}

fn loading_measured_from(
    cubics: &[CubicBez],
    outline: &[f32],
    features: Vec<(f32, (f32, f32), bool)>,
) -> LoadingMeasured {
    let mut out = Vec::new();
    let mut start = 0.0f32;
    for i in 0..cubics.len() {
        if outline[i + 1] - outline[i] > LOADING_DIST_EPS {
            out.push(LoadingMeasuredCubic {
                cubic: cubics[i],
                start,
                end: outline[i + 1],
                size: loading_cubic_measure(&cubics[i]),
            });
            start = outline[i + 1];
        }
    }
    if let Some(last) = out.last_mut() {
        last.end = 1.0;
    }
    LoadingMeasured {
        cubics: out,
        features,
    }
}

fn loading_measure(features: &[LoadingFeature]) -> LoadingMeasured {
    let mut flat: Vec<CubicBez> = Vec::new();
    let mut corner_records: Vec<(usize, (f32, f32), bool)> = Vec::new();
    for feat in features {
        match feat {
            LoadingFeature::Corner(cs, convex) => {
                let mid_idx = flat.len() + cs.len() / 2;
                if let (Some(first), Some(last)) = (cs.first(), cs.last()) {
                    corner_records.push((
                        mid_idx,
                        (
                            (first.p0.0 + last.p1.0) * 0.5,
                            (first.p0.1 + last.p1.1) * 0.5,
                        ),
                        *convex,
                    ));
                }
                flat.extend(cs.iter().copied());
            }
            LoadingFeature::Edge(c) => flat.push(*c),
        }
    }
    let mut cum = vec![0.0f32];
    for c in &flat {
        cum.push(cum.last().unwrap() + loading_cubic_measure(c));
    }
    let total = *cum.last().unwrap_or(&0.0);
    let outline: Vec<f32> = if total > 0.0 {
        cum.iter().map(|v| v / total).collect()
    } else {
        vec![0.0; flat.len() + 1]
    };
    let features_out = corner_records
        .iter()
        .map(|(ix, rep, convex)| {
            (
                loading_posmod((outline[*ix] + outline[*ix + 1]) * 0.5),
                *rep,
                *convex,
            )
        })
        .collect();
    loading_measured_from(&flat, &outline, features_out)
}

fn loading_cut_and_shift(m: &LoadingMeasured, cutting_point: f32) -> LoadingMeasured {
    if cutting_point < LOADING_DIST_EPS {
        return m.clone();
    }
    let size = m.cubics.len();
    let target_idx = m
        .cubics
        .iter()
        .position(|c| cutting_point >= c.start && cutting_point <= c.end)
        .unwrap_or(size - 1);
    let (b1, b2) = m.cubics[target_idx].cut_at(cutting_point);
    let mut ret_cubics = vec![b2.cubic];
    for i in 1..size {
        ret_cubics.push(m.cubics[(i + target_idx) % size].cubic);
    }
    ret_cubics.push(b1.cubic);
    let mut ret_outline = vec![0.0f32];
    for index in 1..=size {
        let cubic_index = (target_idx + index - 1) % size;
        ret_outline.push(loading_posmod(m.cubics[cubic_index].end - cutting_point));
    }
    ret_outline.push(1.0);
    let shifted_features = m
        .features
        .iter()
        .map(|(p, rep, convex)| (loading_posmod(p - cutting_point), *rep, *convex))
        .collect();
    loading_measured_from(&ret_cubics, &ret_outline, shifted_features)
}

fn loading_progress_distance(a: f32, b: f32) -> f32 {
    let d = (a - b).abs();
    d.min(1.0 - d)
}

fn loading_progress_in_range(progress: f32, from: f32, to: f32) -> bool {
    if to >= from {
        progress >= from && progress <= to
    } else {
        progress >= from || progress <= to
    }
}

fn loading_feature_mapper(
    f1: &[(f32, (f32, f32), bool)],
    f2: &[(f32, (f32, f32), bool)],
) -> Vec<(f32, f32)> {
    let mut candidates: Vec<(f32, usize, usize)> = Vec::new();
    for (i1, a) in f1.iter().enumerate() {
        for (i2, b) in f2.iter().enumerate() {
            if a.2 != b.2 {
                continue;
            }
            let dx = a.1.0 - b.1.0;
            let dy = a.1.1 - b.1.1;
            candidates.push((dx * dx + dy * dy, i1, i2));
        }
    }
    candidates.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal));
    if candidates.is_empty() {
        return vec![(0.0, 0.0), (0.5, 0.5)];
    }
    if candidates.len() == 1 {
        let (_, i1, i2) = candidates[0];
        let (p1, p2) = (f1[i1].0, f2[i2].0);
        return vec![
            (p1, p2),
            (loading_posmod(p1 + 0.5), loading_posmod(p2 + 0.5)),
        ];
    }
    let mut mapping: Vec<(f32, f32)> = Vec::new();
    let mut used1 = vec![false; f1.len()];
    let mut used2 = vec![false; f2.len()];
    for (_, i1, i2) in candidates {
        if used1[i1] || used2[i2] {
            continue;
        }
        let (p1, p2) = (f1[i1].0, f2[i2].0);
        let insertion = mapping.partition_point(|(a, _)| *a < p1);
        let n = mapping.len();
        if n >= 1 {
            let before = mapping[(insertion + n - 1) % n];
            let after = mapping[insertion % n];
            if loading_progress_distance(p1, before.0) < LOADING_DIST_EPS
                || loading_progress_distance(p1, after.0) < LOADING_DIST_EPS
                || loading_progress_distance(p2, before.1) < LOADING_DIST_EPS
                || loading_progress_distance(p2, after.1) < LOADING_DIST_EPS
            {
                continue;
            }
            if n > 1 && !loading_progress_in_range(p2, before.1, after.1) {
                continue;
            }
        }
        mapping.insert(insertion, (p1, p2));
        used1[i1] = true;
        used2[i2] = true;
    }
    if mapping.len() < 2 {
        return vec![(0.0, 0.0), (0.5, 0.5)];
    }
    mapping
}

struct LoadingDoubleMapper {
    source: Vec<f32>,
    target: Vec<f32>,
}

impl LoadingDoubleMapper {
    fn new(mappings: Vec<(f32, f32)>) -> Self {
        Self {
            source: mappings.iter().map(|m| m.0).collect(),
            target: mappings.iter().map(|m| m.1).collect(),
        }
    }
    fn linear(xs: &[f32], ys: &[f32], x: f32) -> f32 {
        let n = xs.len();
        let mut seg = 0usize;
        for i in 0..n {
            if loading_progress_in_range(x, xs[i], xs[(i + 1) % n]) {
                seg = i;
                break;
            }
        }
        let end = (seg + 1) % n;
        let size_x = loading_posmod(xs[end] - xs[seg]);
        let size_y = loading_posmod(ys[end] - ys[seg]);
        let pos = if size_x < 0.001 {
            0.5
        } else {
            loading_posmod(x - xs[seg]) / size_x
        };
        loading_posmod(ys[seg] + size_y * pos)
    }
    fn map(&self, x: f32) -> f32 {
        Self::linear(&self.source, &self.target, x)
    }
    fn map_back(&self, x: f32) -> f32 {
        Self::linear(&self.target, &self.source, x)
    }
}

fn loading_morph_match(start: LoadingShape, end: LoadingShape) -> Vec<(CubicBez, CubicBez)> {
    let m1 = loading_measure(&loading_exact_features(start));
    let m2 = loading_measure(&loading_exact_features(end));
    let mapper = LoadingDoubleMapper::new(loading_feature_mapper(&m1.features, &m2.features));
    let cut = mapper.map(0.0);
    let bs1 = m1;
    let bs2 = loading_cut_and_shift(&m2, cut);
    let mut ret = Vec::new();
    let mut i1 = 0usize;
    let mut i2 = 0usize;
    let mut b1 = bs1.cubics.get(i1).cloned();
    i1 += 1;
    let mut b2 = bs2.cubics.get(i2).cloned();
    i2 += 1;
    while let (Some(b1c), Some(b2c)) = (b1.clone(), b2.clone()) {
        let b1a = if i1 == bs1.cubics.len() { 1.0 } else { b1c.end };
        let b2a = if i2 == bs2.cubics.len() {
            1.0
        } else {
            mapper.map_back(loading_posmod(b2c.end + cut))
        };
        let minb = b1a.min(b2a);
        let (seg1, new_b1) = if b1a > minb + LOADING_ANGLE_EPS {
            let (s, n) = b1c.cut_at(minb);
            (s, Some(n))
        } else {
            let n = bs1.cubics.get(i1).cloned();
            i1 += 1;
            (b1c, n)
        };
        let (seg2, new_b2) = if b2a > minb + LOADING_ANGLE_EPS {
            let cut2 = loading_posmod(mapper.map(minb) - cut);
            let (s, n) = b2c.cut_at(cut2);
            (s, Some(n))
        } else {
            let n = bs2.cubics.get(i2).cloned();
            i2 += 1;
            (b2c, n)
        };
        ret.push((seg1.cubic, seg2.cubic));
        b1 = new_b1;
        b2 = new_b2;
    }
    ret
}

fn loading_morph_sample(pairs: &[(CubicBez, CubicBez)], morph: f32) -> Vec<(f32, f32)> {
    let mut pts = Vec::with_capacity(pairs.len() * 8);
    for (c1, c2) in pairs {
        for s in 0..8 {
            let t = s as f32 / 8.0;
            let p1 = c1.point(t);
            let p2 = c2.point(t);
            pts.push((p1.0 + (p2.0 - p1.0) * morph, p1.1 + (p2.1 - p1.1) * morph));
        }
    }
    pts
}

#[derive(Clone, Debug)]
pub struct LoadingIndicatorConfig {
    pub modifier: Modifier,
    pub color: Color,
    pub diameter: Dp,
    /// Optional custom outline polygons (unit-radius coordinates) used for
    /// determinate morphing or the indeterminate cycle.
    pub polygons: Option<Vec<Vec<(f32, f32)>>>,
    /// Filled container behind the indicator (`ContainedLoadingIndicator`).
    pub container_color: Option<Color>,
    pub container_shape_radius: Dp,
}

impl Default for LoadingIndicatorConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            color: ProgressIndicatorDefaults::circular_color(),
            diameter: ProgressIndicatorDefaults::LOADING_INDICATOR_SIZE,
            polygons: None,
            container_color: None,
            container_shape_radius: Dp(24.0),
        }
    }
}

pub fn LoadingIndicator(progress: Option<f32>, config: LoadingIndicatorConfig) -> View {
    let instance_id = remember(unique_component_id);
    let identity = progress_identity(&config.modifier, "loading", *instance_id);
    let morph_driver = if progress.is_none() {
        Some(indeterminate_value(
            &format!("{identity}:loading-morph"),
            0.0,
            indeterminate_spec(Duration::from_millis(18200)),
            Some(28.0),
            None,
        ))
    } else {
        None
    };
    let rotation_driver = if progress.is_none() {
        Some(indeterminate_value(
            &format!("{identity}:loading-rot"),
            0.0,
            indeterminate_spec(Duration::from_millis(4666)),
            Some(360.0),
            None,
        ))
    } else {
        None
    };
    let shown_progress = progress.map(|v| {
        if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        }
    });
    let (start_shape, end_shape, morph, rotation_deg) = match shown_progress {
        Some(p) => (LoadingShape::Circle, LoadingShape::SoftBurst, p, -180.0 * p),
        None => {
            let cycle = morph_driver
                .as_ref()
                .map(|d| d.get().rem_euclid(28.0))
                .unwrap_or(0.0);
            let morph_count = cycle.floor();
            let index = (morph_count as usize) % LOADING_INDETERMINATE_SHAPES.len();
            let phase = cycle.fract();
            let morph = loading_morph_ease((phase / 0.77).clamp(0.0, 1.0));
            let global = rotation_driver
                .as_ref()
                .map(|d| d.get().rem_euclid(360.0))
                .unwrap_or(0.0);
            (
                LOADING_INDETERMINATE_SHAPES[index],
                LOADING_INDETERMINATE_SHAPES[(index + 1) % LOADING_INDETERMINATE_SHAPES.len()],
                morph,
                90.0 * (morph_count + 1.0) + morph * 90.0 + global,
            )
        }
    };
    let matched_pairs = remember_state_with_key(
        format!("{identity}:loading-match:{start_shape:?}:{end_shape:?}"),
        || loading_morph_match(start_shape, end_shape),
    );
    let custom_morph_points: Option<Vec<(f32, f32)>> =
        config.polygons.as_ref().and_then(|shapes| {
            if shapes.is_empty() {
                return None;
            }
            let sample = |shape: &Vec<(f32, f32)>, angle: f32| -> f32 {
                loading_polygon_radius(shape, angle).max(0.0)
            };
            // Cycle through every custom polygon, not just the first and last.
            let cycle_index = morph_driver
                .as_ref()
                .map(|d| d.get().rem_euclid(28.0).floor() as usize)
                .unwrap_or(0);
            let idx = cycle_index % shapes.len();
            let a = &shapes[idx];
            let b = &shapes[(idx + 1) % shapes.len()];
            let mut pts = Vec::with_capacity(LOADING_SAMPLES);
            for i in 0..LOADING_SAMPLES {
                let angle = i as f32 * std::f32::consts::TAU / LOADING_SAMPLES as f32;
                let ra = sample(a, angle);
                let rb = sample(b, angle);
                let r = ra + (rb - ra) * morph;
                pts.push((r * angle.cos(), r * angle.sin()));
            }
            Some(pts)
        });
    let color = config.color;
    let container_bg = config.container_color;
    let container_radius = config.container_shape_radius;
    let mut box_mod = Modifier::new().size(config.diameter, config.diameter);
    if let Some(bg) = container_bg {
        box_mod = box_mod.background(bg).clip_rounded(container_radius);
    }
    Box(box_mod
        .then(config.modifier)
        .semantics(Semantics {
            role: Role::ProgressBar,
            value: shown_progress.map(|v| format!("{:.0}%", v * 100.0)),
            progress: shown_progress.map(|v| ProgressRangeInfo {
                current: v,
                min: 0.0,
                max: 1.0,
                step: None,
            }),
            ..Default::default()
        })
        .painter(move |scene: &mut Scene, rect: Rect, alpha: f32| {
            let morph_points = custom_morph_points
                .clone()
                .unwrap_or_else(|| loading_morph_sample(&matched_pairs.borrow(), morph));
            let max_radius = morph_points
                .iter()
                .map(|p| (p.0 * p.0 + p.1 * p.1).sqrt())
                .fold(0.0f32, f32::max)
                .max(1e-6);
            let active_ratio = ProgressIndicatorDefaults::LOADING_ACTIVE_SIZE.0
                / ProgressIndicatorDefaults::LOADING_INDICATOR_SIZE.0;
            let scale_px = rect.w.min(rect.h) * 0.5 * active_ratio / max_radius;
            let cx = rect.x + rect.w * 0.5;
            let cy = rect.y + rect.h * 0.5;
            let rotation = rotation_deg.to_radians();
            let (sin_r, cos_r) = rotation.sin_cos();
            let density = repose_core::locals::effective_density_scale().max(1e-6);
            let mut points: Vec<(f32, f32)> = Vec::with_capacity(morph_points.len());
            for local in &morph_points {
                let scaled = (local.0 * scale_px, local.1 * scale_px);
                let rotated = (
                    scaled.0 * cos_r - scaled.1 * sin_r,
                    scaled.0 * sin_r + scaled.1 * cos_r,
                );
                points.push((
                    (cx + rotated.0 - rect.x) / density,
                    (cy + rotated.1 - rect.y) / density,
                ));
            }
            if points.len() < 3 {
                return;
            }
            let mut path = ShapePath::new().move_to(Dp(points[0].0), Dp(points[0].1));
            for idx in 0..points.len() {
                let p0 = points[(idx + points.len() - 1) % points.len()];
                let p1 = points[idx];
                let p2 = points[(idx + 1) % points.len()];
                let p3 = points[(idx + 2) % points.len()];
                let c1 = (p1.0 + (p2.0 - p0.0) / 6.0, p1.1 + (p2.1 - p0.1) / 6.0);
                let c2 = (p2.0 - (p3.0 - p1.0) / 6.0, p2.1 - (p3.1 - p1.1) / 6.0);
                path = path.cubic_to(
                    (Dp(c1.0), Dp(c1.1)),
                    (Dp(c2.0), Dp(c2.1)),
                    (Dp(p2.0), Dp(p2.1)),
                );
            }
            path = path.close();
            scene.nodes.push(SceneNode::ShapeRect {
                rect,
                resolved: ResolvedShape::Path {
                    path: Arc::new(path),
                    offset: (Px(rect.x), Px(rect.y)),
                },
                brush: Brush::Solid(Color(
                    color.0,
                    color.1,
                    color.2,
                    ((color.3 as f32) * alpha).clamp(0.0, 255.0) as u8,
                )),
            });
        }))
}

/// M3 Expressive contained loading indicator: the morphing indicator inside
/// a filled container shape.
pub fn ContainedLoadingIndicator(
    progress: Option<f32>,
    mut config: LoadingIndicatorConfig,
) -> View {
    let th = theme();
    if config.container_color.is_none() {
        config.container_color = Some(th.secondary_container);
    }
    if config.color == ProgressIndicatorDefaults::circular_color() {
        config.color = th.on_secondary_container;
    }
    if config.container_shape_radius == Dp(24.0) {
        config.container_shape_radius = config.diameter * 0.5;
    }
    LoadingIndicator(progress, config)
}

#[derive(Clone, Debug)]
pub struct WavyProgressIndicatorConfig {
    pub modifier: Modifier,
    pub color: Color,
    pub track_color: Color,
    pub amplitude: Dp,
    pub wavelength: Dp,
    /// Space between the active/track bar and the trailing stop indicator.
    pub gap_size: Dp,
    /// Draw the M3 stop indicator dot at the trailing end of determinate bars.
    pub stop_indicator: bool,
    /// Thickness of the active wave and track strokes.
    pub stroke_width: Dp,
    /// Diameter of the trailing stop indicator dot.
    pub stop_size: Dp,
}

impl Default for WavyProgressIndicatorConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            color: ProgressIndicatorDefaults::circular_color(),
            track_color: ProgressIndicatorDefaults::circular_track_color(),
            amplitude: Dp(3.0),
            wavelength: Dp(40.0),
            gap_size: Dp(4.0),
            stop_indicator: true,
            stroke_width: Dp(4.0),
            stop_size: Dp(4.0),
        }
    }
}

/// Material's emphasized-accelerate easing, cubic-bezier(0.3, 0.0, 0.8, 0.15).
fn wavy_emphasized_accelerate(fraction: f32) -> f32 {
    let x = fraction.clamp(0.0, 1.0);
    let bezier = |p1: f32, p2: f32, t: f32| {
        let inv = 1.0 - t;
        3.0 * inv * inv * t * p1 + 3.0 * inv * t * t * p2 + t * t * t
    };
    let mut t = x;
    for _ in 0..8 {
        let error = bezier(0.3, 0.8, t) - x;
        if error.abs() < 1e-4 {
            break;
        }
        let inv = 1.0 - t;
        let slope = 3.0 * inv * inv * 0.3 + 6.0 * inv * t * 0.5 + 3.0 * t * t * 0.2;
        if slope.abs() < 1e-4 {
            break;
        }
        t = (t - error / slope).clamp(0.0, 1.0);
    }
    bezier(0.0, 0.15, t)
}

pub fn WavyProgressIndicator(value: Option<f32>, config: WavyProgressIndicatorConfig) -> View {
    let instance_id = remember(unique_component_id);
    let identity = progress_identity(&config.modifier, "wavy", *instance_id);
    let driver = Some(indeterminate_value(
        &format!("{identity}:wavy-t"),
        0.0,
        indeterminate_spec(Duration::from_millis(1000)),
        Some(1.0),
        None,
    ));
    // The line choreography runs on its own 1750 ms cycle, independent of
    // the wave phase (Compose keeps them separate too).
    let cycle = Some(indeterminate_value(
        &format!("{identity}:wavy-cycle"),
        0.0,
        indeterminate_spec(Duration::from_millis(1750)),
        Some(1.0),
        None,
    ));
    let shown = value.map(|v| {
        if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        }
    });
    // Compose flattens the wave near empty/full progress so the stop dot and
    // the ends read as a straight line.
    let amp_target = match shown {
        Some(v) if v <= 0.1 || v >= 0.95 => 0.0,
        _ => 1.0,
    };
    let amp_scale = repose_ui::anim::animate_f32(
        format!("{identity}:wavy-amp"),
        amp_target,
        theme().motion.default_effects,
    );
    let color = config.color;
    let track = config.track_color;
    let amp = config.amplitude.to_px().0.max(0.0) * amp_scale;
    let wave = config.wavelength.to_px().0.max(8.0);
    let gap_px = config.gap_size.to_px().0.max(0.0);
    let stop_dot = config.stop_indicator;
    let rtl = repose_core::locals::text_direction() == repose_core::locals::TextDirection::Rtl;
    let mut base = Modifier::new();
    if config.modifier.width.is_none()
        && config.modifier.size.is_none()
        && config.modifier.fill_max.is_none()
        && config.modifier.fill_max_w.is_none()
    {
        base = base.width(Dp(240.0));
    }
    if config.modifier.height.is_none()
        && config.modifier.size.is_none()
        && config.modifier.fill_max.is_none()
        && config.modifier.fill_max_h.is_none()
    {
        base = base.height(config.amplitude * 2.0 + Dp(4.0));
    }
    Box(base
        .then(config.modifier)
        .semantics(Semantics {
            role: Role::ProgressBar,
            value: shown.map(|v| format!("{:.0}%", v * 100.0)),
            progress: shown.map(|v| ProgressRangeInfo {
                current: v,
                min: 0.0,
                max: 1.0,
                step: None,
            }),
            ..Default::default()
        })
        .painter(move |scene: &mut Scene, rect: Rect, alpha: f32| {
            let t = driver.as_ref().map(|d| d.get()).unwrap_or(0.0);
            let cycle_ms = cycle.as_ref().map(|d| d.get()).unwrap_or(0.0) * 1750.0;
            let density = repose_core::locals::effective_density_scale().max(1e-6);
            let stroke_px = config.stroke_width.to_px().0.min(rect.h.max(0.0)).max(0.5);
            let cy_dp = rect.h * 0.5 / density;
            let paint = |c: Color| {
                Brush::Solid(Color(
                    c.0,
                    c.1,
                    c.2,
                    ((c.3 as f32) * alpha).clamp(0.0, 255.0) as u8,
                ))
            };
            let inset_w = (rect.w - stroke_px).max(0.0);
            let stop_size = config.stop_size.to_px().0;
            let reserve_stop = if stop_dot && shown.is_some() {
                stop_size + gap_px
            } else {
                0.0
            };
            let bar_w = (inset_w - reserve_stop).max(0.0);
            let mut push_line = |scene: &mut Scene, path: ShapePath, brush: Brush| {
                scene.nodes.push(SceneNode::ShapeBorder {
                    rect,
                    resolved: ResolvedShape::Path {
                        path: Arc::new(path),
                        offset: (Px(rect.x), Px(rect.y)),
                    },
                    brush,
                    width: Px(stroke_px),
                });
            };
            let line_x = |local_x: f32| -> f32 { if rtl { inset_w - local_x } else { local_x } };
            let mut push_track = |scene: &mut Scene, from: f32, to: f32| {
                let (from, to) = (from.max(0.0), to.min(bar_w));
                if to - from <= 0.5 {
                    return;
                }
                let path = ShapePath::new()
                    .move_to(Dp(line_x(stroke_px * 0.5 + from) / density), Dp(cy_dp))
                    .line_to(Dp(line_x(stroke_px * 0.5 + to) / density), Dp(cy_dp));
                push_line(scene, path, paint(track));
            };
            let gap_after_active = gap_px + stroke_px;
            let wave_spans = |p: Option<f32>, t: f32| -> Vec<(f32, f32)> {
                match p {
                    Some(p) => {
                        let end = bar_w * p;
                        if end <= 0.5 { vec![] } else { vec![(0.0, end)] }
                    }
                    None => {
                        // Compose's two-line cycle: each line's head and tail
                        // are keyframes with delays, eased emphasized-accelerate.
                        let eased = |delay: f32, duration: f32| {
                            wavy_emphasized_accelerate(
                                ((cycle_ms - delay) / duration).clamp(0.0, 1.0),
                            )
                        };
                        let head1 = eased(0.0, 1000.0);
                        let tail1 = eased(250.0, 1000.0);
                        let head2 = eased(650.0, 850.0);
                        let tail2 = eased(900.0, 850.0);
                        [(tail1, head1), (tail2, head2)]
                            .into_iter()
                            .filter(|(tail, head)| head > tail)
                            .map(|(tail, head)| (tail * bar_w, head * bar_w))
                            .collect()
                    }
                }
            };
            let mut spans = wave_spans(shown, t);
            spans.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut cursor = 0.0f32;
            for (start, end) in &spans {
                push_track(scene, cursor, start - gap_after_active);
                cursor = cursor.max(end + gap_after_active);
            }
            push_track(scene, cursor, bar_w);
            if stop_dot && shown.is_some() && inset_w >= stop_size {
                let cx = if rtl {
                    stroke_px * 0.5 + stop_size * 0.5
                } else {
                    inset_w + stroke_px * 0.5 - stop_size * 0.5
                };
                scene.nodes.push(SceneNode::Ellipse {
                    rect: Rect {
                        x: rect.x + cx - stop_size * 0.5,
                        y: rect.y + rect.h * 0.5 - stop_size * 0.5,
                        w: stop_size,
                        h: stop_size,
                    },
                    brush: paint(color),
                });
            }
            if bar_w <= 0.5 {
                return;
            }
            let mut draw_wave = |scene: &mut Scene, start_px: f32, len_px: f32, phase: f32| {
                if len_px <= 0.5 {
                    return;
                }
                let segments = ((len_px / wave * 32.0).ceil() as usize).clamp(32, 512);
                let mut wave_path = ShapePath::new();
                for i in 0..=segments {
                    let x_px = start_px + len_px * i as f32 / segments as f32;
                    let y_px = amp
                        * (((x_px / wave - phase).rem_euclid(1.0)) * std::f32::consts::TAU).sin();
                    let point = (
                        Dp(line_x(stroke_px * 0.5 + x_px) / density),
                        Dp(cy_dp + y_px / density),
                    );
                    wave_path = if i == 0 {
                        wave_path.move_to(point.0, point.1)
                    } else {
                        wave_path.line_to(point.0, point.1)
                    };
                }
                push_line(scene, wave_path, paint(color));
            };
            match shown {
                Some(_) => {
                    if let Some(&(start, end)) = spans.first() {
                        draw_wave(scene, start, end - start, t);
                    }
                }
                None => {
                    for (start, end) in &spans {
                        draw_wave(scene, *start, end - start, t);
                    }
                }
            }
        }))
}
