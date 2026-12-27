#![allow(non_snake_case)]

use repose_core::*;
use repose_tree::{NodeId, TreeNode};
use rustc_hash::FxHashSet;
use taffy::TaffyTree;
use taffy::prelude::*;
use taffy::style::FlexDirection;
use taffy::style::Overflow;

use super::*;

#[derive(Clone, Copy)]
enum AxisAlign {
    Start,
    Center,
    End,
}

fn axis_align_items(a: AxisAlign) -> AlignItems {
    match a {
        AxisAlign::Start => AlignItems::SAFE_START,
        AxisAlign::Center => AlignItems::SAFE_CENTER,
        AxisAlign::End => AlignItems::SAFE_END,
    }
}

fn axis_justify_content(a: AxisAlign) -> JustifyContent {
    match a {
        AxisAlign::Start => JustifyContent::SAFE_START,
        AxisAlign::Center => JustifyContent::SAFE_CENTER,
        AxisAlign::End => JustifyContent::SAFE_END,
    }
}

fn wrap_content_axes(alignment: Alignment) -> (AxisAlign, AxisAlign) {
    let vertical = match alignment {
        Alignment::TopStart | Alignment::TopCenter | Alignment::TopEnd => AxisAlign::Start,
        Alignment::CenterStart | Alignment::Center | Alignment::CenterEnd => AxisAlign::Center,
        Alignment::BottomStart | Alignment::BottomCenter | Alignment::BottomEnd => AxisAlign::End,
    };
    let mut horizontal = match alignment {
        Alignment::TopStart | Alignment::CenterStart | Alignment::BottomStart => AxisAlign::Start,
        Alignment::TopCenter | Alignment::Center | Alignment::BottomCenter => AxisAlign::Center,
        Alignment::TopEnd | Alignment::CenterEnd | Alignment::BottomEnd => AxisAlign::End,
    };
    if locals::text_direction() == locals::TextDirection::Rtl {
        horizontal = match horizontal {
            AxisAlign::Start => AxisAlign::End,
            AxisAlign::End => AxisAlign::Start,
            AxisAlign::Center => AxisAlign::Center,
        };
    }
    (vertical, horizontal)
}

/// Compose `wrapContentSize` alignment expressed for a flex container.
/// `to_flex` is Row-oriented (cross = vertical), so Column swaps the axes.
fn overlay_placement(style: &mut taffy::Style) {
    style.grid_column = taffy::geometry::Line {
        start: GridPlacement::Line(1i16.into()),
        end: GridPlacement::Line(2i16.into()),
    };
    style.grid_row = taffy::geometry::Line {
        start: GridPlacement::Line(1i16.into()),
        end: GridPlacement::Line(2i16.into()),
    };
}

fn wrap_content_alignment(alignment: Alignment, column: bool) -> (AlignItems, JustifyContent) {
    let (vertical, horizontal) = wrap_content_axes(alignment);
    if column {
        (axis_align_items(horizontal), axis_justify_content(vertical))
    } else {
        (axis_align_items(vertical), axis_justify_content(horizontal))
    }
}

fn definite_axis(m: &repose_core::Modifier, vertical: bool) -> bool {
    if vertical {
        m.height.is_some_and(|v| v.0.is_finite())
            || m.fill_max_h.is_some()
            || m.fill_max.is_some()
            || m.size.is_some_and(|s| s.height.is_finite())
            || m.required_size.is_some_and(|s| s.height.0.is_finite())
            || m.min_height.is_some_and(|v| v.0.is_finite())
    } else {
        m.width.is_some_and(|v| v.0.is_finite())
            || m.fill_max_w.is_some()
            || m.fill_max.is_some()
            || m.size.is_some_and(|s| s.width.is_finite())
            || m.required_size.is_some_and(|s| s.width.0.is_finite())
            || m.min_width.is_some_and(|v| v.0.is_finite())
    }
}

/// The inline children of a Text, when they match its inline spans one to one.
/// Such a Text must stay a measurable leaf, so the children are laid out by
/// its parent instead.
fn inline_views(view: &View) -> Option<&[View]> {
    let ViewKind::Text { inline_content, .. } = &view.kind else {
        return None;
    };
    let spans = inline_content.as_ref()?;
    if spans.is_empty() || spans.len() != view.children.len() {
        return None;
    }
    Some(&view.children)
}

pub(crate) fn overlay_box(kind: &ViewKind, m: &repose_core::Modifier, n_children: usize) -> bool {
    matches!(kind, ViewKind::Box) && m.scroll.is_none() && m.grid.is_none() && n_children > 1
}

pub(crate) fn main_axis_vertical(kind: &ViewKind, m: &repose_core::Modifier) -> Option<bool> {
    if let Some(scroll) = &m.scroll {
        return Some(matches!(
            scroll.axis(),
            ScrollAxis::Vertical | ScrollAxis::Both
        ));
    }
    match kind {
        ViewKind::Row => Some(false),
        ViewKind::Column | ViewKind::OverlayHost => Some(true),
        _ => None,
    }
}

impl LayoutEngine {
    fn build_taffy_leaf(
        &self,
        view: &View,
        taffy: &mut taffy::TaffyTree<NodeContext>,
        font_px: &dyn Fn(Sp) -> f32,
        parent_main_vertical: Option<bool>,
    ) -> taffy::NodeId {
        let is_box = overlay_box(&view.kind, &view.modifier, view.children.len());
        let style = self.style_from_kind(
            &view.kind,
            &view.modifier,
            is_box,
            parent_main_vertical,
            font_px,
        );
        let ctx = Self::context_from_kind_or_modifier(&view.kind, &view.modifier);
        match taffy.new_leaf_with_context(style, ctx) {
            Ok(id) => id,
            Err(e) => {
                log::error!("taffy new_leaf failed: {e:?} - returning fallback leaf");
                taffy
                    .new_leaf_with_context(taffy::Style::default(), NodeContext::Container)
                    .unwrap_or_else(|_| panic!("fallback taffy leaf failed: {e:?}"))
            }
        }
    }

