use std::cell::{Cell, RefCell};
use std::rc::Rc;

use web_time::Instant;

use crate::input::ScrollSource;
use crate::nested_scroll::{NestedScrollConnection, NestedScrollSource};
use crate::{ControlVisualSet, Dp, Signal, Vec2, request_frame, signal};

thread_local! {
    static TOUCH_GESTURE_ACTIVE: Cell<bool> = const { Cell::new(false) };
    static TOUCH_GESTURE_GENERATION: Cell<u64> = const { Cell::new(0) };
    static SCROLL_SOURCE: Cell<Option<ScrollSource>> = const { Cell::new(None) };
}

pub fn scroll_source() -> Option<ScrollSource> {
    SCROLL_SOURCE.with(Cell::get)
}

pub fn scroll_handler(
    handler: impl Fn(Vec2, ScrollSource) -> Vec2 + 'static,
) -> Rc<dyn Fn(Vec2, ScrollSource) -> Vec2> {
    struct Restore(Option<ScrollSource>);
    impl Drop for Restore {
        fn drop(&mut self) {
            SCROLL_SOURCE.with(|slot| slot.set(self.0));
        }
    }
    Rc::new(move |delta, source| {
        let _restore = Restore(SCROLL_SOURCE.with(|slot| slot.replace(Some(source))));
        handler(delta, source)
    })
}

pub fn set_touch_gesture_active(active: bool) {
    TOUCH_GESTURE_ACTIVE.with(|slot| slot.set(active));
}

pub fn cancel_flings() {
    TOUCH_GESTURE_GENERATION.with(|slot| slot.set(slot.get().wrapping_add(1)));
}

pub fn touch_gesture_active() -> bool {
    TOUCH_GESTURE_ACTIVE.with(Cell::get)
}

fn touch_gesture_generation() -> u64 {
    TOUCH_GESTURE_GENERATION.with(Cell::get)
}

/// Axis (or axes) a scroll modifier operates on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollAxis {
    Vertical,
    Horizontal,
    Both,
}

impl ScrollAxis {
    pub fn project(self, delta: Vec2) -> Vec2 {
        match self {
            Self::Vertical => Vec2 { x: 0.0, y: delta.y },
            Self::Horizontal => Vec2 { x: delta.x, y: 0.0 },
            Self::Both => delta,
        }
    }

    pub fn is_reversed(self, reverse_layout: bool) -> bool {
        reverse_layout
            ^ (self == Self::Horizontal
                && crate::locals::text_direction() == crate::TextDirection::Rtl)
    }

    pub fn sign(self, reverse_layout: bool) -> f32 {
        if self.is_reversed(reverse_layout) {
            -1.0
        } else {
            1.0
        }
    }
}

// Holds all callbacks that the layout engine needs from a scroll state.
// Stored in `Modifier.scroll`.

#[derive(Clone, Debug, PartialEq)]
pub struct ScrollbarStyle {
    pub thickness: Dp,
    pub track_inset: Dp,
    /// Cross-axis inset of the track (M3 `crossAxisTrackInset`, default 0).
    /// The vertical bar sits this far from the end edge; the horizontal bar
    /// this far from the bottom edge.
    pub track_cross_inset: Dp,
    pub min_thumb_length: Dp,
    /// Maximum thumb length as a fraction of the track (M3
    /// `thumbMaxLengthFraction`, default 0.9).
    pub thumb_max_length_fraction: f32,
    pub fixed_thumb_length: Option<Dp>,
    pub radius: Option<Dp>,
    pub track_visuals: ControlVisualSet,
    pub thumb_visuals: ControlVisualSet,
    /// M3 `isFadeEnabled`: the bar shows while scrolling (or while hovered /
    /// pressed) and fades out after `fade_delay_ms`. When false the bar is
    /// always fully visible.
    pub fade_enabled: bool,
    /// M3 `fadeDelayMillis`: idle time before the fade starts.
    pub fade_delay_ms: u64,
    /// M3 `fadeDurationMillis`: length of the fade animation.
    pub fade_duration_ms: u64,
}

impl Default for ScrollbarStyle {
    fn default() -> Self {
        Self {
            thickness: Dp(4.0),
            track_inset: Dp(2.0),
            track_cross_inset: Dp(0.0),
            min_thumb_length: Dp(24.0),
            thumb_max_length_fraction: 0.9,
            fixed_thumb_length: None,
            radius: None,
            track_visuals: ControlVisualSet::default(),
            thumb_visuals: ControlVisualSet::default(),
            fade_enabled: true,
            fade_delay_ms: 400,
            fade_duration_ms: 250,
        }
    }
}

impl ScrollbarStyle {
    pub fn with_thickness(mut self, thickness: Dp) -> Self {
        self.thickness = thickness;
        self
    }

    pub fn with_track_inset(mut self, track_inset: Dp) -> Self {
        self.track_inset = track_inset;
        self
    }

    pub fn with_track_cross_inset(mut self, track_cross_inset: Dp) -> Self {
        self.track_cross_inset = track_cross_inset;
        self
    }

    pub fn with_thumb_max_length_fraction(mut self, fraction: f32) -> Self {
        self.thumb_max_length_fraction = fraction;
        self
    }

    pub fn with_fade_enabled(mut self, fade_enabled: bool) -> Self {
        self.fade_enabled = fade_enabled;
        self
    }

    pub fn with_fade_delay_ms(mut self, fade_delay_ms: u64) -> Self {
        self.fade_delay_ms = fade_delay_ms;
        self
    }

    pub fn with_fade_duration_ms(mut self, fade_duration_ms: u64) -> Self {
        self.fade_duration_ms = fade_duration_ms;
        self
    }

    pub fn with_min_thumb_length(mut self, min_thumb_length: Dp) -> Self {
        self.min_thumb_length = min_thumb_length;
        self
    }

    pub fn with_fixed_thumb_length(mut self, length: Option<Dp>) -> Self {
        self.fixed_thumb_length = length;
        self
    }

    pub fn with_radius(mut self, radius: Option<Dp>) -> Self {
        self.radius = radius;
        self
    }

    pub fn with_track_visuals(mut self, visuals: ControlVisualSet) -> Self {
        self.track_visuals = visuals;
        self
    }

    pub fn with_thumb_visuals(mut self, visuals: ControlVisualSet) -> Self {
        self.thumb_visuals = visuals;
        self
    }
}

/// Callbacks for a single-axis (vertical or horizontal) scroll container.
#[derive(Clone, Default)]
pub struct ScrollAxisBinding {
    pub on_scroll: Option<Rc<dyn Fn(Vec2) -> Vec2>>,
    pub on_scroll_stopped: Option<Rc<dyn Fn(Vec2)>>,
    /// Source-aware scroll handler. Takes precedence over `on_scroll` in the
    /// input pipeline; wheel deltas intentionally do not seed a fling.
    pub on_scroll_with_source: Option<Rc<dyn Fn(Vec2, ScrollSource) -> Vec2>>,
    /// Set viewport size along the scroll axis (height for V, width for H).
    pub set_viewport_main: Option<Rc<dyn Fn(f32)>>,
    /// Current viewport size along the scroll axis as last reported by
    /// paint (the padding box, not the border box).
    pub get_viewport_main: Option<Rc<dyn Fn() -> f32>>,
    /// Set content size along the scroll axis.
    pub set_content_main: Option<Rc<dyn Fn(f32)>>,
    pub get_offset_main: Option<Rc<dyn Fn() -> f32>>,
    pub set_offset_main: Option<Rc<dyn Fn(f32)>>,
    /// Reverse layout (Compose `reverseLayout`): offset 0 sits at the end of
    /// the track and the thumb mapping runs backwards.
    pub reversed: bool,
    pub show_scrollbar: bool,
    pub tick: Option<Rc<dyn Fn()>>,
    pub set_nested_scroll_parent: Option<Rc<dyn Fn(Option<NestedScrollConnection>)>>,
}

impl std::fmt::Debug for ScrollAxisBinding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScrollAxisBinding")
            .field("has_on_scroll", &self.on_scroll.is_some())
            .field(
                "has_on_scroll_with_source",
                &self.on_scroll_with_source.is_some(),
            )
            .field("set_viewport_main", &self.set_viewport_main.is_some())
            .field("get_viewport_main", &self.get_viewport_main.is_some())
            .field("set_content_main", &self.set_content_main.is_some())
            .field("get_offset_main", &self.get_offset_main.is_some())
            .field("set_offset_main", &self.set_offset_main.is_some())
            .field("show_scrollbar", &self.show_scrollbar)
            .field("tick", &self.tick.is_some())
            .field(
                "set_nested_scroll_parent",
                &self.set_nested_scroll_parent.is_some(),
            )
            .finish()
    }
}

/// Callbacks for a 2D (both-axis) scroll container.
#[derive(Clone, Default)]
pub struct ScrollBothBinding {
    pub on_scroll: Option<Rc<dyn Fn(Vec2) -> Vec2>>,
    pub on_scroll_stopped: Option<Rc<dyn Fn(Vec2)>>,
    /// Source-aware scroll handler; see `ScrollAxisBinding::on_scroll_with_source`.
    pub on_scroll_with_source: Option<Rc<dyn Fn(Vec2, ScrollSource) -> Vec2>>,
    pub set_viewport_width: Option<Rc<dyn Fn(f32)>>,
    pub set_viewport_height: Option<Rc<dyn Fn(f32)>>,
    pub get_viewport_width: Option<Rc<dyn Fn() -> f32>>,
    pub get_viewport_height: Option<Rc<dyn Fn() -> f32>>,
    pub set_content_width: Option<Rc<dyn Fn(f32)>>,
    pub set_content_height: Option<Rc<dyn Fn(f32)>>,
    pub get_offset_xy: Option<Rc<dyn Fn() -> (f32, f32)>>,
    pub set_offset_xy: Option<Rc<dyn Fn(f32, f32)>>,
    /// Per-axis reverse layout; see `ScrollAxisBinding::reversed`.
    pub reversed_x: bool,
    pub reversed_y: bool,
    pub show_scrollbar: bool,
    pub tick: Option<Rc<dyn Fn()>>,
    pub set_nested_scroll_parent: Option<Rc<dyn Fn(Option<NestedScrollConnection>)>>,
}

impl std::fmt::Debug for ScrollBothBinding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScrollBothBinding")
            .field("has_on_scroll", &self.on_scroll.is_some())
            .field(
                "has_on_scroll_with_source",
                &self.on_scroll_with_source.is_some(),
            )
            .field("set_viewport_width", &self.set_viewport_width.is_some())
            .field("set_viewport_height", &self.set_viewport_height.is_some())
            .field("get_viewport_width", &self.get_viewport_width.is_some())
            .field("get_viewport_height", &self.get_viewport_height.is_some())
            .field("set_content_width", &self.set_content_width.is_some())
            .field("set_content_height", &self.set_content_height.is_some())
            .field("get_offset_xy", &self.get_offset_xy.is_some())
            .field("set_offset_xy", &self.set_offset_xy.is_some())
            .field("show_scrollbar", &self.show_scrollbar)
            .field("tick", &self.tick.is_some())
            .field(
                "set_nested_scroll_parent",
                &self.set_nested_scroll_parent.is_some(),
            )
            .finish()
    }
}

