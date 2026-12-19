#![allow(non_snake_case)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use web_time::Duration;

use repose_core::*;
use repose_ui::Box;

use super::l10n::{self, MaterialString};
use super::*;

const WHEEL_SETTLE_MS: u64 = 150;

fn schedule_wheel_finish(
    timer: &Rc<RefCell<Option<repose_core::timer::TimerHandle>>>,
    on_finished: Option<Rc<dyn Fn()>>,
) {
    if let Some(on_finished) = on_finished {
        let handle = repose_core::timer::delay(Duration::from_millis(WHEEL_SETTLE_MS), move || {
            on_finished();
        });
        *timer.borrow_mut() = Some(handle);
    }
}

/// Pointer position along a slider's value axis. A vertical slider is a
/// horizontal one rotated -90 degrees around its center, so window y maps to
/// local x from the bottom up; everything else (track rect, value math, RTL)
/// stays in the slider's own coordinate space.
fn axis_pointer_x(position: Vec2, rect: Rect, vertical: bool) -> f32 {
    if vertical {
        let cx = rect.x + rect.w * 0.5;
        let cy = rect.y + rect.h * 0.5;
        cx + (cy - position.y)
    } else {
        position.x
    }
}

#[derive(Clone, Copy)]
struct SliderAxis {
    min: f32,
    max: f32,
    step: Option<f32>,
    rtl: bool,
    snap: bool,
    vertical: bool,
}

impl SliderAxis {
    fn new(min: f32, max: f32, step: Option<f32>) -> Self {
        Self {
            min,
            max,
            step,
            rtl: locals::text_direction() == locals::TextDirection::Rtl,
            snap: true,
            vertical: false,
        }
    }

    fn x(self, rect: Rect, x: f32) -> f32 {
        if self.rtl {
            rect.x + rect.w - (x - rect.x)
        } else {
            x
        }
    }

    fn left(self, rect: Rect, x: f32, width: f32) -> f32 {
        if self.rtl { self.x(rect, x + width) } else { x }
    }

    fn corners(self, start: f32, end: f32) -> [Px; 4] {
        let (left, right) = if self.rtl { (end, start) } else { (start, end) };
        [Px(left), Px(right), Px(right), Px(left)]
    }

    fn value(self, x: f32, rect: Rect) -> f32 {
        let fraction = ((self.x(rect, x) - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
        let raw = self.min + fraction * (self.max - self.min);
        if self.snap {
            snap_step(raw, self.min, self.max, self.step)
        } else {
            raw.clamp(self.min, self.max)
        }
    }

    fn key_value(self, key: &Key, value: f32) -> Option<f32> {
        let span = self.max - self.min;
        let step = self.step.unwrap_or(span / 100.0).max(1e-6);
        let page = step * (span / step / 10.0).floor().clamp(1.0, 10.0);
        let right = if self.rtl { -step } else { step };
        let value = match key {
            // A horizontal slider ignores Up/Down and a vertical one ignores
            // Left/Right, as in Compose.
            Key::ArrowUp | Key::ArrowDown if !self.vertical => return None,
            Key::ArrowLeft | Key::ArrowRight if self.vertical => return None,
            Key::ArrowLeft => value - right,
            Key::ArrowRight => value + right,
            Key::ArrowDown => value - step,
            Key::ArrowUp => value + step,
            Key::PageDown => value - page,
            Key::PageUp => value + page,
            Key::Home => return Some(self.min),
            Key::End => return Some(self.max),
            _ => return None,
        };
        Some(snap_step(value, self.min, self.max, self.step))
    }
}

/// Configuration for [`Slider`] and [`RangeSlider`].
#[derive(Clone)]
pub struct SliderConfig {
    // Debug impl is manual because on_value_change_finished contains a closure
    pub modifier: Modifier,
    /// When false, renders disabled colors and does not respond to input.
    pub enabled: bool,
    pub active_track_color: Color,
    pub inactive_track_color: Color,
    pub thumb_color: Color,
    pub active_tick_color: Color,
    pub inactive_tick_color: Color,
    pub disabled_thumb_color: Color,
    pub disabled_active_track_color: Color,
    pub disabled_inactive_track_color: Color,
    pub disabled_active_tick_color: Color,
    pub disabled_inactive_tick_color: Color,
    pub track_height: Dp,
    pub thumb_width: Dp,
    pub thumb_height: Dp,
    pub thumb_track_gap: Dp,
    pub resize_thumb_on_drag: bool,
    pub active_track_visuals: ControlVisualSet,
    pub inactive_track_visuals: ControlVisualSet,
    pub thumb_visuals: ControlVisualSet,
    /// Visuals for the start thumb of `RangeSlider` (falls back to `thumb_visuals`).
    pub start_thumb_visuals: Option<ControlVisualSet>,
    /// Visuals for the end thumb of `RangeSlider` (falls back to `thumb_visuals`).
    pub end_thumb_visuals: Option<ControlVisualSet>,
    pub state_colors: StateColors,
    pub on_value_change_finished: Option<Rc<dyn Fn()>>,
    pub interaction_source: Option<MutableInteractionSource>,
    /// Interaction source for the end thumb of `RangeSlider`.
    pub end_interaction_source: Option<MutableInteractionSource>,
    /// Swap the active and inactive track colors (Compose `colors(inverse = true)`).
    pub inverse_colors: bool,
    /// Snap dragged values to `step` (Compose `SliderState.shouldAutoSnap`).
    pub should_auto_snap: bool,
    /// Custom track content (Compose `track` slot), placed over the track.
    /// Replaces the default active/inactive track, ticks and their visuals.
    pub track: Option<Rc<dyn Fn(SliderPaintInfo) -> View>>,
    /// Custom thumb content (Compose `thumb` slot), placed over the thumb.
    /// Replaces the default thumb visual.
    pub thumb: Option<Rc<dyn Fn(SliderPaintInfo) -> View>>,
}

/// Geometry and state handed to the [`SliderConfig`] track/thumb slots.
#[derive(Clone, Copy, Debug)]
pub struct SliderPaintInfo {
    pub rect: Rect,
    pub track_rect: Rect,
    pub thumb_rect: Rect,
    /// Thumb position as a fraction of the range.
    pub fraction: f32,
    pub alpha: f32,
    pub visual_state: ControlVisualState,
    pub active_color: Color,
    pub inactive_color: Color,
    pub thumb_color: Color,
}

impl std::fmt::Debug for SliderConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SliderConfig")
            .field("modifier", &self.modifier)
            .field("enabled", &self.enabled)
            .field("active_track_color", &self.active_track_color)
            .field("inactive_track_color", &self.inactive_track_color)
            .field("thumb_color", &self.thumb_color)
            .field("active_tick_color", &self.active_tick_color)
            .field("inactive_tick_color", &self.inactive_tick_color)
            .field("disabled_thumb_color", &self.disabled_thumb_color)
            .field(
                "disabled_active_track_color",
                &self.disabled_active_track_color,
            )
            .field(
                "disabled_inactive_track_color",
                &self.disabled_inactive_track_color,
            )
            .field(
                "disabled_active_tick_color",
                &self.disabled_active_tick_color,
            )
            .field(
                "disabled_inactive_tick_color",
                &self.disabled_inactive_tick_color,
            )
            .field("track_height", &self.track_height)
            .field("thumb_width", &self.thumb_width)
            .field("thumb_height", &self.thumb_height)
            .field("thumb_track_gap", &self.thumb_track_gap)
            .field("resize_thumb_on_drag", &self.resize_thumb_on_drag)
            .field("active_track_visuals", &self.active_track_visuals)
            .field("inactive_track_visuals", &self.inactive_track_visuals)
            .field("thumb_visuals", &self.thumb_visuals)
            .field("start_thumb_visuals", &self.start_thumb_visuals)
            .field("end_thumb_visuals", &self.end_thumb_visuals)
            .field("track", &self.track.is_some())
            .field("thumb", &self.thumb.is_some())
            .field("state_colors", &self.state_colors)
            .field(
                "on_value_change_finished",
                &self.on_value_change_finished.as_ref().map(|_| ".."),
            )
            .field(
                "interaction_source",
                &self.interaction_source.as_ref().map(|_| ".."),
            )
            .finish()
    }
}

