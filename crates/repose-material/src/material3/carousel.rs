#![allow(non_snake_case)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use repose_core::animation::{AnimatedValue, AnimationSpec, SpringSpec};
use repose_core::*;
use repose_ui::lazy::{LazyColumn, LazyRow};
use repose_ui::lazy_states::{LazyColumnConfig, LazyColumnState, LazyRowConfig};
use repose_ui::{Box, LazyRowState, ViewExt};
use web_time::Instant;

fn carousel_snap_spec() -> AnimationSpec {
    AnimationSpec::spring(SpringSpec::new(1.0, 400.0))
}

fn snap_target_index(
    current_offset: f32,
    boundaries: &[f32],
    offset_velocity: f32,
    velocity_threshold: f32,
) -> usize {
    if boundaries.is_empty() {
        return 0;
    }
    let current_index = boundaries
        .iter()
        .rposition(|b| *b <= current_offset + 0.5)
        .unwrap_or(0);
    let mut target = 0usize;
    let mut best = f32::INFINITY;
    for (i, boundary) in boundaries.iter().enumerate() {
        let distance = (boundary - current_offset).abs();
        if distance < best {
            best = distance;
            target = i;
        }
    }
    if offset_velocity > velocity_threshold {
        target = target.max((current_index + 1).min(boundaries.len() - 1));
    } else if offset_velocity < -velocity_threshold {
        target = target.min(current_index);
    }
    let lo = current_index.saturating_sub(1);
    let hi = (current_index + 1).min(boundaries.len() - 1);
    target.clamp(lo, hi)
}

fn average_velocity(first: &Rc<Cell<Option<(f32, Instant)>>>, fallback: f32, position: f32) -> f32 {
    match first.get() {
        Some((first_position, first_time)) => {
            let dt = Instant::now()
                .saturating_duration_since(first_time)
                .as_secs_f32();
            if dt > 0.001 {
                (position - first_position) / dt
            } else {
                fallback
            }
        }
        None => fallback,
    }
}

