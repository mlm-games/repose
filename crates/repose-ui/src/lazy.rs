use crate::ViewExt;
use crate::anim::animate_f32_from;
use crate::lazy_states::*;
use repose_core::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Number of disposed items whose keyed scopes stay alive for reuse, matching
/// Compose's `MaxItemsToRetainForReuse`. Keeps the retained memory bounded.
const ITEM_RETAIN_BUFFER: usize = 7;

fn item_scope_key(state_id: usize, key: u64) -> String {
    format!("lazy_{:x}_item_{}", state_id, key)
}

fn reverse_delta(value: f32, reverse: bool) -> f32 {
    if reverse { -value } else { value }
}

fn scoped_item_with_key<F>(full_key: String, item_key: u64, revision: u64, build: F) -> View
where
    F: FnOnce() -> View,
{
    if !repose_core::scope_cache::should_run(&full_key, revision) {
        let mut scheduler = repose_core::runtime::Scheduler::new();
        return repose_core::scope_cache::get_cached(&full_key, &mut scheduler);
    }
    repose_core::scope_cache::clear_scope_deps(&full_key);
    let previous = repose_core::runtime::COMPOSER.with(|composer| composer.borrow().cursor);
    let mut view = repose_core::scope_cache::with_scope_key(&full_key, build);
    let next = repose_core::runtime::COMPOSER.with(|composer| composer.borrow().cursor);
    view.scope_key = Some(full_key.clone());
    view.modifier.key = Some(item_key);
    view.modifier.repaint_boundary = true;
    let slot_delta = next - previous;
    repose_core::scope_cache::set_cache(&full_key, revision, view.clone(), slot_delta);
    view
}

fn scoped_item<F>(key: u64, state_id: usize, revision: u64, build: F) -> View
where
    F: FnOnce() -> View,
{
    scoped_item_with_key(item_scope_key(state_id, key), key, revision, build)
}

/// Offset that visually keeps an item at its previous screen position while
/// its layout slot moves. Mirrors Compose's `LazyItemScope.animateItem()`.
///
/// `screen_top` is the item's top relative to the viewport, so scroll anchoring
/// that cancels a layout shift also cancels the animation (no double move).
/// The offset is animated back to zero with the existing animation driver.
fn item_placement_offset(
    positions: &RefCell<HashMap<u64, f32>>,
    animation_id: u64,
    key: u64,
    screen_top: f32,
    spec: AnimationSpec,
) -> f32 {
    let shift = {
        let mut map = positions.borrow_mut();
        let previous = map.insert(key, screen_top);
        previous.map_or(0.0, |previous| previous - screen_top)
    };
    let anim_key = format!("_lz_item_place:{animation_id}:{key}");
    let anim = remember_with_key(&anim_key, || {
        Rc::new(RefCell::new(AnimatedValue::new(0.0, spec)))
    });
    animation_driver::touch(&anim_key);
    let registered = animation_driver::is_registered(&anim_key);
    let mut value = anim.borrow_mut();
    if shift.abs() > 0.5 {
        value.snap_to(shift);
        value.set_spec(spec);
        value.set_target(0.0);
        request_frame();
    }
    if !registered {
        let driver_anim = anim.clone();
        animation_driver::register(
            anim_key.clone(),
            Rc::new(RefCell::new(move || driver_anim.borrow_mut().update())),
        );
    }
    *value.get()
}

struct ExitingItem<T> {
    key: u64,
    item: T,
    data_index: usize,
    version: u64,
    top_px: f32,
    height_px: f32,
}

struct AnimState<T> {
    prev_keys: std::collections::HashSet<u64>,
    item_cache: HashMap<u64, (T, usize, f32, f32)>,
    exiting: Vec<ExitingItem<T>>,
    next_exit_version: u64,
}