impl Default for SliderConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            enabled: true,
            active_track_color: SliderDefaults::active_track_color(),
            inactive_track_color: SliderDefaults::inactive_track_color(),
            thumb_color: SliderDefaults::thumb_color(),
            active_tick_color: SliderDefaults::active_tick_color(),
            inactive_tick_color: SliderDefaults::inactive_tick_color(),
            disabled_thumb_color: SliderDefaults::disabled_thumb_color(),
            disabled_active_track_color: SliderDefaults::disabled_active_track_color(),
            disabled_inactive_track_color: SliderDefaults::disabled_inactive_track_color(),
            disabled_active_tick_color: SliderDefaults::disabled_active_tick_color(),
            disabled_inactive_tick_color: SliderDefaults::disabled_inactive_tick_color(),
            track_height: SliderDefaults::TRACK_HEIGHT,
            thumb_width: SliderDefaults::THUMB_WIDTH,
            thumb_height: SliderDefaults::THUMB_HEIGHT,
            thumb_track_gap: ProgressIndicatorDefaults::SLIDER_THUMB_TRACK_GAP,
            resize_thumb_on_drag: true,
            active_track_visuals: ControlVisualSet::default(),
            inactive_track_visuals: ControlVisualSet::default(),
            thumb_visuals: ControlVisualSet::default(),
            start_thumb_visuals: None,
            end_thumb_visuals: None,
            track: None,
            thumb: None,
            state_colors: SliderDefaults::state_colors_default(),
            on_value_change_finished: None,
            interaction_source: None,
            end_interaction_source: None,
            inverse_colors: false,
            should_auto_snap: true,
        }
    }
}

static SLIDER_COUNTER: AtomicU64 = AtomicU64::new(0);

type SliderTickSignature = (u32, u32, Option<u32>);

fn slider_tick_signature(min: f32, max: f32, step: Option<f32>) -> SliderTickSignature {
    (min.to_bits(), max.to_bits(), step.map(f32::to_bits))
}

fn slider_tick_fractions(min: f32, max: f32, step: Option<f32>) -> Vec<f32> {
    let Some(step) = step.filter(|step| step.is_finite() && *step > 0.0) else {
        return Vec::new();
    };
    let span = (max - min).max(0.0);
    if !span.is_finite() || span <= f32::EPSILON {
        return vec![0.0];
    }
    let intervals = ((span / step).round() as usize).min(10_000_000);
    if intervals <= 1 {
        return vec![0.0, 1.0];
    }
    (0..=intervals)
        .map(|interval| interval as f32 / intervals as f32)
        .collect()
}

fn cached_slider_ticks(
    cache: &Rc<RefCell<(Option<SliderTickSignature>, Rc<Vec<f32>>)>>,
    min: f32,
    max: f32,
    step: Option<f32>,
) -> Rc<Vec<f32>> {
    let signature = Some(slider_tick_signature(min, max, step));
    let mut cache = cache.borrow_mut();
    if cache.0 != signature {
        *cache = (signature, Rc::new(slider_tick_fractions(min, max, step)));
    }
    cache.1.clone()
}

fn snap_step(v: f32, min: f32, max: f32, step: Option<f32>) -> f32 {
    let v = v.clamp(min, max);
    if let Some(s) = step.filter(|s| *s > 0.0) {
        // Same normalized grid as the ticks: a step that does not divide the
        // range evenly must still reach both ends.
        let intervals = ((max - min) / s).round().max(1.0);
        let s = (max - min) / intervals;
        let t = ((v - min) / s).round();
        (min + t * s).clamp(min, max)
    } else {
        v
    }
}

fn paint_slider_part(
    scene: &mut Scene,
    rect: Rect,
    visuals: &ControlVisualSet,
    state: ControlVisualState,
    fallback: Color,
    radius: [Px; 4],
) {
    if let Some(visual) = visuals.resolve(state) {
        visual.paint(scene, rect, state);
    } else {
        scene.nodes.push(SceneNode::Rect {
            rect,
            brush: Brush::Solid(fallback),
            radius,
        });
    }
}

pub fn Slider(
    value: f32,
    range: (f32, f32),
    step: Option<f32>,
    on_change: impl Fn(f32) + 'static,
    config: SliderConfig,
) -> View {
    slider_impl(value, range, step, on_change, config, false)
}

/// [`Slider`] whose active track runs from the middle of the track to the
/// thumb (Compose's centered-track `Slider` sample).
pub fn CenteredSlider(
    value: f32,
    range: (f32, f32),
    step: Option<f32>,
    on_change: impl Fn(f32) + 'static,
    mut config: SliderConfig,
) -> View {
    config.track = Some(Rc::new(|info: SliderPaintInfo| {
        Box(Modifier::new().fill_max_size().painter(
            move |scene: &mut Scene, _rect: Rect, _alpha: f32| {
                let cy = info.track_rect.y + info.track_rect.h * 0.5;
                let center = info.track_rect.x + info.track_rect.w * 0.5;
                let thumb_x = info.thumb_rect.x + info.thumb_rect.w * 0.5;
                let radius = [Px(info.track_rect.h * 0.5); 4];
                scene.nodes.push(SceneNode::Rect {
                    rect: info.track_rect,
                    brush: Brush::Solid(info.inactive_color),
                    radius,
                });
                let (x0, x1) = if thumb_x >= center {
                    (center, thumb_x)
                } else {
                    (thumb_x, center)
                };
                if x1 - x0 > 1.0 {
                    scene.nodes.push(SceneNode::Rect {
                        rect: Rect {
                            x: x0,
                            y: cy - info.track_rect.h * 0.5,
                            w: x1 - x0,
                            h: info.track_rect.h,
                        },
                        brush: Brush::Solid(info.active_color),
                        radius,
                    });
                }
            },
        ))
    }));
    Slider(value, range, step, on_change, config)
}

