#![allow(non_snake_case)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use repose_core::animation::{AnimatedValue, AnimationSpec};
use repose_core::*;
use repose_ui::lazy::{LazyColumn, LazyRow};
use repose_ui::lazy_states::{LazyColumnConfig, LazyColumnState, LazyRowConfig};
use repose_ui::{Box, LazyRowState, ViewExt};
use web_time::Instant;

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
            let dt = repose_core::animation::now()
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
    let now = repose_core::animation::now();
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
    velocity: f32,
    spec: AnimationSpec,
) {
    state.cancel_fling();
    let current = state.get();
    let mut anim = AnimatedValue::new(current, spec);
    anim.set_target_with_velocity_value(target_offset, velocity);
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
    let content_padding = PaddingValues {
        left: Dp(peek_amount),
        right: Dp(peek_amount),
        top: Dp(0.0),
        bottom: Dp(0.0),
    };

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
            let start = (e.position.x, repose_core::animation::now());
            last.set(Some(start));
            first.set(Some(start));
            vel.set(0.0);
        }
    };
    let on_move = {
        let last = drag_last.clone();
        let vel = drag_vel.clone();
        move |e: PointerEvent| track_velocity(&last, &vel, e.position.x)
    };
    let snap_key = format!("carousel_snap_{}", *instance_id);
    let direction = ScrollAxis::Horizontal.sign(false);
    let on_up = move |e: PointerEvent| {
        track_velocity(&drag_last, &drag_vel, e.position.x);
        if count == 0 || item_w_px <= 0.0 {
            return;
        }
        let current = snap_state.offset();
        let boundaries: Vec<f32> = (0..count).map(|i| i as f32 * item_w_px).collect();
        let offset_velocity =
            -direction * average_velocity(&drag_first, drag_vel.get(), e.position.x);
        let target = snap_target_index(current, &boundaries, offset_velocity, Dp(125.0).to_px().0);
        let st = snap_state.clone();
        let key = snap_key.clone();
        repose_core::animation_driver::register_tracked(
            key,
            Rc::new(RefCell::new(move || {
                st.animate_scroll_to_item_with_velocity(target, 0.0, offset_velocity);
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
            modifier: Modifier::new().fill_max_size(),
            content_padding,
            ..Default::default()
        },
    )
    .semantics(Semantics::new(Role::Carousel).with_collection(1, count));
    Box(config
        .modifier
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
            let start = (e.position.y, repose_core::animation::now());
            last.set(Some(start));
            first.set(Some(start));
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
                st.animate_scroll_to_item_with_velocity(target, 0.0, offset_velocity);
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

#[derive(Clone, Copy, Debug, PartialEq)]
struct Keyline {
    size: f32,
    offset: f32,
    unadjusted_offset: f32,
    is_focal: bool,
    is_anchor: bool,
    is_pivot: bool,
    cutoff: f32,
}

fn keyline_is_cutoff_left(size: f32, offset: f32) -> bool {
    offset - size / 2.0 < 0.0 && offset + size / 2.0 > 0.0
}

fn keyline_is_cutoff_right(size: f32, offset: f32, available: f32) -> bool {
    offset - size / 2.0 < available && offset + size / 2.0 > available
}

fn keyline_focal_range(sizes: &[(f32, bool)]) -> Option<(usize, usize, f32)> {
    let mut first: Option<usize> = None;
    let mut focal = 0.0f32;
    for (i, (size, is_anchor)) in sizes.iter().enumerate() {
        if !is_anchor && *size > focal {
            first = Some(i);
            focal = *size;
        }
    }
    let first = first?;
    let mut last = first;
    while last + 1 < sizes.len() && sizes[last + 1].0 == focal {
        last += 1;
    }
    Some((first, last, focal))
}

fn create_keylines_with_pivot(
    sizes: &[(f32, bool)],
    pivot_index: usize,
    pivot_offset: f32,
    available: f32,
    spacing: f32,
) -> Vec<Keyline> {
    if sizes.is_empty() || pivot_index >= sizes.len() {
        return Vec::new();
    }
    let Some((first_focal, last_focal, focal_size)) = keyline_focal_range(sizes) else {
        return Vec::new();
    };
    let pivot = sizes[pivot_index];
    let pivot_cutoff = if keyline_is_cutoff_left(pivot.0, pivot_offset) {
        pivot_offset - pivot.0 / 2.0
    } else if keyline_is_cutoff_right(pivot.0, pivot_offset, available) {
        pivot_offset + pivot.0 / 2.0 - available
    } else {
        0.0
    };
    let mut keylines = vec![Keyline {
        size: pivot.0,
        offset: pivot_offset,
        unadjusted_offset: pivot_offset,
        is_focal: (first_focal..=last_focal).contains(&pivot_index),
        is_anchor: pivot.1,
        is_pivot: true,
        cutoff: pivot_cutoff,
    }];

    let mut offset = pivot_offset - focal_size / 2.0 - spacing;
    let mut unadjusted = pivot_offset - focal_size / 2.0 - spacing;
    for original in (0..pivot_index).rev() {
        let tmp = sizes[original];
        let tmp_offset = offset - tmp.0 / 2.0;
        let tmp_unadjusted = unadjusted - focal_size / 2.0;
        let cutoff = if keyline_is_cutoff_left(tmp.0, tmp_offset) {
            (tmp_offset - tmp.0 / 2.0).abs()
        } else {
            0.0
        };
        keylines.insert(
            0,
            Keyline {
                size: tmp.0,
                offset: tmp_offset,
                unadjusted_offset: tmp_unadjusted,
                is_focal: (first_focal..=last_focal).contains(&original),
                is_anchor: tmp.1,
                is_pivot: false,
                cutoff,
            },
        );
        offset -= tmp.0 + spacing;
        unadjusted -= focal_size + spacing;
    }

    offset = pivot_offset + focal_size / 2.0 + spacing;
    unadjusted = pivot_offset + focal_size / 2.0 + spacing;
    for original in pivot_index + 1..sizes.len() {
        let tmp = sizes[original];
        let tmp_offset = offset + tmp.0 / 2.0;
        let tmp_unadjusted = unadjusted + focal_size / 2.0;
        let cutoff = if keyline_is_cutoff_right(tmp.0, tmp_offset, available) {
            tmp_offset + tmp.0 / 2.0 - available
        } else {
            0.0
        };
        keylines.push(Keyline {
            size: tmp.0,
            offset: tmp_offset,
            unadjusted_offset: tmp_unadjusted,
            is_focal: (first_focal..=last_focal).contains(&original),
            is_anchor: tmp.1,
            is_pivot: false,
            cutoff,
        });
        offset += tmp.0 + spacing;
        unadjusted += focal_size + spacing;
    }
    keylines
}

#[derive(Clone, Copy, Debug)]
struct CarouselArrangement {
    priority: i32,
    small_size: f32,
    small_count: usize,
    medium_size: f32,
    medium_count: usize,
    large_size: f32,
    large_count: usize,
}

impl CarouselArrangement {
    fn is_valid(&self) -> bool {
        if self.large_count > 0 && self.small_count > 0 && self.medium_count > 0 {
            self.large_size > self.medium_size && self.medium_size > self.small_size
        } else if self.large_count > 0 && self.small_count > 0 {
            self.large_size > self.small_size
        } else {
            true
        }
    }

    fn cost(&self, target_large_size: f32) -> f32 {
        if !self.is_valid() {
            return f32::MAX;
        }
        (target_large_size - self.large_size).abs() * self.priority as f32
    }

    fn item_count(&self) -> usize {
        self.large_count + self.medium_count + self.small_count
    }
}

fn arrangement_calculate_large_size(
    available_without_spacing: f32,
    small_count: usize,
    small_size: f32,
    medium_count: usize,
    large_count: usize,
) -> f32 {
    (available_without_spacing - (small_count as f32 + medium_count as f32 / 2.0) * small_size)
        / (large_count as f32 + medium_count as f32 / 2.0)
}

fn arrangement_fit(
    priority: i32,
    available_space: f32,
    item_spacing: f32,
    small_count: usize,
    small_size: f32,
    min_small_size: f32,
    max_small_size: f32,
    medium_count: usize,
    target_medium_size: f32,
    target_large_size: f32,
    large_count: usize,
) -> CarouselArrangement {
    let total_item_count = large_count + medium_count + small_count;
    let available_without_spacing =
        available_space - ((total_item_count.max(1) - 1) as f32 * item_spacing);
    let mut arranged_small_size = small_size.clamp(min_small_size, max_small_size);
    let mut arranged_large_size = target_large_size;

    let total_taken = arranged_large_size * large_count as f32
        + target_medium_size * medium_count as f32
        + arranged_small_size * small_count as f32;
    let delta = available_without_spacing - total_taken;
    if small_count > 0 && delta > 0.0 {
        arranged_small_size +=
            (delta / small_count as f32).min(max_small_size - arranged_small_size);
    } else if small_count > 0 && delta < 0.0 {
        arranged_small_size +=
            (delta / small_count as f32).max(min_small_size - arranged_small_size);
    }

    if small_count == 0 {
        arranged_small_size = 0.0;
    }
    arranged_large_size = arrangement_calculate_large_size(
        available_without_spacing,
        small_count,
        arranged_small_size,
        medium_count,
        large_count,
    );
    let mut arranged_medium_size = (arranged_large_size + arranged_small_size) / 2.0;

    if medium_count > 0 && arranged_large_size != target_large_size {
        let target_adjustment = (target_large_size - arranged_large_size) * large_count as f32;
        let available_medium_flex = arranged_medium_size * 0.1 * medium_count as f32;
        let distribute = target_adjustment.abs().min(available_medium_flex);
        if target_adjustment > 0.0 {
            arranged_medium_size -= distribute / medium_count as f32;
            arranged_large_size += distribute / large_count as f32;
        } else {
            arranged_medium_size += distribute / medium_count as f32;
            arranged_large_size -= distribute / large_count as f32;
        }
    }

    CarouselArrangement {
        priority,
        small_size: arranged_small_size,
        small_count,
        medium_size: arranged_medium_size,
        medium_count,
        large_size: arranged_large_size,
        large_count,
    }
}

fn find_lowest_cost_arrangement(
    available_space: f32,
    item_spacing: f32,
    target_small_size: f32,
    min_small_size: f32,
    max_small_size: f32,
    small_counts: &[usize],
    target_medium_size: f32,
    medium_counts: &[usize],
    target_large_size: f32,
    large_counts: &[usize],
) -> Option<CarouselArrangement> {
    let mut lowest: Option<CarouselArrangement> = None;
    let mut priority = 1i32;
    for &large_count in large_counts {
        if large_count == 0 {
            continue;
        }
        for &medium_count in medium_counts {
            for &small_count in small_counts {
                let arrangement = arrangement_fit(
                    priority,
                    available_space,
                    item_spacing,
                    small_count,
                    target_small_size,
                    min_small_size,
                    max_small_size,
                    medium_count,
                    target_medium_size,
                    target_large_size,
                    large_count,
                );
                let better = match &lowest {
                    None => true,
                    Some(current) => {
                        arrangement.cost(target_large_size) < current.cost(target_large_size)
                    }
                };
                if better {
                    lowest = Some(arrangement);
                    if arrangement.cost(target_large_size) == 0.0 {
                        return lowest;
                    }
                }
                priority += 1;
            }
        }
    }
    lowest
}

fn create_left_aligned_keyline_list(
    available: f32,
    spacing: f32,
    left_anchor_size: f32,
    right_anchor_size: f32,
    arrangement: &CarouselArrangement,
) -> Vec<Keyline> {
    let mut sizes: Vec<(f32, bool)> = vec![(left_anchor_size, true)];
    for _ in 0..arrangement.large_count {
        sizes.push((arrangement.large_size, false));
    }
    for _ in 0..arrangement.medium_count {
        sizes.push((arrangement.medium_size, false));
    }
    for _ in 0..arrangement.small_count {
        sizes.push((arrangement.small_size, false));
    }
    sizes.push((right_anchor_size, true));
    let Some((first_focal, _, focal_size)) = keyline_focal_range(&sizes) else {
        return Vec::new();
    };
    create_keylines_with_pivot(&sizes, first_focal, focal_size / 2.0, available, spacing)
}

fn multi_browse_keyline_list(
    available: f32,
    preferred_item_size: f32,
    item_spacing: f32,
    item_count: usize,
    min_small_item_size: f32,
    max_small_item_size: f32,
    anchor_size: f32,
) -> Vec<Keyline> {
    if available <= 0.0 || preferred_item_size <= 0.0 {
        return Vec::new();
    }
    let (min_small_item_size, max_small_item_size) = if min_small_item_size > max_small_item_size {
        (max_small_item_size, min_small_item_size)
    } else {
        (min_small_item_size, max_small_item_size)
    };
    let mut small_counts: Vec<usize> = vec![1];
    let medium_counts: Vec<usize> = vec![1, 0];

    let target_large_size = preferred_item_size.min(available);
    let target_small_size =
        (target_large_size / 3.0).clamp(min_small_item_size, max_small_item_size);
    let target_medium_size = (target_large_size + target_small_size) / 2.0;

    if available < min_small_item_size * 2.0 {
        small_counts = vec![0];
    }

    let medium_max = *medium_counts.iter().max().unwrap_or(&0) as f32;
    let small_max = *small_counts.iter().max().unwrap_or(&0) as f32;
    let min_available_large_space =
        available - target_medium_size * medium_max - max_small_item_size * small_max;
    let min_large_count = 1.max((min_available_large_space / target_large_size).floor() as i32);
    let max_large_count = (available / target_large_size).ceil() as i32;
    let large_counts: Vec<usize> = (min_large_count..=max_large_count)
        .rev()
        .map(|v| v.max(0) as usize)
        .collect();

    let mut arrangement = find_lowest_cost_arrangement(
        available,
        item_spacing,
        target_small_size,
        min_small_item_size,
        max_small_item_size,
        &small_counts,
        target_medium_size,
        &medium_counts,
        target_large_size,
        &large_counts,
    );

    if let Some(current) = arrangement {
        if current.item_count() > item_count {
            let mut surplus = current.item_count() - item_count;
            let mut small_count = current.small_count;
            let mut medium_count = current.medium_count;
            while surplus > 0 {
                if small_count > 0 {
                    small_count -= 1;
                } else if medium_count > 1 {
                    medium_count -= 1;
                }
                surplus -= 1;
            }
            arrangement = find_lowest_cost_arrangement(
                available,
                item_spacing,
                target_small_size,
                min_small_item_size,
                max_small_item_size,
                &[small_count],
                target_medium_size,
                &[medium_count],
                target_large_size,
                &large_counts,
            );
        }
    }

    let Some(arrangement) = arrangement else {
        return Vec::new();
    };
    create_left_aligned_keyline_list(
        available,
        item_spacing,
        anchor_size,
        anchor_size,
        &arrangement,
    )
}

fn kl_first_index(list: &[Keyline], pred: impl Fn(&Keyline) -> bool) -> i32 {
    list.iter().position(pred).map(|i| i as i32).unwrap_or(-1)
}

fn kl_last_index(list: &[Keyline], pred: impl Fn(&Keyline) -> bool) -> i32 {
    list.iter().rposition(pred).map(|i| i as i32).unwrap_or(-1)
}

fn kl_pivot_index(list: &[Keyline]) -> i32 {
    kl_first_index(list, |k| k.is_pivot)
}

fn kl_first_non_anchor_index(list: &[Keyline]) -> i32 {
    kl_first_index(list, |k| !k.is_anchor)
}

fn kl_last_non_anchor_index(list: &[Keyline]) -> i32 {
    kl_last_index(list, |k| !k.is_anchor)
}

fn kl_first_focal_index(list: &[Keyline]) -> i32 {
    kl_first_index(list, |k| k.is_focal)
}

fn kl_last_focal_index(list: &[Keyline]) -> i32 {
    kl_last_index(list, |k| k.is_focal)
}

fn kl_is_first_focal_at_start(list: &[Keyline]) -> bool {
    let first_focal = kl_first_focal_index(list);
    first_focal >= 0 && first_focal == kl_first_non_anchor_index(list) && {
        let k = &list[first_focal as usize];
        k.offset - k.size / 2.0 >= 0.0
    }
}

fn kl_is_last_focal_at_end(list: &[Keyline], available: f32) -> bool {
    let last_focal = kl_last_focal_index(list);
    last_focal >= 0 && last_focal == kl_last_non_anchor_index(list) && {
        let k = &list[last_focal as usize];
        k.offset + k.size / 2.0 <= available
    }
}

fn kl_first_index_after_focal_with_size(list: &[Keyline], size: f32) -> i32 {
    if list.is_empty() {
        return 0;
    }
    let from = kl_last_focal_index(list).max(0) as usize;
    let to = list.len().saturating_sub(1);
    for i in from..=to {
        if list[i].size == size {
            return i as i32;
        }
    }
    to as i32
}

fn kl_last_index_before_focal_with_size(list: &[Keyline], size: f32) -> i32 {
    let first_focal = kl_first_focal_index(list);
    if first_focal <= 0 {
        return 0;
    }
    for i in (0..first_focal as usize).rev() {
        if list[i].size == size {
            return i as i32;
        }
    }
    0
}

fn move_keyline_and_create_shifted(
    from: &[Keyline],
    src_index: usize,
    dst_index: usize,
    available: f32,
    spacing: f32,
) -> Vec<Keyline> {
    if from.is_empty() || src_index >= from.len() {
        return from.to_vec();
    }
    let pivot_dir: i32 = if src_index > dst_index { 1 } else { -1 };
    let pivot_delta = (from[src_index].size - from[src_index].cutoff + spacing) * pivot_dir as f32;
    let new_pivot_index = kl_pivot_index(from) + pivot_dir;
    let pivot = kl_pivot_index(from).max(0) as usize;
    let new_pivot_offset = from[pivot].offset + pivot_delta;
    let mut sizes: Vec<(f32, bool)> = from.iter().map(|k| (k.size, k.is_anchor)).collect();
    let item = sizes.remove(src_index);
    let dst = dst_index.min(sizes.len());
    sizes.insert(dst, item);
    if new_pivot_index < 0 {
        return from.to_vec();
    }
    let shifted = create_keylines_with_pivot(
        &sizes,
        new_pivot_index as usize,
        new_pivot_offset,
        available,
        spacing,
    );
    if shifted.is_empty() {
        from.to_vec()
    } else {
        shifted
    }
}

fn get_start_keyline_steps(
    default_keylines: &[Keyline],
    available: f32,
    spacing: f32,
) -> Vec<Vec<Keyline>> {
    if default_keylines.is_empty() {
        return Vec::new();
    }
    let mut steps: Vec<Vec<Keyline>> = vec![default_keylines.to_vec()];
    if kl_is_first_focal_at_start(default_keylines) {
        return steps;
    }
    let start_index = kl_first_non_anchor_index(default_keylines);
    let end_index = kl_first_focal_index(default_keylines);
    let number_of_steps = end_index - start_index;
    let first_focal = end_index.max(0) as usize;
    if number_of_steps <= 0 && default_keylines[first_focal].cutoff > 0.0 {
        steps.push(move_keyline_and_create_shifted(
            default_keylines,
            0,
            0,
            available,
            spacing,
        ));
        return steps;
    }
    let mut i = 0;
    while i < number_of_steps {
        let prev_step = steps.last().unwrap().clone();
        let original_item_index = start_index + i;
        let mut dst_index = (default_keylines.len() - 1) as i32;
        if original_item_index > 0 {
            let neighbor_size = default_keylines[(original_item_index - 1) as usize].size;
            dst_index = kl_first_index_after_focal_with_size(&prev_step, neighbor_size) - 1;
        }
        let src = kl_first_non_anchor_index(default_keylines).max(0) as usize;
        steps.push(move_keyline_and_create_shifted(
            &prev_step,
            src,
            dst_index.max(0) as usize,
            available,
            spacing,
        ));
        i += 1;
    }
    steps
}

fn get_end_keyline_steps(
    default_keylines: &[Keyline],
    available: f32,
    spacing: f32,
) -> Vec<Vec<Keyline>> {
    if default_keylines.is_empty() {
        return Vec::new();
    }
    let mut steps: Vec<Vec<Keyline>> = vec![default_keylines.to_vec()];
    if kl_is_last_focal_at_end(default_keylines, available) {
        return steps;
    }
    let start_index = kl_last_focal_index(default_keylines);
    let end_index = kl_last_non_anchor_index(default_keylines);
    let number_of_steps = end_index - start_index;
    let last_focal = start_index.max(0) as usize;
    if number_of_steps <= 0 && default_keylines[last_focal].cutoff > 0.0 {
        steps.push(move_keyline_and_create_shifted(
            default_keylines,
            0,
            0,
            available,
            spacing,
        ));
        return steps;
    }
    let mut i = 0;
    while i < number_of_steps {
        let prev_step = steps.last().unwrap().clone();
        let original_item_index = end_index - i;
        let mut dst_index = 0i32;
        if (original_item_index as usize) < default_keylines.len().saturating_sub(1) {
            let neighbor_size = default_keylines[(original_item_index + 1) as usize].size;
            dst_index = kl_last_index_before_focal_with_size(&prev_step, neighbor_size) + 1;
        }
        let src = kl_last_non_anchor_index(default_keylines).max(0) as usize;
        steps.push(move_keyline_and_create_shifted(
            &prev_step,
            src,
            dst_index.max(0) as usize,
            available,
            spacing,
        ));
        i += 1;
    }
    steps
}

fn get_step_interpolation_points(
    total_shift_distance: f32,
    steps: &[Vec<Keyline>],
    is_shifting_left: bool,
) -> Vec<f32> {
    let mut points = vec![0.0f32];
    if total_shift_distance == 0.0 || steps.is_empty() {
        return points;
    }
    for i in 1..steps.len() {
        let distance_shifted = if is_shifting_left {
            steps[i].first().unwrap().unadjusted_offset
                - steps[i - 1].first().unwrap().unadjusted_offset
        } else {
            steps[i - 1].last().unwrap().unadjusted_offset
                - steps[i].last().unwrap().unadjusted_offset
        };
        let step_percentage = distance_shifted / total_shift_distance;
        let point = if i == steps.len() - 1 {
            1.0
        } else {
            points[i - 1] + step_percentage
        };
        points.push(point);
    }
    points
}

fn lerp_clamp(output_min: f32, output_max: f32, input_min: f32, input_max: f32, value: f32) -> f32 {
    if value <= input_min {
        return output_min;
    }
    if value >= input_max {
        return output_max;
    }
    let fraction = (value - input_min) / (input_max - input_min);
    output_min + (output_max - output_min) * fraction
}

fn lerp_keyline(start: &Keyline, end: &Keyline, fraction: f32) -> Keyline {
    let pick = |a: bool, b: bool| if fraction < 0.5 { a } else { b };
    Keyline {
        size: start.size + (end.size - start.size) * fraction,
        offset: start.offset + (end.offset - start.offset) * fraction,
        unadjusted_offset: start.unadjusted_offset
            + (end.unadjusted_offset - start.unadjusted_offset) * fraction,
        is_focal: pick(start.is_focal, end.is_focal),
        is_anchor: pick(start.is_anchor, end.is_anchor),
        is_pivot: pick(start.is_pivot, end.is_pivot),
        cutoff: start.cutoff + (end.cutoff - start.cutoff) * fraction,
    }
}

fn lerp_keyline_list(from: &[Keyline], to: &[Keyline], fraction: f32) -> Vec<Keyline> {
    if from.len() != to.len() {
        return from.to_vec();
    }
    from.iter()
        .zip(to.iter())
        .map(|(a, b)| lerp_keyline(a, b, fraction))
        .collect()
}

fn keyline_before(list: &[Keyline], unadjusted: f32) -> Keyline {
    for k in list.iter().rev() {
        if k.unadjusted_offset < unadjusted {
            return *k;
        }
    }
    list[0]
}

fn keyline_after(list: &[Keyline], unadjusted: f32) -> Keyline {
    list.iter()
        .find(|k| k.unadjusted_offset >= unadjusted)
        .copied()
        .unwrap_or_else(|| list[list.len() - 1])
}

struct CarouselStrategy {
    default_keylines: Vec<Keyline>,
    start_steps: Vec<Vec<Keyline>>,
    end_steps: Vec<Vec<Keyline>>,
    start_shift_distance: f32,
    end_shift_distance: f32,
    start_shift_points: Vec<f32>,
    end_shift_points: Vec<f32>,
}

impl CarouselStrategy {
    fn new(default_keylines: Vec<Keyline>, available: f32, spacing: f32) -> Self {
        let start_steps: Vec<Vec<Keyline>> =
            get_start_keyline_steps(&default_keylines, available, spacing)
                .into_iter()
                .filter(|step| !step.is_empty())
                .collect();
        let end_steps: Vec<Vec<Keyline>> =
            get_end_keyline_steps(&default_keylines, available, spacing)
                .into_iter()
                .filter(|step| !step.is_empty())
                .collect();
        let start_shift_distance = if start_steps.is_empty() {
            0.0
        } else {
            (start_steps.last().unwrap()[0].unadjusted_offset - start_steps[0][0].unadjusted_offset)
                .max(0.0)
        };
        let end_shift_distance = if end_steps.is_empty() {
            0.0
        } else {
            (end_steps[0].last().unwrap().unadjusted_offset
                - end_steps.last().unwrap().last().unwrap().unadjusted_offset)
                .max(0.0)
        };
        let start_shift_points =
            get_step_interpolation_points(start_shift_distance, &start_steps, true);
        let end_shift_points = get_step_interpolation_points(end_shift_distance, &end_steps, false);
        Self {
            default_keylines,
            start_steps,
            end_steps,
            start_shift_distance,
            end_shift_distance,
            start_shift_points,
            end_shift_points,
        }
    }

    fn keyline_list_for_scroll_offset(
        &self,
        scroll_offset: f32,
        max_scroll_offset: f32,
    ) -> Vec<Keyline> {
        if self.default_keylines.is_empty() {
            return Vec::new();
        }
        let positive = scroll_offset.max(0.0);
        let start_shift_offset = self.start_shift_distance;
        let end_shift_offset = (max_scroll_offset - self.end_shift_distance).max(0.0);
        if positive >= start_shift_offset && positive <= end_shift_offset {
            return self.default_keylines.clone();
        }

        let mut interpolation = lerp_clamp(1.0, 0.0, 0.0, start_shift_offset, positive);
        let mut shift_points: &[f32] = &self.start_shift_points;
        let mut steps: &[Vec<Keyline>] = &self.start_steps;
        let special_steps: Vec<Vec<Keyline>> = vec![
            self.start_steps.last().cloned().unwrap_or_default(),
            self.end_steps.last().cloned().unwrap_or_default(),
        ];

        if positive > end_shift_offset {
            interpolation = lerp_clamp(0.0, 1.0, end_shift_offset, max_scroll_offset, positive);
            shift_points = &self.end_shift_points;
            steps = &self.end_steps;
            if end_shift_offset < 0.01 && self.start_steps.len() == 2 && self.end_steps.len() == 2 {
                steps = &special_steps;
            }
        }

        if steps.is_empty() || shift_points.len() < steps.len() || steps.len() < 2 {
            return self.default_keylines.clone();
        }

        let mut from_index = 0usize;
        let mut to_index = 0usize;
        let mut stepped = 0.0f32;
        let mut lower = shift_points[0];
        for i in 1..steps.len() {
            let upper = shift_points[i];
            if interpolation <= upper {
                from_index = i - 1;
                to_index = i;
                stepped = lerp_clamp(0.0, 1.0, lower, upper, interpolation);
                break;
            }
            lower = upper;
        }
        lerp_keyline_list(&steps[from_index], &steps[to_index], stepped)
    }
}

#[derive(Clone, Debug)]
pub struct MultiBrowseCarouselConfig {
    pub modifier: Modifier,
    pub preferred_item_width: Dp,
    pub item_spacing: Dp,
    pub min_small_item_width: Dp,
    pub max_small_item_width: Dp,
    /// Corner radius applied to the mask clip of each item (Compose's
    /// `CarouselItemScope.maskClip(shape)` with a rounded shape). Zero keeps
    /// the mask rectangular.
    pub item_shape_radius: Dp,
    /// Snap behavior: animation spec and the distance/velocity thresholds
    /// that decide which item a release targets (Compose
    /// `TargetedFlingBehavior`).
    pub fling_behavior: TargetedFlingBehavior,
    /// Whether dragging scrolls the carousel.
    pub user_scroll_enabled: bool,
    /// Space around the carousel content (Compose `contentPadding`).
    pub content_padding: PaddingValues,
    /// Mask shape applied inside the mask rect (Compose
    /// `CarouselItemScope.maskClip(shape)`).
    pub item_mask_shape: Option<Shape>,
    /// Extra translation per unit of distance from the focal point, giving a
    /// depth lag while scrolling (Compose's parallax carousel effect).
    pub parallax: f32,
}

/// How a released carousel drag picks its target item.
#[derive(Clone)]
pub struct TargetedFlingBehavior {
    /// Spec used to animate to the target.
    pub snap_spec: AnimationSpec,
    /// Release speed above which a drag moves a whole item even before
    /// passing the midpoint, in px/s.
    pub velocity_threshold: Dp,
}

impl std::fmt::Debug for TargetedFlingBehavior {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TargetedFlingBehavior")
            .field("snap_spec", &"…")
            .field("velocity_threshold", &self.velocity_threshold)
            .finish()
    }
}

impl Default for TargetedFlingBehavior {
    fn default() -> Self {
        Self {
            snap_spec: AnimationSpec::spring_gentle(),
            velocity_threshold: Dp(125.0),
        }
    }
}

impl Default for MultiBrowseCarouselConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            preferred_item_width: Dp(174.0),
            item_spacing: Dp::ZERO,
            min_small_item_width: Dp(40.0),
            max_small_item_width: Dp(56.0),
            item_shape_radius: Dp::ZERO,
            fling_behavior: TargetedFlingBehavior::default(),
            user_scroll_enabled: true,
            content_padding: PaddingValues::default(),
            item_mask_shape: None,
            parallax: 0.0,
        }
    }
}

