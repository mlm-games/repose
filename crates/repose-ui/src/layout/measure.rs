#![allow(non_snake_case)]

use std::collections::HashMap;

use repose_core::*;
use repose_tree::{NodeId, ViewTree};
use rustc_hash::FxHashMap;
use taffy::TaffyTree;
use taffy::geometry::AbsoluteAxis;
use taffy::prelude::*;
use taffy::util::MaybeResolve;
use unicode_segmentation::UnicodeSegmentation;

use crate::textfield::{
    TextFieldMetrics, TextMeasureConfig, layout_text_area_with_metrics, measure_text,
};

use super::taffy_sync::main_axis_vertical;
use super::*;

/// Extra height added to every `Text` line box on top of the font size, in px.
/// The glyphs sit centered inside the box, so components that place a `Text`
/// by hand must offset by half of this to center the glyphs on a target y.
pub const TEXT_LINE_LEADING_PX: f32 = 8.0;

pub(super) fn natural_line_height(px: f32, family: Option<&str>, weight: u16) -> f32 {
    let (ascent, descent) = repose_text::primary_font_vertical_metrics(family, weight, px);
    (px + TEXT_LINE_LEADING_PX).max(ascent.ceil() + descent.ceil())
}

impl LayoutEngine {
    fn length_value(value: taffy::LengthPercentageAuto) -> Option<f32> {
        match value.expand() {
            taffy::style::ExpandedLengthPercentageAuto::Length(v) if v.is_finite() => Some(v),
            _ => None,
        }
    }

    fn length_percentage_value(value: taffy::LengthPercentage) -> Option<f32> {
        match value.expand() {
            taffy::style::ExpandedLengthPercentage::Length(v) if v.is_finite() => Some(v),
            _ => None,
        }
    }

    fn dimension_length(value: taffy::Dimension) -> Option<f32> {
        match value.expand() {
            taffy::style::ExpandedDimension::Length(v) if v.is_finite() => Some(v),
            _ => None,
        }
    }

    fn resolve_definite_sizes(
        tree: &ViewTree,
        taffy: &mut TaffyTree<NodeContext>,
        taffy_map: &FxHashMap<NodeId, taffy::NodeId>,
        active: bool,
    ) -> bool {
        if !active {
            return false;
        }
        fn scroll_exempt(tree: &ViewTree, mut parent: Option<NodeId>, vertical: bool) -> bool {
            while let Some(pid) = parent {
                let Some(p) = tree.get(pid) else {
                    return false;
                };
                if let Some(scroll) = &p.modifier.scroll {
                    let axis = scroll.axis();
                    let on_axis = if vertical {
                        matches!(axis, ScrollAxis::Vertical | ScrollAxis::Both)
                    } else {
                        matches!(axis, ScrollAxis::Horizontal | ScrollAxis::Both)
                    };
                    if on_axis {
                        return true;
                    }
                }
                let m = &p.modifier;
                let definite = if vertical {
                    m.height.is_some()
                        || m.min_height.is_some_and(|v| v.0.is_finite())
                        || m.size.is_some_and(|s| s.height.is_finite())
                        || m.required_size.is_some_and(|s| s.height.0.is_finite())
                } else {
                    m.width.is_some()
                        || m.min_width.is_some_and(|v| v.0.is_finite())
                        || m.size.is_some_and(|s| s.width.is_finite())
                        || m.required_size.is_some_and(|s| s.width.0.is_finite())
                };
                if definite {
                    return false;
                }
                parent = p.parent;
            }
            false
        }

        let mut changed = false;
        for (&parent_id, &parent_tid) in taffy_map {
            let Some(parent) = tree.get(parent_id) else {
                continue;
            };
            let vertical = match main_axis_vertical(&parent.kind, &parent.modifier) {
                Some(v) => v,
                None => continue,
            };
            let Ok(parent_style) = taffy.style(parent_tid) else {
                continue;
            };
            if parent_style.display != Display::Flex
                || parent_style.flex_wrap != taffy::style::FlexWrap::NoWrap
            {
                continue;
            }
            let axis = if vertical {
                AbsoluteAxis::Vertical
            } else {
                AbsoluteAxis::Horizontal
            };
            if !matches!(
                parent_style.size.get_abs(axis).expand(),
                taffy::style::ExpandedDimension::Length(_)
                    | taffy::style::ExpandedDimension::Percent(_)
            ) || scroll_exempt(tree, Some(parent_id), vertical)
            {
                continue;
            }
            let Ok(parent_layout) = taffy.layout(parent_tid) else {
                continue;
            };
            let effective_main = parent_layout.content_box_size().get_abs(axis).max(0.0);
            let gap = Self::length_percentage_value(parent_style.gap.get_abs(axis))
                .unwrap_or(0.0)
                .max(0.0);
            let mut occupied = 0.0f32;
            for &child_id in parent.children.iter() {
                let Some(child) = tree.get(child_id) else {
                    continue;
                };
                let m = &child.modifier;
                if m.weight_value.is_some_and(|w| w > 0.0) {
                    continue;
                }
                let Some(&child_tid) = taffy_map.get(&child_id) else {
                    continue;
                };
                let Ok(child_style) = taffy.style(child_tid) else {
                    continue;
                };
                if child_style.display == Display::None
                    || child_style.position == Position::Absolute
                {
                    continue;
                }
                let Ok(child_layout) = taffy.layout(child_tid) else {
                    continue;
                };
                let cur = child_layout.size.get_abs(axis);
                let margin = child_layout.margin.sum_axes().get_abs(axis);
                let remaining = (effective_main - occupied - margin).max(0.0);
                occupied += cur + margin + gap;
                let exact = if vertical {
                    m.size_lock_h
                } else {
                    m.size_lock_w
                };
                let fill = if vertical { m.fill_max_h } else { m.fill_max_w }.or(m.fill_max);
                if !exact
                    && fill.is_some()
                    && parent.children.len() > 1
                    && m.flex_basis.is_none()
                    && !m.flex_basis_content
                    && m.flex_grow.is_none()
                    && m.flex_shrink.is_none()
                    && let taffy::style::ExpandedDimension::Percent(fraction) =
                        child_style.size.get_abs(axis).expand()
                {
                    let resolve = |v: taffy::LengthPercentageAuto| {
                        v.maybe_resolve(effective_main, |_, _| 0.0)
                    };
                    let min = resolve(child_style.min_size.get_abs(axis)).unwrap_or(0.0);
                    let max = resolve(child_style.max_size.get_abs(axis)).unwrap_or(remaining);
                    let target = (remaining * fraction)
                        .round()
                        .min(max)
                        .max(min)
                        .min(remaining);
                    occupied += target - cur;
                    if (cur - target).abs() > 0.01 || !child_style.flex_basis.is_auto() {
                        let mut style = child_style.clone();
                        style.flex_basis = length(target);
                        style.flex_shrink = 0.0;
                        if style != *child_style && taffy.set_style(child_tid, style).is_ok() {
                            changed = true;
                        }
                    }
                    continue;
                }
                if !exact
                    || cur <= remaining + 0.01
                    || m.required_size.is_some()
                    || m.layout_offset.is_some()
                    || m.absolute_layout_offset.is_some()
                    || m.padding_from_baseline.is_some()
                    || m.baseline_align.is_some()
                {
                    continue;
                }
                let mut style = child_style.clone();
                let target = remaining;
                if vertical {
                    if Self::dimension_length(style.size.height) != Some(target) {
                        style.size.height = length(target);
                    }
                    style.flex_shrink = 0.0;
                    if let Some(v) = Self::length_value(style.max_size.height)
                        && v < target
                    {
                        style.max_size.height = length(target);
                    }
                    if let Some(v) = Self::length_value(style.min_size.height)
                        && v > target
                    {
                        style.min_size.height = length(target);
                    }
                } else {
                    if Self::dimension_length(style.size.width) != Some(target) {
                        style.size.width = length(target);
                    }
                    style.flex_shrink = 0.0;
                    if let Some(v) = Self::length_value(style.max_size.width)
                        && v < target
                    {
                        style.max_size.width = length(target);
                    }
                    if let Some(v) = Self::length_value(style.min_size.width)
                        && v > target
                    {
                        style.min_size.width = length(target);
                    }
                }
                if style != *child_style && taffy.set_style(child_tid, style).is_ok() {
                    changed = true;
                }
            }
        }
        changed
    }