/// Hoisted value state for [`SliderFromState`] (Compose `SliderState`).
pub struct SliderState {
    value: Signal<f32>,
    /// Number of discrete values between the range endpoints; 0 is continuous.
    pub steps: usize,
    pub value_range: (f32, f32),
    on_value_change_finished: Option<Rc<dyn Fn()>>,
    is_dragging: Cell<bool>,
}

impl SliderState {
    pub fn new(value: f32, steps: usize, value_range: (f32, f32)) -> Self {
        Self {
            value: signal(value),
            steps,
            value_range,
            on_value_change_finished: None,
            is_dragging: Cell::new(false),
        }
    }

    pub fn with_on_value_change_finished(mut self, f: Rc<dyn Fn()>) -> Self {
        self.on_value_change_finished = Some(f);
        self
    }

    pub fn value(&self) -> f32 {
        self.value.get()
    }

    pub fn set_value(&self, value: f32) {
        self.value.set(value);
    }

    pub fn is_dragging(&self) -> bool {
        self.is_dragging.get()
    }

    fn step_size(&self) -> Option<f32> {
        if self.steps == 0 {
            None
        } else {
            Some((self.value_range.1 - self.value_range.0) / (self.steps as f32 + 1.0))
        }
    }
}

/// [`Slider`] driven by a hoisted [`SliderState`] (Compose `Slider(state)`).
pub fn SliderFromState(state: Rc<SliderState>, config: SliderConfig) -> View {
    let state_for_change = state.clone();
    let state_for_finish = state.clone();
    let finished = state.on_value_change_finished.clone();
    let mut config = config;
    let existing_finished = config.on_value_change_finished.take();
    config.on_value_change_finished = Some(Rc::new(move || {
        state_for_finish.is_dragging.set(false);
        if let Some(f) = &finished {
            f();
        }
        if let Some(f) = &existing_finished {
            f();
        }
    }));
    let slider = slider_impl(
        state.value(),
        state.value_range,
        state.step_size(),
        move |v| {
            state_for_change.is_dragging.set(true);
            state_for_change.set_value(v);
        },
        config,
        false,
    );
    slider
}