#[derive(Clone, Debug)]
pub enum ScrollBinding {
    Vertical(ScrollAxisBinding),
    Horizontal(ScrollAxisBinding),
    Both(ScrollBothBinding),
}

impl ScrollBinding {
    pub fn on_scroll_stopped(&self) -> Option<Rc<dyn Fn(Vec2)>> {
        match self {
            Self::Vertical(b) | Self::Horizontal(b) => b.on_scroll_stopped.clone(),
            Self::Both(b) => b.on_scroll_stopped.clone(),
        }
    }

    pub fn axis(&self) -> ScrollAxis {
        match self {
            ScrollBinding::Vertical(_) => ScrollAxis::Vertical,
            ScrollBinding::Horizontal(_) => ScrollAxis::Horizontal,
            ScrollBinding::Both(_) => ScrollAxis::Both,
        }
    }
}

const OVERSHOOT_DECAY_PER_60HZ: f32 = 0.78;

const MAX_SCROLL_VELOCITY: f32 = 8000.0;

fn bounded_velocity(velocity: f32) -> f32 {
    velocity.clamp(-MAX_SCROLL_VELOCITY, MAX_SCROLL_VELOCITY)
}

/// Per-60Hz-frame velocity decay at low speed. Higher stops the fling sooner.
pub const SCROLL_DECAY_PER_60HZ: f32 = 0.85;
/// Fling is abandoned once speed falls below this (px/s).
pub const SCROLL_STOP_VELOCITY: f32 = 15.0;
/// A gesture must exceed this speed (px/s) to leave a fling behind.
pub const SCROLL_FLING_ACTIVATE_VELOCITY: f32 = 50.0;
/// How recently the finger must have moved for its velocity to seed a fling.
/// Compose's `VelocityTracker` computes from samples inside a 100ms horizon,
/// so a short pause before lifting still coasts. A tighter cutoff drops the
/// fling on any dropped frame on a busy screen.
pub const SCROLL_RELEASE_VELOCITY_HORIZON_MS: u128 = 100;
/// Rubber-band asymptote: overscroll never stretches past this many px.
pub const SCROLL_OVERSROLL_BAND_MAX: f32 = 150.0;

/// Clamp a scroll offset into `[0, max]` with NaN/inf sanitization.
/// `f32::clamp` propagates NaN, so one bad write would poison the offset
/// signal permanently (every later frame reads NaN). Central helper so all
/// `set_offset`/`scroll_immediate` paths stay sanitized long-term.
fn clamp_offset(off: f32, max: f32) -> f32 {
    let max = if max.is_finite() { max.max(0.0) } else { 0.0 };
    if off.is_finite() {
        off.clamp(0.0, max)
    } else {
        0.0
    }
}

/// Android `Scroller` fling spline (via Compose's `AndroidFlingSpline`):
/// position/velocity coefficients sampled from the tension spline crossed
/// at (0.35, 1). Ported so fling travel/duration match Compose exactly.
const FLING_INFLECTION: f64 = 0.35;
const FLING_START_TENSION: f64 = 0.5;
const FLING_END_TENSION: f64 = 1.0;
const FLING_NB_SAMPLES: usize = 100;
/// `ViewConfiguration.getScrollFriction()`; every Compose platform uses it.
const FLING_FRICTION: f64 = 0.015;
fn fling_deceleration_rate() -> f64 {
    0.78f64.ln() / 0.9f64.ln()
}

fn fling_spline_tables() -> &'static (Vec<f32>, Vec<f32>) {
    static TABLES: std::sync::OnceLock<(Vec<f32>, Vec<f32>)> = std::sync::OnceLock::new();
    TABLES.get_or_init(|| {
        let mut positions = vec![0.0f32; FLING_NB_SAMPLES + 1];
        let mut times = vec![0.0f32; FLING_NB_SAMPLES + 1];
        let p1 = FLING_START_TENSION * FLING_INFLECTION;
        let p2 = 1.0 - FLING_END_TENSION * (1.0 - FLING_INFLECTION);
        let mut x_min = 0.0f64;
        let mut y_min = 0.0f64;
        for i in 0..FLING_NB_SAMPLES {
            let alpha = i as f64 / FLING_NB_SAMPLES as f64;
            let mut x_max = 1.0f64;
            let mut x = 0.0f64;
            let mut coef = 0.0f64;
            loop {
                x = x_min + (x_max - x_min) / 2.0;
                coef = 3.0 * x * (1.0 - x);
                let tx = coef * ((1.0 - x) * p1 + x * p2) + x * x * x;
                if (tx - alpha).abs() < 1e-5 {
                    break;
                }
                if tx > alpha {
                    x_max = x;
                } else {
                    x_min = x;
                }
            }
            positions[i] = (coef * ((1.0 - x) * FLING_START_TENSION + x) + x * x * x) as f32;
            let mut y_max = 1.0f64;
            let mut y = 0.0f64;
            let mut dy = 0.0f64;
            loop {
                y = y_min + (y_max - y_min) / 2.0;
                coef = 3.0 * y * (1.0 - y);
                dy = coef * ((1.0 - y) * FLING_START_TENSION + y) + y * y * y;
                if (dy - alpha).abs() < 1e-5 {
                    break;
                }
                if dy > alpha {
                    y_max = y;
                } else {
                    y_min = y;
                }
            }
            times[i] = (coef * ((1.0 - y) * p2 + y) + y * y * y) as f32;
            if dy > alpha {
                y_max = y;
            } else {
                y_min = y;
            }
        }
        positions[FLING_NB_SAMPLES] = 1.0;
        times[FLING_NB_SAMPLES] = 1.0;
        (positions, times)
    })
}

/// `(distance_coefficient, velocity_coefficient)` at fling progress `t` in
/// `[0, 1]`, matching `AndroidFlingSpline.flingPosition`.
fn fling_spline_position(t: f32) -> (f32, f32) {
    let (positions, _) = fling_spline_tables();
    let clamped = t.clamp(0.0, 1.0);
    let index = (FLING_NB_SAMPLES as f32 * clamped) as usize;
    if index >= FLING_NB_SAMPLES {
        return (1.0, 0.0);
    }
    let t_inf = index as f32 / FLING_NB_SAMPLES as f32;
    let t_sup = (index + 1) as f32 / FLING_NB_SAMPLES as f32;
    let d_inf = positions[index];
    let d_sup = positions[index + 1];
    let velocity_coefficient = (d_sup - d_inf) / (t_sup - t_inf);
    let distance_coefficient = d_inf + (clamped - t_inf) * velocity_coefficient;
    (distance_coefficient, velocity_coefficient)
}

/// Fling (signed distance, duration ns) for a velocity. Compose port.
pub(crate) fn fling_params(velocity: f32, density: f32) -> (f32, u64) {
    if velocity == 0.0 || !velocity.is_finite() {
        return (0.0, 0);
    }
    // magicPhysicalCoefficient = G * (in/m) * density * 160 * 0.84
    let magic = 9.80665f64 * 39.37 * density as f64 * 160.0 * 0.84;
    let coeff = FLING_FRICTION * magic;
    let l = (FLING_INFLECTION * velocity.abs() as f64 / coeff).ln();
    let rate = fling_deceleration_rate();
    let decel_minus_one = rate - 1.0;
    let distance = (coeff * (rate / decel_minus_one * l).exp()) as f32 * velocity.signum();
    let duration_ns = (1_000_000_000f64 * (l / decel_minus_one).exp()) as u64;
    (distance, duration_ns)
}

/// Asymptotic rubber band: never reaches `max`, so pulling harder always
/// moves a little more without ever running away.
pub fn rubber_band(amount: f32, max: f32) -> f32 {
    let abs_val = amount.abs();
    if abs_val <= 0.0 {
        return 0.0;
    }
    (1.0 - 1.0 / (1.0 + abs_val / max)) * max * amount.signum()
}

/// Scroll delta that brings `target` inside `viewport` on the given axes.
///
/// The returned `Vec2` is in the same coordinate space as the rects (physical
/// pixels) and has the sign expected by `on_scroll`: a positive `y` moves
/// content up, revealing targets below the viewport. Each axis contributes
/// only when the target is actually outside the viewport on that axis, so a
/// vertical-only scroller simply ignores the `x` component.
pub fn scroll_delta_to_reveal(
    target: crate::Rect,
    viewport: crate::Rect,
    axis: ScrollAxis,
) -> Vec2 {
    let mut delta = Vec2::ZERO;
    if matches!(axis, ScrollAxis::Horizontal | ScrollAxis::Both) {
        let target_right = target.x + target.w;
        let viewport_right = viewport.x + viewport.w;
        delta.x = if target_right > viewport_right {
            (target_right - viewport_right).min((target.x - viewport.x).max(0.0))
        } else if target.x < viewport.x {
            (target.x - viewport.x).max(-(viewport_right - target_right).max(0.0))
        } else {
            0.0
        };
    }
    if matches!(axis, ScrollAxis::Vertical | ScrollAxis::Both) {
        let target_bottom = target.y + target.h;
        let viewport_bottom = viewport.y + viewport.h;
        delta.y = if target_bottom > viewport_bottom {
            (target_bottom - viewport_bottom).min((target.y - viewport.y).max(0.0))
        } else if target.y < viewport.y {
            (target.y - viewport.y).max(-(viewport_bottom - target_bottom).max(0.0))
        } else {
            0.0
        };
    }
    delta
}

/// Fold `leftover` into one axis's rubber band after the nested parent chain
/// has declined it. Returns whatever is still unconsumed.
pub fn os_scroll_axis(
    off: &Signal<f32>,
    os: &Signal<f32>,
    overscroll_enabled: bool,
    max_off: f32,
    before: f32,
    leftover: f32,
    physics: &RefCell<ScrollPhysics>,
) -> f32 {
    if !overscroll_enabled || leftover.abs() < 0.001 {
        return leftover;
    }
    let os_val = os.get();
    // Recovering from an active rubber band: absorb the reverse delta first.
    if os_val.abs() > 0.5 && os_val.signum() * leftover < 0.0 {
        let reduction = leftover.abs().min(os_val.abs());
        os.set(os_val - os_val.signum() * reduction);
        let remainder = leftover - leftover.signum() * reduction;
        if remainder.abs() > 0.5 {
            let new_off = clamp_offset(before + remainder, max_off);
            off.set(new_off);
            let consumed = new_off - before;
            physics.borrow_mut().record_nested_input(consumed);
            return remainder - consumed;
        }
        return 0.0;
    }

    // At the edge, pushing further: stretch the rubber band.
    let at_edge = (before <= 0.0 && leftover < 0.0) || (before >= max_off && leftover > 0.0);
    if max_off > 5.0 && at_edge && leftover.abs() > 0.5 {
        // Recover the undamped pull before adding, so the band follows the
        // accumulated distance instead of damping each event separately.
        let current_pull = {
            let a = os_val.abs().min(SCROLL_OVERSROLL_BAND_MAX * 0.999);
            a * SCROLL_OVERSROLL_BAND_MAX / (SCROLL_OVERSROLL_BAND_MAX - a)
        } * os_val.signum();
        os.set(rubber_band(
            current_pull + leftover,
            SCROLL_OVERSROLL_BAND_MAX,
        ));
        physics.borrow_mut().record_nested_input(0.0);
        return 0.0;
    }
    leftover
}

