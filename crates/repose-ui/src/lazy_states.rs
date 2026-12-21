use repose_core::*;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use web_time::Instant;

type CacheRevision = Rc<dyn Fn(u64) -> u64>;

fn cache_revision_for(
    callback: &RefCell<Option<CacheRevision>>,
    key: u64,
    value_identity: usize,
    height: f32,
    variation: u64,
) -> u64 {
    use std::hash::{Hash, Hasher};
    let revision = callback.borrow().as_ref().map(|revision| revision(key));
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hasher);
    height.to_bits().hash(&mut hasher);
    variation.hash(&mut hasher);
    match revision {
        Some(revision) => revision.hash(&mut hasher),
        None => value_identity.hash(&mut hasher),
    }
    hasher.finish()
}

fn cache_revision_for_uniform(
    callback: &RefCell<Option<CacheRevision>>,
    key: u64,
    value_identity: usize,
    height: f32,
    variation: u64,
) -> u64 {
    let identity = if callback.borrow().is_some() {
        0
    } else {
        value_identity
    };
    cache_revision_for(callback, key, identity, height, variation)
}

pub(crate) struct LazyColumnGeometry {
    keys: Vec<u64>,
    heights: Vec<f32>,
    fenwick: Vec<f32>,
    total: f32,
}

impl LazyColumnGeometry {
    fn new(keys: Vec<u64>, heights: Vec<f32>) -> Self {
        let mut geometry = Self {
            keys,
            heights,
            fenwick: Vec::new(),
            total: 0.0,
        };
        geometry.rebuild();
        geometry
    }

    fn rebuild(&mut self) {
        self.fenwick.clear();
        self.fenwick.resize(self.heights.len() + 1, 0.0);
        for (index, height) in self.heights.iter().copied().enumerate() {
            self.fenwick[index + 1] = height;
        }
        for index in 1..self.fenwick.len() {
            let parent = index + index.isolate_lowest_one();
            if parent < self.fenwick.len() {
                self.fenwick[parent] += self.fenwick[index];
            }
        }
        self.total = self.prefix_sum(self.heights.len());
    }

    fn prefix_sum(&self, count: usize) -> f32 {
        let mut index = count.min(self.heights.len());
        let mut sum = 0.0;
        while index > 0 {
            sum += self.fenwick[index];
            index &= index - 1;
        }
        sum
    }

    pub(crate) fn total(&self) -> f32 {
        self.total
    }

    pub(crate) fn top(&self, index: usize) -> f32 {
        self.prefix_sum(index)
    }

    pub(crate) fn height(&self, index: usize) -> f32 {
        self.heights.get(index).copied().unwrap_or(0.0)
    }

    pub(crate) fn len(&self) -> usize {
        self.heights.len()
    }

    /// Fenwick binary-lifting: largest item count whose cumulative height
    /// still fits within `offset`.
    fn prefix_within(&self, offset: f32, inclusive: bool) -> usize {
        let mut index = 0;
        let mut bit = 1usize;
        while bit <= self.heights.len() {
            bit <<= 1;
        }
        let mut sum = 0.0;
        while bit != 0 {
            let next = index + bit;
            if next <= self.heights.len() {
                let next_sum = sum + self.fenwick[next];
                if next_sum < offset || (inclusive && next_sum == offset) {
                    index = next;
                    sum = next_sum;
                }
            }
            bit >>= 1;
        }
        index
    }

    pub(crate) fn first_visible(&self, offset: f32) -> usize {
        if offset <= 0.0 || self.heights.is_empty() {
            return 0;
        }
        self.prefix_within(offset, true)
    }

    pub(crate) fn end_visible(&self, offset: f32) -> usize {
        if offset <= 0.0 {
            return 0;
        }
        // A row beginning exactly at the viewport end has no visible pixels.
        (self.prefix_within(offset, false) + 1).min(self.heights.len())
    }
}

struct LazyColumnGeometryCache {
    data: Option<Rc<LazyColumnGeometry>>,
}

impl LazyColumnGeometryCache {
    pub(crate) fn current(&self) -> Option<Rc<LazyColumnGeometry>> {
        self.data.clone()
    }
}

impl LazyColumnGeometryCache {
    fn new() -> Self {
        Self { data: None }
    }

    fn update(&mut self, keys: &[u64], heights: &[f32]) -> Rc<LazyColumnGeometry> {
        if let Some(data) = &self.data
            && data.keys.len() == keys.len()
            && data
                .keys
                .iter()
                .zip(keys)
                .all(|(left, right)| left == right)
            && data.heights.len() == heights.len()
            && data
                .heights
                .iter()
                .zip(heights)
                .all(|(left, right)| left.to_bits() == right.to_bits())
        {
            return data.clone();
        }
        let data = Rc::new(LazyColumnGeometry::new(keys.to_vec(), heights.to_vec()));
        self.data = Some(data.clone());
        data
    }
}

/// Configuration for [`LazyColumn`].
#[derive(Clone)]
pub struct LazyColumnConfig {
    pub modifier: Modifier,
    pub state: Rc<LazyColumnState>,
    pub animate_spec: Option<AnimationSpec>,
    /// Animate an item's position when its placement changes (insert, remove
    /// or reorder) instead of snapping to the new slot. Equivalent to Compose's
    /// `LazyItemScope.animateItem()`.
    pub animate_item: Option<AnimationSpec>,
    pub content_padding: PaddingValues,
    pub reverse_layout: bool,
    pub user_scroll_enabled: bool,
    pub show_scrollbar: bool,
    pub spacing: Dp,
    pub sticky_keys: HashSet<u64>,
    pub content_type: Option<Rc<dyn Fn(usize) -> u64>>,
    /// Placement of items on the cross axis, mirroring Compose's
    /// `LazyColumn(horizontalAlignment = Alignment.Start)` default.
    pub horizontal_alignment: HorizontalAlignment,
}

impl Default for LazyColumnConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            state: Rc::new(LazyColumnState::new()),
            animate_spec: None,
            animate_item: None,
            content_padding: PaddingValues::default(),
            reverse_layout: false,
            user_scroll_enabled: true,
            show_scrollbar: false,
            spacing: Dp::ZERO,
            sticky_keys: HashSet::new(),
            content_type: None,
            horizontal_alignment: HorizontalAlignment::Start,
        }
    }
}

/// Configuration for [`LazyRow`].
#[derive(Clone)]
pub struct LazyRowConfig {
    pub modifier: Modifier,
    pub state: Rc<LazyRowState>,
    /// Animate an item's position when its placement changes (insert, remove
    /// or reorder) instead of snapping to the new slot.
    pub animate_item: Option<AnimationSpec>,
    pub content_padding: PaddingValues,
    pub reverse_layout: bool,
    pub user_scroll_enabled: bool,
    pub show_scrollbar: bool,
    pub spacing: Dp,
    pub sticky_keys: HashSet<u64>,
    pub content_type: Option<Rc<dyn Fn(usize) -> u64>>,
}

impl Default for LazyRowConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            state: Rc::new(LazyRowState::new()),
            animate_item: None,
            content_padding: PaddingValues::default(),
            reverse_layout: false,
            user_scroll_enabled: true,
            show_scrollbar: false,
            spacing: Dp::ZERO,
            sticky_keys: HashSet::new(),
            content_type: None,
        }
    }
}

/// Configuration for [`LazyVerticalGrid`] and [`LazyHorizontalGrid`].
#[derive(Clone)]
pub struct LazyGridConfig {
    pub modifier: Modifier,
    pub state: Rc<LazyGridState>,
    pub content_padding: PaddingValues,
    pub reverse_layout: bool,
    pub user_scroll_enabled: bool,
    pub show_scrollbar: bool,
}

