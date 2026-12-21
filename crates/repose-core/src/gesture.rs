use crate::animation::{AnimatedValue, AnimationSpec};
use crate::frame_clock::request_frame;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use web_time::Instant;

#[derive(Clone, Default)]
pub struct VelocityTracker1D {
    samples: std::collections::VecDeque<(Instant, f32)>,
}

impl VelocityTracker1D {
    pub fn clear(&mut self) {
        self.samples.clear();
    }

    pub fn add(&mut self, time: Instant, position: f32) {
        if !position.is_finite() {
            return;
        }
        if let Some(&(last, _)) = self.samples.back() {
            if time < last || (time - last).as_millis() > 40 {
                self.clear();
            } else if time == last {
                self.samples.pop_back();
            }
        }
        while self.samples.len() >= 20
            || self
                .samples
                .front()
                .is_some_and(|(t, _)| (time - *t).as_millis() > 100)
        {
            self.samples.pop_front();
        }
        self.samples.push_back((time, position));
    }

    pub fn velocity(&self, release: Instant) -> f32 {
        if self
            .samples
            .back()
            .is_none_or(|(last, _)| release.saturating_duration_since(*last).as_millis() > 40)
        {
            return 0.0;
        }
        self.estimate().unwrap_or_default()
    }

    pub(crate) fn estimate(&self) -> Option<f32> {
        let &(last, position) = self.samples.back()?;
        let n = self.samples.len() as f64;
        let (mut t, mut tt, mut ttt, mut tttt, mut y, mut ty, mut tty) =
            (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for &(time, value) in &self.samples {
            let x = -(last - time).as_secs_f64() * 1000.0;
            let v = f64::from(value) - f64::from(position);
            let xx = x * x;
            t += x;
            tt += xx;
            ttt += xx * x;
            tttt += xx * xx;
            y += v;
            ty += x * v;
            tty += xx * v;
        }
        let a = tt - t * t / n;
        if a <= f64::EPSILON {
            return None;
        }
        let b = ttt - t * tt / n;
        let c = tttt - tt * tt / n;
        let d = ty - t * y / n;
        let e = tty - tt * y / n;
        let determinant = a * c - b * b;
        let slope = if n > 2.0 && determinant > a * c * 1e-12 {
            (d * c - b * e) / determinant
        } else {
            d / a
        };
        let velocity = (slope * 1000.0) as f32;
        velocity.is_finite().then_some(velocity)
    }
}

pub fn maximum_fling_velocity() -> f32 {
    if cfg!(any(target_os = "android", target_arch = "wasm32")) {
        crate::Dp(8000.0).to_px().0
    } else {
        f32::MAX
    }
}

/// Axis for drag/swipe gestures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DragOrientation {
    Horizontal,
    Vertical,
}

/// Configuration for a [`SwipeableState`].
#[derive(Clone)]
pub struct SwipeableConfig {
    /// How the offset animates to the target anchor on release.
    pub animation_spec: AnimationSpec,
    /// Legacy fractional positional threshold (0.0–1.0 of the anchor gap),
    /// used when `positional_threshold_px` is `None`.
    pub positional_threshold: f32,
    /// Absolute positional threshold in px as a function of the anchor gap
    /// (Compose `computeTarget` positional threshold). Takes precedence over
    /// the fractional threshold when set.
    pub positional_threshold_px: Option<Rc<dyn Fn(f32) -> f32>>,
    /// Velocity threshold in px/s. At or above it, the target is the closest
    /// anchor in the velocity direction.
    pub velocity_threshold: f32,
    /// Cap applied to tracked fling velocity in px/s.
    pub max_fling_velocity: f32,
    /// Distance in px the pointer must travel before a drag starts.
    pub touch_slop_px: f32,
    /// When true, drag deltas and offsets are logical (negated for RTL).
    pub reverse_direction: bool,
    /// Maximum offset past the first/last anchor (resistance). 0 = no limit.
    pub max_overshoot: f32,
}