    /// Compose's `defaultMinSize` coerces its minimum into the incoming
    /// constraints. The style alone can't see them, so clamp against the
    /// parent's content box once the layout exists.
    fn resolve_default_minimums(
        tree: &ViewTree,
        taffy: &mut TaffyTree<NodeContext>,
        taffy_map: &FxHashMap<NodeId, taffy::NodeId>,
    ) -> bool {
        let mut changed = false;
        for (&parent_id, &parent_tid) in taffy_map {
            let Some(parent) = tree.get(parent_id) else {
                continue;
            };
            let Ok(parent_layout) = taffy.layout(parent_tid) else {
                continue;
            };
            let width = parent_layout.content_box_width().max(0.0);
            let height = parent_layout.content_box_height().max(0.0);
            let vertical = main_axis_vertical(&parent.kind, &parent.modifier);
            let main = match vertical {
                Some(true) => height,
                Some(false) => width,
                None => 0.0,
            };
            let gap = taffy.style(parent_tid).ok().map_or(0.0, |style| {
                let gap = match vertical {
                    Some(true) => style.gap.height,
                    _ => style.gap.width,
                };
                Self::length_percentage_value(gap).unwrap_or(0.0)
            });
            let mut occupied = 0.0f32;
            for &child_id in parent.children.iter() {
                let Some(child) = tree.get(child_id) else {
                    continue;
                };
                let Some(&child_tid) = taffy_map.get(&child_id) else {
                    continue;
                };
                let Ok(style) = taffy.style(child_tid) else {
                    continue;
                };
                let (child_main, margin) = match taffy.layout(child_tid) {
                    Ok(layout) => (
                        match vertical {
                            Some(true) => layout.size.height,
                            Some(false) => layout.size.width,
                            None => 0.0,
                        },
                        match vertical {
                            Some(true) => layout.margin.top + layout.margin.bottom,
                            Some(false) => layout.margin.left + layout.margin.right,
                            None => 0.0,
                        },
                    ),
                    Err(_) => (0.0, 0.0),
                };
                let remaining = (main - occupied - margin).max(0.0);
                let max_w = if vertical == Some(false) {
                    remaining
                } else {
                    width
                };
                let max_h = if vertical == Some(true) {
                    remaining
                } else {
                    height
                };
                let mut next = style.clone();
                if child.modifier.default_min_width.is_some()
                    && let taffy::style::ExpandedLengthPercentageAuto::Length(min) =
                        style.min_size.width.expand()
                    && min > max_w
                {
                    next.min_size.width = length(max_w);
                }
                if child.modifier.default_min_height.is_some()
                    && let taffy::style::ExpandedLengthPercentageAuto::Length(min) =
                        style.min_size.height.expand()
                    && min > max_h
                {
                    next.min_size.height = length(max_h);
                }
                if next != *style && taffy.set_style(child_tid, next).is_ok() {
                    changed = true;
                }
                occupied += child_main + margin + gap;
            }
        }
        changed
    }

    fn restore_definite_sizes(
        tree: &ViewTree,
        taffy: &mut TaffyTree<NodeContext>,
        taffy_map: &FxHashMap<NodeId, taffy::NodeId>,
        px: &dyn Fn(Dp) -> f32,
    ) -> bool {
        let mut changed = false;
        for (&node_id, &tid) in taffy_map.iter() {
            let Some(node) = tree.get(node_id) else {
                continue;
            };
            let m = &node.modifier;
            let Some(parent_id) = node.parent else {
                continue;
            };
            let Some(parent) = tree.get(parent_id) else {
                continue;
            };
            let Some(vertical) = main_axis_vertical(&parent.kind, &parent.modifier) else {
                continue;
            };
            let exact = if vertical {
                m.size_lock_h
            } else {
                m.size_lock_w
            };
            if !exact || m.required_size.is_some() {
                continue;
            }
            let Some(target_dp) = (if vertical {
                m.height.or_else(|| m.size.map(|s| s.height))
            } else {
                m.width.or_else(|| m.size.map(|s| s.width))
            }) else {
                continue;
            };
            if !target_dp.0.is_finite() {
                continue;
            }
            let add = if vertical {
                px(Dp(m.outer_pad_h))
            } else {
                px(Dp(m.outer_pad_w))
            };
            let target = px(target_dp.max(Dp::ZERO)) + add;
            let Ok(current) = taffy.style(tid).cloned() else {
                continue;
            };
            let mut style = current.clone();
            if vertical {
                if Self::dimension_length(style.size.height) != Some(target) {
                    style.size.height = length(target);
                }
                if let Some(v) = Self::length_value(style.max_size.height)
                    && v < target
                {
                    style.max_size.height = length(target);
                }
                if let Some(v) = Self::length_value(style.min_size.height)
                    && v > target
                {
                    style.min_size.height = length(target);
                }
            } else {
                if Self::dimension_length(style.size.width) != Some(target) {
                    style.size.width = length(target);
                }
                if let Some(v) = Self::length_value(style.max_size.width)
                    && v < target
                {
                    style.max_size.width = length(target);
                }
                if let Some(v) = Self::length_value(style.min_size.width)
                    && v > target
                {
                    style.min_size.width = length(target);
                }
            }
            if style != current && taffy.set_style(tid, style).is_ok() {
                changed = true;
            }
        }
        changed
    }

    pub(crate) fn run_measure_pass(
        active: bool,
        taffy: &mut TaffyTree<NodeContext>,
        taffy_root: taffy::NodeId,
        available: taffy::geometry::Size<taffy::style::AvailableSpace>,
        tree: &ViewTree,
        text_cache: &mut FxHashMap<TextCacheKey, TextLayout>,
        intrinsic_cache: &mut FxHashMap<NodeId, IntrinsicTextSize>,
        wrap_keys: &mut FxHashMap<NodeId, u32>,
        reverse_map: &FxHashMap<taffy::NodeId, NodeId>,
        scope_root_map: &FxHashMap<NodeId, String>,
        node_to_scope: &FxHashMap<NodeId, String>,
        scope_trees: &mut HashMap<String, ScopeLayoutTree>,
        font_px: &dyn Fn(Sp) -> f32,
        px: &dyn Fn(Dp) -> f32,
        baseline_map: &mut FxHashMap<NodeId, TextBaselines>,
        taffy_map: &FxHashMap<NodeId, taffy::NodeId>,
        shifts_out: &mut FxHashMap<NodeId, f32>,
        pad_map: &mut FxHashMap<NodeId, f32>,
    ) {
        // Fresh per layout pass (not per recompute: taffy may serve
        // unchanged leaves from cache without re-measuring, in which case
        // their prior entries are still valid, same text, same width).
        // attach_text_baselines only inserts, so entries for removed or
        // kind-changed nodes must not survive across passes.
        baseline_map.clear();
        pad_map.clear();
        // Compute, then apply baseline alignment (Compose `alignBy`
        // semantics). Shifts can push children past the row's taffy height,
        // so overflowing rows grow via `min_size` and we recompute. Bounded:
        // content heights are stable, so this settles after one recompute
        // (centered rows may take an extra pass to converge).
        // (Fresh closure per iteration: borrows must end before the post-pass.)
        for _ in 0..4 {
            let _ = taffy.compute_layout_with_measure(
                taffy_root,
                available,
                |inputs, taffy_node, ctx, style| {
                    // Snapshot text identity for baseline synthesis below.
                    let baseline_key = Self::text_baseline_key(ctx.as_deref());
                    let wrap_bits_cell = std::cell::RefCell::new(None);
                    let out = taffy::compute_leaf_layout(
                        inputs,
                        style,
                        |_, _| 0.0,
                        |known, avail| {
                            if let Some(&node_id) = reverse_map.get(&taffy_node)
                                && tree
                                    .get(node_id)
                                    .is_some_and(|n| n.modifier.visible == Some(false))
                            {
                                return taffy::geometry::Size::ZERO;
                            }
                            // Check if this is a scope root marker -> return cached scope size
                            if let Some(&node_id) = reverse_map.get(&taffy_node) {
                                // Custom layout modifier: delegate measurement to user callback.
                                // Taffy works in px; the callback speaks Dp.
                                if let Some(node) = tree.get(node_id)
                                    && let Some(ref layout_cb) = node.modifier.layout
                                {
                                    let scale = effective_density_scale();
                                    let avail_w = match avail.width {
                                        AvailableSpace::Definite(w) => w / scale,
                                        _ => f32::INFINITY,
                                    };
                                    let avail_h = match avail.height {
                                        AvailableSpace::Definite(h) => h / scale,
                                        _ => f32::INFINITY,
                                    };
                                    let known_w =
                                        known.width.map(|w| w / scale).unwrap_or(f32::INFINITY);
                                    let known_h =
                                        known.height.map(|h| h / scale).unwrap_or(f32::INFINITY);
                                    let constraints = repose_core::modifier::LayoutConstraints {
                                        min_width: Dp::ZERO,
                                        max_width: Dp(avail_w.min(known_w)),
                                        min_height: Dp::ZERO,
                                        max_height: Dp(avail_h.min(known_h)),
                                    };
                                    let (w_dp, h_dp) = layout_cb(constraints);
                                    let w = if w_dp.0.is_finite() {
                                        w_dp.0.max(0.0) * scale
                                    } else {
                                        0.0
                                    };
                                    let h = if h_dp.0.is_finite() {
                                        h_dp.0.max(0.0) * scale
                                    } else {
                                        0.0
                                    };
                                    return taffy::geometry::Size {
                                        width: w,
                                        height: h,
                                    };
                                }
                                if scope_root_map.contains_key(&node_id)
                                    && let Some(key) = node_to_scope.get(&node_id)
                                    && let Some(sz) = Self::compute_scope_layout(
                                        scope_trees,
                                        scope_root_map,
                                        node_to_scope,
                                        tree,
                                        font_px,
                                        px,
                                        key,
                                        known,
                                        avail,
                                    )
                                {
                                    return sz;
                                }
                            }
                            let (sz, bits) = Self::measure_node(
                                known,
                                avail,
                                taffy_node,
                                ctx.as_deref(),
                                text_cache,
                                intrinsic_cache,
                                wrap_keys,
                                reverse_map,
                                tree,
                                font_px,
                                px,
                            );
                            *wrap_bits_cell.borrow_mut() = bits;
                            sz
                        },
                    );
                    Self::attach_text_baselines(
                        out,
                        baseline_key,
                        taffy_node,
                        reverse_map,
                        text_cache,
                        *wrap_bits_cell.borrow(),
                        font_px,
                        baseline_map,
                    )
                },
            );
            Self::apply_baseline_shifts(tree, taffy, taffy_map, baseline_map, shifts_out);
            if active {
                let _ = Self::restore_definite_sizes(tree, taffy, taffy_map, px);
            }
            let mut changed = Self::grow_rows_for_baseline_overflow(
                tree,
                taffy,
                taffy_map,
                shifts_out,
                baseline_map,
            );
            changed |= Self::resolve_definite_sizes(tree, taffy, taffy_map, active);
            changed |= Self::resolve_default_minimums(tree, taffy, taffy_map);
            changed |= Self::resolve_weight_shares(tree, taffy, taffy_map);
            changed |=
                Self::resolve_baseline_padding(tree, taffy, taffy_map, baseline_map, pad_map);
            if !changed {
                break;
            }
        }
    }