impl Default for LazyGridConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            state: Rc::new(LazyGridState::new()),
            content_padding: PaddingValues::default(),
            reverse_layout: false,
            user_scroll_enabled: true,
            show_scrollbar: false,
        }
    }
}

/// Configuration for [`LazyVerticalStaggeredGrid`].
#[derive(Clone)]
pub struct LazyVerticalStaggeredGridConfig {
    pub modifier: Modifier,
    pub state: Rc<LazyVerticalStaggeredGridState>,
    pub content_padding: PaddingValues,
    pub reverse_layout: bool,
    pub user_scroll_enabled: bool,
    pub show_scrollbar: bool,
}

impl Default for LazyVerticalStaggeredGridConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            state: Rc::new(LazyVerticalStaggeredGridState::new()),
            content_padding: PaddingValues::default(),
            reverse_layout: false,
            user_scroll_enabled: true,
            show_scrollbar: false,
        }
    }
}

pub trait ItemHeight<T> {
    fn get(&self, item: &T) -> f32;

    fn uniform_height(&self) -> Option<f32> {
        None
    }
}

impl<T> ItemHeight<T> for f32 {
    fn get(&self, _item: &T) -> f32 {
        *self
    }

    fn uniform_height(&self) -> Option<f32> {
        Some(*self)
    }
}

impl<T, F: Fn(&T) -> f32> ItemHeight<T> for F {
    fn get(&self, item: &T) -> f32 {
        (self)(item)
    }
}

/// Scroll state for a single axis: current offset, viewport extent, content
/// extent. Every lazy container scrolls on one or two of these.
pub(crate) struct LazyAxis {
    pub(crate) offset: Signal<f32>,
    pub(crate) viewport: Cell<f32>,
    pub(crate) content: Signal<f32>,
    /// Rubber-band stretch while the axis is pinned past an edge.
    pub(crate) overscroll: Signal<f32>,
    overscroll_enabled: Cell<bool>,
    /// Velocity of the last integrating fling step (px/s).
    last_axis_velocity: Cell<f32>,
}

impl LazyAxis {
    fn new() -> Self {
        Self {
            offset: signal(0.0),
            viewport: Cell::new(0.0),
            content: signal(0.0),
            overscroll: signal(0.0),
            overscroll_enabled: Cell::new(true),
            last_axis_velocity: Cell::new(0.0),
        }
    }

    pub(crate) fn set_overscroll_enabled(&self, enabled: bool) {
        self.overscroll_enabled.set(enabled);
    }

    pub(crate) fn overscroll_offset(&self) -> f32 {
        self.overscroll.get()
    }

    /// What a painter should translate by: scroll position plus rubber band.
    pub(crate) fn paint_offset(&self) -> f32 {
        self.offset.get() + self.overscroll.get()
    }

    fn scroll_position(&self, _reverse: bool) -> f32 {
        let max = (self.content.get() - self.viewport.get()).max(0.0);
        self.paint_offset().clamp(0.0, max)
    }

    pub(crate) fn can_scroll_forward(&self, reverse: bool) -> bool {
        let max = (self.content.get() - self.viewport.get()).max(0.0);
        self.scroll_position(reverse) < max - 0.5
    }

    pub(crate) fn can_scroll_backward(&self, reverse: bool) -> bool {
        self.scroll_position(reverse) > 0.5
    }

    /// Drops sub-pixel writes so layout jitter below half a pixel does not
    /// invalidate dependents.
    pub(crate) fn set_viewport(&self, px: f32) {
        let px = px.max(0.0);
        if (self.viewport.get() - px).abs() > 0.5 {
            self.viewport.set(px);
            request_frame();
        }
    }

    pub(crate) fn set_offset(&self, off: f32, content: f32) {
        let max_off = (content - self.viewport.get()).max(0.0);
        let off = if off.is_finite() { off } else { 0.0 };
        let clamped = off.clamp(0.0, max_off);
        if (self.offset.get() - clamped).abs() > 0.5 {
            self.offset.set(clamped);
        }
    }

    /// Applies `delta_px` from real user input, pre-empting any in-flight
    /// fling. Returns the part the axis could not consume.
    pub(crate) fn scroll_immediate(
        &self,
        delta_px: f32,
        content_px: f32,
        physics: &RefCell<ScrollPhysics>,
    ) -> f32 {
        self.apply_delta(delta_px, content_px, physics, true)
    }

    /// Applies leftover from a nested child without cancelling this axis's own
    /// fling. See [`repose_core::scroll::ScrollState::scroll_nested`].
    pub(crate) fn scroll_nested(
        &self,
        delta_px: f32,
        content_px: f32,
        physics: &RefCell<ScrollPhysics>,
    ) -> f32 {
        self.apply_delta(delta_px, content_px, physics, false)
    }

    fn apply_delta(
        &self,
        delta_px: f32,
        content_px: f32,
        physics: &RefCell<ScrollPhysics>,
        user: bool,
    ) -> f32 {
        let before = self.offset.get();
        let max_offset = (content_px - self.viewport.get()).max(0.0);
        let delta_px = if delta_px.is_finite() { delta_px } else { 0.0 };
        let new_offset = (before + delta_px).clamp(0.0, max_offset);
        let new_offset = if new_offset.is_finite() {
            new_offset
        } else {
            before
        };
        self.offset.set(new_offset);
        let consumed = new_offset - before;
        if user {
            physics.borrow_mut().record_user_input(consumed);
        } else {
            physics.borrow_mut().record_nested_input(consumed);
        }
        delta_px - consumed
    }

    /// Fold leftover into the rubber band. Runs last so nested parents get
    /// first dibs on the delta.
    pub(crate) fn apply_overscroll(
        &self,
        leftover: f32,
        content_px: f32,
        physics: &RefCell<ScrollPhysics>,
    ) -> f32 {
        let max_offset = (content_px - self.viewport.get()).max(0.0);
        repose_core::scroll::os_scroll_axis(
            &self.offset,
            &self.overscroll,
            self.overscroll_enabled.get(),
            max_offset,
            self.offset.get(),
            leftover,
            physics,
        )
    }

    /// Returns whether the axis is still active plus the velocity a fling had
    /// left when it clamped at a boundary, for nested-scroll parent chaining.
    pub(crate) fn tick(
        &self,
        content_px: f32,
        physics: &RefCell<ScrollPhysics>,
        dt: f32,
    ) -> (bool, Option<f32>) {
        if repose_core::scroll::tick_os_axis(&self.overscroll, self.overscroll_enabled.get(), dt) {
            return (true, None);
        }
        let max_offset = (content_px - self.viewport.get()).max(0.0);
        let before = self.offset.get();
        let was_animating = physics.borrow().is_animating();
        let mut p = physics.borrow_mut();
        if let Some(new_off) = p.tick_integrate(before, 0.0, max_offset) {
            if dt > 0.0 {
                self.last_axis_velocity.set((new_off - before) / dt);
            }
            drop(p);
            self.offset.set(new_off);
            // Repose only composes on demand, so a live fling has to ask for
            // the next frame itself or it freezes after one integration.
            request_frame();
            (true, None)
        } else {
            let clamped = if was_animating
                && (before <= 0.0 || before >= max_offset)
                && self.last_axis_velocity.get().abs() > 0.5
            {
                Some(self.last_axis_velocity.get())
            } else {
                None
            };
            drop(p);
            (false, clamped)
        }
    }
}