impl Default for SwipeableConfig {
    fn default() -> Self {
        Self {
            animation_spec: AnimationSpec::tween(
                web_time::Duration::from_millis(300),
                crate::animation::Easing::FastOutSlowIn,
            ),
            positional_threshold: 0.5,
            positional_threshold_px: None,
            velocity_threshold: f32::MAX,
            max_fling_velocity: maximum_fling_velocity(),
            touch_slop_px: crate::units::Dp(18.0).to_px().0,
            reverse_direction: false,
            max_overshoot: 0.0,
        }
    }
}

#[derive(Default)]
struct SwipeDrag {
    pointer_id: Option<u64>,
    last: f32,
    active: bool,
    samples: VelocityTracker1D,
}

/// A generic swipeable state that tracks an animated offset and settles on
/// anchors with Compose `AnchoredDraggable` computeTarget semantics.
pub struct SwipeableState<T: Clone + PartialEq + 'static> {
    anim: Rc<RefCell<AnimatedValue<f32>>>,
    anchors: Rc<RefCell<Vec<(f32, T)>>>,
    config: Rc<RefCell<SwipeableConfig>>,
    confirm: Rc<RefCell<Option<Rc<dyn Fn(&T) -> bool>>>>,
    settled: Rc<RefCell<T>>,
    target: Rc<RefCell<T>>,
    drag: Rc<RefCell<SwipeDrag>>,
}

