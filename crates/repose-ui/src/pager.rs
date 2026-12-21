//! Drag-following pagers with snapping.
//!
//! [`HorizontalPager`] and [`VerticalPager`] lay out the pages around the
//! current continuous position, so a drag moves the pages under the finger and
//! a release snaps to the nearest page (or one page further when the release
//! velocity is high). [`PagerState`] exposes that position so indicators can
//! follow the drag.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use repose_core::*;
use web_time::Instant;

use crate::ViewExt;
use crate::subcompose::box_with_constraints_with_key;

/// Configuration for [`HorizontalPager`] and [`VerticalPager`].
#[derive(Clone)]
pub struct PagerConfig {
    pub modifier: Modifier,
    pub page_spacing: Dp,
    pub user_scroll_enabled: bool,
    pub content_padding: PaddingValues,
    /// How many pages to lay out on each side of the settled page.
    pub beyond_viewport_page_count: usize,
    /// Release speed in px/s above which a drag moves a whole page even when
    /// the page has not travelled past its halfway point.
    pub fling_velocity_threshold: f32,
    /// Spec used when a release snaps to a page.
    pub snap_spec: AnimationSpec,
    /// Page size: fill the viewport, or a fixed main-axis size that leaves
    /// neighbouring pages visible (Compose `PageSize`).
    pub page_size: PagerPageSize,
    /// Lay pages out from the end and invert the drag/fling direction
    /// (Compose `reverseLayout`).
    pub reverse_layout: bool,
}

/// Main-axis size of each page (Compose `PageSize`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PagerPageSize {
    /// One page fills the viewport.
    Fill,
    /// Every page is this wide, so several can be visible.
    Fixed(Dp),
}

impl Default for PagerConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            page_spacing: Dp::ZERO,
            user_scroll_enabled: true,
            content_padding: PaddingValues::default(),
            beyond_viewport_page_count: 1,
            fling_velocity_threshold: 400.0,
            snap_spec: AnimationSpec::spring_gentle(),
            page_size: PagerPageSize::Fill,
            reverse_layout: false,
        }
    }
}

struct PagerInner {
    position: Signal<f32>,
    page_count: Signal<usize>,
    animation: Option<AnimatedValue<f32>>,
    animation_target: f32,
    settled_frozen: usize,
    scroll_in_progress: bool,
    /// Page requested for the next measure (Compose `requestScrollToPage`).
    requested: Signal<Option<usize>>,
}

struct DragState {
    active: bool,
    /// `Some(true)` when the gesture is moving along the pager axis,
    /// `Some(false)` when it was claimed by the cross axis.
    along_axis: Option<bool>,
    start_primary: f32,
    start_cross: f32,
    start_position: f32,
    last_primary: f32,
    last_time: Option<Instant>,
    velocity: f32,
}

impl DragState {
    fn new() -> Self {
        Self {
            active: false,
            along_axis: None,
            start_primary: 0.0,
            start_cross: 0.0,
            start_position: 0.0,
            last_primary: 0.0,
            last_time: None,
            velocity: 0.0,
        }
    }
}

static NEXT_PAGER_ID: AtomicU64 = AtomicU64::new(0);

/// Continuous position and snap animation of a pager.
///
/// `position` is measured in pages: `2.0` means page index 2 is settled at the
/// viewport origin, `2.5` means the pager has been dragged half a page
/// backwards. [`current_page`](Self::current_page) is the nearest page.
pub struct PagerState {
    inner: Rc<RefCell<PagerInner>>,
    drag: Rc<RefCell<DragState>>,
    /// Page extent along the scroll axis, in physical px, published by the
    /// pager each time it measures itself.
    page_extent: Rc<Cell<f32>>,
    /// Whether the pager is laid out in reverse, published by the pager.
    reverse: Rc<Cell<bool>>,
    tick_key: String,
}

