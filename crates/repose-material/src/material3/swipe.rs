#![allow(non_snake_case)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use web_time::Duration;

use repose_core::animation::AnimationSpec;
use repose_core::*;
use repose_ui::{Box, ViewExt};

use super::*;

/// Configuration for swipe-to-dismiss.
#[derive(Clone, Debug)]
pub struct SwipeToDismissConfig {
    pub modifier: Modifier,
    pub dismiss_threshold: f32,
    pub dismissed_offset: f32,
    pub animation_spec: AnimationSpec,
    pub gestures_enabled: bool,
    pub enable_dismiss_from_start_to_end: bool,
    pub enable_dismiss_from_end_to_start: bool,
}

impl Default for SwipeToDismissConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            dismiss_threshold: SwipeToDismissDefaults::POSITIONAL_THRESHOLD.0,
            dismissed_offset: SwipeToDismissDefaults::DISMISSED_OFFSET.0,
            animation_spec: AnimationSpec::tween(Duration::from_millis(300), Easing::FastOutSlowIn),
            gestures_enabled: true,
            enable_dismiss_from_start_to_end: true,
            enable_dismiss_from_end_to_start: true,
        }
    }
}

/// Direction for the dismiss action.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DismissDirection {
    StartToEnd,
    EndToStart,
    Both,
}

/// Resolved state for swipe-to-dismiss.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DismissValue {
    Default,
    DismissedToStart,
    DismissedToEnd,
}

/// Swipe direction of the dismissible content, mirroring Compose
/// `SwipeToDismissBoxState.dismissDirection`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SwipeDirection {
    #[default]
    None,
    StartToEnd,
    EndToStart,
}

pub struct SwipeToDismissState {
    swipeable: Rc<RefCell<repose_core::SwipeableState<DismissValue>>>,
    config: RefCell<SwipeToDismissConfig>,
    confirm: RefCell<Option<Rc<dyn Fn(DismissValue) -> bool>>>,
    dismiss_offset: Cell<f32>,
    last_notified_settled: Cell<DismissValue>,
}

impl Default for SwipeToDismissState {
    fn default() -> Self {
        Self::new()
    }
}

impl SwipeToDismissState {
    pub fn new() -> Self {
        Self::with_config(SwipeToDismissConfig::default())
    }

    fn anchors_for(offset: f32, config: &SwipeToDismissConfig) -> Vec<(f32, DismissValue)> {
        if offset <= 0.0 {
            return vec![(0.0, DismissValue::Default)];
        }
        let mut anchors = vec![(0.0, DismissValue::Default)];
        if config.enable_dismiss_from_end_to_start {
            anchors.push((-offset, DismissValue::DismissedToStart));
        }
        if config.enable_dismiss_from_start_to_end {
            anchors.push((offset, DismissValue::DismissedToEnd));
        }
        anchors.sort_by(|(a, _), (b, _)| a.partial_cmp(b).unwrap());
        anchors
    }

    fn swipeable_config(config: &SwipeToDismissConfig) -> repose_core::SwipeableConfig {
        let threshold_dp = config.dismiss_threshold;
        repose_core::SwipeableConfig {
            animation_spec: config.animation_spec,
            positional_threshold_px: Some(Rc::new(move |_| Dp(threshold_dp).to_px().0)),
            velocity_threshold: Dp(125.0).to_px().0,
            reverse_direction: locals::text_direction() == locals::TextDirection::Rtl,
            ..Default::default()
        }
    }

    pub fn with_config(config: SwipeToDismissConfig) -> Self {
        Self::with_config_and_initial(config, DismissValue::Default)
    }

    pub fn with_config_and_initial(config: SwipeToDismissConfig, initial: DismissValue) -> Self {
        let swipeable = repose_core::SwipeableState::new_with_initial(
            vec![(0.0, DismissValue::Default)],
            Self::swipeable_config(&config),
            initial,
        );
        Self {
            swipeable: Rc::new(RefCell::new(swipeable)),
            config: RefCell::new(config),
            confirm: RefCell::new(None),
            dismiss_offset: Cell::new(0.0),
            last_notified_settled: Cell::new(DismissValue::Default),
        }
    }

    /// Install a veto consulted whenever a new settled target is chosen
    /// (Compose `confirmValueChange`). Returning false keeps the settled value.
    pub fn set_confirm_value_change(&self, confirm: impl Fn(DismissValue) -> bool + 'static) {
        *self.confirm.borrow_mut() = Some(Rc::new(confirm));
    }

    fn apply_config(&self, config: &SwipeToDismissConfig) {
        *self.config.borrow_mut() = config.clone();
        let width = self.dismiss_offset.get();
        let anchors = Self::anchors_for(width, config);
        let swipeable = self.swipeable.borrow();
        swipeable.update_anchors(anchors, Some(swipeable.target_value()));
        swipeable.set_config(Self::swipeable_config(config));
        let confirm = self.confirm.borrow().as_ref().map(|f| {
            let f = f.clone();
            Rc::new(move |v: &DismissValue| f(*v)) as Rc<dyn Fn(&DismissValue) -> bool>
        });
        swipeable.set_confirm_target(confirm);
    }

    /// Currently measured content width in px (0 before first layout).
    pub fn dismiss_offset(&self) -> f32 {
        self.dismiss_offset.get()
    }

    /// Update the dismissed anchors from the measured content width, in
    /// place: the running animation, drag and target are preserved.
    pub fn set_dismiss_offset(&self, offset: f32) {
        if offset <= 0.0 || (self.dismiss_offset.get() - offset).abs() < 0.5 {
            return;
        }
        self.dismiss_offset.set(offset);
        let anchors = Self::anchors_for(offset, &self.config.borrow());
        let swipeable = self.swipeable.borrow();
        swipeable.update_anchors(anchors, Some(swipeable.target_value()));
    }