/// Decay one axis's rubber band back to rest. Returns true while it is active.
pub fn tick_os_axis(os: &Signal<f32>, enabled: bool, dt: f32) -> bool {
    if !enabled {
        if os.get() != 0.0 {
            os.set(0.0);
        }
        return false;
    }
    let v = os.get();
    if v.abs() > 0.5 {
        let decayed = v * OVERSHOOT_DECAY_PER_60HZ.powf(dt * 60.0);
        if decayed.abs() < 0.5 {
            os.set(0.0);
        } else {
            os.set(decayed);
        }
        request_frame();
        true
    } else {
        if v != 0.0 {
            os.set(0.0);
        }
        false
    }
}

#[derive(Clone, Copy)]
enum DeltaVelocity {
    User,
    Nested,
    Wheel,
}

/// In-flight spline fling state.
#[derive(Clone, Copy)]
struct FlingState {
    start_offset: f32,
    start_time: Instant,
    distance: f32,
    duration_ns: u64,
}

/// Velocity estimation and spline fling decay. All offsets/velocities are
/// in axis space; callers convert input deltas before recording.
#[derive(Clone)]
pub struct ScrollPhysics {
    pub(crate) vel: f32,
    last_t: Instant,
    last_input_t: Instant,
    pub(crate) animating: bool,
    /// Set when a delta arrived since the last integration.
    input_pending: bool,
    last_dt: f32,
    /// Retained tuning knob for API compatibility; spline decay supersedes it.
    #[allow(dead_code)]
    decay_per_60hz: f32,
    stop_velocity: f32,
    input_activate_velocity: f32,
    generation: u64,
    touch_active: bool,
    /// Velocity the last integration step could not spend because it clamped
    /// at a boundary. Taken once by the post-fling chaining dispatch.
    clamped_velocity: Option<f32>,
    /// Active spline fling, initialized on the first integrating tick.
    fling: Option<FlingState>,
    /// Recent (time, cumulative offset) samples for release velocity.
    samples: crate::VelocityTracker1D,
    sample_cumulative: f32,
}

impl Default for ScrollPhysics {
    fn default() -> Self {
        Self::new()
    }
}

impl ScrollPhysics {
    pub fn new() -> Self {
        Self::with_tuning(
            SCROLL_DECAY_PER_60HZ,
            SCROLL_STOP_VELOCITY,
            SCROLL_FLING_ACTIVATE_VELOCITY,
        )
    }

    pub fn with_tuning(
        decay_per_60hz: f32,
        stop_velocity: f32,
        input_activate_velocity: f32,
    ) -> Self {
        let now = Instant::now();
        Self {
            vel: 0.0,
            last_t: now,
            last_input_t: now,
            animating: false,
            input_pending: false,
            last_dt: 1.0 / 60.0,
            decay_per_60hz,
            stop_velocity,
            input_activate_velocity,
            generation: touch_gesture_generation(),
            touch_active: false,
            clamped_velocity: None,
            fling: None,
            samples: crate::VelocityTracker1D::default(),
            sample_cumulative: 0.0,
        }
    }

    fn sync_generation(&mut self) {
        let generation = touch_gesture_generation();
        if generation != self.generation {
            self.generation = generation;
            self.touch_active = false;
            self.vel = 0.0;
            self.animating = false;
            self.input_pending = false;
            self.clamped_velocity = None;
            self.fling = None;
            self.samples.clear();
            self.sample_cumulative = 0.0;
        }
    }

    fn clear_fling_state(&mut self) {
        self.fling = None;
        self.samples.clear();
        self.sample_cumulative = 0.0;
    }

    /// A finger held still before lift must not leave a fling behind. The cutoff
    /// is Compose's velocity horizon, not the inter-sample gap: a short pause
    /// or a dropped frame on a busy screen still coasts.
    pub(crate) fn settle_after_touch(&mut self) {
        let active = touch_gesture_active();
        if self.touch_active
            && !active
            && self.last_input_t.elapsed().as_millis() > SCROLL_RELEASE_VELOCITY_HORIZON_MS
        {
            self.vel = 0.0;
            self.animating = false;
            self.input_pending = false;
            self.clamped_velocity = None;
            self.clear_fling_state();
        }
        self.touch_active &= active;
    }

    pub fn is_dragging(&self) -> bool {
        self.touch_active && touch_gesture_active()
    }

    /// Apply a delta from a source that must not start a fling (mouse wheel /
    /// trackpad wheel). The offset still moves; only velocity is discarded.
    pub fn clear_velocity(&mut self) {
        self.sync_generation();
        self.touch_active = false;
        self.vel = 0.0;
        self.animating = false;
        self.input_pending = false;
        self.clamped_velocity = None;
        self.clear_fling_state();
    }

    /// Seed a fling directly, used when a parent continues a child's clamped
    /// fling through post-fling dispatch.
    fn set_fling_velocity(&mut self, vel: f32) {
        self.sync_generation();
        self.touch_active = false;
        self.vel = bounded_velocity(vel);
        self.animating = self.vel.abs() > self.input_activate_velocity;
        self.input_pending = false;
        self.clamped_velocity = None;
        self.clear_fling_state();
        let now = Instant::now();
        self.last_t = now;
        self.last_input_t = now;
    }

    fn start_fling(&mut self, current: f32, seed: f32) -> bool {
        let seed = bounded_velocity(seed);
        if seed.abs() < self.stop_velocity {
            self.vel = 0.0;
            self.animating = false;
            return false;
        }
        let density = crate::locals::effective_density_scale();
        let (distance, duration_ns) = fling_params(seed, density);
        if duration_ns == 0 || distance.abs() < 0.01 {
            self.vel = 0.0;
            self.animating = false;
            return false;
        }
        self.vel = seed;
        let start_time =
            match Instant::now().checked_sub(std::time::Duration::from_secs_f32(self.last_dt)) {
                Some(floor) if self.last_input_t < floor => floor,
                _ => self.last_input_t,
            };
        self.fling = Some(FlingState {
            start_offset: current,
            start_time,
            distance,
            duration_ns,
        });
        true
    }

    /// Seed for a release fling. The drag-delta tracker measures how fast the
    /// content actually moved, which is what Compose captures; the gesture
    /// tracker measures the finger and includes travel before touch slop, when
    /// nothing scrolled yet. Prefer the delta tracker while its samples are
    /// fresh and fall back to the gesture velocity otherwise.
    fn release_seed(&self, gesture_velocity: f32) -> f32 {
        let sampled = self.samples.velocity(Instant::now());
        if sampled.abs() >= self.stop_velocity {
            sampled
        } else {
            gesture_velocity
        }
    }

    pub fn launch(&mut self, velocity: f32, offset: f32, max: f32) -> f32 {
        if (velocity < 0.0 && offset <= 0.0) || (velocity > 0.0 && offset >= max) {
            self.clear_velocity();
            return velocity;
        }
        let velocity = self.release_seed(velocity);
        self.sync_generation();
        self.touch_active = false;
        self.input_pending = false;
        self.clamped_velocity = None;
        let now = Instant::now();
        self.last_t = now;
        self.last_input_t = now;
        if self.start_fling(offset, velocity) {
            self.animating = true;
            self.clear_fling_state();
            0.0
        } else {
            self.clear_velocity();
            velocity
        }
    }

    /// Consume the velocity the last integration step left at a boundary.
    pub fn take_clamped_velocity(&mut self) -> Option<f32> {
        self.clamped_velocity.take()
    }

    /// Feed a delta that arrived from real user input.
    ///
    /// A first sample adopts its velocity outright, and a delta opposing an
    /// in-flight fling takes over from it. Both mirror Compose, where a new
    /// `scroll(MutatePriority.UserInput)` cancels the fling coroutine holding
    /// the `MutatorMutex` so the drag wins. Smoothing only applies between
    /// samples of one gesture: averaging up from zero on every frame would
    /// leave every flick at a fraction of its real speed.
    pub fn record_user_input(&mut self, consumed: f32) {
        self.sync_generation();
        self.touch_active = touch_gesture_active() && scroll_source() != Some(ScrollSource::Wheel);
        let (instant_vel, fresh) = self.sample(consumed);
        if fresh || (self.animating && instant_vel * self.vel < 0.0) {
            self.vel = instant_vel;
        } else {
            const SMOOTHING: f32 = 0.35;
            self.vel = self.vel * (1.0 - SMOOTHING) + instant_vel * SMOOTHING;
        }
        self.finish_sample();
    }

    /// Feed a delta that arrived as leftover from a nested child. Never takes
    /// over an in-flight fling: Compose's `dispatchRawDelta` bypasses mutual
    /// exclusion precisely so a parent keeps coasting.
    pub fn record_nested_input(&mut self, consumed: f32) {
        self.sync_generation();
        if scroll_source().is_some() || touch_gesture_active() || consumed == 0.0 {
            return;
        }
        let (instant_vel, _) = self.sample(consumed);
        const SMOOTHING: f32 = 0.35;
        self.vel = self.vel * (1.0 - SMOOTHING) + instant_vel * SMOOTHING;
        self.finish_sample_inner(true);
    }

    fn sample(&mut self, consumed: f32) -> (f32, bool) {
        let now = Instant::now();
        self.record_sample(consumed, now);
        let raw_dt = (now - self.last_input_t).as_secs_f32();
        let dt = raw_dt.clamp(1.0 / 240.0, 1.0 / 15.0);
        self.last_dt = dt;
        // A gap this long means a new gesture rather than another sample.
        let fresh = raw_dt > 0.05;
        self.last_input_t = now;
        if raw_dt > 0.1 {
            self.vel = 0.0;
        }
        (consumed / dt, fresh)
    }

    fn finish_sample(&mut self) {
        self.finish_sample_inner(false);
    }

    fn finish_sample_inner(&mut self, preserve_fling: bool) {
        self.vel = bounded_velocity(self.vel);
        self.animating = self.vel.abs() > self.input_activate_velocity;
        self.input_pending = true;
        if preserve_fling && self.fling.is_some() {
            // Nested leftover scroll must not stop a parent that is coasting.
            self.animating = true;
            return;
        }
        // Any new consumed input cancels a running spline fling (Compose:
        // a new touch takes over via MutatorMutex); the next release
        // re-seeds from the fresh tracker samples.
        self.fling = None;
    }

