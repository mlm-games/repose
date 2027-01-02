#![allow(non_snake_case)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use repose_core::*;
use repose_tree::{LayoutConstraints, NodeId, ViewTree};
use rustc_hash::{FxHashMap, FxHashSet, FxHasher};
use taffy::TaffyTree;
use taffy::prelude::*;

use crate::Interactions;
use crate::ViewExt;
use crate::textfield::TextFieldState;

use super::*;
/// Main-axis budget handed to a scratch engine when measuring a content-sized
/// child. Tall enough that no realistic row is clamped by it.
const MEASURE_VIEWPORT_PX: u32 = 8192;

/// Memoized row heights kept before starting over.
const HEIGHT_MEMO_CAP: usize = 4096;

fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        fallback
    }
}

impl Default for LayoutEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl LayoutEngine {
    pub fn layout_frame(
        &mut self,
        root: &View,
        size_px: (u32, u32),
        textfield_states: &HashMap<u64, Rc<RefCell<TextFieldState>>>,
        interactions: &Interactions,
        focused: Option<u64>,
    ) -> (Scene, Vec<HitRegion>, Vec<SemNode>) {
        repose_text::with_display_scale(locals::density().scale, || {
            self.layout_frame_scaled(root, size_px, textfield_states, interactions, focused)
        })
    }

