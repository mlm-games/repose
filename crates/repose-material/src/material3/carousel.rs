#![allow(non_snake_case)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use repose_core::animation::{AnimatedValue, AnimationSpec, SpringSpec};
use repose_core::*;
use repose_ui::LazyRowState;
use repose_ui::ViewExt;
use repose_ui::lazy::{LazyColumn, LazyRow};
use repose_ui::lazy_states::{LazyColumnConfig, LazyColumnState, LazyRowConfig};
use web_time::Instant;

fn carousel_snap_spec() -> AnimationSpec {
    AnimationSpec::spring(SpringSpec::new(1.0, 400.0))
}

fn nearest_boundary_index(offset: f32, boundaries: &[f32]) -> usize {
    let mut best_index = 0usize;
    let mut best_distance = f32::INFINITY;
    for (i, boundary) in boundaries.iter().enumerate() {
        let distance = (boundary - offset).abs();
        if distance < best_distance {
            best_distance = distance;
            best_index = i;
        }
    }
    best_index
}

fn register_offset_snap_watcher(
    key: String,
    registered: Rc<Cell<bool>>,
    initial_offset: f32,
    velocity_threshold_px: f32,
    get_offset: Rc<dyn Fn() -> f32>,
    boundaries: Rc<dyn Fn() -> Vec<f32>>,
    snap_to: Rc<dyn Fn(usize)>,
) {
    if registered.get() {
        return;
    }
    registered.set(true);
    let last_offset = Rc::new(RefCell::new(initial_offset));
    let last_change: Rc<Cell<Option<Instant>>> = Rc::new(Cell::new(None));
    let episode_start = Rc::new(RefCell::new(initial_offset));
    let episode_peak_velocity = Rc::new(Cell::new(0.0f32));
    let active = Rc::new(Cell::new(false));
    repose_core::animation_driver::register_tracked(
        key,
        Rc::new(RefCell::new(move || {
            let now = Instant::now();
            let offset = get_offset();
            {
                let mut last = last_offset.borrow_mut();
                if (*last - offset).abs() > 0.05 {
                    if let Some(previous_t) = last_change.get() {
                        let dt = now.saturating_duration_since(previous_t).as_secs_f32();
                        if dt > 0.001 {
                            let velocity = (offset - *last) / dt;
                            if velocity.abs() > episode_peak_velocity.get().abs() {
                                episode_peak_velocity.set(velocity);
                            }
                        }
                    }
                    if !active.get() {
                        active.set(true);
                        *episode_start.borrow_mut() = *last;
                        episode_peak_velocity.set(0.0);
                    }
                    *last = offset;
                    last_change.set(Some(now));
                    return true;
                }
            }
            if !active.get() {
                return true;
            }
            if repose_core::scroll::touch_gesture_active() {
                return true;
            }
            let silent_ms = match last_change.get() {
                Some(t) => now.saturating_duration_since(t).as_millis(),
                None => u128::MAX,
            };
            if silent_ms < 150 {
                return true;
            }
            active.set(false);
            let boundaries = boundaries();
            if boundaries.is_empty() {
                return true;
            }
            let start_offset = *episode_start.borrow();
            let start_index = nearest_boundary_index(start_offset, &boundaries);
            let peak_velocity = episode_peak_velocity.get();
            let mut target = nearest_boundary_index(offset, &boundaries);
            if peak_velocity > velocity_threshold_px {
                target = target.max((start_index + 1).min(boundaries.len() - 1));
            } else if peak_velocity < -velocity_threshold_px {
                target = target.min(start_index);
            }
            let lo = start_index.saturating_sub(1);
            let hi = (start_index + 1).min(boundaries.len() - 1);
            let target = target.clamp(lo, hi);
            if (boundaries[target] - offset).abs() < 1.0 {
                return true;
            }
            snap_to(target);
            true
        })),
    );
}