    fn record_sample(&mut self, consumed: f32, now: Instant) {
        self.sample_cumulative += consumed;
        self.samples.add(now, self.sample_cumulative);
    }

    fn dt(&mut self) -> f32 {
        let now = Instant::now();
        let dt = (now - self.last_t).as_secs_f32().min(0.1);
        self.last_t = now;
        dt
    }

    pub fn tick_integrate(&mut self, current: f32, min: f32, max: f32) -> Option<f32> {
        // Sample the clock first, unconditionally. Bailing out before this
        // would let `last_t` go stale for the whole duration of a drag and
        // then dump all of it into the first fling frame, which shows up as a
        // single large lurch the moment the finger lifts.
        let dt = self.dt();
        self.sync_generation();
        self.settle_after_touch();
        if self.touch_active {
            // The finger is down: Compose integrates no velocity mid-drag.
            // Keep the sampled velocity for the fling on release.
            self.input_pending = false;
            return None;
        }
        if self.input_pending {
            // A delta was applied since the last integration, so this frame's
            // motion is already accounted for. Compose feeds velocity from the
            // gesture layer and runs no integrator mid-drag; we infer velocity
            // from the same delta stream we also apply, so integrating here
            // would move the surface by roughly 2x.
            self.input_pending = false;
            return None;
        }
        if !self.animating {
            return None;
        }
        let _ = dt;
        // Initialize the spline fling on the first integrating tick after
        // release, seeding velocity from the tracker samples (Compose's
        // VelocityTracker) when available.
        if self.fling.is_none() {
            let seed = bounded_velocity(self.samples.estimate().unwrap_or(self.vel));
            if !self.start_fling(current, seed) {
                return None;
            }
        }
        let fling = self.fling.expect("fling just initialized");
        let elapsed_ns = fling.start_time.elapsed().as_nanos() as u64;
        let t = if fling.duration_ns > 0 {
            (elapsed_ns as f64 / fling.duration_ns as f64).clamp(0.0, 1.0) as f32
        } else {
            1.0
        };
        let (dist_coef, vel_coef) = fling_spline_position(t);
        let raw = fling.start_offset + fling.distance * dist_coef;
        let raw = if raw.is_finite() { raw } else { current };
        let clamped_max = max.max(min);
        let new = raw.clamp(min, clamped_max);
        let spline_velocity = vel_coef * fling.distance / (fling.duration_ns as f32 / 1.0e9);
        let finished = elapsed_ns >= fling.duration_ns;
        let blocked = (raw - new).abs() > 0.5;
        if finished || blocked {
            if blocked {
                self.clamped_velocity = Some(spline_velocity);
            }
            self.fling = None;
            self.vel = 0.0;
            self.animating = false;
            return if (new - current).abs() > 0.0001 {
                Some(new)
            } else {
                None
            };
        }
        self.vel = spline_velocity;
        Some(new)
    }

    pub fn is_animating(&self) -> bool {
        self.animating
    }
}

#[derive(Clone, Copy)]
struct PendingFling {
    generation: u64,
    initial: Vec2,
    left: Vec2,
}

#[derive(Clone, Default)]
pub struct NestedFling(Rc<Cell<Option<PendingFling>>>);

impl NestedFling {
    pub fn cancel(&self) {
        self.0.set(None);
    }

    pub fn start(
        &self,
        parent: &RefCell<Option<NestedScrollConnection>>,
        consumed: Option<Vec2>,
        velocity: Vec2,
        launch: impl FnOnce(Vec2) -> Vec2,
    ) -> Vec2 {
        let connection = parent.borrow().clone();
        let source = NestedScrollSource::UserInput;
        let available = match (&connection, consumed) {
            (Some(conn), None) => velocity - conn.dispatch_pre_fling(velocity, source),
            _ => velocity,
        };
        let left = launch(available);
        let consumed = consumed.unwrap_or_default();
        if left == available {
            self.cancel();
            return connection.map_or(Vec2::ZERO, |conn| {
                conn.dispatch_post_fling(consumed, left, source)
            });
        }
        self.0.set(Some(PendingFling {
            generation: touch_gesture_generation(),
            initial: consumed + available,
            left,
        }));
        request_frame();
        available
    }

    pub fn update(
        &self,
        parent: &RefCell<Option<NestedScrollConnection>>,
        remaining: Vec2,
        running: bool,
    ) {
        let Some(mut fling) = self.0.take() else {
            return;
        };
        if fling.generation != touch_gesture_generation() {
            return;
        }
        fling.left = fling.left + remaining;
        if running {
            self.0.set(Some(fling));
        } else if let Some(conn) = parent.borrow().clone() {
            conn.dispatch_post_fling(
                fling.initial - fling.left,
                fling.left,
                NestedScrollSource::UserInput,
            );
        }
    }
}

#[derive(Clone, Default)]
pub struct ScrollParent {
    pub current: Rc<RefCell<Option<NestedScrollConnection>>>,
    explicit: Rc<RefCell<Option<NestedScrollConnection>>>,
}

impl ScrollParent {
    pub fn set(&self, parent: NestedScrollConnection) {
        self.current.replace(Some(parent.clone()));
        self.explicit.replace(Some(parent));
    }

    pub fn binding(&self) -> Rc<dyn Fn(Option<NestedScrollConnection>)> {
        let this = self.clone();
        Rc::new(move |parent| {
            this.current
                .replace(parent.or_else(|| this.explicit.borrow().clone()));
        })
    }
}

pub fn scroll_parent(
    parent: &Rc<RefCell<Option<NestedScrollConnection>>>,
) -> NestedScrollConnection {
    let scroll = parent.clone();
    let fling = parent.clone();
    NestedScrollConnection::new()
        .on_pre_scroll(move |available, source| {
            scroll.borrow().as_ref().map_or(Vec2::ZERO, |conn| {
                conn.dispatch_pre_scroll(available, source)
            })
        })
        .on_pre_fling(move |available, source| {
            fling.borrow().as_ref().map_or(Vec2::ZERO, |conn| {
                conn.dispatch_pre_fling(available, source)
            })
        })
}

/// Inertial scroll state (single axis Y).
#[derive(Clone)]
pub struct ScrollState {
    scroll_offset: Signal<f32>,
    viewport_height: Signal<f32>,
    content_height: Signal<f32>,
    physics: Rc<RefCell<ScrollPhysics>>,
    overscroll: Signal<f32>,
    overscroll_enabled: Rc<Cell<bool>>,
    parent: ScrollParent,
    show_scrollbar: Cell<bool>,
    reversed: Rc<Cell<bool>>,
    prev_tick: Rc<Cell<Instant>>,
    nested_fling: NestedFling,
}

impl Default for ScrollState {
    fn default() -> Self {
        Self::new()
    }
}

impl ScrollState {
    pub fn new() -> Self {
        Self {
            scroll_offset: signal(0.0),
            viewport_height: signal(0.0),
            content_height: signal(0.0),
            physics: Rc::new(RefCell::new(ScrollPhysics::new())),
            overscroll: signal(0.0),
            overscroll_enabled: Rc::new(Cell::new(true)),
            parent: ScrollParent::default(),
            show_scrollbar: Cell::new(false),
            reversed: Rc::new(Cell::new(false)),
            prev_tick: Rc::new(Cell::new(Instant::now())),
            nested_fling: NestedFling::default(),
        }
    }

    pub fn set_overscroll_enabled(&self, enabled: bool) {
        self.overscroll_enabled.set(enabled);
    }

    pub fn overscroll_offset(&self) -> f32 {
        self.overscroll.get()
    }

    pub fn set_nested_scroll_parent(&self, conn: NestedScrollConnection) {
        self.parent.set(conn);
    }

    /// Use it to wire a child scrollable to a parent scroll container
    /// explicitly: `child_state.set_nested_scroll_parent(parent_state.connection())`.
    pub fn connection(&self) -> NestedScrollConnection {
        let this = Rc::new(self.clone());
        let pc = Rc::clone(&this.parent.current);
        let fling_target = Rc::clone(&this);
        scroll_parent(&pc)
            .on_post_scroll(
                move |consumed: Vec2, available: Vec2, source: NestedScrollSource| -> Vec2 {
                    let sign = ScrollAxis::Vertical.sign(this.reversed.get());
                    let leftover_y = this.scroll_nested(available.y * sign) * sign;
                    let own_consumed = available.y - leftover_y;
                    let after = run_post_scroll(
                        &pc,
                        Vec2 {
                            x: consumed.x,
                            y: consumed.y + own_consumed,
                        },
                        Vec2 {
                            x: available.x,
                            y: leftover_y,
                        },
                        source,
                    );
                    Vec2 {
                        x: available.x - after.x,
                        y: available.y - after.y,
                    }
                },
            )
            .on_post_fling(move |consumed, available, _| {
                fling_target.start_fling(Some(consumed), available)
            })
    }

    pub fn set_show_scrollbar(&self, show: bool) {
        self.show_scrollbar.set(show);
    }

    /// Reverse layout (Compose `reverseLayout`): offset 0 sits at the end of
    /// the track and the thumb mapping runs backwards. Call before
    /// `to_binding`; the binding snapshots the flag like `show_scrollbar`.
    pub fn set_reversed(&self, reversed: bool) {
        self.reversed.set(reversed);
    }

    pub fn viewport_height(&self) -> f32 {
        self.viewport_height.get()
    }

    pub fn content_height(&self) -> f32 {
        self.content_height.get()
    }

    pub fn set_viewport_height(&self, h: f32) {
        let h = h.max(0.0);
        if (self.viewport_height.get() - h).abs() > 0.5 {
            self.viewport_height.set(h);
            self.clamp_offset();
        }
    }

    pub fn set_content_height(&self, h: f32) {
        let h = h.max(0.0);
        if (self.content_height.get() - h).abs() > 0.5 {
            self.content_height.set(h);
            self.clamp_offset();
        }
    }

    pub fn set_overscroll(&self, val: f32) {
        self.overscroll.set(val);
    }

    pub fn set_offset(&self, off: f32) {
        let off = if off.is_finite() { off } else { 0.0 };
        let vh = self.viewport_height.get();
        let ch = self.content_height.get();
        let max_off = (ch - vh).max(0.0);
        self.scroll_offset.set(clamp_offset(off, max_off));
    }

    fn clamp_offset(&self) {
        let vh = self.viewport_height.get();
        let ch = self.content_height.get();
        let max_off = (ch - vh).max(0.0);
        self.scroll_offset.update(|o| {
            if *o > max_off {
                *o = max_off;
            }
            if *o < 0.0 {
                *o = 0.0;
            }
        });
    }

    pub fn get(&self) -> f32 {
        self.scroll_offset.get()
    }

    /// Stop any in-flight fling immediately (used by snap-to-item behaviors).
    pub fn cancel_fling(&self) {
        self.nested_fling.cancel();
        self.physics.borrow_mut().clear_velocity();
    }

