#![allow(non_snake_case)]

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;

use repose_core::input::{PointerButton, PointerEventKind};
use repose_core::*;
use repose_tree::NodeId;
use rustc_hash::{FxHashMap, FxHashSet, FxHasher};

use crate::Interactions;
use repose_core::animation::{AnimationSpec, CubicBezier, Easing};
use web_time::Duration;

use crate::anim::{animate_color, animate_f32_from, animate_f32_snapping};
use crate::hit_testing::{HitContext, register_hit, restore_metadata};
use crate::text_selection::{SelectionLine, push_selection, selection_brush, selection_rects};
use crate::textfield::{TextFieldState, TextMeasureConfig, byte_to_char_index, measure_text};

use super::*;

fn text_align_offset(align: TextAlign, rtl: bool, available: f32, text_w: f32) -> f32 {
    let leftover = (available - text_w).max(0.0);
    match align {
        TextAlign::Center => leftover * 0.5,
        TextAlign::Right => leftover,
        TextAlign::Left | TextAlign::Justify => 0.0,
        TextAlign::End => {
            if rtl {
                0.0
            } else {
                leftover
            }
        }
        TextAlign::Start | TextAlign::Unspecified => {
            if rtl {
                leftover
            } else {
                0.0
            }
        }
    }
}

pub(crate) struct DeferredPaint {
    node_id: NodeId,
    parent_offset_px: (f32, f32),
    alpha_accum: f32,
    sem_parent: Option<u64>,
    interaction_source: Option<u64>,
    focus_group_stack: Vec<u64>,
    hit_context: HitContext,
    z: f32,
    order: usize,
}

struct PaintedDeferred {
    z: f32,
    order: usize,
    modal: bool,
    scene: Scene,
    hits: Vec<HitRegion>,
    sems: Vec<SemNode>,
}

fn rects_close(a: Rect, b: Rect) -> bool {
    (a.x - b.x).abs() <= 0.01
        && (a.y - b.y).abs() <= 0.01
        && (a.w - b.w).abs() <= 0.01
        && (a.h - b.h).abs() <= 0.01
}

fn bounds_transform(from: Rect, to: Rect) -> Transform {
    let scale_x = if from.w.abs() > 1e-4 {
        to.w / from.w
    } else {
        1.0
    };
    let scale_y = if from.h.abs() > 1e-4 {
        to.h / from.h
    } else {
        1.0
    };
    Transform {
        translate_x: to.x - from.x * scale_x,
        translate_y: to.y - from.y * scale_y,
        scale_x,
        scale_y,
        rotate: 0.0,
        shear_x: 0.0,
        shear_y: 0.0,
        origin_x: 0.0,
        origin_y: 0.0,
        perspective: [0.0, 0.0, 1.0],
        ..Transform::default()
    }
}

fn transform_rect(transform: &Transform, rect: Rect) -> Rect {
    let corners = [
        Vec2 {
            x: rect.x,
            y: rect.y,
        },
        Vec2 {
            x: rect.x + rect.w,
            y: rect.y,
        },
        Vec2 {
            x: rect.x + rect.w,
            y: rect.y + rect.h,
        },
        Vec2 {
            x: rect.x,
            y: rect.y + rect.h,
        },
    ];
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;
    for corner in corners {
        let point = transform.apply_projective(corner);
        min_x = min_x.min(point.x);
        min_y = min_y.min(point.y);
        max_x = max_x.max(point.x);
        max_y = max_y.max(point.y);
    }
    Rect {
        x: min_x,
        y: min_y,
        w: max_x - min_x,
        h: max_y - min_y,
    }
}