impl PagerState {
    pub fn new(page_count: usize) -> Self {
        Self {
            inner: Rc::new(RefCell::new(PagerInner {
                position: signal(0.0),
                page_count: signal(page_count),
                animation: None,
                animation_target: 0.0,
                settled_frozen: 0,
                scroll_in_progress: false,
                requested: signal(None::<usize>),
            })),
            drag: Rc::new(RefCell::new(DragState::new())),
            page_extent: Rc::new(Cell::new(0.0)),
            reverse: Rc::new(Cell::new(false)),
            tick_key: format!(
                "pager_tick:{}",
                NEXT_PAGER_ID.fetch_add(1, Ordering::Relaxed)
            ),
        }
    }

    /// Jump to `page` at the next layout pass without animating
    /// (Compose `requestScrollToPage`).
    pub fn request_scroll_to_page(&self, page: usize) {
        let mut inner = self.inner.borrow_mut();
        inner.animation = None;
        inner.requested.set(Some(page));
        drop(inner);
        repose_core::request_frame();
    }

    /// Consume a pending [`request_scroll_to_page`](Self::request_scroll_to_page).
    pub(crate) fn apply_requested(&self) {
        let mut inner = self.inner.borrow_mut();
        let Some(requested) = inner.requested.get() else {
            return;
        };
        inner.requested.set(None);
        let max = inner.page_count.get().saturating_sub(1) as f32;
        let target = (requested as f32).clamp(0.0, max);
        inner.position.set_neq(target);
        inner.animation = None;
        inner.animation_target = target;
        inner.settled_frozen = target.round() as usize;
        inner.scroll_in_progress = false;
        self.drag.borrow_mut().active = false;
        self.drag.borrow_mut().along_axis = None;
    }

    /// The continuous position in pages.
    pub fn position(&self) -> f32 {
        self.inner.borrow().position.get()
    }

    /// Whether there are pages after the current position
    /// (Compose `canScrollForward`).
    pub fn can_scroll_forward(&self) -> bool {
        self.position() < (self.page_count().saturating_sub(1)) as f32
    }

    /// Whether there are pages before the current position
    /// (Compose `canScrollBackward`).
    pub fn can_scroll_backward(&self) -> bool {
        self.position() > 0.0
    }

    /// The page closest to the current position.
    ///
    /// Mirrors Compose's `PagerState.currentPage`: it updates continuously
    /// while scrolling (by drag or animation) and does not jump to an
    /// animation's destination. See [`target_page`](Self::target_page) for
    /// the intended settle page during a scroll.
    pub fn current_page(&self) -> usize {
        let max = self.page_count().saturating_sub(1) as f32;
        self.position().round().clamp(0.0, max) as usize
    }

    /// The page the current scroll started from.
    ///
    /// Mirrors Compose's `PagerState.settledPage`: frozen at the page where
    /// the running drag or animation began, and equal to
    /// [`current_page`](Self::current_page) when idle.
    pub fn settled_page(&self) -> usize {
        let inner = self.inner.borrow();
        if inner.scroll_in_progress {
            inner.settled_frozen
        } else {
            drop(inner);
            self.current_page()
        }
    }

    /// The page this pager intends to settle on.
    ///
    /// Mirrors Compose's `PagerState.targetPage`: while a snap animation is
    /// running this is its destination, so button handlers can accumulate
    /// rapid taps with `set_page(target_page() + 1)` instead of collapsing
    /// onto the first target. When idle it equals
    /// [`current_page`](Self::current_page); during a drag the settle page
    /// is only decided at release, so this also reports `current_page`.
    pub fn target_page(&self) -> usize {
        let inner = self.inner.borrow();
        if inner.animation.is_some() {
            let max = inner.page_count.get().saturating_sub(1) as f32;
            inner.animation_target.round().clamp(0.0, max) as usize
        } else {
            drop(inner);
            self.current_page()
        }
    }