    /// Apply a scroll delta from real user input. Pre-empts any in-flight
    /// fling, matching Compose where a new `scroll(UserInput)` cancels the
    /// fling coroutine holding the `MutatorMutex`.
    pub fn scroll_immediate(&self, dy: f32) -> f32 {
        self.apply_delta(dy, DeltaVelocity::User)
    }

    /// Apply a delta that arrived as leftover from a nested child. This is
    /// Compose's `dispatchRawDelta`: it bypasses mutual exclusion, so it must
    /// not cancel this container's own fling.
    pub fn scroll_nested(&self, dy: f32) -> f32 {
        self.apply_delta(dy, DeltaVelocity::Nested)
    }

    /// Apply a delta while honouring what produced it. Wheel deltas move the
    /// surface but start no fling; touch deltas keep the usual velocity
    /// tracking. `scroll_immediate` and `scroll_nested` remain unchanged.
    pub fn apply_delta_with_source(&self, dy: f32, source: ScrollSource) -> f32 {
        let mode = if source == ScrollSource::Wheel {
            DeltaVelocity::Wheel
        } else {
            DeltaVelocity::User
        };
        self.apply_delta(dy, mode)
    }

    fn apply_delta(&self, dy: f32, mode: DeltaVelocity) -> f32 {
        let dy = if dy.is_finite() { dy } else { 0.0 };
        let before = self.scroll_offset.get();
        let vh = self.viewport_height.get();
        let ch = self.content_height.get();
        let max_off = (ch - vh).max(0.0);

        let new_off = clamp_offset(before + dy, max_off);
        self.scroll_offset.set(new_off);
        let consumed = new_off - before;
        match mode {
            DeltaVelocity::User => {
                self.nested_fling.cancel();
                self.physics.borrow_mut().record_user_input(consumed);
            }
            DeltaVelocity::Nested => self.physics.borrow_mut().record_nested_input(consumed),
            DeltaVelocity::Wheel => self.cancel_fling(),
        }
        dy - consumed
    }

    /// Seed a fling from a velocity (px/s), for example velocity handed over
    /// by a parent through `NestedScrollConnection::dispatch_post_fling`.
    pub fn fling(&self, velocity: Vec2) {
        let sign = ScrollAxis::Vertical.sign(self.reversed.get());
        self.start_fling(
            Some(Vec2::ZERO),
            Vec2 {
                x: 0.0,
                y: velocity.y * sign,
            },
        );
    }

    fn start_fling(&self, consumed: Option<Vec2>, velocity: Vec2) -> Vec2 {
        let sign = ScrollAxis::Vertical.sign(self.reversed.get());
        self.nested_fling
            .start(&self.parent.current, consumed, velocity, |v| {
                let max = (self.content_height.get() - self.viewport_height.get()).max(0.0);
                let left =
                    self.physics
                        .borrow_mut()
                        .launch(v.y * sign, self.scroll_offset.get(), max);
                Vec2 {
                    x: v.x,
                    y: left * sign,
                }
            })
    }

    /// Feed leftover (after the nested parent chain has had its chance via
    /// post-scroll) into the rubber-band overscroll. Returns the amount still
    /// unconsumed. Overscroll deliberately runs LAST so parents get first dibs.
    pub fn apply_overscroll(&self, leftover: f32) -> f32 {
        let vh = self.viewport_height.get();
        let ch = self.content_height.get();
        os_scroll_axis(
            &self.scroll_offset,
            &self.overscroll,
            self.overscroll_enabled.get(),
            (ch - vh).max(0.0),
            self.scroll_offset.get(),
            leftover,
            &self.physics,
        )
    }

    pub fn tick(&self) -> bool {
        let now = Instant::now();
        let dt = (now - self.prev_tick.get()).as_secs_f32().min(0.1);
        self.prev_tick.set(now);

        if !self.physics.borrow().is_dragging()
            && tick_os_axis(&self.overscroll, self.overscroll_enabled.get(), dt)
        {
            return true;
        }

        let vh = self.viewport_height.get();
        let ch = self.content_height.get();
        let max_off = (ch - vh).max(0.0);

        let mut p = self.physics.borrow_mut();
        let offset = p.tick_integrate(self.scroll_offset.get(), 0.0, max_off);
        let left = p.take_clamped_velocity().unwrap_or_default();
        let running = p.is_animating();
        drop(p);
        if let Some(new_off) = offset {
            self.scroll_offset.set(new_off);
            request_frame();
        }
        let y = left * ScrollAxis::Vertical.sign(self.reversed.get());
        self.nested_fling
            .update(&self.parent.current, Vec2 { x: 0.0, y }, running);
        offset.is_some()
    }

    pub fn show_scrollbar(&self) -> bool {
        self.show_scrollbar.get()
    }

    /// Build a `ScrollBinding::Vertical` from this state for use with `Modifier::vertical_scroll`.
    pub fn to_binding(&self) -> ScrollBinding {
        let this = Rc::new(self.clone());
        let c_on_scroll_with_source = {
            let state = Rc::clone(&this.parent.current);
            let this = Rc::clone(&this);
            scroll_handler(move |d, source| {
                let available = run_pre_scroll(&state, d);
                // Clamp this scroller first; leftover goes to the nested parent
                // chain (post-scroll) BEFORE rubber-band overscroll.
                // Reversed containers see the delta mirrored and report the
                // leftover back in the caller's direction.
                let sign = if this.reversed.get() { -1.0 } else { 1.0 };
                let leftover_y = this.apply_delta_with_source(available.y * sign, source) * sign;
                let result = Vec2 {
                    x: available.x,
                    y: leftover_y,
                };
                // Post-scroll reports only what this node consumed.
                let consumed = Vec2 {
                    x: 0.0,
                    y: available.y - leftover_y,
                };
                let after_parent =
                    run_post_scroll(&state, consumed, result, NestedScrollSource::UserInput);
                // The rubber band lives in offset space.
                let final_y = this.apply_overscroll(after_parent.y * sign) * sign;
                Vec2 {
                    x: after_parent.x,
                    y: final_y,
                }
            })
        };
        let c_on_scroll = {
            let source_aware = Rc::clone(&c_on_scroll_with_source);
            Rc::new(move |d: Vec2| source_aware(d, ScrollSource::Touch))
        } as Rc<dyn Fn(Vec2) -> Vec2>;
        let c_set_viewport = {
            let this = Rc::clone(&this);
            Rc::new(move |h: f32| this.set_viewport_height(h))
        };
        let c_get_viewport = {
            let this = Rc::clone(&this);
            Rc::new(move || this.viewport_height())
        };
        let c_set_content = {
            let this = Rc::clone(&this);
            Rc::new(move |h: f32| this.set_content_height(h))
        };
        let c_get = {
            let this = Rc::clone(&this);
            Rc::new(move || this.get() + this.overscroll_offset())
        };
        let c_set = {
            let this = Rc::clone(&this);
            Rc::new(move |off: f32| this.set_offset(off))
        };
        let c_tick = {
            let this = Rc::clone(&this);
            Rc::new(move || {
                this.tick();
            })
        };
        ScrollBinding::Vertical(ScrollAxisBinding {
            on_scroll_stopped: Some(Rc::new(move |v| {
                this.start_fling(None, ScrollAxis::Vertical.project(v));
            })),
            on_scroll: Some(c_on_scroll),
            on_scroll_with_source: Some(c_on_scroll_with_source),
            set_viewport_main: Some(c_set_viewport),
            get_viewport_main: Some(c_get_viewport),
            set_content_main: Some(c_set_content),
            get_offset_main: Some(c_get),
            set_offset_main: Some(c_set),
            reversed: self.reversed.get(),
            show_scrollbar: self.show_scrollbar(),
            tick: Some(c_tick),
            set_nested_scroll_parent: Some(self.parent.binding()),
        })
    }
}

/// X-only state
#[derive(Clone)]
pub struct HorizontalScrollState {
    scroll_offset: Signal<f32>,
    viewport_width: Signal<f32>,
    content_width: Signal<f32>,
    physics: Rc<RefCell<ScrollPhysics>>,
    overscroll: Signal<f32>,
    overscroll_enabled: Rc<Cell<bool>>,
    parent: ScrollParent,
    show_scrollbar: Cell<bool>,
    reversed: Rc<Cell<bool>>,
    prev_tick: Rc<Cell<Instant>>,
    nested_fling: NestedFling,
}

impl Default for HorizontalScrollState {
    fn default() -> Self {
        Self::new()
    }
}

impl HorizontalScrollState {
    pub fn new() -> Self {
        Self {
            scroll_offset: signal(0.0),
            viewport_width: signal(0.0),
            content_width: signal(0.0),
            physics: Rc::new(RefCell::new(ScrollPhysics::new())),
            overscroll: signal(0.0),
            overscroll_enabled: Rc::new(Cell::new(true)),
            parent: ScrollParent::default(),
            show_scrollbar: Cell::new(false),
            reversed: Rc::new(Cell::new(false)),
            prev_tick: Rc::new(Cell::new(Instant::now())),
            nested_fling: NestedFling::default(),
        }
    }

    pub fn set_overscroll_enabled(&self, enabled: bool) {
        self.overscroll_enabled.set(enabled);
    }

    pub fn overscroll_offset(&self) -> f32 {
        self.overscroll.get()
    }

    pub fn set_nested_scroll_parent(&self, conn: NestedScrollConnection) {
        self.parent.set(conn);
    }

    /// A `NestedScrollConnection` that consumes leftover scroll by scrolling
    /// THIS container, then chains anything still unabsorbed up to this
    /// container's own parent connection.
    pub fn connection(&self) -> NestedScrollConnection {
        let this = Rc::new(self.clone());
        let pc = Rc::clone(&this.parent.current);
        let fling_target = Rc::clone(&this);
        scroll_parent(&pc)
            .on_post_scroll(
                move |consumed: Vec2, available: Vec2, source: NestedScrollSource| -> Vec2 {
                    let sign = ScrollAxis::Horizontal.sign(this.reversed.get());
                    let leftover_x = this.scroll_nested(available.x * sign) * sign;
                    let own_consumed = available.x - leftover_x;
                    let after = run_post_scroll(
                        &pc,
                        Vec2 {
                            x: consumed.x + own_consumed,
                            y: consumed.y,
                        },
                        Vec2 {
                            x: leftover_x,
                            y: available.y,
                        },
                        source,
                    );
                    Vec2 {
                        x: available.x - after.x,
                        y: available.y - after.y,
                    }
                },
            )
            .on_post_fling(move |consumed, available, _| {
                fling_target.start_fling(Some(consumed), available)
            })
    }

    pub fn set_show_scrollbar(&self, show: bool) {
        self.show_scrollbar.set(show);
    }

    /// Reverse layout (Compose `reverseLayout`): offset 0 sits at the end of
    /// the track and the thumb mapping runs backwards. Call before
    /// `to_binding`; the binding snapshots the flag like `show_scrollbar`.
    pub fn set_reversed(&self, reversed: bool) {
        self.reversed.set(reversed);
    }