    /// Current animated offset in logical px.
    pub fn offset(&self) -> f32 {
        self.swipeable.borrow().offset()
    }

    /// Snap instantly to an offset (used during active drag).
    pub fn set_offset_instant(&self, off: f32) {
        self.swipeable.borrow().snap_to(off);
    }

    /// Whether the offset is currently nearest a dismissed anchor.
    pub fn is_dismissed(&self) -> bool {
        self.swipeable.borrow().current_value() != DismissValue::Default
    }

    /// The last anchor the offset settled at.
    pub fn settled_value(&self) -> DismissValue {
        self.swipeable.borrow().settled_value()
    }

    /// The anchor the offset is currently animating toward.
    pub fn target_value(&self) -> DismissValue {
        self.swipeable.borrow().target_value()
    }

    /// Current swipe direction derived from the logical offset sign.
    pub fn direction(&self) -> SwipeDirection {
        let off = self.swipeable.borrow().offset();
        if off > 0.5 {
            SwipeDirection::StartToEnd
        } else if off < -0.5 {
            SwipeDirection::EndToStart
        } else {
            SwipeDirection::None
        }
    }

    /// Whether the item has settled at a dismissed anchor (Compose
    /// `settledValue` dismissed): gestures are disabled from here.
    pub fn is_settled_dismissed(&self) -> bool {
        self.settled_value() != DismissValue::Default
    }

    /// Animate to the end-to-start dismissed position. No-op when that
    /// anchor is not enabled.
    pub fn dismiss(&self) {
        self.swipeable
            .borrow()
            .animate_to(&DismissValue::DismissedToStart);
    }

    /// Animate to the dismissed anchor for `value`.
    pub fn dismiss_to_value(&self, value: DismissValue) {
        self.swipeable.borrow().animate_to(&value);
    }

    /// Animate to the dismissed position with custom offset sign.
    pub fn dismiss_to(&self, offset: f32) {
        let value = if offset < 0.0 {
            DismissValue::DismissedToStart
        } else {
            DismissValue::DismissedToEnd
        };
        self.swipeable.borrow().animate_to(&value);
    }

    /// Snap instantly to the anchor for `value`.
    pub fn snap_to_value(&self, value: DismissValue) {
        self.swipeable.borrow().snap_to_value(&value);
    }

    /// Animate back to origin. Gestures stay disabled until the reset
    /// animation settles at Default.
    pub fn reset(&self) {
        self.swipeable.borrow().animate_to(&DismissValue::Default);
    }

    fn try_handle_dismiss(&self, on_dismiss: &Option<Rc<dyn Fn()>>) {
        let settled = self.settled_value();
        if settled == DismissValue::Default {
            self.last_notified_settled.set(DismissValue::Default);
        } else if self.last_notified_settled.get() != settled {
            self.last_notified_settled.set(settled);
            if let Some(cb) = on_dismiss {
                cb();
            }
        }
    }
}

/// M3 SwipeToDismiss - wraps content that can be swiped to reveal
/// a `background` action view. On release past the threshold the content
/// settles at the dismissed anchor and `on_dismiss` fires **once**.
///
/// The gesture logic uses `SwipeableState<DismissValue>` internally, so it
/// supports both left and right dismiss directions based on the config.
pub fn SwipeToDismiss(
    state: Rc<SwipeToDismissState>,
    on_dismiss: Option<Rc<dyn Fn()>>,
    background: View,
    content: View,
    modifier: Modifier,
    config: SwipeToDismissConfig,
) -> View {
    state.apply_config(&config);
    let logical_offset = state.offset();
    state.try_handle_dismiss(&on_dismiss);

    let rtl = locals::text_direction() == locals::TextDirection::Rtl;
    let sign = if rtl { -1.0 } else { 1.0 };
    let width = state.dismiss_offset();
    let display_offset = if width > 0.0 {
        (logical_offset * sign).clamp(-width, width)
    } else {
        logical_offset * sign
    };

    let outer_swipeable = state.swipeable.clone();
    let on_down = {
        let sw = outer_swipeable.clone();
        move |e: PointerEvent| {
            sw.borrow().on_pointer_down_at(e.window_position, e.id.0);
        }
    };
    let on_move = {
        let sw = outer_swipeable.clone();
        move |e: PointerEvent| {
            if sw.borrow().on_pointer_move_at(e.window_position, e.id.0) {
                e.consume();
            }
        }
    };
    let on_up = {
        let sw = outer_swipeable.clone();
        move |e: PointerEvent| {
            sw.borrow().on_pointer_up_at(e.window_position, e.id.0);
        }
    };
    let on_cancel = {
        let sw = outer_swipeable.clone();
        move |e: PointerEvent| {
            sw.borrow().on_pointer_cancel_at(e.window_position, e.id.0);
        }
    };

    let width_state = state.clone();
    let mut content_modifier = Modifier::new()
        .translate(display_offset, 0.0)
        .on_size_changed({
            move |size| {
                if size.x > 0.0 {
                    width_state.set_dismiss_offset(size.x);
                    repose_core::request_frame();
                }
            }
        });
    if let Some(dismiss) = on_dismiss.clone() {
        content_modifier = content_modifier.on_dismiss(move || dismiss());
    }

    let mut outer_modifier = modifier;
    if config.gestures_enabled && !state.is_settled_dismissed() {
        outer_modifier = outer_modifier
            .on_pointer_down(on_down)
            .on_pointer_move(on_move)
            .on_pointer_up(on_up)
            .on_pointer_cancel(on_cancel);
    }

    Box(outer_modifier).child((
        Box(Modifier::new().fill_max_size().absolute()).child(background),
        Box(content_modifier).child(content),
    ))
}