fn lazy_column<T, F, K, H>(
    items: &[T],
    item_height: H,
    get_key: K,
    item_builder: F,
    config: LazyColumnConfig,
    measured: bool,
) -> View
where
    T: Clone + 'static,
    F: Fn(T, usize) -> View + 'static,
    K: Fn(&T) -> u64 + 'static,
    H: ItemHeight<T>,
{
    let LazyColumnConfig {
        modifier,
        state,
        animate_spec,
        animate_item,
        content_padding,
        reverse_layout,
        user_scroll_enabled,
        show_scrollbar,
        spacing,
        sticky_keys,
        content_type: _,
        horizontal_alignment,
    } = config;
    let item_justify = horizontal_alignment.to_justify_content();
    state.measured_layout.set(measured);
    state.core.set_scroll_axis(ScrollAxis::Vertical);

    let item_height_at = |item: &T| item_height.get(item).max(if measured { 0.0 } else { 1.0 });
    let src_len = items.len();
    let data_idx_of = |visual_i: usize| {
        if reverse_layout {
            src_len.saturating_sub(1).saturating_sub(visual_i)
        } else {
            visual_i
        }
    };
    let item_at = |visual_i: usize| items.get(data_idx_of(visual_i));

    let current_keys: Vec<u64> = (0..src_len)
        .map(|visual_i| get_key(item_at(visual_i).expect("visual index is in range")))
        .collect();
    let mut current_key_set: std::collections::HashSet<u64> =
        current_keys.iter().copied().collect();
    if current_key_set.len() != items.len() {
        let mut seen = std::collections::HashSet::with_capacity(items.len());
        for key in &current_keys {
            if !seen.insert(*key) {
                panic!("Duplicate key {key} detected in LazyColumn. Keys must be unique.");
            }
        }
    }

    let padding_top_px = content_padding.top.to_px().0;
    let padding_bottom_px = content_padding.bottom.to_px().0;
    let spacing_px = spacing.to_px().0;
    let uniform_height_dp = item_height.uniform_height().map(|height| height.max(1.0));
    let uniform_height_px = uniform_height_dp.map(|height| Dp(height).to_px().0);
    state.set_reverse_layout(reverse_layout, padding_bottom_px);
    state.set_content_padding(padding_top_px);
    state.set_item_count(items.len());
    state.set_item_metrics(spacing_px, uniform_height_px.unwrap_or(0.0));
    let stride_px = uniform_height_px.map(|h| h + spacing_px);
    let geometry = uniform_height_dp.is_none().then(|| {
        let heights_px: Vec<f32> = (0..src_len)
            .map(|visual_i| {
                let item = item_at(visual_i).expect("visual index is in range");
                let h = Dp(item_height_at(item)).to_px().0;
                if visual_i + 1 < src_len {
                    h + spacing_px
                } else {
                    h
                }
            })
            .collect();
        state.geometry(&current_keys, &heights_px)
    });
    let items_total_px = geometry
        .as_ref()
        .map(|geometry| geometry.total())
        .unwrap_or_else(|| {
            uniform_height_px
                .map(|height| {
                    height * items.len() as f32 + spacing_px * items.len().saturating_sub(1) as f32
                })
                .unwrap_or(0.0)
        });
    let content_height_px = items_total_px + padding_top_px + padding_bottom_px;
    let viewport_height_px = state.core.axis.viewport.get();
    let max_offset_px = (content_height_px - viewport_height_px).max(0.0);

    let item_top_px = |index: usize| -> f32 {
        if let Some(geometry) = geometry.as_ref() {
            padding_top_px + geometry.top(index)
        } else {
            let height = uniform_height_px.unwrap_or(1.0);
            padding_top_px + height * index as f32 + spacing_px * index as f32
        }
    };
    if let Some((anchor_key, inner_px)) = state.core.anchor() {
        if let Some(index) = current_keys.iter().position(|&key| key == anchor_key) {
            let anchored_paint = item_top_px(index) + inner_px;
            let offset = if reverse_layout {
                max_offset_px - anchored_paint
            } else {
                anchored_paint
            };
            state.core.set_offset_anchored(offset, content_height_px);
        }
    }

    let scroll_offset_px = if reverse_layout {
        max_offset_px - state.core.axis.paint_offset()
    } else {
        state.core.axis.paint_offset()
    };
    let padded_visible_start = scroll_offset_px - padding_top_px;
    let padded_visible_end = (scroll_offset_px + viewport_height_px) - padding_top_px;
    let (first_visible, last_visible) = if let Some(geometry) = geometry.as_ref() {
        (
            geometry.first_visible(padded_visible_start),
            geometry.end_visible(padded_visible_end),
        )
    } else if let Some(stride) = stride_px {
        let first = if padded_visible_start <= 0.0 {
            0
        } else {
            (padded_visible_start / stride).floor() as usize
        };
        let last = if padded_visible_end <= 0.0 {
            0
        } else {
            (padded_visible_end / stride).ceil() as usize
        };
        (first.min(items.len()), last.min(items.len()))
    } else {
        (0, 0)
    };
    state.set_visible_range(first_visible, last_visible);

    if reverse_layout && state.core.axis.offset.get() <= f32::EPSILON {
        state.core.clear_anchor();
    } else if let Some(&key) = current_keys.get(first_visible) {
        let anchor_offset = if measured {
            scroll_offset_px - reverse_delta(state.core.axis.overscroll_offset(), reverse_layout)
        } else {
            scroll_offset_px
        };
        state
            .core
            .set_anchor(key, anchor_offset - item_top_px(first_visible));
    }

    let buffer = ITEM_RETAIN_BUFFER;
    let first_with_buffer = first_visible.saturating_sub(buffer);
    let last_with_buffer = last_visible.saturating_add(buffer).min(items.len());

    let mut combined_children: Vec<View> = Vec::new();
    let mut exit_views: Vec<View> = Vec::new();
    let mut exit_extent_px = 0.0_f32;
    let state_id = Rc::as_ptr(&state) as usize;
    let current_geometry = |index: usize| -> (f32, f32) {
        if let Some(geometry) = geometry.as_ref() {
            let trailing_spacing = if measured && index + 1 < src_len {
                spacing_px
            } else {
                0.0
            };
            (
                padding_top_px + geometry.top(index),
                geometry.height(index) - trailing_spacing,
            )
        } else {
            let height = uniform_height_px.unwrap_or(1.0);
            let stride = stride_px.unwrap_or(height);
            (padding_top_px + stride * index as f32, height)
        }
    };
    let first_item = if viewport_height_px > 0.0 && !items.is_empty() {
        if reverse_layout {
            let content_end = viewport_height_px - padding_bottom_px;
            let mut found = None;
            for data in 0..src_len {
                let vis = src_len - 1 - data;
                let (top, h) = current_geometry(vis);
                let screen_top = top - scroll_offset_px;
                if screen_top < content_end {
                    found = Some((data, (screen_top + h - content_end).max(0.0)));
                    break;
                }
            }
            found
        } else {
            let mut found = None;
            for i in 0..src_len {
                let (top, h) = current_geometry(i);
                let screen_top = top - scroll_offset_px;
                if screen_top + h > padding_top_px {
                    found = Some((i, (padding_top_px - screen_top).max(0.0)));
                    break;
                }
            }
            found
        }
    } else {
        None
    };
    state.set_first_visible_item(first_item);

    let sticky_active: Option<usize> = if sticky_keys.is_empty() || items.is_empty() {
        None
    } else {
        let mut active = None;
        for i in 0..(first_visible + 1).min(items.len()) {
            if sticky_keys.contains(&current_keys[i]) && current_geometry(i).0 <= scroll_offset_px {
                active = Some(i);
            }
        }
        active
    };
    let mut entering = std::collections::HashSet::new();
    let animation_id = state_id as u64;
    let animation_spec = animate_spec;

    let placement_positions = animate_item.map(|_| {
        remember_with_key(format!("_lz_item_places:{animation_id}"), || {
            RefCell::new(HashMap::<u64, f32>::new())
        })
    });

    let animation_slot = animation_spec.map(|_| {
        remember(|| {
            RefCell::new(AnimState::<T> {
                prev_keys: std::collections::HashSet::new(),
                item_cache: HashMap::new(),
                exiting: Vec::new(),
                next_exit_version: 1,
            })
        })
    });
    if let (Some(state_slot), Some(spec)) = (&animation_slot, animation_spec) {
        let mut animation = state_slot.borrow_mut();
        let had_prev = !animation.prev_keys.is_empty();
        for visual_i in 0..src_len {
            let key = current_keys[visual_i];
            let item = item_at(visual_i).expect("visual index is in range");
            let (top_px, height_px) = current_geometry(visual_i);
            animation.item_cache.insert(
                key,
                (item.clone(), data_idx_of(visual_i), top_px, height_px),
            );
        }
        if had_prev {
            entering.extend(
                current_keys
                    .iter()
                    .filter(|key| !animation.prev_keys.contains(key))
                    .copied(),
            );
            let previous_keys: Vec<u64> = animation
                .prev_keys
                .iter()
                .filter(|key| !current_key_set.contains(key))
                .copied()
                .collect();
            for key in previous_keys {
                let Some((item, data_index, top_px, height_px)) =
                    animation.item_cache.get(&key).cloned()
                else {
                    continue;
                };
                let version = animation.next_exit_version;
                animation.next_exit_version = animation.next_exit_version.wrapping_add(1);
                animation.exiting.push(ExitingItem {
                    key,
                    item,
                    data_index,
                    version,
                    top_px,
                    height_px,
                });
            }
        }

        let mut still_exiting = Vec::new();
        for exit in animation.exiting.drain(..) {
            if current_key_set.contains(&exit.key) {
                continue;
            }
            let alpha = animate_f32_from(
                format!("_lz_x:{animation_id}:{}:v{}", exit.key, exit.version),
                1.0,
                0.0,
                spec,
            );
            if alpha <= 0.005 {
                continue;
            }
            exit_extent_px = exit_extent_px.max(exit.top_px + exit.height_px);
            let visible = exit.top_px + exit.height_px > scroll_offset_px
                && exit.top_px < scroll_offset_px + viewport_height_px;
            if visible {
                let revision = if uniform_height_dp.is_some() {
                    state.cache_revision_for_uniform(
                        exit.key,
                        &exit.item as *const T as usize,
                        exit.height_px,
                        0,
                    )
                } else {
                    state.cache_revision_for_with(
                        exit.key,
                        &exit.item as *const T as usize,
                        exit.height_px,
                        0,
                    )
                };
                let top = Px(exit.top_px).to_dp().0.max(0.0);
                let height = Px(exit.height_px).to_dp().0.max(0.0);
                let exiting_item = &exit.item;
                let data_index = exit.data_index;
                let item_builder_ref = &item_builder;
                let item_view = scoped_item_with_key(
                    item_scope_key(state_id, exit.key),
                    exit.key,
                    revision,
                    move || {
                        crate::Box(
                            Modifier::new()
                                .fill_max_width()
                                .height(Dp(height))
                                .justify_content(item_justify),
                        )
                        .child(item_builder_ref(exiting_item.clone(), data_index))
                    },
                );
                exit_views.push(
                    crate::Box(
                        Modifier::new()
                            .absolute()
                            .inset(Some(Dp::ZERO), Some(Dp(top)), None, None)
                            .fill_max_width()
                            .height(Dp(height))
                            .alpha(alpha),
                    )
                    .child(item_view),
                );
            }
            still_exiting.push(exit);
        }
        animation.exiting = still_exiting;
        let active_exit_keys: std::collections::HashSet<u64> =
            animation.exiting.iter().map(|exit| exit.key).collect();
        animation
            .item_cache
            .retain(|key, _| current_key_set.contains(key) || active_exit_keys.contains(key));
        animation.prev_keys = std::mem::take(&mut current_key_set);
    }

    let top_padding_dp = Px(padding_top_px).to_dp().0.max(0.0);
    if top_padding_dp > 0.0 {
        combined_children.push(crate::Box(
            Modifier::new().fill_max_width().height(Dp(top_padding_dp)),
        ));
    }
    if first_with_buffer > 0 {
        let top_spacer_px = current_geometry(first_with_buffer).0 - padding_top_px;
        if top_spacer_px > 0.0 {
            combined_children.push(crate::Box(
                Modifier::new()
                    .fill_max_width()
                    .height(Dp(Px(top_spacer_px).to_dp().0.max(0.0))),
            ));
        }
    }
    for visual_index in first_with_buffer..last_with_buffer {
        let Some(item) = item_at(visual_index) else {
            continue;
        };
        let key = current_keys[visual_index];
        let height_dp = uniform_height_dp.unwrap_or_else(|| item_height_at(item));
        let data_index = data_idx_of(visual_index);
        let placement_offset_px = match (&placement_positions, animate_item) {
            (Some(positions), Some(spec)) => {
                let screen_top = current_geometry(visual_index).0 - scroll_offset_px;
                item_placement_offset(positions, animation_id, key, screen_top, spec)
            }
            _ => 0.0,
        };
        let is_entering = entering.contains(&key);
        let alpha = if is_entering {
            animation_spec.map_or(1.0, |spec| {
                animate_f32_from(format!("_lz_n:{animation_id}:{key}"), 0.0, 1.0, spec)
            })
        } else {
            1.0
        };
        let variation = is_entering.then_some(alpha.to_bits() as u64).unwrap_or(0)
            ^ (placement_offset_px.to_bits() as u64);
        let placement_offset_dp = if animate_item.is_some() {
            Dp(Px(placement_offset_px).to_dp().0)
        } else {
            Dp::ZERO
        };
        let revision = if uniform_height_dp.is_some() {
            state.cache_revision_for_uniform(
                key,
                item as *const T as usize,
                Dp(height_dp).to_px().0,
                variation,
            )
        } else {
            state.cache_revision_for_with(
                key,
                item as *const T as usize,
                Dp(height_dp).to_px().0,
                variation,
            )
        };
        let item_builder_ref = &item_builder;
        if visual_index > first_with_buffer && spacing_px > 0.0 {
            combined_children.push(crate::Box(
                Modifier::new()
                    .fill_max_width()
                    .height(Dp(Px(spacing_px).to_dp().0.max(0.0))),
            ));
        }
        if Some(visual_index) == sticky_active {
            combined_children.push(crate::Box(
                Modifier::new().fill_max_width().height(Dp(height_dp)),
            ));
            continue;
        }
        if measured {
            // The measured height is pinned so the column's flow stacking lands
            // on the same offsets the scroll geometry computed. Without it a
            // row whose real height differs from the measured one shifts every
            // row below it.
            combined_children.push(
                crate::Box(
                    measured_item_modifier()
                        .justify_content(item_justify)
                        .key(key)
                        .alpha(alpha)
                        .height(Dp(height_dp))
                        .absolute_offset(Dp::ZERO, placement_offset_dp),
                )
                .child(item_builder(item.clone(), data_index)),
            );
        } else if is_entering {
            combined_children.push(scoped_item_with_key(
                item_scope_key(state_id, key),
                key,
                revision,
                move || {
                    crate::Box(
                        Modifier::new()
                            .fill_max_width()
                            .height(Dp(height_dp))
                            .justify_content(item_justify)
                            .alpha(alpha)
                            .absolute_offset(Dp::ZERO, placement_offset_dp),
                    )
                    .child(item_builder_ref(item.clone(), data_index))
                },
            ));
        } else {
            combined_children.push(scoped_item_with_key(
                item_scope_key(state_id, key),
                key,
                revision,
                move || {
                    crate::Box(
                        Modifier::new()
                            .fill_max_width()
                            .height(Dp(height_dp))
                            .absolute_offset(Dp::ZERO, placement_offset_dp),
                    )
                    .child(item_builder_ref(item.clone(), data_index))
                },
            ));
        }
    }
    let total_items_height_px = items_total_px;
    let bottom_start_px = if last_with_buffer >= items.len() {
        total_items_height_px
    } else {
        (current_geometry(last_with_buffer).0 - padding_top_px - spacing_px).max(0.0)
    };
    let remaining_px = (total_items_height_px - bottom_start_px).max(0.0);
    if remaining_px > 0.0 {
        combined_children.push(crate::Box(
            Modifier::new()
                .fill_max_width()
                .height(Dp(Px(remaining_px).to_dp().0.max(0.0))),
        ));
    }
    let bottom_padding_dp = Px(padding_bottom_px).to_dp().0.max(0.0);
    if bottom_padding_dp > 0.0 {
        combined_children.push(crate::Box(
            Modifier::new()
                .fill_max_width()
                .height(Dp(bottom_padding_dp)),
        ));
    }
    let extra_exit_px = (exit_extent_px - content_height_px).max(0.0);
    if extra_exit_px > 0.0 {
        combined_children.push(crate::Box(
            Modifier::new()
                .fill_max_width()
                .height(Dp(Px(extra_exit_px).to_dp().0.max(0.0))),
        ));
    }

    let mut content_modifier = if reverse_layout {
        Modifier::new()
            .min_height(Px(viewport_height_px).to_dp())
            .justify_content(JustifyContent::FLEX_END)
    } else {
        Modifier::new()
    };
    if measured {
        content_modifier = content_modifier.padding_values(PaddingValues {
            left: content_padding.left,
            right: content_padding.right,
            ..Default::default()
        });
    }
    let content = crate::View::new(0, ViewKind::Column)
        .modifier(content_modifier)
        .with_children(combined_children);
    let content = if exit_views.is_empty() {
        content
    } else {
        crate::View::new(0, ViewKind::ZStack)
            .modifier(Modifier::new().fill_max_width())
            .child(content)
            .with_children(exit_views)
    };

    // Reverse layout flips input deltas once into axis space. Pinned by
    // tests/reverse_scroll_direction.rs; do not change by intuition.
    let on_scroll = {
        let st = state.clone();
        Rc::new(move |d: repose_core::Vec2| -> repose_core::Vec2 {
            let d = run_pre_scroll(&st.core.parent_connection, d);
            let ch = st.core.axis.content.get();
            let ch = if ch > 0.0 { ch } else { content_height_px };
            let leftover_y_px = reverse_delta(
                st.scroll_immediate(reverse_delta(d.y, reverse_layout), ch),
                reverse_layout,
            );
            let result = repose_core::Vec2 {
                x: d.x,
                y: leftover_y_px,
            };
            let consumed = repose_core::Vec2 {
                x: d.x - result.x,
                y: d.y - result.y,
            };
            let after_parent = run_post_scroll(
                &st.core.parent_connection,
                consumed,
                result,
                NestedScrollSource::UserInput,
            );
            repose_core::Vec2 {
                x: after_parent.x,
                y: st.apply_overscroll(reverse_delta(after_parent.y, reverse_layout), ch),
            }
        })
    };

    let set_viewport = {
        let st = state.clone();
        Rc::new(move |h_px: f32| {
            let h = h_px.max(0.0);
            if (st.core.axis.viewport.get() - h).abs() > 0.5 {
                st.core.axis.viewport.set(h);
                repose_core::request_frame();
            }
        })
    };

    let get_scroll = {
        let st = state.clone();
        Rc::new(move || -> f32 {
            let paint = st.core.axis.paint_offset();
            if reverse_layout {
                let max = (st.core.axis.content.get() - st.core.axis.viewport.get()).max(0.0);
                max - paint
            } else {
                paint
            }
        })
    };

    let set_scroll = {
        let st = state.clone();
        Rc::new(move |off_px: f32| {
            st.core.clear_anchor();
            let ch = st.core.axis.content.get();
            let ch = if ch > 0.0 { ch } else { content_height_px };
            let off = if reverse_layout {
                (ch - st.core.axis.viewport.get()).max(0.0) - off_px
            } else {
                off_px
            };
            st.set_offset(off, ch);
        })
    };

    let measured_h_px = {
        let st = state.clone();
        Rc::new(move |h_px: f32| {
            if (st.core.axis.content.get() - h_px).abs() > 0.5 {
                st.core.axis.content.set(h_px);
                st.set_offset(st.core.axis.offset.get(), h_px);
                repose_core::request_frame();
            }
        })
    };

    let tick_scroll = {
        let st = state.clone();
        Rc::new(move || {
            let ch = st.core.axis.content.get();
            let ch = if ch > 0.0 { ch } else { content_height_px };
            st.tick(ch);
        })
    };

    let on_scroll: Option<Rc<dyn Fn(Vec2) -> Vec2>> = if user_scroll_enabled {
        Some(on_scroll)
    } else {
        None
    };
    let tick_scroll: Option<Rc<dyn Fn()>> = if user_scroll_enabled {
        Some(tick_scroll)
    } else {
        None
    };

    let set_nested_scroll_parent = {
        let st = state.clone();
        Rc::new(move |conn| st.set_nested_scroll_parent(conn))
    };
    let binding = ScrollAxisBinding {
        on_scroll,
        on_scroll_with_source: None,
        set_viewport_main: (!measured).then_some(set_viewport as Rc<dyn Fn(f32)>),
        get_viewport_main: Some({
            let st = state.clone();
            Rc::new(move || st.core.axis.viewport.get())
        }),
        set_content_main: (!measured).then_some(measured_h_px as Rc<dyn Fn(f32)>),
        get_offset_main: Some(get_scroll),
        set_offset_main: Some(set_scroll),
        reversed: false,
        show_scrollbar,
        tick: tick_scroll,
        set_nested_scroll_parent: Some(set_nested_scroll_parent),
    };
    let sticky_pinned = sticky_active.and_then(|vi| {
        let data_index = data_idx_of(vi);
        let item = items.get(data_index)?.clone();
        let key = current_keys[vi];
        let height_dp = uniform_height_dp.unwrap_or_else(|| item_height_at(&item));
        let revision = if uniform_height_dp.is_some() {
            state.cache_revision_for_uniform(
                key,
                &item as *const T as usize,
                Dp(height_dp).to_px().0,
                0,
            )
        } else {
            state.cache_revision_for_with(
                key,
                &item as *const T as usize,
                Dp(height_dp).to_px().0,
                0,
            )
        };
        let sticky_view = if measured {
            crate::Box(
                measured_item_modifier()
                    .justify_content(item_justify)
                    .key(key),
            )
            .child(item_builder(item, data_index))
        } else {
            scoped_item_with_key(item_scope_key(state_id, key), key, revision, move || {
                crate::Box(
                    Modifier::new()
                        .fill_max_width()
                        .height(Dp(height_dp))
                        .justify_content(item_justify),
                )
                .child(item_builder(item, data_index))
            })
        };
        let pinned_top_px = (vi + 1..src_len)
            .find(|&j| sticky_keys.contains(&current_keys[j]))
            .map(|j| {
                let next_screen_top = current_geometry(j).0 - scroll_offset_px;
                (next_screen_top - Dp(height_dp).to_px().0).min(0.0)
            })
            .unwrap_or(0.0);
        let pinned_top = Dp(Px(pinned_top_px).to_dp().0);
        let pinned = Modifier::new().absolute().height(Dp(height_dp));
        let pinned = if measured {
            pinned.inset(
                Some(content_padding.left),
                Some(pinned_top),
                Some(content_padding.right),
                None,
            )
        } else {
            pinned
                .inset(None, Some(pinned_top), None, None)
                .fill_max_width()
        };
        Some(crate::Box(pinned).child(sticky_view))
    });
    match sticky_pinned {
        Some(pinned) => {
            let scroll_view = repose_core::View::new(0, repose_core::ViewKind::Box)
                .modifier(Modifier::new().fill_max_size().vertical_scroll(binding))
                .with_children(vec![content]);
            crate::ZStack(modifier).child(scroll_view).child(pinned)
        }
        None => repose_core::View::new(0, repose_core::ViewKind::Box)
            .modifier(modifier.vertical_scroll(binding))
            .with_children(vec![content]),
    }
}