impl<T: Clone + PartialEq + 'static> SwipeableState<T> {
    pub fn new(anchors: Vec<(f32, T)>, config: SwipeableConfig) -> Self {
        assert!(
            !anchors.is_empty(),
            "SwipeableState requires at least one anchor"
        );
        let initial = anchors[0].1.clone();
        Self::new_with_initial(anchors, config, initial)
    }

    pub fn new_with_initial(anchors: Vec<(f32, T)>, config: SwipeableConfig, initial: T) -> Self {
        assert!(
            !anchors.is_empty(),
            "SwipeableState requires at least one anchor"
        );
        let mut anchors = anchors;
        anchors.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let initial_offset = anchors
            .iter()
            .find(|(_, v)| *v == initial)
            .map(|(o, _)| *o)
            .unwrap_or(anchors[0].0);
        Self {
            anim: Rc::new(RefCell::new(AnimatedValue::new(
                initial_offset,
                config.animation_spec,
            ))),
            anchors: Rc::new(RefCell::new(anchors)),
            config: Rc::new(RefCell::new(config)),
            confirm: Rc::new(RefCell::new(None)),
            settled: Rc::new(RefCell::new(initial.clone())),
            target: Rc::new(RefCell::new(initial)),
            drag: Rc::new(RefCell::new(SwipeDrag::default())),
        }
    }

    fn sign(&self) -> f32 {
        if self.config.borrow().reverse_direction {
            -1.0
        } else {
            1.0
        }
    }

    fn logical_x(&self, pos: crate::Vec2) -> f32 {
        self.sign() * pos.x
    }

    fn confirmed(&self, value: &T) -> bool {
        match &*self.confirm.borrow() {
            Some(f) => f(value),
            None => true,
        }
    }

    /// Current animated offset in logical px. Call every frame that needs
    /// the value. Requests a re-draw while the animation is still running.
    pub fn offset(&self) -> f32 {
        let value = {
            let mut anim = self.anim.borrow_mut();
            if anim.update() {
                request_frame();
            }
            *anim.get()
        };
        if self.drag.borrow().pointer_id.is_none() && !self.anim.borrow().is_animating() {
            let target = self.target.borrow().clone();
            if let Some(off) = self.anchor_offset(&target)
                && (value - off).abs() <= 0.5
            {
                *self.settled.borrow_mut() = target;
            }
        }
        value
    }

    /// Whether a drag is currently being tracked past slop.
    pub fn is_dragging(&self) -> bool {
        self.drag.borrow().active
    }

    /// The anchor value nearest the current offset.
    pub fn current_value(&self) -> T {
        let off = *self.anim.borrow().get();
        self.nearest_anchor(off).1
    }

    /// The last anchor the offset settled at.
    pub fn settled_value(&self) -> T {
        self.settled.borrow().clone()
    }

    /// The anchor the offset is currently animating (or dragging) toward.
    pub fn target_value(&self) -> T {
        self.target.borrow().clone()
    }

    /// All registered `(offset, value)` anchors in order.
    pub fn anchors(&self) -> Vec<(f32, T)> {
        self.anchors.borrow().iter().cloned().collect()
    }

    /// Offset registered for an anchor value, if present.
    pub fn anchor_offset(&self, value: &T) -> Option<f32> {
        self.anchors
            .borrow()
            .iter()
            .find(|(_, v)| v == value)
            .map(|(o, _)| *o)
    }

    /// Replace the config in place (thresholds, specs, direction).
    pub fn set_config(&self, config: SwipeableConfig) {
        *self.config.borrow_mut() = config;
    }

    /// Install a veto consulted whenever a new target anchor is chosen.
    pub fn set_confirm_target(&self, confirm: Option<Rc<dyn Fn(&T) -> bool>>) {
        *self.confirm.borrow_mut() = confirm;
    }

    /// Replace anchors in place, preserving the animation and target where
    /// possible (Compose `updateAnchors`): the requested target wins when
    /// present, then the previous target, then the settled value, else the
    /// first anchor.
    pub fn update_anchors(&self, new_anchors: Vec<(f32, T)>, new_target: Option<T>) {
        assert!(
            !new_anchors.is_empty(),
            "SwipeableState requires at least one anchor"
        );
        if self.anchors() == new_anchors
            && new_target
                .as_ref()
                .is_none_or(|t| *t == *self.target.borrow())
        {
            return;
        }
        let old_target = self.target.borrow().clone();
        let old_settled = self.settled.borrow().clone();
        let mut sorted = new_anchors;
        sorted.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let has = |v: &T| sorted.iter().any(|(_, x)| x == v);
        let desired = new_target
            .filter(|t| has(t))
            .or_else(|| has(&old_target).then_some(old_target))
            .or_else(|| has(&old_settled).then_some(old_settled.clone()))
            .unwrap_or_else(|| sorted[0].1.clone());
        *self.anchors.borrow_mut() = sorted;
        *self.target.borrow_mut() = desired.clone();
        if self.drag.borrow().pointer_id.is_some() {
            let value = *self.anim.borrow().get();
            let clamped = self.clamp_offset(value);
            self.anim.borrow_mut().snap_to(clamped);
        } else if let Some(off) = self.anchor_offset(&desired) {
            if self.anim.borrow().is_animating() {
                let vel = self.anim.borrow().current_velocity();
                self.anim
                    .borrow_mut()
                    .set_target_with_velocity_value(off, vel);
            } else {
                self.anim.borrow_mut().snap_to(off);
                *self.settled.borrow_mut() = desired;
            }
        }
        request_frame();
    }

    /// Snap to an absolute logical offset instantly (used during active drag).
    pub fn snap_to(&self, off: f32) {
        let clamped = self.clamp_offset(off);
        self.anim.borrow_mut().snap_to(clamped);
        let nearest = self.nearest_anchor(clamped).1;
        *self.settled.borrow_mut() = nearest.clone();
        *self.target.borrow_mut() = nearest;
        request_frame();
    }

    /// Snap instantly to the anchor for `value` (Compose `snapTo`).
    pub fn snap_to_value(&self, value: &T) {
        if !self.confirmed(value) {
            return;
        }
        if let Some(off) = self.anchor_offset(value) {
            *self.drag.borrow_mut() = SwipeDrag::default();
            self.anim.borrow_mut().snap_to(off);
            *self.settled.borrow_mut() = value.clone();
            *self.target.borrow_mut() = value.clone();
            request_frame();
        }
    }

    /// Animate to the offset corresponding to a target value, carrying the
    /// current animation velocity into the new target.
    pub fn animate_to(&self, value: &T) {
        if !self.confirmed(value) {
            return;
        }
        if let Some(off) = self.anchor_offset(value) {
            *self.target.borrow_mut() = value.clone();
            let vel = self.anim.borrow().current_velocity();
            self.anim
                .borrow_mut()
                .set_target_with_velocity_value(off, vel);
            request_frame();
        }
    }

    /// Returns true if the settle animation is still running.
    pub fn is_animating(&self) -> bool {
        self.anim.borrow().is_animating()
    }

    /// Begin tracking a pointer at a physical window position. A second
    /// simultaneous pointer is ignored. Dragging starts immediately when an
    /// animation is running, otherwise after touch slop.
    pub fn on_pointer_down_at(&self, pos: crate::Vec2, pointer_id: u64) {
        self.offset();
        let mut drag = self.drag.borrow_mut();
        if drag.pointer_id.is_some() {
            return;
        }
        let was_animating = self.anim.borrow().is_animating();
        let base = *self.anim.borrow().get();
        if was_animating {
            self.anim.borrow_mut().snap_to(base);
        }
        drag.pointer_id = Some(pointer_id);
        let x = self.logical_x(pos);
        drag.last = x;
        drag.active = was_animating;
        drag.samples.clear();
        drag.samples.add(crate::animation::now(), x);
    }

    /// Feed a pointer move. Returns true once the drag is past slop and the
    /// offset is being driven by the pointer.
    pub fn on_pointer_move_at(&self, pos: crate::Vec2, pointer_id: u64) -> bool {
        let slop = self.config.borrow().touch_slop_px;
        let mut drag = self.drag.borrow_mut();
        if drag.pointer_id != Some(pointer_id) {
            return false;
        }
        let x = self.logical_x(pos);
        drag.samples.add(crate::animation::now(), x);
        let mut delta = x - drag.last;
        if !drag.active {
            if delta == 0.0 || delta.abs() < slop {
                return false;
            }
            delta -= slop.copysign(delta);
            drag.active = true;
        }
        drag.last = x;
        let new_offset = *self.anim.borrow().get() + delta;
        drop(drag);
        let clamped = self.clamp_offset(new_offset);
        self.anim.borrow_mut().snap_to(clamped);
        request_frame();
        true
    }

    /// End the drag for `pointer_id`, settling via Compose `computeTarget`.
    pub fn on_pointer_up_at(&self, _pos: crate::Vec2, pointer_id: u64) {
        self.finish_drag(pointer_id, false);
    }

    /// Cancel the drag for `pointer_id`, settling with zero velocity.
    pub fn on_pointer_cancel_at(&self, _pos: crate::Vec2, pointer_id: u64) {
        self.finish_drag(pointer_id, true);
    }

    fn finish_drag(&self, pointer_id: u64, cancelled: bool) {
        let (active, vel) = {
            let mut drag = self.drag.borrow_mut();
            if drag.pointer_id != Some(pointer_id) {
                return;
            }
            let cap = self.config.borrow().max_fling_velocity.max(0.0);
            let vel = if cancelled {
                0.0
            } else {
                drag.samples
                    .velocity(crate::animation::now())
                    .clamp(-cap, cap)
            };
            let active = drag.active;
            *drag = SwipeDrag::default();
            (active, vel)
        };
        if !active {
            request_frame();
            return;
        }
        let off = *self.anim.borrow().get();
        let (target_off, target_value) = self.compute_target(off, vel);
        let (target_off, target_value) = if self.confirmed(&target_value) {
            (target_off, target_value)
        } else {
            let settled = self.settled.borrow().clone();
            (self.anchor_offset(&settled).unwrap_or(off), settled)
        };
        *self.target.borrow_mut() = target_value;
        self.anim
            .borrow_mut()
            .set_target_with_velocity_value(target_off, vel);
        request_frame();
    }

    /// Legacy axis-only entry points (single-pointer, id 0).
    pub fn on_pointer_down(&self, axis_pos: f32) {
        self.on_pointer_down_at(
            crate::geometry::Vec2 {
                x: axis_pos,
                y: 0.0,
            },
            0,
        );
    }

    pub fn on_pointer_move(&self, axis_pos: f32) {
        self.on_pointer_move_at(
            crate::geometry::Vec2 {
                x: axis_pos,
                y: 0.0,
            },
            0,
        );
    }

    pub fn on_pointer_up(&self) {
        self.finish_drag(0, false);
    }

    pub fn on_pointer_cancel(&self) {
        self.on_pointer_cancel_at(crate::geometry::Vec2 { x: 0.0, y: 0.0 }, 0);
    }

    fn clamp_offset(&self, off: f32) -> f32 {
        let anchors = self.anchors.borrow();
        let min = anchors.first().map(|(o, _)| *o).unwrap_or(0.0);
        let max = anchors.last().map(|(o, _)| *o).unwrap_or(0.0);
        let overshoot = self.config.borrow().max_overshoot;
        off.clamp(min - overshoot, max + overshoot)
    }

    fn nearest_anchor(&self, off: f32) -> (f32, T) {
        let anchors = self.anchors.borrow();
        let mut best: Option<(f32, T)> = None;
        let mut best_distance = f32::INFINITY;
        for (anchor_off, value) in anchors.iter() {
            let distance = (off - *anchor_off).abs();
            if distance <= best_distance {
                best_distance = distance;
                best = Some((*anchor_off, value.clone()));
            }
        }
        best.unwrap_or_else(|| (off, self.settled.borrow().clone()))
    }

    fn compute_target(&self, off: f32, vel: f32) -> (f32, T) {
        let config = self.config.borrow();
        anchored_drag_target(
            &self.anchors.borrow(),
            off,
            vel,
            config.velocity_threshold,
            |distance| match &config.positional_threshold_px {
                Some(f) => f(distance),
                None => distance * config.positional_threshold,
            },
        )
        .cloned()
        .unwrap_or_else(|| (off, self.settled.borrow().clone()))
    }
}