fn slider_impl(
    value: f32,
    range: (f32, f32),
    step: Option<f32>,
    on_change: impl Fn(f32) + 'static,
    config: SliderConfig,
    vertical: bool,
) -> View {
    assert!(range.0 <= range.1, "Slider range start must be <= end");
    if let Some(s) = step {
        assert!(s > 0.0, "Slider step must be positive");
    }
    let id = *remember(|| SLIDER_COUNTER.fetch_add(1, Ordering::Relaxed));
    let track_rect = remember_state_with_key(format!("ms_rect_{}", id), Rect::default);
    let drag_active = remember_mutable_with_key(format!("ms_da_{}", id), || false);
    let active_pointer: Rc<RefCell<Option<PointerId>>> =
        remember_with_key(format!("ms_ptr_{}", id), || RefCell::new(None));
    let key_changed: Rc<Cell<bool>> =
        remember_with_key(format!("ms_key_{}", id), || Cell::new(false));
    let wheel_timer: Rc<RefCell<Option<repose_core::timer::TimerHandle>>> =
        remember_with_key(format!("ms_wheel_timer_{}", id), || RefCell::new(None));

    let track_rect_p = track_rect.clone();
    let drag_active_p = drag_active.clone();

    let min = range.0;
    let max = range.1;
    let oc = Rc::new(on_change);
    let range_size = (max - min).max(1e-6);
    // f32::clamp propagates NaN, which would poison every downstream size.
    let value = if value.is_finite() { value } else { min };
    let t = ((value - min) / range_size).clamp(0.0, 1.0);

    let is_enabled = config.enabled;

    let act_trk = if !is_enabled {
        config.disabled_active_track_color
    } else {
        config.active_track_color
    };
    let inact_trk = if !is_enabled {
        config.disabled_inactive_track_color
    } else {
        config.inactive_track_color
    };
    let act_tick = if !is_enabled {
        config.disabled_active_tick_color
    } else {
        config.active_tick_color
    };
    let inact_tick = if !is_enabled {
        config.disabled_inactive_tick_color
    } else {
        config.inactive_tick_color
    };
    let thumb_col = if !is_enabled {
        config.disabled_thumb_color
    } else {
        config.thumb_color
    };
    let (act_trk, inact_trk) = if config.inverse_colors {
        (inact_trk, act_trk)
    } else {
        (act_trk, inact_trk)
    };

    let tick_cache = remember_with_key(format!("ms_ticks_{}", id), || {
        RefCell::new((None, Rc::new(Vec::<f32>::new())))
    });
    let tick_frac = cached_slider_ticks(&tick_cache, min, max, step);

    let sl_source: Rc<MutableInteractionSource> = config
        .interaction_source
        .clone()
        .map(Rc::new)
        .unwrap_or_else(|| remember(MutableInteractionSource::new));
    let visual_source = sl_source.source();
    let track_height = config.track_height;
    let thumb_width = config.thumb_width;
    let thumb_height = config.thumb_height;
    let thumb_track_gap = config.thumb_track_gap;
    let resize_thumb_on_drag = config.resize_thumb_on_drag;
    let active_track_visuals = config.active_track_visuals.clone();
    let inactive_track_visuals = config.inactive_track_visuals.clone();
    let thumb_visuals = config.thumb_visuals.clone();
    let track_slot = config.track.clone();
    let thumb_slot = config.thumb.clone();
    let last_info = remember(|| RefCell::new(None::<SliderPaintInfo>));
    // Compose's Slider track uses fillMaxWidth(), so the slider grows into
    // whatever horizontal space the parent gives it. Keep the 200dp floor.
    let mut host = Modifier::new()
        .min_width(thumb_width)
        .fill_max_width()
        .height(thumb_height.max(track_height))
        .interaction_source(&sl_source);
    if !is_enabled {
        host = host.enabled(false);
    }
    let mut axis = SliderAxis::new(min, max, step);
    axis.snap = config.should_auto_snap;
    axis.vertical = vertical;
    if vertical {
        // A vertical slider never mirrors: bottom is always the minimum.
        axis.rtl = false;
    }
    host = host.focusable(is_enabled);
    let last_info_for_slots = last_info.clone();
    let track_slot_paint = track_slot.clone();
    let thumb_slot_paint = thumb_slot.clone();
    let slider = Box(host
        .painter(move |scene: &mut Scene, rect: Rect, alpha: f32| {
            let mul_c = |c: Color| {
                Color(
                    c.0,
                    c.1,
                    c.2,
                    ((c.3 as f32) * alpha).clamp(0.0, 255.0) as u8,
                )
            };
            let da = *drag_active_p.get();
            let visual_state = ControlVisualState {
                alpha,
                enabled: is_enabled,
                hovered: visual_source.collect_is_hovered(),
                pressed: visual_source.collect_is_pressed(),
                dragged: da,
                focused: visual_source.collect_is_focused(),
            };
            let track_h = track_height.to_px().0.max(0.0);
            let thumb_w = thumb_width.to_px().0.max(0.5);
            let thumb_h = thumb_height.to_px().0.max(0.0);
            let dot_r = Dp(2.0).to_px().0;
            let corner = track_h * 0.5;
            let gap = thumb_w * 0.5 + thumb_track_gap.to_px().0.max(0.0);
            let pad = thumb_w * 0.5;
            let track_x = rect.x + pad;
            let track_w = (rect.w - thumb_w).max(0.0);
            let cy = rect.y + rect.h * 0.5;

            let kx = if step.is_some() && !tick_frac.is_empty() {
                let is_first = (t - tick_frac[0]).abs() < 1e-6;
                let is_last = (t - tick_frac[tick_frac.len() - 1]).abs() < 1e-6;
                if is_first || is_last {
                    track_x + t * track_w
                } else {
                    track_x + (track_w - track_h) * t + corner
                }
            } else {
                track_x + t * track_w
            };

            *track_rect_p.borrow_mut() = Rect {
                x: track_x,
                y: rect.y,
                w: track_w,
                h: rect.h,
            };

            let tw = if resize_thumb_on_drag && (da || visual_state.pressed) {
                thumb_w * 0.5
            } else {
                thumb_w
            };
            let info = SliderPaintInfo {
                rect,
                track_rect: Rect {
                    x: track_x,
                    y: cy - track_h * 0.5,
                    w: track_w,
                    h: track_h,
                },
                thumb_rect: Rect {
                    x: axis.x(rect, kx) - tw * 0.5,
                    y: cy - thumb_h * 0.5,
                    w: tw,
                    h: thumb_h,
                },
                fraction: t,
                alpha,
                visual_state,
                active_color: mul_c(act_trk),
                inactive_color: mul_c(inact_trk),
                thumb_color: mul_c(thumb_col),
            };
            *last_info.borrow_mut() = Some(info);
            if track_slot_paint.is_none() {
                let inactive_x = track_x.max(kx + gap);
                let inactive_w = (track_x + track_w - inactive_x).max(0.0);
                if inactive_w > corner {
                    paint_slider_part(
                        scene,
                        Rect {
                            x: axis.left(rect, inactive_x, inactive_w),
                            y: cy - track_h * 0.5,
                            w: inactive_w,
                            h: track_h,
                        },
                        &inactive_track_visuals,
                        visual_state,
                        mul_c(inact_trk),
                        axis.corners(dot_r, corner),
                    );
                    let sx = track_x + track_w - corner;
                    scene.nodes.push(SceneNode::Ellipse {
                        rect: Rect {
                            x: axis.x(rect, sx) - dot_r,
                            y: cy - dot_r,
                            w: dot_r * 2.0,
                            h: dot_r * 2.0,
                        },
                        brush: Brush::Solid(mul_c(act_trk)),
                    });
                }
                let fill_w = (kx - gap - track_x).max(0.0);
                if fill_w > corner {
                    paint_slider_part(
                        scene,
                        Rect {
                            x: axis.left(rect, track_x, fill_w),
                            y: cy - track_h * 0.5,
                            w: fill_w,
                            h: track_h,
                        },
                        &active_track_visuals,
                        visual_state,
                        mul_c(act_trk),
                        axis.corners(corner, dot_r),
                    );
                }
                let tick_start = track_x + corner;
                let tick_end = track_x + track_w - corner;
                for &tf in tick_frac.iter().take(tick_frac.len().saturating_sub(1)) {
                    let tx = tick_start + tf * (tick_end - tick_start);
                    if tx >= kx - gap && tx <= kx + gap {
                        continue;
                    }
                    let on_active = tx <= kx - gap;
                    scene.nodes.push(SceneNode::Ellipse {
                        rect: Rect {
                            x: axis.x(rect, tx) - dot_r,
                            y: cy - dot_r,
                            w: dot_r * 2.0,
                            h: dot_r * 2.0,
                        },
                        brush: Brush::Solid(mul_c(if on_active { act_tick } else { inact_tick })),
                    });
                }
            }
            if thumb_slot_paint.is_none() {
                paint_slider_part(
                    scene,
                    Rect {
                        x: axis.x(rect, kx) - tw * 0.5,
                        y: cy - thumb_h * 0.5,
                        w: tw,
                        h: thumb_h,
                    },
                    &thumb_visuals,
                    visual_state,
                    mul_c(thumb_col),
                    [Px(tw * 0.5); 4],
                );
            }
        })
        .on_pointer_down({
            let oc = oc.clone();
            let track_rect = track_rect.clone();
            let drag_active = drag_active.clone();
            let active_pointer = active_pointer.clone();
            let en = is_enabled;
            move |pe: PointerEvent| {
                if !en || !matches!(pe.event, PointerEventKind::Down(PointerButton::Primary)) {
                    return;
                }
                if active_pointer.borrow().is_some() {
                    return;
                }
                *active_pointer.borrow_mut() = Some(pe.id);
                drag_active.set_neq(true);
                let r = *track_rect.borrow();
                (oc)(axis.value(axis_pointer_x(pe.position_in_window(), r, vertical), r));
                pe.consume();
            }
        })
        .on_pointer_move({
            let oc = oc.clone();
            let track_rect = track_rect.clone();
            let drag_active = drag_active.clone();
            let active_pointer = active_pointer.clone();
            let en = is_enabled;
            move |pe: PointerEvent| {
                if !en {
                    return;
                }
                if active_pointer.borrow().is_none_or(|id| id != pe.id) {
                    return;
                }
                if !*drag_active.get() {
                    return;
                }
                let r = *track_rect.borrow();
                (oc)(axis.value(axis_pointer_x(pe.position_in_window(), r, vertical), r));
                pe.consume();
            }
        })
        .on_pointer_up({
            let drag_active = drag_active.clone();
            let active_pointer = active_pointer.clone();
            let on_finished = config.on_value_change_finished.clone();
            move |pe: PointerEvent| {
                if !matches!(pe.event, PointerEventKind::Up(PointerButton::Primary)) {
                    return;
                }
                if active_pointer.borrow().is_none_or(|id| id != pe.id) {
                    return;
                }
                *active_pointer.borrow_mut() = None;
                let was = *drag_active.get();
                drag_active.set_neq(false);
                if was && let Some(ref cb) = on_finished {
                    (cb)();
                }
            }
        })
        .on_pointer_cancel({
            let drag_active = drag_active.clone();
            let active_pointer = active_pointer.clone();
            let on_finished = config.on_value_change_finished.clone();
            move |pe: PointerEvent| {
                if active_pointer.borrow().is_none_or(|id| id != pe.id) {
                    return;
                }
                *active_pointer.borrow_mut() = None;
                if *drag_active.get() {
                    drag_active.set_neq(false);
                    if let Some(ref cb) = on_finished {
                        (cb)();
                    }
                }
            }
        })
        .on_scroll({
            let oc = oc.clone();
            let en = is_enabled;
            let wheel_timer = wheel_timer.clone();
            let on_finished = config.on_value_change_finished.clone();
            move |d: Vec2| -> Vec2 {
                if !en {
                    return d;
                }
                let dir = if d.y < -0.5 {
                    1
                } else if d.y > 0.5 {
                    -1
                } else {
                    0
                };
                if dir == 0 {
                    return d;
                }
                let step_val = step.unwrap_or(1.0).max(1e-6);
                let new_val = snap_step(value + (dir as f32) * step_val, min, max, step);
                if (new_val - value).abs() > 1e-6 {
                    (oc)(new_val);
                    schedule_wheel_finish(&wheel_timer, on_finished.clone());
                    Vec2 { x: d.x, y: 0.0 }
                } else {
                    d
                }
            }
        })
        .on_key_event({
            let oc = oc.clone();
            let en = is_enabled;
            let on_finished = config.on_value_change_finished.clone();
            let key_changed = key_changed.clone();
            move |ke: KeyEvent| -> bool {
                let Some(new_val) = axis.key_value(&ke.key, value).filter(|_| en) else {
                    return false;
                };
                if ke.event_type == KeyEventType::Up {
                    if key_changed.replace(false)
                        && let Some(ref cb) = on_finished
                    {
                        (cb)();
                    }
                    return true;
                }
                if ke.event_type != KeyEventType::Down {
                    return false;
                }
                let changed = (new_val - value).abs() > 1e-6;
                if changed {
                    (oc)(new_val);
                }
                key_changed.set(if step.is_some() { true } else { changed });
                true
            }
        })
        .on_set_progress({
            let oc = oc.clone();
            let en = is_enabled;
            let finished = config.on_value_change_finished.clone();
            move |v: f32| {
                if !en {
                    return;
                }
                let snapped = snap_step(v, min, max, step);
                if (snapped - value).abs() > 1e-6 {
                    (oc)(snapped);
                    if let Some(f) = &finished {
                        f();
                    }
                }
            }
        })
        .then(config.modifier))
    .semantics(Semantics {
        role: Role::Slider,
        enabled: is_enabled,
        value: Some(format!("{value}")),
        progress: Some(ProgressRangeInfo {
            current: value,
            min,
            max,
            step,
        }),
        ..Default::default()
    });
    let mut children: Vec<View> = Vec::new();
    if let Some(info) = *last_info_for_slots.borrow() {
        // Slot geometry is in physical px; modifiers speak Dp.
        let place = |rect: Rect, view: View| -> View {
            Box(Modifier::new()
                .absolute()
                .inset(
                    Some(Px(rect.x - info.rect.x).to_dp()),
                    Some(Px(rect.y - info.rect.y).to_dp()),
                    None,
                    None,
                )
                .size(Px(rect.w).to_dp(), Px(rect.h).to_dp())
                .hit_passthrough())
            .child(view)
        };
        if let Some(track) = &track_slot {
            children.push(place(info.track_rect, track(info)));
        }
        if let Some(thumb) = &thumb_slot {
            children.push(place(info.thumb_rect, thumb(info)));
        }
    }
    slider.with_children(children)
}