    fn compute_scope_layout(
        scope_trees: &mut HashMap<String, ScopeLayoutTree>,
        scope_root_map: &FxHashMap<NodeId, String>,
        node_to_scope: &FxHashMap<NodeId, String>,
        tree: &ViewTree,
        font_px: &dyn Fn(Sp) -> f32,
        px: &dyn Fn(Dp) -> f32,
        key: &str,
        known: taffy::geometry::Size<Option<f32>>,
        avail: taffy::geometry::Size<AvailableSpace>,
    ) -> Option<taffy::geometry::Size<f32>> {
        {
            let st = scope_trees.get(key)?;
            let constraints_changed = st
                .last_constraints
                .map(|(k, a)| k != known || a != avail)
                .unwrap_or(true);
            if st.valid && !constraints_changed {
                return st.cached_size;
            }
        }

        let mut st = scope_trees.remove(key)?;
        st.definite_size_active = true;
        let root_tid = st.root_taffy_id?;
        let scope_avail = taffy::geometry::Size {
            width: match known.width {
                Some(w) if w.is_finite() => AvailableSpace::Definite(w),
                _ => match avail.width {
                    AvailableSpace::Definite(w) => AvailableSpace::Definite(w),
                    _ => AvailableSpace::MaxContent,
                },
            },
            height: match known.height {
                Some(h) if h.is_finite() => AvailableSpace::Definite(h),
                _ => match avail.height {
                    AvailableSpace::Definite(h) => AvailableSpace::Definite(h),
                    _ => AvailableSpace::MaxContent,
                },
            },
        };

        let mut st_taffy = std::mem::replace(&mut st.taffy, taffy::TaffyTree::new());
        let st_rev = std::mem::take(&mut st.reverse_map);
        let mut st_tc = std::mem::take(&mut st.text_cache);
        let mut st_ic = std::mem::take(&mut st.intrinsic_cache);
        let mut st_wk = std::mem::take(&mut st.wrap_keys);
        // Fresh per layout pass (see run_measure_pass): entries survive
        // recomputes within this loop, where they are still valid.
        st.baseline_map.clear();
        st.baseline_pad_map.clear();

        // Same compute -> align -> grow loop as the main tree (see
        // run_measure_pass): rows inside scopes grow to fit shifted children.
        for _ in 0..4 {
            let _ = st_taffy.compute_layout_with_measure(
                root_tid,
                scope_avail,
                |inputs, tn, ctx2, style2| {
                    let baseline_key = Self::text_baseline_key(ctx2.as_deref());
                    let wrap_bits_cell = std::cell::RefCell::new(None);
                    let out = taffy::compute_leaf_layout(
                        inputs,
                        style2,
                        |_, _| 0.0,
                        |known2, avail2| {
                            if let Some(&nid) = st_rev.get(&tn)
                                && tree
                                    .get(nid)
                                    .is_some_and(|n| n.modifier.visible == Some(false))
                            {
                                return taffy::geometry::Size::ZERO;
                            }
                            if let Some(&nid) = st_rev.get(&tn)
                                && scope_root_map.contains_key(&nid)
                                && let Some(nested_key) = node_to_scope.get(&nid)
                                && let Some(sz) = Self::compute_scope_layout(
                                    scope_trees,
                                    scope_root_map,
                                    node_to_scope,
                                    tree,
                                    font_px,
                                    px,
                                    nested_key,
                                    known2,
                                    avail2,
                                )
                            {
                                return sz;
                            }
                            let (sz, bits) = Self::measure_node(
                                known2,
                                avail2,
                                tn,
                                ctx2.as_deref(),
                                &mut st_tc,
                                &mut st_ic,
                                &mut st_wk,
                                &st_rev,
                                tree,
                                font_px,
                                px,
                            );
                            *wrap_bits_cell.borrow_mut() = bits;
                            sz
                        },
                    );
                    Self::attach_text_baselines(
                        out,
                        baseline_key,
                        tn,
                        &st_rev,
                        &st_tc,
                        *wrap_bits_cell.borrow(),
                        font_px,
                        &mut st.baseline_map,
                    )
                },
            );
            Self::apply_baseline_shifts(
                tree,
                &st_taffy,
                &st.taffy_map,
                &st.baseline_map,
                &mut st.baseline_shifts,
            );
            if st.definite_size_active {
                let _ = Self::restore_definite_sizes(tree, &mut st_taffy, &st.taffy_map, px);
            }
            let mut changed = Self::grow_rows_for_baseline_overflow(
                tree,
                &mut st_taffy,
                &st.taffy_map,
                &st.baseline_shifts,
                &st.baseline_map,
            );
            changed |= Self::resolve_definite_sizes(
                tree,
                &mut st_taffy,
                &st.taffy_map,
                st.definite_size_active,
            );
            changed |= Self::resolve_default_minimums(tree, &mut st_taffy, &st.taffy_map);
            changed |= Self::resolve_weight_shares(tree, &mut st_taffy, &st.taffy_map);
            changed |= Self::resolve_baseline_padding(
                tree,
                &mut st_taffy,
                &st.taffy_map,
                &st.baseline_map,
                &mut st.baseline_pad_map,
            );
            if !changed {
                break;
            }
        }

        st.taffy = st_taffy;
        st.reverse_map = st_rev;
        st.text_cache = st_tc;
        st.intrinsic_cache = st_ic;
        st.wrap_keys = st_wk;
        st.last_constraints = Some((known, avail));
        if let Ok(layout) = st.taffy.layout(root_tid) {
            let sz = taffy::geometry::Size {
                width: layout.size.width,
                height: layout.size.height,
            };
            st.cached_size = Some(sz);
            st.valid = true;
            scope_trees.insert(key.to_string(), st);
            return Some(sz);
        }
        scope_trees.insert(key.to_string(), st);
        None
    }

    /// Baseline-alignment post-pass for one taffy tree (Compose `alignBy`
    /// semantics): for every `Row` view with `RowScope`-flagged direct
    /// children present in this tree, shift the flagged children so the
    /// requested baselines coincide. Non-flagged siblings keep their normal
    /// cross-axis alignment. Must run after every compute of `taffy`.
    pub(crate) fn apply_baseline_shifts(
        tree: &ViewTree,
        taffy: &TaffyTree<NodeContext>,
        taffy_map: &FxHashMap<NodeId, taffy::NodeId>,
        baseline_map: &FxHashMap<NodeId, TextBaselines>,
        shifts_out: &mut FxHashMap<NodeId, f32>,
    ) {
        // Recomputed from scratch every layout: a child that loses its flag
        // (or its row) must not keep a stale shift.
        shifts_out.clear();
        for &view_nid in taffy_map.keys() {
            let Some(node) = tree.get(view_nid) else {
                continue;
            };
            if !matches!(node.kind, ViewKind::Row) {
                continue;
            }
            let mut parts: Vec<(NodeId, f32)> = Vec::new();
            for &child in node.children.iter() {
                let Some(cnode) = tree.get(child) else {
                    continue;
                };
                let Some(which) = cnode.modifier.baseline_align else {
                    continue;
                };
                let Some(&ctid) = taffy_map.get(&child) else {
                    continue;
                };
                let Ok(cl) = taffy.layout(ctid) else {
                    continue;
                };
                let Some(&tb) = baseline_map.get(&child) else {
                    continue;
                };
                let b = match which {
                    BaselineAlign::FirstBaseline => tb.first,
                    BaselineAlign::LastBaseline => tb.last,
                };
                let pad = cnode
                    .modifier
                    .padding_from_baseline
                    .map(|p| p.to_px().0)
                    .unwrap_or(0.0);
                parts.push((child, cl.location.y + b + pad));
            }
            if parts.is_empty() {
                continue;
            }
            let target = parts
                .iter()
                .map(|(_, yb)| *yb)
                .fold(f32::NEG_INFINITY, f32::max);
            for (child, yb) in parts {
                shifts_out.insert(child, target - yb);
            }
        }
    }