/// Axis-agnostic scroll plumbing shared by every lazy container state:
/// the scrolling axis, its fling physics, nested-scroll wiring, and the
/// cache-revision hook.
pub(crate) struct LazyScrollCore {
    pub(crate) axis: Rc<LazyAxis>,
    pub(crate) physics: Rc<RefCell<ScrollPhysics>>,
    pub(crate) parent_connection: Rc<RefCell<Option<NestedScrollConnection>>>,
    cache_revision: RefCell<Option<CacheRevision>>,
    prev_tick: Cell<Instant>,
    anim: RefCell<Option<repose_core::animation::AnimatedValue<f32>>>,
    pad_main: Cell<f32>,
    spacing_main: Cell<f32>,
    uniform_main: Cell<f32>,
    visible: Signal<(usize, usize)>,
    scroll_in_progress: Signal<bool>,
    last_input: Cell<Option<Instant>>,
    item_count: Cell<usize>,
    /// The key that was first visible on the last composition, plus the
    /// distance from that item's start to the viewport start. Mirrors Compose's
    /// `LazyListScrollPosition.lastKnownFirstItemKey`.
    anchor: Rc<Cell<Option<(u64, f32)>>>,
    /// Velocity handed over by a child through post-fling dispatch, integrated
    /// by this container until it stops or clamps at a boundary.
    pending_fling: Rc<Cell<f32>>,
    /// Velocity estimated from the last integrating fling step, used to hand a
    /// clamped fling to the nested-scroll parent.
    last_axis_velocity: Cell<f32>,
    /// Guards against dispatching the same clamped fling more than once.
    fling_dispatched: Rc<Cell<bool>>,
    scroll_axis: Rc<Cell<(ScrollAxis, f32)>>,
}

fn axis_main(axis: ScrollAxis, v: Vec2) -> f32 {
    match axis {
        ScrollAxis::Horizontal => v.x,
        ScrollAxis::Vertical => v.y,
        ScrollAxis::Both => {
            if v.y.abs() >= v.x.abs() {
                v.y
            } else {
                v.x
            }
        }
    }
}

fn with_axis_main(axis: ScrollAxis, v: Vec2, value: f32) -> Vec2 {
    match axis {
        ScrollAxis::Horizontal => Vec2 { x: value, y: v.y },
        ScrollAxis::Vertical => Vec2 { x: v.x, y: value },
        ScrollAxis::Both => {
            let mut result = v;
            if v.y.abs() >= v.x.abs() {
                result.y = value;
            } else {
                result.x = value;
            }
            result
        }
    }
}

impl LazyScrollCore {
    fn new() -> Self {
        Self {
            axis: Rc::new(LazyAxis::new()),
            physics: Rc::new(RefCell::new(ScrollPhysics::new())),
            parent_connection: Rc::new(RefCell::new(None)),
            cache_revision: RefCell::new(None),
            prev_tick: Cell::new(Instant::now()),
            anim: RefCell::new(None),
            pad_main: Cell::new(0.0),
            spacing_main: Cell::new(0.0),
            uniform_main: Cell::new(0.0),
            visible: signal((0, 0)),
            scroll_in_progress: signal(false),
            last_input: Cell::new(None),
            item_count: Cell::new(0),
            anchor: Rc::new(Cell::new(None)),
            pending_fling: Rc::new(Cell::new(0.0)),
            last_axis_velocity: Cell::new(0.0),
            fling_dispatched: Rc::new(Cell::new(false)),
            scroll_axis: Rc::new(Cell::new((ScrollAxis::Vertical, 1.0))),
        }
    }

    pub(crate) fn set_scroll_axis(&self, axis: ScrollAxis, reverse_layout: bool) {
        self.scroll_axis.set((axis, axis.sign(reverse_layout)));
    }

    pub(crate) fn horizontal_binding(
        self: &Rc<Self>,
        reverse_layout: bool,
        user_scroll_enabled: bool,
        show_scrollbar: bool,
    ) -> ScrollAxisBinding {
        self.set_scroll_axis(ScrollAxis::Horizontal, reverse_layout);
        let (_, sign) = self.scroll_axis.get();
        let mut binding = ScrollAxisBinding {
            reversed: reverse_layout,
            show_scrollbar,
            set_viewport_main: Some({
                let axis = self.axis.clone();
                Rc::new(move |w| axis.set_viewport(w))
            }),
            get_viewport_main: Some({
                let axis = self.axis.clone();
                Rc::new(move || axis.viewport.get())
            }),
            set_content_main: Some({
                let axis = self.axis.clone();
                Rc::new(move |w| {
                    if (axis.content.get() - w).abs() > 0.5 {
                        axis.content.set(w);
                        request_frame();
                    }
                    axis.set_offset(axis.offset.get(), w);
                })
            }),
            get_offset_main: Some({
                let axis = self.axis.clone();
                Rc::new(move || axis.paint_offset())
            }),
            set_offset_main: Some({
                let st = self.clone();
                Rc::new(move |x| {
                    st.clear_anchor();
                    st.set_offset(x, st.axis.content.get());
                })
            }),
            set_nested_scroll_parent: Some({
                let st = self.clone();
                Rc::new(move |conn| st.set_nested_scroll_parent(conn))
            }),
            tick: Some({
                let st = self.clone();
                Rc::new(move || {
                    st.tick(st.axis.content.get());
                })
            }),
            ..Default::default()
        };
        if user_scroll_enabled {
            let st = self.clone();
            let scroll = Rc::new(move |delta: Vec2, source: input::ScrollSource| {
                let d = run_pre_scroll(&st.parent_connection, delta);
                let width = st.axis.content.get();
                if d.x != 0.0 {
                    st.anim.borrow_mut().take();
                    st.pending_fling.set(0.0);
                }
                let remaining = Vec2 {
                    x: st.scroll_immediate(d.x * sign, width) * sign,
                    y: d.y,
                };
                if source == input::ScrollSource::Wheel {
                    st.cancel_fling();
                }
                let after = run_post_scroll(
                    &st.parent_connection,
                    d - remaining,
                    remaining,
                    NestedScrollSource::UserInput,
                );
                Vec2 {
                    x: st.apply_overscroll(after.x * sign, width) * sign,
                    y: after.y,
                }
            });
            binding.on_scroll_with_source = Some(scroll.clone());
            binding.on_scroll = Some(Rc::new(move |delta| {
                scroll(delta, input::ScrollSource::Touch)
            }));
        }
        binding
    }

    pub(crate) fn pad(&self) -> f32 {
        self.pad_main.get()
    }

    pub(crate) fn item_count(&self) -> usize {
        self.item_count.get()
    }

    pub(crate) fn set_item_count(&self, count: usize) {
        self.item_count.set(count);
    }

    pub(crate) fn set_content_padding(&self, pad_px: f32) {
        self.pad_main.set(pad_px.max(0.0));
    }

    pub(crate) fn set_item_metrics(&self, spacing_px: f32, uniform_px: f32) {
        self.spacing_main.set(spacing_px);
        self.uniform_main.set(uniform_px.max(0.0));
    }

    pub(crate) fn set_visible_range(&self, first: usize, last: usize) {
        self.visible.set_neq((first, last));
    }

    pub fn visible_range(&self) -> (usize, usize) {
        self.visible.get()
    }

    pub fn visible_range_signal(&self) -> Signal<(usize, usize)> {
        self.visible.clone()
    }

    /// True while dragging, flinging, or animating scroll.
    pub fn is_scroll_in_progress(&self) -> bool {
        self.scroll_in_progress.get()
    }

    fn set_scroll_in_progress(&self, value: bool) {
        self.scroll_in_progress.set_neq(value);
    }

    fn note_scroll_input(&self) {
        self.last_input.set(Some(Instant::now()));
        self.set_scroll_in_progress(true);
    }

    pub(crate) fn anchor(&self) -> Option<(u64, f32)> {
        self.anchor.get()
    }