fn subtree_has_fill_parent(view: &View, axis: ScrollAxis) -> bool {
    if let Some((a, _)) = view.modifier.fill_parent_max_size
        && (a == axis || a == ScrollAxis::Both)
    {
        return true;
    }
    view.children
        .iter()
        .any(|c| subtree_has_fill_parent(c, axis))
}

fn measured_item_modifier() -> Modifier {
    Modifier::new().fill_max_width().flex_shrink(0.0)
}

type DeferredView = MovableContent<std::boxed::Box<dyn FnOnce() -> View>>;

fn deferred_view() -> DeferredView {
    MovableContent::new(|build: std::boxed::Box<dyn FnOnce() -> View>| build())
}

struct LazyColumnCache {
    constraints: (f32, f32, f32),
    heights: HashMap<u64, f32>,
    slots: HashMap<u64, DeferredView>,
    render: DeferredView,
}

#[deprecated(note = "use LazyColumn; MeasuredLazyColumn is a one-release alias")]
#[allow(non_snake_case)]
pub fn MeasuredLazyColumn<T, F, K>(
    items: Vec<T>,
    get_key: K,
    item_builder: F,
    config: LazyColumnConfig,
) -> View
where
    T: Clone + 'static,
    F: Fn(T, usize) -> View + 'static,
    K: Fn(&T) -> u64,
{
    LazyColumn(items, get_key, item_builder, config)
}

/// A virtualized column that measures its items at the actual viewport width.
/// Items receive bounded width and unbounded height. Only the mounted window
/// and its buffer are composed. Offscreen sizes are estimated until measured.
/// Give the column a bounded viewport, for example with `fill_max_size()`.
#[allow(non_snake_case)]
pub fn LazyColumn<T, F, K>(
    items: Vec<T>,
    get_key: K,
    item_builder: F,
    mut config: LazyColumnConfig,
) -> View
where
    T: Clone + 'static,
    F: Fn(T, usize) -> View + 'static,
    K: Fn(&T) -> u64,
{
    config.state.measured_layout.set(true);
    let id = Rc::as_ptr(&config.state) as usize;
    let cache = remember_with_key(format!("measured_column:{id}"), || {
        RefCell::new(LazyColumnCache {
            constraints: (0.0, 0.0, 0.0),
            heights: HashMap::new(),
            slots: HashMap::new(),
            render: deferred_view(),
        })
    });
    let items = Rc::new(
        items
            .into_iter()
            .map(|item| (get_key(&item), item))
            .collect::<Vec<_>>(),
    );
    let keys: Vec<_> = if config.reverse_layout {
        items.iter().rev().map(|(key, _)| *key).collect()
    } else {
        items.iter().map(|(key, _)| *key).collect()
    };
    let key_indices: HashMap<_, _> = keys.iter().enumerate().map(|(i, &key)| (key, i)).collect();
    assert_eq!(
        keys.len(),
        key_indices.len(),
        "Duplicate keys in LazyColumn"
    );
    let locals = locals::capture_local_context();
    let ambient_overlay = crate::overlay::ambient_overlay();
    let item_builder = Rc::new(move |item, index| {
        locals.run(|| {
            if let Some(overlay) = &ambient_overlay {
                crate::overlay::with_ambient_overlay(overlay.clone(), || item_builder(item, index))
            } else {
                item_builder(item, index)
            }
        })
    });
    let mut modifier = std::mem::replace(&mut config.modifier, Modifier::new().fill_max_size());
    modifier.layout_content = Some(Rc::new(move |viewport, measure| {
        let mut cache = cache.borrow_mut();
        let padding = config.content_padding;
        let width =
            (viewport.x - padding.left.to_px().0.max(0.0) - padding.right.to_px().0.max(0.0))
                .max(0.0);
        let constraints = (
            width,
            locals::effective_density_scale(),
            locals::text_scale().0,
        );
        if cache.constraints != constraints {
            cache.constraints = constraints;
            cache.heights.clear();
        }
        cache.heights.retain(|key, _| key_indices.contains_key(key));
        let state = &config.state;
        state.core.axis.viewport.set(viewport.y);
        let reverse = config.reverse_layout;
        let top = config.content_padding.top.to_px().0;
        let bottom = config.content_padding.bottom.to_px().0;
        let spacing = config.spacing.to_px().0;
        let offset = state.core.axis.offset.get();
        let target = state
            .take_measured_scroll_target()
            .filter(|(index, offset)| *index < keys.len() && offset.is_finite())
            .map(|(index, offset)| {
                (
                    if reverse {
                        keys.len() - 1 - index
                    } else {
                        index
                    },
                    offset,
                )
            });
        let pinned_start = offset <= f32::EPSILON;

        let overscroll = state.core.axis.overscroll_offset();
        let mut anchor = state
            .core
            .anchor()
            .and_then(|(key, inner)| Some((*key_indices.get(&key)?, inner)));
        let mut views = HashMap::new();
        let estimate = Dp(80.0).to_px().0;
        loop {
            let heights: Vec<_> = keys
                .iter()
                .enumerate()
                .map(|(i, key)| {
                    cache.heights.get(key).copied().unwrap_or(estimate)
                        + if i + 1 < keys.len() { spacing } else { 0.0 }
                })
                .collect();
            let geometry = state.geometry(&keys, &heights);
            let total = geometry.total() + top + bottom;
            let max = (total - viewport.y).max(0.0);
            let initial = if reverse {
                max - offset.min(max)
            } else {
                offset.min(max)
            };
            if anchor.is_none() && !pinned_start && !keys.is_empty() {
                let i = geometry.first_visible(initial - top).min(keys.len() - 1);
                anchor = Some((i, initial - top - geometry.top(i)));
            }
            let position = if let Some((i, target_offset)) = target {
                if reverse {
                    let trailing_spacing = if i + 1 < keys.len() { spacing } else { 0.0 };
                    top + geometry.top(i + 1) - trailing_spacing + bottom
                        - viewport.y
                        - target_offset
                } else {
                    geometry.top(i) + target_offset
                }
            } else {
                anchor.map_or(initial, |(i, inner)| top + geometry.top(i) + inner)
            }
            .clamp(0.0, max);
            let paint = position + reverse_delta(overscroll, reverse);
            let first = geometry.first_visible(paint - top);
            let end = geometry.end_visible(paint + viewport.y - top);
            let start_buffer = first.saturating_sub(ITEM_RETAIN_BUFFER);
            let end_buffer = end.saturating_add(ITEM_RETAIN_BUFFER).min(keys.len());
            let sticky = (0..(first + 1).min(keys.len()))
                .rev()
                .find(|&i| config.sticky_keys.contains(&keys[i]) && top + geometry.top(i) <= paint);
            let mut measured_any = false;
            for i in (start_buffer..end_buffer)
                .chain(sticky)
                .chain(target.map(|(i, _)| i))
            {
                let key = keys[i];
                if views.contains_key(&key) {
                    continue;
                }
                let index = if reverse { keys.len() - 1 - i } else { i };
                let item = items[index].1.clone();
                let builder = item_builder.clone();
                let view = cache
                    .slots
                    .entry(key)
                    .or_insert_with(deferred_view)
                    .invoke(std::boxed::Box::new(move || builder(item, index)));
                let slot = crate::Box(measured_item_modifier()).child(view.clone());
                let mut height = measure(&slot, width).max(0.0);
                if subtree_has_fill_parent(&slot, ScrollAxis::Vertical) {
                    height = (viewport.y - top - bottom).max(0.0);
                }
                cache.heights.insert(key, height);
                views.insert(key, view);
                measured_any = true;
            }
            if !measured_any {
                state.core.axis.content.set_neq(total);
                state
                    .core
                    .axis
                    .offset
                    .set_neq(if reverse { max - position } else { position });
                // The measured position above is already anchored and clamped.
                state.core.clear_anchor();
                break;
            }
        }
        cache.slots.retain(|key, _| views.contains_key(key));
        let heights = cache.heights.clone();
        // Render the views that were measured rather than rebuilding them: the
        // render and the measurement must agree on the same subtree, and a
        // second build would spend the frame composing every row twice.
        let measured = Rc::new(views);
        let fallback = item_builder.clone();
        let items = items.clone();
        let config = config.clone();
        vec![cache.render.invoke(std::boxed::Box::new(move || {
            lazy_column(
                &items,
                move |(key, _): &(u64, T)| {
                    Px(heights.get(key).copied().unwrap_or(estimate)).to_dp().0
                },
                |(key, _)| *key,
                move |(key, item), index| match measured.get(&key) {
                    Some(view) => view.clone(),
                    None => fallback(item, index),
                },
                config,
                true,
            )
        }))]
    }));
    crate::Box(modifier)
}