    fn layout_frame_scaled(
        &mut self,
        root: &View,
        size_px: (u32, u32),
        textfield_states: &HashMap<u64, Rc<RefCell<TextFieldState>>>,
        interactions: &Interactions,
        focused: Option<u64>,
    ) -> (Scene, Vec<HitRegion>, Vec<SemNode>) {
        let start = web_time::Instant::now();
        repose_text::begin_frame();
        self.stats = LayoutStats::default();
        self.graphics_scope_epoch = self.graphics_scope_epoch.wrapping_add(1);
        let mut interactions_hash = interactions
            .hover
            .unwrap_or(0)
            .wrapping_mul(0x9e37_79b9_7f4a_7c15);
        for id in interactions
            .hover_ancestors
            .iter()
            .chain(interactions.pressed.iter())
        {
            interactions_hash ^= id.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        }
        interactions_hash ^= focused.unwrap_or(0).wrapping_mul(0x94d0_49bb_1331_11eb);
        if interactions_hash != self.last_interactions_hash {
            self.last_interactions_hash = interactions_hash;
            self.scene_generation = self.scene_generation.wrapping_add(1);
            self.gen_bumps_interactions += 1;
        }

        // 0a. Reset per-frame state
        self.focus_group_stack.clear();

        // 0b. Check global invalidation
        let locals_stamp = Self::locals_stamp();
        let locals_changed = self.last_locals_stamp != Some(locals_stamp);
        if locals_changed {
            self.layout_valid = false;
            self.paint_cache.clear();
            // The text caches are cleared after their nodes are marked dirty
            // in Taffy (see the size/locals block below); clearing them here
            // would empty that loop.
        }

        let density_scale = locals::effective_density_scale();
        let mut max_w_dp = size_px.0 as f32 / density_scale;
        let mut max_h_dp = size_px.1 as f32 / density_scale;
        if !max_w_dp.is_finite() || max_w_dp < 10.0 {
            max_w_dp = 1280.0;
        }
        if !max_h_dp.is_finite() || max_h_dp < 10.0 {
            max_h_dp = 800.0;
        }
        self.tree
            .set_subcompose_scope(repose_core::SubcomposeScope::new(
                Dp::ZERO,
                Dp(max_w_dp),
                Dp::ZERO,
                Dp(max_h_dp),
            ));
        if self.publish_window_locals {
            let class = locals::calculate_window_size_class(
                (max_w_dp * density_scale) as u32,
                (max_h_dp * density_scale) as u32,
                density_scale,
            );
            if class != locals::window_size_class() {
                locals::set_window_size_class_default(class);
            }
            locals::set_window_container_size(max_w_dp, max_h_dp);
        }
        let t_reconcile = web_time::Instant::now();
        let t_tree_update = web_time::Instant::now();
        let root_node_id = self.tree.update(root);
        self.stats.tree_update_time_ms =
            (web_time::Instant::now() - t_tree_update).as_secs_f32() * 1000.0;
        let generated_viewports = self.produce_layout_content(root_node_id, size_px);
        self.stats.tree = self.tree.stats.clone();
        let has_paint_mutation = !self.tree.paint_dirty_nodes().is_empty();
        let size_changed = self.last_size_px != Some(size_px);
        self.size_changed_this_frame = size_changed;
        if has_paint_mutation || size_changed {
            self.paint_generation = self.paint_generation.wrapping_add(1);
            self.scene_generation = self.scene_generation.wrapping_add(1);
            self.gen_bumps_paint += 1;
        }
        let has_tree_mutation =
            !self.tree.dirty_nodes().is_empty() || !self.tree.removed_ids.is_empty();
        for &node_id in &self.tree.removed_ids {
            self.prev_text_layouts.remove(&node_id);
            if let Some(&vid) = self.view_ids.get(&node_id) {
                self.prev_observed_rects.remove(&vid);
                if let Some(callback) = self.focus_callbacks.remove(&vid)
                    && self.prev_focused == Some(vid)
                {
                    callback(false);
                }
                if let Some(source) = self.focus_interaction_sources.remove(&vid)
                    && source.collect_is_focused()
                {
                    source.to_mutable().emit(Interaction::Unfocus);
                }
            }
        }
        let has_structural_mutation =
            self.tree.structural_change || !self.tree.removed_ids.is_empty();
        if !self.scope_maps_valid {
            self.build_scope_maps();
        } else {
            self.sync_scope_maps_incremental();
        }
        if has_structural_mutation || self.tree.scroll_presence_changed {
            self.update_scroll_node_ids();
        }
        if has_tree_mutation || has_paint_mutation {
            self.deferred_z_cache.clear();
            self.transform_layer_cache.clear();
            self.shared_element_cache.clear();
        }

        // 2. Determine layout need
        let mut need_layout =
            size_changed || !self.layout_valid || has_tree_mutation || locals_changed;

        // Must force a style refresh for all nodes to keep physical sizes in sync with the new scale.
        if locals_changed {
            let all_ids: Vec<NodeId> = self.tree.iter_with_ids().map(|(id, _)| id).collect();
            for id in all_ids {
                self.tree.mark_dirty(id);
            }
            for st in self.scope_trees.values_mut() {
                st.valid = false;
            }
            need_layout = true;
        }

        // NOTE: Needed to ensure that text is always re-measured with the new available width.
        // Locals changes that alter text measurement without changing styles or contexts
        // (font generation, text scale) must dirty text nodes too, or Taffy serves cached sizes.
        if size_changed || locals_changed {
            // Root tree text cache
            for node_id in self.text_cache.node_ids() {
                if let Some(&taffy_id) = self.taffy_map.get(&node_id) {
                    let _ = self.taffy.mark_dirty(taffy_id);
                }
            }
            self.text_cache.clear();
            self.intrinsic_cache.clear();
            self.wrap_keys.clear();
            // Scope tree text caches
            for st in self.scope_trees.values_mut() {
                for node_id in st.text_cache.node_ids() {
                    if let Some(&tid) = st.taffy_map.get(&node_id) {
                        let _ = st.taffy.mark_dirty(tid);
                    }
                }
                st.text_cache.clear();
                st.intrinsic_cache.clear();
                st.wrap_keys.clear();
            }
        }

        if has_tree_mutation {
            let dirty: FxHashSet<NodeId> = self.tree.dirty_nodes().iter().copied().collect();
            self.text_cache.retain_dirty(&dirty);
            for st in self.scope_trees.values_mut() {
                st.text_cache.retain_dirty(&dirty);
                for &nid in &dirty {
                    st.intrinsic_cache.remove(&nid);
                    st.wrap_keys.remove(&nid);
                    if let Some(&tid) = st.taffy_map.get(&nid) {
                        let _ = st.taffy.mark_dirty(tid);
                    }
                }
            }
            for &nid in &dirty {
                self.intrinsic_cache.remove(&nid);
                self.wrap_keys.remove(&nid);
                if let Some(&tid) = self.taffy_map.get(&nid) {
                    let _ = self.taffy.mark_dirty(tid);
                }
                self.paint_cache.remove(&nid);
            }
        }

        self.stats.reconcile_time_ms =
            (web_time::Instant::now() - t_reconcile).as_secs_f32() * 1000.0;
        self.stats.invalidation_time_ms =
            self.stats.reconcile_time_ms - self.stats.tree_update_time_ms;

        // Helpers: Dp/Sp authoring units -> px floats for Taffy.
        // (Sp includes TextScale, like Compose `TextUnit.toPx`.)
        let px = |v: Dp| v.to_px().0;
        let font_px = |s: Sp| s.to_px().0;

        // 3. Sync Taffy
        let t_sync = web_time::Instant::now();
        // 3a. Sync scope-internal TaffyTrees first
        self.sync_scope_trees(&font_px);
        // 3b. Sync root TaffyTree (non-scope nodes + scope root markers)
        self.sync_taffy_tree(root_node_id, &font_px);
        self.stats.taffy_sync_time_ms = (web_time::Instant::now() - t_sync).as_secs_f32() * 1000.0;

        // 4. Compute Layout
        let taffy_root = self.taffy_map.get(&root_node_id).copied();
        if let Some(taffy_root) = taffy_root {
            let layout_clean = !size_changed
                && !locals_changed
                && self.layout_valid
                && !self.taffy.dirty(taffy_root).unwrap_or(true)
                && self.scope_trees.values().all(|st| st.valid);
            if need_layout && !layout_clean {
                if let Ok(mut style) = self.taffy.style(taffy_root).cloned() {
                    style.size.width = length(size_px.0 as f32);
                    style.size.height = length(size_px.1 as f32);
                    if let Err(e) = self.taffy.set_style(taffy_root, style) {
                        log::error!("taffy set_style failed for root: {e:?}");
                    }
                } else {
                    log::error!("taffy root style missing for {:?}", taffy_root);
                }

                let available = taffy::geometry::Size {
                    width: AvailableSpace::Definite(size_px.0 as f32),
                    height: AvailableSpace::Definite(size_px.1 as f32),
                };
                self.definite_size_active = true;

                let t_measure = web_time::Instant::now();
                Self::run_measure_pass(
                    self.definite_size_active,
                    &mut self.taffy,
                    taffy_root,
                    available,
                    &self.tree,
                    &mut self.text_cache,
                    &mut self.intrinsic_cache,
                    &mut self.wrap_keys,
                    &self.reverse_map,
                    &self.scope_root_map,
                    &self.node_to_scope,
                    &mut self.scope_trees,
                    &font_px,
                    &px,
                    &mut self.baseline_map,
                    &self.taffy_map,
                    &mut self.baseline_shifts,
                    &mut self.baseline_pad_map,
                );
                // 4a. Store Taffy-computed sizes for non-scope + scope-root nodes
                for (&node_id, &taffy_id) in &self.taffy_map {
                    if let Ok(layout) = self.taffy.layout(taffy_id) {
                        let dp_w = layout.size.width / density_scale;
                        let dp_h = layout.size.height / density_scale;
                        let rect = repose_core::Rect {
                            x: 0.0,
                            y: 0.0,
                            w: dp_w,
                            h: dp_h,
                        };
                        self.tree
                            .set_layout(node_id, rect, rect, LayoutConstraints::default());
                    }
                }

                self.stats.measure_time_ms =
                    (web_time::Instant::now() - t_measure).as_secs_f32() * 1000.0;

                self.last_locals_stamp = Some(locals_stamp);

                self.layout_valid = true;
                self.last_size_px = Some(size_px);
                self.stats.layout_misses += 1;
                self.scene_generation = self.scene_generation.wrapping_add(1);
                self.gen_bumps_layout += 1;
            } else {
                self.stats.layout_hits += 1;
            }
        }
        for (id, viewport) in generated_viewports {
            let size = self.raw_layout_for_node(id).size;
            if size.width > 0.0
                && size.height > 0.0
                && ((size.width - viewport.x).abs() > 0.5 || (size.height - viewport.y).abs() > 0.5)
            {
                repose_core::request_frame();
                break;
            }
        }
        self.stats.layout_time_ms = (web_time::Instant::now() - start).as_secs_f32() * 1000.0;
        self.stats.scene_generation = self.scene_generation;

        // 4.5. Advance scroll physics (pre-paint, so paint only reads offset)
        self.walk_tick(root_node_id);
        let has_scroll_tick = self.scroll_node_ids.iter().any(|id| {
            self.tree.get(*id).is_some_and(|n| {
                n.modifier
                    .scroll
                    .as_ref()
                    .is_some_and(|scroll| match scroll {
                        ScrollBinding::Vertical(binding) => binding.tick.is_some(),
                        ScrollBinding::Horizontal(binding) => binding.tick.is_some(),
                        ScrollBinding::Both(binding) => binding.tick.is_some(),
                    })
            })
        });
        if has_scroll_tick {
            self.scene_generation = self.scene_generation.wrapping_add(1);
            self.stats.scene_generation = self.scene_generation;
            self.gen_bumps_scroll += 1;
        }
        let external_hash = self.external_paint_hash(root_node_id, textfield_states);
        if external_hash != self.last_external_paint_hash {
            self.last_external_paint_hash = external_hash;
            self.scene_generation = self.scene_generation.wrapping_add(1);
            self.stats.scene_generation = self.scene_generation;
            self.gen_bumps_external += 1;
        }
        self.stats.gen_bumps_paint = self.gen_bumps_paint;
        self.stats.gen_bumps_interactions = self.gen_bumps_interactions;
        self.stats.gen_bumps_scroll = self.gen_bumps_scroll;
        self.stats.gen_bumps_layout = self.gen_bumps_layout;
        self.stats.gen_bumps_external = self.gen_bumps_external;

        // 5. Paint
        let t_paint = web_time::Instant::now();
        self.focus_interaction_sources.clear();
        let (scene, hits, sems) = self.paint(
            root_node_id,
            textfield_states,
            interactions,
            focused,
            &font_px,
        );
        self.stats.paint_time_ms = (web_time::Instant::now() - t_paint).as_secs_f32() * 1000.0;

        // Fire focus change callbacks.
        let focus_changed = self.prev_focused != focused;
        if focus_changed {
            if let Some(old_id) = self.prev_focused {
                if let Some(cb) = self.focus_callbacks.get(&old_id) {
                    (cb)(false);
                }
                if let Some(src) = self.focus_interaction_sources.get(&old_id) {
                    src.to_mutable().emit(Interaction::Unfocus);
                }
            }
            if let Some(new_id) = focused {
                if let Some(cb) = self.focus_callbacks.get(&new_id) {
                    (cb)(true);
                }
                if let Some(src) = self.focus_interaction_sources.get(&new_id) {
                    src.to_mutable().emit(Interaction::Focus);
                }
            }
            self.prev_focused = focused;
        }

        // Compose keeps the focused text field visible: reveal it in every
        // enclosing scroller on focus gain and when the IME inset changes.
        let ime_bottom = repose_core::locals::window_insets().ime_bottom;
        let ime_changed = (ime_bottom - self.prev_ime_bottom).abs() > 1.0;
        self.prev_ime_bottom = ime_bottom;
        if let Some(fid) = focused
            && (focus_changed || ime_changed)
        {
            self.bring_focused_into_view(fid);
        }

        self.tree.clear_dirty();
        (scene, hits, sems)
    }