    pub(crate) fn set_anchor(&self, key: u64, inner_px: f32) {
        self.anchor.set(Some((key, inner_px)));
    }

    pub(crate) fn clear_anchor(&self) {
        self.anchor.set(None);
    }

    /// Move the offset without invalidating the key anchor: this is the
    /// per-composition correction, not an explicit scroll.
    pub(crate) fn set_offset_anchored(&self, off: f32, content: f32) {
        self.axis.set_offset(off, content);
    }

    pub(crate) fn uniform_offset_for_index(&self, index: usize) -> f32 {
        self.pad_main.get() + index as f32 * (self.uniform_main.get() + self.spacing_main.get())
    }

    pub(crate) fn cancel_fling(&self) {
        self.physics.borrow_mut().clear_velocity();
    }

    pub(crate) fn animate_offset_to(&self, target_px: f32, content_px: f32) {
        self.animate_offset_to_with_velocity(target_px, content_px, 0.0);
    }

    pub(crate) fn animate_offset_to_with_velocity(
        &self,
        target_px: f32,
        content_px: f32,
        velocity: f32,
    ) {
        self.clear_anchor();
        let max = (content_px - self.axis.viewport.get()).max(0.0);
        let target = target_px.clamp(0.0, max);
        let mut anim = repose_core::animation::AnimatedValue::new(
            self.axis.offset.get(),
            repose_core::animation::AnimationSpec::spring_gentle(),
        );
        anim.set_target_with_velocity_value(target, velocity);
        *self.anim.borrow_mut() = Some(anim);
        repose_core::request_frame();
    }

    pub(crate) fn set_nested_scroll_parent(&self, conn: NestedScrollConnection) {
        *self.parent_connection.borrow_mut() = Some(conn);
    }

    /// A `NestedScrollConnection` that consumes leftover scroll by scrolling
    /// THIS container, then chains anything still unabsorbed to this
    /// container's own parent. This is what lets a lazy container act as a
    /// nested-scroll parent, matching Compose where `LazyListState` is itself a
    /// `ScrollableState`.
    pub fn connection(&self) -> NestedScrollConnection {
        let axis = Rc::clone(&self.axis);
        let physics = Rc::clone(&self.physics);
        let parent = Rc::clone(&self.parent_connection);
        let fling_target = Rc::clone(&self.pending_fling);
        let fling_guard = Rc::clone(&self.fling_dispatched);
        let scroll_axis = Rc::clone(&self.scroll_axis);
        let post_axis = Rc::clone(&scroll_axis);
        let anchor = Rc::clone(&self.anchor);
        NestedScrollConnection::new()
            .on_post_scroll(
                move |consumed: Vec2, available: Vec2, source: NestedScrollSource| -> Vec2 {
                    let (axis_kind, sign) = post_axis.get();
                    let available_main = axis_main(axis_kind, available);
                    if available_main.abs() < 0.001 {
                        return Vec2::ZERO;
                    }
                    let leftover =
                        axis.scroll_nested(available_main * sign, axis.content.get(), &physics)
                            * sign;
                    let own_consumed = available_main - leftover;
                    if own_consumed != 0.0 {
                        anchor.set(None);
                    }
                    let consumed_main = axis_main(axis_kind, consumed) + own_consumed;
                    let after = repose_core::scroll::run_post_scroll(
                        &parent,
                        with_axis_main(axis_kind, consumed, consumed_main),
                        with_axis_main(axis_kind, available, leftover),
                        source,
                    );
                    available - after
                },
            )
            .on_post_fling(
                move |_consumed: Vec2, available: Vec2, _source: NestedScrollSource| -> Vec2 {
                    let (axis_kind, sign) = scroll_axis.get();
                    let velocity = axis_main(axis_kind, available);
                    if velocity.abs() >= 50.0 {
                        fling_target.set(velocity.clamp(-8000.0, 8000.0) * sign);
                        fling_guard.set(false);
                        request_frame();
                        return with_axis_main(axis_kind, Vec2::ZERO, velocity);
                    }
                    available
                },
            )
    }

    pub(crate) fn set_cache_revision(&self, revision: impl Fn(u64) -> u64 + 'static) {
        *self.cache_revision.borrow_mut() = Some(Rc::new(revision));
    }

    pub(crate) fn clear_cache_revision(&self) {
        *self.cache_revision.borrow_mut() = None;
    }

    pub(crate) fn cache_revision_for_with(
        &self,
        key: u64,
        value_identity: usize,
        height: f32,
        variation: u64,
    ) -> u64 {
        cache_revision_for(&self.cache_revision, key, value_identity, height, variation)
    }

    pub(crate) fn cache_revision_for_uniform(
        &self,
        key: u64,
        value_identity: usize,
        height: f32,
        variation: u64,
    ) -> u64 {
        cache_revision_for_uniform(&self.cache_revision, key, value_identity, height, variation)
    }

    pub(crate) fn set_offset(&self, off: f32, content: f32) {
        self.axis.set_offset(off, content);
    }

    pub(crate) fn scroll_immediate(&self, delta_px: f32, content_px: f32) -> f32 {
        self.fling_dispatched.set(false);
        self.clear_anchor();
        let leftover = self
            .axis
            .scroll_immediate(delta_px, content_px, &self.physics);
        if (delta_px - leftover).abs() > 0.0 {
            self.note_scroll_input();
        }
        leftover
    }

    pub(crate) fn apply_overscroll(&self, leftover: f32, content_px: f32) -> f32 {
        let remaining = self
            .axis
            .apply_overscroll(leftover, content_px, &self.physics);
        if (leftover - remaining).abs() > 0.0 {
            self.note_scroll_input();
        }
        remaining
    }

    pub(crate) fn tick(&self, content_px: f32) -> bool {
        let now = Instant::now();
        let dt = (now - self.prev_tick.get()).as_secs_f32().min(0.1);
        self.prev_tick.set(now);
        let finished = {
            let mut guard = self.anim.borrow_mut();
            match guard.as_mut() {
                None => false,
                Some(anim) => {
                    let active = anim.update();
                    let max = (content_px - self.axis.viewport.get()).max(0.0);
                    let offset = anim.get().clamp(0.0, max);
                    if offset != self.axis.offset.get() {
                        self.clear_anchor();
                        self.axis.offset.set(offset);
                        repose_core::request_frame();
                    } else if active {
                        repose_core::request_frame();
                    }
                    if active {
                        self.set_scroll_in_progress(true);
                        return true;
                    }
                    true
                }
            }
        };
        if finished {
            self.anim.borrow_mut().take();
        }
        let mut pending_active = false;
        let pending = self.pending_fling.get();
        if pending.abs() > 0.5 {
            let max = (content_px - self.axis.viewport.get()).max(0.0);
            let before = self.axis.offset.get();
            let target = (before + pending * dt).clamp(0.0, max);
            let moved = target - before;
            // Same rule as the animation and physics fling paths: a fling
            // moves the viewport on purpose, so the layout anchor must not
            // snap it back next frame.
            self.clear_anchor();
            self.axis.offset.set(target);
            request_frame();
            if moved.abs() < 0.01 && (before <= 0.0 || before >= max) {
                self.dispatch_post_fling(pending);
                self.pending_fling.set(0.0);
            } else {
                let speed = pending.abs();
                let t = (speed / 4000.0).min(1.0);
                let decay = (0.85_f32 + t * 0.10).powf(dt * 60.0);
                let next = pending * decay;
                let next = if next.abs() < 15.0 { 0.0 } else { next };
                self.pending_fling.set(next);
                pending_active = next != 0.0;
            }
        }
        let offset_before_tick = self.axis.offset.get();
        let (active, clamped) = self.axis.tick(content_px, &self.physics, dt);
        if self.axis.offset.get() != offset_before_tick {
            // Fling integration moved the viewport on purpose: the layout
            // anchor (which exists to survive item height changes) must not
            // snap it back next frame. Drags already clear it via
            // scroll_immediate; the fling path has to do the same.
            self.clear_anchor();
        }
        if let Some(velocity) = clamped {
            self.dispatch_post_fling(velocity);
        }
        let recent_input = self.last_input.get().is_some_and(|t| {
            t.elapsed() < web_time::Duration::from_millis(150)
                && repose_core::scroll::touch_gesture_active()
        });
        self.set_scroll_in_progress(active || pending_active || recent_input);
        active || pending_active
    }