/// List without virtualization (for small lists)
#[allow(non_snake_case)]
pub fn SimpleList<T: Clone + 'static>(
    items: Vec<T>,
    modifier: Modifier,
    item_builder: Rc<dyn Fn(T, usize) -> View>,
) -> View {
    let children: Vec<View> = items
        .into_iter()
        .enumerate()
        .map(|(i, item)| item_builder(item, i))
        .collect();

    crate::Column(modifier).with_children(children)
}

/// Virtualized scrolling grid with a fixed number of columns.
///
/// Items are arranged left-to-right, top-to-bottom. Only items visible in the
/// viewport (plus a buffer) are rendered. Each item has the same height (`item_height_dp`).
///
/// Supply row/column gaps via modifier methods on the `modifier` parameter:
/// `.row_gap(v)`, `.column_gap(v)`, or `.gap(v)` to set both.
///
/// # Example
/// ```ignore
/// let state = LazyGridState::new();
/// let state_rc = Rc::new(state);
/// LazyVerticalGrid(
///     3,                          // columns
///     items,                      // Vec<MyItem>
///     120.0,                      // item height in dp
///     state_rc.clone(),
///     Modifier::new().fill_max_size().gap(8.0),
///     |item, index| Card(Modifier::new().fill_max_width(), Text(format!("Item {index}"))),
/// )
/// ```
#[allow(non_snake_case)]
pub fn LazyVerticalGrid<T, F>(
    columns: usize,
    items: Vec<T>,
    item_height_dp: f32,
    item_builder: F,
    config: LazyGridConfig,
) -> View
where
    T: Clone + 'static,
    F: Fn(T, usize) -> View + 'static,
{
    let LazyGridConfig {
        modifier,
        state,
        content_padding,
        reverse_layout,
        user_scroll_enabled,
        show_scrollbar,
    } = config;
    state.core.set_scroll_axis(ScrollAxis::Vertical);

    let columns = columns.max(1);
    let item_h_px = Dp(item_height_dp).to_px().0.max(1.0);
    let total_items = items.len();

    let rg_dp = modifier.row_gap.or(modifier.gap).unwrap_or(Dp::ZERO);
    let row_gap_px = rg_dp.to_px().0.max(0.0);
    let stride_px = item_h_px + row_gap_px;

    let total_rows = total_items.div_ceil(columns);
    let content_height_px = if total_rows == 0 {
        content_padding.top.to_px().0 + content_padding.bottom.to_px().0
    } else {
        total_rows as f32 * item_h_px
            + (total_rows.saturating_sub(1)) as f32 * row_gap_px
            + content_padding.top.to_px().0
            + content_padding.bottom.to_px().0
    };

    let padding_top_px = content_padding.top.to_px().0;
    let viewport_height_px = state.core.axis.viewport.get();
    let scroll_offset_px = if reverse_layout {
        (content_height_px - viewport_height_px).max(0.0) - state.core.axis.paint_offset()
    } else {
        state.core.axis.paint_offset()
    };

    let padded_offset = scroll_offset_px - padding_top_px;
    let buffer_rows = ITEM_RETAIN_BUFFER;
    let first_row = ((padded_offset / stride_px).floor().max(0.0)) as usize;
    let first_row = first_row.saturating_sub(buffer_rows).min(total_rows);
    let last_row = (((padded_offset + viewport_height_px) / stride_px).ceil() as usize
        + buffer_rows)
        .min(total_rows);

    let first_item = (first_row * columns).min(total_items);
    let last_item = (last_row * columns).min(total_items);

    let mut children: Vec<View> = Vec::new();

    if reverse_layout && viewport_height_px > 0.0 && content_height_px < viewport_height_px {
        children.push(crate::Box(
            Modifier::new()
                .fill_max_width()
                .height(Dp(Px(viewport_height_px - content_height_px)
                    .to_dp()
                    .0
                    .max(0.0))),
        ));
    }

    let top_padding_dp = Px(padding_top_px).to_dp().0.max(0.0);
    if top_padding_dp > 0.0 {
        children.push(crate::Box(
            Modifier::new().fill_max_width().height(Dp(top_padding_dp)),
        ));
    }

    if first_row > 0 {
        let top_px = (first_row as f32 * stride_px - row_gap_px).max(0.0);
        children.push(crate::Box(
            Modifier::new()
                .fill_max_width()
                .height(Dp(Px(top_px).to_dp().0.max(0.0))),
        ));
    }

    if first_item < last_item {
        let state_id = Rc::as_ptr(&state) as usize;
        let visible_items: Vec<View> = (first_item..last_item)
            .map(|visual_i| {
                let data_i = if reverse_layout {
                    let row = visual_i / columns;
                    let col = visual_i % columns;
                    (total_rows - 1 - row) * columns + col
                } else {
                    visual_i
                };
                // Keep one child per grid cell even past the item count, or
                // the grid re-flows the remaining items into the hole.
                let Some(item) = items.get(data_i) else {
                    return crate::Box(Modifier::new());
                };
                let revision = state.cache_revision_for_with(
                    data_i as u64,
                    &items[data_i] as *const T as usize,
                    item_h_px,
                    0,
                );
                scoped_item(data_i as u64, state_id, revision, || {
                    item_builder(item.clone(), data_i)
                })
            })
            .collect();

        let rg = modifier.row_gap.or(modifier.gap).unwrap_or(Dp::ZERO);
        let cg = modifier.column_gap.or(modifier.gap).unwrap_or(Dp::ZERO);
        let grid_mod = Modifier::new()
            .grid(columns, rg, cg)
            .fill_max_width()
            .padding_values(PaddingValues {
                left: content_padding.left,
                right: content_padding.right,
                ..Default::default()
            });
        children.push(crate::Column(grid_mod).with_children(visible_items));
    }

    if last_row < total_rows {
        let skipped = (total_rows - last_row) as f32;
        let bottom_px = (skipped * stride_px - row_gap_px).max(0.0);
        children.push(crate::Box(
            Modifier::new()
                .fill_max_width()
                .height(Dp(Px(bottom_px).to_dp().0.max(0.0))),
        ));
    }

    // `content_padding.bottom` is already Dp (the old code double-converted).
    let bottom_padding_dp = content_padding.bottom;
    if bottom_padding_dp.0 > 0.0 {
        children.push(crate::Box(
            Modifier::new().fill_max_width().height(bottom_padding_dp),
        ));
    }

    let on_scroll = {
        let st = state.clone();
        Rc::new(move |d: Vec2| -> Vec2 {
            let d = run_pre_scroll(&st.core.parent_connection, d);
            let ch = st.core.axis.content.get();
            let ch = if ch > 0.0 { ch } else { content_height_px };
            let result = Vec2 {
                x: d.x,
                y: reverse_delta(
                    st.scroll_immediate(reverse_delta(d.y, reverse_layout), ch),
                    reverse_layout,
                ),
            };
            let consumed = d - result;
            let after_parent = run_post_scroll(
                &st.core.parent_connection,
                consumed,
                result,
                NestedScrollSource::UserInput,
            );
            Vec2 {
                x: after_parent.x,
                y: st.apply_overscroll(reverse_delta(after_parent.y, reverse_layout), ch),
            }
        })
    };

    let set_viewport = {
        let st = state.clone();
        Rc::new(move |h: f32| {
            let h = h.max(0.0);
            if (st.core.axis.viewport.get() - h).abs() > 0.5 {
                st.core.axis.viewport.set(h);
                repose_core::request_frame();
            }
        })
    };

    let get_scroll = {
        let st = state.clone();
        Rc::new(move || -> f32 {
            let paint = st.core.axis.paint_offset();
            if reverse_layout {
                let max = (st.core.axis.content.get() - st.core.axis.viewport.get()).max(0.0);
                max - paint
            } else {
                paint
            }
        })
    };

    let set_scroll = {
        let st = state.clone();
        Rc::new(move |off: f32| {
            st.core.clear_anchor();
            let ch = st.core.axis.content.get();
            let ch = if ch > 0.0 { ch } else { content_height_px };
            let off = if reverse_layout {
                (ch - st.core.axis.viewport.get()).max(0.0) - off
            } else {
                off
            };
            st.set_offset(off, ch);
        })
    };

    let measured_h = {
        let st = state.clone();
        Rc::new(move |h: f32| {
            if (st.core.axis.content.get() - h).abs() > 0.5 {
                st.core.axis.content.set(h);
                st.set_offset(st.core.axis.offset.get(), h);
                repose_core::request_frame();
            }
        })
    };

    let tick_scroll = {
        let st = state.clone();
        Rc::new(move || {
            let ch = st.core.axis.content.get();
            let ch = if ch > 0.0 { ch } else { content_height_px };
            st.tick(ch);
        })
    };

    let on_scroll: Option<Rc<dyn Fn(Vec2) -> Vec2>> = if user_scroll_enabled {
        Some(on_scroll)
    } else {
        None
    };
    let tick_scroll: Option<Rc<dyn Fn()>> = if user_scroll_enabled {
        Some(tick_scroll)
    } else {
        None
    };

    let content = crate::Column(Modifier::new().fill_max_width()).with_children(children);

    let set_nested_scroll_parent = {
        let st = state.clone();
        Rc::new(move |conn| st.set_nested_scroll_parent(conn))
    };
    View::new(0, ViewKind::Box)
        .modifier(modifier.vertical_scroll(ScrollAxisBinding {
            on_scroll,
            on_scroll_with_source: None,
            set_viewport_main: Some(set_viewport),
            get_viewport_main: Some({
                let st = state.clone();
                Rc::new(move || st.core.axis.viewport.get())
            }),
            set_content_main: Some(Rc::new(move |h| measured_h(h))),
            get_offset_main: Some(get_scroll),
            set_offset_main: Some(set_scroll),
            reversed: false,
            show_scrollbar,
            tick: tick_scroll,
            set_nested_scroll_parent: Some(set_nested_scroll_parent),
        }))
        .with_children(vec![content])
}