    /// How far the pager sits from [`current_page`](Self::current_page), in
    /// `-0.5..=0.5` pages. Positive means the next page is being revealed.
    pub fn current_page_offset_fraction(&self) -> f32 {
        let position = self.position();
        position - position.round()
    }

    pub fn page_count(&self) -> usize {
        self.inner.borrow().page_count.get()
    }

    /// Animate to `page`, clamped to the page range.
    pub fn set_page(&self, page: usize) {
        self.animate_scroll_to_page(page, AnimationSpec::spring_gentle());
    }

    /// Animate to `page` with an explicit spec.
    pub fn animate_scroll_to_page(&self, page: usize, spec: AnimationSpec) {
        let max = self.page_count().saturating_sub(1);
        self.animate_to_position(page.min(max) as f32, spec);
    }

    /// Jump to `page` without animating.
    pub fn scroll_to_page(&self, page: usize) {
        let max = self.page_count().saturating_sub(1);
        let target = page.min(max) as f32;
        let mut inner = self.inner.borrow_mut();
        inner.animation = None;
        inner.animation_target = target;
        inner.scroll_in_progress = false;
        inner.position.set_neq(target);
    }

    /// Update the page count, clamping the position into range.
    pub fn set_page_count(&self, count: usize) {
        let max = count.saturating_sub(1) as f32;
        let mut inner = self.inner.borrow_mut();
        inner.page_count.set_neq(count);
        let position = inner.position.get();
        if position > max || inner.animation_target > max {
            inner.animation = None;
            inner.animation_target = max;
            inner.scroll_in_progress = false;
            inner.position.set_neq(position.min(max));
        }
    }

    /// Whether a snap animation is currently running.
    pub fn is_animating(&self) -> bool {
        self.inner.borrow().animation.is_some()
    }

    /// Move the pager by `delta_pages` pages without animating. Positive
    /// values reveal later pages, negative earlier ones.
    pub fn scroll_by_pages(&self, delta_pages: f32) {
        if !delta_pages.is_finite() {
            return;
        }
        let max = (self.page_count().saturating_sub(1)) as f32;
        let mut inner = self.inner.borrow_mut();
        inner.animation = None;
        inner.scroll_in_progress = false;
        let position = (inner.position.get() + delta_pages).clamp(0.0, max);
        inner.animation_target = position;
        inner.position.set_neq(position);
    }

    fn begin_drag(&self, primary: f32, cross: f32) {
        let mut inner = self.inner.borrow_mut();
        inner.animation = None;
        let position = inner.position.get();
        if !inner.scroll_in_progress {
            let max = inner.page_count.get().saturating_sub(1) as f32;
            inner.settled_frozen = position.round().clamp(0.0, max) as usize;
            inner.scroll_in_progress = true;
        }
        drop(inner);

        let mut drag = self.drag.borrow_mut();
        drag.active = true;
        drag.along_axis = None;
        drag.start_primary = primary;
        drag.start_cross = cross;
        drag.start_position = position;
        drag.last_primary = primary;
        drag.last_time = Some(repose_core::animation::now());
        drag.velocity = 0.0;
    }

    fn drag(&self, primary: f32, cross: f32) {
        let extent = self.page_extent.get();
        if extent <= 0.0 {
            return;
        }
        let mut drag = self.drag.borrow_mut();
        if !drag.active {
            return;
        }
        if drag.along_axis.is_none() {
            let along = (primary - drag.start_primary).abs();
            let across = (cross - drag.start_cross).abs();
            let slop = Dp(8.0).to_px().0.max(4.0);
            if along.max(across) < slop {
                return;
            }
            let claimed = along >= across;
            drag.along_axis = Some(claimed);
            if !claimed {
                drag.active = false;
                return;
            }
        }

        let now = repose_core::animation::now();
        if let Some(last) = drag.last_time {
            let dt = now.duration_since(last).as_secs_f32();
            if dt > 1e-4 {
                let instant = (primary - drag.last_primary) / dt;
                drag.velocity = drag.velocity * 0.6 + instant * 0.4;
            }
        }
        drag.last_primary = primary;
        drag.last_time = Some(now);

        let max = (self.page_count().saturating_sub(1)) as f32;
        let travelled = (primary - drag.start_primary) / extent;
        let travelled = if self.reverse.get() {
            travelled
        } else {
            -travelled
        };
        let position = (drag.start_position + travelled).clamp(0.0, max);
        drop(drag);

        self.inner.borrow_mut().position.set_neq(position);
    }