    /// Hand a clamped fling's remaining velocity to this container's nested
    /// parent. The guard keeps a single fling from being forwarded twice.
    fn dispatch_post_fling(&self, velocity: f32) {
        if self.fling_dispatched.get() || velocity.abs() < 0.5 {
            return;
        }
        if let Some(ref parent) = *self.parent_connection.borrow() {
            self.fling_dispatched.set(true);
            let (axis, sign) = self.scroll_axis.get();
            parent.dispatch_post_fling(
                Vec2::ZERO,
                with_axis_main(axis, Vec2::ZERO, velocity * sign),
                NestedScrollSource::SideEffect,
            );
        }
    }
}

/// One visible item in a [`LazyListLayoutInfo`] snapshot.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LazyListItemInfo {
    /// Item index in data order.
    pub index: usize,
    /// Offset of the item's start from the content start, in px.
    pub offset_px: f32,
}

/// Snapshot of a lazy list's visible range and viewport
/// (Compose `LazyListLayoutInfo`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LazyListLayoutInfo {
    pub visible_items: Vec<LazyListItemInfo>,
    pub total_items_count: usize,
    /// Main-axis viewport size in px.
    pub viewport_size_px: f32,
    /// Current scroll offset of the viewport start, in px.
    pub viewport_start_offset_px: f32,
}

pub struct LazyColumnState {
    pub(crate) core: LazyScrollCore,
    geometry: RefCell<LazyColumnGeometryCache>,
    reverse_layout: Cell<bool>,
    padding_bottom_px: Cell<f32>,
    first_visible_item: Signal<Option<(usize, f32)>>,
    pub(crate) measured_layout: Cell<bool>,
    pending_item_scroll: Cell<Option<(usize, f32, bool)>>,
}

impl Default for LazyColumnState {
    fn default() -> Self {
        Self::new()
    }
}

impl LazyColumnState {
    pub fn new() -> Self {
        Self {
            core: LazyScrollCore::new(),
            geometry: RefCell::new(LazyColumnGeometryCache::new()),
            reverse_layout: Cell::new(false),
            padding_bottom_px: Cell::new(0.0),
            first_visible_item: signal(None),
            measured_layout: Cell::new(false),
            pending_item_scroll: Cell::new(None),
        }
    }

    pub fn set_vp_height(&self, h_px: f32) {
        self.core.axis.set_viewport(h_px);
    }

    pub fn set_nested_scroll_parent(&self, conn: NestedScrollConnection) {
        self.core.set_nested_scroll_parent(conn);
    }

    /// Wire a child scrollable to this container as its nested-scroll parent.
    pub fn connection(&self) -> NestedScrollConnection {
        self.core.connection()
    }

    pub fn set_overscroll_enabled(&self, enabled: bool) {
        self.core.axis.set_overscroll_enabled(enabled);
    }

    pub fn overscroll_offset(&self) -> f32 {
        self.core.axis.overscroll_offset()
    }

    /// Fold leftover into the rubber band. Runs after the nested parent chain
    /// so parents get first dibs on the delta.
    pub fn apply_overscroll(&self, leftover: f32, content_px: f32) -> f32 {
        self.core.apply_overscroll(leftover, content_px)
    }

    pub fn set_cache_revision(&self, revision: impl Fn(u64) -> u64 + 'static) {
        self.core.set_cache_revision(revision);
    }

    pub fn clear_cache_revision(&self) {
        self.core.clear_cache_revision();
    }

    pub(crate) fn cache_revision_for_with(
        &self,
        key: u64,
        value_identity: usize,
        height: f32,
        variation: u64,
    ) -> u64 {
        self.core
            .cache_revision_for_with(key, value_identity, height, variation)
    }

    pub(crate) fn cache_revision_for_uniform(
        &self,
        key: u64,
        value_identity: usize,
        height: f32,
        variation: u64,
    ) -> u64 {
        self.core
            .cache_revision_for_uniform(key, value_identity, height, variation)
    }

    pub(crate) fn geometry(&self, keys: &[u64], heights: &[f32]) -> Rc<LazyColumnGeometry> {
        self.geometry.borrow_mut().update(keys, heights)
    }

    pub fn set_offset(&self, off: f32, content_height: f32) {
        self.pending_item_scroll.set(None);
        self.core.set_offset(off, content_height);
    }

    pub fn scroll_immediate(&self, delta_px: f32, content_height_px: f32) -> f32 {
        self.pending_item_scroll.set(None);
        self.core.scroll_immediate(delta_px, content_height_px)
    }

    /// Scroll relative to the list start in physical pixels using the last layout's extent.
    pub fn scroll_by_px(&self, delta_px: f32) -> f32 {
        self.scroll_immediate(delta_px, self.core.axis.content.peek())
    }

    pub fn tick(&self, content_height_px: f32) -> bool {
        self.core.tick(content_height_px)
    }

    pub fn is_scroll_in_progress(&self) -> bool {
        self.core.is_scroll_in_progress()
    }

    pub(crate) fn set_content_padding(&self, pad_px: f32) {
        self.core.set_content_padding(pad_px);
    }

    pub(crate) fn set_item_metrics(&self, spacing_px: f32, uniform_px: f32) {
        self.core.set_item_metrics(spacing_px, uniform_px);
    }

    pub(crate) fn set_item_count(&self, count: usize) {
        self.core.set_item_count(count);
    }

    pub(crate) fn set_visible_range(&self, first: usize, last: usize) {
        self.core.set_visible_range(first, last);
    }

    pub fn visible_range(&self) -> (usize, usize) {
        self.core.visible_range()
    }

    pub fn visible_range_signal(&self) -> Signal<(usize, usize)> {
        self.core.visible_range_signal()
    }

    /// Whether the list can scroll toward its end (newer items in a
    /// reversed timeline), mirroring Compose `LazyListState.canScrollForward`.
    pub fn can_scroll_forward(&self) -> bool {
        self.core.axis.can_scroll_forward(self.reverse_layout.get())
    }

    /// Whether the list can scroll toward its start (older items in a
    /// reversed timeline), mirroring Compose `LazyListState.canScrollBackward`.
    pub fn can_scroll_backward(&self) -> bool {
        self.core
            .axis
            .can_scroll_backward(self.reverse_layout.get())
    }

    /// First visible item in data order and its signed offset from the
    /// viewport start, in physical pixels, excluding before-content padding.
    /// For a reversed column, the start is the bottom edge.
    pub fn first_visible_item(&self) -> Option<(usize, f32)> {
        self.first_visible_item.get()
    }

    /// Snapshot of the visible items (Compose `LazyListState.layoutInfo`).
    pub fn layout_info(&self) -> LazyListLayoutInfo {
        let (first, last) = self.visible_range();
        let total = self.core.item_count();
        let last = last.min(total);
        let visible_items = (first.min(last)..last)
            .map(|index| LazyListItemInfo {
                index,
                offset_px: self.offset_for_index(index).unwrap_or(0.0),
            })
            .collect();
        LazyListLayoutInfo {
            visible_items,
            total_items_count: total,
            viewport_size_px: self.core.axis.viewport.get(),
            viewport_start_offset_px: self.core.axis.paint_offset(),
        }
    }