/// Virtualized horizontally-scrolling grid with a fixed number of rows.
///
/// Items are arranged top-to-bottom, left-to-right. Only items visible in the
/// viewport (plus a buffer) are rendered. Each item has the same width (`item_width_dp`).
///
/// # Example
/// ```ignore
/// let state = Rc::new(LazyGridState::new());
/// LazyHorizontalGrid(
///     3,                          // rows
///     items,                      // Vec<MyItem>
///     100.0,                      // item width in dp
///     state,
///     Modifier::new().fill_max_size().gap(8.0),
///     |item, index| Card(Modifier::new().fill_max_height(), Text(format!("Item {index}"))),
/// )
/// ```
#[allow(non_snake_case)]
pub fn LazyHorizontalGrid<T, F>(
    rows: usize,
    items: Vec<T>,
    item_width_dp: f32,
    item_builder: F,
    config: LazyGridConfig,
) -> View
where
    T: Clone + 'static,
    F: Fn(T, usize) -> View + 'static,
{
    let LazyGridConfig {
        modifier,
        state,
        content_padding,
        reverse_layout,
        user_scroll_enabled,
        show_scrollbar,
    } = config;
    state.core.set_scroll_axis(ScrollAxis::Horizontal);

    let rows = rows.max(1);
    let item_w_px = Dp(item_width_dp).to_px().0.max(1.0);
    let total_items = items.len();

    let cg_dp = modifier.column_gap.or(modifier.gap).unwrap_or(Dp::ZERO);
    let col_gap_px = cg_dp.to_px().0.max(0.0);
    let stride_px = item_w_px + col_gap_px;

    let total_cols = total_items.div_ceil(rows);
    let content_width_px = if total_cols == 0 {
        content_padding.left.to_px().0 + content_padding.right.to_px().0
    } else {
        total_cols as f32 * item_w_px
            + (total_cols.saturating_sub(1)) as f32 * col_gap_px
            + content_padding.left.to_px().0
            + content_padding.right.to_px().0
    };

    let padding_left_px = content_padding.left.to_px().0;
    let viewport_width_px = state.core.axis.viewport.get();
    let max_offset_px = (content_width_px - viewport_width_px).max(0.0);
    let scroll_offset_px = if reverse_layout {
        max_offset_px - state.core.axis.paint_offset()
    } else {
        state.core.axis.paint_offset()
    };

    let padded_offset = scroll_offset_px - padding_left_px;
    let buffer_cols = ITEM_RETAIN_BUFFER;
    let first_col = ((padded_offset / stride_px).floor().max(0.0)) as usize;
    let first_col = first_col.saturating_sub(buffer_cols).min(total_cols);
    let last_col = (((padded_offset + viewport_width_px) / stride_px).ceil() as usize
        + buffer_cols)
        .min(total_cols);

    let first_item = (first_col * rows).min(total_items);
    let last_item = (last_col * rows).min(total_items);

    let mut children: Vec<View> = Vec::new();

    if reverse_layout && viewport_width_px > 0.0 && content_width_px < viewport_width_px {
        children.push(crate::Box(Modifier::new().fill_max_height().width(Dp(
            Px(viewport_width_px - content_width_px).to_dp().0.max(0.0),
        ))));
    }

    let left_padding_dp = Px(padding_left_px).to_dp().0.max(0.0);
    if left_padding_dp > 0.0 {
        children.push(crate::Box(
            Modifier::new().fill_max_height().width(Dp(left_padding_dp)),
        ));
    }

    if first_col > 0 {
        let left_px = (first_col as f32 * stride_px - col_gap_px).max(0.0);
        children.push(crate::Box(
            Modifier::new()
                .fill_max_height()
                .width(Dp(Px(left_px).to_dp().0.max(0.0))),
        ));
    }

    if first_item < last_item {
        let visible_count = last_item - first_item;
        let total_chunks = visible_count.div_ceil(rows);
        let state_id = Rc::as_ptr(&state) as usize;
        let state = &state;
        let chunked: Vec<Vec<View>> = (0..total_chunks)
            .map(|ci| {
                let start = first_item + ci * rows;
                let end = (start + rows).min(last_item);
                (start..end)
                    .filter_map(|visual_i| {
                        let data_i = if reverse_layout {
                            let visual_col = first_col + ci;
                            (total_cols - 1 - visual_col) * rows + (visual_i - start)
                        } else {
                            visual_i
                        };
                        let item = items.get(data_i)?;
                        let revision = state.cache_revision_for_with(
                            data_i as u64,
                            &items[data_i] as *const T as usize,
                            item_w_px,
                            0,
                        );
                        Some(scoped_item(data_i as u64, state_id, revision, || {
                            item_builder(item.clone(), data_i)
                        }))
                    })
                    .collect()
            })
            .collect();
        let col_mod = Modifier::new()
            .fill_max_height()
            .width(Dp(item_width_dp))
            .padding_values(PaddingValues {
                top: content_padding.top,
                bottom: content_padding.bottom,
                ..Default::default()
            });
        let rg = modifier.row_gap.or(modifier.gap).unwrap_or(Dp::ZERO);
        let cols: Vec<View> = chunked
            .into_iter()
            .map(|col_items| {
                let items: Vec<View> = col_items
                    .into_iter()
                    .map(|item| {
                        crate::Box(Modifier::new().flex_grow(1.0).flex_basis(Dp::ZERO)).child(item)
                    })
                    .collect();
                crate::Column(col_mod.clone().align_items(AlignItems::STRETCH).row_gap(rg))
                    .with_children(items)
            })
            .collect();
        let cg = modifier.column_gap.or(modifier.gap).unwrap_or(Dp::ZERO);
        children
            .push(crate::Row(Modifier::new().column_gap(cg).fill_max_height()).with_children(cols));
    }

    if last_col < total_cols {
        let skipped = (total_cols - last_col) as f32;
        let right_px = (skipped * stride_px - col_gap_px).max(0.0);
        children.push(crate::Box(
            Modifier::new()
                .fill_max_height()
                .width(Dp(Px(right_px).to_dp().0.max(0.0))),
        ));
    }

    // `content_padding.right` is already Dp (the old code double-converted).
    let right_padding_dp = content_padding.right;
    if right_padding_dp.0 > 0.0 {
        children.push(crate::Box(
            Modifier::new().fill_max_height().width(right_padding_dp),
        ));
    }

    let on_scroll = {
        let st = state.clone();
        Rc::new(move |d: Vec2| -> Vec2 {
            let d = run_pre_scroll(&st.core.parent_connection, d);
            let cw = st.core.axis.content.get();
            let cw = if cw > 0.0 { cw } else { content_width_px };
            let result = Vec2 {
                x: reverse_delta(
                    st.scroll_immediate(reverse_delta(d.x, reverse_layout), cw),
                    reverse_layout,
                ),
                y: d.y,
            };
            let consumed = d - result;
            let after_parent = run_post_scroll(
                &st.core.parent_connection,
                consumed,
                result,
                NestedScrollSource::UserInput,
            );
            Vec2 {
                x: st.apply_overscroll(reverse_delta(after_parent.x, reverse_layout), cw),
                y: after_parent.y,
            }
        })
    };

    let set_viewport_w = {
        let st = state.clone();
        Rc::new(move |w_px: f32| {
            let w = w_px.max(0.0);
            if (st.core.axis.viewport.get() - w).abs() > 0.5 {
                st.core.axis.viewport.set(w);
                repose_core::request_frame();
            }
        })
    };

    let set_content_w = {
        let st = state.clone();
        Rc::new(move |w: f32| {
            if (st.core.axis.content.get() - w).abs() > 0.5 {
                st.core.axis.content.set(w);
                st.set_offset(st.core.axis.offset.get(), w);
                repose_core::request_frame();
            }
        })
    };

    let get_scroll = {
        let st = state.clone();
        Rc::new(move || -> f32 {
            let paint = st.core.axis.paint_offset();
            if reverse_layout {
                let max = (st.core.axis.content.get() - st.core.axis.viewport.get()).max(0.0);
                max - paint
            } else {
                paint
            }
        })
    };

    let set_scroll = {
        let st = state.clone();
        Rc::new(move |x: f32| {
            st.core.clear_anchor();
            let cw = st.core.axis.content.get();
            let cw = if cw > 0.0 { cw } else { content_width_px };
            let off = if reverse_layout {
                (cw - st.core.axis.viewport.get()).max(0.0) - x
            } else {
                x
            };
            st.set_offset(off, cw);
        })
    };

    let tick_scroll = {
        let st = state.clone();
        Rc::new(move || {
            let cw = st.core.axis.content.get();
            let cw = if cw > 0.0 { cw } else { content_width_px };
            st.tick(cw);
        })
    };

    let on_scroll: Option<Rc<dyn Fn(Vec2) -> Vec2>> = if user_scroll_enabled {
        Some(on_scroll)
    } else {
        None
    };
    let tick_scroll: Option<Rc<dyn Fn()>> = if user_scroll_enabled {
        Some(tick_scroll)
    } else {
        None
    };

    let content =
        crate::Row(Modifier::new().flex_shrink(0.0).fill_max_height()).with_children(children);

    let set_nested_scroll_parent = {
        let st = state.clone();
        Rc::new(move |conn| st.set_nested_scroll_parent(conn))
    };
    View::new(0, ViewKind::Box)
        .modifier(modifier.horizontal_scroll(ScrollAxisBinding {
            on_scroll,
            on_scroll_with_source: None,
            set_viewport_main: Some(set_viewport_w),
            get_viewport_main: Some({
                let st = state.clone();
                Rc::new(move || st.core.axis.viewport.get())
            }),
            set_content_main: Some(set_content_w),
            get_offset_main: Some(get_scroll),
            set_offset_main: Some(set_scroll),
            reversed: false,
            show_scrollbar,
            tick: tick_scroll,
            set_nested_scroll_parent: Some(set_nested_scroll_parent),
        }))
        .with_children(vec![content])
}