pub fn anchored_drag_target<T>(
    anchors: &[(f32, T)],
    offset: f32,
    velocity: f32,
    velocity_threshold: f32,
    positional_threshold: impl FnOnce(f32) -> f32,
) -> Option<&(f32, T)> {
    let nearest = |direction: Option<bool>| {
        anchors
            .iter()
            .rev()
            .filter(|(position, _)| match direction {
                Some(true) => *position >= offset,
                Some(false) => *position <= offset,
                None => true,
            })
            .min_by(|a, b| (a.0 - offset).abs().total_cmp(&(b.0 - offset).abs()))
    };
    if velocity == 0.0 || !velocity.is_finite() {
        return nearest(None);
    }
    let forward = velocity > 0.0;
    let Some(end) = nearest(Some(forward)) else {
        return nearest(None);
    };
    if velocity.abs() >= velocity_threshold.abs() {
        return Some(end);
    }
    let start = nearest(Some(!forward)).unwrap_or(end);
    let threshold = positional_threshold((end.0 - start.0).abs()).abs();
    Some(if (offset - start.0).abs() >= threshold {
        end
    } else {
        start
    })
}

pub struct DraggableConfig {
    pub orientation: Option<DragOrientation>,
    pub enabled: bool,
    pub reverse_direction: bool,
    pub start_drag_immediately: bool,
    pub slop_px: f32,
}