    pub fn offset(&self) -> f32 {
        self.core.axis.offset.get()
    }

    pub(crate) fn set_first_visible_item(&self, item: Option<(usize, f32)>) {
        self.first_visible_item.set_neq(item);
    }

    pub(crate) fn set_reverse_layout(&self, reverse_layout: bool, padding_bottom_px: f32) {
        self.reverse_layout.set(reverse_layout);
        self.padding_bottom_px.set(padding_bottom_px);
    }

    pub fn offset_for_index(&self, index: usize) -> Option<f32> {
        let count = self.core.item_count();
        if index >= count {
            return None;
        }
        if self.reverse_layout.get() {
            let padding = self.padding_bottom_px.get();
            if let Some(geometry) = self.geometry.borrow().current()
                && geometry.len() == count
                && self.core.uniform_main.get() == 0.0
            {
                let after = count - index;
                if after == count {
                    return Some(padding);
                }
                return Some(
                    padding + geometry.total() - geometry.top(after) + self.core.spacing_main.get(),
                );
            }
            return Some(padding + self.core.uniform_offset_for_index(index) - self.core.pad());
        }
        if let Some(geo) = self.geometry.borrow().current()
            && index < geo.len()
        {
            return Some(self.core.pad() + geo.top(index));
        }
        Some(self.core.uniform_offset_for_index(index))
    }

    fn scroll_target(&self, index: usize, scroll_offset_px: f32) -> Option<f32> {
        let before_content_padding = if self.reverse_layout.get() {
            self.padding_bottom_px.get()
        } else {
            self.core.pad()
        };
        self.offset_for_index(index)
            .map(|offset| offset - before_content_padding + scroll_offset_px)
    }

    pub fn scroll_to_item(&self, index: usize, scroll_offset_px: f32) {
        self.core.anim.borrow_mut().take();
        self.core.cancel_fling();
        self.core.pending_fling.set(0.0);
        if self.measured_layout.get() {
            self.pending_item_scroll
                .set(Some((index, scroll_offset_px, false)));
            request_frame();
            return;
        }
        if let Some(target) = self.scroll_target(index, scroll_offset_px) {
            self.core.clear_anchor();
            self.core.set_offset(target, self.core.axis.content.get());
        }
    }

    pub(crate) fn take_measured_scroll_target(&self) -> Option<(usize, f32)> {
        let (index, offset, animated) = self.pending_item_scroll.get()?;
        if animated && self.core.anim.borrow().is_some() {
            return None;
        }
        self.pending_item_scroll.set(None);
        Some((index, offset))
    }

    pub fn cancel_fling(&self) {
        self.core.cancel_fling();
    }

    pub fn animate_scroll_to_item(&self, index: usize, scroll_offset_px: f32) {
        self.animate_scroll_to_item_with_velocity(index, scroll_offset_px, 0.0);
    }

    pub fn animate_scroll_to_item_with_velocity(
        &self,
        index: usize,
        scroll_offset_px: f32,
        velocity: f32,
    ) {
        self.core.cancel_fling();
        self.core.pending_fling.set(0.0);
        if let Some(target) = self.scroll_target(index, scroll_offset_px) {
            self.core.animate_offset_to_with_velocity(
                target,
                self.core.axis.content.get(),
                velocity,
            );
            if self.measured_layout.get() {
                self.pending_item_scroll
                    .set(Some((index, scroll_offset_px, true)));
            }
        } else if self.measured_layout.get() {
            self.scroll_to_item(index, scroll_offset_px);
        }
    }
}

/// Two-axis state. `core.axis` is the vertical axis used by
/// [`crate::lazy::LazyVerticalGrid`]; `x` is the horizontal axis used by
/// [`crate::lazy::LazyHorizontalGrid`]. Both share one fling physics.
/// State for both grid orientations. A grid scrolls on exactly one axis, and
/// the component decides how to read it: [`crate::lazy::LazyVerticalGrid`]
/// treats it as vertical, [`crate::lazy::LazyHorizontalGrid`] as horizontal.
/// This mirrors Compose, where `LazyGridState` is a single-axis
/// `ScrollableState` and the orientation is supplied at measure time rather
/// than stored in the state.
pub struct LazyGridState {
    pub(crate) core: Rc<LazyScrollCore>,
}

impl Default for LazyGridState {
    fn default() -> Self {
        Self::new()
    }
}

impl LazyGridState {
    pub fn new() -> Self {
        Self {
            core: Rc::new(LazyScrollCore::new()),
        }
    }

    pub fn set_nested_scroll_parent(&self, conn: NestedScrollConnection) {
        self.core.set_nested_scroll_parent(conn);
    }

    /// Wire a child scrollable to this container as its nested-scroll parent.
    pub fn connection(&self) -> NestedScrollConnection {
        self.core.connection()
    }

    pub fn set_overscroll_enabled(&self, enabled: bool) {
        self.core.axis.set_overscroll_enabled(enabled);
    }

    pub fn overscroll_offset(&self) -> f32 {
        self.core.axis.overscroll_offset()
    }

    /// Fold leftover into the rubber band. Runs after the nested parent chain
    /// so parents get first dibs on the delta.
    pub fn apply_overscroll(&self, leftover: f32, content_px: f32) -> f32 {
        self.core.apply_overscroll(leftover, content_px)
    }

    pub fn set_cache_revision(&self, revision: impl Fn(u64) -> u64 + 'static) {
        self.core.set_cache_revision(revision);
    }

    pub fn clear_cache_revision(&self) {
        self.core.clear_cache_revision();
    }

    pub(crate) fn cache_revision_for_with(
        &self,
        key: u64,
        value_identity: usize,
        height: f32,
        variation: u64,
    ) -> u64 {
        self.core
            .cache_revision_for_with(key, value_identity, height, variation)
    }

    pub fn set_offset(&self, off: f32, content_main: f32) {
        self.core.set_offset(off, content_main);
    }

    pub fn scroll_immediate(&self, delta_px: f32, content_main_px: f32) -> f32 {
        self.core.scroll_immediate(delta_px, content_main_px)
    }

    pub fn tick(&self, content_main_px: f32) -> bool {
        self.core.tick(content_main_px)
    }

    pub fn is_scroll_in_progress(&self) -> bool {
        self.core.is_scroll_in_progress()
    }
}

pub struct LazyRowState {
    pub(crate) core: Rc<LazyScrollCore>,
}

impl Default for LazyRowState {
    fn default() -> Self {
        Self::new()
    }
}

impl LazyRowState {
    pub fn new() -> Self {
        let core = Rc::new(LazyScrollCore::new());
        core.set_scroll_axis(ScrollAxis::Horizontal, false);
        Self { core }
    }

    pub fn set_vp_width(&self, w_px: f32) {
        self.core.axis.set_viewport(w_px);
    }

    pub fn set_nested_scroll_parent(&self, conn: NestedScrollConnection) {
        self.core.set_nested_scroll_parent(conn);
    }

    /// Wire a child scrollable to this container as its nested-scroll parent.
    pub fn connection(&self) -> NestedScrollConnection {
        self.core.connection()
    }

    pub fn set_overscroll_enabled(&self, enabled: bool) {
        self.core.axis.set_overscroll_enabled(enabled);
    }

    pub fn overscroll_offset(&self) -> f32 {
        self.core.axis.overscroll_offset()
    }

    /// Fold leftover into the rubber band. Runs after the nested parent chain
    /// so parents get first dibs on the delta.
    pub fn apply_overscroll(&self, leftover: f32, content_px: f32) -> f32 {
        self.core.apply_overscroll(leftover, content_px)
    }