    pub fn viewport_width(&self) -> f32 {
        self.viewport_width.get()
    }

    pub fn set_viewport_width(&self, w: f32) {
        let w = w.max(0.0);
        if (self.viewport_width.get() - w).abs() > 0.5 {
            self.viewport_width.set(w);
            self.clamp();
        }
    }

    pub fn set_content_width(&self, w: f32) {
        let w = w.max(0.0);
        if (self.content_width.get() - w).abs() > 0.5 {
            self.content_width.set(w);
            self.clamp();
        }
    }

    pub fn set_overscroll(&self, val: f32) {
        self.overscroll.set(val);
    }

    pub fn set_offset(&self, off: f32) {
        let max_off = (self.content_width.get() - self.viewport_width.get()).max(0.0);
        self.scroll_offset.set(clamp_offset(off, max_off));
    }

    fn clamp(&self) {
        let max_off = (self.content_width.get() - self.viewport_width.get()).max(0.0);
        self.scroll_offset.update(|o| {
            *o = clamp_offset(*o, max_off);
        });
    }

    pub fn get(&self) -> f32 {
        self.scroll_offset.get()
    }

    /// Stop any in-flight fling immediately (used by snap-to-item behaviors).
    pub fn cancel_fling(&self) {
        self.nested_fling.cancel();
        self.physics.borrow_mut().clear_velocity();
    }

    /// Apply a scroll delta from real user input; pre-empts any in-flight
    /// fling. See [`ScrollState::scroll_immediate`].
    pub fn scroll_immediate(&self, dx: f32) -> f32 {
        self.apply_delta(dx, DeltaVelocity::User)
    }

    /// Apply leftover from a nested child without cancelling this container's
    /// own fling. See [`ScrollState::scroll_nested`].
    pub fn scroll_nested(&self, dx: f32) -> f32 {
        self.apply_delta(dx, DeltaVelocity::Nested)
    }

    /// Source-aware delta application; wheel deltas never seed a fling.
    pub fn apply_delta_with_source(&self, dx: f32, source: ScrollSource) -> f32 {
        let mode = if source == ScrollSource::Wheel {
            DeltaVelocity::Wheel
        } else {
            DeltaVelocity::User
        };
        self.apply_delta(dx, mode)
    }

    fn apply_delta(&self, dx: f32, mode: DeltaVelocity) -> f32 {
        let dx = if dx.is_finite() { dx } else { 0.0 };
        let before = self.scroll_offset.get();
        let max_off = (self.content_width.get() - self.viewport_width.get()).max(0.0);

        let new_off = clamp_offset(before + dx, max_off);
        self.scroll_offset.set(new_off);
        let consumed = new_off - before;
        match mode {
            DeltaVelocity::User => {
                self.nested_fling.cancel();
                self.physics.borrow_mut().record_user_input(consumed);
            }
            DeltaVelocity::Nested => self.physics.borrow_mut().record_nested_input(consumed),
            DeltaVelocity::Wheel => self.cancel_fling(),
        }
        dx - consumed
    }

    /// Seed a fling from a velocity (px/s).
    pub fn fling(&self, velocity: Vec2) {
        let sign = ScrollAxis::Horizontal.sign(self.reversed.get());
        self.start_fling(
            Some(Vec2::ZERO),
            Vec2 {
                x: velocity.x * sign,
                y: 0.0,
            },
        );
    }

    fn start_fling(&self, consumed: Option<Vec2>, velocity: Vec2) -> Vec2 {
        let sign = ScrollAxis::Horizontal.sign(self.reversed.get());
        self.nested_fling
            .start(&self.parent.current, consumed, velocity, |v| {
                let max = (self.content_width.get() - self.viewport_width.get()).max(0.0);
                let left =
                    self.physics
                        .borrow_mut()
                        .launch(v.x * sign, self.scroll_offset.get(), max);
                Vec2 {
                    x: left * sign,
                    y: v.y,
                }
            })
    }

    /// Feed leftover (after the nested parent chain) into rubber-band overscroll.
    pub fn apply_overscroll(&self, leftover: f32) -> f32 {
        let max_off = (self.content_width.get() - self.viewport_width.get()).max(0.0);
        os_scroll_axis(
            &self.scroll_offset,
            &self.overscroll,
            self.overscroll_enabled.get(),
            max_off,
            self.scroll_offset.get(),
            leftover,
            &self.physics,
        )
    }

    pub fn tick(&self) -> bool {
        let now = Instant::now();
        let dt = (now - self.prev_tick.get()).as_secs_f32().min(0.1);
        self.prev_tick.set(now);

        if !self.physics.borrow().is_dragging()
            && tick_os_axis(&self.overscroll, self.overscroll_enabled.get(), dt)
        {
            return true;
        }

        let max_off = (self.content_width.get() - self.viewport_width.get()).max(0.0);
        let mut p = self.physics.borrow_mut();
        let offset = p.tick_integrate(self.scroll_offset.get(), 0.0, max_off);
        let left = p.take_clamped_velocity().unwrap_or_default();
        let running = p.is_animating();
        drop(p);
        if let Some(new_off) = offset {
            self.scroll_offset.set(new_off);
            request_frame();
        }
        let x = left * ScrollAxis::Horizontal.sign(self.reversed.get());
        self.nested_fling
            .update(&self.parent.current, Vec2 { x, y: 0.0 }, running);
        offset.is_some()
    }

    pub fn show_scrollbar(&self) -> bool {
        self.show_scrollbar.get()
    }

    pub fn to_binding(&self) -> ScrollBinding {
        let this = Rc::new(self.clone());
        let c_on_scroll_with_source = {
            let state = Rc::clone(&this.parent.current);
            let this = Rc::clone(&this);
            scroll_handler(move |d, source| {
                let available = run_pre_scroll(&state, d);
                let sign = ScrollAxis::Horizontal.sign(this.reversed.get());
                let leftover_x = this.apply_delta_with_source(available.x * sign, source) * sign;
                let result = Vec2 {
                    x: leftover_x,
                    y: available.y,
                };
                // Post-scroll reports only what this node consumed.
                let consumed = Vec2 {
                    x: available.x - leftover_x,
                    y: 0.0,
                };
                let after_parent =
                    run_post_scroll(&state, consumed, result, NestedScrollSource::UserInput);
                // The rubber band lives in offset space.
                let final_x = this.apply_overscroll(after_parent.x * sign) * sign;
                Vec2 {
                    x: final_x,
                    y: after_parent.y,
                }
            })
        };
        let c_on_scroll = {
            let source_aware = Rc::clone(&c_on_scroll_with_source);
            Rc::new(move |d: Vec2| source_aware(d, ScrollSource::Touch))
        } as Rc<dyn Fn(Vec2) -> Vec2>;
        let c_set_vp = {
            let this = Rc::clone(&this);
            Rc::new(move |w: f32| this.set_viewport_width(w))
        };
        let c_get_vp = {
            let this = Rc::clone(&this);
            Rc::new(move || this.viewport_width())
        };
        let c_set_ct = {
            let this = Rc::clone(&this);
            Rc::new(move |w: f32| this.set_content_width(w))
        };
        let c_get = {
            let this = Rc::clone(&this);
            Rc::new(move || this.get() + this.overscroll_offset())
        };
        let c_set = {
            let this = Rc::clone(&this);
            Rc::new(move |off: f32| this.set_offset(off))
        };
        let c_tick = {
            let this = Rc::clone(&this);
            Rc::new(move || {
                this.tick();
            })
        };
        ScrollBinding::Horizontal(ScrollAxisBinding {
            on_scroll_stopped: Some(Rc::new(move |v| {
                this.start_fling(None, ScrollAxis::Horizontal.project(v));
            })),
            on_scroll: Some(c_on_scroll),
            on_scroll_with_source: Some(c_on_scroll_with_source),
            set_viewport_main: Some(c_set_vp),
            get_viewport_main: Some(c_get_vp),
            set_content_main: Some(c_set_ct),
            get_offset_main: Some(c_get),
            set_offset_main: Some(c_set),
            reversed: self.reversed.get(),
            show_scrollbar: self.show_scrollbar(),
            tick: Some(c_tick),
            set_nested_scroll_parent: Some(self.parent.binding()),
        })
    }
}

/// 2D state
#[derive(Clone)]
pub struct ScrollStateXY {
    off_x: Signal<f32>,
    off_y: Signal<f32>,
    vp_w: Signal<f32>,
    vp_h: Signal<f32>,
    c_w: Signal<f32>,
    c_h: Signal<f32>,
    physics_x: Rc<RefCell<ScrollPhysics>>,
    physics_y: Rc<RefCell<ScrollPhysics>>,
    os_x: Signal<f32>,
    os_y: Signal<f32>,
    overscroll_enabled: Rc<Cell<bool>>,
    parent: ScrollParent,
    show_scrollbar: Cell<bool>,
    reversed_x: Rc<Cell<bool>>,
    reversed_y: Rc<Cell<bool>>,
    prev_tick: Rc<Cell<Instant>>,
    nested_fling: NestedFling,
}

impl Default for ScrollStateXY {
    fn default() -> Self {
        Self::new()
    }
}

impl ScrollStateXY {
    pub fn new() -> Self {
        Self {
            off_x: signal(0.0),
            off_y: signal(0.0),
            vp_w: signal(0.0),
            vp_h: signal(0.0),
            c_w: signal(0.0),
            c_h: signal(0.0),
            physics_x: Rc::new(RefCell::new(ScrollPhysics::new())),
            physics_y: Rc::new(RefCell::new(ScrollPhysics::new())),
            os_x: signal(0.0),
            os_y: signal(0.0),
            overscroll_enabled: Rc::new(Cell::new(true)),
            parent: ScrollParent::default(),
            show_scrollbar: Cell::new(false),
            reversed_x: Rc::new(Cell::new(false)),
            reversed_y: Rc::new(Cell::new(false)),
            prev_tick: Rc::new(Cell::new(Instant::now())),
            nested_fling: NestedFling::default(),
        }
    }

    pub fn set_overscroll_enabled(&self, enabled: bool) {
        self.overscroll_enabled.set(enabled);
    }

    pub fn set_show_scrollbar(&self, show: bool) {
        self.show_scrollbar.set(show);
    }

    /// Reverse layout per axis (Compose `reverseLayout`); see
    /// `ScrollState::set_reversed`. Snapshotted by `to_binding`.
    pub fn set_reversed_x(&self, reversed: bool) {
        self.reversed_x.set(reversed);
    }

    /// Reverse layout per axis (Compose `reverseLayout`); see
    /// `ScrollState::set_reversed`. Snapshotted by `to_binding`.
    pub fn set_reversed_y(&self, reversed: bool) {
        self.reversed_y.set(reversed);
    }

    pub fn overscroll_offset(&self) -> (f32, f32) {
        (self.os_x.get(), self.os_y.get())
    }

    pub fn set_nested_scroll_parent(&self, conn: NestedScrollConnection) {
        self.parent.set(conn);
    }