    fn bring_focused_into_view(&mut self, focused: u64) {
        let Some(&start_id) = self
            .view_ids
            .iter()
            .find(|(_, v)| **v == focused)
            .map(|(k, _)| k)
        else {
            return;
        };
        let Some(start_node) = self.tree.get(start_id) else {
            return;
        };
        // Only text inputs reveal themselves (Compose BasicTextField
        // bringIntoView on the cursor rect); climb to the input node.
        let mut chain: Vec<NodeId> = Vec::new();
        let mut cur = Some(start_node.id);
        let mut input_id = None;
        while let Some(nid) = cur {
            chain.push(nid);
            let Some(node) = self.tree.get(nid) else {
                break;
            };
            if input_id.is_none() && node.modifier.text_input.is_some() {
                input_id = Some(nid);
            }
            cur = node.parent;
        }
        let input_id = match input_id {
            Some(id) => id,
            None => {
                // Focus resolved to an ancestor of the input (e.g. the field
                // root via its FocusRequester): search the focused subtree.
                let mut found = None;
                let mut stack = vec![(start_id, 0usize)];
                while let Some((nid, depth)) = stack.pop() {
                    let Some(node) = self.tree.get(nid) else {
                        continue;
                    };
                    if node.modifier.text_input.is_some() {
                        found = Some(nid);
                        break;
                    }
                    if depth < 8 {
                        stack.extend(node.children.iter().map(|c| (*c, depth + 1)));
                    }
                }
                let Some(found_id) = found else {
                    return;
                };
                chain.clear();
                let mut cur = Some(found_id);
                while let Some(nid) = cur {
                    chain.push(nid);
                    cur = self.tree.get(nid).and_then(|n| n.parent);
                }
                found_id
            }
        };
        let input_pos = chain.iter().position(|id| *id == input_id).unwrap();
        let geom_of = |this: &Self, nid: NodeId| {
            let l = this.layout_for_node(nid);
            (l.location.x, l.location.y, l.size.width, l.size.height)
        };
        let (_, _, input_w, input_h) = geom_of(self, input_id);
        let margin = Dp(16.0).to_px().0;
        let mut adjusted = false;
        // Walk scroller ancestors innermost-first. `rel` is recomputed per
        // scroller from parent-relative rects minus the offsets of any
        // scrollers between the input and that scroller (already adjusted
        // this pass), so nested scrollers compose.
        for depth in input_pos..chain.len() {
            let Some(scroller) = self.tree.get(chain[depth]) else {
                continue;
            };
            let Some(scroll) = scroller.modifier.scroll.clone() else {
                continue;
            };
            let (_, _, vp_w, vp_h) = geom_of(self, chain[depth]);
            let mut rel_x = 0.0f32;
            let mut rel_y = 0.0f32;
            for &nid in &chain[input_pos..depth] {
                let (lx, ly, _, _) = geom_of(self, nid);
                rel_x += lx;
                rel_y += ly;
            }
            if !rel_x.is_finite() || !rel_y.is_finite() {
                continue;
            }
            // Subtract offsets of scrollers strictly between input and this one.
            for &nid in &chain[input_pos + 1..depth] {
                let Some(mid) = self.tree.get(nid) else {
                    continue;
                };
                match &mid.modifier.scroll {
                    Some(ScrollBinding::Vertical(b)) if !b.reversed => {
                        if let Some(get) = &b.get_offset_main {
                            rel_y -= get();
                        }
                    }
                    Some(ScrollBinding::Horizontal(b)) => {
                        if let Some(get) = &b.get_offset_main {
                            rel_x -= self.focus_scroll_x(nid, get(), b.reversed);
                        }
                    }
                    Some(ScrollBinding::Both(b)) => {
                        if let Some(get) = &b.get_offset_xy {
                            let (ox, oy) = get();
                            rel_x -= self.focus_scroll_x(nid, ox, b.reversed_x);
                            if !b.reversed_y {
                                rel_y -= oy;
                            }
                        }
                    }
                    _ => {}
                }
            }
            match scroll {
                ScrollBinding::Vertical(b) => {
                    if b.reversed {
                        continue;
                    }
                    let (Some(get), Some(set)) = (b.get_offset_main, b.set_offset_main) else {
                        continue;
                    };
                    let off = get();
                    let vh = b
                        .get_viewport_main
                        .as_ref()
                        .map(|g| g())
                        .filter(|v| *v > 0.0)
                        .unwrap_or(vp_h);
                    let top = rel_y;
                    let bottom = rel_y + input_h;
                    let new_off = if top < off + margin {
                        top - margin
                    } else if bottom > off + vh - margin {
                        bottom - vh + margin
                    } else {
                        off
                    };
                    if new_off != off {
                        set(new_off);
                        adjusted = true;
                    }
                }
                ScrollBinding::Horizontal(b) => {
                    let (Some(get), Some(set)) = (b.get_offset_main, b.set_offset_main) else {
                        continue;
                    };
                    let off = self.focus_scroll_x(chain[depth], get(), b.reversed);
                    let vw = b
                        .get_viewport_main
                        .as_ref()
                        .map(|g| g())
                        .filter(|v| *v > 0.0)
                        .unwrap_or(vp_w);
                    let left = rel_x;
                    let right = rel_x + input_w;
                    let new_off = if left < off + margin {
                        left - margin
                    } else if right > off + vw - margin {
                        right - vw + margin
                    } else {
                        off
                    };
                    if new_off != off {
                        set(self.focus_scroll_x(chain[depth], new_off, b.reversed));
                        adjusted = true;
                    }
                }
                ScrollBinding::Both(b) => {
                    let (Some(get), Some(set)) = (b.get_offset_xy, b.set_offset_xy) else {
                        continue;
                    };
                    let (mut ox, mut oy) = get();
                    let mut changed = false;
                    let vh = b
                        .get_viewport_height
                        .as_ref()
                        .map(|g| g())
                        .filter(|v| *v > 0.0)
                        .unwrap_or(vp_h);
                    let vw = b
                        .get_viewport_width
                        .as_ref()
                        .map(|g| g())
                        .filter(|v| *v > 0.0)
                        .unwrap_or(vp_w);
                    if !b.reversed_y {
                        let off = oy;
                        let top = rel_y;
                        let bottom = rel_y + input_h;
                        let new_off = if top < off + margin {
                            top - margin
                        } else if bottom > off + vh - margin {
                            bottom - vh + margin
                        } else {
                            off
                        };
                        if new_off != off {
                            oy = new_off;
                            changed = true;
                        }
                    }
                    {
                        let off = self.focus_scroll_x(chain[depth], ox, b.reversed_x);
                        let left = rel_x;
                        let right = rel_x + input_w;
                        let new_off = if left < off + margin {
                            left - margin
                        } else if right > off + vw - margin {
                            right - vw + margin
                        } else {
                            off
                        };
                        if new_off != off {
                            ox = self.focus_scroll_x(chain[depth], new_off, b.reversed_x);
                            changed = true;
                        }
                    }
                    if changed {
                        set(ox, oy);
                        adjusted = true;
                    }
                }
            }
        }
        if adjusted {
            request_frame();
        }
    }