/// M3 `VerticalSlider`: a slider whose track runs bottom-to-top.
///
/// `length` is the track length (Compose callers pass it through the modifier
/// height). The horizontal slider is rotated around its centre inside a
/// vertical footprint, so drag, keyboard and wheel handling stay shared.
pub fn VerticalSlider(
    value: f32,
    range: (f32, f32),
    step: Option<f32>,
    on_change: impl Fn(f32) + 'static,
    length: Dp,
    config: SliderConfig,
) -> View {
    let cross = config.thumb_height;
    let outer_mod = config.modifier.clone();
    let slider = slider_impl(
        value,
        range,
        step,
        on_change,
        SliderConfig {
            modifier: Modifier::new().width(length).height(cross),
            ..config
        },
        true,
    );
    Box(Modifier::new()
        .width(cross)
        .height(length)
        .then(outer_mod)
        .align_items(AlignItems::CENTER)
        .justify_content(JustifyContent::CENTER)
        .overflow(Overflow::Visible))
    .child(
        Box(Modifier::new()
            .width(length)
            .height(cross)
            .rotate(-std::f32::consts::FRAC_PI_2))
        .child(slider),
    )
}

pub fn RangeSlider(
    start: f32,
    end: f32,
    range: (f32, f32),
    step: Option<f32>,
    on_change: impl Fn(f32, f32) + 'static,
    config: SliderConfig,
) -> View {
    assert!(range.0 <= range.1, "Slider range start must be <= end");
    if let Some(s) = step {
        assert!(s > 0.0, "Slider step must be positive");
    }
    let id = *remember(|| SLIDER_COUNTER.fetch_add(1, Ordering::Relaxed));
    let track_rect = remember_state_with_key(format!("mrs_rect_{}", id), Rect::default);
    let drag_active = remember_mutable_with_key(format!("mrs_da_{}", id), || false);
    let active_thumb = remember_mutable_with_key(format!("mrs_at_{}", id), || false);
    let focused_thumb = remember_mutable_with_key(format!("mrs_ft_{}", id), || None::<bool>);
    let focus = remember(|| [FocusRequester::new(), FocusRequester::new()]);
    let active_pointer: Rc<RefCell<Option<PointerId>>> =
        remember_with_key(format!("mrs_ptr_{}", id), || RefCell::new(None));
    let key_changed: Rc<Cell<bool>> =
        remember_with_key(format!("mrs_key_{}", id), || Cell::new(false));
    let wheel_timer: Rc<RefCell<Option<repose_core::timer::TimerHandle>>> =
        remember_with_key(format!("mrs_wheel_timer_{}", id), || RefCell::new(None));

    let min = range.0;
    let max = range.1;
    let oc = Rc::new(on_change);
    let range_size = (max - min).max(1e-6);
    let start = if start.is_finite() { start } else { min };
    let end = if end.is_finite() { end } else { min };
    let t0 = ((start - min) / range_size).clamp(0.0, 1.0);
    let t1 = ((end - min) / range_size).clamp(0.0, 1.0);
    let is_enabled = config.enabled;

    let act_trk = if !is_enabled {
        config.disabled_active_track_color
    } else {
        config.active_track_color
    };
    let inact_trk = if !is_enabled {
        config.disabled_inactive_track_color
    } else {
        config.inactive_track_color
    };
    let act_tick = if !is_enabled {
        config.disabled_active_tick_color
    } else {
        config.active_tick_color
    };
    let inact_tick = if !is_enabled {
        config.disabled_inactive_tick_color
    } else {
        config.inactive_tick_color
    };
    let thumb_col = if !is_enabled {
        config.disabled_thumb_color
    } else {
        config.thumb_color
    };

    let tick_cache = remember_with_key(format!("ms_ticks_{}", id), || {
        RefCell::new((None, Rc::new(Vec::<f32>::new())))
    });
    let tick_frac = cached_slider_ticks(&tick_cache, min, max, step);

    let track_rect_p = track_rect.clone();
    let drag_active_p = drag_active.clone();
    let active_thumb_p = active_thumb.clone();
    let focused_thumb_p = focused_thumb.clone();

    let sl_source: Rc<MutableInteractionSource> = config
        .interaction_source
        .clone()
        .map(Rc::new)
        .unwrap_or_else(|| remember(MutableInteractionSource::new));
    let end_source: Rc<MutableInteractionSource> = config
        .end_interaction_source
        .clone()
        .map(Rc::new)
        .unwrap_or_else(|| remember(MutableInteractionSource::new));
    let visual_source = sl_source.source();
    let start_thumb_source = sl_source.clone();
    let end_thumb_source = end_source.clone();
    let track_height = config.track_height;
    let thumb_width = config.thumb_width;
    let thumb_height = config.thumb_height;
    let thumb_track_gap = config.thumb_track_gap;
    let resize_thumb_on_drag = config.resize_thumb_on_drag;
    let active_track_visuals = config.active_track_visuals.clone();
    let inactive_track_visuals = config.inactive_track_visuals.clone();
    let thumb_visuals = config.thumb_visuals.clone();
    let start_thumb_visuals = config.start_thumb_visuals.clone();
    let end_thumb_visuals = config.end_thumb_visuals.clone();
    // Compose's Slider track uses fillMaxWidth(), so the slider grows into
    // whatever horizontal space the parent gives it. Keep the 200dp floor.
    let mut host = Modifier::new()
        .min_width(thumb_width)
        .fill_max_width()
        .height(thumb_height.max(track_height))
        .interaction_source(&sl_source);
    if !is_enabled {
        host = host.enabled(false);
    }
    let axis = SliderAxis::new(min, max, step);
    host = host.focusable(false);
    let thumb = |is_end: bool| {
        let current = if is_end { end } else { start };
        let (lower, upper) = if is_end { (start, max) } else { (min, end) };
        let label = if is_end {
            MaterialString::SliderRangeEnd
        } else {
            MaterialString::SliderRangeStart
        };
        let focused = focused_thumb.clone();
        let active = active_thumb.clone();
        let oc = oc.clone();
        let finished = config.on_value_change_finished.clone();
        let thumb_source = if is_end {
            end_source.clone()
        } else {
            sl_source.clone()
        };
        Box(Modifier::new()
            .width(thumb_width)
            .interaction_source(&thumb_source)
            .fill_max_height()
            .enabled(is_enabled)
            .focusable(is_enabled)
            .focus_requester(focus[is_end as usize].clone())
            .on_focus_changed(move |has_focus| {
                if has_focus {
                    active.set_neq(is_end);
                    focused.set_neq(Some(is_end));
                } else if *focused.get() == Some(is_end) {
                    focused.set_neq(None);
                }
            })
            .on_set_progress(move |value| {
                let value = snap_step(value, min, max, step).clamp(lower, upper);
                if is_enabled && value != current {
                    if is_end {
                        oc(start, value)
                    } else {
                        oc(value, end)
                    }
                    if let Some(cb) = &finished {
                        cb();
                    }
                }
            })
            .semantics(Semantics {
                role: Role::Slider,
                label: Some(l10n::get(label)),
                enabled: is_enabled,
                value: Some(format!("{current}")),
                progress: Some(ProgressRangeInfo {
                    current,
                    min: lower,
                    max: upper,
                    step,
                }),
                ..Default::default()
            }))
    };
    let thumb_semantics = repose_ui::Row(Modifier::new().fill_max_width().fill_max_height())
        .with_children(vec![
            Box(Modifier::new().flex_grow(t0.max(0.0)).fill_max_height()),
            thumb(false),
            Box(Modifier::new()
                .flex_grow((t1 - t0).max(0.0))
                .fill_max_height()),
            thumb(true),
            Box(Modifier::new()
                .flex_grow((1.0 - t1).max(0.0))
                .fill_max_height()),
        ]);

    Box(host
        .painter(move |scene: &mut Scene, rect: Rect, alpha: f32| {
            let mul_c = |c: Color| {
                Color(
                    c.0,
                    c.1,
                    c.2,
                    ((c.3 as f32) * alpha).clamp(0.0, 255.0) as u8,
                )
            };
            let da = *drag_active_p.get();
            let visual_state = ControlVisualState {
                alpha,
                enabled: is_enabled,
                hovered: visual_source.collect_is_hovered(),
                pressed: visual_source.collect_is_pressed(),
                dragged: da,
                focused: visual_source.collect_is_focused(),
            };
            let track_h = track_height.to_px().0.max(0.0);
            let thumb_w = thumb_width.to_px().0.max(0.5);
            let thumb_h = thumb_height.to_px().0.max(0.0);
            let dot_r = Dp(2.0).to_px().0;
            let corner = track_h * 0.5;
            let gap = thumb_w * 0.5 + thumb_track_gap.to_px().0.max(0.0);
            let pad = thumb_w * 0.5;
            let track_x = rect.x + pad;
            let track_w = (rect.w - thumb_w).max(0.0);
            let cy = rect.y + rect.h * 0.5;

            let thumb_pos = |tf: f32, fracs: &[f32]| {
                if step.is_some() && !fracs.is_empty() {
                    let is_first = (tf - fracs[0]).abs() < 1e-6;
                    let is_last = (tf - fracs[fracs.len() - 1]).abs() < 1e-6;
                    if is_first || is_last {
                        track_x + tf * track_w
                    } else {
                        track_x + (track_w - track_h) * tf + corner
                    }
                } else {
                    track_x + tf * track_w
                }
            };
            let k0 = thumb_pos(t0, &tick_frac);
            let k1 = thumb_pos(t1, &tick_frac);
            let active_l = k0.min(k1);
            let active_r = k0.max(k1);

            *track_rect_p.borrow_mut() = Rect {
                x: track_x,
                y: rect.y,
                w: track_w,
                h: rect.h,
            };

            let linactive_w = (active_l - gap - track_x).max(0.0);
            if linactive_w > corner {
                paint_slider_part(
                    scene,
                    Rect {
                        x: axis.left(rect, track_x, linactive_w),
                        y: cy - track_h * 0.5,
                        w: linactive_w,
                        h: track_h,
                    },
                    &inactive_track_visuals,
                    visual_state,
                    mul_c(inact_trk),
                    axis.corners(corner, dot_r),
                );
                let sx0 = track_x + corner;
                scene.nodes.push(SceneNode::Ellipse {
                    rect: Rect {
                        x: axis.x(rect, sx0) - dot_r,
                        y: cy - dot_r,
                        w: dot_r * 2.0,
                        h: dot_r * 2.0,
                    },
                    brush: Brush::Solid(mul_c(act_trk)),
                });
            }
            let rinactive_x = (active_r + gap).min(track_x + track_w);
            let rinactive_w = (track_x + track_w - rinactive_x).max(0.0);
            if rinactive_w > corner {
                paint_slider_part(
                    scene,
                    Rect {
                        x: axis.left(rect, rinactive_x, rinactive_w),
                        y: cy - track_h * 0.5,
                        w: rinactive_w,
                        h: track_h,
                    },
                    &inactive_track_visuals,
                    visual_state,
                    mul_c(inact_trk),
                    axis.corners(dot_r, corner),
                );
                let sx = track_x + track_w - corner;
                scene.nodes.push(SceneNode::Ellipse {
                    rect: Rect {
                        x: axis.x(rect, sx) - dot_r,
                        y: cy - dot_r,
                        w: dot_r * 2.0,
                        h: dot_r * 2.0,
                    },
                    brush: Brush::Solid(mul_c(act_trk)),
                });
            }
            let active_w = (active_r - gap - (active_l + gap)).max(0.0);
            if active_w > dot_r {
                paint_slider_part(
                    scene,
                    Rect {
                        x: axis.left(rect, active_l + gap, active_w),
                        y: cy - track_h * 0.5,
                        w: active_w,
                        h: track_h,
                    },
                    &active_track_visuals,
                    visual_state,
                    mul_c(act_trk),
                    [Px(dot_r); 4],
                );
            }
            let tick_start = track_x + corner;
            let tick_end = track_x + track_w - corner;
            for i in 1..tick_frac.len().saturating_sub(1) {
                let tf = tick_frac[i];
                let tx = tick_start + tf * (tick_end - tick_start);
                let in_lgap = tx >= active_l - gap && tx <= active_l + gap;
                let in_rgap = tx >= active_r - gap && tx <= active_r + gap;
                if in_lgap || in_rgap {
                    continue;
                }
                let on_active = tx >= active_l + gap && tx <= active_r - gap;
                scene.nodes.push(SceneNode::Ellipse {
                    rect: Rect {
                        x: axis.x(rect, tx) - dot_r,
                        y: cy - dot_r,
                        w: dot_r * 2.0,
                        h: dot_r * 2.0,
                    },
                    brush: Brush::Solid(mul_c(if on_active { act_tick } else { inact_tick })),
                });
            }
            let at = *active_thumb_p.get();
            let thumbs = [k0, k1];
            for (idx, &kx) in thumbs.iter().enumerate() {
                let is_active = da && (if idx == 0 { !at } else { at });
                let is_focused_thumb = *focused_thumb_p.get() == Some(idx == 1);
                let tw = if resize_thumb_on_drag && is_active {
                    thumb_w * 0.5
                } else {
                    thumb_w
                };
                // Each thumb reports its own source's press and hover state.
                let thumb_source = if idx == 0 {
                    start_thumb_source.source()
                } else {
                    end_thumb_source.source()
                };
                let thumb_state = ControlVisualState {
                    focused: is_focused_thumb,
                    hovered: thumb_source.collect_is_hovered(),
                    pressed: is_active && thumb_source.collect_is_pressed(),
                    dragged: is_active,
                    ..visual_state
                };
                paint_slider_part(
                    scene,
                    Rect {
                        x: axis.x(rect, kx) - tw * 0.5,
                        y: cy - thumb_h * 0.5,
                        w: tw,
                        h: thumb_h,
                    },
                    match idx {
                        0 => start_thumb_visuals.as_ref().unwrap_or(&thumb_visuals),
                        _ => end_thumb_visuals.as_ref().unwrap_or(&thumb_visuals),
                    },
                    thumb_state,
                    mul_c(thumb_col),
                    [Px(tw * 0.5); 4],
                );
            }
        })
        .on_pointer_down({
            let oc = oc.clone();
            let track_rect = track_rect.clone();
            let drag_active = drag_active.clone();
            let active_thumb = active_thumb.clone();
            let active_pointer = active_pointer.clone();
            let en = is_enabled;
            move |pe: PointerEvent| {
                if !en || !matches!(pe.event, PointerEventKind::Down(PointerButton::Primary)) {
                    return;
                }
                if active_pointer.borrow().is_some() {
                    return;
                }
                *active_pointer.borrow_mut() = Some(pe.id);
                drag_active.set_neq(true);
                let r = *track_rect.borrow();
                let v = axis.value(pe.position_in_window().x, r);
                let use_end = (v - end).abs() < (v - start).abs() || (start == end && v >= end);
                active_thumb.set_neq(use_end);
                focus[use_end as usize].request_focus();
                let (a, b) = if use_end {
                    (start, v.max(start))
                } else {
                    (v.min(end), end)
                };
                (oc)(a, b);
                pe.consume();
            }
        })
        .on_pointer_move({
            let oc = oc.clone();
            let track_rect = track_rect.clone();
            let drag_active = drag_active.clone();
            let active_thumb = active_thumb.clone();
            let active_pointer = active_pointer.clone();
            let en = is_enabled;
            move |pe: PointerEvent| {
                if !en {
                    return;
                }
                if active_pointer.borrow().is_none_or(|id| id != pe.id) {
                    return;
                }
                if !*drag_active.get() {
                    return;
                }
                let r = *track_rect.borrow();
                let v = axis.value(pe.position_in_window().x, r);
                let use_end = *active_thumb.get();
                let (a, b) = if use_end {
                    (start, v.max(start))
                } else {
                    (v.min(end), end)
                };
                (oc)(a, b);
                pe.consume();
            }
        })
        .on_pointer_up({
            let drag_active = drag_active.clone();
            let active_thumb = active_thumb.clone();
            let active_pointer = active_pointer.clone();
            let on_finished = config.on_value_change_finished.clone();
            move |pe: PointerEvent| {
                if !matches!(pe.event, PointerEventKind::Up(PointerButton::Primary)) {
                    return;
                }
                if active_pointer.borrow().is_none_or(|id| id != pe.id) {
                    return;
                }
                *active_pointer.borrow_mut() = None;
                let was = *drag_active.get();
                drag_active.set_neq(false);
                active_thumb.set_neq(false);
                if was && let Some(ref cb) = on_finished {
                    (cb)();
                }
            }
        })
        .on_pointer_cancel({
            let drag_active = drag_active.clone();
            let active_thumb = active_thumb.clone();
            let active_pointer = active_pointer.clone();
            let on_finished = config.on_value_change_finished.clone();
            move |pe: PointerEvent| {
                if active_pointer.borrow().is_none_or(|id| id != pe.id) {
                    return;
                }
                *active_pointer.borrow_mut() = None;
                if *drag_active.get() {
                    drag_active.set_neq(false);
                    active_thumb.set_neq(false);
                    if let Some(ref cb) = on_finished {
                        (cb)();
                    }
                }
            }
        })
        .on_scroll({
            let oc = oc.clone();
            let active_thumb = active_thumb.clone();
            let en = is_enabled;
            let wheel_timer = wheel_timer.clone();
            let on_finished = config.on_value_change_finished.clone();
            move |d: Vec2| -> Vec2 {
                if !en {
                    return d;
                }
                let dir = if d.y < -0.5 {
                    1
                } else if d.y > 0.5 {
                    -1
                } else {
                    0
                };
                if dir == 0 {
                    return d;
                }
                let step_val = step.unwrap_or(1.0).max(1e-6);
                let use_end = *active_thumb.get();
                let (mut a, mut b) = (start, end);
                if use_end {
                    b = snap_step(end + (dir as f32) * step_val, min, max, step).max(a);
                } else {
                    a = snap_step(start + (dir as f32) * step_val, min, max, step).min(b);
                }
                if (a - start).abs() > 1e-6 || (b - end).abs() > 1e-6 {
                    (oc)(a, b);
                    schedule_wheel_finish(&wheel_timer, on_finished.clone());
                    Vec2 { x: d.x, y: 0.0 }
                } else {
                    d
                }
            }
        })
        .on_key_event({
            let oc = oc.clone();
            let focused_thumb = focused_thumb.clone();
            let en = is_enabled;
            let on_finished = config.on_value_change_finished.clone();
            let key_changed = key_changed.clone();
            move |ke: KeyEvent| -> bool {
                let Some(use_end) = *focused_thumb.get() else {
                    return false;
                };
                let current = if use_end { end } else { start };
                let Some(next) = axis.key_value(&ke.key, current).filter(|_| en) else {
                    return false;
                };
                if ke.event_type == KeyEventType::Up {
                    if key_changed.replace(false)
                        && let Some(ref cb) = on_finished
                    {
                        (cb)();
                    }
                    return true;
                }
                if ke.event_type != KeyEventType::Down {
                    return false;
                }
                let (a, b) = if use_end {
                    (start, next.max(start))
                } else {
                    (next.min(end), end)
                };
                let changed = (a - start).abs() > 1e-6 || (b - end).abs() > 1e-6;
                if changed {
                    (oc)(a, b);
                }
                key_changed.set(if step.is_some() { true } else { changed });
                true
            }
        })
        .then(config.modifier))
    .child(thumb_semantics)
    .semantics(Semantics::new(Role::Container).with_traversal_group())
}