fn matrix_is_identity(matrix: &[f32; 9]) -> bool {
    const IDENTITY: [f32; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    matrix
        .iter()
        .zip(IDENTITY)
        .all(|(value, expected)| (value - expected).abs() < 1e-5)
}

impl LayoutEngine {
    fn notify_layout(
        &mut self,
        view_id: u64,
        modifier: &Modifier,
        mut rect: Rect,
        context: &HitContext,
    ) {
        if self.suppress_position_callbacks
            || (modifier.on_globally_positioned.is_none() && modifier.on_size_changed.is_none())
        {
            return;
        }
        let origin = context.to_world(Vec2 {
            x: rect.x,
            y: rect.y,
        });
        rect.x = origin.x;
        rect.y = origin.y;
        let scale_bits = repose_core::locals::effective_density_scale().to_bits();
        let previous = self.prev_observed_rects.insert(view_id, (rect, scale_bits));
        if previous == Some((rect, scale_bits)) {
            return;
        }
        if let Some(callback) = &modifier.on_globally_positioned {
            callback(rect);
        }
        let size_changed = match previous {
            None => true,
            Some((r, bits)) => (r.w, r.h) != (rect.w, rect.h) || bits != scale_bits,
        };
        if let Some(callback) = &modifier.on_size_changed
            && size_changed
        {
            callback(Vec2 {
                x: rect.w,
                y: rect.h,
            });
        }
    }

    pub(crate) fn walk_tick(&self, _root_id: NodeId) {
        for &id in &self.scroll_node_ids {
            let Some(node) = self.tree.get(id) else {
                continue;
            };
            let Some(scroll) = &node.modifier.scroll else {
                continue;
            };
            let (set_parent, tick) = match scroll {
                ScrollBinding::Vertical(b) | ScrollBinding::Horizontal(b) => {
                    (&b.set_nested_scroll_parent, &b.tick)
                }
                ScrollBinding::Both(b) => (&b.set_nested_scroll_parent, &b.tick),
            };
            if let Some(set_parent) = set_parent {
                set_parent(self.find_ancestor_nested_scroll(id));
            }
            if let Some(tick) = tick {
                tick();
            }
        }
    }

    pub(crate) fn paint(
        &mut self,
        root_id: NodeId,
        textfield_states: &HashMap<u64, Rc<RefCell<TextFieldState>>>,
        interactions: &Interactions,
        focused: Option<u64>,
        font_px: &dyn Fn(Sp) -> f32,
    ) -> (Scene, Vec<HitRegion>, Vec<SemNode>) {
        crate::hit_testing::begin_hit_metadata_frame();
        self.shared_element_bundles.clear();
        let mut scene = Scene {
            clear_color: locals::theme().background,
            nodes: vec![],
        };
        let mut hits = Vec::new();
        let mut sems = Vec::new();
        let mut deferred: Vec<DeferredPaint> = Vec::new();

        self.walk_paint(
            root_id,
            &mut scene,
            &mut hits,
            &mut sems,
            textfield_states,
            interactions,
            focused,
            (0.0, 0.0),
            1.0,
            None,
            None,
            &HitContext::root(),
            font_px,
            true,
            &mut deferred,
            false,
            None,
        );

        // Emit before deferred paint: a bundle's anchors are indices into the
        // scene the walk built, and the deferred pass reorders that scene.
        self.emit_shared_elements(&mut scene, &mut hits, &mut sems);

        let focus_stack_before_replay = self.focus_group_stack.clone();
        let mut pending = std::mem::take(&mut deferred);
        let mut next_order = pending.len();
        let mut painted = Vec::new();
        while !pending.is_empty() {
            pending.sort_unstable_by(|a, b| {
                b.z.partial_cmp(&a.z)
                    .unwrap_or(Ordering::Equal)
                    .then_with(|| b.order.cmp(&a.order))
            });
            let item = pending.pop().expect("deferred queue is non-empty");
            let modifier = &self.tree.get(item.node_id).unwrap().modifier;
            let modal = modifier.modal_overlay;
            let closing = modal && modifier.disabled;
            self.focus_group_stack = item.focus_group_stack.clone();
            let mut nested = Vec::new();
            let mut local_scene = Scene {
                clear_color: scene.clear_color,
                nodes: Vec::new(),
            };
            let mut local_hits = Vec::new();
            let mut local_sems = Vec::new();
            self.walk_paint(
                item.node_id,
                &mut local_scene,
                &mut local_hits,
                &mut local_sems,
                textfield_states,
                interactions,
                focused,
                item.parent_offset_px,
                item.alpha_accum,
                item.sem_parent,
                item.interaction_source,
                &item.hit_context,
                font_px,
                true,
                &mut nested,
                modal,
                Some(item.node_id),
            );
            if closing {
                local_hits.clear();
                local_sems.clear();
            }
            for h in &mut local_hits {
                h.z_index += item.z;
            }
            painted.push(PaintedDeferred {
                z: item.z,
                order: item.order,
                modal,
                scene: local_scene,
                hits: local_hits,
                sems: local_sems,
            });
            for mut nested_item in nested {
                nested_item.order = next_order;
                next_order += 1;
                pending.push(nested_item);
            }
        }
        self.focus_group_stack = focus_stack_before_replay;
        painted.sort_by(|a, b| {
            a.z.partial_cmp(&b.z)
                .unwrap_or(Ordering::Equal)
                .then_with(|| a.order.cmp(&b.order))
        });

        let base_nodes = std::mem::take(&mut scene.nodes);
        let mut before_nodes = Vec::new();
        let mut after_nodes = Vec::new();
        let mut before_hits = Vec::new();
        let mut after_hits = Vec::new();
        let mut before_sems = Vec::new();
        let mut after_sems = Vec::new();
        for item in painted {
            if item.modal {
                hits.clear();
                sems.clear();
                before_hits.clear();
                before_sems.clear();
                after_hits.clear();
                after_sems.clear();
            }
            if item.z < 0.0 {
                before_nodes.extend(item.scene.nodes);
                before_hits.extend(item.hits);
                before_sems.extend(item.sems);
            } else {
                after_nodes.extend(item.scene.nodes);
                after_hits.extend(item.hits);
                after_sems.extend(item.sems);
            }
        }
        scene.nodes = before_nodes;
        scene.nodes.extend(base_nodes);
        scene.nodes.extend(after_nodes);
        hits.extend(before_hits);
        hits.extend(after_hits);
        sems.extend(before_sems);
        sems.extend(after_sems);

        let focus_order: Vec<u64> = hits
            .iter()
            .filter(|hit| hit.focusable)
            .map(|hit| hit.id)
            .collect();
        repose_core::runtime::set_focus_order(focus_order);

        if !hits.is_empty() {
            hits.sort_by(|a, b| a.z_index.partial_cmp(&b.z_index).unwrap_or(Ordering::Equal));

            let hit_ids: FxHashSet<u64> = hits.iter().map(|hit| hit.id).collect();
            let mut parents: FxHashMap<u64, Option<u64>> = FxHashMap::default();
            let mut stack: Vec<(NodeId, Option<u64>)> = vec![(root_id, None)];
            while let Some((id, nearest_hit)) = stack.pop() {
                let view_id = self.view_ids.get(&id).copied().unwrap_or(0);
                let next_nearest = if view_id != 0 && hit_ids.contains(&view_id) {
                    parents.insert(view_id, nearest_hit);
                    Some(view_id)
                } else {
                    nearest_hit
                };
                if let Some(node) = self.tree.get(id) {
                    for &child in node.children.iter() {
                        stack.push((child, next_nearest));
                    }
                }
            }
            for hit in &mut hits {
                hit.parent = parents.get(&hit.id).copied().flatten();
            }
        }

        crate::hit_testing::prune_hit_metadata();
        (scene, hits, sems)
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_shared_element(
        &mut self,
        node_id: NodeId,
        state: SharedElementState,
        scene: &mut Scene,
        hits: &mut Vec<HitRegion>,
        sems: &mut Vec<SemNode>,
        textfield_states: &HashMap<u64, Rc<RefCell<TextFieldState>>>,
        interactions: &Interactions,
        focused: Option<u64>,
        parent_offset_px: (f32, f32),
        alpha_accum: f32,
        sem_parent: Option<u64>,
        interaction_source: Option<u64>,
        hit_context: &HitContext,
        font_px: &dyn Fn(Sp) -> f32,
    ) {
        let layout = self.layout_for_node(node_id);
        let rect = repose_core::Rect {
            x: parent_offset_px.0 + layout.location.x,
            y: parent_offset_px.1 + layout.location.y,
            w: layout.size.width,
            h: layout.size.height,
        };
        let world_rect = hit_context.project_rect(rect);
        let local_to_world = hit_context.local_to_world();
        let scene_index = scene.nodes.len();
        let hit_index = hits.len();
        let sem_index = sems.len();

        let mut bundle_scene = Scene {
            clear_color: scene.clear_color,
            nodes: Vec::new(),
        };
        let mut bundle_hits = Vec::new();
        let mut bundle_sems = Vec::new();
        let mut deferred = Vec::new();

        self.shared_element_depth += 1;
        self.walk_paint(
            node_id,
            &mut bundle_scene,
            &mut bundle_hits,
            &mut bundle_sems,
            textfield_states,
            interactions,
            focused,
            parent_offset_px,
            alpha_accum,
            sem_parent,
            interaction_source,
            hit_context,
            font_px,
            true,
            &mut deferred,
            false,
            None,
        );
        self.shared_element_depth -= 1;

        self.replay_shared_deferred(
            deferred,
            &mut bundle_scene,
            &mut bundle_hits,
            &mut bundle_sems,
            textfield_states,
            interactions,
            focused,
            font_px,
        );

        self.shared_element_bundles.push(SharedElementBundle {
            state,
            world_rect,
            local_to_world,
            scene_index,
            hit_index,
            sem_index,
            scene: bundle_scene.nodes,
            hits: bundle_hits,
            sems: bundle_sems,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn replay_shared_deferred(
        &mut self,
        mut pending: Vec<DeferredPaint>,
        scene: &mut Scene,
        hits: &mut Vec<HitRegion>,
        sems: &mut Vec<SemNode>,
        textfield_states: &HashMap<u64, Rc<RefCell<TextFieldState>>>,
        interactions: &Interactions,
        focused: Option<u64>,
        font_px: &dyn Fn(Sp) -> f32,
    ) {
        if pending.is_empty() {
            return;
        }
        let saved_focus = self.focus_group_stack.clone();
        let mut next_order = pending.len();
        while !pending.is_empty() {
            pending.sort_unstable_by(|a, b| {
                b.z.partial_cmp(&a.z)
                    .unwrap_or(Ordering::Equal)
                    .then_with(|| b.order.cmp(&a.order))
            });
            let item = pending.pop().expect("shared deferred queue is non-empty");
            self.focus_group_stack = item.focus_group_stack.clone();
            let mut local_scene = Scene {
                clear_color: scene.clear_color,
                nodes: Vec::new(),
            };
            let mut local_hits = Vec::new();
            let mut local_sems = Vec::new();
            let mut nested = Vec::new();
            // A deferred subtree paints into a local scene; buffering its
            // shared elements would anchor them in the wrong array.
            self.shared_element_depth += 1;
            self.walk_paint(
                item.node_id,
                &mut local_scene,
                &mut local_hits,
                &mut local_sems,
                textfield_states,
                interactions,
                focused,
                item.parent_offset_px,
                item.alpha_accum,
                item.sem_parent,
                item.interaction_source,
                &item.hit_context,
                font_px,
                true,
                &mut nested,
                false,
                Some(item.node_id),
            );
            self.shared_element_depth -= 1;
            for hit in &mut local_hits {
                hit.z_index += item.z;
            }
            scene.nodes.extend(local_scene.nodes);
            hits.extend(local_hits);
            sems.extend(local_sems);
            for mut nested_item in nested {
                nested_item.order = next_order;
                next_order += 1;
                pending.push(nested_item);
            }
        }
        self.focus_group_stack = saved_focus;
    }

    fn emit_shared_elements(
        &mut self,
        scene: &mut Scene,
        hits: &mut Vec<HitRegion>,
        sems: &mut Vec<SemNode>,
    ) {
        let mut bundles = std::mem::take(&mut self.shared_element_bundles);
        if bundles.is_empty() {
            return;
        }

        let mut counts: FxHashMap<u64, usize> = FxHashMap::default();
        let mut last: FxHashMap<u64, usize> = FxHashMap::default();
        for (index, bundle) in bundles.iter().enumerate() {
            let id = bundle.state.id();
            *counts.entry(id).or_insert(0) += 1;
            last.insert(id, index);
        }

        let mut winners = Vec::new();
        for (index, bundle) in bundles.iter().enumerate() {
            let id = bundle.state.id();
            if last.get(&id).copied() != Some(index) {
                continue;
            }
            let current = bundle.state.prepare(bundle.world_rect);
            let settled = rects_close(current, bundle.world_rect) && !bundle.state.is_animating();
            winners.push((
                index,
                current,
                counts.get(&id).copied() == Some(1) && settled,
            ));
        }

        let mut splices: Vec<(usize, Rect)> = winners
            .iter()
            .filter(|(_, _, splice)| *splice)
            .map(|(index, current, _)| (*index, *current))
            .collect();
        splices.sort_by_key(|(index, _)| bundles[*index].scene_index);

        let mut node_offset = 0;
        let mut hit_offset = 0;
        let mut sem_offset = 0;
        for (index, _) in splices {
            let bundle = &mut bundles[index];
            let node_count = bundle.scene.len();
            let at = (bundle.scene_index + node_offset).min(scene.nodes.len());
            scene
                .nodes
                .splice(at..at, std::mem::take(&mut bundle.scene));
            node_offset += node_count;

            let hit_count = bundle.hits.len();
            let at = (bundle.hit_index + hit_offset).min(hits.len());
            hits.splice(at..at, std::mem::take(&mut bundle.hits));
            hit_offset += hit_count;

            let sem_count = bundle.sems.len();
            let at = (bundle.sem_index + sem_offset).min(sems.len());
            sems.splice(at..at, std::mem::take(&mut bundle.sems));
            sem_offset += sem_count;
        }

        for (index, current, splice) in winners {
            if splice {
                continue;
            }
            let bundle = &mut bundles[index];
            let bounds = bounds_transform(bundle.world_rect, current);
            let local: [f32; 9] = bundle.local_to_world.map(|value| value as f32);
            let combined = Transform::compose_projective(&bounds.projective_matrix(), &local);
            let identity = matrix_is_identity(&combined);
            if !identity {
                scene.nodes.push(SceneNode::PushTransform {
                    transform: Transform::from_projective_rows(
                        [combined[0], combined[1], combined[2]],
                        [combined[3], combined[4], combined[5]],
                        [combined[6], combined[7], combined[8]],
                    ),
                });
            }
            scene.nodes.append(&mut bundle.scene);
            if !identity {
                scene.nodes.push(SceneNode::PopTransform);
            }
            for mut hit in bundle.hits.drain(..) {
                hit.rect = transform_rect(&bounds, hit.rect);
                hits.push(hit);
            }
            sems.append(&mut bundle.sems);
        }
    }

    pub(crate) fn paint_stamp_hash(
        &self,
        root: NodeId,
        interactions: &Interactions,
        focused: Option<u64>,
        textfield_states: &HashMap<u64, Rc<RefCell<TextFieldState>>>,
        sem_parent: Option<u64>,
        alpha_accum: f32,
    ) -> u64 {
        let mut h = FxHasher::default();
        let mut has_graphics_scope = false;
        format!("{:?}", locals::theme()).hash(&mut h);
        let mut hover_ancestors: Vec<u64> = interactions.hover_ancestors.iter().copied().collect();
        hover_ancestors.sort_unstable();
        hover_ancestors.hash(&mut h);
        sem_parent.hash(&mut h);
        let alpha_q: u8 = (alpha_accum.clamp(0.0, 1.0) * 255.0).round() as u8;
        alpha_q.hash(&mut h);
        interactions.hover.hash(&mut h);
        focused.hash(&mut h);
        // Scrollbar placement mirrors with layout direction.
        (locals::text_direction() == locals::TextDirection::Rtl).hash(&mut h);
        // Invalidate cached paint when focus chrome visibility flips with mode.
        repose_core::input::input_mode().hash(&mut h);

        repose_core::animation_driver::live_epoch().hash(&mut h);
        repose_core::interaction_epoch().hash(&mut h);
        if !interactions.pressed.is_empty() {
            let mut pressed: Vec<u64> = interactions.pressed.iter().copied().collect();
            pressed.sort_unstable();
            pressed.hash(&mut h);
        }

        {
            let mut cur = self.tree.get(root).and_then(|n| n.parent);
            while let Some(pid) = cur {
                let Some(pnode) = self.tree.get(pid) else {
                    break;
                };
                pnode.content_hash.hash(&mut h);
                pnode.scope_key.hash(&mut h);
                if let Some(tf) = &pnode.modifier.transform {
                    tf.scale_x.to_bits().hash(&mut h);
                    tf.scale_y.to_bits().hash(&mut h);
                    tf.translate_x.to_bits().hash(&mut h);
                    tf.translate_y.to_bits().hash(&mut h);
                    tf.rotate.to_bits().hash(&mut h);
                    tf.shear_x.to_bits().hash(&mut h);
                    tf.shear_y.to_bits().hash(&mut h);
                    tf.origin_x.to_bits().hash(&mut h);
                    tf.origin_y.to_bits().hash(&mut h);
                    tf.perspective[0].to_bits().hash(&mut h);
                    tf.perspective[1].to_bits().hash(&mut h);
                    tf.perspective[2].to_bits().hash(&mut h);
                }
                if let Some(a) = pnode.modifier.alpha {
                    a.to_bits().hash(&mut h);
                }
                if let Some(g) = pnode.modifier.graphics_layer {
                    g.to_bits().hash(&mut h);
                }
                if pnode.modifier.graphics_layer_scope.is_some() {
                    has_graphics_scope = true;
                }
                cur = pnode.parent;
            }
        }

        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            let Some(n) = self.tree.get(id) else { continue };
            n.content_hash.hash(&mut h);
            n.scope_key.hash(&mut h);
            self.view_ids.get(&id).copied().hash(&mut h);
            if let repose_core::ViewKind::SubcomposeLayout { content } = &n.kind {
                (Arc::as_ptr(content) as *const () as usize).hash(&mut h);
            }
            if let Some(s) = &n.modifier.scroll {
                match s {
                    ScrollBinding::Vertical(b) => {
                        if let Some(get) = &b.get_offset_main {
                            ((get() * 8.0) as i32).hash(&mut h);
                        }
                        b.reversed.hash(&mut h);
                    }
                    ScrollBinding::Horizontal(b) => {
                        if let Some(get) = &b.get_offset_main {
                            ((get() * 8.0) as i32).hash(&mut h);
                        }
                        b.reversed.hash(&mut h);
                    }
                    ScrollBinding::Both(b) => {
                        if let Some(get) = &b.get_offset_xy {
                            let (x, y) = get();
                            ((x * 8.0) as i32).hash(&mut h);
                            ((y * 8.0) as i32).hash(&mut h);
                        }
                        b.reversed_x.hash(&mut h);
                        b.reversed_y.hash(&mut h);
                    }
                }
            }
            if let Some(selection) = &n.modifier.text_selection {
                match selection.range() {
                    Some(range) => {
                        1u8.hash(&mut h);
                        range.start.hash(&mut h);
                        range.end.hash(&mut h);
                    }
                    None => 0u8.hash(&mut h),
                }
            }
            if n.modifier.text_input.is_some() {
                let vid = *self.view_ids.get(&id).unwrap_or(&0);
                let tf_key = vid;
                let state = textfield_states.get(&tf_key);
                state.is_some().hash(&mut h);
                if let Some(st_rc) = state {
                    let st = st_rc.borrow();
                    let mut th = FxHasher::default();
                    st.text.hash(&mut th);
                    th.finish().hash(&mut h);
                    st.selection.start.hash(&mut h);
                    st.selection.end.hash(&mut h);
                    if let Some(r) = &st.composition {
                        r.start.hash(&mut h);
                        r.end.hash(&mut h);
                    } else {
                        0usize.hash(&mut h);
                        0usize.hash(&mut h);
                    }
                    ((st.scroll_offset * 8.0) as i32).hash(&mut h);
                    ((st.scroll_offset_y * 8.0) as i32).hash(&mut h);
                    st.caret_visible().hash(&mut h);
                    st.inner_width.to_bits().hash(&mut h);
                    st.inner_height.to_bits().hash(&mut h);
                    st.visual_transformation
                        .as_ref()
                        .map(|transformation| Rc::as_ptr(transformation) as *const () as usize)
                        .hash(&mut h);
                    st.offset_map.is_some().hash(&mut h);
                }
            }
            if let Some(ref src) = n.modifier.interaction_source {
                src.collect_is_hovered().hash(&mut h);
                src.collect_is_pressed().hash(&mut h);
                src.collect_is_focus_visible().hash(&mut h);
                src.collect_is_dragged().hash(&mut h);
                src.collect_last_press_id().hash(&mut h);
            }
            if n.modifier.graphics_layer_scope.is_some() {
                has_graphics_scope = true;
            }
            for &ch in n.children.iter() {
                stack.push(ch);
            }
        }
        if has_graphics_scope {
            self.graphics_scope_epoch.hash(&mut h);
        }
        h.finish()
    }

    pub(crate) fn external_paint_hash(
        &self,
        root: NodeId,
        textfield_states: &HashMap<u64, Rc<RefCell<TextFieldState>>>,
    ) -> u64 {
        let mut h = FxHasher::default();
        let mut has_graphics_scope = false;
        repose_core::input::input_mode().hash(&mut h);
        repose_core::animation_driver::live_epoch().hash(&mut h);
        repose_core::interaction_epoch().hash(&mut h);
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            let Some(n) = self.tree.get(id) else { continue };
            if let Some(s) = &n.modifier.scroll {
                match s {
                    ScrollBinding::Vertical(b) => {
                        if let Some(get) = &b.get_offset_main {
                            ((get() * 8.0) as i32).hash(&mut h);
                        }
                        b.reversed.hash(&mut h);
                    }
                    ScrollBinding::Horizontal(b) => {
                        if let Some(get) = &b.get_offset_main {
                            ((get() * 8.0) as i32).hash(&mut h);
                        }
                        b.reversed.hash(&mut h);
                    }
                    ScrollBinding::Both(b) => {
                        if let Some(get) = &b.get_offset_xy {
                            let (x, y) = get();
                            ((x * 8.0) as i32).hash(&mut h);
                            ((y * 8.0) as i32).hash(&mut h);
                        }
                        b.reversed_x.hash(&mut h);
                        b.reversed_y.hash(&mut h);
                    }
                }
            }
            if let Some(selection) = &n.modifier.text_selection {
                match selection.range() {
                    Some(range) => {
                        1u8.hash(&mut h);
                        range.start.hash(&mut h);
                        range.end.hash(&mut h);
                    }
                    None => 0u8.hash(&mut h),
                }
            }
            if n.modifier.text_input.is_some() {
                let vid = *self.view_ids.get(&id).unwrap_or(&0);
                let state = textfield_states.get(&vid);
                state.is_some().hash(&mut h);
                if let Some(st_rc) = state {
                    let st = st_rc.borrow();
                    let mut th = FxHasher::default();
                    st.text.hash(&mut th);
                    th.finish().hash(&mut h);
                    st.selection.start.hash(&mut h);
                    st.selection.end.hash(&mut h);
                    if let Some(r) = &st.composition {
                        r.start.hash(&mut h);
                        r.end.hash(&mut h);
                    } else {
                        0usize.hash(&mut h);
                        0usize.hash(&mut h);
                    }
                    ((st.scroll_offset * 8.0) as i32).hash(&mut h);
                    ((st.scroll_offset_y * 8.0) as i32).hash(&mut h);
                    st.caret_visible().hash(&mut h);
                    st.inner_width.to_bits().hash(&mut h);
                    st.inner_height.to_bits().hash(&mut h);
                    st.visual_transformation
                        .as_ref()
                        .map(|transformation| Rc::as_ptr(transformation) as *const () as usize)
                        .hash(&mut h);
                    st.offset_map.is_some().hash(&mut h);
                }
            }
            if let Some(ref src) = n.modifier.interaction_source {
                src.collect_is_hovered().hash(&mut h);
                src.collect_is_pressed().hash(&mut h);
                src.collect_is_focus_visible().hash(&mut h);
                src.collect_is_dragged().hash(&mut h);
                src.collect_last_press_id().hash(&mut h);
            }
            if n.modifier.graphics_layer_scope.is_some() {
                has_graphics_scope = true;
            }
            for &ch in n.children.iter() {
                stack.push(ch);
            }
        }
        if has_graphics_scope {
            self.graphics_scope_epoch.hash(&mut h);
        }
        h.finish()
    }

    pub(crate) fn find_ancestor_nested_scroll(
        &self,
        node_id: NodeId,
    ) -> Option<NestedScrollConnection> {
        let apply = |chains: Vec<Rc<dyn Fn(NestedScrollConnection) -> NestedScrollConnection>>,
                     mut conn: NestedScrollConnection| {
            for chain in chains.into_iter().rev() {
                conn = chain(conn);
            }
            conn
        };
        let mut chains = Vec::new();
        let mut current = node_id;
        while let Some(node) = self.tree.get(current) {
            let Some(parent_id) = node.parent else { break };
            let Some(parent) = self.tree.get(parent_id) else {
                break;
            };
            if let Some(chain) = &parent.modifier.nested_scroll_chain {
                chains.push(chain.clone());
            }
            if let Some(conn) = &parent.modifier.nested_scroll_connection {
                return Some(apply(chains, conn.clone()));
            }
            current = parent_id;
        }
        if chains.is_empty() {
            None
        } else {
            Some(apply(chains, NestedScrollConnection::new()))
        }
    }

    fn subtree_has_deferred_render_z(&mut self, node_id: NodeId) -> bool {
        if let Some(&cached) = self.deferred_z_cache.get(&node_id) {
            return cached;
        }
        let Some(_node) = self.tree.get(node_id) else {
            self.deferred_z_cache.insert(node_id, false);
            return false;
        };
        let children = self
            .tree
            .get_mut(node_id)
            .map(|n| std::mem::take(&mut n.children))
            .unwrap_or_default();
        let result = children.iter().copied().any(|child_id| {
            let child_has_z = self
                .tree
                .get(child_id)
                .is_some_and(|child| child.modifier.render_z_index.is_some_and(|z| z != 0.0));
            child_has_z || self.subtree_has_deferred_render_z(child_id)
        });
        if let Some(n) = self.tree.get_mut(node_id) {
            n.children = children;
        }
        self.deferred_z_cache.insert(node_id, result);
        result
    }

    fn subtree_has_shared_element(&mut self, node_id: NodeId) -> bool {
        if let Some(&cached) = self.shared_element_cache.get(&node_id) {
            return cached;
        }
        let Some(node) = self.tree.get(node_id) else {
            self.shared_element_cache.insert(node_id, false);
            return false;
        };
        let own = node.modifier.shared_element.is_some();
        let children = self
            .tree
            .get_mut(node_id)
            .map(|n| std::mem::take(&mut n.children))
            .unwrap_or_default();
        let result = own
            || children
                .iter()
                .copied()
                .any(|child_id| self.subtree_has_shared_element(child_id));
        if let Some(n) = self.tree.get_mut(node_id) {
            n.children = children;
        }
        self.shared_element_cache.insert(node_id, result);
        result
    }

    fn subtree_may_paint_outside(&mut self, node_id: NodeId) -> bool {
        if let Some(&cached) = self.transform_layer_cache.get(&node_id) {
            return cached;
        }
        let Some(node) = self.tree.get(node_id) else {
            self.transform_layer_cache.insert(node_id, false);
            return false;
        };
        let modifier = &node.modifier;
        if modifier.visible == Some(false) {
            self.transform_layer_cache.insert(node_id, false);
            return false;
        }
        // Effects that emit pixels outside the layout rect. A plain background
        // draw is bounded by the rect, so anything that can spill has to opt in
        // through one of these. `overflow` is deliberately not a signal: the
        // default is already visible, and a descendant that actually spills
        // carries one of these itself, which the recursive walk picks up.
        let node_may_paint_outside = modifier.transform.is_some()
            || modifier.graphics_layer.is_some()
            || modifier.graphics_layer_scope.is_some()
            || modifier.shadow.is_some()
            || modifier.blur.is_some()
            || modifier.painter.is_some()
            || modifier.paint_callback.is_some()
            || modifier.state_elevation.is_some()
            || modifier.indication.is_some();
        let children = self
            .tree
            .get_mut(node_id)
            .map(|n| std::mem::take(&mut n.children))
            .unwrap_or_default();
        let result = node_may_paint_outside
            || children
                .iter()
                .copied()
                .any(|child_id| self.subtree_may_paint_outside(child_id));
        if let Some(n) = self.tree.get_mut(node_id) {
            n.children = children;
        }
        self.transform_layer_cache.insert(node_id, result);
        result
    }

    pub(crate) fn walk_paint(
        &mut self,
        node_id: NodeId,
        scene: &mut Scene,
        hits: &mut Vec<HitRegion>,
        sems: &mut Vec<SemNode>,
        textfield_states: &HashMap<u64, Rc<RefCell<TextFieldState>>>,
        interactions: &Interactions,
        focused: Option<u64>,
        parent_offset_px: (f32, f32),
        alpha_accum: f32,
        sem_parent: Option<u64>,
        interaction_source: Option<u64>,
        hit_context: &HitContext,
        font_px: &dyn Fn(Sp) -> f32,
        allow_cache: bool,
        deferred: &mut Vec<DeferredPaint>,
        skip_defer: bool,
        defer_except: Option<NodeId>,
    ) {
        let (subtree_hash, mut modifier, semantics, kind, children) = {
            let n = self.tree.get(node_id).unwrap();
            n.modifier.attach_nodes();
            (
                n.subtree_hash,
                n.modifier.clone(),
                n.semantics.clone(),
                n.kind.clone(),
                n.children.clone(),
            )
        };

        let view_id = *self.view_ids.get(&node_id).unwrap_or(&0);
        let mut node_hit_context = hit_context.clone();

        if modifier.visible == Some(false) {
            return;
        }

        if self.shared_element_depth == 0
            && let Some(state) = modifier.shared_element.clone()
        {
            self.paint_shared_element(
                node_id,
                state,
                scene,
                hits,
                sems,
                textfield_states,
                interactions,
                focused,
                parent_offset_px,
                alpha_accum,
                sem_parent,
                interaction_source,
                hit_context,
                font_px,
            );
            return;
        }

        // Check if this node should be deferred for later painting
        if !skip_defer
            && hit_context.can_defer()
            && defer_except != Some(node_id)
            && let Some(render_z) = modifier.render_z_index
            && render_z != 0.0
        {
            deferred.push(DeferredPaint {
                node_id,
                parent_offset_px,
                alpha_accum,
                sem_parent,
                interaction_source,
                focus_group_stack: self.focus_group_stack.clone(),
                hit_context: node_hit_context.clone(),
                z: render_z,
                order: deferred.len(),
            });
            return;
        }
        debug_assert!(view_id != 0);

        let layout = self.layout_for_node(node_id);

        let local_rect = repose_core::Rect {
            x: layout.location.x,
            y: layout.location.y,
            w: layout.size.width,
            h: layout.size.height,
        };
        let mut rect = repose_core::Rect {
            x: parent_offset_px.0 + local_rect.x,
            y: parent_offset_px.1 + local_rect.y,
            w: local_rect.w,
            h: local_rect.h,
        };

        let skip_defer = skip_defer || modifier.inert;
        let subtree_start = (modifier.inert || modifier.popup_position.is_some())
            .then_some((hits.len(), sems.len()));
        if let Some(position) = &modifier.popup_position {
            let popup = position(Vec2 {
                x: rect.w,
                y: rect.h,
            });
            rect.x = parent_offset_px.0 + popup.offset_px.x;
            rect.y = parent_offset_px.1 + popup.offset_px.y;
            if let Some(transform) = &mut modifier.transform {
                transform.origin_x = popup.transform_origin.x;
                transform.origin_y = popup.transform_origin.y;
            }
        }

        let mut content_rect = {
            let pl = layout.padding.left;
            let pr = layout.padding.right;
            let pt = layout.padding.top;
            let pb = layout.padding.bottom;
            if pl > 0.0 || pr > 0.0 || pt > 0.0 || pb > 0.0 {
                repose_core::Rect {
                    x: rect.x + pl,
                    y: rect.y + pt,
                    w: (rect.w - pl - pr).max(0.0),
                    h: (rect.h - pt - pb).max(0.0),
                }
            } else {
                rect
            }
        };

        let base_px = (rect.x, rect.y);

        let is_hovered =
            interactions.hover == Some(view_id) || interactions.hover_ancestors.contains(&view_id);
        let is_pressed = interactions.pressed.contains(&view_id);

        let has_pointer = modifier.pointer_dispatch().is_some()
            || modifier.on_pointer_down.is_some()
            || modifier.on_pointer_move.is_some()
            || modifier.on_pointer_up.is_some()
            || modifier.on_pointer_cancel.is_some()
            || modifier.on_pointer_enter.is_some()
            || modifier.on_pointer_leave.is_some()
            || modifier.on_double_click.is_some()
            || modifier.on_long_click.is_some();

        let has_dnd = modifier.on_drag_start.is_some()
            || modifier.on_drag_end.is_some()
            || modifier.on_drag_enter.is_some()
            || modifier.on_drag_over.is_some()
            || modifier.on_drag_leave.is_some()
            || modifier.on_drop.is_some();

        let kind_handles_hit = modifier.text_input.is_some() || modifier.scroll.is_some();

        let incoming_alpha = alpha_accum;
        let this_alpha = modifier.alpha.unwrap_or(1.0);
        let alpha_accum = (alpha_accum * this_alpha).clamp(0.0, 1.0);
        let (alpha_accum, graphics_scope) =
            GraphicsScope::from_modifier(&modifier, rect, alpha_accum);

        let needs_hit = (!modifier.disabled
            && alpha_accum > 0.01
            && (has_pointer
                || modifier.click
                || modifier.on_scroll.is_some()
                || modifier.on_scroll_with_source.is_some()
                || has_dnd
                || modifier.on_action.is_some()
                || modifier.on_set_progress.is_some()
                || modifier.on_expand.is_some()
                || modifier.on_collapse.is_some()
                || modifier.on_dismiss.is_some()
                || modifier.on_key_event.is_some()
                || modifier.on_preview_key_event.is_some()
                || modifier.focusable == Some(true)
                || (modifier.input_blocker && !modifier.hit_passthrough)))
            || (modifier.disabled && modifier.click && alpha_accum > 0.01);

        // A node that creates its own hit region is its own interactive surface.
        // Resolve hover/press from its own hit instead of inheriting the state of
        // a clickable ancestor (e.g. a full-screen modal dimmer).
        let owns_hit = needs_hit && !kind_handles_hit && !modifier.hit_passthrough;

        let effective_interaction = interaction_source.unwrap_or(view_id);
        let implicit_hovered = interactions.hover == Some(effective_interaction)
            || interactions
                .hover_ancestors
                .contains(&effective_interaction);
        let implicit_pressed = interactions.pressed.contains(&effective_interaction);
        let is_focused = focused == Some(view_id);
        let (state_hovered, state_pressed, state_focused, state_dragged) =
            if let Some(ref src) = modifier.interaction_source {
                // force the source to match so state colors don't go stale.
                if owns_hit {
                    let msrc = src.to_mutable();
                    if src.collect_is_hovered() != is_hovered {
                        if is_hovered {
                            msrc.emit(Interaction::HoverEnter);
                        } else {
                            msrc.emit(Interaction::HoverLeave);
                        }
                    }
                    if src.collect_is_pressed() && !is_pressed {
                        let pid = src.collect_last_press_id().unwrap_or(0);
                        msrc.emit(Interaction::Cancel(pid));
                    }
                }
                (
                    src.collect_is_hovered() || is_hovered,
                    src.collect_is_pressed() || is_pressed,
                    src.collect_is_focused() || is_focused,
                    src.collect_is_dragged(),
                )
            } else if owns_hit {
                (is_hovered, is_pressed, is_focused, false)
            } else {
                (implicit_hovered, implicit_pressed, is_focused, false)
            };

        let state_kind: u8 = if modifier.disabled {
            5
        } else {
            let latest = modifier
                .interaction_source
                .as_ref()
                .and_then(|src| src.collect_latest_interaction(state_focused, true));
            match latest {
                Some(ActiveInteraction::Drag) if state_dragged => 4,
                Some(ActiveInteraction::Press) if state_pressed => 3,
                Some(ActiveInteraction::Focus) if state_focused => 2,
                Some(ActiveInteraction::Hover) if state_hovered => 1,
                _ if state_dragged => 4,
                _ if state_pressed => 3,
                _ if state_focused => 2,
                _ if state_hovered => 1,
                _ => 0,
            }
        };

        let alpha_q: u8 = (alpha_accum * 255.0).round() as u8;

        let hit_context_key = {
            let mut hasher = rustc_hash::FxHasher::default();
            node_hit_context.cache_key().hash(&mut hasher);
            self.focus_group_stack.hash(&mut hasher);
            interaction_source.hash(&mut hasher);
            hasher.finish()
        };

        // Repaint Boundary
        let mut boundary_stamp = None;
        let mut boundary_cache_hit = false;
        let boundary_candidate = self.paint_cache.get(&node_id).is_some_and(|entry| {
            entry.subtree_hash == subtree_hash
                && entry.rect == rect
                && entry.parent_offset_px == parent_offset_px
                && entry.sem_parent == sem_parent
                && entry.alpha_q == alpha_q
                && entry.hit_context_key == hit_context_key
                && (entry.paint_generation == self.paint_generation
                    || (!self.size_changed_this_frame
                        && !self.tree.paint_dirty_nodes().contains(&node_id)))
        });
        let boundary_cacheable = allow_cache
            && modifier.repaint_boundary
            && subtree_start.is_none()
            && graphics_scope.is_none()
            && !self.subtree_has_deferred_render_z(node_id)
            && !self.subtree_has_shared_element(node_id);
        if boundary_cacheable && boundary_candidate {
            let stamp = self.paint_stamp_hash(
                node_id,
                interactions,
                focused,
                textfield_states,
                sem_parent,
                alpha_accum,
            );
            boundary_stamp = Some(stamp);
            boundary_cache_hit = self
                .paint_cache
                .get(&node_id)
                .is_some_and(|entry| entry.stamp == stamp);
        }
        if boundary_cache_hit {
            let entry = self.paint_cache.get(&node_id).unwrap();
            self.stats.paint_cache_hits += 1;
            for (hit, metadata) in entry.hits.iter().zip(entry.hit_metadata.iter()) {
                if let Some(metadata) = metadata {
                    restore_metadata(hit.id, metadata.clone());
                }
            }
            for hit in entry.hits.iter() {
                if let Some(source) = &hit.interaction_source {
                    let mutable = source.to_mutable();
                    let hovered = interactions.hover == Some(hit.id)
                        || interactions.hover_ancestors.contains(&hit.id);
                    if source.collect_is_hovered() != hovered {
                        mutable.emit(if hovered {
                            Interaction::HoverEnter
                        } else {
                            Interaction::HoverLeave
                        });
                    }
                    if source.collect_is_pressed() && !interactions.pressed.contains(&hit.id) {
                        let press_id = source.collect_last_press_id().unwrap_or(0);
                        mutable.emit(Interaction::Cancel(press_id));
                    }
                    let focused_hit = focused == Some(hit.id);
                    if source.collect_is_focused() != focused_hit {
                        mutable.emit(if focused_hit {
                            Interaction::Focus
                        } else {
                            Interaction::Unfocus
                        });
                    }
                    self.focus_interaction_sources
                        .insert(hit.id, source.clone());
                }
            }
            let cached_nodes = entry.nodes.clone();
            let cached_hits = entry.hits.clone();
            let cached_sems = entry.sems.clone();
            if let Some(tf) = modifier.transform {
                node_hit_context = node_hit_context.with_transform(resolved_transform(rect, tf));
            }
            self.notify_layout(view_id, &modifier, rect, &node_hit_context);
            if let Some(callback) = &modifier.on_focus_changed {
                self.focus_callbacks.insert(view_id, callback.clone());
            }
            set_focus_requester(&modifier, view_id);
            scene.nodes.extend(cached_nodes.iter().cloned());
            hits.extend(cached_hits.iter().cloned());
            sems.extend(cached_sems.iter().cloned());
            return;
        }
        if boundary_cacheable {
            self.stats.paint_cache_misses += 1;
            let stamp = boundary_stamp.unwrap_or_else(|| {
                self.paint_stamp_hash(
                    node_id,
                    interactions,
                    focused,
                    textfield_states,
                    sem_parent,
                    alpha_accum,
                )
            });
            let mut local_scene = Scene {
                clear_color: scene.clear_color,
                nodes: Vec::new(),
            };
            let mut local_hits = Vec::new();
            let mut local_sems = Vec::new();
            self.walk_paint(
                node_id,
                &mut local_scene,
                &mut local_hits,
                &mut local_sems,
                textfield_states,
                interactions,
                focused,
                parent_offset_px,
                incoming_alpha,
                sem_parent,
                interaction_source,
                hit_context,
                font_px,
                false,
                &mut Vec::new(),
                true,
                Some(node_id),
            );

            let cached_nodes = Rc::new(std::mem::take(&mut local_scene.nodes));
            let hit_metadata = Rc::new(
                local_hits
                    .iter()
                    .map(crate::hit_testing::metadata_for)
                    .collect(),
            );
            let cached_hits = Rc::new(local_hits);
            let cached_sems = Rc::new(local_sems);
            let entry = PaintCacheEntry {
                subtree_hash,
                stamp,
                rect,
                parent_offset_px,
                sem_parent,
                alpha_q,
                hit_context_key,
                paint_generation: self.paint_generation,
                nodes: cached_nodes.clone(),
                hits: cached_hits.clone(),
                hit_metadata,
                sems: cached_sems.clone(),
            };
            self.paint_cache.insert(node_id, entry);
            scene.nodes.extend(cached_nodes.iter().cloned());
            hits.extend(cached_hits.iter().cloned());
            sems.extend(cached_sems.iter().cloned());
            return;
        }

        // A border's own radius rounds the box too: a background painted
        // under a rounded border with square corners leaks past the arc.
        let round_clip_px = clamp_radii_px(
            max_radii_px(
                modifier
                    .clip_rounded
                    .map(|r| r.map(|v| v.to_px().0))
                    .unwrap_or([0.0; 4]),
                modifier
                    .border
                    .as_ref()
                    .map(|b| b.radius)
                    .unwrap_or([Dp::ZERO; 4])
                    .map(|v| v.to_px().0),
            ),
            rect.w,
            rect.h,
        );
        let push_round_clip =
            round_clip_px.iter().any(|&r| r.0 > 0.5) && rect.w > 0.5 && rect.h > 0.5;

        if let Some(anim_spec) = &modifier.animate_content_size {
            let target = repose_core::Size {
                width: rect.w,
                height: rect.h,
            };

            let anim_key = format!("anim_cs:{view_id}");
            repose_core::animation_driver::touch(&anim_key);
            let anim =
                remember_state_with_key(&anim_key, || AnimatedValue::new(target, *anim_spec));
            let last_target = remember_state_with_key(format!("anim_cs_last:{view_id}"), || {
                repose_core::Size::default()
            });

            // Check if target changed, and re-start animation from current value
            let mut lt = last_target.borrow_mut();
            if (lt.width - target.width).abs() > 0.5 || (lt.height - target.height).abs() > 0.5 {
                *lt = target;
                drop(lt);
                let mut a = anim.borrow_mut();
                a.set_spec(*anim_spec);
                a.set_target(target);
                drop(a);

                // Register with AnimationDriver for pre-composition advancement
                let reg_key = anim_key.clone();
                let reg_anim = anim.clone();
                repose_core::animation_driver::register(
                    reg_key,
                    std::rc::Rc::new(std::cell::RefCell::new(move || {
                        reg_anim.borrow_mut().update()
                    })),
                );
                request_frame();
            } else {
                drop(lt);
                if !repose_core::animation_driver::is_registered(&anim_key)
                    && anim.borrow().is_animating()
                {
                    let reg_anim = anim.clone();
                    repose_core::animation_driver::register(
                        anim_key.clone(),
                        std::rc::Rc::new(std::cell::RefCell::new(move || {
                            reg_anim.borrow_mut().update()
                        })),
                    );
                    request_frame();
                }
            }

            let s = *anim.borrow().get();
            let animated = repose_core::Size {
                width: s.width.max(1.0),
                height: s.height.max(1.0),
            };
            if anim.borrow().is_animating() {
                request_frame();
            }

            // Override rect and content_rect dimensions with animated values
            let dw = rect.w - animated.width;
            let dh = rect.h - animated.height;
            rect.w = animated.width;
            rect.h = animated.height;
            content_rect.w = (content_rect.w - dw).max(0.0);
            content_rect.h = (content_rect.h - dh).max(0.0);
        }

        if let Some(tf) = modifier.transform {
            let adjusted = resolved_transform(rect, tf);
            node_hit_context = node_hit_context.with_transform(adjusted);
            scene.nodes.push(SceneNode::PushTransform {
                transform: adjusted,
            });
        }
        // rendered behind the component
        let mut pending_shadow: Option<(Rect, [Px; 4], Px, Color)> = None;
        if let Some(se) = &modifier.state_elevation {
            let target = match state_kind {
                5 => se.disabled,
                4 => se.dragged,
                3 => se.pressed,
                2 => se.focused,
                1 => se.hovered,
                _ => se.default,
            };
            let prev_kind = remember_state_with_key(format!("m3_elev_kind:{view_id}"), || 0u8);
            let prev = *prev_kind.borrow();
            let outgoing = Easing::Custom(CubicBezier::new(0.4, 0.0, 0.6, 1.0));
            let spec = if state_kind != 0 && state_kind != 5 {
                AnimationSpec::tween(Duration::from_millis(120), Easing::FastOutSlowIn)
            } else if prev == 1 {
                AnimationSpec::tween(Duration::from_millis(120), outgoing)
            } else if prev == 2 || prev == 3 || prev == 4 {
                AnimationSpec::tween(Duration::from_millis(150), outgoing)
            } else {
                AnimationSpec::tween(Duration::from_millis(120), Easing::FastOutSlowIn)
            };
            let elev_dp = if modifier.disabled {
                animate_f32_snapping(format!("m3_elev:{view_id}"), target.0, true, spec)
            } else {
                animate_f32_from(format!("m3_elev:{view_id}"), target.0, target.0, spec)
            };
            *prev_kind.borrow_mut() = state_kind;
            if elev_dp > 0.01 {
                let shadow_alpha = (((elev_dp / 24.0).clamp(0.0, 1.0) * 0.25 * 255.0) as u8 as f32
                    * alpha_accum)
                    .round() as u8;
                // Emitted inside the node's layer when there is one, so the
                // layer's alpha and transform apply to the shadow too.
                pending_shadow = Some((
                    rect,
                    round_clip_px,
                    Dp(elev_dp).to_px(),
                    Color(0, 0, 0, shadow_alpha),
                ));
            }
        }

        let scope_transform_pushed = if let Some(scope) = &graphics_scope
            && let Some(tf) = scope.transform
        {
            node_hit_context = node_hit_context.with_transform(tf);
            scene.nodes.push(SceneNode::PushTransform { transform: tf });
            true
        } else {
            false
        };
        let overflow_clip = modifier
            .overflow
            .is_none_or(|o| o == repose_core::Overflow::Clip);
        let shape_clip = modifier.clip_shape.as_ref().filter(|_| overflow_clip);
        let push_round_clip = push_round_clip && shape_clip.is_none();
        if let Some(shape) = shape_clip {
            node_hit_context = node_hit_context.with_clip(rect, ClipOp::Intersect);
            scene.nodes.push(SceneNode::PushShapeClip {
                rect,
                resolved: shape_outline(shape, rect),
                op: ClipOp::Intersect,
            });
        } else if push_round_clip && overflow_clip {
            node_hit_context = node_hit_context.with_clip(rect, ClipOp::Intersect);
            scene.nodes.push(SceneNode::PushClip {
                rect,
                radius: round_clip_px,
                op: ClipOp::Intersect,
            });
        }
        if let Some(cr) = modifier.clip_rect
            && overflow_clip
        {
            let (x, w) = if cr.from_end {
                (
                    rect.x + rect.w - cr.right.to_px().0,
                    (cr.right.to_px().0 - cr.left.to_px().0).max(0.0),
                )
            } else {
                (
                    rect.x + cr.left.to_px().0,
                    (cr.right.to_px().0 - cr.left.to_px().0).max(0.0),
                )
            };
            // The region never extends past the node horizontally: the
            // outlined-text-field label cutout is sized from text and would
            // otherwise run into whatever sits beside the field.
            let x0 = x.max(rect.x);
            let x1 = (x + w).min(rect.x + rect.w);
            let (x, w) = (x0, (x1 - x0).max(0.0));
            // A rounded clip is a real shape, so it cannot extend past the
            // node the way the square border cutout deliberately does.
            let (clip_top, clip_bottom) = if cr.radii.is_some() {
                (cr.top.to_px().0.max(0.0), cr.bottom.to_px().0.min(rect.h))
            } else {
                (cr.top.to_px().0, cr.bottom.to_px().0)
            };
            let clip_rect = repose_core::Rect {
                x,
                y: rect.y + clip_top,
                w,
                h: (clip_bottom - clip_top).max(0.0),
            };
            node_hit_context = node_hit_context.with_clip(clip_rect, cr.op);
            let radius = cr
                .radii
                .map(|r| clamp_radii_px(r.map(|v| v.to_px().0), clip_rect.w, clip_rect.h))
                .unwrap_or([Px::ZERO; 4]);
            scene.nodes.push(SceneNode::PushClip {
                rect: clip_rect,
                radius,
                op: cr.op,
            });
        }
        let push_bounds_clip = overflow_clip
            && (matches!(modifier.overflow, Some(repose_core::Overflow::Clip))
                || modifier.animate_content_size.is_some())
            && !push_round_clip
            && shape_clip.is_none()
            && modifier.clip_rect.is_none()
            && (rect.w > 0.0 || rect.h > 0.0);
        if push_bounds_clip {
            node_hit_context = node_hit_context.with_clip(rect, ClipOp::Intersect);
            scene.nodes.push(SceneNode::PushClip {
                rect,
                radius: [Px::ZERO; 4],
                op: ClipOp::Intersect,
            });
        }

        let has_blur = modifier
            .blur
            .is_some_and(|b| b.radius_x.0 > 0.0 || b.radius_y.0 > 0.0);
        let has_shadow = modifier.shadow.is_some_and(|s| {
            s.blur_radius.0 > 0.0 || s.spread.0 != 0.0 || s.offset_x.0 != 0.0 || s.offset_y.0 != 0.0
        });
        let layer_id = if modifier.graphics_layer.is_some()
            || has_blur
            || has_shadow
            || graphics_scope.is_some()
        {
            let id = self.layer_id_counter;
            self.layer_id_counter = self.layer_id_counter.wrapping_add(1);
            let blur_style = modifier.blur.unwrap_or(BlurStyle {
                radius_x: Dp::ZERO,
                radius_y: Dp::ZERO,
                edge_treatment: BlurredEdgeTreatment::Rectangle,
            });
            let blur_radius_x = blur_style.radius_x.to_px();
            let blur_radius_y = blur_style.radius_y.to_px();
            let alpha = modifier.graphics_layer.unwrap_or(1.0);
            // Snap the layer rect to whole pixels so the composite quad exactly
            // matches the offscreen texture (avoids fractional 1:1 sampling blur
            // on text/graphics inside the layer). The content transform below
            // must use the same snapped origin, or content shifts by <1px.
            let layer_rect = repose_core::Rect {
                x: rect.x.round(),
                y: rect.y.round(),
                w: rect.w.round().max(1.0),
                h: rect.h.round().max(1.0),
            };
            scene.nodes.push(SceneNode::BeginLayer {
                rect: layer_rect,
                layer_id: id,
                alpha,
                blur_radius_x,
                blur_radius_y,
                rectangle_edge: matches!(
                    blur_style.edge_treatment,
                    BlurredEdgeTreatment::Rectangle
                ),
                blend_mode: graphics_scope
                    .as_ref()
                    .map(|s| s.scope.blend_mode)
                    .unwrap_or_default(),
                color_filter: graphics_scope
                    .as_ref()
                    .map(|s| s.scope.color_filter)
                    .unwrap_or_default(),
                compositing_strategy: graphics_scope
                    .as_ref()
                    .map(|s| s.scope.compositing_strategy.clone())
                    .unwrap_or_default(),
            });
            let shift_x = -layer_rect.x;
            let shift_y = -layer_rect.y;
            let layer_transform = Transform {
                translate_x: shift_x,
                translate_y: shift_y,
                scale_x: 1.0,
                scale_y: 1.0,
                rotate: 0.0,
                shear_x: 0.0,
                shear_y: 0.0,
                origin_x: 0.0,
                origin_y: 0.0,
                perspective: [0.0, 0.0, 1.0],
                ..Transform::default()
            };
            scene.nodes.push(SceneNode::PushTransform {
                transform: layer_transform,
            });
            if let Some((shadow_rect, radius, elevation, color)) = pending_shadow.take() {
                scene.nodes.push(SceneNode::Shadow {
                    rect: repose_core::Rect {
                        x: shadow_rect.x + shift_x,
                        y: shadow_rect.y + shift_y,
                        ..shadow_rect
                    },
                    radius,
                    elevation,
                    color,
                });
            }
            node_hit_context = node_hit_context
                .with_clip(layer_rect, ClipOp::Intersect)
                .with_layer();
            Some(id)
        } else {
            None
        };
        if let Some((shadow_rect, radius, elevation, color)) = pending_shadow {
            scene.nodes.push(SceneNode::Shadow {
                rect: shadow_rect,
                radius,
                elevation,
                color,
            });
        }
        // Draw background (always)
        if let Some(bg) = modifier.background {
            let bg_alpha = modifier.background_alpha.unwrap_or(1.0).clamp(0.0, 1.0);
            let brush = mul_alpha_brush(bg, alpha_accum * bg_alpha);
            if let Some(shape) = &modifier.background_shape {
                scene.nodes.push(SceneNode::ShapeRect {
                    rect,
                    resolved: shape_outline(shape, rect),
                    brush,
                });
            } else {
                scene.nodes.push(SceneNode::Rect {
                    rect,
                    brush,
                    radius: round_clip_px,
                });
            }
        }
        // State layer as overlay on top (independently animated alpha).
        // Indication (ripple) owns hover/focus/press layers in M3, so controls
        // set those to transparent in `state_colors`; no paint-time guard needed.
        if let Some(sc) = &modifier.state_colors {
            let target = match state_kind {
                5 => sc.disabled,
                4 => sc.dragged,
                3 => sc.pressed,
                2 => sc.focused,
                1 => sc.hovered,
                _ => sc.default,
            };
            let overlay = animate_color(
                format!("m3_sc:{view_id}"),
                target,
                locals::theme().motion.color,
            );
            if overlay.3 > 0 {
                scene.nodes.push(SceneNode::Rect {
                    rect,
                    brush: mul_alpha_brush(Brush::Solid(overlay), alpha_accum),
                    radius: round_clip_px,
                });
            }
        }

        if let Some(b) = &modifier.border {
            let brush = mul_alpha_brush(b.brush, alpha_accum);
            if let Some(shape) = &modifier.border_shape {
                scene.nodes.push(SceneNode::ShapeBorder {
                    rect,
                    resolved: shape_outline(shape, rect),
                    brush,
                    width: b.width.to_px(),
                });
            } else {
                scene.nodes.push(SceneNode::Border {
                    rect,
                    brush,
                    width: b.width.to_px(),
                    radius: round_clip_px,
                    dash: b.dash.map(|d| d.map(|v| v.to_px())),
                });
            }
        }
        let mut text_content_rect = content_rect;
        // Native text field painting (Compose-aligned: text_input modifier triggers built-in paint)
        if let Some(ref ti) = modifier.text_input {
            let tf_key = view_id;
            let state = textfield_states.get(&tf_key).cloned();
            let is_focused = focused == Some(view_id);

            if let Some(ref state_rc) = state {
                let mut st = state_rc.borrow_mut();
                st.apply_controlled_value(&ti.value);
                st.set_inner_width(content_rect.w);
                st.set_inner_height(content_rect.h);
                if let Some(vt) = ti.visual_transformation.as_ref() {
                    let annotated = repose_core::AnnotatedString::new(st.text.clone(), vec![]);
                    let transformed = vt.filter(&annotated);
                    st.offset_map = Some(transformed.offset_mapping.clone_box());
                    st.visual_transformation = Some(vt.clone());
                } else {
                    st.offset_map = None;
                    st.visual_transformation = None;
                }
                let metrics = crate::textfield::TextFieldMetrics::from_config(ti);
                crate::textfield::ensure_caret_visible_with_metrics(
                    &mut st,
                    ti.multiline,
                    &metrics,
                );
                st.tick_scroll_animation();
                if (st.scroll_offset - st.scroll_target).abs() > 0.5
                    || (st.scroll_offset_y - st.scroll_target_y).abs() > 0.5
                {
                    request_frame();
                }
                text_content_rect =
                    crate::textfield::aligned_text_content_rect(content_rect, ti, &st.text);
                if text_content_rect.h < content_rect.h {
                    st.scroll_offset_y = 0.0;
                    st.scroll_target_y = 0.0;
                }
            } else {
                text_content_rect =
                    crate::textfield::aligned_text_content_rect(content_rect, ti, &ti.value);
            }

            crate::textfield::paint_text_field(
                scene,
                text_content_rect,
                ti,
                state.as_ref(),
                is_focused,
                alpha_accum,
            );
        }
        if modifier.paint_order <= 0 {
            emit_painter(&modifier.painter, scene, rect, alpha_accum);
        }
        if let Some(payload) = &modifier.paint_callback {
            scene.nodes.push(SceneNode::Callback {
                rect,
                payload: payload.clone(),
            });
        }

        let indication_factory = modifier.indication.clone();
        let indication_source = if let Some(ref src) = modifier.interaction_source {
            Some(src.clone())
        } else if (indication_factory.is_some()
            || modifier.state_colors.is_some()
            || modifier.state_elevation.is_some())
            && owns_hit
        {
            let msrc = remember_state_with_key(
                format!("rx:ixsrc:{view_id}"),
                MutableInteractionSource::new,
            );
            Some(msrc.borrow().source())
        } else {
            None
        };

        // Sync focus transitions into the InteractionSource (Compose FocusInteraction).
        // The repaint-boundary cache path registers every hit with a source for
        // focus dispatch; do the same here for sources on nodes without a hit.
        if let Some(ref src) = indication_source {
            // Only the node that owns focus may emit Focus/Unfocus: children
            // sharing the same source during one paint pass would otherwise
            // clear the focus that the owning host just established.
            if owns_hit {
                let msrc = src.to_mutable();
                let was = src.collect_is_focused();
                if is_focused && !was {
                    msrc.emit(Interaction::Focus);
                } else if !is_focused && was {
                    msrc.emit(Interaction::Unfocus);
                }
            }
            self.focus_interaction_sources.insert(view_id, src.clone());
        }
        let indication = indication_factory
            .zip(indication_source.as_ref())
            .map(|(factory, source)| factory.create(source, view_id));

        if owns_hit {
            let focusable = !modifier.disabled
                && modifier.focusable.unwrap_or(
                    modifier.click || modifier.on_action.is_some() || modifier.text_input.is_some(),
                );
            let mut hit = HitRegion {
                id: view_id,
                rect,
                z_index: modifier.z_index,
                focusable,
                disabled: modifier.disabled,
                focus_group_id: if modifier.focus_group {
                    Some(view_id)
                } else {
                    self.focus_group_stack.last().copied()
                },
                interaction_source: indication_source.clone(),
                ..HitRegion::from_modifier(view_id, rect, &modifier)
            };

            // Auto-wire InteractionSource to pointer/hover/focus/drag callbacks.
            // The source's state is OR'd with the implicit view-ID state in state resolution above.
            if let Some(ref src) = indication_source {
                let msrc = src.to_mutable();
                let last_press_id: Rc<Cell<Option<PressId>>> = Rc::new(Cell::new(None));

                // Wrap on_pointer_down to emit Press with position + unique ID.
                // Pointer events are already local to the view rect, so pass
                // the position through unchanged as the ripple origin.
                let orig_down = hit.on_pointer_down.take();
                let s_down = msrc.clone();
                let lpid_down = last_press_id.clone();
                hit.on_pointer_down = Some(Rc::new(move |ev| {
                    if !ev.is_bubbling
                        && matches!(ev.event, PointerEventKind::Down(PointerButton::Primary))
                    {
                        let press = Interaction::new_press(ev.position);
                        if let Interaction::Press(id, _) = press {
                            lpid_down.set(Some(id));
                        }
                        s_down.emit(press);
                    }
                    if let Some(ref f) = orig_down {
                        f(ev);
                    }
                }));

                let orig_up = hit.on_pointer_up.take();
                let s_up = msrc.clone();
                let lpid_up = last_press_id.clone();
                hit.on_pointer_up = Some(Rc::new(move |ev| {
                    if matches!(ev.event, PointerEventKind::Up(PointerButton::Primary))
                        && let Some(pid) = lpid_up.take()
                    {
                        s_up.emit(Interaction::Release(pid));
                    }
                    if let Some(ref f) = orig_up {
                        f(ev);
                    }
                }));

                // Wrap on_pointer_cancel to emit Cancel with the last press ID.
                let orig_cancel = hit.on_pointer_cancel.take();
                let s_cancel = msrc.clone();
                let lpid_cancel = last_press_id.clone();
                hit.on_pointer_cancel = Some(Rc::new(move |ev| {
                    if let Some(pid) = lpid_cancel.take() {
                        s_cancel.emit(Interaction::Cancel(pid));
                    }
                    if let Some(ref f) = orig_cancel {
                        f(ev);
                    }
                }));

                let orig_enter = hit.on_pointer_enter.take();
                let s_enter = msrc.clone();
                hit.on_pointer_enter = Some(Rc::new(move |ev| {
                    s_enter.emit(Interaction::HoverEnter);
                    if let Some(ref f) = orig_enter {
                        f(ev);
                    }
                }));

                // Hover leave drops hover only. A press held while the pointer
                // slides off the element stays alive until Release/Cancel, so
                // the ripple runs its full fade-out; out-of-bounds release is
                // already handled by the runtime's release-time bounds check.
                let orig_leave = hit.on_pointer_leave.take();
                let s_leave = msrc.clone();
                hit.on_pointer_leave = Some(Rc::new(move |ev| {
                    s_leave.emit(Interaction::HoverLeave);
                    if let Some(ref f) = orig_leave {
                        f(ev);
                    }
                }));

                if hit.on_drag_start.is_some() || hit.on_drag_end.is_some() {
                    let orig_ds = hit.on_drag_start.take();
                    let s_ds = msrc.clone();
                    hit.on_drag_start = Some(Rc::new(move |start| {
                        s_ds.emit(Interaction::DragStart);
                        orig_ds.as_ref().and_then(|f| f(start))
                    }));

                    let orig_de = hit.on_drag_end.take();
                    let s_de = msrc.clone();
                    hit.on_drag_end = Some(Rc::new(move |end| {
                        s_de.emit(Interaction::DragStop);
                        if let Some(ref f) = orig_de {
                            f(end);
                        }
                    }));
                }
            }

            register_hit(&mut hit, &node_hit_context, modifier.text_input.as_ref());
            hits.push(hit);
        }

        let child_interaction_source = if owns_hit {
            Some(view_id)
        } else {
            interaction_source
        };

        let mut next_sem_parent = sem_parent;

        // Push focus group scope for child traversal
        if modifier.focus_group {
            self.focus_group_stack.push(view_id);
        }

        match &kind {
            ViewKind::Text {
                text,
                color,
                font_size,
                overflow,
                font_family,
                annotations,
                text_align,
                font_weight,
                font_style,
                text_decoration,
                letter_spacing,
                line_height,
                url,
                font_variation_settings,
                draw_style,
                inline_content,
                ..
            } => {
                let inline_spans: &[repose_core::text::InlineTextSpan] =
                    inline_content.as_deref().unwrap_or(&[]);
                let tl = self
                    .node_to_scope
                    .get(&node_id)
                    .and_then(|key| {
                        self.scope_trees.get(key).and_then(|st| {
                            st.wrap_keys
                                .get(&node_id)
                                .and_then(|b| st.text_cache.get(&(node_id, *b)))
                        })
                    })
                    .or_else(|| {
                        self.wrap_keys
                            .get(&node_id)
                            .and_then(|b| self.text_cache.get(&(node_id, *b)))
                    });
                let (size_px, line_h_px, lines, line_ranges, line_widths, line_heights) =
                    if let Some(tl) = tl {
                        (
                            tl.style.size_px,
                            tl.line_h_px,
                            tl.lines.clone(),
                            Some(tl.line_ranges.clone()),
                            Some(tl.line_widths.clone()),
                            if tl.line_heights.is_empty() {
                                None
                            } else {
                                Some(tl.line_heights.clone())
                            },
                        )
                    } else {
                        let px = font_px(*font_size);
                        let lh = if line_height.0 > 0.0 {
                            font_px(*line_height)
                        } else {
                            super::measure::natural_line_height(px, *font_family, font_weight.0)
                        };
                        let width = measure_text(
                            text,
                            px,
                            TextMeasureConfig {
                                font_family: *font_family,
                                font_weight: font_weight.0,
                                font_style: u8::from(matches!(font_style, FontStyle::Italic)),
                                letter_spacing: font_px(*letter_spacing),
                                font_variation_settings: font_variation_settings
                                    .as_deref()
                                    .map(str::to_owned),
                            },
                        )
                        .content_width();
                        (px, lh, vec![text.clone()], None, Some(vec![width]), None)
                    };
                let ellipsis_width = tl.map_or(0.0, |layout| layout.suffix_width);
                let total_h = if let Some(ref hs) = line_heights {
                    hs.iter().copied().sum()
                } else {
                    lines.len() as f32 * line_h_px
                };
                let exceeds_width = line_widths
                    .as_ref()
                    .is_some_and(|widths| widths.iter().any(|&w| w > content_rect.w + 0.5));
                let exceeds_height = total_h > content_rect.h + 0.5;
                let need_clip =
                    *overflow != TextOverflow::Visible && (exceeds_height || exceeds_width);
                let mut text_hit_context = node_hit_context.clone();
                if need_clip {
                    text_hit_context =
                        text_hit_context.with_clip(content_rect, crate::ClipOp::Intersect);
                    scene.nodes.push(SceneNode::PushClip {
                        rect: content_rect,
                        radius: [Px::ZERO; 4],
                        op: crate::ClipOp::Intersect,
                    });
                }

                let has_annotations =
                    annotations.as_ref().is_some_and(|a| !a.is_empty()) || !inline_spans.is_empty();
                let line_y_offsets: Vec<f32> = if let Some(ref hs) = line_heights {
                    let mut offs = Vec::with_capacity(hs.len());
                    let mut acc = 0.0f32;
                    for &h in hs {
                        offs.push(acc);
                        acc += h;
                    }
                    offs
                } else {
                    (0..lines.len()).map(|i| i as f32 * line_h_px).collect()
                };
                let line_h_for = |idx: usize| -> f32 {
                    if let Some(ref hs) = line_heights {
                        hs.get(idx).copied().unwrap_or(line_h_px)
                    } else {
                        line_h_px
                    }
                };
                let (first_line, last_line) =
                    if content_rect.w <= 0.0 && *overflow != TextOverflow::Visible {
                        (0, 0)
                    } else if need_clip && content_rect.h > 0.0 {
                        let mut first = lines.len();
                        let mut last = 0;
                        for (index, offset) in line_y_offsets.iter().copied().enumerate() {
                            let line_bottom = offset + line_h_for(index);
                            if line_bottom > 0.0 && offset < content_rect.h {
                                first = first.min(index);
                                last = last.max(index + 1);
                            }
                        }
                        (first, last)
                    } else {
                        (0, lines.len())
                    };

                let rtl = locals::text_direction() == locals::TextDirection::Rtl;
                let line_align_x =
                    |line_w: f32| text_align_offset(*text_align, rtl, content_rect.w, line_w);

                if let Some(callback) = &modifier.on_text_layout {
                    if !self.suppress_position_callbacks {
                        let (ascent, descent) = repose_text::primary_font_vertical_metrics(
                            *font_family,
                            font_weight.0,
                            size_px,
                        );
                        let mut infos = Vec::with_capacity(lines.len());
                        for (i, &top) in line_y_offsets.iter().enumerate() {
                            let (start, end) = line_ranges
                                .as_ref()
                                .map_or((0, text.len()), |ranges| ranges[i]);
                            let width = line_widths.as_ref().map_or(0.0, |widths| widths[i]);
                            let h = line_h_for(i);
                            let left = line_align_x(width);
                            infos.push(repose_core::TextLineInfo {
                                start,
                                end,
                                top,
                                baseline: top + ((h - ascent - descent) * 0.5).max(0.0) + ascent,
                                bottom: top + h,
                                left,
                                right: left + width,
                                width,
                            });
                        }
                        let result = repose_core::TextLayoutResult {
                            line_count: infos.len(),
                            width_px: content_rect.w,
                            height_px: content_rect.h,
                            first_baseline: infos.first().map_or(0.0, |l| l.baseline),
                            last_baseline: infos.last().map_or(0.0, |l| l.baseline),
                            did_overflow_width: exceeds_width,
                            did_overflow_height: exceeds_height
                                || tl.is_some_and(|tl| tl.truncated),
                            lines: infos,
                        };
                        if self
                            .prev_text_layouts
                            .get(&node_id)
                            .is_none_or(|(prev, layout)| prev != text || layout != &result)
                        {
                            callback(&result);
                            self.prev_text_layouts
                                .insert(node_id, (text.clone(), result));
                        }
                    }
                } else {
                    self.prev_text_layouts.remove(&node_id);
                }

                if let Some(selection) = &modifier.text_selection {
                    selection.set_geometry(TextLayoutGeometry {
                        wrap_width_px: content_rect.w,
                        line_height_px: line_h_px,
                        origin: (content_rect.x - rect.x, content_rect.y - rect.y),
                    });
                    if let Some(range) = selection.range()
                        && !range.is_collapsed()
                        && let Some(ref ranges) = line_ranges
                    {
                        let measure_cfg = TextMeasureConfig {
                            font_family: *font_family,
                            font_weight: font_weight.0,
                            font_style: if matches!(font_style, FontStyle::Italic) {
                                1
                            } else {
                                0
                            },
                            letter_spacing: font_px(*letter_spacing),
                            font_variation_settings: font_variation_settings
                                .as_ref()
                                .map(|s| s.to_string()),
                        };
                        let x_for = |line: &SelectionLine, byte: usize| -> f32 {
                            let local = byte.saturating_sub(line.start);
                            let m = measure_text(
                                &text[line.start..line.end],
                                size_px,
                                measure_cfg.clone(),
                            );
                            m.positions
                                .get(byte_to_char_index(&m, local))
                                .copied()
                                .unwrap_or(0.0)
                        };
                        let line_width_of = |i: usize| -> f32 {
                            if let Some(w) = line_widths.as_ref().and_then(|w| w.get(i).copied()) {
                                return w;
                            }
                            let (start, end) = ranges[i];
                            measure_text(&text[start..end], size_px, measure_cfg.clone())
                                .positions
                                .last()
                                .copied()
                                .unwrap_or(0.0)
                        };
                        let sel_lines: Vec<SelectionLine> = (first_line..last_line)
                            .filter_map(|i| {
                                let &(start, end) = ranges.get(i)?;
                                let line_w = line_width_of(i);
                                let left = line_align_x(line_w);
                                Some(SelectionLine {
                                    start,
                                    end,
                                    left,
                                    right: left + line_w,
                                    top: line_y_offsets[i],
                                    height: line_h_for(i),
                                })
                            })
                            .collect();
                        let rects = selection_rects(
                            &sel_lines,
                            &(range.min()..range.max()),
                            &x_for,
                            (content_rect.x, content_rect.y),
                        );
                        push_selection(
                            scene,
                            rects,
                            mul_alpha_brush(
                                selection_brush(
                                    modifier
                                        .text_input
                                        .as_ref()
                                        .and_then(|c| c.selection_color)
                                        .unwrap_or_else(|| locals::theme().primary),
                                ),
                                alpha_accum,
                            ),
                        );
                    }
                }

                if has_annotations {
                    let annos = annotations.as_deref().unwrap_or(&[]);
                    for i in first_line..last_line {
                        let ln = &lines[i];
                        let line_start = line_ranges
                            .as_ref()
                            .and_then(|r| r.get(i).map(|&(s, _)| s))
                            .unwrap_or(0);
                        let line_end = line_ranges
                            .as_ref()
                            .and_then(|r| r.get(i).map(|&(_, e)| e))
                            .unwrap_or(ln.len());

                        struct SegInfo {
                            start: usize,
                            end: usize,
                            color: Color,
                            font_sp: Sp,
                            decoration: TextDecoration,
                            url: Option<Arc<str>>,
                            font_weight: u16,
                            font_family: Option<&'static str>,
                            font_style: u8,
                            letter_spacing: Sp,
                            line_height: Sp,
                            background: Option<Color>,
                            background_radius: Option<repose_core::Dp>,
                            alpha: f32,
                            text_direction: TextDirection,
                            font_synthesis: FontSynthesis,
                            baseline_shift: BaselineShift,
                            draw_style: DrawStyle,
                            w: f32,
                            px: f32,
                            font_variation_settings: Option<Arc<str>>,
                        }
                        fn style_to_fs(style: &FontStyle) -> u8 {
                            if matches!(style, FontStyle::Italic) {
                                1
                            } else {
                                0
                            }
                        }
                        let mut segments: Vec<SegInfo> = Vec::new();
                        let mut cursor = line_start;

                        let mut relevant: Vec<&TextSpan> = annos
                            .iter()
                            .filter(|s| s.start < line_end && s.end > line_start)
                            .collect();
                        relevant.sort_by_key(|s| s.start);
                        let view_draw_style = draw_style;

                        for span in &relevant {
                            let seg_start = span.start.max(line_start);
                            let seg_end = span.end.min(line_end);

                            if seg_start > cursor {
                                // Default-styled segment before this span
                                segments.push(SegInfo {
                                    start: cursor,
                                    end: seg_start,
                                    color: *color,
                                    font_sp: *font_size,
                                    decoration: *text_decoration,
                                    url: None,
                                    font_weight: font_weight.0,
                                    font_family: *font_family,
                                    font_style: style_to_fs(font_style),
                                    letter_spacing: *letter_spacing,
                                    line_height: *line_height,
                                    background: None,
                                    background_radius: None,
                                    alpha: 0.0,
                                    text_direction: text_direction(),
                                    font_synthesis: FontSynthesis::Unspecified,
                                    baseline_shift: BaselineShift::Unspecified,
                                    draw_style: view_draw_style.clone(),
                                    w: 0.0,
                                    px: 0.0,
                                    font_variation_settings: None,
                                });
                            }

                            let span_color = span.style.color.unwrap_or(*color);
                            let span_size = span.style.font_size.unwrap_or(*font_size);
                            let span_decoration =
                                span.style.text_decoration.unwrap_or(*text_decoration);
                            let span_weight = span.style.font_weight.unwrap_or(font_weight.0);
                            let span_family = span.style.font_family.or(*font_family);
                            let span_style =
                                span.style.font_style.unwrap_or(style_to_fs(font_style));
                            let span_ls = span.style.letter_spacing.unwrap_or(*letter_spacing);
                            let span_lh = span.style.line_height.unwrap_or(*line_height);
                            let span_bg = span.style.background;
                            let span_bg_radius = span.style.background_radius;
                            let span_alpha = span.style.alpha;
                            let span_td = span.style.text_direction.unwrap_or(text_direction());
                            let span_fs = span
                                .style
                                .font_synthesis
                                .unwrap_or(FontSynthesis::Unspecified);
                            let span_bs = span
                                .style
                                .baseline_shift
                                .unwrap_or(BaselineShift::Unspecified);
                            let span_ds = span
                                .style
                                .draw_style
                                .clone()
                                .unwrap_or_else(|| view_draw_style.clone());
                            let span_url = span.url.clone();
                            let span_fvs =
                                span.style.font_variation_settings.clone().map(Arc::from);
                            segments.push(SegInfo {
                                start: seg_start,
                                end: seg_end,
                                color: span_color,
                                font_sp: span_size,
                                decoration: span_decoration,
                                url: span_url,
                                font_weight: span_weight,
                                font_family: span_family,
                                font_style: span_style,
                                letter_spacing: span_ls,
                                line_height: span_lh,
                                background: span_bg,
                                background_radius: span_bg_radius,
                                alpha: span_alpha,
                                text_direction: span_td,
                                font_synthesis: span_fs,
                                baseline_shift: span_bs,
                                draw_style: span_ds,
                                w: 0.0,
                                px: 0.0,
                                font_variation_settings: span_fvs,
                            });
                            cursor = seg_end;
                        }

                        if cursor < line_end {
                            segments.push(SegInfo {
                                start: cursor,
                                end: line_end,
                                color: *color,
                                font_sp: *font_size,
                                decoration: *text_decoration,
                                url: None,
                                font_weight: font_weight.0,
                                font_family: *font_family,
                                font_style: style_to_fs(font_style),
                                letter_spacing: *letter_spacing,
                                line_height: *line_height,
                                background: None,
                                background_radius: None,
                                alpha: 0.0,
                                text_direction: text_direction(),
                                font_synthesis: FontSynthesis::Unspecified,
                                baseline_shift: BaselineShift::Unspecified,
                                draw_style: view_draw_style.clone(),
                                w: 0.0,
                                px: 0.0,
                                font_variation_settings: None,
                            });
                        }

                        // Measure and emit each segment.
                        // Sp -> px via the ambient Density * TextScale
                        // (Compose `TextUnit.toPx`).
                        let mut total_w = 0.0f32;
                        let mut seg_measurements: Vec<&mut SegInfo> = segments.iter_mut().collect();
                        for info in &mut seg_measurements {
                            let seg_text = &text[info.start..info.end];
                            if seg_text.is_empty() {
                                continue;
                            }
                            info.px = font_px(info.font_sp);
                            info.w = measure_text(
                                seg_text,
                                info.px,
                                TextMeasureConfig {
                                    font_family: info.font_family,
                                    font_weight: info.font_weight,
                                    font_style: info.font_style,
                                    letter_spacing: font_px(info.letter_spacing),
                                    ..Default::default()
                                },
                            )
                            .positions
                            .last()
                            .copied()
                            .unwrap_or(0.0);
                            for object in inline_spans {
                                let is = object.start.max(info.start);
                                let ie = object.end.min(info.end);
                                if is < ie {
                                    let object_w = measure_text(
                                        &text[is..ie],
                                        info.px,
                                        TextMeasureConfig {
                                            font_family: info.font_family,
                                            font_weight: info.font_weight,
                                            font_style: info.font_style,
                                            letter_spacing: font_px(info.letter_spacing),
                                            ..Default::default()
                                        },
                                    )
                                    .positions
                                    .last()
                                    .copied()
                                    .unwrap_or(0.0);
                                    let owns =
                                        object.start >= info.start && object.start < info.end;
                                    info.w += (if owns {
                                        font_px(object.placeholder.width)
                                    } else {
                                        0.0
                                    }) - object_w;
                                }
                            }
                            total_w += info.w;
                        }
                        let suffix_width = if i + 1 == lines.len() {
                            ellipsis_width
                        } else {
                            0.0
                        };
                        let align_x_offset = text_align_offset(
                            *text_align,
                            locals::text_direction() == locals::TextDirection::Rtl,
                            content_rect.w,
                            total_w + suffix_width,
                        );
                        let mut seg_x = content_rect.x + align_x_offset;
                        let line_y = content_rect.y + line_y_offsets[i];
                        let cur_line_h = line_h_for(i);
                        let emit_run = |scene: &mut Scene,
                                        hits: &mut Vec<HitRegion>,
                                        info: &SegInfo,
                                        from: usize,
                                        to: usize,
                                        x: f32|
                         -> f32 {
                            if from >= to {
                                return 0.0;
                            }
                            let run_text = &text[from..to];
                            let run_w = measure_text(
                                run_text,
                                info.px,
                                TextMeasureConfig {
                                    font_family: info.font_family,
                                    font_weight: info.font_weight,
                                    font_style: info.font_style,
                                    letter_spacing: font_px(info.letter_spacing),
                                    ..Default::default()
                                },
                            )
                            .positions
                            .last()
                            .copied()
                            .unwrap_or(0.0);
                            let seg_rect = repose_core::Rect {
                                x,
                                y: line_y,
                                w: run_w,
                                h: cur_line_h,
                            };
                            let seg_color = if info.alpha > 0.0 {
                                mul_alpha_color(info.color, info.alpha)
                            } else {
                                info.color
                            };
                            if let Some(bg) = &info.background {
                                let radius = info
                                    .background_radius
                                    .map(|radius| Px(radius.to_px().0.min(cur_line_h * 0.5)))
                                    .unwrap_or(Px::ZERO);
                                scene.nodes.push(SceneNode::Rect {
                                    rect: seg_rect,
                                    brush: Brush::Solid(mul_alpha_color(*bg, alpha_accum)),
                                    radius: [radius; 4],
                                });
                            }
                            scene.nodes.push(SceneNode::Text {
                                rect: seg_rect,
                                text: Arc::<str>::from(run_text.to_string().into_boxed_str()),
                                color: mul_alpha_color(seg_color, alpha_accum),
                                size: Px(info.px),
                                style: TextPaintStyle {
                                    font_family: info.font_family,
                                    text_align: *text_align,
                                    font_weight: FontWeight(info.font_weight),
                                    font_style: if info.font_style == 1 {
                                        FontStyle::Italic
                                    } else {
                                        FontStyle::Normal
                                    },
                                    text_decoration: info.decoration,
                                    letter_spacing: Px(font_px(info.letter_spacing)),
                                    line_height: Px(font_px(info.line_height)),
                                    text_direction: info.text_direction,
                                    font_synthesis: info.font_synthesis,
                                    baseline_shift: info.baseline_shift,
                                    draw_style: info.draw_style.clone(),
                                    url: info.url.clone(),
                                    font_variation_settings: info.font_variation_settings.clone(),
                                },
                            });
                            if let Some(url) = &info.url {
                                let mut link_hash = view_id.wrapping_mul(0x9E3779B97F4A7C15);
                                link_hash ^= (info.start as u64).wrapping_mul(0xBF58476D1CE4E5B9);
                                link_hash ^= (info.end as u64).wrapping_mul(0x94D049BB133111EB);
                                link_hash ^= link_hash >> 29;
                                let link_id = if link_hash == 0 { 1 } else { link_hash };
                                let link_url = url.clone();
                                let mut link_hit = HitRegion {
                                    id: link_id,
                                    rect: seg_rect,
                                    cursor: Some(CursorIcon::Pointer),
                                    on_click: Some(Rc::new(move || {
                                        open_url(&link_url);
                                    })),
                                    ..Default::default()
                                };
                                register_hit(&mut link_hit, &text_hit_context, None);
                                hits.push(link_hit);
                            }
                            run_w
                        };
                        for info in &segments {
                            if info.start >= info.end {
                                continue;
                            }
                            let mut objects: Vec<usize> = (0..inline_spans.len())
                                .filter(|&index| {
                                    inline_spans[index].start < info.end
                                        && inline_spans[index].end > info.start
                                })
                                .collect();
                            objects.sort_by_key(|&index| inline_spans[index].start);
                            let mut cursor = info.start;
                            let mut x = seg_x;
                            for index in objects {
                                let object = &inline_spans[index];
                                let object_start = object.start.max(info.start);
                                let object_end = object.end.min(info.end);
                                x += emit_run(scene, hits, info, cursor, object_start, x);
                                let width = font_px(object.placeholder.width);
                                let height = font_px(object.placeholder.height);
                                let object_y = line_y + ((cur_line_h - height) * 0.5).max(0.0);
                                let object_text_w = measure_text(
                                    &text[object_start..object_end],
                                    info.px,
                                    TextMeasureConfig {
                                        font_family: info.font_family,
                                        font_weight: info.font_weight,
                                        font_style: info.font_style,
                                        letter_spacing: font_px(info.letter_spacing),
                                        ..Default::default()
                                    },
                                )
                                .positions
                                .last()
                                .copied()
                                .unwrap_or(0.0);
                                let owns = object.start >= info.start && object.start < info.end;
                                if owns && let Some(&child_id) = children.get(index) {
                                    let child_location = self.layout_for_node(child_id).location;
                                    self.walk_paint(
                                        child_id,
                                        scene,
                                        hits,
                                        sems,
                                        textfield_states,
                                        interactions,
                                        focused,
                                        (x - child_location.x, object_y - child_location.y),
                                        alpha_accum,
                                        next_sem_parent,
                                        child_interaction_source,
                                        &node_hit_context,
                                        font_px,
                                        allow_cache,
                                        deferred,
                                        skip_defer,
                                        defer_except,
                                    );
                                }
                                x += if owns { width } else { object_text_w };
                                cursor = object_end;
                            }
                            x += emit_run(scene, hits, info, cursor, info.end, x);
                            seg_x = x;
                        }
                        if suffix_width > 0.0 {
                            scene.nodes.push(SceneNode::Text {
                                rect: repose_core::Rect {
                                    x: seg_x,
                                    y: line_y,
                                    w: suffix_width,
                                    h: cur_line_h,
                                },
                                text: Arc::from("…"),
                                color: mul_alpha_color(*color, alpha_accum),
                                size: Px(size_px),
                                style: TextPaintStyle {
                                    font_family: *font_family,
                                    font_weight: *font_weight,
                                    font_style: *font_style,
                                    letter_spacing: Px(font_px(*letter_spacing)),
                                    line_height: Px(font_px(*line_height)),
                                    font_variation_settings: font_variation_settings.clone(),
                                    ..Default::default()
                                },
                            });
                        }
                    }
                } else {
                    let fw_val = font_weight.0;
                    let fs_val = if matches!(font_style, FontStyle::Italic) {
                        1
                    } else {
                        0
                    };
                    for i in first_line..last_line {
                        let ln = &lines[i];
                        let line_w = line_widths
                            .as_ref()
                            .and_then(|w| w.get(i).copied())
                            .unwrap_or_else(|| {
                                measure_text(
                                    ln,
                                    size_px,
                                    TextMeasureConfig {
                                        font_family: *font_family,
                                        font_weight: fw_val,
                                        font_style: fs_val,
                                        letter_spacing: font_px(*letter_spacing),
                                        ..Default::default()
                                    },
                                )
                                .positions
                                .last()
                                .copied()
                                .unwrap_or(0.0)
                            });
                        let seg_rect = repose_core::Rect {
                            x: content_rect.x + line_align_x(line_w),
                            y: content_rect.y + line_y_offsets[i],
                            w: content_rect.w,
                            h: line_h_for(i),
                        };
                        scene.nodes.push(SceneNode::Text {
                            rect: seg_rect,
                            text: Arc::<str>::from(ln.clone()),
                            color: mul_alpha_color(*color, alpha_accum),
                            size: Px(size_px),
                            style: TextPaintStyle {
                                font_family: *font_family,
                                text_align: *text_align,
                                font_weight: *font_weight,
                                font_style: *font_style,
                                text_decoration: *text_decoration,
                                letter_spacing: Px(font_px(*letter_spacing)),
                                line_height: Px(font_px(*line_height)),
                                draw_style: draw_style.clone(),
                                url: url.clone(),
                                font_variation_settings: font_variation_settings.clone(),
                                ..Default::default()
                            },
                        });
                        if let Some(link_url) = url {
                            let link_id = view_id ^ 0x8000_0000_0000_0000;
                            let lu = link_url.clone();
                            let mut link_hit = HitRegion {
                                id: link_id,
                                rect: seg_rect,
                                cursor: Some(CursorIcon::Pointer),
                                on_click: Some(Rc::new(move || {
                                    open_url(&lu);
                                })),
                                ..Default::default()
                            };
                            register_hit(&mut link_hit, &text_hit_context, None);
                            hits.push(link_hit);
                        }
                    }
                }

                if need_clip {
                    scene.nodes.push(SceneNode::PopClip);
                }
                let semantic = semantics.as_ref().or(modifier.semantics.as_ref());
                let (scrollable, can_expand, can_collapse, can_dismiss) =
                    sem_capabilities(&modifier);
                let mut sem_node = SemNode {
                    id: view_id,
                    parent: sem_parent,
                    role: semantic.map_or(Role::Text, |s| s.role),
                    label: semantic
                        .and_then(|s| s.label.clone())
                        .or_else(|| Some(text.clone())),
                    rect,
                    focused: is_focused,
                    enabled: semantic.is_none_or(|s| s.enabled) && !modifier.disabled,
                    selectable_group: semantic.is_some_and(|s| s.selectable_group),
                    checked: semantic.and_then(|s| s.checked),
                    mixed: semantic.is_some_and(|s| s.mixed),
                    selected: semantic.and_then(|s| s.selected),
                    value: semantic.and_then(|s| s.value.clone()),
                    test_tag: semantic.and_then(|s| s.test_tag.clone()),
                    ..Default::default()
                };
                semantic.map_or_else(SemExtras::none, SemExtras::of).apply(
                    &mut sem_node,
                    scrollable,
                    can_expand,
                    can_collapse,
                    can_dismiss,
                );
                sems.push(sem_node);
                next_sem_parent = Some(view_id);
            }
            ViewKind::Image {
                handle,
                tint,
                fit,
                filter,
                source_rect,
                alignment,
            } => {
                scene.nodes.push(SceneNode::Image {
                    rect,
                    handle: *handle,
                    tint: mul_alpha_color(*tint, alpha_accum),
                    style: ImagePaintStyle {
                        fit: *fit,
                        filter: *filter,
                        source_rect: *source_rect,
                        alignment: *alignment,
                    },
                });
            }
            ViewKind::Box if modifier.text_input.is_some() => {
                let ti = modifier.text_input.as_ref().unwrap();
                let multiline = ti.multiline;
                let hint = &ti.hint;
                let on_change = &ti.on_change;
                let on_submit = &ti.on_submit;
                let focus_tracker = &ti.focus_tracker;
                let value = &ti.value;
                let tf_key = view_id;

                if let Some(cell) = focus_tracker.as_ref() {
                    let was = cell.get();
                    cell.set(is_focused);
                    if was != is_focused {
                        repose_core::request_frame();
                    }
                }

                // Sync still needed for hit-region path / thread-local map, but paint already did apply.
                if let Some(state_rc) = textfield_states.get(&tf_key) {
                    crate::textfield::set_textfield_state(tf_key, state_rc.clone());
                    let mut st = state_rc.borrow_mut();
                    st.apply_controlled_value(value);
                }

                // Scroll wheel support for multiline text areas
                let scroll_metrics = crate::textfield::TextFieldMetrics::from_config(ti);
                let on_scroll = if multiline {
                    let key = tf_key;
                    let h = content_rect.h;
                    let wrap_w = content_rect.w.max(1.0);
                    let states = textfield_states.get(&key).cloned();
                    let metrics = scroll_metrics.clone();
                    Some(Rc::new(move |d: Vec2| -> Vec2 {
                        let Some(st_rc) = states.as_ref() else {
                            return d;
                        };
                        let mut st = st_rc.borrow_mut();
                        st.set_inner_height(h);
                        let display = st.visual_transformation.as_ref().map_or_else(
                            || st.text.clone(),
                            |transformation| {
                                let annotated =
                                    repose_core::AnnotatedString::new(st.text.clone(), vec![]);
                                transformation.filter(&annotated).text.text
                            },
                        );
                        let layout = crate::textfield::layout_text_area_with_metrics(
                            &display, wrap_w, &metrics,
                        );
                        let content_h = layout.ranges.len().max(1) as f32 * layout.line_h_px;
                        let max_y = (content_h - st.inner_height).max(0.0);

                        let before = st.scroll_target_y;
                        let target = (st.scroll_target_y + d.y).clamp(0.0, max_y);
                        st.scroll_target_y = target;

                        let consumed = target - before;
                        Vec2 {
                            x: d.x,
                            y: d.y - consumed,
                        }
                    }) as Rc<dyn Fn(Vec2) -> Vec2>)
                } else {
                    // Single-line horizontal scroll (mouse wheel or trackpad)
                    let key = tf_key;
                    let inner_w = content_rect.w.max(1.0);
                    let states = textfield_states.get(&key).cloned();
                    let metrics = scroll_metrics;
                    Some(Rc::new(move |d: Vec2| -> Vec2 {
                        let Some(st_rc) = states.as_ref() else {
                            return d;
                        };
                        let mut st = st_rc.borrow_mut();
                        st.set_inner_width(inner_w);
                        let display = st.visual_transformation.as_ref().map_or_else(
                            || st.text.clone(),
                            |transformation| {
                                let annotated =
                                    repose_core::AnnotatedString::new(st.text.clone(), vec![]);
                                transformation.filter(&annotated).text.text
                            },
                        );
                        let m = crate::textfield::measure_text(
                            &display,
                            metrics.font_px,
                            metrics.measure_config(),
                        );
                        let content_w = m.content_width();
                        let max_x = (content_w - st.inner_width).max(0.0);

                        let before = st.scroll_target;
                        let target = (st.scroll_target - d.y).clamp(0.0, max_x);
                        st.scroll_target = target;

                        let consumed = before - target;
                        Vec2 {
                            x: d.x - consumed,
                            y: d.y,
                        }
                    }) as Rc<dyn Fn(Vec2) -> Vec2>)
                };

                if !modifier.hit_passthrough {
                    let sensitive = ti.sensitive
                        || matches!(
                            ti.keyboard_type,
                            repose_core::KeyboardType::Password
                                | repose_core::KeyboardType::NumberPassword
                                | repose_core::KeyboardType::DecimalPassword
                                | repose_core::KeyboardType::NumberPasswordSigned
                                | repose_core::KeyboardType::DecimalPasswordSigned
                        );
                    let user_on_action = modifier.on_action.clone().map(|handler| {
                        Rc::new(move |action| {
                            if sensitive
                                && matches!(
                                    action,
                                    repose_core::shortcuts::Action::Copy
                                        | repose_core::shortcuts::Action::Cut
                                )
                            {
                                return true;
                            }
                            handler(action)
                        })
                            as Rc<dyn Fn(repose_core::shortcuts::Action) -> bool>
                    });
                    let change_cb = on_change.clone();
                    let is_multiline = multiline;
                    let can_edit = ti.enabled && !ti.read_only;
                    let text_config = ti.clone();
                    let action_state = textfield_states.get(&tf_key).cloned();
                    let action_metrics = crate::textfield::TextFieldMetrics::from_config(ti);
                    let tf_on_action: Option<Rc<dyn Fn(repose_core::shortcuts::Action) -> bool>> =
                        Some(Rc::new(move |action| {
                            use repose_core::shortcuts::Action;
                            if sensitive && matches!(action, Action::Copy | Action::Cut) {
                                return true;
                            }
                            if !can_edit
                                && matches!(
                                    &action,
                                    repose_core::shortcuts::Action::Cut
                                        | repose_core::shortcuts::Action::Paste
                                        | repose_core::shortcuts::Action::Undo
                                        | repose_core::shortcuts::Action::Redo
                                )
                            {
                                return true;
                            }
                            let Some(st) = action_state.clone() else {
                                return false;
                            };
                            match action {
                                Action::Copy => {
                                    let text = st.borrow().selected_text();
                                    if text.is_empty() {
                                        return false;
                                    }
                                    repose_core::clipboard::copy_to_clipboard(&text);
                                    true
                                }
                                Action::Cut => {
                                    let mut edited = st.borrow().clone();
                                    let Some(text) =
                                        crate::textfield::cut_with_input_transformation_config(
                                            &text_config,
                                            &mut edited,
                                        )
                                    else {
                                        return false;
                                    };
                                    crate::textfield::ensure_caret_visible_with_metrics(
                                        &mut edited,
                                        is_multiline,
                                        &action_metrics,
                                    );
                                    let value = edited.text.clone();
                                    let selection = edited.selection.clone();
                                    *st.borrow_mut() = edited;
                                    repose_core::clipboard::copy_to_clipboard(&text);
                                    if let Some(cb) = &change_cb {
                                        cb(value, selection);
                                    }
                                    true
                                }
                                Action::Paste => {
                                    let Some(mut text) = repose_core::clipboard::paste_text()
                                    else {
                                        return false;
                                    };
                                    if is_multiline {
                                        text.retain(|c| {
                                            c == '\n' || (!c.is_control() && c != '\r')
                                        });
                                    } else {
                                        text.retain(|c| !c.is_control() && c != '\n' && c != '\r');
                                    }
                                    if text.is_empty() {
                                        return false;
                                    }
                                    let mut edited = st.borrow().clone();
                                    crate::textfield::insert_text_with_input_transformation_config(
                                        &text_config,
                                        &mut edited,
                                        &text,
                                        true,
                                    );
                                    crate::textfield::ensure_caret_visible_with_metrics(
                                        &mut edited,
                                        is_multiline,
                                        &action_metrics,
                                    );
                                    let value = edited.text.clone();
                                    let selection = edited.selection.clone();
                                    *st.borrow_mut() = edited;
                                    if let Some(cb) = &change_cb {
                                        cb(value, selection);
                                    }
                                    true
                                }
                                Action::SelectAll => {
                                    let mut edited = st.borrow().clone();
                                    edited.selection = 0..edited.text.len();
                                    crate::textfield::ensure_caret_visible_with_metrics(
                                        &mut edited,
                                        is_multiline,
                                        &action_metrics,
                                    );
                                    let text = edited.text.clone();
                                    *st.borrow_mut() = edited;
                                    if !sensitive && !text.is_empty() {
                                        repose_core::clipboard::set_primary_selection(&text);
                                    }
                                    true
                                }
                                Action::Undo => {
                                    let mut edited = st.borrow().clone();
                                    if !crate::textfield::undo_with_input_transformation_config(
                                        &text_config,
                                        &mut edited,
                                    ) {
                                        return false;
                                    }
                                    crate::textfield::ensure_caret_visible_with_metrics(
                                        &mut edited,
                                        is_multiline,
                                        &action_metrics,
                                    );
                                    let value = edited.text.clone();
                                    let selection = edited.selection.clone();
                                    *st.borrow_mut() = edited;
                                    if let Some(cb) = &change_cb {
                                        cb(value, selection);
                                    }
                                    true
                                }
                                Action::Redo => {
                                    let mut edited = st.borrow().clone();
                                    if !crate::textfield::redo_with_input_transformation_config(
                                        &text_config,
                                        &mut edited,
                                    ) {
                                        return false;
                                    }
                                    crate::textfield::ensure_caret_visible_with_metrics(
                                        &mut edited,
                                        is_multiline,
                                        &action_metrics,
                                    );
                                    let value = edited.text.clone();
                                    let selection = edited.selection.clone();
                                    *st.borrow_mut() = edited;
                                    if let Some(cb) = &change_cb {
                                        cb(value, selection);
                                    }
                                    true
                                }
                                _ => false,
                            }
                        }));

                    let combined: Option<Rc<dyn Fn(repose_core::shortcuts::Action) -> bool>> =
                        match (user_on_action, tf_on_action) {
                            (Some(u), Some(t)) => Some(Rc::new(move |a| u(a.clone()) || t(a))),
                            (Some(u), None) => Some(u),
                            (None, Some(t)) => Some(t),
                            (None, None) => None,
                        };

                    let font_size_sp = ti
                        .text_style
                        .as_ref()
                        .map(|ts| ts.font_size)
                        .filter(|&v| v != Sp::ZERO)
                        .unwrap_or(crate::textfield::TF_FONT_SP);
                    let mut text_hit = HitRegion {
                        id: view_id,
                        rect,
                        on_scroll,
                        focusable: ti.enabled,
                        z_index: modifier.z_index,
                        on_text_change: on_change.clone(),
                        on_text_submit: on_submit.clone(),
                        tf_state_key: Some(tf_key),
                        tf_multiline: multiline,
                        tf_content_origin: Some((text_content_rect.x, text_content_rect.y)),
                        tf_enabled: ti.enabled,
                        tf_read_only: ti.read_only,
                        tf_sensitive: ti.sensitive,
                        tf_value: ti.value.clone(),
                        tf_font_size: font_size_sp,
                        tf_selection: ti.selection.clone(),
                        on_action: combined,
                        cursor: Some(crate::CursorIcon::Text),
                        keyboard_type: ti.keyboard_type,
                        capitalization: ti.capitalization,
                        ime_action: ti.ime_action,
                        auto_correct: ti.auto_correct_enabled.or_else(|| {
                            use repose_core::text::KeyboardType::*;
                            matches!(
                                ti.keyboard_type,
                                Password
                                    | NumberPassword
                                    | DecimalPassword
                                    | NumberPasswordSigned
                                    | DecimalPasswordSigned
                            )
                            .then_some(false)
                        }),
                        spellcheck: ti.spellcheck_enabled.or_else(|| {
                            use repose_core::text::KeyboardType::*;
                            matches!(
                                ti.keyboard_type,
                                Password
                                    | NumberPassword
                                    | DecimalPassword
                                    | NumberPasswordSigned
                                    | DecimalPasswordSigned
                            )
                            .then_some(false)
                        }),
                        focus_group_id: if modifier.focus_group {
                            Some(view_id)
                        } else {
                            self.focus_group_stack.last().copied()
                        },
                        ..HitRegion::from_modifier(view_id, rect, &modifier)
                    };
                    register_hit(&mut text_hit, &node_hit_context, Some(ti));
                    hits.push(text_hit);
                }

                let semantic = semantics.as_ref().or(modifier.semantics.as_ref());
                let (scrollable, can_expand, can_collapse, can_dismiss) =
                    sem_capabilities(&modifier);
                let mut sem_node = SemNode {
                    id: view_id,
                    parent: sem_parent,
                    role: semantic.map_or(Role::TextField, |s| s.role),
                    label: semantic
                        .and_then(|s| s.label.clone())
                        .or_else(|| Some(hint.clone())),
                    rect,
                    focused: is_focused,
                    enabled: ti.enabled && semantic.is_none_or(|s| s.enabled),
                    selectable_group: semantic.is_some_and(|s| s.selectable_group),
                    checked: semantic.and_then(|s| s.checked),
                    mixed: semantic.is_some_and(|s| s.mixed),
                    selected: semantic.and_then(|s| s.selected),
                    value: semantic.and_then(|s| s.value.clone()),
                    test_tag: semantic.and_then(|s| s.test_tag.clone()),
                    ..Default::default()
                };
                semantic.map_or_else(SemExtras::none, SemExtras::of).apply(
                    &mut sem_node,
                    scrollable,
                    can_expand,
                    can_collapse,
                    can_dismiss,
                );
                sems.push(sem_node);
                next_sem_parent = Some(view_id);
            }
            _ => {
                if let Some(s) = semantics.as_ref().or(modifier.semantics.as_ref()) {
                    let (scrollable, can_expand, can_collapse, can_dismiss) =
                        sem_capabilities(&modifier);
                    let mut sem_node = SemNode {
                        id: view_id,
                        parent: sem_parent,
                        role: s.role,
                        label: s.label.clone(),
                        rect,
                        focused: is_focused,
                        enabled: !modifier.disabled,
                        selectable_group: s.selectable_group,
                        checked: s.checked,
                        selected: s.selected,
                        value: s.value.clone(),
                        test_tag: s.test_tag.clone(),
                        ..Default::default()
                    };
                    SemExtras::of(s).apply(
                        &mut sem_node,
                        scrollable,
                        can_expand,
                        can_collapse,
                        can_dismiss,
                    );
                    sems.push(sem_node);
                    next_sem_parent = Some(view_id);
                }
            }
        }

        self.notify_layout(view_id, &modifier, rect, &node_hit_context);

        // Children
        let child_offset_px = base_px;
        // Handle modifier-based scroll containers.
        // This runs before the match on kind, so modifier scroll takes priority.
        if let Some(scroll) = &modifier.scroll {
            // The scrollport is the padding box, not the border box: overflow
            // clips at the padding edge (CSS Overflow 3).
            let border_px = modifier
                .border
                .as_ref()
                .map(|b| b.width.to_px().0.max(0.0))
                .unwrap_or(0.0);
            let scrollport = if border_px > 0.0 {
                repose_core::Rect {
                    x: content_rect.x + border_px,
                    y: content_rect.y + border_px,
                    w: (content_rect.w - border_px * 2.0).max(0.0),
                    h: (content_rect.h - border_px * 2.0).max(0.0),
                }
            } else {
                content_rect
            };
            match scroll {
                ScrollBinding::Vertical(b) => {
                    if !modifier.hit_passthrough {
                        let mut scroll_hit = HitRegion {
                            id: view_id,
                            rect,
                            on_scroll: b.on_scroll.clone(),
                            on_scroll_with_source: b.on_scroll_with_source.clone(),
                            focusable: false,
                            z_index: modifier.z_index,
                            ..HitRegion::from_modifier(view_id, rect, &modifier)
                        };
                        register_hit(&mut scroll_hit, &node_hit_context, None);
                        hits.push(scroll_hit);
                    }
                    let vp = scrollport;
                    if let Some(s) = &b.set_viewport_main {
                        s(vp.h.max(0.0));
                    }
                    let mut ch = 0.0f32;
                    for &c in &children {
                        let l = self.layout_for_node(c);
                        ch = ch.max(l.location.y + l.size.height);
                    }
                    // taffy 0.14: browser-accurate scrollable overflow rect
                    // (end padding, nested overflow, RTL/start-side). It can
                    // only extend the manual child walk above, never shrink it.
                    ch = ch.max(layout.scrollable_overflow_rect.bottom()).max(0.0);
                    if let Some(s) = &b.set_content_main {
                        s(ch);
                    }
                    let off = b.get_offset_main.as_ref().map(|f| f()).unwrap_or(0.0);

                    scene.nodes.push(SceneNode::PushClip {
                        rect: vp,
                        radius: [Px::ZERO; 4],
                        op: crate::ClipOp::Intersect,
                    });

                    let scroll_hit_context = node_hit_context.with_clip(vp, ClipOp::Intersect);
                    let cull_viewport = node_hit_context.project_rect(vp);
                    let scrolled_offset = (child_offset_px.0, child_offset_px.1 - off);

                    for &child_id in &children {
                        let l = self.layout_for_node(child_id);
                        let child_rect = repose_core::Rect {
                            x: scrolled_offset.0 + l.location.x,
                            y: scrolled_offset.1 + l.location.y,
                            w: l.size.width,
                            h: l.size.height,
                        };
                        let cull_context = self
                            .tree
                            .get(child_id)
                            .and_then(|node| node.modifier.transform)
                            .map(|transform| {
                                scroll_hit_context
                                    .with_transform(resolved_transform(child_rect, transform))
                            })
                            .unwrap_or_else(|| scroll_hit_context.clone());
                        if !self.subtree_may_paint_outside(child_id)
                            && !cull_context.intersects(child_rect, cull_viewport)
                        {
                            self.stats.paint_culled += 1;
                            continue;
                        }
                        self.walk_paint(
                            child_id,
                            scene,
                            hits,
                            sems,
                            textfield_states,
                            interactions,
                            focused,
                            scrolled_offset,
                            alpha_accum,
                            next_sem_parent,
                            child_interaction_source,
                            &scroll_hit_context,
                            font_px,
                            allow_cache,
                            deferred,
                            skip_defer,
                            defer_except,
                        );
                    }

                    if b.show_scrollbar {
                        push_scrollbar(ScrollbarParams {
                            scene: scene,
                            hits: hits,
                            interactions: interactions,
                            vid: view_id,
                            vp: vp,
                            content_len: ch,
                            offset: off,
                            z: modifier.z_index,
                            axis: ScrollbarAxis::V,
                            style: &modifier.scrollbar_style_or_default(),
                            alpha: alpha_accum,
                            set_offset: b.set_offset_main.clone(),
                            get_offset: b.get_offset_main.clone(),
                            reversed: b.reversed,
                            hit_context: &scroll_hit_context,
                        });
                    }

                    scene.nodes.push(SceneNode::PopClip);
                }
                ScrollBinding::Horizontal(b) => {
                    if !modifier.hit_passthrough {
                        let mut scroll_hit = HitRegion {
                            id: view_id,
                            rect,
                            on_scroll: b.on_scroll.clone(),
                            on_scroll_with_source: b.on_scroll_with_source.clone(),
                            focusable: false,
                            z_index: modifier.z_index,
                            ..HitRegion::from_modifier(view_id, rect, &modifier)
                        };
                        register_hit(&mut scroll_hit, &node_hit_context, None);
                        hits.push(scroll_hit);
                    }
                    let vp = scrollport;
                    if let Some(s) = &b.set_viewport_main {
                        s(vp.w.max(0.0));
                    }
                    let mut cw = 0.0f32;
                    for &c in &children {
                        let l = self.layout_for_node(c);
                        cw = cw.max(l.location.x + l.size.width);
                    }
                    // taffy 0.14 scrollable overflow rect: see vertical path.
                    cw = cw.max(layout.scrollable_overflow_rect.right()).max(0.0);
                    if let Some(s) = &b.set_content_main {
                        s(cw);
                    }
                    let off = b.get_offset_main.as_ref().map(|f| f()).unwrap_or(0.0);

                    scene.nodes.push(SceneNode::PushClip {
                        rect: vp,
                        radius: [Px::ZERO; 4],
                        op: crate::ClipOp::Intersect,
                    });

                    let scroll_hit_context = node_hit_context.with_clip(vp, ClipOp::Intersect);
                    let cull_viewport = node_hit_context.project_rect(vp);
                    let x = Self::scroll_x(off, cw, vp.w, b.reversed);
                    let scrolled_offset = (child_offset_px.0 - x, child_offset_px.1);

                    for &child_id in &children {
                        let l = self.layout_for_node(child_id);
                        let child_rect = repose_core::Rect {
                            x: scrolled_offset.0 + l.location.x,
                            y: scrolled_offset.1 + l.location.y,
                            w: l.size.width,
                            h: l.size.height,
                        };
                        let cull_context = self
                            .tree
                            .get(child_id)
                            .and_then(|node| node.modifier.transform)
                            .map(|transform| {
                                scroll_hit_context
                                    .with_transform(resolved_transform(child_rect, transform))
                            })
                            .unwrap_or_else(|| scroll_hit_context.clone());
                        if !self.subtree_may_paint_outside(child_id)
                            && !cull_context.intersects(child_rect, cull_viewport)
                        {
                            self.stats.paint_culled += 1;
                            continue;
                        }
                        self.walk_paint(
                            child_id,
                            scene,
                            hits,
                            sems,
                            textfield_states,
                            interactions,
                            focused,
                            scrolled_offset,
                            alpha_accum,
                            next_sem_parent,
                            child_interaction_source,
                            &scroll_hit_context,
                            font_px,
                            allow_cache,
                            deferred,
                            skip_defer,
                            defer_except,
                        );
                    }

                    if b.show_scrollbar {
                        push_scrollbar(ScrollbarParams {
                            scene: scene,
                            hits: hits,
                            interactions: interactions,
                            vid: view_id,
                            vp: vp,
                            content_len: cw,
                            offset: off,
                            z: modifier.z_index,
                            axis: ScrollbarAxis::H,
                            style: &modifier.scrollbar_style_or_default(),
                            alpha: alpha_accum,
                            set_offset: b.set_offset_main.clone(),
                            get_offset: b.get_offset_main.clone(),
                            reversed: b.reversed,
                            hit_context: &scroll_hit_context,
                        });
                    }

                    scene.nodes.push(SceneNode::PopClip);
                }
                ScrollBinding::Both(b) => {
                    if !modifier.hit_passthrough {
                        let mut scroll_hit = HitRegion {
                            id: view_id,
                            rect,
                            on_scroll: b.on_scroll.clone(),
                            on_scroll_with_source: b.on_scroll_with_source.clone(),
                            focusable: false,
                            z_index: modifier.z_index,
                            ..HitRegion::from_modifier(view_id, rect, &modifier)
                        };
                        register_hit(&mut scroll_hit, &node_hit_context, None);
                        hits.push(scroll_hit);
                    }
                    let vp = scrollport;
                    if let Some(s) = &b.set_viewport_width {
                        s(vp.w.max(0.0));
                    }
                    if let Some(s) = &b.set_viewport_height {
                        s(vp.h.max(0.0));
                    }
                    let mut cw = 0.0f32;
                    let mut ch = 0.0f32;
                    for &c in &children {
                        let mut stack: Vec<(NodeId, f32, f32)> = vec![(c, 0.0f32, 0.0f32)];
                        while let Some((cid, ox, oy)) = stack.pop() {
                            let l = self.layout_for_node(cid);
                            let ax = ox + l.location.x;
                            let ay = oy + l.location.y;
                            cw = cw.max(ax + l.size.width);
                            ch = ch.max(ay + l.size.height);
                            if let Some(node) = self.tree.get(cid) {
                                for &k in &node.children {
                                    stack.push((k, ax, ay));
                                }
                            }
                        }
                    }
                    // taffy 0.14 scrollable overflow rect: catches end padding
                    // and RTL/start-side overflow the manual walk can miss.
                    cw = cw.max(layout.scrollable_overflow_rect.right()).max(0.0);
                    ch = ch.max(layout.scrollable_overflow_rect.bottom()).max(0.0);
                    if let Some(s) = &b.set_content_width {
                        s(cw);
                    }
                    if let Some(s) = &b.set_content_height {
                        s(ch);
                    }
                    let (ox, oy) = b.get_offset_xy.as_ref().map(|f| f()).unwrap_or((0.0, 0.0));

                    scene.nodes.push(SceneNode::PushClip {
                        rect: vp,
                        radius: [Px::ZERO; 4],
                        op: crate::ClipOp::Intersect,
                    });
                    let scroll_hit_context = node_hit_context.with_clip(vp, ClipOp::Intersect);
                    let cull_viewport = node_hit_context.project_rect(vp);
                    let x = Self::scroll_x(ox, cw, vp.w, b.reversed_x);
                    let scrolled_offset = (child_offset_px.0 - x, child_offset_px.1 - oy);
                    for &child_id in &children {
                        let l = self.layout_for_node(child_id);
                        let child_rect = repose_core::Rect {
                            x: scrolled_offset.0 + l.location.x,
                            y: scrolled_offset.1 + l.location.y,
                            w: l.size.width,
                            h: l.size.height,
                        };
                        let cull_context = self
                            .tree
                            .get(child_id)
                            .and_then(|node| node.modifier.transform)
                            .map(|transform| {
                                scroll_hit_context
                                    .with_transform(resolved_transform(child_rect, transform))
                            })
                            .unwrap_or_else(|| scroll_hit_context.clone());
                        if !self.subtree_may_paint_outside(child_id)
                            && !cull_context.intersects(child_rect, cull_viewport)
                        {
                            self.stats.paint_culled += 1;
                            continue;
                        }
                        self.walk_paint(
                            child_id,
                            scene,
                            hits,
                            sems,
                            textfield_states,
                            interactions,
                            focused,
                            scrolled_offset,
                            alpha_accum,
                            next_sem_parent,
                            child_interaction_source,
                            &scroll_hit_context,
                            font_px,
                            allow_cache,
                            deferred,
                            skip_defer,
                            defer_except,
                        );
                    }
                    if b.show_scrollbar {
                        let set_y = b
                            .set_offset_xy
                            .clone()
                            .and_then(|s| {
                                b.get_offset_xy.clone().map(|g| {
                                    Rc::new(move |y| {
                                        let (ox, _) = g();
                                        s(ox, y)
                                    }) as Rc<dyn Fn(f32)>
                                })
                            })
                            .or_else(|| {
                                b.set_offset_xy
                                    .clone()
                                    .map(|s| Rc::new(move |y| s(ox, y)) as Rc<dyn Fn(f32)>)
                            });
                        let set_x = b
                            .set_offset_xy
                            .clone()
                            .and_then(|s| {
                                b.get_offset_xy.clone().map(|g| {
                                    Rc::new(move |x| {
                                        let (_, oy) = g();
                                        s(x, oy)
                                    }) as Rc<dyn Fn(f32)>
                                })
                            })
                            .or_else(|| {
                                b.set_offset_xy
                                    .clone()
                                    .map(|s| Rc::new(move |x| s(x, oy)) as Rc<dyn Fn(f32)>)
                            });
                        let get_y = b
                            .get_offset_xy
                            .clone()
                            .map(|g| Rc::new(move || g().1) as Rc<dyn Fn() -> f32>);
                        let get_x = b
                            .get_offset_xy
                            .clone()
                            .map(|g| Rc::new(move || g().0) as Rc<dyn Fn() -> f32>);
                        push_scrollbar(ScrollbarParams {
                            scene: scene,
                            hits: hits,
                            interactions: interactions,
                            vid: view_id,
                            vp: vp,
                            content_len: ch,
                            offset: oy,
                            z: modifier.z_index,
                            axis: ScrollbarAxis::V,
                            style: &modifier.scrollbar_style_or_default(),
                            alpha: alpha_accum,
                            set_offset: set_y,
                            get_offset: get_y,
                            reversed: b.reversed_y,
                            hit_context: &scroll_hit_context,
                        });
                        push_scrollbar(ScrollbarParams {
                            scene: scene,
                            hits: hits,
                            interactions: interactions,
                            vid: view_id,
                            vp: vp,
                            content_len: cw,
                            offset: ox,
                            z: modifier.z_index,
                            axis: ScrollbarAxis::H,
                            style: &modifier.scrollbar_style_or_default(),
                            alpha: alpha_accum,
                            set_offset: set_x,
                            get_offset: get_x,
                            reversed: b.reversed_x,
                            hit_context: &scroll_hit_context,
                        });
                    }
                    scene.nodes.push(SceneNode::PopClip);
                }
            }
        } else {
            // Non-scroll children. Every kind walks its children the same way;
            // stacking and clipping are carried by the modifiers above.
            // Inline content children were already painted at their placeholders.
            let inline_children = match &kind {
                ViewKind::Text {
                    inline_content: Some(spans),
                    ..
                } => spans.len(),
                _ => 0,
            };
            for (index, &child_id) in children.iter().enumerate() {
                if index < inline_children {
                    continue;
                }
                self.walk_paint(
                    child_id,
                    scene,
                    hits,
                    sems,
                    textfield_states,
                    interactions,
                    focused,
                    child_offset_px,
                    alpha_accum,
                    next_sem_parent,
                    child_interaction_source,
                    &node_hit_context,
                    font_px,
                    allow_cache,
                    deferred,
                    skip_defer,
                    defer_except,
                );
            }
        }
        if let Some((hit_start, sem_start)) = subtree_start {
            if modifier.inert || modifier.disabled || alpha_accum <= 0.01 {
                hits.truncate(hit_start);
                sems.truncate(sem_start);
            } else {
                for hit in &mut hits[hit_start..] {
                    if hit.id != view_id {
                        hit.z_index += modifier.z_index;
                    }
                }
            }
        }
        self.close_node(
            scene,
            &modifier,
            layer_id,
            scope_transform_pushed,
            push_bounds_clip,
            overflow_clip,
            push_round_clip,
            shape_clip.is_some(),
            indication.as_deref(),
            view_id,
            rect,
            round_clip_px,
            alpha_accum,
        );
    }
}

fn sem_capabilities(modifier: &Modifier) -> (bool, bool, bool, bool) {
    let scrollable = modifier.scroll.as_ref().is_some_and(|b| match b {
        ScrollBinding::Vertical(x) | ScrollBinding::Horizontal(x) => x.on_scroll.is_some(),
        ScrollBinding::Both(x) => x.on_scroll.is_some(),
    });
    (
        scrollable,
        modifier.on_expand.is_some(),
        modifier.on_collapse.is_some(),
        modifier.on_dismiss.is_some(),
    )
}

struct SemExtras {
    heading: bool,
    live_region: Option<LiveRegion>,
    state_description: Option<String>,
    traversal_index: Option<f32>,
    is_traversal_group: bool,
    hidden: bool,
    collection_rows: Option<usize>,
    collection_columns: Option<usize>,
    row_index: Option<usize>,
    column_index: Option<usize>,
    progress: Option<ProgressRangeInfo>,
    error: Option<String>,
    expanded: Option<bool>,
}

impl LayoutEngine {
    /// Emits everything that closes a painted node: focus scope, painter,
    /// indication, layer, clips, scope transform and focus wiring. Both the
    /// scroll and non-scroll paint paths must close a node the same way.
    #[allow(clippy::too_many_arguments)]
    fn close_node(
        &mut self,
        scene: &mut Scene,
        modifier: &Modifier,
        layer_id: Option<u32>,
        scope_transform_pushed: bool,
        push_bounds_clip: bool,
        overflow_clip: bool,
        push_round_clip: bool,
        shape_clip_is_some: bool,
        indication: Option<&dyn IndicationDrawNode>,
        view_id: u64,
        rect: Rect,
        round_clip_px: [Px; 4],
        alpha_accum: f32,
    ) {
        if modifier.focus_group {
            self.focus_group_stack.pop();
        }
        if modifier.paint_order > 0 {
            emit_painter(&modifier.painter, scene, rect, alpha_accum);
        }
        if let Some(indication) = indication {
            indication.draw(scene, rect, round_clip_px, alpha_accum);
        }
        if let Some(id) = layer_id {
            scene.nodes.push(SceneNode::PopTransform);
            scene.nodes.push(SceneNode::EndLayer { layer_id: id });
        }
        if push_bounds_clip {
            scene.nodes.push(SceneNode::PopClip);
        }
        if modifier.clip_rect.is_some() && overflow_clip {
            scene.nodes.push(SceneNode::PopClip);
        }
        if push_round_clip && overflow_clip {
            scene.nodes.push(SceneNode::PopClip);
        }
        if shape_clip_is_some {
            scene.nodes.push(SceneNode::PopClip);
        }
        // A projective scope snapshots the clip stacks, so it closes after
        // the clips it was opened before.
        if scope_transform_pushed {
            scene.nodes.push(SceneNode::PopTransform);
        }
        if let Some(id) = layer_id
            && let Some(shadow) = &modifier.shadow
        {
            scene.nodes.push(SceneNode::CompositeShadow {
                layer_id: id,
                blur_px: shadow.blur_radius.to_px(),
                offset_px: (shadow.offset_x.to_px(), shadow.offset_y.to_px()),
                color: shadow.color,
                shape_px: modifier
                    .shadow_shape
                    .map(|r| r.map(|v| v.to_px()))
                    .unwrap_or([Px::ZERO; 4]),
                spread_px: shadow.spread.to_px(),
                inset: shadow.inset,
            });
        }
        if modifier.transform.is_some() {
            scene.nodes.push(SceneNode::PopTransform);
        }
        set_focus_requester(modifier, view_id);
        if let Some(cb) = &modifier.on_focus_changed {
            self.focus_callbacks.insert(view_id, cb.clone());
        }
    }
}

impl SemExtras {
    fn of(s: &Semantics) -> Self {
        Self {
            heading: s.heading,
            live_region: s.live_region,
            state_description: s.state_description.clone(),
            traversal_index: s.traversal_index,
            is_traversal_group: s.is_traversal_group,
            hidden: s.hidden,
            collection_rows: s.collection_rows,
            collection_columns: s.collection_columns,
            row_index: s.row_index,
            column_index: s.column_index,
            progress: s.progress,
            error: s.error.clone(),
            expanded: s.expanded,
        }
    }

    fn none() -> Self {
        Self {
            heading: false,
            live_region: None,
            state_description: None,
            traversal_index: None,
            is_traversal_group: false,
            hidden: false,
            collection_rows: None,
            collection_columns: None,
            row_index: None,
            column_index: None,
            progress: None,
            error: None,
            expanded: None,
        }
    }

    fn apply(
        &self,
        node: &mut SemNode,
        scrollable: bool,
        can_expand: bool,
        can_collapse: bool,
        can_dismiss: bool,
    ) {
        node.heading = self.heading;
        node.live_region = self.live_region;
        node.state_description = self.state_description.clone();
        node.traversal_index = self.traversal_index;
        node.is_traversal_group = self.is_traversal_group;
        node.hidden = self.hidden;
        node.collection_rows = self.collection_rows;
        node.collection_columns = self.collection_columns;
        node.row_index = self.row_index;
        node.column_index = self.column_index;
        node.progress = self.progress;
        node.error = self.error.clone();
        node.expanded = self.expanded;
        node.scrollable = scrollable;
        node.can_expand = can_expand;
        node.can_collapse = can_collapse;
        node.can_dismiss = can_dismiss;
    }
}

fn resolved_transform(rect: repose_core::Rect, transform: Transform) -> Transform {
    let pivot_x = rect.x + rect.w * transform.origin_x;
    let pivot_y = rect.y + rect.h * transform.origin_y;
    if transform.rotation_x != 0.0 || transform.rotation_y != 0.0 {
        // The 3D rotation lives outside `linear()`, so the pivot must be baked
        // into the projective rows themselves.
        let m = transform.projective_matrix();
        return Transform::from_projective_rows(
            [m[0], m[1], m[0] * pivot_x + m[1] * pivot_y + m[2] - pivot_x],
            [m[3], m[4], m[3] * pivot_x + m[4] * pivot_y + m[5] - pivot_y],
            [m[6], m[7], m[6] * pivot_x + m[7] * pivot_y + m[8]],
        );
    }
    let mut adjusted = transform;
    let linear = transform.linear();
    adjusted.translate_x += pivot_x - (linear[0] * pivot_x + linear[1] * pivot_y);
    adjusted.translate_y += pivot_y - (linear[2] * pivot_x + linear[3] * pivot_y);
    adjusted.origin_x = 0.0;
    adjusted.origin_y = 0.0;
    adjusted
}

fn emit_painter(
    painter: &Option<Rc<dyn Fn(&mut Scene, Rect, f32)>>,
    scene: &mut Scene,
    rect: Rect,
    alpha: f32,
) {
    if let Some(p) = painter {
        p(scene, rect, alpha);
    }
}

#[derive(Clone)]
struct GraphicsScope {
    scope: GraphicsLayerScope,
    transform: Option<Transform>,
}

impl GraphicsScope {
    fn from_modifier(
        modifier: &Modifier,
        rect: repose_core::Rect,
        alpha_accum: f32,
    ) -> (f32, Option<Self>) {
        let Some(factory) = &modifier.graphics_layer_scope else {
            return (alpha_accum, None);
        };
        let scope = factory();
        let alpha = (alpha_accum * scope.alpha).clamp(0.0, 1.0);

        let tf = Transform {
            translate_x: scope.translation_x.to_px().0,
            translate_y: scope.translation_y.to_px().0,
            scale_x: scope.scale_x,
            scale_y: scope.scale_y,
            rotate: scope.rotation_z,
            shear_x: 0.0,
            shear_y: 0.0,
            origin_x: scope.transform_origin_x,
            origin_y: scope.transform_origin_y,
            perspective: [0.0, 0.0, 1.0],
            rotation_x: scope.rotation_x,
            rotation_y: scope.rotation_y,
            camera_distance: scope.camera_distance,
            ..Transform::default()
        };
        let transform = if tf.linear_is_identity()
            && tf.translate_x == 0.0
            && tf.translate_y == 0.0
            && tf.rotate == 0.0
            && scope.rotation_x == 0.0
            && scope.rotation_y == 0.0
            && !tf.has_perspective()
        {
            None
        } else {
            Some(resolved_transform(rect, tf))
        };

        (alpha, Some(Self { scope, transform }))
    }
}