    /// Invoke every `Modifier::layout_content` builder under `root` and install
    /// the views it returns as that node's children, so the normal sync and
    /// measure passes lay them out. A builder may itself emit nodes carrying a
    /// builder, so this runs to a fixed point.
    fn produce_layout_content(
        &mut self,
        root_id: NodeId,
        size_px: (u32, u32),
    ) -> Vec<(NodeId, Vec2)> {
        let mut seen: FxHashSet<NodeId> = FxHashSet::default();
        let mut viewports = Vec::new();
        loop {
            let pending: Vec<_> = self
                .tree
                .layout_content_nodes(root_id)
                .into_iter()
                .filter(|(id, _)| seen.insert(*id))
                .collect();
            if pending.is_empty() {
                break;
            }
            for (id, build) in pending {
                let scope = self.tree.layout_content_scope(id);
                let previous =
                    if self.taffy_map.contains_key(&id) || self.node_to_scope.contains_key(&id) {
                        Some(self.raw_layout_for_node(id).size)
                    } else {
                        None
                    };
                let viewport = Vec2 {
                    x: previous
                        .filter(|size| size.width > 0.0 && size.width.is_finite())
                        .map(|size| {
                            size.width
                                .min(finite_or(scope.max_width.to_px().0, size_px.0 as f32))
                        })
                        .unwrap_or_else(|| finite_or(scope.max_width.to_px().0, size_px.0 as f32)),
                    y: previous
                        .filter(|size| size.height > 0.0 && size.height.is_finite())
                        .map(|size| {
                            size.height
                                .min(finite_or(scope.max_height.to_px().0, size_px.1 as f32))
                        })
                        .unwrap_or_else(|| finite_or(scope.max_height.to_px().0, size_px.1 as f32)),
                };
                let memo = &mut self.height_memo;
                let mut measure = |view: &View, width: f32| {
                    let Some(hash) = repose_tree::hash_measured_subtree(view) else {
                        return Self::measure_height_at_width(view, width);
                    };
                    let key = (hash, width.to_bits(), Self::locals_stamp());
                    if let Some(&height) = memo.get(&key) {
                        return height;
                    }
                    let height = Self::measure_height_at_width(view, width);
                    if memo.len() >= HEIGHT_MEMO_CAP {
                        memo.clear();
                    }
                    memo.insert(key, height);
                    height
                };
                let views = build(viewport, &mut measure);
                self.tree.set_layout_children(id, views);
                viewports.push((id, viewport));
            }
        }
        viewports
    }

