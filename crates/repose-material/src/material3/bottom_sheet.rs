#![allow(non_snake_case)]

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use web_time::{Duration, Instant};

use repose_core::animation::{AnimationSpec, SpringSpec};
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
    /// Optional top bar shown by [`BottomSheetScaffold`].
    pub top_bar: Option<View>,
    /// Optional snackbar host shown above the sheet by [`BottomSheetScaffold`].
    pub snackbar_host: Option<View>,
}

impl Default for BottomSheetConfig {
    fn default() -> Self {
        Self {
            container_color: BottomSheetDefaults::container_color(),
            content_color: BottomSheetDefaults::content_color(),
            scrim_color: BottomSheetDefaults::scrim_color(),
            tonal_elevation: BottomSheetDefaults::TONAL_ELEVATION,
            shadow_elevation: Dp::ZERO,
            drag_handle_color: BottomSheetDefaults::drag_handle_color(),
            shape_radius: BottomSheetDefaults::SHAPE_RADIUS,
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
            top_bar: None,
            snackbar_host: None,
        }
    }
}

fn sheet_bottom_inset_dp(config: &BottomSheetConfig) -> Dp {
    let insets = config
        .content_window_insets
        .unwrap_or_else(repose_core::locals::window_insets);
    Px(insets.bottom.max(insets.ime_bottom)).to_dp()
}