#[cfg(test)]
mod tests {
    use super::slider_tick_fractions;
    use super::*;
    use repose_ui::Interactions;
    use repose_ui::layout::LayoutEngine;
    use std::collections::HashMap;

    #[test]
    fn thumb_slot_follows_the_thumb() {
        use repose_ui_test::UiTest;

        let marker = Color::from_rgb(0, 255, 0);
        let slot_x = |value: f32| {
            let ui = UiTest::new((300, 60), move || {
                Column(Modifier::new().width(Dp(300.0))).child(Slider(
                    value,
                    (0.0, 1.0),
                    None,
                    |_| {},
                    SliderConfig {
                        thumb: Some(Rc::new(move |_info| {
                            Box(Modifier::new().size(Dp(12.0), Dp(12.0)).background(marker))
                        })),
                        ..Default::default()
                    },
                ))
            });
            ui.advance_frames(3);
            let rect = ui
                .frame()
                .scene
                .nodes
                .iter()
                .find_map(|node| match node {
                    SceneNode::Rect {
                        rect,
                        brush: Brush::Solid(color),
                        ..
                    } if *color == marker => Some(*rect),
                    _ => None,
                })
                .expect("thumb slot painted");
            rect.x + rect.w * 0.5
        };
        assert!(slot_x(0.0) < 30.0, "slot at the start: {}", slot_x(0.0));
        assert!(
            (slot_x(0.5) - 150.0).abs() < 12.0,
            "slot in the middle: {}",
            slot_x(0.5)
        );
        assert!(slot_x(1.0) > 270.0, "slot at the end: {}", slot_x(1.0));
    }