    /// Height in physical pixels that `view` occupies when laid out at
    /// `width_px` with an unbounded main axis. This is Compose's child
    /// constraint for a lazy list item: the cross axis is bounded by the
    /// viewport, the main axis is infinite so content-sized rows keep their
    /// natural height.
    fn measure_height_at_width(view: &View, width_px: f32) -> f32 {
        let mut engine = LayoutEngine::new();
        engine.publish_window_locals = false;
        engine.unbounded_height_measure = true;
        engine.suppress_position_callbacks = true;
        let root = crate::Column(Modifier::new().fill_max_width()).child(view.clone());
        let _ = engine.layout_frame(
            &root,
            (width_px.max(1.0) as u32, MEASURE_VIEWPORT_PX),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        engine.root_child_size_px().map_or(0.0, |(_, h)| h)
    }

    fn root_child_size_px(&self) -> Option<(f32, f32)> {
        let root = self.tree.root()?;
        let child = *self.tree.children(root)?.first()?;
        let &tid = self.taffy_map.get(&child)?;
        let layout = self.taffy.layout(tid).ok()?;
        Some((layout.size.width, layout.size.height))
    }

    pub fn intrinsic_size(&mut self, view: &View, mode: IntrinsicSizeMode) -> (f32, f32) {
        let px_closure = |v: Dp| v.to_px().0;
        let font_px_closure = |s: Sp| s.to_px().0;

        let mut temp_taffy = taffy::TaffyTree::new();
        let root_tid = self.build_taffy_subtree(view, &mut temp_taffy, &font_px_closure, None);

        let avail = match mode {
            IntrinsicSizeMode::MinContent => taffy::geometry::Size {
                width: taffy::style::AvailableSpace::MinContent,
                height: taffy::style::AvailableSpace::MinContent,
            },
            IntrinsicSizeMode::MaxContent => taffy::geometry::Size {
                width: taffy::style::AvailableSpace::MaxContent,
                height: taffy::style::AvailableSpace::MaxContent,
            },
        };

        let mut text_cache = NodeTextCache::default();
        let mut intrinsic_cache: FxHashMap<NodeId, IntrinsicTextSize> = FxHashMap::default();
        let mut wrap_keys: FxHashMap<NodeId, u32> = FxHashMap::default();
        let reverse_map: FxHashMap<taffy::NodeId, NodeId> = FxHashMap::default();
        let mut baseline_map: FxHashMap<NodeId, TextBaselines> = FxHashMap::default();
        // Intrinsic queries don't consume shifts; the growth loop needs maps
        // matching `temp_taffy`, so pass throwaways (no-ops, as today).
        let empty_map: FxHashMap<NodeId, taffy::NodeId> = FxHashMap::default();
        let mut dropped_shifts: FxHashMap<NodeId, f32> = FxHashMap::default();
        let mut dropped_pads: FxHashMap<NodeId, f32> = FxHashMap::default();

        Self::run_measure_pass(
            false,
            &mut temp_taffy,
            root_tid,
            avail,
            &self.tree,
            &mut text_cache,
            &mut intrinsic_cache,
            &mut wrap_keys,
            &reverse_map,
            &self.scope_root_map,
            &self.node_to_scope,
            &mut self.scope_trees,
            &font_px_closure,
            &px_closure,
            &mut baseline_map,
            &empty_map,
            &mut dropped_shifts,
            &mut dropped_pads,
        );

        let layout = temp_taffy.layout(root_tid).ok();
        match layout {
            Some(l) => (l.size.width, l.size.height),
            None => (0.0, 0.0),
        }
    }

    fn update_scroll_node_ids(&mut self) {
        self.scroll_node_ids.retain(|&id| {
            self.tree
                .get(id)
                .is_some_and(|node| node.modifier.scroll.is_some())
        });
        let mut candidates = self.tree.created_ids.clone();
        candidates.extend_from_slice(&self.tree.scroll_changed_ids);
        for id in candidates {
            let Some(node) = self.tree.get(id) else {
                continue;
            };
            if node.modifier.scroll.is_none() || self.scroll_node_ids.contains(&id) {
                continue;
            }
            let depth = node.depth;
            let pos = self
                .scroll_node_ids
                .partition_point(|&other| self.tree.get(other).is_some_and(|n| n.depth <= depth));
            self.scroll_node_ids.insert(pos, id);
        }
    }

    pub fn new() -> Self {
        let mut taffy = TaffyTree::new();
        taffy.disable_rounding();
        Self {
            tree: ViewTree::new(),
            taffy,
            taffy_map: FxHashMap::default(),
            reverse_map: FxHashMap::default(),
            scope_trees: HashMap::new(),
            scope_root_map: FxHashMap::default(),
            node_to_scope: FxHashMap::default(),
            scope_root_ids: FxHashMap::default(),
            removed_scope_entries: FxHashMap::default(),
            scope_maps_valid: false,
            publish_window_locals: true,
            scroll_node_ids: Vec::new(),
            deferred_z_cache: FxHashMap::default(),
            transform_layer_cache: FxHashMap::default(),
            shared_element_cache: FxHashMap::default(),
            shared_element_bundles: Vec::new(),
            shared_element_depth: 0,
            text_cache: NodeTextCache::default(),
            intrinsic_cache: FxHashMap::default(),
            wrap_keys: FxHashMap::default(),
            baseline_map: FxHashMap::default(),
            baseline_shifts: FxHashMap::default(),
            baseline_pad_map: FxHashMap::default(),
            unbounded_height_measure: false,
            suppress_position_callbacks: false,
            definite_size_active: false,
            last_size_px: None,
            layout_valid: false,
            paint_cache: FxHashMap::default(),
            stats: LayoutStats::default(),
            last_locals_stamp: None,
            view_ids: FxHashMap::default(),
            next_view_id: 1,
            layer_id_counter: 0,
            paint_generation: 0,
            size_changed_this_frame: false,
            scene_generation: 0,
            gen_bumps_paint: 0,
            gen_bumps_interactions: 0,
            gen_bumps_scroll: 0,
            gen_bumps_layout: 0,
            gen_bumps_external: 0,
            last_interactions_hash: 0,
            last_external_paint_hash: 0,
            frame_theme_fingerprint: 0,
            height_memo: FxHashMap::default(),
            graphics_scope_epoch: 0,
            prev_focused: None,
            prev_ime_bottom: 0.0,
            focus_callbacks: FxHashMap::default(),
            focus_interaction_sources: FxHashMap::default(),
            prev_observed_rects: FxHashMap::default(),
            prev_text_layouts: FxHashMap::default(),
            focus_group_stack: Vec::new(),
        }
    }

    pub(crate) fn scroll_x(offset: f32, content: f32, viewport: f32, reverse_layout: bool) -> f32 {
        if ScrollAxis::Horizontal.is_reversed(reverse_layout) {
            (content - viewport).max(0.0) - offset
        } else {
            offset
        }
    }

    fn focus_scroll_x(&self, node_id: NodeId, offset: f32, reverse_layout: bool) -> f32 {
        let layout = self.layout_for_node(node_id);
        Self::scroll_x(
            offset,
            layout.scrollable_overflow_rect.right(),
            layout.size.width,
            reverse_layout,
        )
    }

    pub(crate) fn layout_for_node(&self, node_id: NodeId) -> taffy::prelude::Layout {
        let mut l = self.raw_layout_for_node(node_id);
        // RowScope baseline-alignment shifts (no-op when absent).
        if let Some(s) = self.baseline_shift_for(node_id) {
            l.location.y += s;
        }
        // Compose-style post-layout offsets. Only the returned copy is moved so
        // the parent's Taffy measurement stays untouched. The paint walk uses
        // this same layout, so geometry, children and hit regions shift together.
        if let Some(node) = self.tree.get(node_id) {
            let m = &node.modifier;
            if let Some((x, y)) = m.layout_offset {
                let x_px = x.to_px().0;
                l.location.x += if locals::text_direction() == locals::TextDirection::Rtl {
                    -x_px
                } else {
                    x_px
                };
                l.location.y += y.to_px().0;
            }
            if let Some((x, y)) = m.absolute_layout_offset {
                l.location.x += x.to_px().0;
                l.location.y += y.to_px().0;
            }
            if let Some(fraction) = m.size_fraction_offset {
                l.location.x += (fraction.x * l.size.width).round();
                l.location.y += (fraction.y * l.size.height).round();
            }
            if let Some(p) = m.padding_from_baseline
                && m.baseline_align.is_none()
            {
                l.location.y += self
                    .baseline_pad_for(node_id)
                    .unwrap_or_else(|| p.to_px().0);
            }
        }
        l
    }

    /// Baseline shift for `node_id`, mirroring `raw_layout_for_node`'s
    /// tree resolution so shifts come from the tree that laid the node out.
    fn baseline_shift_for(&self, node_id: NodeId) -> Option<f32> {
        if self.scope_root_map.contains_key(&node_id)
            && let Some(&s) = self.baseline_shifts.get(&node_id)
        {
            return Some(s);
        }
        if let Some(parent_id) = self.tree.get(node_id).and_then(|n| n.parent)
            && let Some(outer_key) = self.node_to_scope.get(&parent_id)
            && let Some(st) = self.scope_trees.get(outer_key)
            && let Some(&s) = st.baseline_shifts.get(&node_id)
        {
            return Some(s);
        }
        if let Some(key) = self.node_to_scope.get(&node_id)
            && let Some(st) = self.scope_trees.get(key)
            && let Some(&s) = st.baseline_shifts.get(&node_id)
        {
            return Some(s);
        }
        self.baseline_shifts.get(&node_id).copied()
    }

    fn baseline_pad_for(&self, node_id: NodeId) -> Option<f32> {
        if self.scope_root_map.contains_key(&node_id)
            && let Some(&s) = self.baseline_pad_map.get(&node_id)
        {
            return Some(s);
        }
        if let Some(parent_id) = self.tree.get(node_id).and_then(|n| n.parent)
            && let Some(outer_key) = self.node_to_scope.get(&parent_id)
            && let Some(st) = self.scope_trees.get(outer_key)
            && let Some(&s) = st.baseline_pad_map.get(&node_id)
        {
            return Some(s);
        }
        if let Some(key) = self.node_to_scope.get(&node_id)
            && let Some(st) = self.scope_trees.get(key)
            && let Some(&s) = st.baseline_pad_map.get(&node_id)
        {
            return Some(s);
        }
        self.baseline_pad_map.get(&node_id).copied()
    }

    fn raw_layout_for_node(&self, node_id: NodeId) -> taffy::prelude::Layout {
        fn fallback() -> taffy::prelude::Layout {
            log::error!("layout_for_node: missing taffy layout, returning zero rect");
            taffy::prelude::Layout {
                size: taffy::geometry::Size {
                    width: 0.0,
                    height: 0.0,
                },
                location: taffy::geometry::Point { x: 0.0, y: 0.0 },
                ..Default::default()
            }
        }
        if self.scope_root_map.contains_key(&node_id) {
            if let Some(&tid) = self.taffy_map.get(&node_id) {
                if let Ok(l) = self.taffy.layout(tid) {
                    return *l;
                }
                log::error!(
                    "layout_for_node: taffy layout missing for scope root {:?}",
                    node_id
                );
                return fallback();
            }
            if let Some(parent_id) = self.tree.get(node_id).and_then(|n| n.parent)
                && let Some(outer_key) = self.node_to_scope.get(&parent_id)
                && let Some(st) = self.scope_trees.get(outer_key)
                && let Some(&tid) = st.taffy_map.get(&node_id)
                && let Ok(l) = st.taffy.layout(tid)
            {
                return *l;
            }
            if let Some(key) = self.node_to_scope.get(&node_id)
                && let Some(st) = self.scope_trees.get(key)
                && let Some(&tid) = st.taffy_map.get(&node_id)
                && let Ok(l) = st.taffy.layout(tid)
            {
                return *l;
            }
            return fallback();
        }
        if let Some(key) = self.node_to_scope.get(&node_id)
            && let Some(st) = self.scope_trees.get(key)
        {
            if let Some(&tid) = st.taffy_map.get(&node_id) {
                if let Ok(l) = st.taffy.layout(tid) {
                    return *l;
                }
                log::error!(
                    "layout_for_node: scope taffy layout missing for {:?}",
                    node_id
                );
                return fallback();
            }
            log::error!("layout_for_node: scope taffy_map missing for {:?}", node_id);
            return fallback();
        }
        if let Some(&tid) = self.taffy_map.get(&node_id) {
            if let Ok(l) = self.taffy.layout(tid) {
                return *l;
            }
            log::error!("layout_for_node: taffy layout missing for {:?}", node_id);
        } else {
            log::error!("layout_for_node: taffy_map missing for {:?}", node_id);
        }
        fallback()
    }

    pub(crate) fn ensure_view_id(&mut self, node_id: NodeId) -> u64 {
        if let Some(&id) = self.view_ids.get(&node_id) {
            return id;
        }
        let id = self.next_view_id;
        self.next_view_id += 1;
        self.view_ids.insert(node_id, id);
        id
    }

    /// Debug dump of the taffy subtree rooted at `node_id` (styles +
    /// computed layout), for the devtools inspector. Empty string when the
    /// node has no taffy node. Backed by taffy's `write_tree`.
    pub fn debug_taffy_subtree(&self, node_id: NodeId) -> String {
        let trees: Vec<(&taffy::TaffyTree<NodeContext>, taffy::NodeId)> = if let Some(key) =
            self.node_to_scope.get(&node_id)
            && let Some(st) = self.scope_trees.get(key)
            && let Some(&tid) = st.taffy_map.get(&node_id)
        {
            vec![(&st.taffy, tid)]
        } else if let Some(&tid) = self.taffy_map.get(&node_id) {
            vec![(&self.taffy, tid)]
        } else {
            Vec::new()
        };
        let mut out = String::new();
        for (tree, tid) in trees {
            let mut buf = Vec::new();
            if taffy::util::write_tree(&mut buf, tree, tid).is_ok() {
                out.push_str(&String::from_utf8_lossy(&buf));
            }
        }
        out
    }

    /// One-line grid summary (track counts, line positions, resolved
    /// templates) for a grid container, for the devtools inspector.
    /// `None` when the node is not a grid container with detailed info.
    /// Requires taffy's `detailed_layout_info` feature (default-on).
    pub fn debug_grid_summary(&self, node_id: NodeId) -> Option<String> {
        let tid = if let Some(key) = self.node_to_scope.get(&node_id)
            && let Some(st) = self.scope_trees.get(key)
            && let Some(&tid) = st.taffy_map.get(&node_id)
        {
            return Self::grid_summary_for(&st.taffy, tid);
        } else {
            self.taffy_map.get(&node_id).copied()?
        };
        Self::grid_summary_for(&self.taffy, tid)
    }

    fn grid_summary_for(
        tree: &taffy::TaffyTree<NodeContext>,
        tid: taffy::NodeId,
    ) -> Option<String> {
        let taffy::tree::DetailedLayoutInfo::Grid(grid) = tree.detailed_layout_info(tid) else {
            return None;
        };
        Some(format!(
            "grid rows=({} explicit of {} tracks) cols=({} explicit of {} tracks) rows=[{}] cols=[{}] items={}",
            grid.rows.explicit_tracks,
            grid.rows.explicit_tracks
                + grid.rows.negative_implicit_tracks
                + grid.rows.positive_implicit_tracks,
            grid.columns.explicit_tracks,
            grid.columns.explicit_tracks
                + grid.columns.negative_implicit_tracks
                + grid.columns.positive_implicit_tracks,
            grid.grid_template_rows(1.0),
            grid.grid_template_columns(1.0),
            grid.items.len(),
        ))
    }

    pub(crate) fn locals_stamp() -> u64 {
        let mut h = FxHasher::default();

        // These affect layout measurement and/or flex direction decisions.
        locals::density().scale.to_bits().hash(&mut h);
        locals::ui_scale().0.to_bits().hash(&mut h);
        locals::text_scale().0.to_bits().hash(&mut h);

        let dir_u8 = match locals::text_direction() {
            locals::TextDirection::Ltr => 0u8,
            locals::TextDirection::Rtl => 1u8,
        };
        dir_u8.hash(&mut h);
        // For font fallback generation (ex: emoji loaded dynamically)
        repose_text::font_generation().hash(&mut h);

        h.finish()
    }
}