/// Virtualized horizontal list - only renders visible items.
///
/// Items are arranged left-to-right. Only items within the viewport
/// (plus a buffer) are rendered. Each item has the same width (`item_width_dp`).
///
/// # Example
/// ```ignore
/// let state = Rc::new(LazyRowState::new());
/// LazyRow(
///     items,                  // Vec<MyItem>
///     100.0,                  // item width in dp
///     state,
///     Modifier::new().fill_max_width().height(120.0),
///     |item, index| Text(format!("Item {index}")),
/// )
/// ```
#[allow(non_snake_case)]
pub fn LazyRow<T, F>(
    items: Vec<T>,
    item_width_dp: f32,
    item_builder: F,
    config: LazyRowConfig,
) -> View
where
    T: Clone + 'static,
    F: Fn(T, usize) -> View + 'static,
{
    let item_builder = Rc::new(item_builder);
    let LazyRowConfig {
        modifier,
        state,
        animate_item,
        content_padding,
        reverse_layout,
        user_scroll_enabled,
        show_scrollbar,
        spacing,
        sticky_keys,
        content_type: _,
    } = config;
    state.core.set_scroll_axis(ScrollAxis::Horizontal);

    let items = items;
    let src_len = items.len();
    let to_data_idx = |visual_i: usize| {
        if reverse_layout {
            src_len.saturating_sub(1).saturating_sub(visual_i)
        } else {
            visual_i
        }
    };

    let padding_left_px = content_padding.left.to_px().0;
    let padding_right_px = content_padding.right.to_px().0;
    let item_w_px = Dp(item_width_dp).to_px().0.max(1.0);
    let spacing_px = spacing.to_px().0;
    let stride_px = item_w_px + spacing_px;
    let items_width_px =
        items.len() as f32 * item_w_px + spacing_px * items.len().saturating_sub(1) as f32;
    let content_width_px = items_width_px + padding_left_px + padding_right_px;
    state.set_content_padding(padding_left_px);
    state.set_item_metrics(spacing_px, item_w_px);
    state.set_item_count(items.len());

    let viewport_width_px = state.core.axis.viewport.get();
    let max_offset_px = (content_width_px - viewport_width_px).max(0.0);
    let left_at = |i: usize| padding_left_px + i as f32 * stride_px;
    if let Some((anchor_key, inner_px)) = state.core.anchor() {
        let index = if reverse_layout {
            src_len
                .checked_sub(1)
                .and_then(|last| last.checked_sub(anchor_key as usize))
        } else {
            Some(anchor_key as usize)
        };
        if let Some(index) = index
            && index < src_len
            && to_data_idx(index) as u64 == anchor_key
        {
            let anchored_paint = left_at(index) + inner_px;
            let offset = if reverse_layout {
                max_offset_px - anchored_paint
            } else {
                anchored_paint
            };
            state.core.set_offset_anchored(offset, content_width_px);
        }
    }
    let scroll_offset_px = if reverse_layout {
        max_offset_px - state.core.axis.paint_offset()
    } else {
        state.core.axis.paint_offset()
    };

    let padded_offset = scroll_offset_px - padding_left_px;
    let first_visible = if padded_offset <= 0.0 {
        0
    } else {
        (padded_offset / stride_px).floor().max(0.0) as usize
    };
    let last_visible = ((padded_offset + viewport_width_px) / stride_px).ceil() as usize + 2;
    state.set_visible_range(first_visible, last_visible.min(src_len));
    if first_visible < src_len {
        state.core.set_anchor(
            to_data_idx(first_visible) as u64,
            scroll_offset_px - left_at(first_visible),
        );
    }

    let buffer = ITEM_RETAIN_BUFFER;
    let first_with_buffer = first_visible.saturating_sub(buffer);

    let mut children = Vec::new();

    if reverse_layout && viewport_width_px > 0.0 && content_width_px < viewport_width_px {
        children.push(crate::Box(Modifier::new().fill_max_height().width(Dp(
            Px(viewport_width_px - content_width_px).to_dp().0.max(0.0),
        ))));
    }

    let left_padding_dp = Px(padding_left_px).to_dp().0.max(0.0);
    if left_padding_dp > 0.0 {
        children.push(crate::Box(
            Modifier::new().fill_max_height().width(Dp(left_padding_dp)),
        ));
    }

    if first_with_buffer > 0 {
        children.push(crate::Box(
            Modifier::new().fill_max_height().width(Dp(Px(
                left_at(first_with_buffer) - padding_left_px
            )
            .to_dp()
            .0
            .max(0.0))),
        ));
    }

    let sticky_active: Option<usize> = if sticky_keys.is_empty() || src_len == 0 {
        None
    } else {
        let mut active = None;
        for i in 0..(first_visible + 1).min(src_len) {
            if sticky_keys.contains(&(to_data_idx(i) as u64)) && left_at(i) <= scroll_offset_px {
                active = Some(i);
            }
        }
        active
    };
    let state_id = Rc::as_ptr(&state) as usize;
    let animation_id = state_id as u64;
    let placement_positions = animate_item.map(|_| {
        remember_with_key(format!("_lz_row_places:{animation_id}"), || {
            RefCell::new(HashMap::<u64, f32>::new())
        })
    });
    for i in first_with_buffer..last_visible {
        if i >= src_len {
            continue;
        }
        if i > first_with_buffer && spacing_px > 0.0 {
            children.push(crate::Box(
                Modifier::new()
                    .fill_max_height()
                    .width(Dp(Px(spacing_px).to_dp().0.max(0.0))),
            ));
        }
        let data_i = to_data_idx(i);
        if Some(i) == sticky_active {
            children.push(crate::Box(
                Modifier::new().fill_max_height().width(Dp(item_width_dp)),
            ));
            continue;
        }
        if let Some(item) = items.get(data_i) {
            let key = data_i as u64;
            let placement_offset_px = match (&placement_positions, animate_item) {
                (Some(positions), Some(spec)) => {
                    let screen_left = left_at(i) - scroll_offset_px;
                    item_placement_offset(positions, animation_id, key, screen_left, spec)
                }
                _ => 0.0,
            };
            let variation = placement_offset_px.to_bits() as u64;
            let revision = state.cache_revision_for_with(
                key,
                &items[data_i] as *const T as usize,
                item_w_px,
                variation,
            );
            if animate_item.is_some() {
                let offset_dp = Dp(Px(placement_offset_px).to_dp().0);
                let loop_builder = item_builder.clone();
                children.push(scoped_item_with_key(
                    item_scope_key(state_id, key),
                    key,
                    revision,
                    move || {
                        crate::Box(
                            Modifier::new()
                                .fill_max_height()
                                .width(Dp(item_width_dp))
                                .absolute_offset(offset_dp, Dp::ZERO),
                        )
                        .child(loop_builder(item.clone(), data_i))
                    },
                ));
            } else {
                children.push(scoped_item_with_key(
                    item_scope_key(state_id, key),
                    key,
                    revision,
                    || item_builder(item.clone(), data_i),
                ));
            }
        }
    }

    if last_visible < items.len() {
        let bottom_start = (left_at(last_visible) - padding_left_px - spacing_px).max(0.0);
        let remaining_px = (items_width_px - bottom_start).max(0.0);
        children.push(crate::Box(
            Modifier::new()
                .fill_max_height()
                .width(Dp(Px(remaining_px).to_dp().0.max(0.0))),
        ));
    }

    let right_padding_dp = Px(padding_right_px).to_dp().0.max(0.0);
    if right_padding_dp > 0.0 {
        children.push(crate::Box(
            Modifier::new()
                .fill_max_height()
                .width(Dp(right_padding_dp)),
        ));
    }

    let on_scroll = {
        let st = state.clone();
        Rc::new(move |d: Vec2| -> Vec2 {
            let d = run_pre_scroll(&st.core.parent_connection, d);
            let cw = st.core.axis.content.get();
            let cw = if cw > 0.0 { cw } else { content_width_px };
            let result = Vec2 {
                x: reverse_delta(
                    st.scroll_immediate(reverse_delta(d.x, reverse_layout), cw),
                    reverse_layout,
                ),
                y: d.y,
            };
            let consumed = d - result;
            let after_parent = run_post_scroll(
                &st.core.parent_connection,
                consumed,
                result,
                NestedScrollSource::UserInput,
            );
            Vec2 {
                x: st.apply_overscroll(reverse_delta(after_parent.x, reverse_layout), cw),
                y: after_parent.y,
            }
        })
    };

    let set_viewport_w = {
        let st = state.clone();
        Rc::new(move |w_px: f32| {
            let w = w_px.max(0.0);
            if (st.core.axis.viewport.get() - w).abs() > 0.5 {
                st.core.axis.viewport.set(w);
                repose_core::request_frame();
            }
        })
    };

    let set_content_w = {
        let st = state.clone();
        Rc::new(move |w: f32| {
            if (st.core.axis.content.get() - w).abs() > 0.5 {
                st.core.axis.content.set(w);
                st.set_offset(st.core.axis.offset.get(), w);
                repose_core::request_frame();
            }
        })
    };

    let get_scroll = {
        let st = state.clone();
        Rc::new(move || -> f32 {
            let paint = st.core.axis.paint_offset();
            if reverse_layout {
                let max = (st.core.axis.content.get() - st.core.axis.viewport.get()).max(0.0);
                max - paint
            } else {
                paint
            }
        })
    };

    let set_scroll = {
        let st = state.clone();
        Rc::new(move |x: f32| {
            st.core.clear_anchor();
            let cw = st.core.axis.content.get();
            let cw = if cw > 0.0 { cw } else { content_width_px };
            let off = if reverse_layout {
                (cw - st.core.axis.viewport.get()).max(0.0) - x
            } else {
                x
            };
            st.set_offset(off, cw);
        })
    };

    let tick_scroll = {
        let st = state.clone();
        Rc::new(move || {
            let cw = st.core.axis.content.get();
            let cw = if cw > 0.0 { cw } else { content_width_px };
            st.tick(cw);
        })
    };

    let on_scroll: Option<Rc<dyn Fn(Vec2) -> Vec2>> = if user_scroll_enabled {
        Some(on_scroll)
    } else {
        None
    };
    let tick_scroll: Option<Rc<dyn Fn()>> = if user_scroll_enabled {
        Some(tick_scroll)
    } else {
        None
    };

    let content = crate::Row(
        Modifier::new()
            .flex_shrink(0.0)
            .fill_max_height()
            .padding_values(PaddingValues {
                top: content_padding.top,
                bottom: content_padding.bottom,
                ..Default::default()
            }),
    )
    .with_children(children);

    let set_nested_scroll_parent = {
        let st = state.clone();
        Rc::new(move |conn| st.set_nested_scroll_parent(conn))
    };
    let binding = ScrollAxisBinding {
        on_scroll,
        on_scroll_with_source: None,
        set_viewport_main: Some(set_viewport_w),
        get_viewport_main: Some({
            let st = state.clone();
            Rc::new(move || st.core.axis.viewport.get())
        }),
        set_content_main: Some(set_content_w),
        get_offset_main: Some(get_scroll),
        set_offset_main: Some(set_scroll),
        reversed: false,
        show_scrollbar,
        tick: tick_scroll,
        set_nested_scroll_parent: Some(set_nested_scroll_parent),
    };
    let sticky_pinned = sticky_active.and_then(|vi| {
        let data_i = to_data_idx(vi);
        let item = items.get(data_i)?.clone();
        let revision =
            state.cache_revision_for_with(data_i as u64, &item as *const T as usize, item_w_px, 0);
        let sticky_builder = item_builder.clone();
        let sticky_view = scoped_item_with_key(
            item_scope_key(state_id, data_i as u64),
            data_i as u64,
            revision,
            move || sticky_builder(item, data_i),
        );
        Some(
            crate::Box(
                Modifier::new()
                    .absolute()
                    .inset(Some(Dp::ZERO), None, None, None)
                    .fill_max_height()
                    .width(Dp(item_width_dp)),
            )
            .child(sticky_view),
        )
    });
    match sticky_pinned {
        Some(pinned) => {
            let scroll_view = View::new(0, ViewKind::Box)
                .modifier(Modifier::new().fill_max_size().horizontal_scroll(binding))
                .with_children(vec![content]);
            crate::ZStack(modifier).child(scroll_view).child(pinned)
        }
        None => View::new(0, ViewKind::Box)
            .modifier(modifier.horizontal_scroll(binding))
            .with_children(vec![content]),
    }
}