    /// Grow pass for baseline-aligned rows (Compose parity). Shifts from
    /// [`apply_baseline_shifts`](Self::apply_baseline_shifts) push flagged
    /// children down, which can overflow the row's taffy-computed height.
    /// For rows without an author-fixed height, raise the row's taffy
    /// `min_size.height` to fit the shifted children; the caller must then
    /// recompute so parents observe the taller row. Returns true if any
    /// style changed. Rows with an explicit `size`/`height`/`required_size`/
    /// `fill_max_h` keep their height (children clip, as in Compose).
    /// Fit is measured against text *content* height, not layout height, so
    /// a stretched child cannot feed the growth back into itself. Content
    /// height is stable across recomputes, so top-aligned rows settle after one.
    /// Must run after `apply_baseline_shifts`, before final layouts are read.
    pub(crate) fn grow_rows_for_baseline_overflow(
        tree: &ViewTree,
        taffy: &mut TaffyTree<NodeContext>,
        taffy_map: &FxHashMap<NodeId, taffy::NodeId>,
        shifts: &FxHashMap<NodeId, f32>,
        baselines: &FxHashMap<NodeId, TextBaselines>,
    ) -> bool {
        let mut grew = false;
        for (&view_nid, &row_tid) in taffy_map.iter() {
            let Some(node) = tree.get(view_nid) else {
                continue;
            };
            if !matches!(node.kind, ViewKind::Row) {
                continue;
            }
            let m = &node.modifier;
            if m.size.is_some()
                || m.height.is_some()
                || m.required_size.is_some()
                || m.fill_max_h.is_some()
                || m.fill_max.is_some()
            {
                continue;
            }
            let Ok(rl) = taffy.layout(row_tid) else {
                continue;
            };
            let row_h = rl.size.height;
            let mut need = row_h;
            for &child in node.children.iter() {
                let Some(&s) = shifts.get(&child) else {
                    continue;
                };
                if s <= 0.0 {
                    continue;
                }
                let Some(&tb) = baselines.get(&child) else {
                    continue;
                };
                let Some(&ctid) = taffy_map.get(&child) else {
                    continue;
                };
                let Ok(cl) = taffy.layout(ctid) else {
                    continue;
                };
                need = need.max(cl.location.y + s + tb.content_h);
            }
            // `rl`/`cl` borrows end above (NLL); the mutation below is safe.
            if need > row_h + 0.01 {
                let Ok(style) = taffy.style(row_tid) else {
                    continue;
                };
                let mut style = style.clone();
                let cur_min = Self::length_value(style.min_size.height).unwrap_or(0.0);
                style.min_size.height = length(need.max(cur_min));
                if taffy.set_style(row_tid, style).is_ok() {
                    grew = true;
                }
            }
        }
        grew
    }

    fn subtree_first_baseline(
        tree: &ViewTree,
        taffy: &TaffyTree<NodeContext>,
        taffy_map: &FxHashMap<NodeId, taffy::NodeId>,
        baseline_map: &FxHashMap<NodeId, TextBaselines>,
        node_id: NodeId,
    ) -> Option<f32> {
        if let Some(tb) = baseline_map.get(&node_id) {
            return Some(tb.first);
        }
        let node = tree.get(node_id)?;
        let node_tid = *taffy_map.get(&node_id)?;
        let nl = taffy.layout(node_tid).ok()?;
        for &child in node.children.iter() {
            if let Some(b) =
                Self::subtree_first_baseline(tree, taffy, taffy_map, baseline_map, child)
                && let Some(&ctid) = taffy_map.get(&child)
                && let Ok(cl) = taffy.layout(ctid)
            {
                return Some(b + (cl.location.y - nl.location.y));
            }
        }
        None
    }

    pub(crate) fn resolve_baseline_padding(
        tree: &ViewTree,
        taffy: &mut TaffyTree<NodeContext>,
        taffy_map: &FxHashMap<NodeId, taffy::NodeId>,
        baseline_map: &FxHashMap<NodeId, TextBaselines>,
        pad_map: &mut FxHashMap<NodeId, f32>,
    ) -> bool {
        let mut changed = false;
        let ids: Vec<NodeId> = taffy_map.keys().copied().collect();
        for nid in ids {
            let Some(node) = tree.get(nid) else {
                continue;
            };
            let (Some(p), None) = (
                node.modifier.padding_from_baseline,
                node.modifier.baseline_align,
            ) else {
                continue;
            };
            let p_px = p.to_px().0;
            if !p_px.is_finite() || p_px <= 0.0 {
                pad_map.insert(nid, 0.0);
                continue;
            }
            let baseline = Self::subtree_first_baseline(tree, taffy, taffy_map, baseline_map, nid)
                .unwrap_or(0.0);
            let needed = (p_px - baseline).clamp(0.0, p_px);
            let already = pad_map.get(&nid).copied().unwrap_or(0.0);
            pad_map.insert(nid, needed);
            let delta = needed - already;
            if delta <= 0.01 {
                continue;
            }
            let m = &node.modifier;
            if m.weight_value.is_some()
                || m.size.is_some()
                || m.height.is_some()
                || m.required_size.is_some()
                || m.fill_max_h.is_some()
                || m.fill_max.is_some()
            {
                continue;
            }
            let Some(&tid) = taffy_map.get(&nid) else {
                continue;
            };
            let Ok(layout) = taffy.layout(tid) else {
                continue;
            };
            let target = layout.size.height + delta;
            let Ok(style) = taffy.style(tid) else {
                continue;
            };
            let mut style = style.clone();
            let cur_min = match style.min_size.height.expand() {
                taffy::style::ExpandedLengthPercentageAuto::Length(v) => v,
                _ => 0.0,
            };
            if target > cur_min + 0.01 {
                style.min_size.height = length(target);
                if let taffy::style::ExpandedLengthPercentageAuto::Length(v) =
                    style.max_size.height.expand()
                    && v < target
                {
                    style.max_size.height = length(target);
                }
                if taffy.set_style(tid, style).is_ok() {
                    changed = true;
                }
            }
        }
        changed
    }

    pub(crate) fn resolve_weight_shares(
        tree: &ViewTree,
        taffy: &mut TaffyTree<NodeContext>,
        taffy_map: &FxHashMap<NodeId, taffy::NodeId>,
    ) -> bool {
        fn margin_main(m: &repose_core::Modifier, vertical: bool) -> f32 {
            if vertical {
                m.margin_top.map(|v| v.to_px().0).unwrap_or(0.0)
                    + m.margin_bottom.map(|v| v.to_px().0).unwrap_or(0.0)
            } else {
                m.margin_left.map(|v| v.to_px().0).unwrap_or(0.0)
                    + m.margin_right.map(|v| v.to_px().0).unwrap_or(0.0)
            }
        }
        let mut changed = false;
        for (&parent_id, &parent_tid) in taffy_map.iter() {
            let Some(parent) = tree.get(parent_id) else {
                continue;
            };
            let vertical = match parent.kind {
                ViewKind::Column => true,
                ViewKind::Row => false,
                _ => continue,
            };
            let weighted: Vec<(NodeId, f32, bool)> = parent
                .children
                .iter()
                .filter_map(|&cid| {
                    let c = tree.get(cid)?;
                    let w = c.modifier.weight_value.filter(|w| *w > 0.0)?;
                    Some((cid, w, c.modifier.weight_fill))
                })
                .collect();
            if weighted.is_empty() {
                continue;
            }
            let total_w: f32 = weighted.iter().map(|(_, w, _)| *w).sum();
            if weighted.iter().all(|(_, _, f)| *f) && total_w >= 1.0 {
                continue;
            }
            let Ok(pl) = taffy.layout(parent_tid) else {
                continue;
            };
            let Ok(parent_style) = taffy.style(parent_tid) else {
                continue;
            };
            let main = if vertical {
                pl.size.height
            } else {
                pl.size.width
            };
            if main <= 0.0 || !main.is_finite() {
                continue;
            }
            let pad_border = if vertical {
                Self::length_percentage_value(parent_style.padding.top).unwrap_or(0.0)
                    + Self::length_percentage_value(parent_style.padding.bottom).unwrap_or(0.0)
                    + Self::length_percentage_value(parent_style.border.top).unwrap_or(0.0)
                    + Self::length_percentage_value(parent_style.border.bottom).unwrap_or(0.0)
            } else {
                Self::length_percentage_value(parent_style.padding.left).unwrap_or(0.0)
                    + Self::length_percentage_value(parent_style.padding.right).unwrap_or(0.0)
                    + Self::length_percentage_value(parent_style.border.left).unwrap_or(0.0)
                    + Self::length_percentage_value(parent_style.border.right).unwrap_or(0.0)
            };
            let gap_dp = if vertical {
                parent.modifier.row_gap.or(parent.modifier.gap)
            } else {
                parent.modifier.column_gap.or(parent.modifier.gap)
            };
            let gap_px = gap_dp.map(|v| v.to_px().0).unwrap_or(0.0).max(0.0);
            let gap_total = if parent.children.len() > 1 {
                gap_px * (parent.children.len() - 1) as f32
            } else {
                0.0
            };
            let mut fixed = gap_total;
            for &cid in parent.children.iter() {
                let is_weighted = weighted.iter().any(|(id, _, _)| *id == cid);
                if let Some(c) = tree.get(cid) {
                    fixed += margin_main(&c.modifier, vertical);
                }
                if is_weighted {
                    continue;
                }
                if let Some(&ctid) = taffy_map.get(&cid)
                    && let Ok(cl) = taffy.layout(ctid)
                {
                    fixed += if vertical {
                        cl.size.height
                    } else {
                        cl.size.width
                    };
                }
            }
            let avail = (main - pad_border - fixed).max(0.0);
            for &cid in parent.children.iter() {
                let Some(&ctid) = taffy_map.get(&cid) else {
                    continue;
                };
                let Ok(cl) = taffy.layout(ctid) else {
                    continue;
                };
                let cur = if vertical {
                    cl.size.height
                } else {
                    cl.size.width
                };
                let desired = match weighted.iter().find(|(id, _, _)| *id == cid) {
                    Some((_, w, fill)) => {
                        let share = avail * w / total_w;
                        if *fill { share } else { cur.min(share) }
                    }
                    None => cur,
                };
                let Ok(orig) = taffy.style(ctid) else {
                    continue;
                };
                let is_weighted = weighted.iter().any(|(id, _, _)| *id == cid);
                if !is_weighted {
                    continue;
                }
                let mut style = orig.clone();
                style.flex_grow = 0.0;
                style.flex_shrink = 0.0;
                if vertical {
                    style.flex_basis = length(desired);
                    style.min_size.height = length(desired);
                    style.max_size.height = length(desired);
                } else {
                    style.flex_basis = length(desired);
                    style.min_size.width = length(desired);
                    style.max_size.width = length(desired);
                }
                if style != *orig && taffy.set_style(ctid, style).is_ok() {
                    changed = true;
                }
            }
        }
        changed
    }

