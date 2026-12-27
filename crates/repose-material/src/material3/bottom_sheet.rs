#![allow(non_snake_case)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use web_time::Duration;

use repose_core::animation::AnimationSpec;
use repose_core::*;
use repose_ui::{
    Box, Column, Row, ViewExt, ZStack, anim::animate_f32_from, overlay::OverlayGuard,
    overlay::ambient_overlay,
};

use super::l10n::{self, MaterialString};
use super::util::{apply_m3_clickable_without_indication, apply_tonal_elevation};
use super::*;

/// Configuration for [`BottomSheet`] / `ModalBottomSheet`.
#[derive(Clone, Debug)]
pub struct BottomSheetConfig {
    pub container_color: Color,
    pub content_color: Color,
    pub scrim_color: Color,
    pub tonal_elevation: Dp,
    pub shadow_elevation: Dp,
    pub drag_handle_color: Color,
    pub shape_radius: Dp,
    pub max_width: Dp,
    pub drag_handle_width: Dp,
    pub drag_handle_height: Dp,
    pub peek_height: Dp,
    pub gestures_enabled: bool,
    pub should_dismiss_on_back_press: bool,
    pub should_dismiss_on_click_outside: bool,
    pub show_drag_handle: bool,
    /// Custom drag handle replacing the default one (Compose `sheetDragHandle`).
    pub drag_handle: Option<View>,
    /// Window insets the sheet content respects (Compose
    /// `contentWindowInsets`). `None` reads the current window insets.
    pub content_window_insets: Option<repose_core::locals::WindowInsets>,
}