    fn end_drag(&self, fling_threshold: f32, spec: AnimationSpec) {
        let mut drag = self.drag.borrow_mut();
        let was_along_axis = drag.along_axis == Some(true);
        let velocity = drag.velocity;
        // The gesture may move at most one page from where it started, so the
        // anchor must not follow the rounded position as the drag crosses half
        // a page.
        let anchor = drag.start_position.round();
        drag.active = false;
        drag.along_axis = None;
        drop(drag);

        if !was_along_axis {
            self.snap_to_nearest(spec);
            return;
        }

        let position = self.position();
        let max = (self.page_count().saturating_sub(1)) as f32;
        // Position grows when the finger moves toward the start edge, so the
        // release velocity points the opposite way from the page it reveals,
        // unless the pager is reversed.
        let fling = if velocity.abs() > fling_threshold {
            if self.reverse.get() {
                velocity.signum()
            } else {
                -velocity.signum()
            }
        } else {
            0.0
        };
        let target = if fling == 0.0 {
            position.round()
        } else {
            (position + fling).round()
        };
        // A single gesture moves at most one page, so a fast flick out of a
        // half-dragged page cannot skip over the neighbour.
        let target = target.clamp(anchor - 1.0, anchor + 1.0).clamp(0.0, max);
        self.animate_to_position(target, spec);
    }

    fn cancel_drag(&self, spec: AnimationSpec) {
        let mut drag = self.drag.borrow_mut();
        drag.active = false;
        drag.along_axis = None;
        drop(drag);
        self.snap_to_nearest(spec);
    }

    /// Settle on the closest page when a touch stopped a snap animation
    /// without becoming a drag.
    fn snap_to_nearest(&self, spec: AnimationSpec) {
        let position = self.position();
        if (position - position.round()).abs() < 1e-4 {
            self.inner.borrow_mut().scroll_in_progress = false;
            return;
        }
        let max = (self.page_count().saturating_sub(1)) as f32;
        let target = position.round().clamp(0.0, max);
        self.animate_to_position(target, spec);
    }

    fn animate_to_position(&self, target: f32, spec: AnimationSpec) {
        let mut inner = self.inner.borrow_mut();
        let current = inner.position.get();
        if (current - target).abs() < 1e-4 {
            inner.animation = None;
            inner.animation_target = target;
            inner.scroll_in_progress = false;
            inner.position.set_neq(target);
            return;
        }
        if !inner.scroll_in_progress {
            let max = inner.page_count.get().saturating_sub(1) as f32;
            inner.settled_frozen = current.round().clamp(0.0, max) as usize;
            inner.scroll_in_progress = true;
        }
        let mut animation = AnimatedValue::new(current, spec);
        animation.set_target(target);
        inner.animation = Some(animation);
        inner.animation_target = target;
        drop(inner);
        self.register_tick();
        request_frame();
    }

    fn register_tick(&self) {
        let inner = self.inner.clone();
        let key = self.tick_key.clone();
        animation_driver::register(
            key,
            Rc::new(RefCell::new(move || {
                let mut inner = inner.borrow_mut();
                let (still, value) = {
                    let Some(animation) = inner.animation.as_mut() else {
                        return false;
                    };
                    let still = animation.update();
                    (still, *animation.get())
                };
                inner.position.set_neq(value);
                if !still {
                    inner.position.set_neq(inner.animation_target);
                    inner.animation = None;
                    inner.scroll_in_progress = false;
                }
                still
            })),
        );
    }
}