#[derive(Clone, Copy)]
struct StaggeredPlacement {
    y_px: f32,
    h_px: f32,
}

struct StaggeredLayout {
    placements: Vec<StaggeredPlacement>,
    by_column: Vec<Vec<(usize, StaggeredPlacement)>>,
    content_height_px: f32,
}

fn compute_staggered_placements(
    heights_px: &[f32],
    columns: usize,
    gap_px: f32,
) -> StaggeredLayout {
    let mut placements = Vec::with_capacity(heights_px.len());
    let mut by_column = (0..columns).map(|_| Vec::new()).collect::<Vec<_>>();
    let mut col_heights = vec![0.0_f32; columns];
    let mut content_height_px = 0.0_f32;
    for (i, h) in heights_px.iter().enumerate() {
        let col = col_heights
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(idx, _)| idx)
            .unwrap_or(i % columns);
        let y = col_heights[col];
        let placement = StaggeredPlacement { y_px: y, h_px: *h };
        placements.push(placement);
        by_column[col].push((i, placement));
        content_height_px = content_height_px.max(y + *h);
        col_heights[col] = y + *h + gap_px;
    }
    StaggeredLayout {
        placements,
        by_column,
        content_height_px,
    }
}

/// Virtualized staggered grid (Pinterest-style).
///
/// Items are arranged in a fixed number of columns. Each item can have a
/// different height. Items are placed in the column with the least accumulated
/// height, creating a staggered visual effect.
///
/// Only items visible in the viewport (plus a buffer) are rendered.
///
/// # Example
/// ```ignore
/// let state = Rc::new(LazyVerticalStaggeredGridState::new());
/// LazyVerticalStaggeredGrid(
///     2,                          // columns
///     items,                      // Vec<MyItem>
///     |item: &MyItem| item.height_dp,  // per-item height
///     state,
///     Modifier::new().fill_max_size().gap(8.0),
///     |item: &MyItem, index: usize| { /* ... */ },
/// )
/// ```
#[allow(non_snake_case)]
pub fn LazyVerticalStaggeredGrid<T, F, K>(
    columns: usize,
    items: Vec<T>,
    item_height_dp: K,
    item_builder: F,
    config: LazyVerticalStaggeredGridConfig,
) -> View
where
    T: Clone + 'static,
    F: Fn(T, usize) -> View + 'static,
    K: Fn(&T) -> f32 + 'static,
{
    let LazyVerticalStaggeredGridConfig {
        modifier,
        state,
        content_padding,
        reverse_layout,
        user_scroll_enabled,
        show_scrollbar,
    } = config;
    state.core.set_scroll_axis(ScrollAxis::Vertical);

    let columns = columns.max(1);
    let gap_dp = modifier.row_gap.or(modifier.gap).unwrap_or(Dp::ZERO);
    // Lanes are laid out across the other axis, so they use the cross gap.
    let lane_gap_dp = modifier.column_gap.or(modifier.gap).unwrap_or(Dp::ZERO);
    let gap_px = gap_dp.to_px().0;

    let items = items;
    let src_len = items.len();
    let data_idx_of = |visual_i: usize| {
        if reverse_layout {
            src_len.saturating_sub(1).saturating_sub(visual_i)
        } else {
            visual_i
        }
    };
    let item_at = |visual_i: usize| items.get(data_idx_of(visual_i));

    let heights_px: Vec<f32> = (0..src_len)
        .map(|visual_i| {
            let item = item_at(visual_i).expect("visual index is in range");
            Dp(item_height_dp(item).max(1.0)).to_px().0
        })
        .collect();
    let staggered = compute_staggered_placements(&heights_px, columns, gap_px);
    let placements = &staggered.placements;

    let total_content_height_px = staggered.content_height_px
        + content_padding.top.to_px().0
        + content_padding.bottom.to_px().0;

    let padding_top_px = content_padding.top.to_px().0;
    let viewport_height_px = state.core.axis.viewport.get();
    let max_offset_px = (total_content_height_px - viewport_height_px).max(0.0);
    let scroll_offset_px = if reverse_layout {
        max_offset_px - state.core.axis.paint_offset()
    } else {
        state.core.axis.paint_offset()
    };

    let buffer = ITEM_RETAIN_BUFFER;
    let mut first_visible = usize::MAX;
    let mut last_visible = 0usize;
    let mut any_visible = false;

    for (i, p) in placements.iter().enumerate() {
        let item_top = p.y_px + padding_top_px;
        let item_bot = p.y_px + p.h_px + padding_top_px;
        if item_bot > scroll_offset_px && item_top < scroll_offset_px + viewport_height_px {
            any_visible = true;
            if i < first_visible {
                first_visible = i;
            }
            if i > last_visible {
                last_visible = i;
            }
        }
    }

    let (first_idx, last_idx) = if !any_visible || items.is_empty() {
        (0, 0)
    } else {
        (
            first_visible.saturating_sub(buffer),
            (last_visible + buffer).min(items.len()),
        )
    };

    let state_id = Rc::as_ptr(&state) as usize;
    let mut col_children: Vec<Vec<View>> = (0..columns).map(|_| Vec::new()).collect();

    let top_padding_dp = Px(padding_top_px).to_dp().0.max(0.0);
    if top_padding_dp > 0.0 {
        for col_child in col_children.iter_mut() {
            col_child.push(crate::Box(
                Modifier::new().fill_max_width().height(Dp(top_padding_dp)),
            ));
        }
    }

    for (col, col_child) in col_children.iter_mut().enumerate() {
        let mut prev_y = padding_top_px;
        for &(i, p) in &staggered.by_column[col] {
            if i < first_idx || i >= last_idx {
                continue;
            }
            let spacer_y = (p.y_px + padding_top_px) - prev_y;
            if spacer_y > 0.0 {
                col_child.push(crate::Box(
                    Modifier::new()
                        .fill_max_width()
                        .height(Dp(Px(spacer_y).to_dp().0.max(0.0))),
                ));
            }
            if let Some(item) = item_at(i) {
                let h_dp = Px(p.h_px).to_dp().0.max(1.0);
                let vis_top = p.y_px + padding_top_px;
                let vis_bot = vis_top + p.h_px;
                let in_view =
                    vis_bot > scroll_offset_px && vis_top < scroll_offset_px + viewport_height_px;
                let alpha: f32 = if in_view { 1.0 } else { 0.0 };
                let data_i = data_idx_of(i);
                let revision = state.cache_revision_for_with(
                    data_i as u64,
                    item as *const T as usize,
                    p.h_px,
                    alpha.to_bits() as u64,
                );
                col_child.push(scoped_item(data_i as u64, state_id, revision, || {
                    crate::Box(
                        Modifier::new()
                            .fill_max_width()
                            .height(Dp(h_dp))
                            .alpha(alpha),
                    )
                    .child(item_builder(item.clone(), data_i))
                }));
            }
            prev_y = p.y_px + p.h_px + padding_top_px;
        }
        let pad_bottom_px = content_padding.bottom.to_px().0;
        let remaining = total_content_height_px - pad_bottom_px - prev_y;
        if remaining > 0.0 {
            col_child.push(crate::Box(
                Modifier::new()
                    .fill_max_width()
                    .height(Dp(Px(remaining).to_dp().0.max(0.0))),
            ));
        }
    }

    // `content_padding.bottom` is already Dp (the old code double-converted).
    let bottom_padding_dp = content_padding.bottom;
    if bottom_padding_dp.0 > 0.0 {
        for col_child in col_children.iter_mut() {
            col_child.push(crate::Box(
                Modifier::new().fill_max_width().height(bottom_padding_dp),
            ));
        }
    }

    let col_views: Vec<View> = col_children
        .into_iter()
        .map(|children| {
            crate::Column(Modifier::new().flex_grow(1.0).flex_basis(Dp::ZERO))
                .with_children(children)
        })
        .collect();

    let on_scroll = {
        let st = state.clone();
        Rc::new(move |d: Vec2| -> Vec2 {
            let d = run_pre_scroll(&st.core.parent_connection, d);
            let ch = st.core.axis.content.get().max(st.core.axis.viewport.get());
            let result = Vec2 {
                x: d.x,
                y: reverse_delta(
                    st.scroll_immediate(reverse_delta(d.y, reverse_layout), ch),
                    reverse_layout,
                ),
            };
            let consumed = d - result;
            let after_parent = run_post_scroll(
                &st.core.parent_connection,
                consumed,
                result,
                NestedScrollSource::UserInput,
            );
            Vec2 {
                x: after_parent.x,
                y: st.apply_overscroll(reverse_delta(after_parent.y, reverse_layout), ch),
            }
        })
    };

    let set_viewport = {
        let st = state.clone();
        Rc::new(move |h_px: f32| {
            let h = h_px.max(0.0);
            if (st.core.axis.viewport.get() - h).abs() > 0.5 {
                st.core.axis.viewport.set(h);
                repose_core::request_frame();
            }
        })
    };

    let get_scroll = {
        let st = state.clone();
        Rc::new(move || -> f32 {
            let paint = st.core.axis.paint_offset();
            if reverse_layout {
                let max = (st.core.axis.content.get() - st.core.axis.viewport.get()).max(0.0);
                max - paint
            } else {
                paint
            }
        })
    };

    let set_scroll = {
        let st = state.clone();
        Rc::new(move |off: f32| {
            st.core.clear_anchor();
            let ch = st.core.axis.content.get().max(0.0);
            let off = if reverse_layout {
                (ch - st.core.axis.viewport.get()).max(0.0) - off
            } else {
                off
            };
            st.set_offset(off, ch);
        })
    };

    let measured_h = {
        let st = state.clone();
        Rc::new(move |h: f32| {
            if (st.core.axis.content.get() - h).abs() > 0.5 {
                st.core.axis.content.set(h);
                st.set_offset(st.core.axis.offset.get(), h);
                repose_core::request_frame();
            }
        })
    };

    let tick_scroll = {
        let st = state.clone();
        Rc::new(move || {
            let ch = st.core.axis.content.get().max(st.core.axis.viewport.get());
            st.tick(ch);
        })
    };

    let on_scroll: Option<Rc<dyn Fn(Vec2) -> Vec2>> = if user_scroll_enabled {
        Some(on_scroll)
    } else {
        None
    };
    let tick_scroll: Option<Rc<dyn Fn()>> = if user_scroll_enabled {
        Some(tick_scroll)
    } else {
        None
    };

    let content =
        crate::Row(Modifier::new().fill_max_width().gap(lane_gap_dp)).with_children(col_views);

    let set_nested_scroll_parent = {
        let st = state.clone();
        Rc::new(move |conn| st.set_nested_scroll_parent(conn))
    };
    View::new(0, ViewKind::Box)
        .modifier(modifier.vertical_scroll(ScrollAxisBinding {
            on_scroll,
            on_scroll_with_source: None,
            set_viewport_main: Some(set_viewport),
            get_viewport_main: Some({
                let st = state.clone();
                Rc::new(move || st.core.axis.viewport.get())
            }),
            set_content_main: Some(Rc::new(move |h| measured_h(h))),
            get_offset_main: Some(get_scroll),
            set_offset_main: Some(set_scroll),
            reversed: false,
            show_scrollbar,
            tick: tick_scroll,
            set_nested_scroll_parent: Some(set_nested_scroll_parent),
        }))
        .with_children(vec![content])
}