    /// Identity key for baseline synthesis: (family, weight, font sp).
    /// `None` for non-text nodes (taffy synthesizes container baselines
    /// from baseline-carrying descendants itself).
    fn text_baseline_key(ctx: Option<&NodeContext>) -> Option<(Option<&str>, u16, Sp)> {
        match ctx {
            Some(NodeContext::Text {
                font_family,
                font_weight,
                font_sp,
                ..
            }) => Some((*font_family, font_weight.0, *font_sp)),
            _ => None,
        }
    }

    /// Attach real first/last baselines for text leaves so native
    /// `AlignItems::Baseline` alignment works (taffy 0.14 synthesizes
    /// `Baselines::NONE` for measured leaves otherwise).
    ///
    /// First baseline = half-leading top extra + font ascent; last baseline
    /// adds the preceding lines' heights. Both derive from the measured
    /// [`TextLayout`] plus skrifa ascent/descent of the primary font.
    fn attach_text_baselines(
        out: taffy::LayoutOutput,
        key: Option<(Option<&str>, u16, Sp)>,
        taffy_node: taffy::NodeId,
        reverse_map: &FxHashMap<taffy::NodeId, NodeId>,
        text_cache: &FxHashMap<TextCacheKey, TextLayout>,
        wrap_bits: Option<u32>,
        font_px: &dyn Fn(Sp) -> f32,
        baselines_out: &mut FxHashMap<NodeId, TextBaselines>,
    ) -> taffy::LayoutOutput {
        let Some((family, weight, font_sp)) = key else {
            return out;
        };
        let px = font_px(font_sp);
        let (ascent, descent) = repose_text::primary_font_vertical_metrics(family, weight, px);
        let em = (ascent + descent).max(1.0);
        let nid = reverse_map.get(&taffy_node).copied();
        let cached = nid.and_then(|nid| wrap_bits.and_then(|b| text_cache.get(&(nid, b))));
        let (line_count, first_line_h) = match cached {
            Some(tl) => (
                tl.lines.len().max(1),
                tl.line_heights.first().copied().unwrap_or(tl.line_h_px),
            ),
            None => (1, px),
        };
        // CSS half-leading: (line_height - em) split above/below the em box.
        let top_extra = ((first_line_h - em) * 0.5).max(0.0);
        let first = top_extra + ascent;
        let last = if line_count <= 1 {
            first
        } else {
            let before: f32 = match cached {
                Some(tl) if tl.line_heights.len() == line_count => {
                    tl.line_heights[..line_count - 1].iter().sum()
                }
                Some(tl) => (line_count - 1) as f32 * tl.line_h_px,
                None => (line_count - 1) as f32 * first_line_h,
            };
            before + top_extra + ascent
        };
        // Un-stretched content height for the grow pass. `out.size` may
        // carry a definite known size (e.g. stretched to the row), while the
        // text cache holds the real measured block height, which is stable
        // across recomputes. Without this the grow pass feeds stretch slack
        // back into itself and diverges.
        let content_h = cached
            .map(|tl| {
                let n = tl.lines.len().max(1);
                if tl.line_heights.len() == n {
                    tl.line_heights.iter().sum()
                } else {
                    n as f32 * tl.line_h_px
                }
            })
            .unwrap_or(out.size.height);
        // Record for the RowScope baseline-alignment post-pass (+ grow pass).
        if let Some(nid) = nid {
            baselines_out.insert(
                nid,
                TextBaselines {
                    first,
                    last,
                    content_h,
                },
            );
        }
        taffy::LayoutOutput::from_sizes_and_baselines(
            out.size,
            out.scrollable_overflow_rect,
            taffy::Baselines {
                first: Some(first),
                last: Some(last),
            },
        )
    }

    pub(crate) fn measure_node(
        known: taffy::geometry::Size<Option<f32>>,
        avail: taffy::geometry::Size<AvailableSpace>,
        taffy_node: taffy::NodeId,
        ctx: Option<&NodeContext>,
        text_cache: &mut FxHashMap<TextCacheKey, TextLayout>,
        intrinsic_cache: &mut FxHashMap<NodeId, IntrinsicTextSize>,
        wrap_keys: &mut FxHashMap<NodeId, u32>,
        reverse_map: &FxHashMap<taffy::NodeId, NodeId>,
        tree: &ViewTree,
        font_px: &dyn Fn(Sp) -> f32,
        px: &dyn Fn(Dp) -> f32,
    ) -> (taffy::geometry::Size<f32>, Option<u32>) {
        let fill_axis = reverse_map
            .get(&taffy_node)
            .and_then(|id| tree.get(*id))
            .and_then(|node| node.modifier.fill_parent_max_size)
            .map(|(axis, _)| axis);

        let mut wrap_bits: Option<u32> = None;
        let mut size = Self::measure_node_inner(
            known,
            avail,
            taffy_node,
            ctx,
            text_cache,
            intrinsic_cache,
            wrap_keys,
            &mut wrap_bits,
            reverse_map,
            tree,
            font_px,
            px,
        );

        if let Some(axis) = fill_axis {
            let fill = |cur: f32, space: AvailableSpace| match space {
                AvailableSpace::Definite(max) if max > 0.0 => max.max(cur),
                _ => cur,
            };
            match axis {
                ScrollAxis::Vertical => size.height = fill(size.height, avail.height),
                ScrollAxis::Horizontal => size.width = fill(size.width, avail.width),
                ScrollAxis::Both => {
                    size.width = fill(size.width, avail.width);
                    size.height = fill(size.height, avail.height);
                }
            }
        }
        (size, wrap_bits)
    }