fn track_velocity(
    last: &Rc<Cell<Option<(f32, Instant)>>>,
    velocity: &Rc<Cell<f32>>,
    position: f32,
) {
    let now = Instant::now();
    if let Some((last_position, last_time)) = last.get() {
        let dt = now.saturating_duration_since(last_time).as_secs_f32();
        if dt > 0.001 {
            velocity.set((position - last_position) / dt);
        }
    }
    last.set(Some((position, now)));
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
/// (peek) to indicate there is more scrollable content. Releasing a drag snaps
/// to the nearest item boundary, advancing at most one item (Compose
/// `singleAdvanceFlingBehavior`).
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
    let snap_state = state.clone();
    let instance_id = remember(unique_component_id);
    let drag_last = remember_with_key(format!("carousel_drag_last_{}", *instance_id), || {
        Cell::new(None::<(f32, Instant)>)
    });
    let drag_vel = remember_with_key(format!("carousel_drag_vel_{}", *instance_id), || {
        Cell::new(0.0f32)
    });
    let drag_first = remember_with_key(format!("carousel_drag_first_{}", *instance_id), || {
        Cell::new(None::<(f32, Instant)>)
    });
    let on_down = {
        let last = drag_last.clone();
        let vel = drag_vel.clone();
        let first = drag_first.clone();
        move |e: PointerEvent| {
            last.set(Some((e.position.x, Instant::now())));
            first.set(Some((e.position.x, Instant::now())));
            vel.set(0.0);
        }
    };
    let on_move = {
        let last = drag_last.clone();
        let vel = drag_vel.clone();
        move |e: PointerEvent| track_velocity(&last, &vel, e.position.x)
    };
    let snap_key = format!("carousel_snap_{}", *instance_id);
    let on_up = move |e: PointerEvent| {
        track_velocity(&drag_last, &drag_vel, e.position.x);
        if count == 0 || item_w_px <= 0.0 {
            return;
        }
        let current = snap_state.offset();
        let boundaries: Vec<f32> = (0..count).map(|i| i as f32 * item_w_px).collect();
        let offset_velocity = -average_velocity(&drag_first, drag_vel.get(), e.position.x);
        let target = snap_target_index(current, &boundaries, offset_velocity, Dp(125.0).to_px().0);
        let st = snap_state.clone();
        let key = snap_key.clone();
        repose_core::animation_driver::register_tracked(
            key,
            Rc::new(RefCell::new(move || {
                st.cancel_fling();
                st.animate_scroll_to_item(target, 0.0);
                false
            })),
        );
        repose_core::request_frame();
    };
    let list = LazyRow(
        items,
        item_width,
        item_builder,
        LazyRowConfig {
            state: state.clone(),
            modifier: padded_modifier,
            ..Default::default()
        },
    )
    .semantics(Semantics::new(Role::Carousel).with_collection(1, count));
    Box(Modifier::new()
        .on_pointer_down(on_down)
        .on_pointer_move(on_move)
        .on_pointer_up(on_up))
    .child(list)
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
    let snap_state = state.clone();
    let instance_id = remember(unique_component_id);
    let drag_last = remember_with_key(format!("vcarousel_drag_last_{}", *instance_id), || {
        Cell::new(None::<(f32, Instant)>)
    });
    let drag_vel = remember_with_key(format!("vcarousel_drag_vel_{}", *instance_id), || {
        Cell::new(0.0f32)
    });
    let drag_first = remember_with_key(format!("vcarousel_drag_first_{}", *instance_id), || {
        Cell::new(None::<(f32, Instant)>)
    });
    let on_down = {
        let last = drag_last.clone();
        let vel = drag_vel.clone();
        let first = drag_first.clone();
        move |e: PointerEvent| {
            last.set(Some((e.position.y, Instant::now())));
            first.set(Some((e.position.y, Instant::now())));
            vel.set(0.0);
        }
    };
    let on_move = {
        let last = drag_last.clone();
        let vel = drag_vel.clone();
        move |e: PointerEvent| track_velocity(&last, &vel, e.position.y)
    };
    let snap_key = format!("vcarousel_snap_{}", *instance_id);
    let on_up = move |e: PointerEvent| {
        track_velocity(&drag_last, &drag_vel, e.position.y);
        if count == 0 {
            return;
        }
        let current = snap_state.offset();
        let mut boundaries: Vec<f32> = Vec::new();
        for i in 0..count {
            match snap_state.offset_for_index(i) {
                Some(offset) => boundaries.push(offset),
                None => break,
            }
        }
        if boundaries.is_empty() {
            return;
        }
        let offset_velocity = -average_velocity(&drag_first, drag_vel.get(), e.position.y);
        let target = snap_target_index(current, &boundaries, offset_velocity, Dp(125.0).to_px().0);
        let st = snap_state.clone();
        let key = snap_key.clone();
        repose_core::animation_driver::register_tracked(
            key,
            Rc::new(RefCell::new(move || {
                st.cancel_fling();
                st.animate_scroll_to_item(target, 0.0);
                false
            })),
        );
        repose_core::request_frame();
    };
    let list = LazyColumn(
        items,
        get_key,
        item_builder,
        LazyColumnConfig {
            state: state.clone(),
            modifier: config.modifier,
            ..Default::default()
        },
    )
    .semantics(Semantics::new(Role::Carousel).with_collection(count, 1));
    Box(Modifier::new()
        .on_pointer_down(on_down)
        .on_pointer_move(on_move)
        .on_pointer_up(on_up))
    .child(list)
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
    let drag_last = remember_with_key(format!("mcarousel_last_{}", *snap_id), || {
        Cell::new(None::<(f32, Instant)>)
    });
    let drag_vel = remember_with_key(format!("mcarousel_vel_{}", *snap_id), || Cell::new(0.0f32));
    let drag_first = remember_with_key(format!("mcarousel_first_{}", *snap_id), || {
        Cell::new(None::<(f32, Instant)>)
    });
    let on_down = {
        let last = drag_last.clone();
        let vel = drag_vel.clone();
        let first = drag_first.clone();
        let anim = snap_anim.clone();
        move |e: PointerEvent| {
            *anim.borrow_mut() = None;
            last.set(Some((e.position.x, Instant::now())));
            first.set(Some((e.position.x, Instant::now())));
            vel.set(0.0);
        }
    };
    let on_move = {
        let last = drag_last.clone();
        let vel = drag_vel.clone();
        move |e: PointerEvent| track_velocity(&last, &vel, e.position.x)
    };
    let on_up = {
        let state = state.clone();
        let snap_anim = snap_anim.clone();
        let id = *snap_id;
        let boundaries = boundaries_px.clone();
        move |e: PointerEvent| {
            track_velocity(&drag_last, &drag_vel, e.position.x);
            if boundaries.is_empty() {
                return;
            }
            let current = state.get();
            let offset_velocity = -average_velocity(&drag_first, drag_vel.get(), e.position.x);
            let target =
                snap_target_index(current, &boundaries, offset_velocity, Dp(125.0).to_px().0);
            start_horizontal_snap(state.clone(), snap_anim.clone(), id, boundaries[target]);
        }
    };
    let on_cancel = {
        let anim = snap_anim.clone();
        move |_e: PointerEvent| {
            *anim.borrow_mut() = None;
        }
    };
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
    let scroller = repose_ui::scroll::HorizontalScrollArea(config.modifier, state.clone(), row);
    Box(Modifier::new()
        .on_pointer_down(on_down)
        .on_pointer_move(on_move)
        .on_pointer_up(on_up)
        .on_pointer_cancel(on_cancel))
    .child(scroller)
    .semantics(Semantics::new(Role::Carousel).with_collection(1, count))
}