pub fn BottomSheet(
    visible: bool,
    on_dismiss: impl Fn() + 'static,
    modifier: Modifier,
    content: View,
    config: BottomSheetConfig,
) -> View {
    let on_dismiss = Rc::new(on_dismiss);
    let instance_id = remember(unique_component_id);
    let identity = match modifier.key {
        Some(key) => format!("bottom-sheet:key:{key}"),
        None => format!("bottom-sheet:instance:{instance_id}"),
    };

    // Compose starts every sheet at 0 alpha and animates to its target, so a
    // sheet that mounts already visible does not flash at full opacity for
    // one frame before the animation takes over.
    let opacity = animate_f32_from(
        format!("{identity}:opacity"),
        0.0,
        if visible { 1.0 } else { 0.0 },
        AnimationSpec::spring_crit(40.0),
    );

    if !visible && opacity <= 0.01 {
        return Box(Modifier::new());
    }
    let mut sheet_m = modifier
        .fill_max_width()
        .max_width(config.max_width)
        .alpha(opacity)
        .background(config.container_color);
    sheet_m = apply_tonal_elevation(sheet_m, config.tonal_elevation, config.container_color);
    let sheet = Box(sheet_m
        .shadow(config.shadow_elevation, config.shadow_elevation * 0.5)
        .shadow_rounded(config.shape_radius)
        .padding_values(PaddingValues {
            bottom: sheet_bottom_inset_dp(&config),
            ..PaddingValues::default()
        })
        .clip_rounded_radii([config.shape_radius, config.shape_radius, Dp::ZERO, Dp::ZERO]))
    .child(Column(Modifier::new().fill_max_width()).child((
        if let Some(handle) = config.drag_handle.clone() {
            handle
        } else if config.show_drag_handle {
            let dismiss = on_dismiss.clone();
            DragHandle(
                Modifier::new().clickable().on_click(move || dismiss()),
                Some(config.drag_handle_color),
            )
        } else {
            Box(Modifier::new())
        },
        repose_ui::tint_content(content, config.content_color),
    )));

    let dismiss_target = if config.gestures_enabled {
        Box(Modifier::new()
            .width(Dp(1.0))
            .height(Dp(0.0))
            .fill_max_width()
            .alpha(opacity)
            .hit_passthrough()
            .on_pointer_down(move |_| on_dismiss()))
    } else {
        Box(Modifier::new())
    };

    Column(Modifier::new().fill_max_width()).child((sheet, dismiss_target))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetAnchor {
    Expanded,
    Partial,
    Hidden,
}

/// Visibility and resting position of a modal bottom sheet.
pub struct SheetState {
    anchor: Signal<SheetAnchor>,
    partial_expansion: bool,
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
            partial_expansion: false,
            confirm_value_change: RefCell::new(None),
            peek_height: signal(peek_height.0),
            skip_hidden: Cell::new(false),
            id: unique_component_id(),
        }
    }

    pub fn key(&self, suffix: &str) -> String {
        format!("sheet_{}_{}", self.id, suffix)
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
        self.partial_expansion = true;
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
        let current = self.anchor.get();
        let anchors = self.anchors(partial, distance);
        let position = self.anchor_offset(current, partial, distance);
        let forward = offset > position;
        let target = if forward {
            anchors.iter().find(|(anchor, p)| {
                *p > position && (*anchor == current || self.allows_transition(*anchor))
            })
        } else {
            anchors.iter().rev().find(|(anchor, p)| {
                *p < position && (*anchor == current || self.allows_transition(*anchor))
            })
        };
        let Some((anchor, target_position)) = target else {
            return current;
        };
        if (offset - position).abs() >= (*target_position - position).abs() * 0.5 {
            *anchor
        } else {
            current
        }
    }

    /// Skip the partial anchor entirely (Compose `skipPartiallyExpanded = true`):
    /// the sheet always shows fully expanded.
    pub fn with_skip_partial_expansion(mut self) -> Self {
        self.partial_expansion = false;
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
        match self.confirm_value_change.borrow().as_ref() {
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
            self.anchor.set_neq(target);
            true
        } else {
            false
        }
    }

    pub fn show(&self) {
        if !self.is_visible() {
            let anchor = if self.partial_expansion {
                SheetAnchor::Partial
            } else {
                SheetAnchor::Expanded
            };
            self.try_set_anchor(anchor);
        }
    }

    pub fn expand(&self) {
        self.try_set_anchor(SheetAnchor::Expanded);
    }

    /// Settle at the partial anchor (Compose `SheetState.partialExpand`).
    pub fn partial_expand(&self) {
        self.try_set_anchor(SheetAnchor::Partial);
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

type DragSample = (f32, Instant);

fn update_drag_velocity(samples: &mut VecDeque<DragSample>, y: f32, now: Instant) -> f32 {
    samples.push_back((y, now));
    while samples.len() > 1
        && samples.front().is_some_and(|(_, time)| {
            now.saturating_duration_since(*time) > Duration::from_millis(100)
        })
    {
        samples.pop_front();
    }
    if samples.len() < 2 {
        return 0.0;
    }
    let origin = samples.front().map(|(_, time)| *time).unwrap_or(now);
    let count = samples.len() as f32;
    let mut sum_time = 0.0;
    let mut sum_position = 0.0;
    let mut sum_time_time = 0.0;
    let mut sum_time_position = 0.0;
    for (position, time) in samples.iter() {
        let time = time.saturating_duration_since(origin).as_secs_f32();
        sum_time += time;
        sum_position += *position;
        sum_time_time += time * time;
        sum_time_position += time * *position;
    }
    let denominator = sum_time_time - sum_time * sum_time / count;
    if denominator <= f32::EPSILON {
        return 0.0;
    }
    let velocity = (sum_time_position - sum_time * sum_position / count) / denominator;
    if velocity.is_finite() { velocity } else { 0.0 }
}

fn modal_sheet_release_target(
    offset: f32,
    distance: f32,
    velocity: f32,
    positional_threshold: f32,
    velocity_threshold: f32,
) -> f32 {
    let distance = distance.max(0.0);
    if distance <= f32::EPSILON {
        return 0.0;
    }
    let offset = offset.clamp(0.0, distance);
    let velocity = if velocity.is_finite() { velocity } else { 0.0 };
    let velocity_threshold = velocity_threshold.abs();
    if velocity == 0.0 {
        return if offset >= distance * 0.5 {
            distance
        } else {
            0.0
        };
    }
    if velocity.abs() >= velocity_threshold {
        return if velocity > 0.0 { distance } else { 0.0 };
    }
    if velocity > 0.0 {
        if offset >= positional_threshold.max(0.0) {
            distance
        } else {
            0.0
        }
    } else if distance - offset >= positional_threshold.max(0.0) {
        0.0
    } else {
        distance
    }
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
    origin: f32,
    distance: f32,
    partial: f32,
    velocity: f32,
    positional_threshold: f32,
    velocity_threshold: f32,
) -> (SheetAnchor, f32) {
    let anchors = state.anchors(partial, distance);
    let candidates: Vec<_> = anchors
        .into_iter()
        .filter(|(anchor, position)| {
            state.allows_transition(*anchor)
                && (*anchor != SheetAnchor::Partial
                    || (*position > f32::EPSILON && *position < distance.max(0.0)))
        })
        .collect();
    let choose = |list: &[(SheetAnchor, f32)]| -> (SheetAnchor, f32) {
        if list.is_empty() {
            return (
                state.anchor.get(),
                state.anchor_offset(state.anchor.get(), partial, distance),
            );
        }
        let mut sorted = list.to_vec();
        sorted.sort_by(|a, b| a.1.total_cmp(&b.1));
        if velocity >= velocity_threshold {
            return sorted
                .iter()
                .copied()
                .find(|(_, position)| *position > offset)
                .unwrap_or(*sorted.last().unwrap());
        }
        if velocity <= -velocity_threshold {
            return sorted
                .iter()
                .copied()
                .rev()
                .find(|(_, position)| *position < offset)
                .unwrap_or(sorted[0]);
        }
        let dragged = offset - origin;
        if dragged.abs() >= positional_threshold.max(0.0) {
            if dragged > 0.0 {
                return sorted
                    .iter()
                    .copied()
                    .find(|(_, position)| *position > origin + f32::EPSILON)
                    .unwrap_or(*sorted.last().unwrap());
            }
            return sorted
                .iter()
                .copied()
                .rev()
                .find(|(_, position)| *position < origin - f32::EPSILON)
                .unwrap_or(sorted[0]);
        }
        sorted
            .clone()
            .into_iter()
            .min_by(|(_, first), (_, second)| {
                (first - origin).abs().total_cmp(&(second - origin).abs())
            })
            .unwrap_or(sorted[0])
    };
    let chosen = choose(&candidates);
    if candidates.iter().any(|(anchor, _)| *anchor == chosen.0) {
        chosen
    } else {
        (
            state.anchor.get(),
            state.anchor_offset(state.anchor.get(), partial, distance),
        )
    }
}

fn modal_sheet_drag_anchor(
    offset: f32,
    origin: f32,
    distance: f32,
    partial: f32,
    velocity: f32,
    positional_threshold: f32,
    velocity_threshold: f32,
) -> (SheetAnchor, f32) {
    if partial <= f32::EPSILON || partial >= distance {
        let target = modal_sheet_release_target(
            offset,
            distance,
            velocity,
            positional_threshold,
            velocity_threshold,
        );
        return if target > 0.0 {
            (SheetAnchor::Hidden, target)
        } else {
            (SheetAnchor::Expanded, 0.0)
        };
    }
    let anchors = [
        (SheetAnchor::Expanded, 0.0),
        (SheetAnchor::Partial, partial),
        (SheetAnchor::Hidden, distance),
    ];
    if velocity >= velocity_threshold {
        return anchors
            .iter()
            .copied()
            .find(|(_, position)| *position > offset)
            .unwrap_or(anchors[2]);
    }
    if velocity <= -velocity_threshold {
        return anchors
            .iter()
            .copied()
            .rev()
            .find(|(_, position)| *position < offset)
            .unwrap_or(anchors[0]);
    }
    let dragged = offset - origin;
    if dragged.abs() >= positional_threshold.max(0.0) {
        if dragged > 0.0 {
            return anchors
                .iter()
                .copied()
                .find(|(_, position)| *position > origin + f32::EPSILON)
                .unwrap_or(anchors[2]);
        }
        return anchors
            .iter()
            .copied()
            .rev()
            .find(|(_, position)| *position < origin - f32::EPSILON)
            .unwrap_or(anchors[0]);
    }
    anchors
        .into_iter()
        .min_by(|(_, first), (_, second)| {
            (first - origin).abs().total_cmp(&(second - origin).abs())
        })
        .unwrap_or(anchors[0])
}

fn modal_sheet_spatial_spec(travel: f32) -> AnimationSpec {
    let settle_progress = (MODAL_SHEET_SPRING_VISIBILITY_THRESHOLD_PX
        / travel.abs().max(MODAL_SHEET_SPRING_VISIBILITY_THRESHOLD_PX))
    .min(1.0);
    AnimationSpec::spring(SpringSpec::new(0.9, 700.0).with_settle_progress(settle_progress))
}

fn modal_sheet_hide_spec(travel: f32) -> AnimationSpec {
    let settle_progress = (MODAL_SHEET_SPRING_VISIBILITY_THRESHOLD_PX
        / travel.abs().max(MODAL_SHEET_SPRING_VISIBILITY_THRESHOLD_PX))
    .min(1.0);
    AnimationSpec::spring(SpringSpec::new(1.0, 3800.0).with_settle_progress(settle_progress))
}

fn modal_sheet_effects_spec() -> AnimationSpec {
    AnimationSpec::spring(SpringSpec::new(1.0, 1600.0).with_settle_progress(0.01))
}

/// M3 Modal Bottom Sheet - slides up from the bottom with a drag handle.
///
/// Renders as an overlay so it is not clipped by parent containers.
/// Shows on `state.show()`, dismisses on `state.dismiss()` or scrim tap.
pub fn ModalBottomSheet(
    state: Rc<SheetState>,
    modifier: Modifier,
    content: View,
    mut config: BottomSheetConfig,
) -> View {
    if config.tonal_elevation == BottomSheetDefaults::TONAL_ELEVATION {
        config.tonal_elevation = Dp::ZERO;
    }
    let overlay = ambient_overlay();
    // Peek heights are Dp; the slide animation runs in px (pointer space).
    let peek_h = Dp(state.peek_height.get().max(config.peek_height.0));
    let mbs_id = state.key("modal");
    let sheet_height: Rc<Cell<f32>> =
        remember_with_key(format!("mbs_height_{mbs_id}"), || Cell::new(0.0));
    let viewport_height = repose_core::locals::get_window_container_height().max(0.0);
    let measured_height = sheet_height.get().max(0.0);
    let anim_distance = if measured_height > 0.0 {
        Dp(measured_height + 1.0)
    } else {
        Dp(peek_h.0.max(viewport_height) + 1.0)
    };
    let anim_distance_px = remember_with_key(format!("mbs_distance_{mbs_id}"), || {
        Cell::new(anim_distance.to_px().0)
    });
    anim_distance_px.set(anim_distance.to_px().0);
    let partial_offset_px = remember_with_key(format!("mbs_partial_{mbs_id}"), || Cell::new(0.0));
    let viewport_height_dp = remember_with_key(format!("mbs_viewport_{mbs_id}"), || Cell::new(0.0));
    viewport_height_dp.set(viewport_height);
    partial_offset_px.set(if state.partial_expansion {
        Dp(modal_sheet_partial_offset(measured_height, viewport_height))
            .to_px()
            .0
    } else {
        0.0
    });
    let overlay_guard = remember_with_key(format!("mbs_oguard_{mbs_id}"), || {
        RefCell::new(None::<OverlayGuard>)
    });

    // Fresh content each composition (builder captures content once).
    let current_content =
        remember_state_with_key(format!("mbs_c_{mbs_id}"), || Box(Modifier::new()));
    *current_content.borrow_mut() = content;

    let current_modifier = remember_state_with_key(format!("mbs_mod_{mbs_id}"), Modifier::new);
    *current_modifier.borrow_mut() = modifier;
    let current_config = remember_state_with_key(format!("mbs_cfg_{mbs_id}"), || config.clone());
    *current_config.borrow_mut() = config.clone();

    // Drag state -> offset_at_drag_start is the anim value when the drag began
    let drag_anchor_y: Rc<RefCell<f32>> =
        remember_state_with_key(format!("mbs_drag_y_{mbs_id}"), || 0.0);
    let offset_at_drag_start: Rc<RefCell<f32>> =
        remember_state_with_key(format!("mbs_drag_base_{mbs_id}"), || 0.0);
    let is_dragging: Rc<RefCell<bool>> =
        remember_state_with_key(format!("mbs_drag_{mbs_id}"), || false);
    let drag_samples: Rc<RefCell<VecDeque<DragSample>>> =
        remember_with_key(format!("mbs_drag_samples_{mbs_id}"), || {
            RefCell::new(VecDeque::new())
        });
    let drag_velocity: Rc<Cell<f32>> =
        remember_with_key(format!("mbs_drag_velocity_{mbs_id}"), || Cell::new(0.0));
    let drag_release_in_flight: Rc<Cell<bool>> =
        remember_with_key(format!("mbs_drag_release_{mbs_id}"), || Cell::new(false));

    let positional_threshold_px = MODAL_SHEET_POSITIONAL_THRESHOLD.to_px().0;
    let velocity_threshold_px = MODAL_SHEET_VELOCITY_THRESHOLD.to_px().0;

    let dh_source: Rc<MutableInteractionSource> = remember_with_key(
        format!("mbs_dh_src_{mbs_id}"),
        MutableInteractionSource::new,
    );

    let anim = remember_state_with_key(format!("mbs_anim_{mbs_id}"), || {
        AnimatedValue::new(
            anim_distance_px.get(),
            modal_sheet_spatial_spec(anim_distance_px.get()),
        )
    });
    let last_target = remember_state_with_key(format!("mbs_anim_target_{mbs_id}"), || f32::NAN);
    let last_spatial_motion =
        remember_with_key(format!("mbs_anim_spatial_{mbs_id}"), || Cell::new(true));
    let anim_key = format!("mbs_anim_driver_{mbs_id}");
    if state.is_visible() || anim.borrow().is_animating() {
        repose_core::animation_driver::touch(&anim_key);
    }

    if state.is_visible() && drag_release_in_flight.get() {
        drag_release_in_flight.set(false);
    }
    let release_in_flight = drag_release_in_flight.get();
    let anim_target = match state.anchor.get() {
        SheetAnchor::Expanded => 0.0,
        SheetAnchor::Partial => partial_offset_px.get(),
        SheetAnchor::Hidden => anim_distance_px.get(),
    };
    let spatial_motion = state.is_visible() || release_in_flight;

    {
        let mut a = anim.borrow_mut();
        let mut lt = last_target.borrow_mut();
        if !*is_dragging.borrow()
            && (lt.is_nan()
                || (*lt - anim_target).abs() > 1e-6
                || last_spatial_motion.get() != spatial_motion)
        {
            let velocity = a.current_velocity();
            let travel = anim_target - *a.get();
            a.set_spec(if spatial_motion {
                modal_sheet_spatial_spec(travel)
            } else {
                modal_sheet_hide_spec(travel)
            });
            a.set_target_with_velocity(anim_target, velocity);
            *lt = anim_target;
            last_spatial_motion.set(spatial_motion);
        }
        let still_animating = a.is_animating();
        if still_animating && !repose_core::animation_driver::is_registered(&anim_key) {
            let registered_anim = anim.clone();
            let registered_release_target = drag_release_in_flight.clone();
            repose_core::animation_driver::register_tracked(
                anim_key.clone(),
                Rc::new(RefCell::new(move || {
                    let still = registered_anim.borrow_mut().update();
                    if !still {
                        registered_release_target.set(false);
                    }
                    still
                })),
            );
        }
        if still_animating {
            request_frame();
        }
    }

    let scrim_target = if *is_dragging.borrow() {
        *anim.borrow().get() < (anim_distance_px.get() + partial_offset_px.get()) * 0.5
    } else {
        state.is_visible() && !drag_release_in_flight.get()
    };
    let scrim_progress =
        remember_with_key(format!("mbs_scrim_progress_{mbs_id}"), || Cell::new(0.0));
    scrim_progress.set(animate_f32_from(
        format!("mbs_scrim_{mbs_id}"),
        if scrim_target { 1.0 } else { 0.0 },
        if scrim_target { 1.0 } else { 0.0 },
        modal_sheet_effects_spec(),
    ));

    let sheet_visible = state.is_visible()
        || anim.borrow().is_animating()
        || *is_dragging.borrow()
        || (!state.is_visible() && scrim_progress.get() > 0.01);

    if sheet_visible {
        if overlay_guard.borrow().is_none()
            && let Some(overlay) = overlay.clone()
        {
            let builder: Rc<dyn Fn() -> View> = Rc::new({
                let state = state.clone();
                let anim = anim.clone();
                let anim_distance_px = anim_distance_px.clone();
                let partial_offset_px = partial_offset_px.clone();
                let viewport_height_dp = viewport_height_dp.clone();
                let sheet_height = sheet_height.clone();
                let current_modifier = current_modifier.clone();
                let current_content = current_content.clone();
                let current_config = current_config.clone();
                let drag_anchor_y = drag_anchor_y.clone();
                let offset_at_drag_start = offset_at_drag_start.clone();
                let is_dragging = is_dragging.clone();
                let drag_samples = drag_samples.clone();
                let drag_velocity = drag_velocity.clone();
                let drag_release_in_flight = drag_release_in_flight.clone();
                let last_target = last_target.clone();
                let last_spatial_motion = last_spatial_motion.clone();
                let scrim_progress = scrim_progress.clone();

                let dh_source = dh_source.clone();
                move || {
                    let modifier = current_modifier.borrow().clone();
                    let config = current_config.borrow().clone();
                    let off = modal_sheet_offset(*anim.borrow().get(), anim_distance_px.get());
                    let sheet_distance = anim_distance_px.get();
                    let overflow = if off < 0.0 { -off } else { 0.0 };
                    let scale_y = if overflow > 0.0 && sheet_distance > 1.0 {
                        (sheet_distance - 1.0 + overflow) / (sheet_distance - 1.0)
                    } else {
                        1.0
                    };
                    let content = current_content.borrow().clone();

                    let mut sheet_mod = modifier
                        .clone()
                        .fill_max_width()
                        .max_width(config.max_width)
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
                            let anim = anim.clone();
                            let anim_distance_px = anim_distance_px.clone();
                            let state = state.clone();
                            let drag_release_in_flight = drag_release_in_flight.clone();
                            let last_target = last_target.clone();
                            let last_spatial_motion = last_spatial_motion.clone();
                            let partial_offset_px = partial_offset_px.clone();
                            let viewport_height_dp = viewport_height_dp.clone();

                            move |size| {
                                if size.y.is_finite() && size.y > 0.0 {
                                    let height = Px(size.y).to_dp().0.max(0.0);
                                    if (sheet_height.get() - height).abs() > f32::EPSILON {
                                        sheet_height.set(height);
                                        let distance = Dp(height + 1.0).to_px().0;
                                        anim_distance_px.set(distance);
                                        if state.partial_expansion {
                                            let partial = modal_sheet_partial_offset(
                                                height,
                                                viewport_height_dp.get(),
                                            );
                                            partial_offset_px.set(Dp(partial).to_px().0);
                                        }
                                        if !state.is_visible() {
                                            let current = *anim.borrow().get();
                                            let velocity = anim.borrow().current_velocity();
                                            if anim.borrow().is_animating()
                                                || drag_release_in_flight.get()
                                            {
                                                let spatial = last_spatial_motion.get()
                                                    || drag_release_in_flight.get();
                                                let mut animation = anim.borrow_mut();
                                                animation.set_spec(if spatial {
                                                    modal_sheet_spatial_spec(distance - current)
                                                } else {
                                                    modal_sheet_hide_spec(distance - current)
                                                });
                                                animation
                                                    .set_target_with_velocity(distance, velocity);
                                                *last_target.borrow_mut() = distance;
                                                last_spatial_motion.set(spatial);
                                            } else {
                                                anim.borrow_mut().snap_to(distance);
                                            }
                                        }
                                        request_frame();
                                    }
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

                    if config.gestures_enabled && state.is_visible() {
                        // Nested scroll deltas advance the content offset. The sheet tracks
                        // pointer motion, so use the opposite sign at the sheet boundary.
                        let settle_sheet = {
                            let (anim, distance, partial, state) = (
                                anim.clone(),
                                anim_distance_px.clone(),
                                partial_offset_px.clone(),
                                state.clone(),
                            );
                            let (release, last_target, last_spatial) = (
                                drag_release_in_flight.clone(),
                                last_target.clone(),
                                last_spatial_motion.clone(),
                            );
                            Rc::new(move |velocity: f32| {
                                let distance_px = distance.get();
                                let current =
                                    modal_sheet_drag_offset(*anim.borrow().get(), distance_px);
                                let (anchor, target) = modal_sheet_confirmed_anchor(
                                    &state,
                                    current,
                                    current,
                                    distance_px,
                                    partial.get(),
                                    velocity,
                                    positional_threshold_px,
                                    velocity_threshold_px,
                                );
                                {
                                    let mut animation = anim.borrow_mut();
                                    animation.set_spec(modal_sheet_spatial_spec(target - current));
                                    animation.set_target_with_velocity(target, velocity);
                                }
                                *last_target.borrow_mut() = target;
                                last_spatial.set(true);
                                release.set(anchor == SheetAnchor::Hidden);
                                state.anchor.set_neq(anchor);
                                request_frame();
                            })
                        };
                        let push_sheet = {
                            let (anim, distance, partial, state) = (
                                anim.clone(),
                                anim_distance_px.clone(),
                                partial_offset_px.clone(),
                                state.clone(),
                            );
                            Rc::new(move |delta: f32| -> f32 {
                                let distance_px = distance.get();
                                let current =
                                    modal_sheet_drag_offset(*anim.borrow().get(), distance_px);
                                let snapshot =
                                    state.snapshot_anchor(current, partial.get(), distance_px);
                                if snapshot != state.anchor.get() {
                                    state.anchor.set_neq(snapshot);
                                }
                                let (lower, upper) = state.drag_bounds(partial.get(), distance_px);
                                let next = modal_sheet_drag_offset(current + delta, distance_px)
                                    .clamp(lower, upper);
                                let consumed = next - current;
                                if consumed.abs() > 0.001 {
                                    anim.borrow_mut().snap_to(next);
                                    request_frame();
                                }
                                consumed
                            })
                        };
                        let connection = NestedScrollConnection::new()
                            .on_pre_scroll({
                                let push = push_sheet.clone();
                                move |available: Vec2, source: NestedScrollSource| {
                                    if source == NestedScrollSource::UserInput && available.y > 0.0
                                    {
                                        Vec2 {
                                            x: 0.0,
                                            y: -push(-available.y),
                                        }
                                    } else {
                                        Vec2::ZERO
                                    }
                                }
                            })
                            .on_post_scroll({
                                let push = push_sheet.clone();
                                move |_consumed: Vec2,
                                      available: Vec2,
                                      source: NestedScrollSource| {
                                    if source == NestedScrollSource::UserInput {
                                        Vec2 {
                                            x: 0.0,
                                            y: -push(-available.y),
                                        }
                                    } else {
                                        Vec2::ZERO
                                    }
                                }
                            })
                            .on_pre_fling({
                                let (settle, anim, distance) =
                                    (settle_sheet.clone(), anim.clone(), anim_distance_px.clone());
                                move |available: Vec2, source: NestedScrollSource| {
                                    let current = modal_sheet_drag_offset(
                                        *anim.borrow().get(),
                                        distance.get(),
                                    );
                                    if source == NestedScrollSource::UserInput
                                        && available.y > 0.0
                                        && current > 0.01
                                    {
                                        settle(-available.y);
                                        available
                                    } else {
                                        Vec2::ZERO
                                    }
                                }
                            })
                            .on_post_fling({
                                let settle = settle_sheet.clone();
                                move |_consumed: Vec2, available: Vec2, _: NestedScrollSource| {
                                    if available.y.abs() > 0.001 {
                                        settle(-available.y);
                                        available
                                    } else {
                                        Vec2::ZERO
                                    }
                                }
                            });
                        sheet_mod = sheet_mod.nested_scroll(connection);
                    }

                    if config.gestures_enabled {
                        let drag_distance = anim_distance_px.clone();
                        sheet_mod = sheet_mod
                            .on_pointer_down({
                                let anim = anim.clone();
                                let state = state.clone();
                                let drag_release_in_flight = drag_release_in_flight.clone();
                                let drag_anchor_y = drag_anchor_y.clone();
                                let offset_at_drag_start = offset_at_drag_start.clone();
                                let is_dragging = is_dragging.clone();

                                let drag_samples = drag_samples.clone();
                                let drag_velocity = drag_velocity.clone();
                                let drag_distance = anim_distance_px.clone();
                                move |ev| {
                                    if !matches!(
                                        ev.event,
                                        PointerEventKind::Down(PointerButton::Primary)
                                    ) {
                                        return;
                                    }
                                    if !state.is_visible() {
                                        drag_release_in_flight.set(false);
                                        state.show();
                                    }
                                    let y = ev.position_in_window().y;
                                    *drag_anchor_y.borrow_mut() = y;
                                    *offset_at_drag_start.borrow_mut() = modal_sheet_offset(
                                        *anim.borrow().get(),
                                        drag_distance.get(),
                                    );

                                    let now = Instant::now();
                                    drag_samples.borrow_mut().clear();
                                    drag_velocity.set(update_drag_velocity(
                                        &mut drag_samples.borrow_mut(),
                                        y,
                                        now,
                                    ));
                                    *is_dragging.borrow_mut() = true;
                                }
                            })
                            .on_pointer_move({
                                let anim = anim.clone();
                                let state = state.clone();
                                let partial_offset_px = partial_offset_px.clone();
                                let drag_anchor_y = drag_anchor_y.clone();
                                let offset_at_drag_start = offset_at_drag_start.clone();
                                let is_dragging = is_dragging.clone();

                                let drag_samples = drag_samples.clone();
                                let drag_velocity = drag_velocity.clone();
                                let drag_distance = anim_distance_px.clone();
                                move |ev| {
                                    if !*is_dragging.borrow() {
                                        return;
                                    }
                                    let y = ev.position_in_window().y;
                                    let now = Instant::now();
                                    let velocity = update_drag_velocity(
                                        &mut drag_samples.borrow_mut(),
                                        y,
                                        now,
                                    );
                                    drag_velocity.set(velocity);

                                    let delta = y - *drag_anchor_y.borrow();
                                    let start_off = *offset_at_drag_start.borrow();
                                    let distance = drag_distance.get();
                                    let total =
                                        modal_sheet_drag_offset(start_off + delta, distance);
                                    let snapshot = state.snapshot_anchor(
                                        total,
                                        partial_offset_px.get(),
                                        distance,
                                    );
                                    if snapshot != state.anchor.get() {
                                        state.anchor.set_neq(snapshot);
                                    }
                                    let (lower, upper) =
                                        state.drag_bounds(partial_offset_px.get(), distance);
                                    anim.borrow_mut().snap_to(total.clamp(lower, upper));
                                    request_frame();
                                }
                            })
                            .on_pointer_up({
                                let anim = anim.clone();
                                let is_dragging = is_dragging.clone();
                                let state = state.clone();
                                let offset_at_drag_start = offset_at_drag_start.clone();
                                let anim_distance_px = drag_distance.clone();

                                let drag_samples = drag_samples.clone();
                                let drag_velocity = drag_velocity.clone();
                                let drag_release_in_flight = drag_release_in_flight.clone();
                                let last_target = last_target.clone();
                                let last_spatial_motion = last_spatial_motion.clone();
                                let partial_offset_px = partial_offset_px.clone();

                                move |ev| {
                                    if !*is_dragging.borrow() {
                                        return;
                                    }
                                    let y = ev.position_in_window().y;
                                    let now = Instant::now();
                                    let velocity = update_drag_velocity(
                                        &mut drag_samples.borrow_mut(),
                                        y,
                                        now,
                                    );
                                    drag_velocity.set(velocity);
                                    let release_velocity = drag_velocity.get();
                                    *is_dragging.borrow_mut() = false;
                                    drag_samples.borrow_mut().clear();

                                    let distance = anim_distance_px.get();
                                    let current_off =
                                        modal_sheet_drag_offset(*anim.borrow().get(), distance);
                                    let (anchor, target) = modal_sheet_confirmed_anchor(
                                        &state,
                                        current_off,
                                        *offset_at_drag_start.borrow(),
                                        distance,
                                        partial_offset_px.get(),
                                        release_velocity,
                                        positional_threshold_px,
                                        velocity_threshold_px,
                                    );
                                    {
                                        let mut animation = anim.borrow_mut();
                                        animation.set_spec(modal_sheet_spatial_spec(
                                            target - current_off,
                                        ));
                                        animation
                                            .set_target_with_velocity(target, release_velocity);
                                    }
                                    *last_target.borrow_mut() = target;
                                    last_spatial_motion.set(true);
                                    drag_release_in_flight.set(anchor == SheetAnchor::Hidden);
                                    state.anchor.set_neq(anchor);
                                    request_frame();
                                }
                            })
                            .on_pointer_cancel({
                                let anim = anim.clone();
                                let state = state.clone();
                                let offset_at_drag_start = offset_at_drag_start.clone();
                                let is_dragging = is_dragging.clone();

                                let drag_samples = drag_samples.clone();
                                let drag_release_in_flight = drag_release_in_flight.clone();
                                let last_target = last_target.clone();
                                let last_spatial_motion = last_spatial_motion.clone();

                                let anim_distance_px = anim_distance_px.clone();
                                let partial_offset_px = partial_offset_px.clone();

                                move |_| {
                                    if !*is_dragging.borrow() {
                                        return;
                                    }
                                    *is_dragging.borrow_mut() = false;
                                    drag_samples.borrow_mut().clear();

                                    let distance = anim_distance_px.get();
                                    let current =
                                        modal_sheet_drag_offset(*anim.borrow().get(), distance);
                                    let (anchor, target) = modal_sheet_confirmed_anchor(
                                        &state,
                                        current,
                                        *offset_at_drag_start.borrow(),
                                        distance,
                                        partial_offset_px.get(),
                                        0.0,
                                        positional_threshold_px,
                                        velocity_threshold_px,
                                    );
                                    {
                                        let mut animation = anim.borrow_mut();
                                        animation
                                            .set_spec(modal_sheet_spatial_spec(target - current));
                                        animation.set_target_with_velocity(target, 0.0);
                                    }
                                    *last_target.borrow_mut() = target;
                                    last_spatial_motion.set(true);
                                    drag_release_in_flight.set(anchor == SheetAnchor::Hidden);
                                    state.anchor.set_neq(anchor);
                                    request_frame();
                                }
                            });
                    }

                    if scale_y != 1.0 {
                        sheet_mod = sheet_mod.scale2(1.0, scale_y).transform_origin(0.5, 0.0);
                    }
                    let mut content_column_mod =
                        Modifier::new()
                            .fill_max_width()
                            .padding_values(PaddingValues {
                                bottom: sheet_bottom_inset_dp(&config),
                                ..Default::default()
                            });
                    if scale_y != 1.0 {
                        content_column_mod = content_column_mod
                            .scale2(1.0, 1.0 / scale_y)
                            .transform_origin(0.5, 0.0);
                    }
                    let sheet_body = Box(sheet_mod).child(Column(content_column_mod).child((
                        if let Some(handle) = config.drag_handle.clone() {
                            handle
                        } else if config.show_drag_handle {
                            let state = state.clone();
                            Row(Modifier::new()
                                .fill_max_width()
                                .justify_content(JustifyContent::CENTER))
                            .child(Box(Modifier::new()
                                .margin_vertical(Dp(22.0))
                                .width(config.drag_handle_width)
                                .height(config.drag_handle_height)
                                .background(config.drag_handle_color)
                                .clip_rounded(Dp(2.0))
                                .interaction_source(&dh_source)
                                .clickable()
                                .on_click(move || match state.anchor.get() {
                                    SheetAnchor::Expanded => state.dismiss(),
                                    SheetAnchor::Partial => state.expand(),
                                    SheetAnchor::Hidden => state.show(),
                                })))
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
                    let dismiss_on_click_outside = config.should_dismiss_on_click_outside;
                    let scrim_source = remember(MutableInteractionSource::new);
                    let mut scrim_m = Modifier::new()
                        .fill_max_size()
                        .semantics(
                            Semantics::new(Role::Button)
                                .with_label(l10n::get(MaterialString::CloseSheet)),
                        )
                        .background(config.scrim_color.with_alpha(scrim_alpha))
                        .input_blocker()
                        .focusable(false)
                        .on_scroll(|_| Vec2::default());
                    scrim_m = super::util::apply_m3_clickable_without_indication(
                        scrim_m,
                        &scrim_source,
                        true,
                        {
                            let s = state.clone();
                            move || {
                                if dismiss_on_click_outside {
                                    s.dismiss();
                                }
                            }
                        },
                    );
                    let scrim = Box(scrim_m);

                    ZStack(Modifier::new().fill_max_size().absolute()).child((scrim, sheet))
                }
            });

            let back_state = state.clone();
            let dismiss_on_back = config.should_dismiss_on_back_press;
            let back_handler: Rc<dyn Fn() -> bool> = Rc::new(move || {
                if dismiss_on_back {
                    if back_state.anchor.get() == SheetAnchor::Expanded
                        && back_state.partial_expansion
                    {
                        back_state.try_set_anchor(SheetAnchor::Partial);
                    } else {
                        back_state.dismiss();
                    }
                }
                dismiss_on_back
            });
            *overlay_guard.borrow_mut() =
                Some(overlay.show_guard_with_back(builder, 800.0, false, back_handler));
        }
    } else {
        *overlay_guard.borrow_mut() = None;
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
        assert_eq!(
            modal_sheet_release_target(30.0, 600.0, 100.0, 56.0, 125.0),
            0.0
        );
        assert_eq!(
            modal_sheet_release_target(100.0, 600.0, 0.0, 56.0, 125.0),
            0.0
        );
        assert_eq!(
            modal_sheet_release_target(301.0, 600.0, 0.0, 56.0, 125.0),
            600.0
        );
        assert_eq!(
            modal_sheet_release_target(590.0, 600.0, -50.0, 56.0, 125.0),
            600.0
        );
        assert_eq!(
            modal_sheet_release_target(500.0, 600.0, -50.0, 56.0, 125.0),
            0.0
        );
        assert_eq!(
            modal_sheet_release_target(100.0, 600.0, 200.0, 56.0, 125.0),
            600.0
        );
    }

    #[test]
    fn modal_sheet_partial_anchor_can_expand_and_dismiss() {
        let partial = modal_sheet_partial_offset(540.0, 600.0);
        assert_eq!(partial, 240.0);
        assert_eq!(modal_sheet_partial_offset(150.0, 600.0), 0.0);
        assert_eq!(
            modal_sheet_drag_anchor(40.0, 0.0, 541.0, partial, -200.0, 56.0, 125.0),
            (SheetAnchor::Expanded, 0.0)
        );
        assert_eq!(
            modal_sheet_drag_anchor(250.0, partial, 541.0, partial, 0.0, 56.0, 125.0),
            (SheetAnchor::Partial, partial)
        );
        assert_eq!(
            modal_sheet_drag_anchor(450.0, 450.0, 541.0, partial, 0.0, 56.0, 125.0),
            (SheetAnchor::Hidden, 541.0)
        );
        // Slow release (below velocity threshold) past the 56dp positional
        // threshold from Partial advances to Hidden instead of snapping back.
        assert_eq!(
            modal_sheet_drag_anchor(partial + 60.0, partial, 541.0, partial, 10.0, 56.0, 125.0),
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
            modal_sheet_confirmed_anchor(&state, 450.0, 240.0, 541.0, 240.0, 0.0, 56.0, 125.0),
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

pub fn BottomSheetScaffold(
    sheet_state: Rc<SheetState>,
    sheet_content: View,
    content: View,
    modifier: Modifier,
    mut config: BottomSheetConfig,
) -> View {
    let peek = Dp(sheet_state.peek_height.get().max(config.peek_height.0));
    config.peek_height = peek;
    let top_bar_height = config
        .top_bar
        .as_ref()
        .map(|bar| {
            let mut engine = repose_ui::layout::LayoutEngine::new();
            let (_, h_px) =
                engine.intrinsic_size(bar, repose_ui::layout::IntrinsicSizeMode::MaxContent);
            Px(h_px).to_dp()
        })
        .unwrap_or(Dp::ZERO);
    let top_bar = config.top_bar.take();
    let snackbar_host = config.snackbar_host.take();
    let state = sheet_state.clone();
    let drag_y = remember_mutable_with_key(state.key("scaffold-drag"), || 0.0f32);
    let drag_dirty = remember_mutable_with_key(state.key("scaffold-drag-dirty"), || false);
    let drag_residual = remember_mutable_with_key(state.key("scaffold-residual"), || 0.0f32);
    let release_seq = remember_mutable_with_key(state.key("scaffold-release-seq"), || 0u32);
    let sheet_h = remember_mutable_with_key(state.key("scaffold-height"), || 0.0f32);
    let anchor = state.current_anchor();
    let distance_px = (*sheet_h.get()).max(0.0);
    let peek_px = peek.to_px().0;
    let partial_px = (distance_px - peek_px).max(0.0);
    let target_offset = state.anchor_offset(anchor, partial_px, distance_px);
    let offset = animate_f32_from(
        state.key("scaffold-offset"),
        target_offset,
        target_offset,
        theme().motion.default_spatial,
    );
    let dragging = *drag_dirty.get();
    let residual = if dragging {
        0.0
    } else {
        animate_f32_from(
            format!("{}:residual:{}", state.key("scaffold"), *release_seq.get()),
            *drag_residual.get(),
            0.0,
            theme().motion.fast_spatial,
        )
    };
    let translate_y = offset + if dragging { *drag_y.get() } else { residual };
    let partial_expansion = state.partial_expansion;
    let sheet = BottomSheet(
        state.is_visible(),
        {
            let state = state.clone();
            move || state.dismiss()
        },
        Modifier::new(),
        sheet_content,
        config,
    );
    let sheet_wrapped = Box(Modifier::new()
        .fill_max_width()
        .on_size_changed({
            let sheet_h = sheet_h.clone();
            move |size| {
                if size.y.is_finite() && size.y > 0.0 {
                    sheet_h.set_neq(size.y);
                }
            }
        })
        .translate(0.0, translate_y)
        .draggable_with_end(
            {
                let drag_y = drag_y.clone();
                let drag_dirty = drag_dirty.clone();
                move |delta| {
                    drag_dirty.set(true);
                    let lo = (-offset).min(0.0);
                    let hi = (distance_px - offset).max(0.0);
                    drag_y.update(|y| *y = (*y + delta.y).clamp(lo, hi));
                }
            },
            {
                let drag_y = drag_y.clone();
                let drag_dirty = drag_dirty.clone();
                let drag_residual = drag_residual.clone();
                let release_seq = release_seq.clone();
                let state = state.clone();
                move || {
                    if !*drag_dirty.get() {
                        return;
                    }
                    drag_dirty.set(false);
                    let dy = *drag_y.get();
                    drag_y.set(0.0);
                    drag_residual.set(dy);
                    release_seq.update(|n| *n = n.wrapping_add(1));
                    let total = offset + dy;
                    let target = if total >= (partial_px + distance_px) * 0.5 {
                        SheetAnchor::Hidden
                    } else if partial_expansion && total > partial_px * 0.5 {
                        SheetAnchor::Partial
                    } else {
                        SheetAnchor::Expanded
                    };
                    match target {
                        SheetAnchor::Hidden => state.dismiss(),
                        SheetAnchor::Partial => state.partial_expand(),
                        SheetAnchor::Expanded => state.expand(),
                    }
                }
            },
        ))
    .child(sheet);
    let mut children: Vec<View> = Vec::new();
    if let Some(top) = top_bar {
        children.push(
            Box(Modifier::new()
                .absolute()
                .inset(Some(Dp::ZERO), Some(Dp::ZERO), Some(Dp::ZERO), None)
                .z_index(2.0))
            .child(top),
        );
    }
    children.push(
        Box(Modifier::new()
            .fill_max_size()
            .padding_values(PaddingValues {
                left: Dp::ZERO,
                right: Dp::ZERO,
                top: top_bar_height,
                bottom: peek,
            }))
        .child(content),
    );
    children.push(
        Column(
            Modifier::new()
                .fill_max_size()
                .z_index(1.0)
                .justify_content(repose_core::JustifyContent::FLEX_END),
        )
        .child(sheet_wrapped),
    );
    if let Some(host) = snackbar_host {
        children.push(
            Column(
                Modifier::new()
                    .absolute()
                    .fill_max_size()
                    .z_index(3.0)
                    .padding_values(PaddingValues {
                        left: Dp::ZERO,
                        right: Dp::ZERO,
                        top: Dp::ZERO,
                        bottom: peek + Dp(16.0),
                    })
                    .justify_content(repose_core::JustifyContent::FLEX_END)
                    .align_items(repose_core::AlignItems::CENTER),
            )
            .child(host),
        );
    }
    ZStack(modifier.fill_max_size()).with_children(children)
}