impl Default for BottomSheetConfig {
    fn default() -> Self {
        Self {
            container_color: BottomSheetDefaults::container_color(),
            content_color: BottomSheetDefaults::content_color(),
            scrim_color: BottomSheetDefaults::scrim_color(),
            tonal_elevation: Dp::ZERO,
            shadow_elevation: Dp::ZERO,
            drag_handle_color: BottomSheetDefaults::drag_handle_color(),
            shape_radius: theme().shapes.extra_large,
            max_width: BottomSheetDefaults::MAX_WIDTH,
            drag_handle_width: BottomSheetDefaults::DRAG_HANDLE_WIDTH,
            drag_handle_height: BottomSheetDefaults::DRAG_HANDLE_HEIGHT,
            peek_height: BottomSheetDefaults::PEEK_HEIGHT,
            gestures_enabled: true,
            should_dismiss_on_back_press: true,
            should_dismiss_on_click_outside: true,
            show_drag_handle: true,
            drag_handle: None,
            content_window_insets: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetAnchor {
    Expanded,
    Partial,
    Hidden,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PartialExpansion {
    Disabled,
    TallSheets,
    HalfViewport,
    HalfContent,
}

/// Visibility and resting position of a modal bottom sheet.
pub struct SheetState {
    anchor: Signal<SheetAnchor>,
    partial_expansion: PartialExpansion,
    pending_show: Cell<bool>,
    confirm_value_change: RefCell<Option<Rc<dyn Fn(SheetAnchor) -> bool>>>,
    /// Peek height in [`Dp`] magnitudes.
    peek_height: Signal<f32>,
    /// Never settle at the hidden anchor (Compose `skipHiddenState`).
    skip_hidden: Cell<bool>,
    id: u64,
}

impl SheetState {
    pub fn new(peek_height: Dp) -> Self {
        Self {
            anchor: signal(SheetAnchor::Hidden),
            partial_expansion: PartialExpansion::Disabled,
            pending_show: Cell::new(false),
            confirm_value_change: RefCell::new(None),
            peek_height: signal(peek_height.0),
            skip_hidden: Cell::new(false),
            id: unique_component_id(),
        }
    }

    pub fn key(&self, suffix: &str) -> String {
        format!("sheet_{}_{}", self.id, suffix)
    }

    pub fn modal() -> Self {
        Self {
            partial_expansion: PartialExpansion::HalfViewport,
            ..Self::new(BottomSheetDefaults::PEEK_HEIGHT)
        }
    }

    /// Compose `rememberStandardBottomSheetState`: a scaffold sheet starts
    /// resting at the peek height with partial expansion enabled.
    pub fn standard(peek_height: Dp) -> Self {
        let state = Self::new(peek_height).with_partial_expansion();
        state.anchor.set(SheetAnchor::Partial);
        state.skip_hidden.set(true);
        state
    }

    /// Start at the partial anchor when the sheet is taller than half the viewport.
    pub fn with_partial_expansion(mut self) -> Self {
        self.partial_expansion = PartialExpansion::TallSheets;
        self
    }

    pub fn with_half_expanded_content(mut self) -> Self {
        self.partial_expansion = PartialExpansion::HalfContent;
        self
    }

    pub fn anchor_offset(&self, anchor: SheetAnchor, partial: f32, distance: f32) -> f32 {
        match anchor {
            SheetAnchor::Expanded => 0.0,
            SheetAnchor::Partial => partial.clamp(0.0, distance.max(0.0)),
            SheetAnchor::Hidden => distance.max(0.0),
        }
    }

    pub fn anchors(&self, partial: f32, distance: f32) -> [(SheetAnchor, f32); 3] {
        [
            (SheetAnchor::Expanded, 0.0),
            (SheetAnchor::Partial, partial.clamp(0.0, distance.max(0.0))),
            (SheetAnchor::Hidden, distance.max(0.0)),
        ]
    }

    pub fn drag_bounds(&self, partial: f32, distance: f32) -> (f32, f32) {
        let current = self.anchor.get();
        let anchors = self.anchors(partial, distance);
        let position = self.anchor_offset(current, partial, distance);
        let lower = anchors
            .iter()
            .rev()
            .find(|(anchor, p)| {
                *p < position && (*anchor == current || self.allows_transition(*anchor))
            })
            .map(|(_, p)| *p)
            .unwrap_or(position);
        let upper = anchors
            .iter()
            .find(|(anchor, p)| {
                *p > position && (*anchor == current || self.allows_transition(*anchor))
            })
            .map(|(_, p)| *p)
            .unwrap_or(position);
        (lower, upper)
    }

    pub fn snapshot_anchor(&self, offset: f32, partial: f32, distance: f32) -> SheetAnchor {
        let partial = if self.partial_expansion == PartialExpansion::Disabled {
            0.0
        } else {
            partial
        };
        modal_sheet_drag_anchor(
            offset,
            distance,
            partial,
            0.0,
            0.0,
            MODAL_SHEET_VELOCITY_THRESHOLD.to_px().0,
        )
        .0
    }

    /// Skip the partial anchor entirely (Compose `skipPartiallyExpanded = true`):
    /// the sheet always shows fully expanded.
    pub fn with_skip_partial_expansion(mut self) -> Self {
        self.partial_expansion = PartialExpansion::Disabled;
        self
    }

    pub fn is_visible(&self) -> bool {
        self.anchor.get() != SheetAnchor::Hidden
    }

    pub fn current_anchor(&self) -> SheetAnchor {
        self.anchor.get()
    }

    /// Gate anchor transitions (show/expand/dismiss/drag settle) like
    /// Compose `confirmValueChange`: return false to veto a transition.
    pub fn set_confirm_value_change(&self, f: Rc<dyn Fn(SheetAnchor) -> bool>) {
        *self.confirm_value_change.borrow_mut() = Some(f);
    }

    pub fn allows_transition(&self, target: SheetAnchor) -> bool {
        let confirm = self.confirm_value_change.borrow().clone();
        match confirm {
            Some(f) => f(target),
            None => true,
        }
    }

    fn try_set_anchor(&self, target: SheetAnchor) -> bool {
        let target = if target == SheetAnchor::Hidden && self.skip_hidden.get() {
            SheetAnchor::Partial
        } else {
            target
        };
        if self.allows_transition(target) {
            self.pending_show.set(false);
            self.anchor.set_neq(target);
            true
        } else {
            false
        }
    }

    pub fn show(&self) {
        if !self.is_visible() {
            if self.partial_expansion != PartialExpansion::Disabled && !self.skip_hidden.get() {
                self.pending_show.set(true);
                self.anchor.set_neq(SheetAnchor::Partial);
            } else {
                self.try_set_anchor(SheetAnchor::Expanded);
            }
        }
    }

    pub fn expand(&self) {
        self.try_set_anchor(SheetAnchor::Expanded);
    }

    /// Settle at the partial anchor (Compose `SheetState.partialExpand`).
    pub fn partial_expand(&self) {
        if self.partial_expansion != PartialExpansion::Disabled {
            self.try_set_anchor(SheetAnchor::Partial);
        }
    }

    pub fn dismiss(&self) {
        self.try_set_anchor(SheetAnchor::Hidden);
    }

    pub fn set_peek_height(&self, h: Dp) {
        self.peek_height.set_neq(h.0);
    }
}

fn modal_sheet_offset(value: f32, distance: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        distance.max(0.0)
    }
}

fn modal_sheet_drag_offset(value: f32, distance: f32) -> f32 {
    value.clamp(0.0, distance.max(0.0))
}

const MODAL_SHEET_POSITIONAL_THRESHOLD: Dp = Dp(56.0);
const MODAL_SHEET_VELOCITY_THRESHOLD: Dp = Dp(125.0);
const MODAL_SHEET_SPRING_VISIBILITY_THRESHOLD_PX: f32 = 0.01;

fn modal_sheet_drag_anchor(
    offset: f32,
    distance: f32,
    partial: f32,
    velocity: f32,
    positional_threshold: f32,
    velocity_threshold: f32,
) -> (SheetAnchor, f32) {
    let anchors = [
        (distance, SheetAnchor::Hidden),
        (partial, SheetAnchor::Partial),
        (0.0, SheetAnchor::Expanded),
    ];
    let pair = [anchors[0], anchors[2]];
    let positions = if partial > 0.0 && partial < distance {
        &anchors[..]
    } else {
        &pair[..]
    };
    let &(position, anchor) =
        anchored_drag_target(positions, offset, velocity, velocity_threshold, |_| {
            positional_threshold
        })
        .unwrap();
    (anchor, position)
}

fn modal_sheet_partial_offset(sheet_height: f32, viewport_height: f32) -> f32 {
    if sheet_height <= viewport_height * 0.5 {
        0.0
    } else {
        sheet_height - viewport_height * 0.5
    }
}

fn modal_sheet_confirmed_anchor(
    state: &SheetState,
    offset: f32,
    settled: SheetAnchor,
    distance: f32,
    partial: f32,
    velocity: f32,
    positional_threshold: f32,
    velocity_threshold: f32,
) -> (SheetAnchor, f32) {
    let proposed = modal_sheet_drag_anchor(
        offset,
        distance,
        partial,
        velocity,
        positional_threshold,
        velocity_threshold,
    );
    if proposed.0 == SheetAnchor::Hidden && state.skip_hidden.get() {
        (SheetAnchor::Partial, partial)
    } else if state.allows_transition(proposed.0) {
        proposed
    } else {
        (settled, state.anchor_offset(settled, partial, distance))
    }
}

fn modal_sheet_spec(mut spec: AnimationSpec, travel: f32) -> AnimationSpec {
    if let Some(spring) = &mut spec.spring {
        spring.settle_progress = MODAL_SHEET_SPRING_VISIBILITY_THRESHOLD_PX / travel.abs().max(1.0);
    }
    spec
}

struct SheetPointer {
    id: PointerId,
    kind: PointerKind,
    last: Vec2,
    samples: VelocityTracker1D,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SheetDrag {
    Pointer,
    Nested,
    Wheel,
}

struct SheetMotion {
    state: Rc<SheetState>,
    animation: RefCell<AnimatedValue<f32>>,
    motion: Cell<MotionScheme>,
    distance: Cell<f32>,
    partial: Cell<f32>,
    target: Cell<SheetAnchor>,
    settled: Cell<SheetAnchor>,
    enabled: Cell<bool>,
    drag: Signal<Option<SheetDrag>>,
    pointer: RefCell<Option<SheetPointer>>,
    wheel_end: RefCell<Option<timer::TimerHandle>>,
}

impl SheetMotion {
    fn new(state: Rc<SheetState>) -> Self {
        let motion = theme().motion;
        Self {
            state,
            animation: RefCell::new(AnimatedValue::new(0.0, motion.default_spatial)),
            motion: Cell::new(motion),
            distance: Cell::new(0.0),
            partial: Cell::new(0.0),
            target: Cell::new(SheetAnchor::Hidden),
            settled: Cell::new(SheetAnchor::Hidden),
            enabled: Cell::new(false),
            drag: signal(None),
            pointer: RefCell::new(None),
            wheel_end: RefCell::new(None),
        }
    }

    fn offset(&self) -> f32 {
        modal_sheet_offset(*self.animation.borrow().get(), self.distance.get())
    }

    fn animate(&self, anchor: SheetAnchor, velocity: f32, spec: AnimationSpec) {
        let target = self
            .state
            .anchor_offset(anchor, self.partial.get(), self.distance.get());
        let travel = target - self.offset();
        self.target.set(anchor);
        let mut animation = self.animation.borrow_mut();
        animation.set_spec(modal_sheet_spec(spec, travel));
        animation.set_target_with_velocity(target, velocity);
        request_frame();
    }

    fn stop_drag(&self) {
        self.pointer.borrow_mut().take();
        self.wheel_end.borrow_mut().take();
        self.drag.set_neq(None);
    }

    fn partial_offset(&self, height: f32, viewport: f32) -> f32 {
        match self.state.partial_expansion {
            PartialExpansion::Disabled => 0.0,
            PartialExpansion::HalfContent => Dp(height * 0.5).to_px().0,
            PartialExpansion::HalfViewport | PartialExpansion::TallSheets => {
                Dp(modal_sheet_partial_offset(height, viewport)).to_px().0
            }
        }
    }

    fn has_partial(&self) -> bool {
        self.partial.get() > 0.0 || self.state.partial_expansion == PartialExpansion::HalfViewport
    }

    fn resolve_anchor(&self, was_converged: bool) -> SheetAnchor {
        if self.state.pending_show.replace(false) {
            let anchor = if self.has_partial() {
                SheetAnchor::Partial
            } else {
                SheetAnchor::Expanded
            };
            if !self.state.try_set_anchor(anchor) {
                self.state.anchor.set_neq(SheetAnchor::Hidden);
            }
        } else if (!self.has_partial() || was_converged)
            && self.state.current_anchor() == SheetAnchor::Partial
        {
            self.state.anchor.set_neq(SheetAnchor::Expanded);
        }
        if (!self.has_partial() || was_converged) && self.settled.get() == SheetAnchor::Partial {
            self.settled.set(SheetAnchor::Expanded);
        }
        self.state.current_anchor()
    }

    fn update(self: &Rc<Self>, height: f32, viewport: f32, gestures: bool) {
        let motion = theme().motion;
        self.motion.set(motion);
        let distance = Dp(height).to_px().0;
        let previous = self.distance.replace(distance);
        let partial = self.partial_offset(height, viewport);
        let old_partial = self.partial.replace(partial);
        if distance == 0.0 {
            self.enabled.set(false);
            self.stop_drag();
            self.target.set(SheetAnchor::Hidden);
            self.settled.set(SheetAnchor::Hidden);
            self.animation.borrow_mut().snap_to(Dp(viewport).to_px().0);
            return;
        }
        let resized = previous != distance || old_partial != partial;
        let was_converged = resized
            && previous > 0.0
            && old_partial == 0.0
            && self.state.partial_expansion == PartialExpansion::HalfViewport
            && self.state.current_anchor() == SheetAnchor::Partial
            && !self.state.pending_show.get();
        let anchor = self.resolve_anchor(was_converged);
        let old_anchor = self.target.get();
        self.enabled.set(gestures && anchor != SheetAnchor::Hidden);
        let interrupted =
            self.drag.get().is_some() && (!self.enabled.get() || anchor != old_anchor);
        if !self.enabled.get() || anchor != old_anchor {
            self.stop_drag();
        }
        let animating = self.animation.borrow().is_animating();
        let velocity = self.animation.borrow().current_velocity();
        if previous == 0.0 {
            self.animation.borrow_mut().snap_to(distance);
        } else if previous != distance && (animating || self.drag.get().is_some()) {
            let offset = self.offset() + distance - previous;
            let offset = if self.drag.get().is_some() {
                modal_sheet_drag_offset(offset, distance)
            } else {
                offset
            };
            self.animation.borrow_mut().snap_to(offset);
        }
        if self.drag.get().is_none() {
            if interrupted || (anchor != old_anchor && !was_converged) || (resized && animating) {
                let spec = if anchor == SheetAnchor::Hidden
                    || (anchor == SheetAnchor::Partial && old_anchor == SheetAnchor::Expanded)
                {
                    motion.fast_effects
                } else {
                    motion.default_spatial
                };
                self.animate(anchor, velocity, spec);
            } else if resized {
                self.target.set(anchor);
                let offset = self.state.anchor_offset(anchor, partial, distance);
                self.animation.borrow_mut().snap_to(offset);
            }
            if !self.animation.borrow().is_animating() {
                self.settled.set(anchor);
            }
        }
        self.track_animation();
    }

    fn track_animation(self: &Rc<Self>) {
        if self.animation.borrow().is_animating() {
            let key = self.state.key("slide");
            animation_driver::touch(&key);
            if !animation_driver::is_registered(&key) {
                let motion = Rc::downgrade(self);
                animation_driver::register_tracked(
                    key,
                    Rc::new(RefCell::new(move || {
                        motion
                            .upgrade()
                            .is_some_and(|m| m.animation.borrow_mut().update())
                    })),
                );
            }
        }
    }

    fn push(&self, delta: f32, owner: SheetDrag) -> f32 {
        if !self.enabled.get() || !self.state.is_visible() || !delta.is_finite() {
            return 0.0;
        }
        let current = self.offset();
        let next = modal_sheet_drag_offset(current + delta, self.distance.get());
        if next == current || delta == 0.0 {
            return 0.0;
        }
        self.animation.borrow_mut().snap_to(next);
        self.drag.set(Some(owner));
        request_frame();
        next - current
    }

    fn settle(&self, velocity: f32) {
        if !self.enabled.get() || !self.state.is_visible() {
            return;
        }
        self.stop_drag();
        let distance = self.distance.get();
        let offset = modal_sheet_drag_offset(self.offset(), distance);
        let threshold = MODAL_SHEET_VELOCITY_THRESHOLD.to_px().0;
        let cap = 8000.0;
        let mut velocity = if velocity.is_finite() {
            velocity.clamp(-cap, cap)
        } else {
            0.0
        };
        let zone = Dp(125.0).to_px().0;
        let remaining = distance - offset;
        if velocity > 0.0 && remaining < zone {
            let minimum = if velocity >= threshold {
                threshold
            } else {
                0.0
            };
            velocity = (velocity * (remaining / zone).powi(2)).max(minimum);
        }
        let (anchor, _) = modal_sheet_confirmed_anchor(
            &self.state,
            offset,
            self.settled.get(),
            distance,
            self.partial.get(),
            velocity,
            MODAL_SHEET_POSITIONAL_THRESHOLD.to_px().0,
            threshold,
        );
        self.animate(anchor, velocity, self.motion.get().default_spatial);
        self.state.anchor.set_neq(anchor);
    }

    fn scroll(self: &Rc<Self>, available: Vec2, source: NestedScrollSource) -> Vec2 {
        if source != NestedScrollSource::UserInput || available.y == 0.0 {
            return Vec2::ZERO;
        }
        let owner = if scroll::scroll_source().map_or_else(scroll::touch_gesture_active, |source| {
            source == ScrollSource::Touch
        }) {
            SheetDrag::Nested
        } else {
            SheetDrag::Wheel
        };
        let consumed = -self.push(-available.y, owner);
        if owner == SheetDrag::Wheel && self.drag.get() == Some(SheetDrag::Wheel) {
            let sheet = Rc::downgrade(self);
            *self.wheel_end.borrow_mut() =
                Some(timer::delay(Duration::from_millis(50), move || {
                    if let Some(sheet) = sheet.upgrade()
                        && sheet.drag.get() == Some(SheetDrag::Wheel)
                    {
                        sheet.settle(0.0);
                    }
                }));
        }
        Vec2 {
            x: 0.0,
            y: consumed,
        }
    }

    fn connection(self: &Rc<Self>) -> NestedScrollConnection {
        let pre = self.clone();
        let post = self.clone();
        let pre_fling = self.clone();
        let post_fling = self.clone();
        NestedScrollConnection::new()
            .on_pre_scroll(move |available, source| {
                if available.y > 0.0 {
                    pre.scroll(available, source)
                } else {
                    Vec2::ZERO
                }
            })
            .on_post_scroll(move |_, available, source| post.scroll(available, source))
            .on_pre_fling(move |available, _| {
                if pre_fling.enabled.get() && available.y > 0.0 && pre_fling.offset() > 0.0 {
                    pre_fling.settle(-available.y);
                    available
                } else {
                    Vec2::ZERO
                }
            })
            .on_post_fling(move |_, available, _| {
                if post_fling.enabled.get()
                    && (available.y != 0.0 || post_fling.drag.get() == Some(SheetDrag::Nested))
                {
                    post_fling.settle(-available.y);
                    Vec2 {
                        x: 0.0,
                        y: available.y,
                    }
                } else {
                    Vec2::ZERO
                }
            })
    }

    fn begin(&self, event: PointerEvent) {
        if !matches!(event.event, PointerEventKind::Down(PointerButton::Primary))
            || self.pointer.borrow().is_some()
        {
            return;
        }
        if self.drag.get() == Some(SheetDrag::Wheel) {
            self.settle(0.0);
        }
        if event.kind == PointerKind::Touch {
            return;
        }
        let last = event.position_in_window();
        let mut samples = VelocityTracker1D::default();
        samples.add(animation::now(), last.y);
        *self.pointer.borrow_mut() = Some(SheetPointer {
            id: event.id,
            kind: event.kind,
            last,
            samples,
        });
    }

    fn track(&self, event: PointerEvent) {
        let mut pointer = self.pointer.borrow_mut();
        let Some(pointer) = pointer.as_mut() else {
            return;
        };
        if (pointer.id, pointer.kind) != (event.id, event.kind) {
            return;
        }
        let pos = event.position_in_window();
        pointer.samples.add(animation::now(), pos.y);
        let mut dy = pos.y - pointer.last.y;
        if self.drag.get().is_none() {
            let slop = Dp(0.125).to_px().0;
            if dy.abs() <= slop || dy.abs() < (pos.x - pointer.last.x).abs() {
                return;
            }
            dy -= slop.copysign(dy);
        }
        pointer.last = pos;
        if self.push(dy, SheetDrag::Pointer) != 0.0 || self.drag.get().is_some() {
            event.consume();
        }
    }

    fn finish(&self, event: PointerEvent) {
        let velocity = {
            let pointer = self.pointer.borrow();
            let Some(pointer) = pointer.as_ref() else {
                return;
            };
            if (pointer.id, pointer.kind) != (event.id, event.kind)
                || matches!(event.event, PointerEventKind::Up(button) if button != PointerButton::Primary)
            {
                return;
            }
            if matches!(event.event, PointerEventKind::Cancel) {
                0.0
            } else {
                pointer.samples.velocity(animation::now())
            }
        };
        self.pointer.borrow_mut().take();
        if self.drag.get() == Some(SheetDrag::Pointer) {
            self.settle(velocity);
        }
    }

    fn gestures(self: &Rc<Self>, modifier: Modifier) -> Modifier {
        let down = self.clone();
        let track = self.clone();
        let up = self.clone();
        let cancel = self.clone();
        let scroll = self.clone();
        let release = self.clone();
        modifier
            .nested_scroll(self.connection())
            .on_scroll_with_source(move |mut delta, source| {
                if source == ScrollSource::Touch {
                    delta.y += scroll.push(-delta.y, SheetDrag::Pointer);
                }
                delta
            })
            .on_scroll_stopped(scroll::ScrollAxis::Vertical, move |velocity| {
                if release.drag.get() == Some(SheetDrag::Pointer) {
                    release.settle(-velocity.y);
                }
            })
            .on_pointer_down(move |event| down.begin(event))
            .on_pointer_move(move |event| track.track(event))
            .on_pointer_up(move |event| up.finish(event))
            .on_pointer_cancel(move |event| cancel.finish(event))
    }
}

/// M3 Modal Bottom Sheet - slides up from the bottom with a drag handle.
///
/// Renders as an overlay so it is not clipped by parent containers.
/// Shows on `state.show()`, dismisses on `state.dismiss()` or scrim tap.
pub fn ModalBottomSheet(
    state: Rc<SheetState>,
    modifier: Modifier,
    content: View,
    config: BottomSheetConfig,
) -> View {
    let overlay = ambient_overlay();
    let mbs_id = state.key("modal");
    let sheet_height = remember_with_key(format!("mbs_height_{mbs_id}"), || signal(0.0f32));
    let viewport_height = repose_core::locals::get_window_container_height().max(0.0);
    let measured_height = sheet_height.get().min(viewport_height);
    let measured = measured_height > 0.0;
    let slide = remember_with_key(state.key("motion"), || SheetMotion::new(state.clone()));
    slide.update(measured_height, viewport_height, config.gestures_enabled);
    let viewport_height_dp = remember_with_key(format!("mbs_viewport_{mbs_id}"), || Cell::new(0.0));
    viewport_height_dp.set(viewport_height);
    let overlay_guard = remember_with_key(format!("mbs_oguard_{mbs_id}"), || {
        RefCell::new(None::<OverlayGuard>)
    });

    let panel = remember_state_with_key(format!("mbs_panel_{mbs_id}"), || {
        None::<(Modifier, View, BottomSheetConfig)>
    });
    if state.is_visible() {
        *panel.borrow_mut() = Some((modifier, content, config));
    }

    let dh_source: Rc<MutableInteractionSource> = remember_with_key(
        format!("mbs_dh_src_{mbs_id}"),
        MutableInteractionSource::new,
    );
    let dh_tooltip: Rc<TooltipState> =
        remember_with_key(format!("mbs_dh_tip_{mbs_id}"), TooltipState::new);

    let scrim_target = if slide.drag.get().is_some() {
        state.snapshot_anchor(slide.offset(), slide.partial.get(), slide.distance.get())
            != SheetAnchor::Hidden
    } else {
        measured && state.is_visible()
    };
    let scrim_progress =
        remember_with_key(format!("mbs_scrim_progress_{mbs_id}"), || Cell::new(0.0));
    scrim_progress.set(animate_f32_from(
        format!("mbs_scrim_{mbs_id}"),
        0.0,
        if scrim_target { 1.0 } else { 0.0 },
        theme().motion.default_effects,
    ));

    let sheet_visible = state.is_visible()
        || slide.animation.borrow().is_animating()
        || scrim_progress.get() > 0.01;

    if sheet_visible {
        if overlay_guard.borrow().is_none()
            && let Some(overlay) = overlay.clone()
        {
            let builder: Rc<dyn Fn() -> View> = Rc::new({
                let state = state.clone();
                let slide = slide.clone();
                let viewport_height_dp = viewport_height_dp.clone();
                let sheet_height = sheet_height.clone();
                let sheet_width = Rc::new(Cell::new(0.0f32));
                let guard = Rc::downgrade(&overlay_guard);
                let back_progress = Cell::new(0.0);
                let panel = panel.clone();
                let scrim_progress = scrim_progress.clone();

                let dh_source = dh_source.clone();
                let dh_tooltip = dh_tooltip.clone();
                move || {
                    let Some((mut modifier, content, config)) = panel.borrow().clone() else {
                        return Box(Modifier::new());
                    };
                    let off = slide.offset();
                    let sheet_distance = slide.distance.get();
                    let overflow = if off < 0.0 { -off } else { 0.0 };
                    let stretch = if overflow > 0.0 && sheet_distance > 0.0 {
                        (sheet_distance + overflow) / sheet_distance
                    } else {
                        1.0
                    };
                    let on_size_changed = modifier.on_size_changed.take();
                    let max_height = Dp(viewport_height_dp.get());
                    let max_height = modifier.max_height.unwrap_or(max_height).min(max_height);

                    let mut sheet_mod = modifier
                        .input_blocker()
                        .fill_max_width()
                        .max_width(config.max_width)
                        .max_height(max_height)
                        .align_self(AlignSelf::CENTER)
                        .translate(0.0, off)
                        .background(config.container_color);
                    sheet_mod = apply_tonal_elevation(
                        sheet_mod,
                        config.tonal_elevation,
                        config.container_color,
                    );
                    sheet_mod = sheet_mod
                        .shadow(config.shadow_elevation, config.shadow_elevation * 0.5)
                        .shadow_rounded(config.shape_radius)
                        .clip_rounded_radii([
                            config.shape_radius,
                            config.shape_radius,
                            Dp::ZERO,
                            Dp::ZERO,
                        ])
                        .on_size_changed({
                            let sheet_height = sheet_height.clone();
                            let sheet_width = sheet_width.clone();
                            move |size| {
                                sheet_width.set(Px(size.x).to_dp().0);
                                if size.y.is_finite() {
                                    sheet_height.set_neq(Px(size.y).to_dp().0.max(0.0));
                                }
                                if let Some(callback) = &on_size_changed {
                                    callback(size);
                                }
                            }
                        })
                        .focus_group()
                        .semantics(Semantics {
                            role: Role::Dialog,
                            pane_title: Some(l10n::get(MaterialString::BottomSheetPaneTitle)),
                            traversal_index: Some(0.0),
                            ..Default::default()
                        });

                    if slide.enabled.get() {
                        sheet_mod = slide.gestures(sheet_mod);
                    }

                    if state.is_visible() {
                        back_progress.set(if config.should_dismiss_on_back_press {
                            super::util::predictive_back(&guard).progress
                        } else {
                            0.0
                        });
                    }
                    let progress = back_progress.get();
                    let (width, height) = (sheet_width.get(), sheet_height.get());
                    let mut content_scale_y = 1.0 / stretch;
                    if progress > 0.0 && width > 0.0 && height > 0.0 {
                        let sx = 1.0 - progress * width.min(48.0) / width;
                        let sy = 1.0 - progress * height.min(24.0) / height;
                        let top = (viewport_height_dp.get() - height).max(0.0) + Px(off).to_dp().0;
                        sheet_mod = sheet_mod
                            .scale2(sx, sy * stretch)
                            .transform_origin(0.5, 1.0 + top / height);
                        if sy > 0.0 {
                            content_scale_y *= sx / sy;
                        }
                    } else if stretch != 1.0 {
                        sheet_mod = sheet_mod.scale2(1.0, stretch).transform_origin(0.5, 0.0);
                    }
                    let insets = config.content_window_insets.unwrap_or_else(window_insets);
                    let top = (viewport_height_dp.get() - height).max(0.0) + Px(off).to_dp().0;
                    let mut content_column_mod = Modifier::new()
                        .fill_max_width()
                        .max_height(max_height)
                        .padding_values(PaddingValues {
                            top: Dp((Px(insets.top).to_dp().0 - top.max(0.0)).max(0.0)),
                            bottom: Px(insets.bottom.max(insets.ime_bottom)).to_dp(),
                            ..Default::default()
                        });
                    if content_scale_y != 1.0 {
                        content_column_mod = content_column_mod
                            .scale2(1.0, content_scale_y)
                            .transform_origin(0.5, 0.0);
                    }
                    let sheet_body = Box(sheet_mod).child(Column(content_column_mod).child((
                        if config.show_drag_handle || config.drag_handle.is_some() {
                            let handle_state = state.clone();
                            let current = slide.settled.get();
                            let mut handle = super::util::apply_m3_clickable(
                                Modifier::new(),
                                &dh_source,
                                config.drag_handle_color,
                                true,
                                move || match current {
                                    SheetAnchor::Expanded => handle_state.dismiss(),
                                    SheetAnchor::Partial => handle_state.expand(),
                                    SheetAnchor::Hidden => handle_state.show(),
                                },
                            )
                            .semantics(
                                Semantics::new(Role::Button).with_label(l10n::get(
                                    MaterialString::BottomSheetDragHandleDescription,
                                )),
                            );
                            if slide.enabled.get() {
                                let dismiss = state.clone();
                                handle = handle.on_dismiss(move || dismiss.dismiss());
                                let change = state.clone();
                                if current == SheetAnchor::Partial {
                                    handle = handle.on_expand(move || change.expand());
                                } else if slide.has_partial() {
                                    handle = handle.on_collapse(move || change.partial_expand());
                                }
                            }
                            Row(Modifier::new()
                                .fill_max_width()
                                .flex_shrink(0.0)
                                .justify_content(JustifyContent::CENTER))
                            .child(TooltipBox(
                                l10n::get(MaterialString::BottomSheetDragHandleDescription),
                                dh_tooltip.clone(),
                                handle,
                                config.drag_handle.unwrap_or_else(|| {
                                    Box(Modifier::new()
                                        .margin_vertical(Dp(22.0))
                                        .width(config.drag_handle_width)
                                        .height(config.drag_handle_height)
                                        .background(config.drag_handle_color)
                                        .clip_rounded(Dp(2.0)))
                                }),
                                TooltipConfig::default(),
                            ))
                        } else {
                            Box(Modifier::new())
                        },
                        repose_ui::tint_content(content, config.content_color),
                    )));

                    let sheet = Column(
                        Modifier::new()
                            .fill_max_size()
                            .justify_content(JustifyContent::FLEX_END)
                            .align_items(AlignItems::CENTER),
                    )
                    .child(sheet_body);

                    let scrim_alpha =
                        (config.scrim_color.3 as f32 * scrim_progress.get().clamp(0.0, 1.0)) as u8;
                    let scrim_source =
                        remember_with_key(state.key("scrim"), MutableInteractionSource::new);
                    let mut scrim_m = Modifier::new()
                        .fill_max_size()
                        .background(config.scrim_color.with_alpha(scrim_alpha))
                        .input_blocker()
                        .focusable(false)
                        .on_scroll(|_| Vec2::default());
                    if config.should_dismiss_on_click_outside && state.is_visible() {
                        let s = state.clone();
                        scrim_m = apply_m3_clickable_without_indication(
                            scrim_m.semantics(
                                Semantics::new(Role::Button)
                                    .with_label(l10n::get(MaterialString::CloseSheet)),
                            ),
                            &scrim_source,
                            true,
                            move || s.dismiss(),
                        );
                    }
                    let scrim = Box(scrim_m);

                    ZStack(
                        Modifier::new()
                            .fill_max_size()
                            .absolute()
                            .enabled(state.is_visible()),
                    )
                    .child((scrim, sheet))
                }
            });

            let back_state = state.clone();
            let panel = panel.clone();
            let back_handler = Rc::new(move || {
                let dismiss = panel
                    .borrow()
                    .as_ref()
                    .is_some_and(|(_, _, config)| config.should_dismiss_on_back_press);
                if dismiss && back_state.is_visible() {
                    if slide.settled.get() == SheetAnchor::Expanded && slide.has_partial() {
                        back_state.try_set_anchor(SheetAnchor::Partial);
                    } else {
                        back_state.dismiss();
                    }
                }
            });
            *overlay_guard.borrow_mut() = Some(overlay.show_modal(builder, back_handler));
        }
    } else {
        *overlay_guard.borrow_mut() = None;
        panel.borrow_mut().take();
        sheet_height.set_neq(0.0);
    }

    Box(Modifier::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use repose_core::runtime::ComposeGuard;
    use repose_core::scope::Scope;
    use repose_ui::Text;
    use repose_ui::layout::LayoutEngine;
    use repose_ui::overlay::{OverlayHandle, with_ambient_overlay};
    use std::collections::HashMap;

    #[test]
    fn modal_sheet_release_target_uses_velocity_direction() {
        let target =
            |offset, velocity| modal_sheet_drag_anchor(offset, 600.0, 0.0, velocity, 56.0, 125.0).1;
        assert_eq!(target(30.0, 100.0), 0.0);
        assert_eq!(target(100.0, 0.0), 0.0);
        assert_eq!(target(301.0, 0.0), 600.0);
        assert_eq!(target(590.0, -50.0), 600.0);
        assert_eq!(target(500.0, -50.0), 0.0);
        assert_eq!(target(100.0, 200.0), 600.0);
    }

    #[test]
    fn modal_sheet_partial_anchor_can_expand_and_dismiss() {
        let partial = modal_sheet_partial_offset(540.0, 600.0);
        assert_eq!(partial, 240.0);
        assert_eq!(modal_sheet_partial_offset(150.0, 600.0), 0.0);
        assert_eq!(
            modal_sheet_drag_anchor(40.0, 541.0, partial, -200.0, 56.0, 125.0),
            (SheetAnchor::Expanded, 0.0)
        );
        assert_eq!(
            modal_sheet_drag_anchor(250.0, 541.0, partial, 0.0, 56.0, 125.0),
            (SheetAnchor::Partial, partial)
        );
        assert_eq!(
            modal_sheet_drag_anchor(450.0, 541.0, partial, 0.0, 56.0, 125.0),
            (SheetAnchor::Hidden, 541.0)
        );
        // Slow release (below velocity threshold) past the 56dp positional
        // threshold from Partial advances to Hidden instead of snapping back.
        assert_eq!(
            modal_sheet_drag_anchor(partial + 60.0, 541.0, partial, 10.0, 56.0, 125.0),
            (SheetAnchor::Hidden, 541.0)
        );
    }

    #[test]
    fn modal_sheet_veto_bounds_and_confirmed_release_to_current_anchor() {
        let _guard = ComposeGuard::begin();
        let state = SheetState::new(Dp(56.0)).with_partial_expansion();
        state.show();
        state.set_confirm_value_change(Rc::new(|anchor| anchor != SheetAnchor::Hidden));
        assert_eq!(state.drag_bounds(240.0, 541.0), (0.0, 240.0));
        assert_eq!(
            modal_sheet_confirmed_anchor(
                &state,
                450.0,
                SheetAnchor::Partial,
                541.0,
                240.0,
                0.0,
                56.0,
                125.0
            ),
            (SheetAnchor::Partial, 240.0)
        );
    }

    #[test]
    fn modal_sheet_offset_preserves_spring_overshoot() {
        assert_eq!(modal_sheet_offset(-100.0, 600.0), -100.0);
        assert_eq!(modal_sheet_offset(250.0, 600.0), 250.0);
        assert_eq!(modal_sheet_offset(700.0, 600.0), 700.0);
        assert_eq!(modal_sheet_drag_offset(-100.0, 600.0), 0.0);
        assert_eq!(modal_sheet_drag_offset(700.0, 600.0), 600.0);
    }

    #[test]
    fn modal_sheet_is_bottom_anchored_with_intrinsic_height() {
        let overlay = OverlayHandle::new();
        let state = Rc::new(SheetState::new(Dp(56.0)));
        state.show();
        let config = BottomSheetConfig::default();
        let container_color = config.container_color;
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        scope.run(|| {
            let view = with_ambient_overlay(overlay.clone(), || {
                ModalBottomSheet(
                    state.clone(),
                    Modifier::new(),
                    Text("Sheet"),
                    config.clone(),
                )
            });
            let root = overlay.host(Modifier::new().fill_max_size(), view);
            let (scene, _, _) = LayoutEngine::new().layout_frame(
                &root,
                (800, 600),
                &HashMap::new(),
                &repose_ui::Interactions::default(),
                None,
            );
            let sheet = scene
                .nodes
                .iter()
                .find_map(|node| match node {
                    SceneNode::Rect {
                        rect,
                        brush: Brush::Solid(color),
                        ..
                    } if *color == container_color => Some(*rect),
                    _ => None,
                })
                .expect("modal sheet surface");
            assert!(sheet.h < 600.0);
            assert!((sheet.y + sheet.h - 600.0).abs() < 1.0);
            assert!((sheet.x - (800.0 - sheet.w) * 0.5).abs() < 1.0);
        });
        drop(guard);
        scope.dispose();
    }

    #[test]
    fn modal_sheet_rises_to_expanded_anchor_after_show() {
        use repose_core::locals::{Density, get_window_container_height, with_density};
        use repose_ui::scroll::{ScrollArea, ScrollState};
        let overlay = OverlayHandle::new();
        let state = Rc::new(SheetState::new(Dp(320.0)));
        state.show();
        let config = BottomSheetConfig::default();
        let container_color = config.container_color;
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        let mut eng = LayoutEngine::new();
        scope.run(|| {
            with_density(Density { scale: 2.75 }, || {
                let viewport = get_window_container_height();
                let rows: Vec<_> = (0..30).map(|_| Text("row")).collect();
                let content = ScrollArea(
                    Modifier::new()
                        .fill_max_width()
                        .max_height(Dp((viewport - 48.0).max(0.0))),
                    Rc::new(ScrollState::new()),
                    Column(Modifier::new()).with_children(rows),
                );
                let view = with_ambient_overlay(overlay.clone(), || {
                    ModalBottomSheet(state.clone(), Modifier::new(), content, config.clone())
                });
                let root = overlay.host(Modifier::new().fill_max_size(), view);
                let sheet_rect = |eng: &mut LayoutEngine| {
                    let (scene, _, _) = eng.layout_frame(
                        &root,
                        (1080, 2400),
                        &HashMap::new(),
                        &repose_ui::Interactions::default(),
                        None,
                    );
                    scene.nodes.iter().find_map(|node| match node {
                        SceneNode::Rect {
                            rect,
                            brush: Brush::Solid(color),
                            ..
                        } if *color == container_color => Some((*rect).clone()),
                        _ => None,
                    })
                };
                let hidden = sheet_rect(&mut eng).expect("sheet mounted after show");
                let mut settled = hidden.clone();
                for _ in 0..120 {
                    repose_core::animation_driver::tick();
                    let next = sheet_rect(&mut eng).expect("sheet while rising");
                    settled = next;
                    if (settled.y + settled.h - 2400.0).abs() < 1.0 {
                        break;
                    }
                }
                assert!(
                    settled.h > 200.0,
                    "sheet should measure content height, got {settled:?}"
                );
                assert!(
                    (settled.y + settled.h - 2400.0).abs() < 1.0,
                    "expanded sheet must sit flush with the bottom edge, got {settled:?}"
                );
                assert!(
                    hidden.h > 200.0 && (hidden.y + hidden.h - 2400.0).abs() < 1.0,
                    "sheet must mount at the expanded anchor, got {hidden:?}"
                );
            });
        });
        drop(guard);
        scope.dispose();
    }

    #[test]
    fn modal_sheet_shown_after_hidden_frames_rises_to_expanded() {
        use repose_core::locals::{Density, get_window_container_height, with_density};
        use repose_ui::scroll::{ScrollArea, ScrollState};
        let overlay = OverlayHandle::new();
        let state = Rc::new(SheetState::new(Dp(320.0)));
        let config = BottomSheetConfig::default();
        let container_color = config.container_color;
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        let mut eng = LayoutEngine::new();
        scope.run(|| {
            with_density(Density { scale: 2.75 }, || {
                let make_root = |content: View| {
                    let state = state.clone();
                    let config = config.clone();
                    with_ambient_overlay(overlay.clone(), || {
                        let view =
                            ModalBottomSheet(state.clone(), Modifier::new(), content, config);
                        overlay.host(Modifier::new().fill_max_size(), view)
                    })
                };
                let frame = |eng: &mut LayoutEngine, root: &View| {
                    let (scene, _, _) = eng.layout_frame(
                        root,
                        (1080, 2400),
                        &HashMap::new(),
                        &repose_ui::Interactions::default(),
                        None,
                    );
                    scene.nodes.iter().find_map(|node| match node {
                        SceneNode::Rect {
                            rect,
                            brush: Brush::Solid(color),
                            ..
                        } if *color == container_color => Some((*rect).clone()),
                        _ => None,
                    })
                };
                for _ in 0..3 {
                    let root = make_root(repose_ui::Box(Modifier::new()));
                    let _ = frame(&mut eng, &root);
                }
                state.show();
                let viewport = get_window_container_height();
                let rows: Vec<_> = (0..30).map(|_| Text("row")).collect();
                let content = ScrollArea(
                    Modifier::new()
                        .fill_max_width()
                        .max_height(Dp((viewport - 48.0).max(0.0))),
                    Rc::new(ScrollState::new()),
                    Column(Modifier::new()).with_children(rows),
                );
                let root = make_root(content);
                let mut settled = frame(&mut eng, &root).expect("sheet after show");
                for _ in 0..120 {
                    repose_core::animation_driver::tick();
                    let root = make_root(ScrollArea(
                        Modifier::new()
                            .fill_max_width()
                            .max_height(Dp((viewport - 48.0).max(0.0))),
                        Rc::new(ScrollState::new()),
                        Column(Modifier::new())
                            .with_children((0..30).map(|_| Text("row")).collect::<Vec<_>>()),
                    ));
                    settled = frame(&mut eng, &root).expect("sheet while rising");
                    if (settled.y + settled.h - 2400.0).abs() < 1.0 && settled.h > 200.0 {
                        break;
                    }
                }
                assert!(
                    settled.h > 200.0,
                    "sheet should measure content height, got {settled:?}"
                );
                assert!(
                    (settled.y + settled.h - 2400.0).abs() < 1.0,
                    "expanded sheet must sit flush with the bottom edge, got {settled:?}"
                );
            });
        });
        drop(guard);
        scope.dispose();
    }
}

pub fn DragHandle(modifier: Modifier, color: Option<Color>) -> View {
    let th = theme();
    Box(Modifier::new()
        .fill_max_width()
        .justify_content(repose_core::JustifyContent::CENTER)
        .padding_values(PaddingValues {
            left: Dp::ZERO,
            right: Dp::ZERO,
            top: Dp(22.0),
            bottom: Dp(22.0),
        })
        .then(modifier))
    .child(Box(Modifier::new()
        .width(Dp(32.0))
        .height(Dp(4.0))
        .background(color.unwrap_or(th.on_surface_variant))
        .clip_rounded(Dp(2.0))
        .semantics(Semantics::new(Role::Image).with_label(l10n::get(
            MaterialString::BottomSheetDragHandleDescription,
        )))))
}

/// Drag handle for a vertically docked sheet: the same pill, rotated
/// (Compose `VerticalDragHandle`).
pub fn VerticalDragHandle(modifier: Modifier, color: Option<Color>) -> View {
    let th = theme();
    Box(Modifier::new()
        .fill_max_height()
        .align_items(repose_core::AlignItems::CENTER)
        .padding_values(PaddingValues {
            left: Dp(22.0),
            right: Dp(22.0),
            top: Dp::ZERO,
            bottom: Dp::ZERO,
        })
        .then(modifier))
    .child(Box(Modifier::new()
        .width(Dp(4.0))
        .height(Dp(32.0))
        .background(color.unwrap_or(th.on_surface_variant))
        .clip_rounded(Dp(2.0))
        .semantics(Semantics::new(Role::Image).with_label(l10n::get(
            MaterialString::BottomSheetDragHandleDescription,
        )))))
}

pub fn Scrim(on_click: impl Fn() + 'static, color: Color, modifier: Modifier) -> View {
    let source: Rc<MutableInteractionSource> = remember(MutableInteractionSource::new);
    let m = apply_m3_clickable_without_indication(
        Modifier::new().fill_max_size().background(color).semantics(
            Semantics::new(Role::Button).with_label(l10n::get(MaterialString::CloseSheet)),
        ),
        &source,
        true,
        on_click,
    );
    Box(m.then(modifier))
}