    pub(crate) fn build_taffy_subtree(
        &self,
        view: &View,
        taffy: &mut taffy::TaffyTree<NodeContext>,
        font_px: &dyn Fn(Sp) -> f32,
        parent_main_vertical: Option<bool>,
    ) -> taffy::NodeId {
        let is_zstack = matches!(view.kind, ViewKind::ZStack);
        let is_box = overlay_box(&view.kind, &view.modifier, view.children.len());
        let style = self.style_from_kind(
            &view.kind,
            &view.modifier,
            is_box,
            parent_main_vertical,
            font_px,
        );
        let ctx = Self::context_from_kind_or_modifier(&view.kind, &view.modifier);
        let scroll_axis = view.modifier.scroll.as_ref().map(|s| s.axis());

        let child_main_vertical = if view.modifier.size_on_parent_axis {
            parent_main_vertical
        } else {
            main_axis_vertical(&view.kind, &view.modifier)
        };
        let mut child_tids: Vec<taffy::NodeId> = Vec::new();
        if inline_views(view).is_none() {
            for c in &view.children {
                match inline_views(c) {
                    Some(inline) => {
                        child_tids.push(self.build_taffy_leaf(
                            c,
                            taffy,
                            font_px,
                            child_main_vertical,
                        ));
                        for inline_view in inline {
                            child_tids.push(self.build_taffy_subtree(
                                inline_view,
                                taffy,
                                font_px,
                                child_main_vertical,
                            ));
                        }
                    }
                    None => child_tids.push(self.build_taffy_subtree(
                        c,
                        taffy,
                        font_px,
                        child_main_vertical,
                    )),
                }
            }
        }

        let t = if child_tids.is_empty() {
            match taffy.new_leaf_with_context(style, ctx) {
                Ok(id) => id,
                Err(e) => {
                    log::error!("taffy new_leaf failed: {e:?} - returning fallback leaf");
                    taffy
                        .new_leaf_with_context(taffy::Style::default(), NodeContext::Container)
                        .unwrap_or_else(|_| panic!("fallback taffy leaf failed: {e:?}"))
                }
            }
        } else {
            let t = match taffy.new_with_children(style, &child_tids) {
                Ok(id) => id,
                Err(e) => {
                    log::error!("taffy new_with_children failed: {e:?} - falling back to leaf");
                    taffy
                        .new_leaf_with_context(taffy::Style::default(), NodeContext::Container)
                        .unwrap_or_else(|_| panic!("fallback taffy leaf failed: {e:?}"))
                }
            };
            let _ = taffy.set_node_context(t, Some(ctx));
            t
        };

        Self::make_children_absolute_on(
            is_zstack,
            is_box,
            Self::zstack_auto_size(&view.modifier),
            &child_tids,
            taffy,
        );
        if let Some(axis) = scroll_axis {
            Self::apply_scroll_content_styles(
                axis,
                Self::viewport_main_is_definite(&view.modifier, axis),
                &child_tids,
                taffy,
            );
        }
        t
    }

    pub(crate) fn sync_taffy_tree(&mut self, root_id: NodeId, font_px: &dyn Fn(Sp) -> f32) {
        let mut updated_nodes = FxHashSet::default();

        // Removals from root tree (non-scope nodes + scope root markers)
        for &node_id in &self.tree.removed_ids {
            if self.node_to_scope.contains_key(&node_id) {
                continue; // scope tree handles its own removals
            }
            if let Some(taffy_id) = self.taffy_map.remove(&node_id) {
                let _ = self.taffy.remove(taffy_id);
                self.reverse_map.remove(&taffy_id);
            }
            self.text_cache.retain(|(id, _), _| *id != node_id);
            self.intrinsic_cache.remove(&node_id);
            self.wrap_keys.remove(&node_id);
            self.paint_cache.remove(&node_id);
            self.view_ids.remove(&node_id);
        }

        // Updates -> only non-scope and scope-root-marker nodes
        let dirty_nodes: Vec<NodeId> = self.tree.dirty_nodes().iter().copied().collect();
        for node_id in dirty_nodes {
            if self.node_to_scope.contains_key(&node_id)
                && !self.scope_root_map.contains_key(&node_id)
            {
                // Scope-internal, non-root -> handled by sync_scope_trees
                continue;
            }
            if self.scope_root_map.contains_key(&node_id)
                && self
                    .tree
                    .get(node_id)
                    .and_then(|n| n.parent)
                    .map(|p| self.node_to_scope.contains_key(&p))
                    .unwrap_or(false)
            {
                continue;
            }
            self.update_taffy_node(node_id, font_px, &mut updated_nodes);
        }

        // Ensure root
        if !self.taffy_map.contains_key(&root_id) {
            self.update_taffy_node(root_id, font_px, &mut updated_nodes);
        }
    }

    fn taffy_children_for(
        &self,
        node_id: NodeId,
        children: &[NodeId],
        child_taffy_ids: &[taffy::NodeId],
    ) -> Vec<taffy::NodeId> {
        if self.inline_content_children(node_id).is_some() {
            return Vec::new();
        }
        let mut ids = child_taffy_ids.to_vec();
        for &child_id in children {
            if let Some(inline) = self.inline_content_children(child_id) {
                ids.extend(inline);
            }
        }
        ids
    }

    fn inline_content_children(&self, node_id: NodeId) -> Option<Vec<taffy::NodeId>> {
        self.inline_content_children_in(node_id, &self.taffy_map)
    }

    pub(crate) fn inline_content_children_in(
        &self,
        node_id: NodeId,
        taffy_map: &rustc_hash::FxHashMap<NodeId, taffy::NodeId>,
    ) -> Option<Vec<taffy::NodeId>> {
        let node = self.tree.get(node_id)?;
        let ViewKind::Text { inline_content, .. } = &node.kind else {
            return None;
        };
        let spans = inline_content.as_ref()?;
        if spans.is_empty() || spans.len() != node.children.len() {
            return None;
        }
        Some(
            node.children
                .iter()
                .filter_map(|id| taffy_map.get(id).copied())
                .collect(),
        )
    }