    fn measure_node_inner(
        known: taffy::geometry::Size<Option<f32>>,
        avail: taffy::geometry::Size<AvailableSpace>,
        taffy_node: taffy::NodeId,
        ctx: Option<&NodeContext>,
        text_cache: &mut FxHashMap<TextCacheKey, TextLayout>,
        intrinsic_cache: &mut FxHashMap<NodeId, IntrinsicTextSize>,
        wrap_keys: &mut FxHashMap<NodeId, u32>,
        wrap_bits_out: &mut Option<u32>,
        reverse_map: &FxHashMap<taffy::NodeId, NodeId>,
        tree: &ViewTree,
        font_px: &dyn Fn(Sp) -> f32,
        px: &dyn Fn(Dp) -> f32,
    ) -> taffy::geometry::Size<f32> {
        match ctx {
            Some(NodeContext::Text {
                text,
                font_sp,
                soft_wrap,
                max_lines,
                overflow,
                font_family,
                font_weight,
                font_style,
                letter_spacing,
                line_height,
                font_variation_settings,
                annotations,
                inline_content,
                on_text_layout,
            }) => {
                let inline_spans: &[repose_core::text::InlineTextSpan] =
                    inline_content.as_deref().unwrap_or(&[]);
                let has_annotations =
                    annotations.as_ref().is_some_and(|a| !a.is_empty()) || !inline_spans.is_empty();
                let size_px_val = font_px(*font_sp);
                let wrap_candidate = known.width.filter(|w| *w > 0.5).or(match avail.width {
                    AvailableSpace::Definite(w) if w > 0.5 => Some(w),
                    _ => None,
                });
                let letter_spacing_px = font_px(*letter_spacing);
                let regular_line_h = if line_height.0 > 0.0 {
                    font_px(*line_height)
                } else {
                    natural_line_height(size_px_val, *font_family, font_weight.0)
                };
                if wrap_candidate.is_none()
                    && let Some(node_id) = reverse_map.get(&taffy_node)
                    && let Some(entry) = intrinsic_cache.get(node_id)
                    && entry.size_px == size_px_val
                    && entry.font_family == *font_family
                    && entry.font_weight == *font_weight
                    && entry.font_style == *font_style
                    && entry.letter_spacing_px == letter_spacing_px
                    && entry.regular_line_h == regular_line_h
                    && entry.soft_wrap == *soft_wrap
                    && entry.max_lines == *max_lines
                    && entry.overflow == *overflow
                    && entry.font_variation_settings == *font_variation_settings
                    && entry.annotations == *annotations
                    && inline_content_eq(entry.inline_content.as_deref(), inline_content.as_deref())
                {
                    let sized = match avail.width {
                        AvailableSpace::MinContent => entry.min_h.map(|h| (entry.min_w, h)),
                        _ => entry.max_h.map(|h| (entry.max_w, h)),
                    };
                    if let Some((width, height)) = sized {
                        *wrap_bits_out = Some(width.to_bits());
                        wrap_keys.insert(*node_id, width.to_bits());
                        return taffy::geometry::Size { width, height };
                    }
                }
                if let Some(wrap_w) = wrap_candidate
                    && let Some(node_id) = reverse_map.get(&taffy_node)
                    && let Some(cached) = text_cache.get(&(*node_id, wrap_w.to_bits()))
                    && cached.wrap_w_px == wrap_w
                    && cached.size_px == size_px_val
                    && cached.font_family == *font_family
                    && cached.font_weight == *font_weight
                    && cached.font_style == *font_style
                    && cached.letter_spacing_px == letter_spacing_px
                    && cached.regular_line_h == regular_line_h
                    && cached.soft_wrap == *soft_wrap
                    && cached.max_lines == *max_lines
                    && cached.overflow == *overflow
                    && cached.font_variation_settings == *font_variation_settings
                    && cached.annotations == *annotations
                    && inline_content_eq(
                        cached.inline_content.as_deref(),
                        inline_content.as_deref(),
                    )
                {
                    let width = cached.line_widths.iter().copied().fold(0.0f32, f32::max);
                    let height = if has_annotations && !cached.line_heights.is_empty() {
                        cached.line_heights.iter().sum()
                    } else {
                        cached.line_h_px * cached.lines.len().max(1) as f32
                    };
                    *wrap_bits_out = Some(wrap_w.to_bits());
                    wrap_keys.insert(*node_id, wrap_w.to_bits());
                    return taffy::geometry::Size { width, height };
                }
                let fw = font_weight.0;
                let fs = if matches!(font_style, FontStyle::Italic) {
                    1
                } else {
                    0
                };

                let width_memo =
                    std::cell::RefCell::new(FxHashMap::<(usize, usize), f32>::default());
                let inline_delta = |start_b: usize, end_b: usize| -> f32 {
                    let mut delta = 0.0f32;
                    for span in inline_spans {
                        let is = span.start.max(start_b);
                        let ie = span.end.min(end_b);
                        if is < ie {
                            let object_w = measure_text(
                                &text[is..ie],
                                size_px_val,
                                TextMeasureConfig {
                                    font_family: *font_family,
                                    font_weight: fw,
                                    font_style: fs,
                                    letter_spacing: letter_spacing_px,
                                    ..Default::default()
                                },
                            )
                            .content_width();
                            delta += font_px(span.placeholder.width) - object_w;
                        }
                    }
                    delta
                };
                let annotated_width = |start_b: usize, end_b: usize| -> f32 {
                    if let Some(w) = width_memo.borrow().get(&(start_b, end_b)) {
                        return *w;
                    }
                    let w = if !has_annotations || start_b >= end_b {
                        measure_text(
                            &text[start_b..end_b],
                            size_px_val,
                            TextMeasureConfig {
                                font_family: *font_family,
                                font_weight: fw,
                                font_style: fs,
                                letter_spacing: letter_spacing_px,
                                font_variation_settings: font_variation_settings
                                    .as_deref()
                                    .map(str::to_owned),
                                ..Default::default()
                            },
                        )
                        .content_width()
                    } else {
                        let annos = annotations.as_deref().unwrap_or(&[]);
                        let mut width = 0.0f32;
                        let mut cursor = start_b;
                        // A centred stroke only overhangs the measured range where a stroked
                        // span touches that edge; interior overhangs land on neighbouring
                        // text and add nothing.
                        let mut leading_expand: Option<f32> = None;
                        let mut trailing_expand: Option<f32> = None;
                        for span in annos.iter().filter(|s| s.start < end_b && s.end > start_b) {
                            let seg_start = span.start.max(start_b);
                            let seg_end = span.end.min(end_b);
                            if seg_start > cursor {
                                let seg_text = &text[cursor..seg_start];
                                if !seg_text.is_empty() {
                                    width += measure_text(
                                        seg_text,
                                        size_px_val,
                                        TextMeasureConfig {
                                            font_family: *font_family,
                                            font_weight: fw,
                                            font_style: fs,
                                            letter_spacing: letter_spacing_px,
                                            font_variation_settings: font_variation_settings
                                                .as_deref()
                                                .map(str::to_owned),
                                            ..Default::default()
                                        },
                                    )
                                    .content_width();
                                }
                            }
                            let seg_text = &text[seg_start..seg_end];
                            if !seg_text.is_empty() {
                                let seg_font_sp = span.style.font_size.unwrap_or(*font_sp);
                                let seg_px = font_px(seg_font_sp);
                                let seg_fw = span.style.font_weight.unwrap_or(font_weight.0);
                                let seg_fs = span.style.font_style.unwrap_or(fs);
                                let seg_ls = span.style.letter_spacing.unwrap_or(*letter_spacing);
                                let seg_family = span.style.font_family.or(*font_family);
                                width += measure_text(
                                    seg_text,
                                    seg_px,
                                    TextMeasureConfig {
                                        font_family: seg_family,
                                        font_weight: seg_fw,
                                        font_style: seg_fs,
                                        letter_spacing: font_px(seg_ls),
                                        font_variation_settings: span
                                            .style
                                            .font_variation_settings
                                            .clone()
                                            .or_else(|| {
                                                font_variation_settings
                                                    .as_deref()
                                                    .map(str::to_owned)
                                            }),
                                        ..Default::default()
                                    },
                                )
                                .content_width();
                                if let Some(
                                    repose_core::DrawStyle::Stroke { width: sw, .. }
                                    | repose_core::DrawStyle::FillAndStroke { width: sw, .. },
                                ) = &span.style.draw_style
                                {
                                    let half = *sw * seg_px * 0.5;
                                    if seg_start == start_b {
                                        leading_expand.get_or_insert(half);
                                    }
                                    if seg_end == end_b {
                                        trailing_expand = Some(half);
                                    }
                                }
                            }
                            cursor = seg_end;
                        }
                        if cursor < end_b {
                            let seg_text = &text[cursor..end_b];
                            if !seg_text.is_empty() {
                                width += measure_text(
                                    seg_text,
                                    size_px_val,
                                    TextMeasureConfig {
                                        font_family: *font_family,
                                        font_weight: fw,
                                        font_style: fs,
                                        letter_spacing: letter_spacing_px,
                                        font_variation_settings: font_variation_settings
                                            .as_deref()
                                            .map(str::to_owned),
                                        ..Default::default()
                                    },
                                )
                                .content_width();
                            }
                        }
                        width += leading_expand.unwrap_or(0.0) + trailing_expand.unwrap_or(0.0);
                        width
                    };
                    let w = w + inline_delta(start_b, end_b);
                    width_memo.borrow_mut().insert((start_b, end_b), w);
                    w
                };

                let max_content_w = if has_annotations {
                    let mut start = 0;
                    text.split('\n')
                        .map(|line| {
                            let end = start + line.len();
                            let width = annotated_width(start, end);
                            start = end + 1;
                            width
                        })
                        .fold(0.0f32, f32::max)
                } else {
                    measure_text(
                        text,
                        size_px_val,
                        TextMeasureConfig {
                            font_family: *font_family,
                            font_weight: fw,
                            font_style: fs,
                            letter_spacing: letter_spacing_px,
                            font_variation_settings: font_variation_settings
                                .as_deref()
                                .map(str::to_owned),
                            ..Default::default()
                        },
                    )
                    .content_width()
                    .max(0.0)
                };

                let mut min_content_w = 0.0f32;
                if has_annotations {
                    let mut byte_offset = 0usize;
                    for token in text.split_word_bounds() {
                        let tok_start = byte_offset;
                        let tok_end = tok_start + token.len();
                        byte_offset = tok_end;
                        let trimmed = token.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        let ww = annotated_width(tok_start, tok_end);
                        min_content_w = min_content_w.max(ww);
                    }
                    if min_content_w <= 0.0 {
                        min_content_w = max_content_w;
                    }
                } else {
                    for w in text.split_whitespace() {
                        let ww = measure_text(
                            w,
                            size_px_val,
                            TextMeasureConfig {
                                font_family: *font_family,
                                font_weight: fw,
                                font_style: fs,
                                letter_spacing: letter_spacing_px,
                                font_variation_settings: font_variation_settings
                                    .as_deref()
                                    .map(str::to_owned),
                                ..Default::default()
                            },
                        )
                        .content_width();
                        min_content_w = min_content_w.max(ww);
                    }
                    if min_content_w <= 0.0 {
                        min_content_w = max_content_w;
                    }
                }

                let wrap_w_px = if let Some(w) = known.width.filter(|w| *w > 0.5) {
                    w
                } else {
                    match avail.width {
                        AvailableSpace::Definite(w) if w > 0.5 => w,
                        AvailableSpace::MinContent => min_content_w,
                        AvailableSpace::MaxContent => max_content_w,
                        _ => max_content_w,
                    }
                };

                let fvs = font_variation_settings.as_deref();
                // Whether the layout had to drop or elide text.
                let mut layout_overflow = false;
                let (lines, line_ranges): (Vec<String>, Vec<(usize, usize)>) = if *soft_wrap {
                    if has_annotations {
                        let width_of = |s: usize, e: usize| annotated_width(s, e);
                        if !text.contains('\n') && max_content_w <= wrap_w_px + 0.5 {
                            (vec![text.clone()], vec![(0, text.len())])
                        } else {
                            let mut all_ranges: Vec<(usize, usize)> = Vec::new();
                            let mut truncated = false;
                            let mut line0_start = 0usize;
                            let max_lines_remaining =
                                |out_len: usize| max_lines.map(|ml| ml.saturating_sub(out_len));
                            let wrap_hard =
                                |start: usize,
                                 end: usize,
                                 max_lines_opt: Option<usize>,
                                 width_of: &dyn Fn(usize, usize) -> f32|
                                 -> (Vec<(usize, usize)>, bool) {
                                    if start >= end {
                                        return (vec![(start, start)], false);
                                    }
                                    if width_of(start, end) <= wrap_w_px + 0.5 {
                                        return (vec![(start, end)], false);
                                    }
                                    let mut out = Vec::new();
                                    let mut line_start = start;
                                    let mut best_break = line_start;
                                    let mut t = false;
                                    let units =
                                        repose_text::breakable_units(&text[line_start..end]);
                                    for &(unit_start, unit_end) in &units {
                                        let tok_abs_start = start + unit_start;
                                        let tok_abs_end = start + unit_end;
                                        let tok = &text[tok_abs_start..tok_abs_end];
                                        let w = width_of(line_start, tok_abs_end);
                                        if w <= wrap_w_px + 0.5 {
                                            best_break = tok_abs_end;
                                            continue;
                                        }
                                        if best_break > line_start {
                                            out.push((line_start, best_break));
                                            line_start = best_break;
                                        } else {
                                            let mut cut = tok_abs_start;
                                            for (ofs, g) in tok.grapheme_indices(true) {
                                                let next = tok_abs_start + ofs + g.len();
                                                if width_of(line_start, next) <= wrap_w_px + 0.5 {
                                                    cut = next;
                                                } else {
                                                    break;
                                                }
                                            }
                                            if cut == line_start
                                                && let Some((ofs, gr)) =
                                                    tok.grapheme_indices(true).next()
                                            {
                                                cut = tok_abs_start + ofs + gr.len();
                                            }
                                            out.push((line_start, cut));
                                            line_start = cut;
                                        }
                                        if let Some(ml) = max_lines_opt
                                            && out.len() >= ml
                                        {
                                            t = true;
                                            break;
                                        }
                                        best_break = line_start;
                                    }
                                    if !t
                                        && line_start < end
                                        && max_lines_opt.is_none_or(|ml| out.len() < ml)
                                    {
                                        out.push((line_start, end));
                                    }
                                    (out, t)
                                };
                            for (i, ch) in text.char_indices() {
                                if ch == '\n' {
                                    let (mut ranges, tr) = wrap_hard(
                                        line0_start,
                                        i,
                                        max_lines_remaining(all_ranges.len()),
                                        &width_of,
                                    );
                                    all_ranges.append(&mut ranges);
                                    if tr {
                                        truncated = true;
                                        break;
                                    }
                                    line0_start = i + 1;
                                    if let Some(ml) = max_lines
                                        && all_ranges.len() >= *ml
                                    {
                                        truncated = true;
                                        break;
                                    }
                                }
                            }
                            if !truncated {
                                let (mut ranges, tr) = wrap_hard(
                                    line0_start,
                                    text.len(),
                                    max_lines_remaining(all_ranges.len()),
                                    &width_of,
                                );
                                all_ranges.append(&mut ranges);
                                truncated = tr;
                                layout_overflow = tr;
                            }
                            if all_ranges.is_empty() {
                                all_ranges.push((0, 0));
                            }
                            let mut lns: Vec<String> = all_ranges
                                .iter()
                                .map(|&(s, e)| text[s..e].to_string())
                                .collect();
                            if truncated
                                && matches!(overflow, TextOverflow::Ellipsis)
                                && let Some(last) = lns.last_mut()
                            {
                                let with_tail = format!("{}…", last);
                                *last = repose_text::ellipsize_line(
                                    &with_tail,
                                    size_px_val,
                                    wrap_w_px,
                                    fw,
                                    fs,
                                    letter_spacing_px,
                                    fvs,
                                );
                            }
                            (lns, all_ranges)
                        }
                    } else {
                        let (ranges, truncated) = repose_text::wrap_line_ranges(
                            text,
                            size_px_val,
                            wrap_w_px,
                            *max_lines,
                            true,
                            fw,
                            fs,
                            letter_spacing_px,
                            fvs,
                        );
                        let mut lns: Vec<String> = ranges
                            .iter()
                            .map(|&(s, e)| text[s..e].to_string())
                            .collect();
                        layout_overflow = truncated;
                        if truncated
                            && matches!(overflow, TextOverflow::Ellipsis)
                            && let Some(last) = lns.last_mut()
                        {
                            let with_tail = format!("{}…", last);
                            *last = repose_text::ellipsize_line(
                                &with_tail,
                                size_px_val,
                                wrap_w_px,
                                fw,
                                fs,
                                letter_spacing_px,
                                fvs,
                            );
                        }
                        (lns, ranges)
                    }
                } else if matches!(overflow, TextOverflow::Ellipsis) {
                    layout_overflow = true;
                    let elided = repose_text::ellipsize_line(
                        text,
                        size_px_val,
                        wrap_w_px,
                        fw,
                        fs,
                        letter_spacing_px,
                        fvs,
                    );
                    let elided_len = elided.len();
                    (vec![elided], vec![(0, elided_len)])
                } else {
                    let len = text.len();
                    (vec![text.clone()], vec![(0, len)])
                };

                let (line_widths, line_heights): (Vec<f32>, Vec<f32>) = if has_annotations {
                    let annos = annotations.as_deref().unwrap_or(&[]);
                    let mut widths = Vec::with_capacity(lines.len());
                    let mut heights = Vec::with_capacity(lines.len());
                    for (idx, _) in lines.iter().enumerate() {
                        let (s, e) = line_ranges[idx];
                        let w = annotated_width(s, e);
                        widths.push(w);
                        let mut max_h = regular_line_h;
                        for span in inline_spans.iter().filter(|sp| sp.start < e && sp.end > s) {
                            max_h = max_h.max(font_px(span.placeholder.height));
                        }
                        for span in annos.iter().filter(|sp| sp.start < e && sp.end > s) {
                            let seg_font_sp = span.style.font_size.unwrap_or(*font_sp);
                            let seg_px = font_px(seg_font_sp);
                            let seg_line_h = if let Some(lh) = span.style.line_height {
                                if lh.0 > 0.0 { font_px(lh) } else { seg_px }
                            } else if line_height.0 > 0.0 {
                                font_px(*line_height)
                            } else {
                                seg_px
                            };
                            let baseline = span
                                .style
                                .baseline_shift
                                .map(|b| b.0 * seg_px)
                                .unwrap_or(0.0);
                            let stroke_expand = if let Some(
                                repose_core::DrawStyle::Stroke { width, .. }
                                | repose_core::DrawStyle::FillAndStroke { width, .. },
                            ) = &span.style.draw_style
                            {
                                *width * seg_px * 0.5
                            } else {
                                0.0
                            };
                            let natural = natural_line_height(
                                seg_px,
                                span.style.font_family.or(*font_family),
                                span.style.font_weight.unwrap_or(font_weight.0),
                            );
                            let height =
                                natural.max(seg_line_h) + 2.0 * (baseline.abs() + stroke_expand);
                            max_h = max_h.max(height);
                        }
                        heights.push(max_h);
                    }
                    (widths, heights)
                } else {
                    let ws: Vec<f32> = lines
                        .iter()
                        .map(|line| {
                            measure_text(
                                line,
                                size_px_val,
                                TextMeasureConfig {
                                    font_family: *font_family,
                                    font_weight: fw,
                                    font_style: fs,
                                    letter_spacing: letter_spacing_px,
                                    font_variation_settings: font_variation_settings
                                        .as_deref()
                                        .map(str::to_owned),
                                    ..Default::default()
                                },
                            )
                            .content_width()
                        })
                        .collect();
                    let hs = vec![regular_line_h; lines.len()];
                    (ws, hs)
                };
                let max_line_w = line_widths.iter().copied().fold(0.0f32, f32::max);
                let cache_line_h = if has_annotations {
                    line_heights.iter().copied().fold(0.0f32, f32::max)
                } else {
                    regular_line_h
                };
                let total_h: f32 = if has_annotations {
                    line_heights.iter().copied().sum()
                } else {
                    cache_line_h * lines.len().max(1) as f32
                };

                if let Some(node_id) = reverse_map.get(&taffy_node) {
                    *wrap_bits_out = Some(wrap_w_px.to_bits());
                    wrap_keys.insert(*node_id, wrap_w_px.to_bits());
                    while text_cache
                        .keys()
                        .filter(|(id, bits)| *id == *node_id && *bits != wrap_w_px.to_bits())
                        .count()
                        >= 4
                    {
                        let stale = text_cache
                            .keys()
                            .find(|(id, bits)| *id == *node_id && *bits != wrap_w_px.to_bits())
                            .copied();
                        match stale {
                            Some(key) => {
                                text_cache.remove(&key);
                            }
                            None => break,
                        }
                    }
                    // Speculative min/max-content probes must not report.
                    let final_measure =
                        known.width.is_some() || matches!(avail.width, AvailableSpace::Definite(_));
                    if final_measure && let Some(cb) = &on_text_layout {
                        let (ascent, descent) = repose_text::primary_font_vertical_metrics(
                            *font_family,
                            font_weight.0,
                            size_px_val,
                        );
                        let mut top = 0.0f32;
                        let mut infos = Vec::with_capacity(lines.len());
                        for (i, range) in line_ranges.iter().enumerate() {
                            let h = line_heights.get(i).copied().unwrap_or(cache_line_h);
                            let w = line_widths.get(i).copied().unwrap_or(0.0);
                            let half_leading = ((h - (ascent + descent)) * 0.5).max(0.0);
                            infos.push(repose_core::TextLineInfo {
                                start: range.0,
                                end: range.1,
                                top,
                                baseline: top + half_leading + ascent,
                                bottom: top + h,
                                left: 0.0,
                                right: w,
                                width: w,
                            });
                            top += h;
                        }
                        cb(&repose_core::TextLayoutResult {
                            line_count: infos.len(),
                            width_px: max_line_w,
                            height_px: total_h,
                            first_baseline: infos.first().map(|l| l.baseline).unwrap_or(0.0),
                            last_baseline: infos.last().map(|l| l.baseline).unwrap_or(0.0),
                            did_overflow_width: false,
                            did_overflow_height: layout_overflow,
                            lines: infos,
                        });
                    }
                    text_cache.insert(
                        (*node_id, wrap_w_px.to_bits()),
                        TextLayout {
                            lines: lines.clone(),
                            line_ranges,
                            size_px: size_px_val,
                            wrap_w_px,
                            font_family: *font_family,
                            font_weight: *font_weight,
                            font_style: *font_style,
                            letter_spacing_px,
                            regular_line_h,
                            soft_wrap: *soft_wrap,
                            max_lines: *max_lines,
                            overflow: *overflow,
                            font_variation_settings: font_variation_settings.clone(),
                            annotations: annotations.clone(),
                            inline_content: inline_content.clone(),
                            line_h_px: cache_line_h,
                            line_widths,
                            line_heights: if has_annotations {
                                line_heights.clone()
                            } else {
                                vec![]
                            },
                        },
                    );
                    let prev = intrinsic_cache.get(node_id).filter(|e| {
                        e.size_px == size_px_val
                            && e.font_family == *font_family
                            && e.font_weight == *font_weight
                            && e.font_style == *font_style
                            && e.letter_spacing_px == letter_spacing_px
                            && e.regular_line_h == regular_line_h
                            && e.soft_wrap == *soft_wrap
                            && e.max_lines == *max_lines
                            && e.overflow == *overflow
                            && e.font_variation_settings == *font_variation_settings
                            && e.annotations == *annotations
                            && inline_content_eq(
                                e.inline_content.as_deref(),
                                inline_content.as_deref(),
                            )
                    });
                    let mut entry = IntrinsicTextSize {
                        size_px: size_px_val,
                        font_family: *font_family,
                        font_weight: *font_weight,
                        font_style: *font_style,
                        letter_spacing_px,
                        regular_line_h,
                        soft_wrap: *soft_wrap,
                        max_lines: *max_lines,
                        overflow: *overflow,
                        font_variation_settings: font_variation_settings.clone(),
                        annotations: annotations.clone(),
                        inline_content: inline_content.clone(),
                        min_w: min_content_w,
                        max_w: max_content_w,
                        min_h: None,
                        max_h: None,
                    };
                    if wrap_w_px == min_content_w {
                        entry.min_h = Some(total_h);
                    } else if let Some(prev_h) = prev.and_then(|e| e.min_h) {
                        entry.min_h = Some(prev_h);
                    }
                    if wrap_w_px == max_content_w {
                        entry.max_h = Some(total_h);
                    } else if let Some(prev_h) = prev.and_then(|e| e.max_h) {
                        entry.max_h = Some(prev_h);
                    }
                    intrinsic_cache.insert(*node_id, entry);
                }
                taffy::geometry::Size {
                    width: max_line_w,
                    height: total_h,
                }
            }
            Some(NodeContext::TextInput {
                multiline,
                value,
                hint,
                min_lines,
                max_lines,
                font_sp,
                line_height,
                font_family,
                font_weight,
                font_style,
                letter_spacing,
                font_variation_settings,
            }) => {
                let (font_px_value, line_height_px) = TextFieldMetrics::line_dimensions(
                    *font_sp,
                    *line_height,
                    *font_family,
                    font_weight.unwrap_or(400),
                    font_px,
                );
                let metrics = TextFieldMetrics {
                    font_px: font_px_value,
                    font_family: *font_family,
                    font_weight: font_weight.unwrap_or(400),
                    font_style: font_style.unwrap_or(0),
                    letter_spacing_px: font_px(*letter_spacing),
                    font_variation_settings: font_variation_settings.clone(),
                    line_height_px,
                };
                let transformed;
                let display: &str = if !value.is_empty() {
                    let vt = reverse_map
                        .get(&taffy_node)
                        .and_then(|nid| tree.get(*nid))
                        .and_then(|n| n.modifier.text_input.as_ref())
                        .and_then(|ti| ti.visual_transformation.clone());
                    match vt {
                        Some(vt) => {
                            transformed = vt
                                .filter(&repose_core::AnnotatedString::new(value.clone(), vec![]))
                                .text
                                .text
                                .clone();
                            &transformed
                        }
                        None => value,
                    }
                } else {
                    hint
                };
                let longest_w = display
                    .split('\n')
                    .map(|line| {
                        measure_text(line, metrics.font_px, metrics.measure_config())
                            .content_width()
                    })
                    .fold(0.0f32, f32::max);
                let longest_word_w = display
                    .split_whitespace()
                    .map(|word| {
                        measure_text(word, metrics.font_px, metrics.measure_config())
                            .content_width()
                    })
                    .fold(0.0f32, f32::max);
                let definite_w = known.width.or(match avail.width {
                    AvailableSpace::Definite(w) if w > 0.5 => Some(w),
                    _ => None,
                });
                let width = definite_w.unwrap_or_else(|| match avail.width {
                    AvailableSpace::MinContent => px(Dp(48.0)).max(longest_word_w),
                    _ => longest_w,
                });
                let lo = (*min_lines).max(1);
                let hi = max_lines.map(|m| m.max(lo)).unwrap_or(usize::MAX);
                let lines = if *multiline {
                    if display.is_empty() {
                        *min_lines
                    } else {
                        let wrap_w = definite_w.unwrap_or_else(|| longest_w.max(1.0));
                        layout_text_area_with_metrics(display, wrap_w, &metrics)
                            .ranges
                            .len()
                    }
                } else {
                    1
                }
                .clamp(lo, hi);
                let computed_h = lines as f32 * metrics.line_height_px;
                let height = known.height.unwrap_or_else(|| match avail.height {
                    AvailableSpace::Definite(h) if h > 0.5 => computed_h.min(h),
                    _ => computed_h,
                });
                taffy::geometry::Size { width, height }
            }
            Some(NodeContext::Image {
                w: intrinsic_w,
                h: intrinsic_h,
                fit,
            }) => {
                // Mirrors Compose's `PainterNode.modifyConstraints`: an
                // unspecified axis takes the image's natural size, the pair is
                // scaled by `ImageFit`, and the result is left for Taffy to
                // clamp against the incoming min/max and available space
                // (Compose does the same with `constrainWidth`/`constrainHeight`).
                //
                // A definite `known` dimension comes from a size/fill
                // modifier and wins outright, which is Compose's `hasFixed`
                // short-circuit: e.g. `width(120.dp)` on a 100x50 source gives
                // 120x50, not a scaled-up 120x72.
                if *intrinsic_w <= 0.0 || *intrinsic_h <= 0.0 {
                    return taffy::geometry::Size::ZERO;
                }
                let target_w = known.width.unwrap_or(*intrinsic_w);
                let target_h = known.height.unwrap_or(*intrinsic_h);
                if target_w <= 0.0 || target_h <= 0.0 {
                    return taffy::geometry::Size::ZERO;
                }
                let (scale_x, scale_y) =
                    fit.scale_factor((*intrinsic_w, *intrinsic_h), (target_w, target_h));
                taffy::geometry::Size {
                    width: intrinsic_w * scale_x,
                    height: intrinsic_h * scale_y,
                }
            }
            _ => taffy::geometry::Size::ZERO,
        }
    }
}