    #[test]
    fn thumb_slot_keeps_its_geometry_at_higher_density() {
        use repose_ui_test::UiTest;
        use std::cell::Cell;

        let marker = Color::from_rgb(0, 255, 0);
        let expected = Rc::new(Cell::new(0.0f32));
        let record = expected.clone();
        let ui = UiTest::new_with_scale((600, 120), 2.0, move || {
            Slider(
                0.5,
                (0.0, 1.0),
                None,
                |_| {},
                SliderConfig {
                    thumb: Some(Rc::new({
                        let record = record.clone();
                        move |info: SliderPaintInfo| {
                            record.set(info.thumb_rect.x + info.thumb_rect.w * 0.5);
                            Box(Modifier::new().size(Dp(12.0), Dp(12.0)).background(marker))
                        }
                    })),
                    ..Default::default()
                },
            )
        });
        ui.advance_frames(3);
        let rect = ui
            .frame()
            .scene
            .nodes
            .iter()
            .find_map(|node| match node {
                SceneNode::Rect {
                    rect,
                    brush: Brush::Solid(color),
                    ..
                } if *color == marker => Some(*rect),
                _ => None,
            })
            .expect("thumb slot painted");
        let painted = rect.x + rect.w * 0.5;
        assert!(
            (painted - expected.get()).abs() < 1.5,
            "slot painted at {painted}px, thumb is at {}px",
            expected.get()
        );
    }

    #[test]
    fn ticks_include_every_step() {
        let ticks = slider_tick_fractions(0.0, 1.0, Some(0.01));
        assert_eq!(ticks.len(), 101);
        assert_eq!(ticks.first(), Some(&0.0));
        assert_eq!(ticks.last(), Some(&1.0));
        for pair in ticks.windows(2) {
            let interval = (pair[1] - pair[0]) * 100.0;
            assert!((interval - interval.round()).abs() < 1e-4);
        }
    }

    #[test]
    fn uncapped_ticks_include_every_step() {
        let ticks = slider_tick_fractions(0.0, 1.0, Some(0.1));
        assert_eq!(ticks.len(), 11);
        assert_eq!(ticks[3], 0.3);
    }
}