fn start_horizontal_snap(
    state: Rc<HorizontalScrollState>,
    snap_anim: Rc<RefCell<Option<AnimatedValue<f32>>>>,
    id: u64,
    target_offset: f32,
) {
    state.cancel_fling();
    let current = state.get();
    let mut anim = AnimatedValue::new(current, carousel_snap_spec());
    anim.set_target(target_offset);
    *snap_anim.borrow_mut() = Some(anim);
    let tick_snap = snap_anim.clone();
    let tick_state = state.clone();
    repose_core::animation_driver::register_tracked(
        format!("carousel_snap_{id}"),
        Rc::new(RefCell::new(move || {
            let mut guard = tick_snap.borrow_mut();
            let Some(mut anim) = guard.take() else {
                return false;
            };
            let still = anim.update();
            let value = *anim.get();
            drop(guard);
            tick_state.cancel_fling();
            tick_state.set_offset(value);
            if still {
                *tick_snap.borrow_mut() = Some(anim);
            }
            still
        })),
    );
    repose_core::request_frame();
}

/// Configuration for [`Carousel`].
#[derive(Clone, Debug)]
pub struct CarouselConfig {
    pub modifier: Modifier,
}

impl Default for CarouselConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
        }
    }
}

/// M3 Carousel - a horizontally scrolling container with peek edges.
///
/// Uses a `LazyRow` internally. The first and last items are partially visible
/// (peek) to indicate there is more scrollable content. When scrolling settles
/// mid-item it snaps to the nearest item boundary, advancing at most one item
/// (Compose `singleAdvanceFlingBehavior`).
pub fn Carousel<T, F>(
    items: Vec<T>,
    item_width: f32,
    peek_amount: f32,
    state: Rc<LazyRowState>,
    item_builder: F,
    config: CarouselConfig,
) -> View
where
    T: Clone + 'static,
    F: Fn(T, usize) -> View + 'static,
{
    let padded_modifier = config.modifier.padding_values(PaddingValues {
        left: Dp(peek_amount),
        right: Dp(peek_amount),
        top: Dp(0.0),
        bottom: Dp(0.0),
    });

    let count = items.len();
    let item_w_px = Dp(item_width).to_px().0;
    let instance_id = remember(unique_component_id);
    let registered = remember_with_key(
        format!("carousel_watch_registered_{}", *instance_id),
        || Cell::new(false),
    );
    let boundaries_fn: Rc<dyn Fn() -> Vec<f32>> =
        Rc::new(move || (0..count).map(|i| i as f32 * item_w_px).collect());
    let snap_to: Rc<dyn Fn(usize)> = {
        let st = state.clone();
        Rc::new(move |index| {
            st.cancel_fling();
            st.animate_scroll_to_item(index, 0.0);
        })
    };
    let get_offset: Rc<dyn Fn() -> f32> = {
        let st = state.clone();
        Rc::new(move || st.offset())
    };
    register_offset_snap_watcher(
        format!("carousel_watch_{}", *instance_id),
        registered,
        state.offset(),
        Dp(125.0).to_px().0,
        get_offset,
        boundaries_fn,
        snap_to,
    );
    LazyRow(
        items,
        item_width,
        item_builder,
        LazyRowConfig {
            state,
            modifier: padded_modifier,
            ..Default::default()
        },
    )
    .semantics(Semantics::new(Role::Carousel).with_collection(1, count))
}

pub fn HorizontalUncontainedCarousel<T, F>(
    items: Vec<T>,
    item_width: f32,
    state: Rc<LazyRowState>,
    item_builder: F,
    config: CarouselConfig,
) -> View
where
    T: Clone + 'static,
    F: Fn(T, usize) -> View + 'static,
{
    let count = items.len();
    LazyRow(
        items,
        item_width,
        item_builder,
        LazyRowConfig {
            state,
            modifier: config.modifier,
            ..Default::default()
        },
    )
    .semantics(Semantics::new(Role::Carousel).with_collection(1, count))
}