    pub fn set_cache_revision(&self, revision: impl Fn(u64) -> u64 + 'static) {
        self.core.set_cache_revision(revision);
    }

    pub fn clear_cache_revision(&self) {
        self.core.clear_cache_revision();
    }

    pub(crate) fn cache_revision_for_with(
        &self,
        key: u64,
        value_identity: usize,
        height: f32,
        variation: u64,
    ) -> u64 {
        self.core
            .cache_revision_for_with(key, value_identity, height, variation)
    }

    pub fn set_offset(&self, off: f32, content_width: f32) {
        self.core.set_offset(off, content_width);
    }

    pub fn scroll_immediate(&self, delta_px: f32, content_width_px: f32) -> f32 {
        self.core.scroll_immediate(delta_px, content_width_px)
    }

    pub fn tick(&self, content_width_px: f32) -> bool {
        self.core.tick(content_width_px)
    }

    pub fn is_scroll_in_progress(&self) -> bool {
        self.core.is_scroll_in_progress()
    }

    pub(crate) fn set_content_padding(&self, pad_px: f32) {
        self.core.set_content_padding(pad_px);
    }

    pub(crate) fn set_item_metrics(&self, spacing_px: f32, uniform_px: f32) {
        self.core.set_item_metrics(spacing_px, uniform_px);
    }

    pub(crate) fn set_item_count(&self, count: usize) {
        self.core.set_item_count(count);
    }

    pub(crate) fn set_visible_range(&self, first: usize, last: usize) {
        self.core.set_visible_range(first, last);
    }

    pub fn visible_range(&self) -> (usize, usize) {
        self.core.visible_range()
    }

    pub fn visible_range_signal(&self) -> Signal<(usize, usize)> {
        self.core.visible_range_signal()
    }

    pub fn offset(&self) -> f32 {
        self.core.axis.offset.get()
    }

    pub fn offset_for_index(&self, index: usize) -> Option<f32> {
        if index >= self.core.item_count() {
            return None;
        }
        Some(self.core.uniform_offset_for_index(index))
    }

    pub fn scroll_to_item(&self, index: usize, extra_offset_px: f32) {
        self.core.anim.borrow_mut().take();
        self.core.cancel_fling();
        self.core.pending_fling.set(0.0);
        if let Some(left) = self.offset_for_index(index) {
            self.core.clear_anchor();
            self.core.set_offset(
                left - self.core.pad() + extra_offset_px,
                self.core.axis.content.get(),
            );
        }
    }

    pub fn cancel_fling(&self) {
        self.core.cancel_fling();
    }

    pub fn animate_scroll_to_item(&self, index: usize, extra_offset_px: f32) {
        self.animate_scroll_to_item_with_velocity(index, extra_offset_px, 0.0);
    }

    pub fn animate_scroll_to_item_with_velocity(
        &self,
        index: usize,
        extra_offset_px: f32,
        velocity: f32,
    ) {
        self.core.cancel_fling();
        self.core.pending_fling.set(0.0);
        if let Some(left) = self.offset_for_index(index) {
            self.core.animate_offset_to_with_velocity(
                left - self.core.pad() + extra_offset_px,
                self.core.axis.content.get(),
                velocity,
            );
        }
    }
}

pub struct LazyVerticalStaggeredGridState {
    pub(crate) core: LazyScrollCore,
}

impl Default for LazyVerticalStaggeredGridState {
    fn default() -> Self {
        Self::new()
    }
}

impl LazyVerticalStaggeredGridState {
    pub fn new() -> Self {
        Self {
            core: LazyScrollCore::new(),
        }
    }

    pub fn set_nested_scroll_parent(&self, conn: NestedScrollConnection) {
        self.core.set_nested_scroll_parent(conn);
    }

    /// Wire a child scrollable to this container as its nested-scroll parent.
    pub fn connection(&self) -> NestedScrollConnection {
        self.core.connection()
    }

    pub fn set_overscroll_enabled(&self, enabled: bool) {
        self.core.axis.set_overscroll_enabled(enabled);
    }

    pub fn overscroll_offset(&self) -> f32 {
        self.core.axis.overscroll_offset()
    }

    /// Fold leftover into the rubber band. Runs after the nested parent chain
    /// so parents get first dibs on the delta.
    pub fn apply_overscroll(&self, leftover: f32, content_px: f32) -> f32 {
        self.core.apply_overscroll(leftover, content_px)
    }

    pub fn set_cache_revision(&self, revision: impl Fn(u64) -> u64 + 'static) {
        self.core.set_cache_revision(revision);
    }

    pub fn clear_cache_revision(&self) {
        self.core.clear_cache_revision();
    }

    pub(crate) fn cache_revision_for_with(
        &self,
        key: u64,
        value_identity: usize,
        height: f32,
        variation: u64,
    ) -> u64 {
        self.core
            .cache_revision_for_with(key, value_identity, height, variation)
    }

    pub fn set_offset(&self, off: f32, content_height: f32) {
        self.core.set_offset(off, content_height);
    }

    pub fn scroll_immediate(&self, delta_px: f32, content_height_px: f32) -> f32 {
        self.core.scroll_immediate(delta_px, content_height_px)
    }

    pub fn tick(&self, content_height_px: f32) -> bool {
        self.core.tick(content_height_px)
    }

    pub fn is_scroll_in_progress(&self) -> bool {
        self.core.is_scroll_in_progress()
    }
}

/// Configuration for [`LazyHorizontalStaggeredGrid`].
#[derive(Clone)]
pub struct LazyHorizontalStaggeredGridConfig {
    pub modifier: Modifier,
    pub state: Rc<LazyHorizontalStaggeredGridState>,
    pub content_padding: PaddingValues,
    pub reverse_layout: bool,
    pub user_scroll_enabled: bool,
    pub show_scrollbar: bool,
}

impl Default for LazyHorizontalStaggeredGridConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            state: Rc::new(LazyHorizontalStaggeredGridState::new()),
            content_padding: PaddingValues::default(),
            reverse_layout: false,
            user_scroll_enabled: true,
            show_scrollbar: false,
        }
    }
}

pub struct LazyHorizontalStaggeredGridState {
    pub(crate) core: Rc<LazyScrollCore>,
}

impl Default for LazyHorizontalStaggeredGridState {
    fn default() -> Self {
        Self::new()
    }
}

impl LazyHorizontalStaggeredGridState {
    pub fn new() -> Self {
        Self {
            core: Rc::new(LazyScrollCore::new()),
        }
    }

    pub fn set_nested_scroll_parent(&self, conn: NestedScrollConnection) {
        self.core.set_nested_scroll_parent(conn);
    }

    pub fn connection(&self) -> NestedScrollConnection {
        self.core.connection()
    }

    pub fn set_overscroll_enabled(&self, enabled: bool) {
        self.core.axis.set_overscroll_enabled(enabled);
    }

    pub fn overscroll_offset(&self) -> f32 {
        self.core.axis.overscroll_offset()
    }

    /// Fold leftover into the rubber band. Runs after the nested parent chain
    /// so parents get first dibs on the delta.
    pub fn apply_overscroll(&self, leftover: f32, content_px: f32) -> f32 {
        self.core.apply_overscroll(leftover, content_px)
    }

    pub fn set_cache_revision(&self, revision: impl Fn(u64) -> u64 + 'static) {
        self.core.set_cache_revision(revision);
    }

    pub fn clear_cache_revision(&self) {
        self.core.clear_cache_revision();
    }

    pub(crate) fn cache_revision_for_with(
        &self,
        key: u64,
        value_identity: usize,
        width: f32,
        variation: u64,
    ) -> u64 {
        self.core
            .cache_revision_for_with(key, value_identity, width, variation)
    }