    fn direction(&self) -> impl Fn(Vec2) -> Vec2 + Copy + use<> {
        let sx = ScrollAxis::Horizontal.sign(self.reversed_x.get());
        let sy = ScrollAxis::Vertical.sign(self.reversed_y.get());
        move |v| Vec2 {
            x: v.x * sx,
            y: v.y * sy,
        }
    }

    /// A `NestedScrollConnection` that consumes leftover scroll by scrolling
    /// THIS container, then chains anything still unabsorbed up to this
    /// container's own parent connection.
    pub fn connection(&self) -> NestedScrollConnection {
        let this = Rc::new(self.clone());
        let direction = self.direction();
        let pc = Rc::clone(&this.parent.current);
        let fling_target = Rc::clone(&this);
        scroll_parent(&pc)
            .on_post_scroll(
                move |consumed: Vec2, available: Vec2, source: NestedScrollSource| -> Vec2 {
                    let leftover = direction(this.scroll_nested(direction(available)));
                    let own_consumed = available - leftover;
                    let after2 = run_post_scroll(&pc, consumed + own_consumed, leftover, source);
                    Vec2 {
                        x: available.x - after2.x,
                        y: available.y - after2.y,
                    }
                },
            )
            .on_post_fling(move |consumed, available, _| {
                fling_target.start_fling(Some(consumed), available, direction)
            })
    }

    pub fn set_viewport(&self, w: f32, h: f32) {
        let w = w.max(0.0);
        let h = h.max(0.0);
        let changed = (self.vp_w.get() - w).abs() > 0.5 || (self.vp_h.get() - h).abs() > 0.5;
        if changed {
            self.vp_w.set(w);
            self.vp_h.set(h);
            self.clamp();
        }
    }
    pub fn set_content(&self, w: f32, h: f32) {
        let w = w.max(0.0);
        let h = h.max(0.0);
        let changed = (self.c_w.get() - w).abs() > 0.5 || (self.c_h.get() - h).abs() > 0.5;
        if changed {
            self.c_w.set(w);
            self.c_h.set(h);
            self.clamp();
        }
    }
    pub fn set_offset_xy(&self, x: f32, y: f32) {
        let max_x = (self.c_w.get() - self.vp_w.get()).max(0.0);
        let max_y = (self.c_h.get() - self.vp_h.get()).max(0.0);
        self.off_x.set(clamp_offset(x, max_x));
        self.off_y.set(clamp_offset(y, max_y));
    }
    fn clamp(&self) {
        let max_x = (self.c_w.get() - self.vp_w.get()).max(0.0);
        let max_y = (self.c_h.get() - self.vp_h.get()).max(0.0);
        self.off_x.update(|x| *x = clamp_offset(*x, max_x));
        self.off_y.update(|y| *y = clamp_offset(*y, max_y));
    }
    pub fn get(&self) -> (f32, f32) {
        (self.off_x.get(), self.off_y.get())
    }

    /// Apply a scroll delta from real user input; pre-empts any in-flight
    /// fling. See [`ScrollState::scroll_immediate`].
    pub fn scroll_immediate(&self, d: Vec2) -> Vec2 {
        self.apply_delta(d, DeltaVelocity::User)
    }

    /// Apply leftover from a nested child without cancelling this container's
    /// own fling. See [`ScrollState::scroll_nested`].
    pub fn scroll_nested(&self, d: Vec2) -> Vec2 {
        self.apply_delta(d, DeltaVelocity::Nested)
    }

    /// Source-aware delta application; wheel deltas never seed a fling.
    pub fn apply_delta_with_source(&self, d: Vec2, source: ScrollSource) -> Vec2 {
        let mode = if source == ScrollSource::Wheel {
            DeltaVelocity::Wheel
        } else {
            DeltaVelocity::User
        };
        self.apply_delta(d, mode)
    }

    fn apply_delta(&self, d: Vec2, mode: DeltaVelocity) -> Vec2 {
        let d = Vec2 {
            x: if d.x.is_finite() { d.x } else { 0.0 },
            y: if d.y.is_finite() { d.y } else { 0.0 },
        };
        let max_x = (self.c_w.get() - self.vp_w.get()).max(0.0);
        let max_y = (self.c_h.get() - self.vp_h.get()).max(0.0);
        let (bx, by) = (self.off_x.get(), self.off_y.get());

        let nx = clamp_offset(bx + d.x, max_x);
        let ny = clamp_offset(by + d.y, max_y);
        self.off_x.set(nx);
        self.off_y.set(ny);
        let (cx, cy) = (nx - bx, ny - by);

        let mut px = self.physics_x.borrow_mut();
        let mut py = self.physics_y.borrow_mut();
        match mode {
            DeltaVelocity::User => {
                self.nested_fling.cancel();
                px.record_user_input(cx);
                py.record_user_input(cy);
            }
            DeltaVelocity::Nested => {
                px.record_nested_input(cx);
                py.record_nested_input(cy);
            }
            DeltaVelocity::Wheel => {
                self.nested_fling.cancel();
                px.clear_velocity();
                py.clear_velocity();
            }
        }
        drop((px, py));

        Vec2 {
            x: d.x - cx,
            y: d.y - cy,
        }
    }

    /// Seed a fling from a velocity (px/s) on both axes.
    pub fn fling(&self, velocity: Vec2) {
        let direction = self.direction();
        self.start_fling(Some(Vec2::ZERO), direction(velocity), direction);
    }

    fn start_fling(
        &self,
        consumed: Option<Vec2>,
        velocity: Vec2,
        direction: impl Fn(Vec2) -> Vec2,
    ) -> Vec2 {
        self.nested_fling
            .start(&self.parent.current, consumed, velocity, |v| {
                let max_x = (self.c_w.get() - self.vp_w.get()).max(0.0);
                let max_y = (self.c_h.get() - self.vp_h.get()).max(0.0);
                let v = direction(v);
                direction(Vec2 {
                    x: self
                        .physics_x
                        .borrow_mut()
                        .launch(v.x, self.off_x.get(), max_x),
                    y: self
                        .physics_y
                        .borrow_mut()
                        .launch(v.y, self.off_y.get(), max_y),
                })
            })
    }

    /// Feed leftover (after the nested parent chain) into rubber-band overscroll.
    pub fn apply_overscroll(&self, d: Vec2) -> Vec2 {
        let max_x = (self.c_w.get() - self.vp_w.get()).max(0.0);
        let max_y = (self.c_h.get() - self.vp_h.get()).max(0.0);
        let (bx, by) = (self.off_x.get(), self.off_y.get());

        let lx = os_scroll_axis(
            &self.off_x,
            &self.os_x,
            self.overscroll_enabled.get(),
            max_x,
            bx,
            d.x,
            &self.physics_x,
        );
        let ly = os_scroll_axis(
            &self.off_y,
            &self.os_y,
            self.overscroll_enabled.get(),
            max_y,
            by,
            d.y,
            &self.physics_y,
        );
        Vec2 { x: lx, y: ly }
    }
    pub fn tick(&self) -> bool {
        let now = Instant::now();
        let dt = (now - self.prev_tick.get()).as_secs_f32().min(0.1);
        self.prev_tick.set(now);

        if self.overscroll_enabled.get() && !self.physics_x.borrow().is_dragging() {
            let dx = tick_os_axis(&self.os_x, true, dt);
            let dy = tick_os_axis(&self.os_y, true, dt);
            if dx || dy {
                return true;
            }
        }

        let max_x = (self.c_w.get() - self.vp_w.get()).max(0.0);
        let max_y = (self.c_h.get() - self.vp_h.get()).max(0.0);
        let (bx, by) = (self.off_x.get(), self.off_y.get());

        let mut px = self.physics_x.borrow_mut();
        let mut py = self.physics_y.borrow_mut();
        let new_x = px.tick_integrate(bx, 0.0, max_x);
        let new_y = py.tick_integrate(by, 0.0, max_y);
        let running = px.animating || py.animating;
        let clamped_x = px.take_clamped_velocity();
        let clamped_y = py.take_clamped_velocity();
        drop((px, py));
        if let Some(v) = new_x {
            self.off_x.set(v);
        }
        if let Some(v) = new_y {
            self.off_y.set(v);
        }
        if running {
            request_frame();
        }
        self.nested_fling.update(
            &self.parent.current,
            self.direction()(Vec2 {
                x: clamped_x.unwrap_or(0.0),
                y: clamped_y.unwrap_or(0.0),
            }),
            running,
        );
        running
    }

    pub fn show_scrollbar(&self) -> bool {
        self.show_scrollbar.get()
    }

    pub fn to_binding(&self) -> ScrollBinding {
        let this = Rc::new(self.clone());
        let direction = self.direction();
        let c_on_scroll_with_source = {
            let state = Rc::clone(&this.parent.current);
            let this = Rc::clone(&this);
            scroll_handler(move |d, source| {
                let available = run_pre_scroll(&state, d);
                let result = direction(this.apply_delta_with_source(direction(available), source));
                // Post-scroll reports only what this node consumed.
                let consumed = available - result;
                let after_parent =
                    run_post_scroll(&state, consumed, result, NestedScrollSource::UserInput);
                // The rubber band lives in offset space.
                direction(this.apply_overscroll(direction(after_parent)))
            })
        };
        let c_on_scroll = {
            let source_aware = Rc::clone(&c_on_scroll_with_source);
            Rc::new(move |d: Vec2| source_aware(d, ScrollSource::Touch))
        } as Rc<dyn Fn(Vec2) -> Vec2>;
        let c_set_vw = {
            let this = Rc::clone(&this);
            Rc::new(move |w: f32| this.set_viewport(w, this.vp_h.get()))
        };
        let c_set_vh = {
            let this = Rc::clone(&this);
            Rc::new(move |h: f32| this.set_viewport(this.vp_w.get(), h))
        };
        let c_get_vw = {
            let this = Rc::clone(&this);
            Rc::new(move || this.vp_w.get())
        };
        let c_get_vh = {
            let this = Rc::clone(&this);
            Rc::new(move || this.vp_h.get())
        };
        let c_set_cw = {
            let this = Rc::clone(&this);
            Rc::new(move |w: f32| this.set_content(w, this.c_h.get()))
        };
        let c_set_ch = {
            let this = Rc::clone(&this);
            Rc::new(move |h: f32| this.set_content(this.c_w.get(), h))
        };
        let c_get_xy = {
            let this = Rc::clone(&this);
            Rc::new(move || {
                let (ox, oy) = this.get();
                let (osx, osy) = this.overscroll_offset();
                (ox + osx, oy + osy)
            })
        };
        let c_set_xy = {
            let this = Rc::clone(&this);
            Rc::new(move |x: f32, y: f32| this.set_offset_xy(x, y))
        };
        let c_tick = {
            let this = Rc::clone(&this);
            Rc::new(move || {
                this.tick();
            })
        };
        ScrollBinding::Both(ScrollBothBinding {
            on_scroll_stopped: Some(Rc::new(move |v| {
                this.start_fling(None, v, direction);
            })),
            on_scroll: Some(c_on_scroll),
            on_scroll_with_source: Some(c_on_scroll_with_source),
            set_viewport_width: Some(c_set_vw),
            set_viewport_height: Some(c_set_vh),
            get_viewport_width: Some(c_get_vw),
            get_viewport_height: Some(c_get_vh),
            set_content_width: Some(c_set_cw),
            set_content_height: Some(c_set_ch),
            get_offset_xy: Some(c_get_xy),
            set_offset_xy: Some(c_set_xy),
            reversed_x: self.reversed_x.get(),
            reversed_y: self.reversed_y.get(),
            show_scrollbar: self.show_scrollbar(),
            tick: Some(c_tick),
            set_nested_scroll_parent: Some(self.parent.binding()),
        })
    }
}