/// Hoisted position of a carousel (Compose `CarouselState`): item count and
/// spacing plus the underlying scroll offset, with item-level helpers.
pub struct CarouselState {
    scroll: Rc<HorizontalScrollState>,
    item_count: Cell<usize>,
    item_spacing: Cell<f32>,
    item_extent: Cell<f32>,
    target: Cell<usize>,
}

impl CarouselState {
    pub fn new(item_count: usize, item_spacing: Dp) -> Self {
        Self {
            scroll: Rc::new(HorizontalScrollState::new()),
            item_count: Cell::new(item_count),
            item_spacing: Cell::new(item_spacing.0),
            item_extent: Cell::new(0.0),
            target: Cell::new(0),
        }
    }

    pub fn scroll_state(&self) -> Rc<HorizontalScrollState> {
        self.scroll.clone()
    }

    pub fn item_count(&self) -> usize {
        self.item_count.get()
    }

    pub fn set_item_count(&self, count: usize) {
        self.item_count.set(count);
    }

    pub fn item_spacing(&self) -> Dp {
        Dp(self.item_spacing.get())
    }

    /// Main-axis extent of one item, kept current by the carousel layout.
    pub fn item_extent(&self) -> Dp {
        Dp(self.item_extent.get())
    }

    pub fn set_item_extent(&self, extent: Dp) {
        self.item_extent.set(extent.0);
    }