    pub(crate) fn update_taffy_node(
        &mut self,
        node_id: NodeId,
        font_px: &dyn Fn(Sp) -> f32,
        updated_nodes: &mut FxHashSet<NodeId>,
    ) -> taffy::NodeId {
        if updated_nodes.contains(&node_id)
            && let Some(&taffy_id) = self.taffy_map.get(&node_id)
        {
            return taffy_id;
        }
        updated_nodes.insert(node_id);

        // Ensure this node has a stable view id
        let _ = self.ensure_view_id(node_id);

        // Scope root -> create leaf marker in root tree (no children in root tree).
        // Only margin + sizing constraints are kept; padding/gap/flex are handled by the scope tree.
        if self.scope_root_map.contains_key(&node_id) {
            if let Some(&t_id) = self.taffy_map.get(&node_id) {
                let (new_style, new_ctx) = {
                    let node = self.tree.get(node_id).unwrap();
                    let mut s = self.style_from_node(node, font_px);
                    s.padding = taffy::geometry::Rect::zero();
                    (s, self.context_from_node(node))
                };
                let style_unchanged = self.taffy.style(t_id).is_ok_and(|cur| *cur == new_style);
                if !style_unchanged {
                    let _ = self.taffy.set_style(t_id, new_style);
                }
                let ctx_unchanged = self
                    .taffy
                    .get_node_context(t_id)
                    .is_some_and(|cur| context_layout_eq(cur, &new_ctx));
                if !ctx_unchanged {
                    let _ = self.taffy.set_node_context(t_id, Some(new_ctx));
                    let _ = self.taffy.mark_dirty(t_id);
                }
                return t_id;
            }
            let (style, ctx) = {
                let node = self.tree.get(node_id).unwrap();
                let mut s = self.style_from_node(node, font_px);
                s.padding = taffy::geometry::Rect::zero();
                (s, self.context_from_node(node))
            };
            let t_id = match self.taffy.new_leaf_with_context(style, ctx) {
                Ok(id) => id,
                Err(e) => {
                    log::error!("taffy new_leaf (scope root) failed: {e:?}");
                    self.taffy
                        .new_leaf_with_context(taffy::Style::default(), NodeContext::Container)
                        .unwrap_or_else(|_| panic!("fallback leaf failed: {e:?}"))
                }
            };
            self.taffy_map.insert(node_id, t_id);
            self.reverse_map.insert(t_id, node_id);
            self.stats.taffy_created += 1;
            return t_id;
        }

        // Non-scope node: standard path
        if let Some(&t_id) = self.taffy_map.get(&node_id) {
            self.apply_updates_to_taffy(node_id, t_id, font_px, updated_nodes);
            return t_id;
        }

        let (
            style,
            ctx,
            children,
            is_zstack,
            is_box,
            scroll_axis,
            viewport_main_is_definite,
            zstack_auto,
        ) = {
            let node = self.tree.get(node_id).expect("Node missing in update");
            let children: Vec<NodeId> = node.children.to_vec();
            let overlay_box = overlay_box(&node.kind, &node.modifier, children.len());
            (
                self.style_from_node(node, font_px),
                self.context_from_node(node),
                children,
                matches!(node.kind, ViewKind::ZStack),
                overlay_box,
                node.modifier.scroll.as_ref().map(|s| s.axis()),
                node.modifier
                    .scroll
                    .as_ref()
                    .map(|s| Self::viewport_main_is_definite(&node.modifier, s.axis()))
                    .unwrap_or(false),
                Self::zstack_auto_size(&node.modifier),
            )
        };

        let child_taffy_ids: Vec<taffy::NodeId> = children
            .iter()
            .map(|&child_id| self.update_taffy_node(child_id, font_px, updated_nodes))
            .collect();
        let taffy_children = self.taffy_children_for(node_id, &children, &child_taffy_ids);

        let t_id = if taffy_children.is_empty() {
            match self.taffy.new_leaf_with_context(style, ctx) {
                Ok(id) => id,
                Err(e) => {
                    log::error!("taffy new_leaf failed: {e:?}");
                    self.taffy
                        .new_leaf_with_context(taffy::Style::default(), NodeContext::Container)
                        .unwrap_or_else(|_| panic!("fallback failed: {e:?}"))
                }
            }
        } else {
            let t = match self.taffy.new_with_children(style, &taffy_children) {
                Ok(id) => id,
                Err(e) => {
                    log::error!("taffy new_with_children failed: {e:?}");
                    self.taffy
                        .new_leaf_with_context(taffy::Style::default(), NodeContext::Container)
                        .unwrap_or_else(|_| panic!("fallback failed: {e:?}"))
                }
            };
            let _ = self.taffy.set_node_context(t, Some(ctx));
            self.make_children_absolute(is_zstack, is_box, zstack_auto, &child_taffy_ids);
            if let Some(axis) = scroll_axis {
                LayoutEngine::apply_scroll_content_styles(
                    axis,
                    viewport_main_is_definite,
                    &child_taffy_ids,
                    &mut self.taffy,
                );
            }
            t
        };

        self.taffy_map.insert(node_id, t_id);
        self.reverse_map.insert(t_id, node_id);
        self.stats.taffy_created += 1;
        t_id
    }

    pub(crate) fn apply_updates_to_taffy(
        &mut self,
        node_id: NodeId,
        taffy_id: taffy::NodeId,
        font_px: &dyn Fn(Sp) -> f32,
        updated_nodes: &mut FxHashSet<NodeId>,
    ) {
        // Ensure this node has a stable view id
        let _ = self.ensure_view_id(node_id);

        let (
            new_style,
            new_ctx,
            children,
            is_zstack,
            is_box,
            scroll_axis,
            viewport_main_is_definite,
            zstack_auto,
        ) = {
            let node = self.tree.get(node_id).unwrap();
            let children: Vec<NodeId> = node.children.to_vec();
            let overlay_box = overlay_box(&node.kind, &node.modifier, children.len());
            (
                self.style_from_node(node, font_px),
                self.context_from_node(node),
                children,
                matches!(node.kind, ViewKind::ZStack),
                overlay_box,
                node.modifier.scroll.as_ref().map(|s| s.axis()),
                node.modifier
                    .scroll
                    .as_ref()
                    .map(|s| Self::viewport_main_is_definite(&node.modifier, s.axis()))
                    .unwrap_or(false),
                Self::zstack_auto_size(&node.modifier),
            )
        };

        let style_unchanged = self
            .taffy
            .style(taffy_id)
            .is_ok_and(|cur| *cur == new_style);
        if !style_unchanged {
            let _ = self.taffy.set_style(taffy_id, new_style);
        }
        let ctx_unchanged = self
            .taffy
            .get_node_context(taffy_id)
            .is_some_and(|cur| context_layout_eq(cur, &new_ctx));
        if !ctx_unchanged {
            let _ = self.taffy.set_node_context(taffy_id, Some(new_ctx));
            let _ = self.taffy.mark_dirty(taffy_id);
        }

        // If this node's parent is a ZStack, style_from_node just reset
        // the placement that the parent's is_zstack block originally
        // applied. Re-apply it here so the child stays in the overlap layer
        // even when only the child is dirty (e.g. during a dialog's
        // fade/scale animation).
        let (parent_is_zstack, parent_is_box, parent_zstack_auto) = {
            let node = self.tree.get(node_id).unwrap();
            match node.parent.and_then(|pid| self.tree.get(pid)) {
                Some(p) if matches!(p.kind, ViewKind::ZStack) => {
                    (true, false, Self::zstack_auto_size(&p.modifier))
                }
                Some(p) if overlay_box(&p.kind, &p.modifier, p.children.len()) => {
                    (false, true, false)
                }
                _ => (false, false, false),
            }
        };
        if parent_is_zstack
            && let Ok(cs) = self.taffy.style(taffy_id)
            && cs.position != Position::Absolute
        {
            let mut new_cs = cs.clone();
            if parent_zstack_auto {
                overlay_placement(&mut new_cs);
            } else {
                new_cs.position = Position::Absolute;
            }
            if *cs != new_cs {
                let _ = self.taffy.set_style(taffy_id, new_cs);
            }
        }
        if parent_is_box
            && let Ok(cs) = self.taffy.style(taffy_id)
            && cs.position != Position::Absolute
        {
            let mut new_cs = cs.clone();
            overlay_placement(&mut new_cs);
            if *cs != new_cs {
                let _ = self.taffy.set_style(taffy_id, new_cs);
            }
        }

        let child_taffy_ids: Vec<taffy::NodeId> = children
            .iter()
            .map(|&child_id| self.update_taffy_node(child_id, font_px, updated_nodes))
            .collect();
        let taffy_children = self.taffy_children_for(node_id, &children, &child_taffy_ids);
        let children_unchanged = self
            .taffy
            .children(taffy_id)
            .is_ok_and(|cur| cur == taffy_children);
        if !children_unchanged {
            let _ = self.taffy.set_children(taffy_id, &taffy_children);
        }

        self.make_children_absolute(is_zstack, is_box, zstack_auto, &child_taffy_ids);
        if let Some(axis) = scroll_axis {
            LayoutEngine::apply_scroll_content_styles(
                axis,
                viewport_main_is_definite,
                &child_taffy_ids,
                &mut self.taffy,
            );
        }

        self.stats.taffy_reused += 1;
    }