impl Default for DraggableConfig {
    fn default() -> Self {
        Self {
            orientation: None,
            enabled: true,
            reverse_direction: false,
            start_drag_immediately: false,
            slop_px: 18.0,
        }
    }
}

impl DragOrientation {
    pub fn horizontal() -> DraggableConfig {
        DraggableConfig {
            orientation: Some(DragOrientation::Horizontal),
            ..Default::default()
        }
    }

    pub fn vertical() -> DraggableConfig {
        DraggableConfig {
            orientation: Some(DragOrientation::Vertical),
            ..Default::default()
        }
    }
}

pub struct TransformableState {
    on_transform: Rc<dyn Fn(f32, crate::Vec2, f32)>,
    enabled: Rc<Cell<bool>>,
    lock_rotation_on_zoom_pan: Rc<Cell<bool>>,
    last_pinch: Rc<Cell<Option<Instant>>>,
}

impl TransformableState {
    pub fn new(on_transform: impl Fn(f32, crate::Vec2, f32) + 'static) -> Self {
        Self {
            on_transform: Rc::new(on_transform),
            enabled: Rc::new(Cell::new(true)),
            lock_rotation_on_zoom_pan: Rc::new(Cell::new(false)),
            last_pinch: Rc::new(Cell::new(None)),
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.set(enabled);
    }

    pub fn set_lock_rotation_on_zoom_pan(&self, lock: bool) {
        self.lock_rotation_on_zoom_pan.set(lock);
    }

    pub fn handle_gesture(&self, gesture: &crate::shortcuts::Gesture) -> bool {
        if !self.enabled.get() {
            return false;
        }
        match gesture {
            crate::shortcuts::Gesture::PinchWithCenter {
                delta_scale,
                center,
            } => {
                self.last_pinch.set(Some(Instant::now()));
                // Second argument is the pinch centroid for pinch events
                // (the pan delta for Pan events), so zoom can pivot on the
                // fingers like Compose's TransformableState.
                (self.on_transform)(*delta_scale, *center, 0.0);
                request_frame();
                true
            }
            crate::shortcuts::Gesture::Rotate { delta_rotation, .. } => {
                if self.lock_rotation_on_zoom_pan.get()
                    && let Some(t) = self.last_pinch.get()
                    && t.elapsed().as_millis() < 120
                {
                    return true;
                }
                (self.on_transform)(1.0, crate::Vec2::ZERO, *delta_rotation);
                request_frame();
                true
            }
            crate::shortcuts::Gesture::Pan { delta, .. } => {
                (self.on_transform)(1.0, *delta, 0.0);
                request_frame();
                true
            }
            _ => false,
        }
    }
}

impl Clone for TransformableState {
    fn clone(&self) -> Self {
        Self {
            on_transform: self.on_transform.clone(),
            enabled: self.enabled.clone(),
            lock_rotation_on_zoom_pan: self.lock_rotation_on_zoom_pan.clone(),
            last_pinch: self.last_pinch.clone(),
        }
    }
}

pub type ConfirmValueChange<T> = Rc<dyn Fn(T) -> bool>;

pub struct AnchoredDraggableState<T: Clone + PartialEq + 'static> {
    inner: SwipeableState<T>,
    config: SwipeableConfig,
    confirm_value_change: Rc<RefCell<Option<ConfirmValueChange<T>>>>,
    target: Rc<RefCell<Option<T>>>,
}