#[allow(dead_code)] // test helper
fn builder(_item: i32, _idx: usize) -> View {
    crate::Box(Modifier::new().size(Dp(10.0), Dp(10.0)))
}

#[test]
fn test_item_height_uniform_f32() {
    let f: f32 = 50.0;
    let item = 7;
    assert_eq!(f.get(&item), 50.0);
}

#[test]
fn test_item_height_per_item_closure() {
    let items: Vec<i32> = vec![1, 2, 3, 4, 5];
    let h = |i: &i32| 30.0 + (*i as f32) * 10.0;
    let sum_dp: f32 = items.iter().map(|i| h.get(i)).sum();
    let expected_sum: f32 = items.iter().map(|i| 30.0 + (*i as f32) * 10.0).sum();
    assert!((sum_dp - expected_sum).abs() < 0.001);
}

#[test]
fn test_lazy_column_uniform_height_compiles() {
    let v = LazyColumn(
        vec![1, 2, 3],
        |it: &i32| *it as u64,
        builder,
        LazyColumnConfig {
            modifier: Modifier::new().size(Dp(200.0), Dp(400.0)),
            ..Default::default()
        },
    );
    let _ = v;
}

#[test]
fn test_lazy_column_heterogeneous_heights_compiles() {
    let v = LazyColumn(
        vec![1, 2, 3, 4, 5],
        |it: &i32| *it as u64,
        builder,
        LazyColumnConfig::default(),
    );
    let _ = v;
}

/// A horizontally swipable staggered grid: items flow into `rows` lanes and
/// each lane is as tall as its share of the cross axis, while items keep their
/// own widths. Mirrors [`LazyVerticalStaggeredGrid`] on the horizontal axis.
#[allow(non_snake_case)]
pub fn LazyHorizontalStaggeredGrid<T, F, K>(
    rows: usize,
    items: Vec<T>,
    item_width_dp: K,
    item_builder: F,
    config: LazyHorizontalStaggeredGridConfig,
) -> View
where
    T: Clone + 'static,
    F: Fn(T, usize) -> View + 'static,
    K: Fn(&T) -> f32 + 'static,
{
    let LazyHorizontalStaggeredGridConfig {
        modifier,
        state,
        content_padding,
        reverse_layout,
        user_scroll_enabled,
        show_scrollbar,
    } = config;
    state.core.set_scroll_axis(ScrollAxis::Horizontal);

    let rows = rows.max(1);
    let gap_dp = modifier.column_gap.or(modifier.gap).unwrap_or(Dp::ZERO);
    // Lanes are stacked vertically, so they use the row gap.
    let lane_gap_dp = modifier.row_gap.or(modifier.gap).unwrap_or(Dp::ZERO);
    let gap_px = gap_dp.to_px().0;

    let items = items;
    let src_len = items.len();
    let data_idx_of = |visual_i: usize| {
        if reverse_layout {
            src_len.saturating_sub(1).saturating_sub(visual_i)
        } else {
            visual_i
        }
    };
    let item_at = |visual_i: usize| items.get(data_idx_of(visual_i));

    let widths_px: Vec<f32> = (0..src_len)
        .map(|visual_i| {
            let item = item_at(visual_i).expect("visual index is in range");
            Dp(item_width_dp(item).max(1.0)).to_px().0
        })
        .collect();
    let staggered = compute_staggered_placements(&widths_px, rows, gap_px);
    let placements = &staggered.placements;

    let total_content_width_px = staggered.content_height_px
        + content_padding.left.to_px().0
        + content_padding.right.to_px().0;

    let padding_left_px = content_padding.left.to_px().0;
    let viewport_width_px = state.core.axis.viewport.get();
    let max_offset_px = (total_content_width_px - viewport_width_px).max(0.0);
    let scroll_offset_px = if reverse_layout {
        max_offset_px - state.core.axis.paint_offset()
    } else {
        state.core.axis.paint_offset()
    };

    let buffer = ITEM_RETAIN_BUFFER;
    let mut first_visible = usize::MAX;
    let mut last_visible = 0usize;
    let mut any_visible = false;

    for (i, p) in placements.iter().enumerate() {
        let item_left = p.y_px + padding_left_px;
        let item_right = p.y_px + p.h_px + padding_left_px;
        if item_right > scroll_offset_px && item_left < scroll_offset_px + viewport_width_px {
            any_visible = true;
            if i < first_visible {
                first_visible = i;
            }
            if i > last_visible {
                last_visible = i;
            }
        }
    }

    let (first_idx, last_idx) = if !any_visible || items.is_empty() {
        (0, 0)
    } else {
        (
            first_visible.saturating_sub(buffer),
            (last_visible + buffer).min(items.len()),
        )
    };

    let state_id = Rc::as_ptr(&state) as usize;
    let mut row_children: Vec<Vec<View>> = (0..rows).map(|_| Vec::new()).collect();

    let left_padding_dp = Px(padding_left_px).to_dp().0.max(0.0);
    if left_padding_dp > 0.0 {
        for row_child in row_children.iter_mut() {
            row_child.push(crate::Box(
                Modifier::new().fill_max_height().width(Dp(left_padding_dp)),
            ));
        }
    }

    for (row, row_child) in row_children.iter_mut().enumerate() {
        let mut prev_x = padding_left_px;
        for &(i, p) in &staggered.by_column[row] {
            if i < first_idx || i >= last_idx {
                continue;
            }
            let spacer_x = (p.y_px + padding_left_px) - prev_x;
            if spacer_x > 0.0 {
                row_child.push(crate::Box(
                    Modifier::new()
                        .fill_max_height()
                        .width(Dp(Px(spacer_x).to_dp().0.max(0.0))),
                ));
            }
            if let Some(item) = item_at(i) {
                let w_dp = Px(p.h_px).to_dp().0.max(1.0);
                let vis_left = p.y_px + padding_left_px;
                let vis_right = vis_left + p.h_px;
                let in_view =
                    vis_right > scroll_offset_px && vis_left < scroll_offset_px + viewport_width_px;
                let alpha: f32 = if in_view { 1.0 } else { 0.0 };
                let data_i = data_idx_of(i);
                let revision = state.cache_revision_for_with(
                    data_i as u64,
                    item as *const T as usize,
                    p.h_px,
                    alpha.to_bits() as u64,
                );
                row_child.push(scoped_item(data_i as u64, state_id, revision, || {
                    crate::Box(
                        Modifier::new()
                            .fill_max_height()
                            .width(Dp(w_dp))
                            .alpha(alpha),
                    )
                    .child(item_builder(item.clone(), data_i))
                }));
            }
            prev_x = p.y_px + p.h_px + padding_left_px;
        }
        let pad_right_px = content_padding.right.to_px().0;
        let remaining = total_content_width_px - pad_right_px - prev_x;
        if remaining > 0.0 {
            row_child.push(crate::Box(
                Modifier::new()
                    .fill_max_height()
                    .width(Dp(Px(remaining).to_dp().0.max(0.0))),
            ));
        }
    }

    let right_padding_dp = content_padding.right;
    if right_padding_dp.0 > 0.0 {
        for row_child in row_children.iter_mut() {
            row_child.push(crate::Box(
                Modifier::new().fill_max_height().width(right_padding_dp),
            ));
        }
    }

    let row_views: Vec<View> = row_children
        .into_iter()
        .map(|children| {
            crate::Row(Modifier::new().flex_grow(1.0).flex_basis(Dp::ZERO)).with_children(children)
        })
        .collect();

    let on_scroll = {
        let st = state.clone();
        Rc::new(move |d: Vec2| -> Vec2 {
            let d = run_pre_scroll(&st.core.parent_connection, d);
            let cw = st.core.axis.content.get().max(st.core.axis.viewport.get());
            let result = Vec2 {
                x: reverse_delta(
                    st.scroll_immediate(reverse_delta(d.x, reverse_layout), cw),
                    reverse_layout,
                ),
                y: d.y,
            };
            let consumed = d - result;
            let after_parent = run_post_scroll(
                &st.core.parent_connection,
                consumed,
                result,
                NestedScrollSource::UserInput,
            );
            Vec2 {
                x: st.apply_overscroll(reverse_delta(after_parent.x, reverse_layout), cw),
                y: after_parent.y,
            }
        })
    };

    let set_viewport = {
        let st = state.clone();
        Rc::new(move |w_px: f32| {
            let w = w_px.max(0.0);
            if (st.core.axis.viewport.get() - w).abs() > 0.5 {
                st.core.axis.viewport.set(w);
                repose_core::request_frame();
            }
        })
    };

    let get_scroll = {
        let st = state.clone();
        Rc::new(move || -> f32 {
            let paint = st.core.axis.paint_offset();
            if reverse_layout {
                let max = (st.core.axis.content.get() - st.core.axis.viewport.get()).max(0.0);
                max - paint
            } else {
                paint
            }
        })
    };

    let set_scroll = {
        let st = state.clone();
        Rc::new(move |off: f32| {
            st.core.clear_anchor();
            let cw = st.core.axis.content.get().max(0.0);
            let off = if reverse_layout {
                (cw - st.core.axis.viewport.get()).max(0.0) - off
            } else {
                off
            };
            st.set_offset(off, cw);
        })
    };

    let measured_w = {
        let st = state.clone();
        Rc::new(move |w: f32| {
            if (st.core.axis.content.get() - w).abs() > 0.5 {
                st.core.axis.content.set(w);
                st.set_offset(st.core.axis.offset.get(), w);
                repose_core::request_frame();
            }
        })
    };

    let tick_scroll = {
        let st = state.clone();
        Rc::new(move || {
            let cw = st.core.axis.content.get().max(st.core.axis.viewport.get());
            st.tick(cw);
        })
    };

    let on_scroll: Option<Rc<dyn Fn(Vec2) -> Vec2>> = if user_scroll_enabled {
        Some(on_scroll)
    } else {
        None
    };
    let tick_scroll: Option<Rc<dyn Fn()>> = if user_scroll_enabled {
        Some(tick_scroll)
    } else {
        None
    };

    let content =
        crate::Column(Modifier::new().fill_max_height().gap(lane_gap_dp)).with_children(row_views);

    let set_nested_scroll_parent = {
        let st = state.clone();
        Rc::new(move |conn| st.set_nested_scroll_parent(conn))
    };
    View::new(0, ViewKind::Box)
        .modifier(modifier.horizontal_scroll(ScrollAxisBinding {
            on_scroll,
            on_scroll_with_source: None,
            set_viewport_main: Some(set_viewport),
            get_viewport_main: Some({
                let st = state.clone();
                Rc::new(move || st.core.axis.viewport.get())
            }),
            set_content_main: Some(Rc::new(move |w| measured_w(w))),
            get_offset_main: Some(get_scroll),
            set_offset_main: Some(set_scroll),
            reversed: false,
            show_scrollbar,
            tick: tick_scroll,
            set_nested_scroll_parent: Some(set_nested_scroll_parent),
        }))
        .with_children(vec![content])
}
