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

/// Radius of the Compose star polygon (outer vertices at `r`, inner at
/// `inner`, first outer vertex at 12 o'clock) at absolute angle `phi`,
/// following the straight Cartesian edges between alternating vertices.
/// `amp_factor` morphs the inner radius via `inner = r * (1 - 0.25 * amp)`.
fn wavy_radius(phi: f32, r: f32, inner: f32, waves: f32) -> f32 {
    let half = std::f32::consts::PI / waves;
    let rel = phi + std::f32::consts::FRAC_PI_2;
    let k = (rel / half).floor();
    let frac = rel / half - k;
    let k_start = k as i64;
    let point = |vertex: i64| -> (f32, f32) {
        let ang = -std::f32::consts::FRAC_PI_2 + vertex as f32 * half;
        let rad = if k_start.rem_euclid(2) == 0 {
            if vertex == k_start { r } else { inner }
        } else if vertex == k_start {
            inner
        } else {
            r
        };
        (ang.cos() * rad, ang.sin() * rad)
    };
    let (ax, ay) = point(k_start);
    let (bx, by) = point(k_start + 1);
    let px = ax + (bx - ax) * frac;
    let py = ay + (by - ay) * frac;
    (px * px + py * py).sqrt()
}

/// Draws the active arc of the wavy circular indicator as fine overlapping
/// arc segments sampling the Compose star-polygon morph (radius between
/// `r` and `75% * r`), phase-shifted by the wave travel offset.
#[allow(clippy::too_many_arguments)]
fn draw_wavy_arc(
    scene: &mut Scene,
    cx: f32,
    cy: f32,
    r: f32,
    start_angle: f32,
    sweep_rad: f32,
    stroke_px: f32,
    brush: Brush,
    cap: StrokeCap,
    amp_factor: f32,
    wavelength_px: f32,
    phase_rad: f32,
) {
    if sweep_rad.abs() <= f32::EPSILON {
        return;
    }
    let waves = if wavelength_px > 0.0 {
        ((std::f32::consts::TAU * r) / wavelength_px)
            .round()
            .max(5.0)
    } else {
        5.0
    };
    let inner = r * (1.0 - 0.25 * amp_factor.clamp(0.0, 1.0));
    let wave_len_rad = std::f32::consts::TAU / waves;
    let step = wave_len_rad / 12.0;
    let count = (sweep_rad.abs() / step).ceil().max(1.0) as usize;
    for i in 0..count {
        let rel = i as f32 * step;
        let seg_sweep = step.min(sweep_rad.abs() - rel);
        if seg_sweep <= 0.0 {
            break;
        }
        let mid = rel + seg_sweep * 0.5;
        let rad = wavy_radius(start_angle + mid + phase_rad, r, inner, waves);
        let seg_rect = Rect {
            x: cx - rad,
            y: cy - rad,
            w: rad * 2.0,
            h: rad * 2.0,
        };
        scene.nodes.push(SceneNode::Arc {
            rect: seg_rect,
            start_angle: start_angle + rel - step * 0.5,
            sweep_angle: seg_sweep + step,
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
        let duration_ms = ((wavelength_px / wave_speed_px) * 1000.0).round().max(50.0) as u64;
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
            let phase_rad = wave_driver
                .as_ref()
                .map(|driver| driver.get() * std::f32::consts::TAU)
                .unwrap_or(0.0);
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

            match val {
                Some(p) => {
                    let sweep_rad = p * std::f32::consts::TAU;
                    let start_angle = -std::f32::consts::FRAC_PI_2;
                    let effective_gap = gap_sweep_rad.min(sweep_rad);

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

                    if p > 0.0 {
                        let amp_factor = base_amp;
                        let brush = Brush::Solid(mul_c(config.color));
                        if amp_factor <= f32::EPSILON {
                            scene.nodes.push(SceneNode::Arc {
                                rect: circle,
                                start_angle,
                                sweep_angle: sweep_rad,
                                stroke_width: Px(stroke_px),
                                brush,
                                cap: config.stroke_cap,
                            });
                        } else {
                            draw_wavy_arc(
                                scene,
                                cx,
                                cy,
                                r,
                                start_angle,
                                sweep_rad,
                                stroke_px,
                                brush,
                                config.stroke_cap,
                                amp_factor,
                                wavelength_px,
                                phase_rad,
                            );
                        }
                    }
                }
                None => {
                    let radians = (global_rotation + additional_rotation + 90.0)
                        * std::f32::consts::PI
                        / 180.0;
                    let start_angle = radians;
                    let sweep_rad = sweep_val * std::f32::consts::TAU;
                    let effective_gap = gap_sweep_rad.min(sweep_rad);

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

                    let brush = Brush::Solid(mul_c(config.color));
                    if base_amp <= f32::EPSILON {
                        scene.nodes.push(SceneNode::Arc {
                            rect: circle,
                            start_angle,
                            sweep_angle: sweep_rad,
                            stroke_width: Px(stroke_px),
                            brush,
                            cap: config.stroke_cap,
                        });
                    } else {
                        draw_wavy_arc(
                            scene,
                            cx,
                            cy,
                            r,
                            start_angle,
                            sweep_rad,
                            stroke_px,
                            brush,
                            config.stroke_cap,
                            base_amp,
                            wavelength_px,
                            phase_rad,
                        );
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
    fn wavy_radius_hits_star_vertices() {
        let waves = 9.0;
        let top = -std::f32::consts::FRAC_PI_2;
        assert!((wavy_radius(top, 20.0, 15.0, waves) - 20.0).abs() < 0.001);
        let inner_angle = top + std::f32::consts::PI / waves;
        assert!((wavy_radius(inner_angle, 20.0, 15.0, waves) - 15.0).abs() < 0.001);
        let mid = wavy_radius(top + std::f32::consts::PI / (2.0 * waves), 20.0, 15.0, waves);
        assert!(mid > 15.0 && mid < 20.0);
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