impl<T: Clone + PartialEq + 'static> AnchoredDraggableState<T> {
    pub fn new(
        anchors: Vec<(f32, T)>,
        config: SwipeableConfig,
        confirm_value_change: Option<ConfirmValueChange<T>>,
    ) -> Self {
        let target = anchors.first().map(|(_, v)| v.clone());
        let inner = SwipeableState::new(anchors, config.clone());
        if let Some(confirm) = &confirm_value_change {
            let confirm = confirm.clone();
            inner.set_confirm_target(Some(Rc::new(move |v: &T| confirm(v.clone()))));
        }
        Self {
            inner,
            config,
            confirm_value_change: Rc::new(RefCell::new(confirm_value_change)),
            target: Rc::new(RefCell::new(target)),
        }
    }

    pub fn update_anchors(&mut self, anchors: Vec<(f32, T)>) {
        self.inner
            .update_anchors(anchors, self.target.borrow().clone());
        *self.target.borrow_mut() = Some(self.inner.target_value());
    }

    pub fn anchors(&self) -> Vec<(f32, T)> {
        self.inner.anchors()
    }

    pub fn anchor_offset_for(&self, value: &T) -> Option<f32> {
        self.inner.anchor_offset(value)
    }

    pub fn offset(&self) -> f32 {
        self.inner.offset()
    }

    pub fn current_value(&self) -> T {
        self.inner.current_value()
    }

    pub fn target_value(&self) -> Option<T> {
        self.target.borrow().clone()
    }

    pub fn is_animating(&self) -> bool {
        self.inner.is_animating()
    }

    pub fn snap_to(&self, value: &T) {
        if self
            .confirm_value_change
            .borrow()
            .as_ref()
            .is_some_and(|f| !f(value.clone()))
        {
            return;
        }
        if self.inner.anchor_offset(value).is_some() {
            *self.target.borrow_mut() = Some(value.clone());
            self.inner.snap_to_value(value);
        }
    }

    pub fn animate_to(&self, value: &T) {
        if self
            .confirm_value_change
            .borrow()
            .as_ref()
            .is_some_and(|f| !f(value.clone()))
        {
            return;
        }
        *self.target.borrow_mut() = Some(value.clone());
        self.inner.animate_to(value);
    }

    pub fn on_pointer_down(&self, axis_pos: f32) {
        self.inner.on_pointer_down(axis_pos);
    }

    pub fn on_pointer_move(&self, axis_pos: f32) {
        self.inner.on_pointer_move(axis_pos);
    }

    pub fn settled_value(&self) -> T {
        self.inner.settled_value()
    }

    pub fn on_pointer_up(&self) {
        self.inner.on_pointer_up();
        *self.target.borrow_mut() = Some(self.inner.target_value());
    }
}