    fn stride_px(&self) -> f32 {
        (self.item_extent.get() + self.item_spacing.get()).max(1e-6)
    }

    /// Item closest to the current scroll position.
    pub fn current_item(&self) -> usize {
        (self.scroll.get() / self.stride_px()).round().max(0.0) as usize
    }

    /// Item the last [`scroll_to_item`](Self::scroll_to_item) asked for.
    pub fn target_item(&self) -> usize {
        self.target.get()
    }

    /// Fractional distance past [`current_item`](Self::current_item), in
    /// `-0.5..=0.5`.
    pub fn current_page_offset_fraction(&self) -> f32 {
        let pages = self.scroll.get() / self.stride_px();
        pages - pages.round()
    }

    pub fn scroll_to_item(&self, item: usize) {
        self.target.set(item);
        self.scroll.set_offset(item as f32 * self.stride_px());
    }
}

/// [`HorizontalMultiBrowseCarousel`] driven by a hoisted [`CarouselState`].
pub fn HorizontalMultiBrowseCarouselWithState<T, F>(
    state: Rc<CarouselState>,
    items: Vec<T>,
    item_builder: F,
    config: MultiBrowseCarouselConfig,
) -> View
where
    T: Clone + 'static,
    F: Fn(T, usize) -> View + 'static,
{
    HorizontalMultiBrowseCarousel(items, state.scroll_state(), item_builder, config)
}