impl PagerState {
    fn set_page_extent(&self, px: f32) {
        self.page_extent.set(px);
    }
}

fn pager_pages(
    state: &PagerState,
    page_builder: &Rc<dyn Fn(usize) -> View>,
    config: &PagerConfig,
    scope: BoxWithConstraintsScope,
    horizontal: bool,
) -> View {
    state.apply_requested();
    let padding = config.content_padding;
    let (start_padding, end_padding, cross_padding) = if horizontal {
        (padding.left, padding.right, (padding.top, padding.bottom))
    } else {
        (padding.top, padding.bottom, (padding.left, padding.right))
    };
    let (extent, cross) = if horizontal {
        (scope.max_width, scope.max_height)
    } else {
        (scope.max_height, scope.max_width)
    };
    let extent = if extent.0.is_finite() {
        extent
    } else {
        Dp::ZERO
    };
    let cross = if cross.0.is_finite() { cross } else { Dp::ZERO };

    let available = Dp((extent.0 - start_padding.0 - end_padding.0).max(0.0));
    let page_extent = match config.page_size {
        PagerPageSize::Fill => available,
        PagerPageSize::Fixed(size) => Dp(size.0.clamp(0.0, available.0)),
    };
    let stride = (page_extent.0 + config.page_spacing.0).max(0.0);
    state.set_page_extent(Dp(stride).to_px().0);
    let reverse = if horizontal {
        ScrollAxis::Horizontal.is_reversed(config.reverse_layout)
    } else {
        config.reverse_layout
    };
    state.reverse.set(reverse);
    let start_padding = if reverse { end_padding } else { start_padding };
    let cross_extent = Dp((cross.0 - cross_padding.0.0 - cross_padding.1.0).max(0.0));
    if stride == 0.0 {
        return crate::Box(Modifier::new().fill_max_size());
    }

    let position = state.position();
    let count = state.page_count();
    let center = position.round() as isize;
    let beyond = config.beyond_viewport_page_count as isize;

    // Compose every page that overlaps the viewport, not just the ones
    // around the rounded position: with beyond = 0 a half-dragged page would
    // otherwise vanish under the finger.
    let first_visible = ((0.0 - start_padding.0) / stride + position).floor() as isize;
    let last_visible = ((extent.0 - start_padding.0) / stride + position).ceil() as isize;
    let start = (center - beyond).min(first_visible).max(0);
    let end = (center + beyond).max(last_visible).min(count as isize - 1);
    let mut pages = Vec::new();
    for index in start..=end {
        let offset = if reverse {
            Dp(extent.0 - start_padding.0 - page_extent.0 - (index as f32 - position) * stride)
        } else {
            Dp(start_padding.0 + (index as f32 - position) * stride)
        };
        let placement = if horizontal {
            Modifier::new()
                .offset_left(offset)
                .offset_top(cross_padding.0)
                .width(page_extent)
                .height(cross_extent)
        } else {
            Modifier::new()
                .offset_left(cross_padding.0)
                .offset_top(offset)
                .width(cross_extent)
                .height(page_extent)
        };
        pages.push(
            crate::Box(placement.key(index as u64 + 1).absolute())
                .child(page_builder(index as usize)),
        );
    }

    crate::Box(Modifier::new().fill_max_size()).with_children(pages)
}