impl<T: Clone + PartialEq + 'static> Clone for AnchoredDraggableState<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            config: self.config.clone(),
            confirm_value_change: self.confirm_value_change.clone(),
            target: self.target.clone(),
        }
    }
}

impl<T: Clone + PartialEq + 'static> Clone for SwipeableState<T> {
    fn clone(&self) -> Self {
        Self {
            anim: self.anim.clone(),
            anchors: self.anchors.clone(),
            config: self.config.clone(),
            confirm: self.confirm.clone(),
            settled: self.settled.clone(),
            target: self.target.clone(),
            drag: self.drag.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::HitRegion;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn test_transformable_forwards_deltas() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_pan = seen.clone();
        let state = TransformableState::new(move |zoom, pan, rotation| {
            seen_pan.borrow_mut().push((zoom, pan.x, rotation));
        });
        assert!(
            state.handle_gesture(&crate::shortcuts::Gesture::PinchWithCenter {
                delta_scale: 2.0,
                center: crate::Vec2 { x: 1.0, y: 1.0 },
            })
        );
        assert!(state.handle_gesture(&crate::shortcuts::Gesture::Pan {
            delta: crate::Vec2 { x: 3.0, y: 4.0 },
            center: crate::Vec2 { x: 0.0, y: 0.0 },
        }));
        assert!(!state.handle_gesture(&crate::shortcuts::Gesture::SwipeLeft));
        assert_eq!(seen.borrow().len(), 2);
        assert_eq!(seen.borrow()[0].0, 2.0);
        assert_eq!(seen.borrow()[1].1, 3.0);
    }

    #[test]
    fn test_anchored_draggable_vetoes() {
        let state = AnchoredDraggableState::new(
            vec![(0.0, "a"), (100.0, "b")],
            SwipeableConfig::default(),
            Some(Rc::new(|v: &'static str| v != "b")),
        );
        state.animate_to(&"b");
        assert_eq!(state.target_value(), Some("a"));
        state.animate_to(&"a");
        assert_eq!(state.target_value(), Some("a"));
        assert_eq!(state.anchors().len(), 2);
        assert_eq!(state.anchor_offset_for(&"b"), Some(100.0));
    }

    #[test]
    fn test_route_action_to_point_walks_up() {
        let fired = Rc::new(RefCell::new(Vec::new()));
        let fired_child = fired.clone();
        let child = HitRegion {
            id: 2,
            parent: Some(1),
            rect: crate::Rect {
                x: 0.0,
                y: 0.0,
                w: 10.0,
                h: 10.0,
            },
            z_index: 2.0,
            on_action: Some(Rc::new(move |_| {
                fired_child.borrow_mut().push(2u64);
                false
            })),
            ..Default::default()
        };
        let parent = HitRegion {
            id: 1,
            rect: crate::Rect {
                x: 0.0,
                y: 0.0,
                w: 100.0,
                h: 100.0,
            },
            z_index: 1.0,
            on_action: Some(Rc::new(move |_| true)),
            ..Default::default()
        };
        let hits = vec![parent, child];
        let action =
            crate::shortcuts::Action::Gesture(crate::shortcuts::Gesture::PinchWithCenter {
                delta_scale: 1.0,
                center: crate::Vec2 { x: 5.0, y: 5.0 },
            });
        assert!(crate::runtime::route_action_to_point(
            &hits,
            &action,
            crate::Vec2 { x: 5.0, y: 5.0 }
        ));
        assert_eq!(*fired.borrow(), vec![2u64]);
        assert!(!crate::runtime::route_action_to_point(
            &hits,
            &action,
            crate::Vec2 { x: 500.0, y: 500.0 }
        ));
    }
}