    pub(crate) fn zstack_auto_size(m: &repose_core::Modifier) -> bool {
        !Self::vertical_viewport_is_definite(m) || !Self::horizontal_viewport_is_definite(m)
    }

    pub(crate) fn make_children_absolute_on(
        is_zstack: bool,
        is_box: bool,
        zstack_auto: bool,
        child_taffy_ids: &[taffy::NodeId],
        taffy: &mut TaffyTree<NodeContext>,
    ) {
        if !is_zstack && !is_box {
            return;
        }
        for &child_tid in child_taffy_ids {
            if let Ok(cs) = taffy.style(child_tid) {
                let mut new_cs = cs.clone();
                if is_zstack && zstack_auto && new_cs.position != Position::Absolute {
                    overlay_placement(&mut new_cs);
                } else if is_zstack && new_cs.position != Position::Absolute {
                    new_cs.position = Position::Absolute;
                }
                if is_box && new_cs.position != Position::Absolute {
                    overlay_placement(&mut new_cs);
                }
                if *cs != new_cs {
                    let _ = taffy.set_style(child_tid, new_cs);
                }
            }
        }
    }

    pub(crate) fn apply_scroll_content_styles(
        axis: ScrollAxis,
        _viewport_main_is_definite: bool,
        child_taffy_ids: &[taffy::NodeId],
        taffy: &mut TaffyTree<NodeContext>,
    ) {
        let single_content = child_taffy_ids.len() == 1;
        for &child_tid in child_taffy_ids {
            let Ok(cs) = taffy.style(child_tid) else {
                continue;
            };
            let mut new_cs = cs.clone();
            new_cs.flex_shrink = 0.0;
            if single_content {
                match axis {
                    ScrollAxis::Vertical if new_cs.size.width.is_auto() => {
                        new_cs.size.width = percent(1.0_f32);
                    }
                    ScrollAxis::Horizontal if new_cs.size.height.is_auto() => {
                        new_cs.size.height = percent(1.0_f32);
                    }
                    _ => {}
                }
            }
            if new_cs != *cs {
                let _ = taffy.set_style(child_tid, new_cs);
            }
        }
    }

    // A short page's last child may be stretched to fill it.
    fn vertical_viewport_is_definite(m: &repose_core::Modifier) -> bool {
        m.height.is_some()
            || m.fill_max.is_some()
            || m.fill_max_h.is_some()
            || m.size.is_some_and(|s| s.height.is_finite())
            || m.required_size.is_some_and(|s| s.height.0.is_finite())
    }

    fn horizontal_viewport_is_definite(m: &repose_core::Modifier) -> bool {
        m.width.is_some()
            || m.fill_max.is_some()
            || m.fill_max_w.is_some()
            || m.size.is_some_and(|s| s.width.is_finite())
            || m.required_size.is_some_and(|s| s.width.0.is_finite())
    }

    /// Content-sized scrollers keep their last item at its
    /// natural size.
    pub(crate) fn viewport_main_is_definite(m: &repose_core::Modifier, axis: ScrollAxis) -> bool {
        match axis {
            ScrollAxis::Vertical => Self::vertical_viewport_is_definite(m),
            ScrollAxis::Horizontal => Self::horizontal_viewport_is_definite(m),
            // Two-axis scrollers are content sized on both axes; no viewport fill.
            ScrollAxis::Both => false,
        }
    }

    pub(crate) fn make_children_absolute(
        &mut self,
        is_zstack: bool,
        is_box: bool,
        zstack_auto: bool,
        child_taffy_ids: &[taffy::NodeId],
    ) {
        Self::make_children_absolute_on(
            is_zstack,
            is_box,
            zstack_auto,
            child_taffy_ids,
            &mut self.taffy,
        );
    }