pub fn VerticalCarousel<T, F, K>(
    items: Vec<T>,
    get_key: K,
    item_builder: F,
    state: Rc<LazyColumnState>,
    config: CarouselConfig,
) -> View
where
    T: Clone + 'static,
    F: Fn(T, usize) -> View + 'static,
    K: Fn(&T) -> u64 + 'static,
{
    let count = items.len();
    let instance_id = remember(unique_component_id);
    let registered = remember_with_key(
        format!("vcarousel_watch_registered_{}", *instance_id),
        || Cell::new(false),
    );
    let boundaries_fn: Rc<dyn Fn() -> Vec<f32>> = {
        let st = state.clone();
        Rc::new(move || {
            let mut boundaries = Vec::new();
            for i in 0..count {
                match st.offset_for_index(i) {
                    Some(offset) => boundaries.push(offset),
                    None => break,
                }
            }
            boundaries
        })
    };
    let snap_to: Rc<dyn Fn(usize)> = {
        let st = state.clone();
        Rc::new(move |index| {
            st.cancel_fling();
            st.animate_scroll_to_item(index, 0.0);
        })
    };
    let get_offset: Rc<dyn Fn() -> f32> = {
        let st = state.clone();
        Rc::new(move || st.offset())
    };
    register_offset_snap_watcher(
        format!("vcarousel_watch_{}", *instance_id),
        registered,
        state.offset(),
        Dp(125.0).to_px().0,
        get_offset,
        boundaries_fn,
        snap_to,
    );

    LazyColumn(
        items,
        get_key,
        item_builder,
        LazyColumnConfig {
            state,
            modifier: config.modifier,
            ..Default::default()
        },
    )
    .semantics(Semantics::new(Role::Carousel).with_collection(count, 1))
}

#[derive(Clone, Debug)]
pub struct MultiBrowseCarouselConfig {
    pub modifier: Modifier,
    pub peek_amount: Dp,
}

impl Default for MultiBrowseCarouselConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            peek_amount: Dp(16.0),
        }
    }
}

pub fn HorizontalMultiBrowseCarousel<T, F>(
    items: Vec<(T, f32)>,
    state: Rc<HorizontalScrollState>,
    item_builder: F,
    config: MultiBrowseCarouselConfig,
) -> View
where
    T: Clone + 'static,
    F: Fn(T, usize) -> View + 'static,
{
    let count = items.len();
    let peek = config.peek_amount;
    let boundaries_px: Vec<f32> = {
        let mut acc = 0.0f32;
        let mut boundaries = Vec::with_capacity(items.len());
        for (_, width) in &items {
            boundaries.push(acc);
            acc += Dp(*width).to_px().0;
        }
        boundaries
    };
    let snap_id = remember(unique_component_id);
    let snap_anim: Rc<RefCell<Option<AnimatedValue<f32>>>> =
        remember_with_key(format!("carousel_snap_anim_{}", *snap_id), || {
            RefCell::new(None)
        });
    let registered = remember_with_key(format!("mcarousel_watch_registered_{}", *snap_id), || {
        Cell::new(false)
    });
    let boundaries_fn: Rc<dyn Fn() -> Vec<f32>> = {
        let boundaries = boundaries_px.clone();
        Rc::new(move || boundaries.clone())
    };
    let snap_to: Rc<dyn Fn(usize)> = {
        let st = state.clone();
        let anim = snap_anim.clone();
        let boundaries = boundaries_px.clone();
        let id = *snap_id;
        Rc::new(move |index| {
            start_horizontal_snap(st.clone(), anim.clone(), id, boundaries[index]);
        })
    };
    let get_offset: Rc<dyn Fn() -> f32> = {
        let st = state.clone();
        Rc::new(move || st.get())
    };
    register_offset_snap_watcher(
        format!("mcarousel_watch_{}", *snap_id),
        registered,
        state.get(),
        Dp(125.0).to_px().0,
        get_offset,
        boundaries_fn,
        snap_to,
    );

    let row = repose_ui::Row(
        Modifier::new()
            .fill_max_height()
            .padding_values(PaddingValues {
                left: peek,
                right: peek,
                top: Dp::ZERO,
                bottom: Dp::ZERO,
            }),
    )
    .with_children(
        items
            .into_iter()
            .enumerate()
            .map(|(i, (item, width))| {
                repose_ui::Box(Modifier::new().fill_max_height().width(Dp(width)))
                    .child(item_builder(item, i))
            })
            .collect::<Vec<_>>(),
    );
    repose_ui::scroll::HorizontalScrollArea(config.modifier, state, row)
        .semantics(Semantics::new(Role::Carousel).with_collection(1, count))
}