fn pager_handlers(
    state: &Rc<PagerState>,
    config: &PagerConfig,
    horizontal: bool,
) -> (
    impl Fn(PointerEvent) + Clone + 'static,
    impl Fn(PointerEvent) + Clone + 'static,
    impl Fn(PointerEvent) + Clone + 'static,
    impl Fn(PointerEvent) + Clone + 'static,
) {
    let threshold = config.fling_velocity_threshold;
    let spec = config.snap_spec.clone();
    let primary = move |event: &PointerEvent| {
        let position = event.position_in_window();
        if horizontal {
            (position.x, position.y)
        } else {
            (position.y, position.x)
        }
    };

    let down_state = state.clone();
    let down_primary = primary;
    let on_down = move |event: PointerEvent| {
        let (primary, cross) = down_primary(&event);
        down_state.begin_drag(primary, cross);
    };

    let move_state = state.clone();
    let move_primary = primary;
    let on_move = move |event: PointerEvent| {
        let (primary, cross) = move_primary(&event);
        move_state.drag(primary, cross);
        if move_state.drag.borrow().along_axis == Some(true) {
            event.consume();
        }
    };

    let up_state = state.clone();
    let up_primary = primary;
    let up_spec = spec.clone();
    let on_up = move |event: PointerEvent| {
        let (primary, cross) = up_primary(&event);
        up_state.drag(primary, cross);
        up_state.end_drag(threshold, up_spec.clone());
    };

    let cancel_state = state.clone();
    let cancel_spec = spec;
    let on_cancel = move |_event: PointerEvent| {
        cancel_state.cancel_drag(cancel_spec.clone());
    };

    (on_down, on_move, on_up, on_cancel)
}

fn pager_view(
    state: Rc<PagerState>,
    page_builder: impl Fn(usize) -> View + 'static,
    config: PagerConfig,
    horizontal: bool,
) -> View {
    let position = state.position();
    let count = state.page_count();
    let builder: Rc<dyn Fn(usize) -> View> = Rc::new(page_builder);

    let mut modifier = Modifier::new()
        .fill_max_size()
        .flex_shrink(0.0)
        .then(config.modifier.clone());
    if config.user_scroll_enabled {
        let (on_down, on_move, on_up, on_cancel) = pager_handlers(&state, &config, horizontal);
        modifier = modifier
            .on_pointer_down(on_down)
            .on_pointer_move(on_move)
            .on_pointer_up(on_up)
            .on_pointer_cancel(on_cancel);
    }

    let content_state = state.clone();
    let content_config = config.clone();
    let request = state.inner.borrow().requested.get();
    let pages = box_with_constraints_with_key(
        (
            position.to_bits(),
            count,
            request,
            config.reverse_layout,
            locals::text_direction() == TextDirection::Rtl,
        ),
        Modifier::new().fill_max_size(),
        move |scope| pager_pages(&content_state, &builder, &content_config, scope, horizontal),
    );
    crate::Box(modifier.clip_to_bounds()).child(pages)
}

/// A horizontally swipable pager with drag-following pages and snapping.
///
/// The pages around the settled page are laid out side by side and offset by
/// the continuous [`PagerState::position`], so a drag moves them under the
/// finger. Releasing snaps to the nearest page, or to the next one when the
/// release velocity exceeds
/// [`PagerConfig::fling_velocity_threshold`].
///
/// # Example
/// ```ignore
/// let state = Rc::new(PagerState::new(5));
/// HorizontalPager(
///     "demo",
///     state.clone(),
///     |page| Text(format!("Page {}", page + 1)).size(48.0),
///     PagerConfig {
///         modifier: Modifier::new().fill_max_width().height(300.0),
///         ..Default::default()
///     },
/// )
/// ```
#[allow(non_snake_case)]
pub fn HorizontalPager(
    _key: impl Into<String>,
    state: Rc<PagerState>,
    page_builder: impl Fn(usize) -> View + 'static,
    config: PagerConfig,
) -> View {
    pager_view(state, page_builder, config, true)
}

/// A vertically swipable pager with drag-following pages and snapping.
#[allow(non_snake_case)]
pub fn VerticalPager(
    _key: impl Into<String>,
    state: Rc<PagerState>,
    page_builder: impl Fn(usize) -> View + 'static,
    config: PagerConfig,
) -> View {
    pager_view(state, page_builder, config, false)
}