    fn inside_scroll_main_axis(&self, node: &TreeNode, vertical: bool) -> bool {
        let mut parent = node.parent;
        while let Some(pid) = parent {
            let Some(p) = self.tree.get(pid) else {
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
            } else if p.children.len() != 1 {
                return false;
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

    fn has_forcing_parent(&self, node: &TreeNode, vertical: bool) -> bool {
        let Some(pid) = node.parent else {
            return false;
        };
        let Some(p) = self.tree.get(pid) else {
            return false;
        };
        if p.children.len() != 1 || p.modifier.scroll.is_some() {
            return false;
        }
        let pm = &p.modifier;
        if vertical {
            if pm.offset_top.is_some() && pm.offset_bottom.is_some() {
                return false;
            }
            !(pm.height.is_some_and(|v| v.0.is_finite())
                || pm.fill_max_h.is_some()
                || pm.fill_max.is_some()
                || pm.size.is_some_and(|s| s.height.is_finite())
                || pm.intrinsic_height.is_some()
                || pm.fit_content_height.is_some()
                || pm
                    .required_size
                    .is_some_and(|s| s.width.0.is_finite() && s.height.0.is_finite()))
        } else {
            if pm.offset_left.is_some() && pm.offset_right.is_some() {
                return false;
            }
            !(pm.width.is_some_and(|v| v.0.is_finite())
                || pm.fill_max_w.is_some()
                || pm.fill_max.is_some()
                || pm.size.is_some_and(|s| s.width.is_finite())
                || pm.intrinsic_width.is_some()
                || pm.fit_content_width.is_some()
                || pm
                    .required_size
                    .is_some_and(|s| s.width.0.is_finite() && s.height.0.is_finite()))
        }
    }

    fn has_forcing_ancestor(&self, node: &TreeNode, vertical: bool) -> bool {
        let mut cur: &TreeNode = node;
        let mut found = false;
        while self.has_forcing_parent(cur, vertical) {
            found = true;
            let Some(pid) = cur.parent else {
                break;
            };
            let Some(p) = self.tree.get(pid) else {
                break;
            };
            cur = p;
        }
        found
    }

    pub(crate) fn style_from_node(
        &self,
        node: &TreeNode,
        font_px: &dyn Fn(Sp) -> f32,
    ) -> taffy::Style {
        let overlay_box = overlay_box(&node.kind, &node.modifier, node.children.len());
        let mut parent = node.parent.and_then(|pid| self.tree.get(pid));
        while let Some(p) = parent.filter(|p| p.modifier.size_on_parent_axis) {
            parent = p.parent.and_then(|pid| self.tree.get(pid));
        }
        let parent_main_vertical = parent.and_then(|p| main_axis_vertical(&p.kind, &p.modifier));
        let mut s = self.style_from_kind(
            &node.kind,
            &node.modifier,
            overlay_box,
            parent_main_vertical,
            font_px,
        );
        if node.modifier.gone {
            s.display = Display::None;
        }
        // Compose measures scroll content with an unbounded main-axis
        // constraint: percentage sizes against the viewport are indefinite
        // there, so content grows and scrolls instead of flex-shrinking to
        // fit the viewport (which squashes fixed-size children).
        let m = &node.modifier;
        if (self.unbounded_height_measure || self.inside_scroll_main_axis(node, true))
            && (m.fill_max_h.is_some() || m.fill_max.is_some())
            && let taffy::style::ExpandedDimension::Percent(f) = s.size.height.expand()
        {
            s.size.height = Dimension::auto();
            if !self.unbounded_height_measure {
                s.min_size.height = percent(f);
            }
        }
        if self.inside_scroll_main_axis(node, false)
            && (m.fill_max_w.is_some() || m.fill_max.is_some())
            && let taffy::style::ExpandedDimension::Percent(f) = s.size.width.expand()
        {
            s.size.width = Dimension::auto();
            s.min_size.width = percent(f);
        }
        // Compose resolves weights against the incoming max constraint: a flex
        // container with weighted children takes the definite main size its
        // parent offers. A shrink-wrapped container instead sizes to the
        // children's flex bases (zero for weighted children), collapsing them.
        if node.modifier.scroll.is_none()
            && node.children.iter().any(|child_id| {
                self.tree.get(*child_id).is_some_and(|child| {
                    child.modifier.weight_value.is_some()
                        || child.modifier.flex_grow.is_some_and(|g| g > 0.0)
                })
            })
        {
            match s.flex_direction {
                FlexDirection::Row | FlexDirection::RowReverse => {
                    if s.size.width.is_auto() {
                        s.size.width = percent(1.0);
                    }
                }
                FlexDirection::Column | FlexDirection::ColumnReverse => {
                    if s.size.height.is_auto() {
                        s.size.height = percent(1.0);
                    }
                }
                _ => {}
            }
        }
        if let Some(parent_id) = node.parent
            && let Some(parent) = self.tree.get(parent_id)
        {
            let in_scroll_main = (matches!(parent.kind, ViewKind::Column)
                && self.inside_scroll_main_axis(node, true))
                || (matches!(parent.kind, ViewKind::Row)
                    && self.inside_scroll_main_axis(node, false));
            if in_scroll_main && s.flex_grow != 0.0 {
                s.flex_grow = 0.0;
                if s.flex_basis == length(0.0_f32) {
                    s.flex_basis = Dimension::auto();
                }
            }
            if parent.modifier.propagate_min
                && !matches!(m.position_type, Some(PositionType::Absolute))
            {
                if definite_axis(&parent.modifier, false) && s.min_size.width.is_auto() {
                    s.min_size.width = percent(1.0_f32);
                }
                if definite_axis(&parent.modifier, true) && s.min_size.height.is_auto() {
                    s.min_size.height = percent(1.0_f32);
                }
            }
        }
        if m.scroll.is_none() {
            if s.size.height.is_auto()
                && !(m.offset_top.is_some() && m.offset_bottom.is_some())
                && let Some(f) = self.content_fill(node, true)
                && !self.has_forcing_parent(node, true)
            {
                s.size.height = percent(f);
            }
            if s.size.width.is_auto()
                && !(m.offset_left.is_some() && m.offset_right.is_some())
                && let Some(f) = self.content_fill(node, false)
                && !self.has_forcing_parent(node, false)
            {
                s.size.width = percent(f);
            }
        }
        if self.has_forcing_ancestor(node, true)
            && matches!(
                s.size.height.expand(),
                taffy::style::ExpandedDimension::Percent(_)
            )
        {
            s.size.height = percent(1.0);
        }
        if self.has_forcing_ancestor(node, false)
            && matches!(
                s.size.width.expand(),
                taffy::style::ExpandedDimension::Percent(_)
            )
        {
            s.size.width = percent(1.0);
        }
        s
    }

    fn content_fill(&self, node: &TreeNode, vertical: bool) -> Option<f32> {
        if let [child] = node.children.as_slice() {
            return self.fill_fraction_below(*child, vertical);
        }
        if !matches!(
            (&node.kind, vertical),
            (ViewKind::Column, false) | (ViewKind::Row, true)
        ) || node.modifier.grid.is_some()
            || node.modifier.flex_wrap.is_some()
        {
            return None;
        }
        node.children
            .iter()
            .any(|&id| {
                let Some(child) = self.tree.get(id) else {
                    return false;
                };
                let m = &child.modifier;
                if m.gone
                    || m.visible == Some(false)
                    || m.match_parent_size
                    || matches!(m.position_type, Some(PositionType::Absolute))
                    || m.scroll.is_some()
                {
                    return false;
                }
                if vertical {
                    m.fill_max_h.or(m.fill_max) == Some(1.0)
                        && !m.size_lock_h
                        && m.max_height.is_none()
                } else {
                    m.fill_max_w.or(m.fill_max) == Some(1.0)
                        && !m.size_lock_w
                        && m.max_width.is_none()
                        && m.max_width_fraction.is_none()
                }
            })
            .then_some(1.0)
    }

    fn fill_fraction_below(&self, mut cur_id: NodeId, vertical: bool) -> Option<f32> {
        loop {
            let cur = self.tree.get(cur_id)?;
            let m = &cur.modifier;
            let required = m
                .required_size
                .is_some_and(|s| s.width.0.is_finite() && s.height.0.is_finite());
            let explicit = if vertical {
                m.height.is_some_and(|v| v.0.is_finite())
                    || m.size.is_some_and(|s| s.height.is_finite())
                    || m.intrinsic_height.is_some()
                    || m.fit_content_height.is_some()
                    || required
            } else {
                m.width.is_some_and(|v| v.0.is_finite())
                    || m.size.is_some_and(|s| s.width.is_finite())
                    || m.intrinsic_width.is_some()
                    || m.fit_content_width.is_some()
                    || required
            };
            if explicit {
                return None;
            }
            if m.scroll.is_some() {
                return None;
            }
            let fill = if vertical {
                m.fill_max_h.or(m.fill_max)
            } else {
                m.fill_max_w.or(m.fill_max)
            };
            if let Some(f) = fill {
                return Some(f.clamp(0.0, 1.0));
            }
            if cur.children.len() != 1 {
                return None;
            }
            cur_id = cur.children[0];
        }
    }

    pub(crate) fn style_from_kind(
        &self,
        kind: &ViewKind,
        m: &repose_core::Modifier,
        overlay_box: bool,
        parent_main_vertical: Option<bool>,
        font_px: &dyn Fn(Sp) -> f32,
    ) -> taffy::Style {
        // Taffy works in px; Modifier speaks Dp. Convert at this boundary.
        let px = |v: Dp| v.to_px().0;
        let mut s = taffy::Style {
            display: Display::Flex,
            // Explicit: taffy's default changed Relative -> Static in 0.15, and a
            // Static parent is no longer a containing block for absolute children
            // nor honors insets. Pin it so the 0.15 upgrade is a version bump
            // rather than a layout behavior cliff.
            position: Position::Relative,
            ..Default::default()
        };
        match kind {
            ViewKind::Row => {
                s.flex_direction = if locals::text_direction() == locals::TextDirection::Rtl {
                    FlexDirection::RowReverse
                } else {
                    FlexDirection::Row
                };
            }
            ViewKind::Column | ViewKind::OverlayHost => {
                s.flex_direction = FlexDirection::Column;
            }
            ViewKind::ZStack => {
                s.display = Display::Grid;
                s.grid_template_columns = vec![GridTemplateComponent::Single(
                    if Self::horizontal_viewport_is_definite(m) {
                        flex(1.0_f32)
                    } else {
                        auto()
                    },
                )];
                s.grid_template_rows = vec![GridTemplateComponent::Single(
                    if Self::vertical_viewport_is_definite(m) {
                        flex(1.0_f32)
                    } else {
                        auto()
                    },
                )];
            }
            ViewKind::Box if overlay_box => {
                s.display = Display::Grid;
                s.grid_template_columns = vec![GridTemplateComponent::Single(flex(1.0_f32))];
                s.grid_template_rows = vec![GridTemplateComponent::Single(flex(1.0_f32))];
            }
            _ => {}
        }
        // Modifier scroll overrides kind-based direction.
        if let Some(ref scroll) = m.scroll {
            match scroll.axis() {
                ScrollAxis::Vertical => s.flex_direction = FlexDirection::Column,
                ScrollAxis::Horizontal => s.flex_direction = FlexDirection::Row,
                ScrollAxis::Both => s.flex_direction = FlexDirection::Column,
            }
            if s.display == Display::Grid {
                s.display = Display::Flex;
            }
        }
        // Reserve at least `min_lines` lines of vertical space. The natural
        // line height is approximated from the font size when none is set.
        if let ViewKind::Text {
            min_lines,
            font_size,
            line_height,
            ..
        } = kind
            && *min_lines > 1
        {
            let line_px = if line_height.0 > 0.0 {
                font_px(*line_height)
            } else {
                font_px(*font_size) * 1.2
            };
            s.min_size.height =
                taffy::style::LengthPercentageAuto::length(line_px * *min_lines as f32);
        }

        let compose_container = matches!(
            kind,
            ViewKind::Row
                | ViewKind::Column
                | ViewKind::Box
                | ViewKind::ZStack
                | ViewKind::OverlayHost
        );
        if compose_container && m.grid.is_none() {
            let rtl = locals::text_direction() == locals::TextDirection::Rtl;
            let horizontal_start = if rtl
                && matches!(
                    kind,
                    ViewKind::Column | ViewKind::Box | ViewKind::ZStack | ViewKind::OverlayHost
                ) {
                AlignItems::SAFE_END
            } else {
                AlignItems::SAFE_START
            };
            s.align_items = horizontal_start;
            if matches!(kind, ViewKind::Box | ViewKind::ZStack) {
                s.justify_items = horizontal_start;
            }
        } else {
            s.align_items = AlignItems::STRETCH;
        }
        if s.display != Display::Grid {
            s.justify_content = match &m.scroll {
                Some(ScrollBinding::Horizontal(binding)) if binding.reversed => {
                    HorizontalAlignment::End.to_justify_content()
                }
                Some(ScrollBinding::Horizontal(_)) => {
                    HorizontalAlignment::Start.to_justify_content()
                }
                _ => JustifyContent::FLEX_START,
            };
        }

        let exact_main_size = match parent_main_vertical {
            Some(true) => m.size_lock_h,
            Some(false) => m.size_lock_w,
            None => false,
        };
        if matches!(kind, ViewKind::Image { .. }) || exact_main_size {
            s.flex_shrink = 0.0;
        } else {
            s.flex_shrink = 1.0;
        }

        if let Some(g) = m.flex_grow {
            s.flex_grow = g.max(0.0);
        }
        if let Some(sh) = m.flex_shrink {
            s.flex_shrink = sh.max(0.0);
        }
        if let Some(b) = m.flex_basis {
            s.flex_basis = length(px(b.max(Dp::ZERO)));
        }
        if m.flex_basis_content {
            s.flex_basis = taffy::Dimension::content();
        }
        if let Some(w) = m.flex_wrap {
            s.flex_wrap = w;
        }
        if let Some(n) = m.flex_line_count {
            s.flex_line_count = n.max(1);
        }
        if let Some(d) = m.flex_dir {
            s.flex_direction = d;
        }
        if let Some(a) = m.align_self {
            s.align_self = Some(a);
        }
        if let Some(j) = m.justify_content {
            s.justify_content = j;
            if s.display == Display::Grid {
                s.justify_items = match j.keyword() {
                    taffy::style::AlignContentKeyword::Center => AlignItems::SAFE_CENTER,
                    taffy::style::AlignContentKeyword::End
                    | taffy::style::AlignContentKeyword::FlexEnd => AlignItems::SAFE_END,
                    taffy::style::AlignContentKeyword::Stretch => AlignItems::STRETCH,
                    _ => AlignItems::SAFE_START,
                };
            }
        }
        if let Some(ai) = m.align_items_container {
            s.align_items = ai;
        }
        if let Some(ac) = m.align_content {
            s.align_content = ac;
        }

        let row_gap_dp = m.row_gap.or(m.gap);
        let column_gap_dp = m.column_gap.or(m.gap);

        if let Some(v) = column_gap_dp {
            s.gap.width = length(px(v.max(Dp::ZERO)));
        }

        if let Some(v) = row_gap_dp {
            s.gap.height = length(px(v.max(Dp::ZERO)));
        }

        if let Some(v) = m.margin_top {
            s.margin.top = length(px(v));
        }
        if let Some(v) = m.margin_left {
            s.margin.left = length(px(v));
        }
        if let Some(v) = m.margin_right {
            s.margin.right = length(px(v));
        }
        if let Some(v) = m.margin_bottom {
            s.margin.bottom = length(px(v));
        }

        if let Some(PositionType::Absolute) = m.position_type {
            s.position = Position::Absolute;
            s.inset = taffy::geometry::Rect {
                left: m.offset_left.map(|v| length(px(v))).unwrap_or_else(auto),
                right: m.offset_right.map(|v| length(px(v))).unwrap_or_else(auto),
                top: m.offset_top.map(|v| length(px(v))).unwrap_or_else(auto),
                bottom: m.offset_bottom.map(|v| length(px(v))).unwrap_or_else(auto),
            };
        }

        if let Some(cfg) = &m.grid {
            s.display = Display::Grid;
            s.grid_template_columns = (0..cfg.columns.max(1))
                .map(|_| GridTemplateComponent::Single(flex(1.0_f32)))
                .collect();
            if column_gap_dp.is_none() {
                s.gap.width = length(px(cfg.column_gap.max(Dp::ZERO)));
            }
            if row_gap_dp.is_none() {
                s.gap.height = length(px(cfg.row_gap.max(Dp::ZERO)));
            }
        }

        if m.scroll.is_some() {
            // Clip on both axes: Taffy content-box / overflow behavior must match the
            // paint clip (PushClip + offset applied in `walk_paint`). Axis-aware child
            // sizing is handled separately via `apply_scroll_content_styles`.
            s.overflow = taffy::geometry::Point {
                x: Overflow::Hidden,
                y: Overflow::Hidden,
            };
        }

        // CSS containment (taffy 0.14): independent formatting context.
        if let Some(c) = m.contain {
            s.contain = c;
        }

        if let Some(pv) = m.padding_values {
            let fin = |v: Dp| {
                if v.0.is_finite() {
                    length(px(v.max(Dp::ZERO)))
                } else {
                    length(0.0_f32)
                }
            };
            s.padding = taffy::geometry::Rect {
                left: fin(pv.left),
                right: fin(pv.right),
                top: fin(pv.top),
                bottom: fin(pv.bottom),
            };
        } else if let Some(p) = m.padding
            && p.0.is_finite()
        {
            let v = length(px(p.max(Dp::ZERO)));
            s.padding = taffy::geometry::Rect {
                left: v,
                right: v,
                top: v,
                bottom: v,
            };
        }

        let mut width_set = false;
        let mut height_set = false;
        if let Some(sz) = m.size {
            if sz.width.0.is_finite()
                && !(m.size_on_parent_axis && parent_main_vertical == Some(true))
            {
                s.size.width = length(px(sz.width.max(Dp::ZERO)));
                width_set = true;
            }
            if sz.height.0.is_finite()
                && !(m.size_on_parent_axis && parent_main_vertical == Some(false))
            {
                s.size.height = length(px(sz.height.max(Dp::ZERO)));
                height_set = true;
            }
        }
        if let Some(w) = m.width
            && w.0.is_finite()
        {
            s.size.width = length(px(w.max(Dp::ZERO)));
            width_set = true;
        }
        if let Some(h) = m.height
            && h.0.is_finite()
        {
            s.size.height = length(px(h.max(Dp::ZERO)));
            height_set = true;
        }

        if !width_set {
            if let Some(mode) = m.intrinsic_width {
                s.size.width = match mode {
                    repose_core::IntrinsicSize::Min => taffy::Dimension::min_content(),
                    repose_core::IntrinsicSize::Max => taffy::Dimension::max_content(),
                };
                width_set = true;
            } else if let Some(limit) = m.fit_content_width {
                s.size.width = taffy::Dimension::fit_content_px(px(limit.max(Dp::ZERO)));
                width_set = true;
            }
        }
        if !height_set {
            if let Some(mode) = m.intrinsic_height {
                s.size.height = match mode {
                    repose_core::IntrinsicSize::Min => taffy::Dimension::min_content(),
                    repose_core::IntrinsicSize::Max => taffy::Dimension::max_content(),
                };
                height_set = true;
            } else if let Some(limit) = m.fit_content_height {
                s.size.height = taffy::Dimension::fit_content_px(px(limit.max(Dp::ZERO)));
                height_set = true;
            }
        }

        if let Some(sz) = m.required_size
            && sz.width.0.is_finite()
            && sz.height.0.is_finite()
        {
            s.size.width = length(px(sz.width.max(Dp::ZERO)));
            s.size.height = length(px(sz.height.max(Dp::ZERO)));
            s.min_size.width = length(px(sz.width.max(Dp::ZERO)));
            s.min_size.height = length(px(sz.height.max(Dp::ZERO)));
            s.max_size.width = length(px(sz.width.max(Dp::ZERO)));
            s.max_size.height = length(px(sz.height.max(Dp::ZERO)));
            width_set = true;
            height_set = true;
        }

        if !width_set && let Some(frac) = m.fill_max_w.or(m.fill_max) {
            s.size.width = percent(frac);
            if s.min_size.width.is_auto() {
                s.min_size.width = length(0.0_f32);
            }
        }
        if !height_set && let Some(frac) = m.fill_max_h.or(m.fill_max) {
            s.size.height = percent(frac);
            if s.min_size.height.is_auto() {
                s.min_size.height = length(0.0_f32);
            }
        }

        if m.outer_pad_w > 0.0 {
            let add = px(Dp(m.outer_pad_w));
            if let taffy::style::ExpandedDimension::Length(v) = s.size.width.expand() {
                s.size.width = length(v + add);
            }
            if m.required_size.is_some() {
                if let taffy::style::ExpandedLengthPercentageAuto::Length(v) =
                    s.min_size.width.expand()
                {
                    s.min_size.width = length(v + add);
                }
                if let taffy::style::ExpandedLengthPercentageAuto::Length(v) =
                    s.max_size.width.expand()
                {
                    s.max_size.width = length(v + add);
                }
            }
        }
        if m.outer_pad_h > 0.0 {
            let add = px(Dp(m.outer_pad_h));
            if let taffy::style::ExpandedDimension::Length(v) = s.size.height.expand() {
                s.size.height = length(v + add);
            }
            if m.required_size.is_some() {
                if let taffy::style::ExpandedLengthPercentageAuto::Length(v) =
                    s.min_size.height.expand()
                {
                    s.min_size.height = length(v + add);
                }
                if let taffy::style::ExpandedLengthPercentageAuto::Length(v) =
                    s.max_size.height.expand()
                {
                    s.max_size.height = length(v + add);
                }
            }
        }

        //NOTE: Don't force min-width: 0 globally. The Auto default (min-content)
        // is correct - it prevents content from shrinking below its natural
        // size, which is essential for scroll containers to overflow properly.

        if m.required_size.is_none() {
            if let Some(v) = m.min_width
                && v.0.is_finite()
            {
                s.min_size.width = length(px(v.max(Dp::ZERO)));
            }
            if let Some(v) = m.min_height
                && v.0.is_finite()
            {
                s.min_size.height = length(px(v.max(Dp::ZERO)));
            }
            if let Some(v) = m.max_width
                && v.0.is_finite()
            {
                s.max_size.width = length(px(v.max(Dp::ZERO)));
            } else if let Some(fraction) = m.max_width_fraction {
                s.max_size.width = percent(fraction);
                if s.min_size.width.is_auto() {
                    s.min_size.width = length(0.0_f32);
                }
            }
            if let Some(v) = m.max_height
                && v.0.is_finite()
            {
                s.max_size.height = length(px(v.max(Dp::ZERO)));
            }
        }

        // Required range (overrides constraints, like required_size but per-axis)
        if let Some(v) = m.required_min_width {
            s.min_size.width = length(px(v.max(Dp::ZERO)));
        }
        if let Some(v) = m.required_max_width {
            s.max_size.width = length(px(v.max(Dp::ZERO)));
        }
        if let Some(v) = m.required_min_height {
            s.min_size.height = length(px(v.max(Dp::ZERO)));
        }
        if let Some(v) = m.required_max_height {
            s.max_size.height = length(px(v.max(Dp::ZERO)));
        }

        // Default min size (only applies when incoming constraint is 0 / unconstrained)
        // This is handled during constraint resolution in compute_layout, but we note
        // the values here. The actual enforcement happens when the parent gives 0 min.
        // For Taffy, we don't apply these unconditionally -> they must be constraint-aware.
        if m.default_min_width.is_some() || m.default_min_height.is_some() {
            // Store flags so the constraint-pass can check them.
            // Taffy style doesn't have a direct "default min" concept, so we defer
            // to the layout engine's constraint override logic.
            // Compose's `defaultMinSize` coerces the default into the incoming
            // range: `min(minWidth, constraints.maxWidth)`.
            let clamp = |value: f32, max: taffy::LengthPercentageAuto| match max.expand() {
                taffy::style::ExpandedLengthPercentageAuto::Length(max) if max.is_finite() => {
                    value.min(max)
                }
                _ => value,
            };
            if let Some(v) = m.default_min_width
                && !width_set
                && (s.min_size.width.is_auto() || s.min_size.width == length(0.0_f32))
            {
                s.min_size.width = length(clamp(px(v.max(Dp::ZERO)), s.max_size.width));
            }
            if let Some(v) = m.default_min_height
                && !height_set
                && (s.min_size.height.is_auto() || s.min_size.height == length(0.0_f32))
            {
                s.min_size.height = length(clamp(px(v.max(Dp::ZERO)), s.max_size.height));
            }
        }
        if let Some(r) = m.aspect_ratio {
            s.aspect_ratio = Some(r.max(0.0));
        }

        if m.grid_col_span.is_some() || m.grid_row_span.is_some() {
            let col_span = m.grid_col_span.unwrap_or(1).max(1);
            let row_span = m.grid_row_span.unwrap_or(1).max(1);
            s.grid_column = taffy::geometry::Line {
                start: GridPlacement::Auto,
                end: GridPlacement::Span(col_span),
            };
            s.grid_row = taffy::geometry::Line {
                start: GridPlacement::Auto,
                end: GridPlacement::Span(row_span),
            };
        }

        if m.visible == Some(false) {
            s.display = Display::None;
        }

        if let Some((alignment, unbounded, axis)) = m.wrap_content {
            // The wrapper takes the child's intrinsic size but never shrinks
            // below the incoming minimum; Taffy supplies the "at least min"
            // half through the resolved style size/min-size, so here we only
            // need to stop the default cross-axis stretch and align the child.
            let column = matches!(
                s.flex_direction,
                FlexDirection::Column | FlexDirection::ColumnReverse
            );
            if s.display == Display::Grid {
                // Grid: align-items is the block axis, justify-items the inline axis.
                let (vertical, horizontal) = wrap_content_axes(alignment);
                if matches!(axis, WrapContentAxis::Both | WrapContentAxis::Height) {
                    s.align_items = axis_align_items(vertical);
                }
                if matches!(axis, WrapContentAxis::Both | WrapContentAxis::Width) {
                    s.justify_items = axis_align_items(horizontal);
                }
            } else {
                let (cross, main) = wrap_content_alignment(alignment, column);
                match axis {
                    WrapContentAxis::Both => {
                        s.align_items = cross;
                        s.justify_content = main;
                    }
                    WrapContentAxis::Width => {
                        if column {
                            s.align_items = cross;
                        } else {
                            s.justify_content = main;
                        }
                    }
                    WrapContentAxis::Height => {
                        if column {
                            s.justify_content = main;
                        } else {
                            s.align_items = cross;
                        }
                    }
                }
            }
            if unbounded {
                match axis {
                    WrapContentAxis::Both => {
                        s.max_size.width = taffy::LengthPercentageAuto::auto();
                        s.max_size.height = taffy::LengthPercentageAuto::auto();
                        s.flex_shrink = 0.0;
                    }
                    WrapContentAxis::Width => {
                        s.max_size.width = taffy::LengthPercentageAuto::auto();
                        if !column {
                            s.flex_shrink = 0.0;
                        }
                    }
                    WrapContentAxis::Height => {
                        s.max_size.height = taffy::LengthPercentageAuto::auto();
                        if column {
                            s.flex_shrink = 0.0;
                        }
                    }
                }
            }
        }

        if m.match_parent_size {
            s.position = Position::Absolute;
            s.inset = taffy::geometry::Rect {
                left: length(0.0_f32),
                right: length(0.0_f32),
                top: length(0.0_f32),
                bottom: length(0.0_f32),
            };
            s.size.width = taffy::Dimension::auto();
            s.size.height = taffy::Dimension::auto();
            s.flex_basis = length(0.0_f32);
            s.flex_shrink = 0.0;
            s.flex_grow = 0.0;
        }

        if let Some((axis, _)) = m.fill_parent_max_size {
            match axis {
                ScrollAxis::Vertical => {
                    s.min_size.height = percent(1.0_f32);
                }
                ScrollAxis::Horizontal => {
                    s.min_size.width = percent(1.0_f32);
                }
                ScrollAxis::Both => {
                    s.min_size.width = percent(1.0_f32);
                    s.min_size.height = percent(1.0_f32);
                }
            }
        }
        s
    }

    pub(crate) fn context_from_node(&self, node: &TreeNode) -> NodeContext {
        Self::context_from_kind_or_modifier(&node.kind, &node.modifier)
    }

    pub(crate) fn context_from_kind_or_modifier(
        kind: &ViewKind,
        m: &repose_core::Modifier,
    ) -> NodeContext {
        if m.scroll.is_some() {
            return NodeContext::ScrollContainer;
        }
        if let Some(ref ti) = m.text_input {
            let (multiline, min_lines, max_lines) = match ti.line_limits {
                Some(repose_core::TextFieldLineLimits::SingleLine) => (false, 1, Some(1)),
                Some(repose_core::TextFieldLineLimits::MultiLine {
                    min_height_in_lines,
                    max_height_in_lines,
                }) => (true, min_height_in_lines, Some(max_height_in_lines)),
                None => (ti.multiline, ti.min_lines, ti.max_lines),
            };
            let style = ti.text_style.clone().unwrap_or_default();
            return NodeContext::TextInput {
                multiline,
                value: ti.value.clone(),
                hint: ti.hint.clone(),
                min_lines,
                max_lines,
                font_sp: style.font_size,
                line_height: style.line_height,
                font_family: style.font_family,
                font_weight: style.font_weight,
                font_style: style.font_style,
                letter_spacing: style.letter_spacing,
                font_variation_settings: style.font_variation_settings.clone(),
            };
        }
        Self::context_from_kind(kind)
    }

    pub(crate) fn context_from_kind(kind: &ViewKind) -> NodeContext {
        match kind {
            ViewKind::Text {
                text,
                font_size,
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
                ..
            } => NodeContext::Text {
                text: text.clone(),
                font_sp: *font_size,
                soft_wrap: *soft_wrap,
                max_lines: *max_lines,
                overflow: *overflow,
                font_family: *font_family,
                font_weight: *font_weight,
                font_style: *font_style,
                letter_spacing: *letter_spacing,
                line_height: *line_height,
                font_variation_settings: font_variation_settings.clone(),
                annotations: annotations.clone(),
                inline_content: inline_content.clone(),
            },
            ViewKind::OverlayHost => NodeContext::Container,
            ViewKind::SubcomposeLayout { .. } => NodeContext::Container,
            ViewKind::Image { handle, fit, .. } => {
                let (w, h) = image_intrinsic_size(*handle).unwrap_or((0, 0));
                NodeContext::Image {
                    w: w as f32,
                    h: h as f32,
                    fit: *fit,
                }
            }
            _ => NodeContext::Container,
        }
    }
}