    pub fn set_offset(&self, off: f32, content_width: f32) {
        self.core.set_offset(off, content_width);
    }

    pub fn scroll_immediate(&self, delta_px: f32, content_width_px: f32) -> f32 {
        self.core.scroll_immediate(delta_px, content_width_px)
    }

    pub fn tick(&self, content_width_px: f32) -> bool {
        self.core.tick(content_width_px)
    }

    pub fn is_scroll_in_progress(&self) -> bool {
        self.core.is_scroll_in_progress()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: web_time::Duration = web_time::Duration::from_millis(16);

    fn frame() {
        std::thread::sleep(FRAME);
    }

    fn seeded() -> LazyColumnState {
        let st = LazyColumnState::new();
        st.set_vp_height(100.0);
        st.core.axis.content.set(4000.0);
        st
    }

    /// Lazy lists share the same integrator, so they inherit the same
    /// double-count regression if the stand-down is missing.
    #[test]
    fn viewport_end_excludes_an_item_at_the_exact_boundary() {
        let geometry = LazyColumnGeometry::new(vec![1, 2, 3], vec![22.0, 51.0, 80.0]);
        assert_eq!(geometry.end_visible(72.0), 2);
        assert_eq!(geometry.end_visible(73.0), 2);
        assert_eq!(geometry.end_visible(74.0), 3);
        assert_eq!(geometry.first_visible(73.0), 2);
    }

    #[test]
    fn lazy_drag_does_not_double_count() {
        let st = seeded();
        let (frames, step) = (10, 30.0);
        for _ in 0..frames {
            st.scroll_immediate(step, 4000.0);
            frame();
            st.tick(4000.0);
        }
        let expected = step * frames as f32;
        let got = st.core.axis.offset.get();
        assert!(
            (got - expected).abs() < 1.0,
            "drag of {expected} moved {got}"
        );
    }

    #[test]
    fn scroll_in_progress_tracks_drag_and_settles() {
        let st = seeded();
        assert!(!st.is_scroll_in_progress());
        st.scroll_immediate(30.0, 4000.0);
        assert!(st.is_scroll_in_progress(), "drag input marks scrolling");
        for _ in 0..300 {
            frame();
            st.tick(4000.0);
            if !st.is_scroll_in_progress() {
                break;
            }
        }
        assert!(
            !st.is_scroll_in_progress(),
            "settled scroll must clear in-progress"
        );
    }

    /// The rubber band absorbs leftover at the edge instead of the offset
    /// running away, and it decays back to rest.
    #[test]
    fn overscroll_absorbs_at_edge_and_decays() {
        let st = seeded();
        st.set_overscroll_enabled(true);
        st.set_offset(0.0, 4000.0);
        // Push past the start edge: nothing left to consume.
        let leftover = st.apply_overscroll(-60.0, 4000.0);
        assert!(leftover.abs() < 0.001, "band should absorb, got {leftover}");
        let band = st.overscroll_offset();
        assert!(
            band < 0.0,
            "band should stretch against the overscroll, got {band}"
        );

        for _ in 0..40 {
            frame();
            st.tick(4000.0);
        }
        assert!(
            st.overscroll_offset().abs() < 0.5,
            "band settled to {}",
            st.overscroll_offset()
        );
    }

    /// A live fling must request the next frame. Repose composes only on
    /// demand, so without this the lazy fling integrates once and freezes.
    #[test]
    fn fling_requests_follow_up_frame() {
        let st = seeded();
        st.scroll_immediate(200.0, 4000.0);
        frame();
        st.tick(4000.0);
        while repose_core::frame_clock::take_frame_request() {}
        assert!(
            st.core.physics.borrow().is_animating(),
            "still coasting, so a frame must be pending"
        );
        frame();
        assert!(st.tick(4000.0), "fling integrates");
        assert!(
            repose_core::frame_clock::peek_frame_request(),
            "an integrating fling must request the next frame"
        );
    }

    #[test]
    fn test_offset_for_index_uniform_with_spacing() {
        let state = LazyColumnState::new();
        state.set_content_padding(10.0);
        state.set_item_metrics(4.0, 50.0);
        state.set_item_count(10);
        assert_eq!(state.offset_for_index(0), Some(10.0));
        assert_eq!(state.offset_for_index(2), Some(10.0 + 2.0 * 54.0));
        assert_eq!(state.offset_for_index(10), None);
        state.set_visible_range(2, 5);
        assert_eq!(state.visible_range(), (2, 5));
        assert_eq!(state.scroll_target(2, 3.0), Some(111.0));
    }

    #[test]
    fn reversed_column_scroll_offsets_follow_item_order_from_bottom() {
        let state = LazyColumnState::new();
        state.set_reverse_layout(true, 6.0);
        state.set_content_padding(10.0);
        state.set_item_count(3);
        state.set_item_metrics(4.0, 50.0);
        assert_eq!(state.offset_for_index(1), Some(60.0));

        state.set_item_metrics(4.0, 0.0);
        state.geometry(&[3, 2, 1], &[24.0, 34.0, 40.0]);
        assert_eq!(state.offset_for_index(0), Some(6.0));
        assert_eq!(state.offset_for_index(1), Some(50.0));
        assert_eq!(state.offset_for_index(2), Some(84.0));
        assert_eq!(state.offset_for_index(3), None);
        assert_eq!(state.scroll_target(0, 0.0), Some(0.0));
        assert_eq!(state.scroll_target(1, 12.0), Some(56.0));
    }

    #[test]
    fn animated_scroll_publishes_its_target_and_releases_the_previous_anchor() {
        use repose_core::animation::{ManualClock, SystemClock, set_clock};

        let clock = ManualClock::new(Instant::now());
        set_clock(std::boxed::Box::new(clock.clone()));
        let state = seeded();
        state.core.set_offset(400.0, 4000.0);
        state.core.animate_offset_to(0.0, 4000.0);
        state.core.set_anchor(4, 0.0);
        clock.advance(std::time::Duration::from_secs(10));
        state.tick(4000.0);
        set_clock(std::boxed::Box::new(SystemClock));
        assert_eq!(state.core.axis.offset.get(), 0.0);
        assert_eq!(state.core.anchor(), None);
    }

    #[test]
    fn can_scroll_directions_follow_axis_position() {
        let st = seeded();
        st.core.axis.offset.set(0.0);
        assert!(st.can_scroll_forward());
        assert!(!st.can_scroll_backward());
        st.core.axis.offset.set(3900.0);
        assert!(!st.can_scroll_forward());
        assert!(st.can_scroll_backward());
        st.core.axis.overscroll.set(30.0);
        assert!(
            !st.can_scroll_forward(),
            "overscroll past the end must not reopen forward scroll"
        );

        let reversed = seeded();
        reversed.set_reverse_layout(true, 0.0);
        reversed.core.axis.offset.set(0.0);
        assert!(
            reversed.can_scroll_forward(),
            "reversed list at the newest item can scroll toward older items"
        );
        assert!(!reversed.can_scroll_backward());
        reversed.core.axis.offset.set(3900.0);
        assert!(!reversed.can_scroll_forward());
        assert!(reversed.can_scroll_backward());
    }

    #[test]
    fn test_row_offset_for_index_and_animated_target() {
        let state = LazyRowState::new();
        state.set_content_padding(8.0);
        state.set_item_metrics(6.0, 100.0);
        state.set_item_count(5);
        assert_eq!(state.offset_for_index(3), Some(8.0 + 3.0 * 106.0));
        state.scroll_to_item(1, 0.0);
        state.animate_scroll_to_item(2, 0.0);
        assert!(state.core.anim.borrow().is_some());
    }
}