/// Horizontal carousel whose focal item is centered with smaller items
/// peeking on both sides (Compose `HorizontalCenteredHeroCarousel`).
pub fn HorizontalCenteredHeroCarousel<T, F>(
    items: Vec<T>,
    state: Rc<HorizontalScrollState>,
    item_builder: F,
    mut config: MultiBrowseCarouselConfig,
) -> View
where
    T: Clone + 'static,
    F: Fn(T, usize) -> View + 'static,
{
    config.parallax = if config.parallax == 0.0 {
        0.25
    } else {
        config.parallax
    };
    HorizontalMultiBrowseCarousel(items, state, item_builder, config)
}

pub fn HorizontalMultiBrowseCarousel<T, F>(
    items: Vec<T>,
    state: Rc<HorizontalScrollState>,
    item_builder: F,
    config: MultiBrowseCarouselConfig,
) -> View
where
    T: Clone + 'static,
    F: Fn(T, usize) -> View + 'static,
{
    let count = items.len();
    let instance_id = remember(unique_component_id);
    let viewport_w = remember_mutable_with_key(format!("mcarousel_vw_{}", *instance_id), || 0.0f32);
    let spacing_dp = config.item_spacing.0;
    let direction = ScrollAxis::Horizontal.sign(false);
    let preferred_dp = config.preferred_item_width.0;
    let available_dp = (Px(*viewport_w.get()).to_dp().0
        - config.content_padding.left.0
        - config.content_padding.right.0)
        .max(0.0);
    let scroll_offset = Px(state.get()).to_dp().0;

    let default_keylines = if available_dp > 0.0 {
        multi_browse_keyline_list(
            available_dp,
            preferred_dp,
            spacing_dp,
            count,
            config.min_small_item_width.0,
            config.max_small_item_width.0,
            10.0,
        )
    } else {
        Vec::new()
    };
    let strategy = if default_keylines.is_empty() {
        None
    } else {
        Some(CarouselStrategy::new(
            default_keylines.clone(),
            available_dp,
            spacing_dp,
        ))
    };
    let large_dp = match &strategy {
        Some(s) => {
            let focal = kl_first_focal_index(&s.default_keylines).max(0) as usize;
            if s.default_keylines.is_empty() {
                preferred_dp.max(1.0)
            } else {
                s.default_keylines[focal].size.max(1.0)
            }
        }
        None => preferred_dp.max(1.0),
    };
    let unit_dp = large_dp + spacing_dp;
    let max_scroll_dp = if count == 0 {
        0.0
    } else {
        (count as f32 * large_dp + (count - 1) as f32 * spacing_dp - available_dp).max(0.0)
    };
    let keylines: Option<Vec<Keyline>> = strategy
        .as_ref()
        .map(|s| s.keyline_list_for_scroll_offset(scroll_offset, max_scroll_dp));
    let current_page = if unit_dp > 0.0 && count > 0 {
        ((scroll_offset / unit_dp).round() as i32).clamp(0, count as i32 - 1) as usize
    } else {
        0
    };

    let snap_anim: Rc<RefCell<Option<AnimatedValue<f32>>>> =
        remember_with_key(format!("carousel_snap_anim_{}", *instance_id), || {
            RefCell::new(None)
        });
    let drag_last = remember_with_key(format!("mcarousel_last_{}", *instance_id), || {
        Cell::new(None::<(f32, Instant)>)
    });
    let drag_vel = remember_with_key(format!("mcarousel_vel_{}", *instance_id), || {
        Cell::new(0.0f32)
    });
    let drag_first = remember_with_key(format!("mcarousel_first_{}", *instance_id), || {
        Cell::new(None::<(f32, Instant)>)
    });
    let on_down = {
        let last = drag_last.clone();
        let vel = drag_vel.clone();
        let first = drag_first.clone();
        let anim = snap_anim.clone();
        move |e: PointerEvent| {
            *anim.borrow_mut() = None;
            let start = (e.position.x, repose_core::animation::now());
            last.set(Some(start));
            first.set(Some(start));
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
        let id = *instance_id;
        let mut boundaries: Vec<f32> = (0..count)
            .map(|i| Dp(i as f32 * unit_dp).to_px().0)
            .take_while(|&x| x < Dp(max_scroll_dp).to_px().0)
            .collect();
        boundaries.push(Dp(max_scroll_dp).to_px().0);
        let snap_spec = config.fling_behavior.snap_spec.clone();
        move |e: PointerEvent| {
            track_velocity(&drag_last, &drag_vel, e.position.x);
            if boundaries.is_empty() || unit_dp <= 0.0 {
                return;
            }
            let current = state.get();
            let offset_velocity =
                -direction * average_velocity(&drag_first, drag_vel.get(), e.position.x);
            let target = snap_target_index(
                current,
                &boundaries,
                offset_velocity,
                config.fling_behavior.velocity_threshold.to_px().0,
            );
            start_horizontal_snap(
                state.clone(),
                snap_anim.clone(),
                id,
                boundaries[target],
                offset_velocity,
                snap_spec.clone(),
            );
        }
    };
    let on_cancel = {
        let anim = snap_anim.clone();
        move |_e: PointerEvent| {
            *anim.borrow_mut() = None;
        }
    };

    let total_dp = if count == 0 {
        0.0
    } else {
        config.content_padding.left.0
            + config.content_padding.right.0
            + count as f32 * large_dp
            + (count - 1) as f32 * spacing_dp
    };
    let children: Vec<View> = items
        .into_iter()
        .enumerate()
        .map(|(i, item)| {
            let start = if direction < 0.0 {
                config.content_padding.right
            } else {
                config.content_padding.left
            };
            let unadjusted_left = start.0 + i as f32 * unit_dp;
            // The keylines live in unpadded content space, so the center must
            // not include content padding (only the placement does).
            let unadjusted_center = i as f32 * unit_dp + large_dp / 2.0 - scroll_offset;
            let mut translation = 0.0f32;
            let mut mask_size = large_dp;
            if let Some(klist) = &keylines {
                if !klist.is_empty() {
                    let before = keyline_before(klist, unadjusted_center);
                    let after = keyline_after(klist, unadjusted_center);
                    let progress = if before == after {
                        1.0
                    } else {
                        let total = after.unadjusted_offset - before.unadjusted_offset;
                        if total == 0.0 {
                            1.0
                        } else {
                            (unadjusted_center - before.unadjusted_offset) / total
                        }
                    };
                    let interp = lerp_keyline(&before, &after, progress);
                    translation = interp.offset - unadjusted_center;
                    if before == after && interp.size > 0.0 {
                        translation += (unadjusted_center - interp.unadjusted_offset) / interp.size;
                    }
                    mask_size = interp.size;
                }
            }
            // Parallax shifts the content inside its mask, not the mask
            // itself, so the item appears to slide under its window.
            let parallax_offset = if config.parallax.abs() > 1e-6 {
                (unadjusted_center - available_dp * 0.5) * config.parallax
            } else {
                0.0
            };
            let mask_left = large_dp / 2.0 - mask_size / 2.0;
            let mask_right = large_dp / 2.0 + mask_size / 2.0;
            let distance = (i as i32 - current_page as i32).abs() as f32;
            let mut item_modifier = Modifier::new()
                .absolute()
                .offset_left(if direction < 0.0 {
                    Dp(total_dp - large_dp - unadjusted_left - translation)
                } else {
                    Dp(unadjusted_left + translation)
                })
                .offset_top(Dp::ZERO)
                .width(Dp(large_dp))
                .fill_max_height()
                .z_index(1.0 / (1.0 + distance));
            if keylines.is_some() {
                let shape_radius = config.item_shape_radius;
                item_modifier = if shape_radius.0 > 0.0 {
                    item_modifier.clip_rect_radii(
                        Dp(mask_left),
                        Dp::ZERO,
                        Dp(mask_right),
                        Dp(100000.0),
                        [shape_radius; 4],
                        ClipOp::Intersect,
                    )
                } else {
                    item_modifier.clip_rect(
                        Dp(mask_left),
                        Dp::ZERO,
                        Dp(mask_right),
                        Dp(100000.0),
                        ClipOp::Intersect,
                    )
                };
            }
            let mut item_content = Box(Modifier::new()
                .fill_max_size()
                .translate(direction * Dp(parallax_offset).to_px().0, 0.0))
            .child(item_builder(item, i));
            if let Some(shape) = config.item_mask_shape.clone() {
                item_content = Box(Modifier::new()
                    .absolute()
                    .inset(Some(Dp(mask_left)), Some(Dp::ZERO), None, Some(Dp::ZERO))
                    .width(Dp((mask_right - mask_left).max(0.0)))
                    .clip(shape))
                .child(item_content);
            }
            repose_ui::Box(item_modifier).child(item_content)
        })
        .collect();
    let content = repose_ui::Box(Modifier::new().width(Dp(total_dp)).fill_max_height())
        .with_children(children);
    let user_scroll_enabled = config.user_scroll_enabled;
    let mut scroller = repose_ui::scroll::HorizontalScrollArea(
        Modifier::new().fill_max_size(),
        state.clone(),
        content,
    );
    if !user_scroll_enabled {
        if let Some(ScrollBinding::Horizontal(binding)) = &mut scroller.modifier.scroll {
            binding.on_scroll = None;
            binding.on_scroll_with_source = None;
        }
        scroller.modifier.nested_scroll_connection = None;
    }
    let mut root = config.modifier;
    let on_size = root.on_size_changed.take();
    root = root.on_size_changed({
        let viewport_w = viewport_w.clone();
        move |size| {
            if let Some(callback) = &on_size {
                callback(size);
            }
            if size.x.is_finite() {
                viewport_w.set_neq(size.x);
            }
        }
    });
    if user_scroll_enabled {
        root = root
            .on_pointer_down(on_down)
            .on_pointer_move(on_move)
            .on_pointer_up(on_up)
            .on_pointer_cancel(on_cancel);
    }
    Box(root)
        .child(scroller)
        .semantics(Semantics::new(Role::Carousel).with_collection(1, count))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_browse_keylines_match_compose_arrangement() {
        let keylines = multi_browse_keyline_list(360.0, 174.0, 0.0, 20, 40.0, 56.0, 10.0);
        let sizes: Vec<f32> = keylines.iter().map(|k| k.size).collect();
        assert_eq!(sizes, vec![10.0, 174.0, 130.0, 56.0, 10.0]);
        assert!(keylines[1].is_pivot);
        assert!(keylines[1].is_focal);
        assert_eq!(keylines[1].offset, 87.0);
        assert_eq!(keylines[2].offset, 239.0);
        assert_eq!(keylines[2].unadjusted_offset, 261.0);
        assert_eq!(keylines[3].offset, 332.0);
    }
}