pub fn run_pre_scroll(conn: &RefCell<Option<NestedScrollConnection>>, d: Vec2) -> Vec2 {
    if let Some(ref parent) = *conn.borrow() {
        let consumed = parent.dispatch_pre_scroll(d, NestedScrollSource::UserInput);
        d - consumed
    } else {
        d
    }
}

/// Dispatch leftover scroll to the parent chain and return what remains after
/// the chain's consumption. `consumed` is the amount already consumed before
/// reaching this helper (by pre-scroll and by this scroller).
pub fn run_post_scroll(
    connection: &RefCell<Option<NestedScrollConnection>>,
    consumed: Vec2,
    available: Vec2,
    source: NestedScrollSource,
) -> Vec2 {
    if let Some(ref parent) = *connection.borrow() {
        let added = parent.dispatch_post_scroll(consumed, available, source);
        available - added
    } else {
        available
    }
}

/// Compatibility wrapper for callers that have no consumption to report.
pub fn run_post_scroll_zero(
    connection: &RefCell<Option<NestedScrollConnection>>,
    available: Vec2,
) -> Vec2 {
    run_post_scroll(
        connection,
        Vec2::ZERO,
        available,
        NestedScrollSource::UserInput,
    )
}

#[cfg(test)]
mod fling_tests {
    use super::*;

    const FRAME: web_time::Duration = web_time::Duration::from_millis(16);

    fn seeded() -> ScrollState {
        let st = ScrollState::new();
        st.set_viewport_height(100.0);
        st.set_content_height(4000.0);
        st
    }

    /// Advance one 60Hz frame. The physics derives `dt` from the wall clock, so
    /// a test that never advances real time cannot observe fling integration at
    /// all and would pass even with the double-count restored.
    fn frame() {
        std::thread::sleep(FRAME);
    }

    /// A sustained drag must move the surface by the input and nothing more.
    /// This is the regression: the per-frame integrator used to run on the same
    /// frames that applied the drag delta, so travel was roughly doubled.
    #[test]
    fn drag_does_not_double_count() {
        let st = seeded();
        let (frames, step) = (10, 30.0);
        for _ in 0..frames {
            st.scroll_immediate(step);
            frame();
            st.tick();
        }
        let expected = step * frames as f32;
        assert!(
            (st.get() - expected).abs() < 1.0,
            "drag of {expected} over {frames} frames moved {}",
            st.get()
        );
    }

    /// Once input stops arriving the stored velocity must carry the surface on
    /// as a fling, so a flick still coasts.
    #[test]
    fn fling_continues_after_input_stops() {
        let st = seeded();
        st.scroll_immediate(200.0);
        frame();
        st.tick();
        let at_release = st.get();
        let mut coasted = 0.0;
        for _ in 0..10 {
            frame();
            if st.tick() {
                coasted += 1.0;
            }
        }
        assert!(coasted > 0.0, "fling stopped immediately after release");
        assert!(st.get() > at_release, "fling must travel further");
    }

    /// The first frame after release must continue at roughly the speed the
    /// finger was moving. A lurch here reads as a jitter kick: the integrator
    /// used to bail out before sampling the clock, so `last_t` went stale for
    /// the whole drag and all of it landed in one frame.
    #[test]
    fn release_is_continuous_with_the_drag() {
        for step in [8.0f32, 30.0, 70.0] {
            let st = seeded();
            for _ in 0..10 {
                st.scroll_immediate(step);
                frame();
                st.tick();
            }
            let released = st.get();
            frame();
            st.tick();
            let first = st.get() - released;
            assert!(
                (first - step).abs() < step * 0.25,
                "drag at {step}px/frame released into a {first}px step"
            );
        }
    }

    /// A drag landing mid-fling follows the finger instead of being yanked by
    /// the stale velocity.
    #[test]
    fn drag_cancels_stale_fling_direction() {
        let st = seeded();
        for _ in 0..6 {
            st.scroll_immediate(200.0);
            frame();
            st.tick();
        }
        let before = st.get();
        for _ in 0..6 {
            st.scroll_immediate(-20.0);
            frame();
            st.tick();
        }
        assert!(
            st.get() < before,
            "reverse drag must win over the old fling ({} -> {})",
            before,
            st.get()
        );
    }

    /// A parent handed leftover by a child must still be able to fling.
    #[test]
    fn parent_flings_after_taking_child_leftover() {
        let st = seeded();
        let conn = st.connection();
        let consumed = conn.dispatch_post_scroll(
            Vec2::ZERO,
            Vec2 { x: 0.0, y: 200.0 },
            NestedScrollSource::UserInput,
        );
        // `on_post_scroll` reports what THIS container consumed.
        assert!(
            (consumed.y - 200.0).abs() < 0.001,
            "consumed {}",
            consumed.y
        );
        assert!(st.get() > 0.0, "parent scrolled");
        assert!(st.physics.borrow().is_animating(), "parent has velocity");
        frame();
        st.tick();
        let before_coast = st.get();
        frame();
        st.tick();
        assert!(
            st.get() > before_coast,
            "parent must coast: nested velocity reached the driven physics"
        );
    }

    /// A brief pause before lifting (a dropped frame on a busy screen) must
    /// still coast. Compose keeps samples for a 100ms horizon; the old 40ms
    /// cutoff killed the fling here, which read as random loss of inertia.
    #[test]
    fn fling_survives_short_pause_before_lift() {
        struct TouchGuard;
        impl Drop for TouchGuard {
            fn drop(&mut self) {
                set_touch_gesture_active(false);
            }
        }
        let _guard = TouchGuard;
        set_touch_gesture_active(true);

        let st = seeded();
        for _ in 0..8 {
            st.scroll_immediate(30.0);
            frame();
            st.tick();
        }
        let at_release = st.get();

        std::thread::sleep(web_time::Duration::from_millis(60));
        set_touch_gesture_active(false);
        st.tick();

        let mut coasted = false;
        for _ in 0..8 {
            frame();
            if st.tick() {
                coasted = true;
            }
        }
        assert!(coasted, "a 60ms pause before lift must still coast");
        assert!(
            st.get() > at_release,
            "fling must travel further after release"
        );
    }

    /// Reference values computed independently from Compose's
    /// `FlingCalculator` (friction 0.015): these pin the port's math.
    #[test]
    fn fling_params_match_compose_fling_calculator() {
        let (distance, duration_ns) = fling_params(2000.0, 2.75);
        assert!((distance - 307.4).abs() < 2.0, "distance {distance}");
        assert!(
            (duration_ns as f64 / 1.0e6 - 439.0).abs() < 6.0,
            "duration {}ms",
            duration_ns as f64 / 1.0e6
        );
        let (distance, duration_ns) = fling_params(500.0, 2.75);
        assert!((distance - 27.7).abs() < 1.0, "distance {distance}");
        assert!(
            (duration_ns as f64 / 1.0e6 - 158.0).abs() < 4.0,
            "duration {}ms",
            duration_ns as f64 / 1.0e6
        );
        let (distance, _) = fling_params(-2000.0, 2.75);
        assert!((distance + 307.4).abs() < 2.0, "signed distance {distance}");
    }

    #[test]
    fn spline_fling_travels_toward_velocity_and_settles() {
        let density = crate::locals::effective_density_scale();
        let (expected, _) = fling_params(2000.0, density);
        let mut p = ScrollPhysics::new();
        let mut current = 1000.0f32;
        p.set_fling_velocity(2000.0);
        let mut previous = current;
        let mut steps = 0;
        while let Some(next) = p.tick_integrate(current, 0.0, 100_000.0) {
            assert!(
                next >= previous,
                "fling must not reverse: {previous} -> {next}"
            );
            previous = next;
            current = next;
            steps += 1;
            assert!(steps < 400, "fling must settle");
            std::thread::sleep(web_time::Duration::from_millis(4));
        }
        assert!(
            (current - (1000.0 + expected.abs())).abs() < 2.0,
            "settled at {current}, expected {}",
            1000.0 + expected.abs()
        );
        assert!(!p.is_animating());
    }

    #[test]
    fn release_seed_prefers_drag_delta_over_gesture_velocity() {
        let st = seeded();
        for _ in 0..6 {
            st.scroll_immediate(10.0);
            frame();
            st.tick();
        }
        let sampled = st
            .physics
            .borrow()
            .samples
            .estimate()
            .expect("drag samples recorded");
        let at_release = st.get();
        let returned = st.physics.borrow_mut().launch(60_000.0, at_release, 3900.0);
        assert_eq!(returned, 0.0, "release fling must start");
        let seed = st.physics.borrow().vel;
        assert!(
            seed <= sampled.abs() + 1.0,
            "seed {seed} must follow the drag delta {sampled}, not the gesture velocity"
        );
        assert!(seed < 60_000.0, "gesture velocity must not seed the spline");
    }

    #[test]
    fn release_fling_is_capped_at_8000_px_per_second() {
        let st = seeded();
        for _ in 0..6 {
            st.scroll_immediate(400.0);
            frame();
            st.tick();
        }
        let at_release = st.get();
        let returned = st.physics.borrow_mut().launch(60_000.0, at_release, 3900.0);
        assert_eq!(returned, 0.0, "release fling must start");
        let seed = st.physics.borrow().vel;
        assert!(
            seed <= 8000.0 + 0.1,
            "seed {seed} exceeds the 8000 px/s cap the app has always used"
        );
    }

    #[test]
    fn spline_fling_negative_velocity_travels_backwards() {
        let mut p = ScrollPhysics::new();
        let mut current = 5000.0f32;
        p.set_fling_velocity(-2000.0);
        let mut previous = current;
        let mut steps = 0;
        while let Some(next) = p.tick_integrate(current, 0.0, 100_000.0) {
            assert!(
                next <= previous,
                "fling must not reverse: {previous} -> {next}"
            );
            previous = next;
            current = next;
            steps += 1;
            assert!(steps < 400, "fling must settle");
            std::thread::sleep(web_time::Duration::from_millis(4));
        }
        assert!(
            current < 5000.0 - 100.0,
            "must travel backwards, at {current}"
        );
        assert!(!p.is_animating());
    }
}
