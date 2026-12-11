#![allow(non_snake_case)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use repose_core::*;
use repose_ui::TextStyle;
use repose_ui::*;

pub type PanelId = u64;

#[derive(Clone)]
pub struct DockPanel {
    pub id: PanelId,
    pub title: String,
    /// Material Symbol codepoint rendered in the tab strip instead of the
    /// text title (icon + tooltip model; `title` stays the tooltip +
    /// palette label).
    pub icon: Option<char>,
    pub content: Rc<dyn Fn() -> View>,
}

#[derive(Clone, Default)]
pub struct DockCallbacks {
    /// Optional popout handler. If provided, the docking system will call it
    /// when a panel is dropped on the "float" target or when user taps popout.
    pub on_popout: Option<Rc<dyn Fn(PanelId)>>,

    /// Optional close handler (tab close button).
    pub on_close: Option<Rc<dyn Fn(PanelId)>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitDir {
    Horizontal, // left/right
    Vertical,   // top/bottom
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropZone {
    Center,
    Left,
    Right,
    Top,
    Bottom,
    Float,
}

/// Persistent docking state.
/// Store this in `remember_state_with_key(...)` or `SavedState` etc.
#[derive(Clone)]
pub struct DockState {
    pub root: DockNode,
    next_id: u64,
}

#[derive(Clone)]
pub struct DockNode {
    pub id: u64,
    pub kind: DockKind,
}

#[derive(Clone)]
pub enum DockKind {
    Empty,
    Tabs {
        tabs: Vec<PanelId>,
        active: Option<PanelId>,
    },
    Split {
        dir: SplitDir,
        ratio: f32, // 0..1
        a: Box<DockNode>,
        b: Box<DockNode>,
    },
}

impl DockState {
    pub fn new_with_tabs(tabs: Vec<PanelId>) -> Self {
        let mut st = Self {
            root: DockNode {
                id: 1,
                kind: DockKind::Empty,
            },
            next_id: 2,
        };
        st.root.kind = DockKind::Tabs { tabs, active: None };
        st.normalize();
        st
    }

    /// Create a DockState from a pre-built root node.
    /// The `max_node_id` should be higher than any node ID used in the tree.
    pub fn from_root(root: DockNode, max_node_id: u64) -> Self {
        let mut st = Self {
            root,
            next_id: max_node_id + 1,
        };
        st.normalize();
        st
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn normalize(&mut self) {
        normalize_node(&mut self.root);
    }

    /// Remove panel without normalizing - for use in compound operations
    pub fn remove_panel_no_normalize(&mut self, pid: PanelId) -> bool {
        remove_panel_in_node(&mut self.root, pid)
    }

    pub fn remove_panel(&mut self, pid: PanelId) -> bool {
        let removed = remove_panel_in_node(&mut self.root, pid);
        if removed {
            normalize_node(&mut self.root);
        }
        removed
    }

    pub fn set_active(&mut self, tabs_node_id: u64, pid: PanelId) -> bool {
        if let Some(n) = find_node_mut(&mut self.root, tabs_node_id)
            && let DockKind::Tabs { tabs, active } = &mut n.kind
            && tabs.contains(&pid)
        {
            if *active == Some(pid) {
                return false;
            }
            *active = Some(pid);
            return true;
        }
        false
    }

    pub fn set_split_ratio(&mut self, split_node_id: u64, ratio: f32) -> bool {
        let ratio = ratio.clamp(0.05, 0.95);
        if let Some(n) = find_node_mut(&mut self.root, split_node_id)
            && let DockKind::Split { ratio: current, .. } = &mut n.kind
        {
            if (*current - ratio).abs() <= f32::EPSILON {
                return false;
            }
            *current = ratio;
            return true;
        }
        false
    }

    pub fn dock_panel(&mut self, target_node_id: u64, zone: DropZone, pid: PanelId) -> bool {
        let prev = find_panel_home(&self.root, pid);
        let was_present = prev.is_some();
        self.remove_panel_no_normalize(pid);

        let result = match zone {
            DropZone::Center => self.insert_as_tab(target_node_id, pid),
            DropZone::Left | DropZone::Right | DropZone::Top | DropZone::Bottom => {
                self.insert_as_split(target_node_id, zone, pid)
            }
            DropZone::Float => false,
        };

        if !result {
            if was_present {
                self.restore_panel(pid, prev);
            } else {
                self.remove_panel_no_normalize(pid);
            }
        }
        self.normalize();
        result
    }

    /// Re-insert a panel that a rejected drop removed. Prefers its previous
    /// home; falls back to the root / first available tabs node.
    fn restore_panel(&mut self, pid: PanelId, prev: Option<(u64, usize)>) {
        if let Some((home_id, idx)) = prev
            && let Some(n) = find_node_mut(&mut self.root, home_id)
            && let DockKind::Tabs { tabs, active } = &mut n.kind
        {
            let at = idx.min(tabs.len());
            if !tabs.contains(&pid) {
                tabs.insert(at, pid);
            }
            if active.is_none() {
                *active = Some(pid);
            }
            return;
        }
        if let DockKind::Tabs { tabs, active } = &mut self.root.kind {
            if !tabs.contains(&pid) {
                tabs.push(pid);
            }
            if active.is_none() {
                *active = Some(pid);
            }
            return;
        }
        if insert_into_first_tabs(&mut self.root, pid) {
            return;
        }
        self.root.kind = DockKind::Tabs {
            tabs: vec![pid],
            active: Some(pid),
        };
    }

    fn insert_as_tab(&mut self, target_node_id: u64, pid: PanelId) -> bool {
        let Some(n) = find_node_mut(&mut self.root, target_node_id) else {
            return false;
        };

        match &mut n.kind {
            DockKind::Tabs { tabs, active } => {
                if !tabs.contains(&pid) {
                    tabs.push(pid);
                }
                *active = Some(pid);
                self.normalize();
                true
            }
            DockKind::Empty => {
                n.kind = DockKind::Tabs {
                    tabs: vec![pid],
                    active: Some(pid),
                };
                self.normalize();
                true
            }
            DockKind::Split { .. } => false,
        }
    }

    fn insert_as_split(&mut self, target_node_id: u64, zone: DropZone, pid: PanelId) -> bool {
        if find_node(&self.root, target_node_id).is_none() {
            return false;
        }

        let new_tabs_id = self.alloc_id();
        let new_split_id = self.alloc_id();

        let Some(n) = find_node_mut(&mut self.root, target_node_id) else {
            return false;
        };

        let old_kind = std::mem::replace(&mut n.kind, DockKind::Empty);

        let dir = match zone {
            DropZone::Left | DropZone::Right => SplitDir::Horizontal,
            DropZone::Top | DropZone::Bottom => SplitDir::Vertical,
            _ => SplitDir::Horizontal,
        };

        let new_tabs = DockNode {
            id: new_tabs_id,
            kind: DockKind::Tabs {
                tabs: vec![pid],
                active: Some(pid),
            },
        };

        // Old content KEEPS the original target_node_id
        let old_node = DockNode {
            id: target_node_id,
            kind: old_kind,
        };

        let (a, b) = match zone {
            DropZone::Left | DropZone::Top => (Box::new(new_tabs), Box::new(old_node)),
            DropZone::Right | DropZone::Bottom => (Box::new(old_node), Box::new(new_tabs)),
            _ => (Box::new(old_node), Box::new(new_tabs)),
        };

        // The node at this position becomes a split with a NEW ID
        n.id = new_split_id;
        n.kind = DockKind::Split {
            dir,
            ratio: 0.5,
            a,
            b,
        };

        self.normalize();
        true
    }
}

#[derive(Clone, Debug)]
pub struct DockTabPayload {
    pub panel_id: PanelId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct HoverHint {
    node_id: u64,
    zone: DropZone,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct SplitDrag {
    node_id: u64,
}

/// Ephemeral, reusable dock behavior handle. Created by [`remember_dock_handle`]
/// and passed to the [`DockModifierExt`] helpers so custom chrome can reuse the
/// exact same docking behavior.
#[derive(Clone)]
pub struct DockHandle {
    pub(crate) state: Rc<RefCell<DockState>>,
    pub(crate) callbacks: DockCallbacks,
    pub(crate) hover_sig: Signal<Option<HoverHint>>,
    pub(crate) tab_hover: Signal<Option<PanelId>>,
    pub(crate) drag_active: Signal<bool>,
}

/// Create a [`DockHandle`] bound to a dock state and callbacks. Remember this in
/// your widget so it survives recompositions.
pub fn remember_dock_handle(
    key: impl Into<String>,
    state: Rc<RefCell<DockState>>,
    callbacks: DockCallbacks,
) -> DockHandle {
    let key = key.into();

    let hover_sig = remember_with_key(format!("dock:hover:{key}"), || signal(None::<HoverHint>));
    let tab_hover = remember_with_key(format!("dock:tab_hover:{key}"), || signal(None::<PanelId>));
    let drag_active = remember_with_key(format!("dock:drag_active:{key}"), || signal(false));

    DockHandle {
        state,
        callbacks,
        hover_sig: (*hover_sig).clone(),
        tab_hover: (*tab_hover).clone(),
        drag_active: (*drag_active).clone(),
    }
}

/// Modular dock behavior modifiers. Lets custom chrome reuse docking behavior:
///
/// ```ignore
/// use repose_docking::{DockModifierExt, DockHandle};
/// Row(Modifier::new().dock_tab_source(&dock, panel_id)).child(...)
/// ```
pub trait DockModifierExt: Sized {
    /// Make this node a draggable dock-tab source.
    fn dock_tab_source(self, dock: &DockHandle, panel_id: PanelId) -> Modifier;

    /// Make a tab strip accept dropped tabs for reorder/insert.
    fn dock_tab_strip_drop_target(
        self,
        dock: &DockHandle,
        node_id: u64,
        tabbar_rect: Rc<RefCell<Rect>>,
    ) -> Modifier;

    /// Make this node one specific dock drop zone.
    fn dock_drop_zone(self, dock: &DockHandle, node_id: u64, zone: DropZone) -> Modifier;

    /// Make this node the outer "float/popout" target.
    fn dock_float_target(self, dock: &DockHandle) -> Modifier;
}

impl DockModifierExt for Modifier {
    fn dock_tab_source(self, dock: &DockHandle, panel_id: PanelId) -> Modifier {
        let drag_active_start = dock.drag_active.clone();

        let hover_end = dock.hover_sig.clone();
        let drag_active_end = dock.drag_active.clone();

        self.cursor(CursorIcon::Grab)
            .drag_source::<DockTabPayload>(move |_start| {
                drag_active_start.set_neq(true);
                Some(DockTabPayload { panel_id })
            })
            .on_drag_end(move |_end| {
                drag_active_end.set_neq(false);
                hover_end.set_neq(None);
            })
    }

    fn dock_tab_strip_drop_target(
        self,
        dock: &DockHandle,
        node_id: u64,
        tabbar_rect: Rc<RefCell<Rect>>,
    ) -> Modifier {
        let state = dock.state.clone();
        let hover_sig = dock.hover_sig.clone();
        let drag_active = dock.drag_active.clone();

        self.on_drop_typed::<DockTabPayload>(move |ev, p| {
            let mut st = state.borrow_mut();

            // Preserve current logic: remove without normalizing so node_id remains valid.
            st.remove_panel_no_normalize(p.panel_id);

            let r = *tabbar_rect.borrow();
            let t = if r.w > 1.0 {
                ((ev.position.x - r.x) / r.w).clamp(0.0, 1.0)
            } else {
                1.0
            };

            if let Some(n) = find_node_mut(&mut st.root, node_id) {
                if matches!(n.kind, DockKind::Empty) {
                    n.kind = DockKind::Tabs {
                        tabs: Vec::new(),
                        active: None,
                    };
                }

                if let DockKind::Tabs { tabs, active } = &mut n.kind {
                    tabs.retain(|&x| x != p.panel_id);
                    let idx = ((t * (tabs.len() as f32 + 1.0)).floor() as usize).min(tabs.len());
                    tabs.insert(idx, p.panel_id);
                    *active = Some(p.panel_id);
                }
            }

            st.normalize();
            hover_sig.set_neq(None);
            drag_active.set_neq(false);
            true
        })
    }

    fn dock_drop_zone(self, dock: &DockHandle, node_id: u64, zone: DropZone) -> Modifier {
        let hover_enter = dock.hover_sig.clone();
        let hover_over = dock.hover_sig.clone();
        let hover_leave = dock.hover_sig.clone();
        let hover_drop = dock.hover_sig.clone();
        let state = dock.state.clone();

        self.z_index(3000.0)
            .render_z_index(3000.0)
            .key(hash_zone_key(node_id, zone))
            .on_drag_enter_typed::<DockTabPayload>(move |_ev, _p| {
                hover_enter.set_neq(Some(HoverHint { node_id, zone }));
            })
            .on_drag_over_typed::<DockTabPayload>(move |_ev, _p| {
                hover_over.set_neq(Some(HoverHint { node_id, zone }));
            })
            .on_drag_leave_typed::<DockTabPayload>(move |_ev, _p| {
                let should_clear =
                    hover_leave.with(|hover| hover.as_ref() == Some(&HoverHint { node_id, zone }));
                if should_clear {
                    hover_leave.set_neq(None);
                }
            })
            .on_drop_typed::<DockTabPayload>(move |_ev, p| {
                let ok = state.borrow_mut().dock_panel(node_id, zone, p.panel_id);
                hover_drop.set_neq(None);
                if ok {
                    request_frame();
                }
                ok
            })
    }

    fn dock_float_target(self, dock: &DockHandle) -> Modifier {
        let state = dock.state.clone();
        let hover_sig = dock.hover_sig.clone();
        let cb_pop = dock.callbacks.on_popout.clone();

        self.on_drop_typed::<DockTabPayload>(move |_ev, p| {
            let Some(pop) = cb_pop.as_ref() else {
                return false;
            };

            let removed = state.borrow_mut().remove_panel(p.panel_id);
            pop(p.panel_id);
            hover_sig.set_neq(None);
            if removed {
                request_frame();
            }
            true
        })
    }
}

pub fn DockArea(
    key: impl Into<String>,
    modifier: Modifier,
    state: Rc<RefCell<DockState>>,
    panels: Vec<DockPanel>,
    callbacks: DockCallbacks,
) -> View {
    let key = key.into();
    let registry_cache = remember_with_key(format!("dock:registry:{key}"), || {
        RefCell::new(None::<Rc<HashMap<PanelId, DockPanel>>>)
    });
    let registry = {
        let mut cached = registry_cache.borrow_mut();
        let unchanged = cached
            .as_ref()
            .is_some_and(|registry| registry_matches(registry.as_ref(), &panels));
        if !unchanged {
            *cached = Some(Rc::new(build_registry(panels)));
        }
        cached.as_ref().expect("registry cache initialized").clone()
    };

    let dock = remember_dock_handle(key.clone(), state, callbacks);

    let split_hover = remember_with_key(format!("dock:split_hover:{key}"), || signal(None::<u64>));
    let split_drag = remember_with_key(format!("dock:split_drag:{key}"), || {
        signal(None::<SplitDrag>)
    });

    // Outer "float" drop target: if you drop a tab anywhere not handled by inner targets.
    // We set z-index low so inner targets win.
    let float_target = Box(Modifier::new()
        .fill_max_size()
        .z_index(-1000.0)
        .dock_float_target(&dock));

    // Actual docking UI
    let root_view = {
        let root = dock.state.borrow().root.clone();
        render_node(
            &root,
            &registry,
            &dock,
            &split_hover,
            &split_drag,
            key.as_str(),
        )
    };

    ZStack(modifier.fill_max_size()).child((
        Box(Modifier::new().absolute().inset(
            Some(Dp(0.0)),
            Some(Dp(0.0)),
            Some(Dp(0.0)),
            Some(Dp(0.0)),
        ))
        .child(float_target),
        Box(Modifier::new().absolute().inset(
            Some(Dp(0.0)),
            Some(Dp(0.0)),
            Some(Dp(0.0)),
            Some(Dp(0.0)),
        ))
        .child(root_view),
    ))
}

fn build_registry(panels: Vec<DockPanel>) -> HashMap<PanelId, DockPanel> {
    let mut registry = HashMap::with_capacity(panels.len());
    for panel in panels {
        registry.insert(panel.id, panel);
    }
    registry
}

fn registry_matches(registry: &HashMap<PanelId, DockPanel>, panels: &[DockPanel]) -> bool {
    registry.len() == panels.len()
        && panels.iter().all(|panel| {
            registry.get(&panel.id).is_some_and(|current| {
                current.title == panel.title
                    && current.icon == panel.icon
                    && Rc::ptr_eq(&current.content, &panel.content)
            })
        })
}

fn render_node(
    node: &DockNode,
    registry: &Rc<HashMap<PanelId, DockPanel>>,
    dock: &DockHandle,
    split_hover: &Signal<Option<u64>>,
    split_drag: &Signal<Option<SplitDrag>>,
    key_prefix: &str,
) -> View {
    match &node.kind {
        DockKind::Empty => Box(Modifier::new()
            .fill_max_size()
            .padding(Dp(6.0))
            .background(theme().surface_container_lowest)
            .clip_rounded(theme().shapes.medium)
            .border(
                Dp(1.0),
                theme().outline_variant.with_alpha(80),
                theme().shapes.medium,
            )
            .key(node.id))
        .child(
            Box(Modifier::new().fill_max_size().padding(Dp(16.0))).child(
                Text("Drop panel here")
                    .size(theme().typography.label_medium)
                    .color(theme().on_surface_variant),
            ),
        ),

        DockKind::Tabs { tabs, active } => render_tabs(
            node.id,
            tabs,
            *active,
            registry,
            dock,
            split_hover,
            key_prefix,
        ),

        DockKind::Split { dir, ratio, a, b } => render_split(
            node.id,
            *dir,
            *ratio,
            a,
            b,
            registry,
            dock,
            split_hover,
            split_drag,
            key_prefix,
        ),
    }
}

fn render_tabs(
    node_id: u64,
    tabs: &[PanelId],
    active: Option<PanelId>,
    registry: &Rc<HashMap<PanelId, DockPanel>>,
    dock: &DockHandle,
    _split_hover: &Signal<Option<u64>>,
    key_prefix: &str,
) -> View {
    let th = theme();

    const PANEL_PAD: Dp = Dp(5.0);
    const TAB_BAR_H: Dp = Dp(44.0);
    const TAB_H: Dp = Dp(32.0);
    const TAB_RADIUS: Dp = Dp(16.0);

    // Ensure active is valid
    let active_pid = active.or_else(|| tabs.first().copied());

    let tabbar_rect = remember_with_key(format!("dock:tabbar_rect:{key_prefix}:{node_id}"), || {
        RefCell::new(Rect::default())
    });

    let strip_bg = th.surface_container_low;
    let active_bg = th.secondary_container;
    let active_fg = th.on_secondary_container;
    let inactive_fg = th.on_surface_variant;
    let hover_bg = th.surface_container_high;

    let mut bar_mod = Modifier::new()
        .fill_max_width()
        .height(TAB_BAR_H)
        .background(strip_bg)
        .padding_values(PaddingValues {
            left: Dp(8.0),
            right: Dp(8.0),
            top: Dp(6.0),
            bottom: Dp(6.0),
        })
        .gap(Dp(6.0))
        .painter({
            let tabbar_rect = tabbar_rect.clone();
            move |_scene, r, _alpha| *tabbar_rect.borrow_mut() = r
        });

    if dock.drag_active.get() {
        bar_mod = bar_mod.dock_tab_strip_drop_target(dock, node_id, tabbar_rect.clone());
    }

    let tab_bar = Row(bar_mod).with_children(
        tabs.iter()
            .copied()
            .filter_map(|pid| {
                let panel = registry.get(&pid)?;
                let is_active = Some(pid) == active_pid;
                let is_hovered = dock.tab_hover.get() == Some(pid);

                let state_set = dock.state.clone();
                let title = panel.title.clone();
                let icon = panel.icon;
                let drag_pid = pid;

                let cb_close = dock.callbacks.on_close.clone();
                let cb_pop = dock.callbacks.on_popout.clone();

                let tab_bg = if is_active {
                    active_bg
                } else if is_hovered {
                    hover_bg
                } else {
                    Color::TRANSPARENT
                };

                let tab_fg = if is_active { active_fg } else { inactive_fg };

                let hover_in = {
                    let tab_hover = dock.tab_hover.clone();
                    move |_| tab_hover.set_neq(Some(pid))
                };

                let hover_out = {
                    let tab_hover = dock.tab_hover.clone();
                    move |_| {
                        if tab_hover.get() == Some(pid) {
                            tab_hover.set_neq(None);
                        }
                    }
                };

                let pop_view = if let Some(pop) = cb_pop {
                    let state_for_pop = dock.state.clone();
                    dock_tab_icon_button("↗", tab_fg, move |_| {
                        state_for_pop.borrow_mut().remove_panel(pid);
                        pop(pid);
                        request_frame();
                    })
                } else {
                    Box(Modifier::new())
                };

                let close_view = if let Some(close) = cb_close {
                    dock_tab_icon_button("×", tab_fg, move |_| {
                        close(pid);
                        request_frame();
                    })
                } else {
                    Box(Modifier::new())
                };

                Some(
                    Row(Modifier::new()
                        .key(pid)
                        .height(TAB_H)
                        .min_width(Dp(44.0))
                        .max_width(Dp(240.0))
                        .clip_rounded(TAB_RADIUS)
                        .background(tab_bg)
                        .padding_values(PaddingValues {
                            left: Dp(12.0),
                            right: Dp(4.0),
                            top: Dp(0.0),
                            bottom: Dp(0.0),
                        })
                        .gap(Dp(4.0))
                        .clickable()
                        .on_pointer_enter(hover_in)
                        .on_pointer_leave(hover_out)
                        .on_pointer_down({
                            let state_set = state_set.clone();
                            move |_| {
                                if state_set.borrow_mut().set_active(node_id, pid) {
                                    request_frame();
                                }
                            }
                        })
                        .drag_preview_chip(title.clone(), th.primary)
                        .dock_tab_source(dock, drag_pid))
                    .child((
                        Box(Modifier::new()
                            .height(TAB_H)
                            .weight(1.0)
                            .padding_values(PaddingValues {
                                left: Dp(0.0),
                                right: Dp(4.0),
                                top: Dp(0.0),
                                bottom: Dp(0.0),
                            })
                            .content_alignment(Alignment::Center))
                        .child(if let Some(glyph) = icon {
                            Text(glyph.to_string())
                                .size(Sp(18.0))
                                .font_family("Material Symbols Outlined")
                                .color(tab_fg)
                        } else {
                            Text(title)
                                .size(th.typography.label_large)
                                .single_line()
                                .overflow_ellipsize()
                                .color(tab_fg)
                        }),
                        pop_view,
                        close_view,
                    )),
                )
            })
            .collect::<Vec<_>>(),
    );

    // Content
    let content = if let Some(pid) = active_pid {
        if let Some(panel) = registry.get(&pid) {
            (panel.content)()
        } else {
            Text("Missing panel").color(th.error)
        }
    } else {
        Text("No tabs").color(th.on_surface_variant)
    };

    // Drop zones overlay (present only while dragging)
    let overlay = dock_drop_overlay(node_id, dock, key_prefix);

    ZStack(Modifier::new().fill_max_size().key(node_id)).child((
        Column(
            Modifier::new()
                .fill_max_size()
                .padding(PANEL_PAD)
                .clip_rounded(th.shapes.medium)
                .background(th.surface_container_lowest)
                .border(Dp(1.0), th.outline_variant.with_alpha(70), th.shapes.medium),
        )
        .child((
            tab_bar,
            Box(Modifier::new()
                .fill_max_size()
                .background(th.surface_container_lowest))
            .child(Box(Modifier::new().fill_max_size().padding(Dp(8.0))).child(content)),
        )),
        Box(Modifier::new()
            .absolute()
            .inset(
                Some(PANEL_PAD),
                Some(PANEL_PAD + TAB_BAR_H),
                Some(PANEL_PAD),
                Some(PANEL_PAD),
            )
            .render_z_index(2000.0))
        .child(overlay),
    ))
}

fn dock_tab_icon_button(
    label: &'static str,
    fg: Color,
    on_click: impl Fn(PointerEvent) + 'static,
) -> View {
    Box(Modifier::new()
        .size(Dp(26.0), Dp(26.0))
        .padding(Dp(2.0))
        .clip_rounded(Dp(13.0))
        .background(fg.with_alpha(18))
        .clickable()
        .cursor(CursorIcon::Pointer)
        .on_pointer_down(on_click))
    .child(
        Box(Modifier::new()
            .fill_max_size()
            .content_alignment(Alignment::Center))
        .child(Text(label).size(Sp(14.0)).color(fg)),
    )
}

fn dock_drop_overlay(node_id: u64, dock: &DockHandle, key_prefix: &str) -> View {
    let th = theme();

    if !dock.drag_active.get() {
        return Box(Modifier::new().hit_passthrough());
    }

    let zone_dp = Dp(72.0);
    let hover = dock.hover_sig.get();

    let preview = if let Some(h) = hover.as_ref() {
        if h.node_id == node_id {
            dock_drop_preview(h.zone)
        } else {
            Box(Modifier::new())
        }
    } else {
        Box(Modifier::new())
    };

    let mk_zone =
        |zone: DropZone, m: Modifier| -> View { Box(m.dock_drop_zone(dock, node_id, zone)) };

    // Layout zones using absolute rects (no need for measured size):
    // left/right/top/bottom thickness = zone_dp; center = remainder.
    let left = mk_zone(
        DropZone::Left,
        Modifier::new()
            .absolute()
            .inset(Some(Dp(0.0)), Some(Dp(0.0)), None, Some(Dp(0.0)))
            .width(zone_dp),
    );

    let right = mk_zone(
        DropZone::Right,
        Modifier::new()
            .absolute()
            .inset(None, Some(Dp(0.0)), Some(Dp(0.0)), Some(Dp(0.0)))
            .width(zone_dp),
    );

    let top = mk_zone(
        DropZone::Top,
        Modifier::new()
            .absolute()
            .inset(Some(zone_dp), Some(Dp(0.0)), Some(zone_dp), None)
            .height(zone_dp),
    );

    let bottom = mk_zone(
        DropZone::Bottom,
        Modifier::new()
            .absolute()
            .inset(Some(zone_dp), None, Some(zone_dp), Some(Dp(0.0)))
            .height(zone_dp),
    );

    let center = mk_zone(
        DropZone::Center,
        Modifier::new().absolute().inset(
            Some(zone_dp),
            Some(zone_dp),
            Some(zone_dp),
            Some(zone_dp),
        ),
    );

    ZStack(
        Modifier::new()
            .fill_max_size()
            .key(hash_str_key(key_prefix, node_id)),
    )
    .child((
        // Subtle drag-mode scrim.
        Box(Modifier::new()
            .fill_max_size()
            .background(th.scrim.with_alpha(18))
            .hit_passthrough()
            .render_z_index(1000.0)),
        Box(Modifier::new()
            .fill_max_size()
            .hit_passthrough()
            .render_z_index(2000.0))
        .child(preview),
        left,
        right,
        top,
        bottom,
        center,
    ))
}

fn dock_drop_preview(zone: DropZone) -> View {
    let th = theme();

    let fill = th
        .primary
        .with_alpha(38)
        .composite_over(th.surface_container_lowest);
    let border = th.primary.with_alpha(210);
    let radius = th.shapes.large;

    let card = |label: &'static str, modifier: Modifier| -> View {
        Box(modifier
            .clip_rounded(radius)
            .background(fill)
            .border(Dp(2.0), border, radius))
        .child(
            Box(Modifier::new().padding(Dp(12.0))).child(
                Text(label)
                    .size(th.typography.label_medium)
                    .single_line()
                    .color(th.primary),
            ),
        )
    };

    match zone {
        DropZone::Center => card(
            "Add as tab",
            Modifier::new().absolute().inset(
                Some(Dp(14.0)),
                Some(Dp(14.0)),
                Some(Dp(14.0)),
                Some(Dp(14.0)),
            ),
        ),

        DropZone::Left => Row(Modifier::new()
            .fill_max_size()
            .padding(Dp(14.0))
            .gap(Dp(10.0)))
        .child((
            card("Split left", Modifier::new().weight(0.44).fill_max_height()),
            Box(Modifier::new().weight(0.56)),
        )),

        DropZone::Right => Row(Modifier::new()
            .fill_max_size()
            .padding(Dp(14.0))
            .gap(Dp(10.0)))
        .child((
            Box(Modifier::new().weight(0.56)),
            card(
                "Split right",
                Modifier::new().weight(0.44).fill_max_height(),
            ),
        )),

        DropZone::Top => Column(
            Modifier::new()
                .fill_max_size()
                .padding(Dp(14.0))
                .gap(Dp(10.0)),
        )
        .child((
            card("Split top", Modifier::new().weight(0.44).fill_max_width()),
            Box(Modifier::new().weight(0.56)),
        )),

        DropZone::Bottom => Column(
            Modifier::new()
                .fill_max_size()
                .padding(Dp(14.0))
                .gap(Dp(10.0)),
        )
        .child((
            Box(Modifier::new().weight(0.56)),
            card(
                "Split bottom",
                Modifier::new().weight(0.44).fill_max_width(),
            ),
        )),

        DropZone::Float => Box(Modifier::new()),
    }
}

fn render_split(
    node_id: u64,
    dir: SplitDir,
    ratio: f32,
    a: &DockNode,
    b: &DockNode,
    registry: &Rc<HashMap<PanelId, DockPanel>>,
    dock: &DockHandle,
    split_hover: &Signal<Option<u64>>,
    split_drag: &Signal<Option<SplitDrag>>,
    key_prefix: &str,
) -> View {
    let th = theme();
    let ratio = ratio.clamp(0.05, 0.95);

    // Track this split container rect so the divider can compute ratio from pointer position.
    let rect_rc = remember_with_key(format!("dock:split_rect:{}:{node_id}", key_prefix), || {
        RefCell::new(Rect::default())
    });

    // Paint-only hook to store rect
    let track = {
        let rect_rc = rect_rc.clone();
        Modifier::new().painter(move |_scene, r, _alpha| {
            *rect_rc.borrow_mut() = r;
        })
    };

    let divider_thick = Dp(8.0);

    let start_drag = {
        let split_drag = split_drag.clone();
        move |_pe: PointerEvent| {
            split_drag.set_neq(Some(SplitDrag { node_id }));
        }
    };

    let move_drag = {
        let split_drag = split_drag.clone();
        let rect_rc = rect_rc.clone();
        let state = dock.state.clone();
        move |pe: PointerEvent| {
            let Some(sd) = split_drag.get() else {
                return;
            };
            if sd.node_id != node_id {
                return;
            }
            let r = *rect_rc.borrow();
            if r.w <= 1.0 || r.h <= 1.0 {
                return;
            }
            let mut t = match dir {
                SplitDir::Horizontal => (pe.position_in_window().x - r.x) / r.w,
                SplitDir::Vertical => (pe.position_in_window().y - r.y) / r.h,
            };
            for snap in [0.25_f32, 0.5, 0.75] {
                if (t - snap).abs() < 0.018 {
                    t = snap;
                    break;
                }
            }
            if state.borrow_mut().set_split_ratio(node_id, t) {
                request_frame();
            }
        }
    };

    let end_drag = {
        let split_drag = split_drag.clone();
        move |_pe: PointerEvent| {
            split_drag.set_neq(None);
        }
    };

    // M3-ish splitter: big invisible hit target, subtle tonal gutter,
    // rounded grabber only on hover/drag.
    let hovered = split_hover.get() == Some(node_id);
    let dragging = split_drag.with(|drag| drag.as_ref().is_some_and(|sd| sd.node_id == node_id));

    let active = hovered || dragging;

    let gutter_color = if active {
        th.primary.with_alpha(24)
    } else {
        Color::TRANSPARENT
    };

    let grabber_color = if active {
        th.primary
    } else {
        th.outline_variant.with_alpha(0)
    };

    let splitter_mod = match dir {
        SplitDir::Horizontal => Modifier::new().width(divider_thick).fill_max_height(),
        SplitDir::Vertical => Modifier::new().height(divider_thick).fill_max_width(),
    };

    let grabber = match dir {
        SplitDir::Horizontal => Box(Modifier::new()
            .fill_max_size()
            .content_alignment(Alignment::Center)
            .clip_rounded(Dp(4.0)))
        .child(Box(Modifier::new()
            .width(Dp(4.0))
            .inset(None, Some(Dp(24.0)), None, Some(Dp(24.0)))
            .background(grabber_color))),
        SplitDir::Vertical => Box(Modifier::new()
            .fill_max_size()
            .content_alignment(Alignment::Center)
            .clip_rounded(Dp(4.0)))
        .child(Box(Modifier::new()
            .height(Dp(4.0))
            .inset(Some(Dp(24.0)), None, Some(Dp(24.0)), None)
            .background(grabber_color))),
    };

    let divider = Box(splitter_mod
        .background(gutter_color)
        .on_pointer_enter({
            let split_hover = split_hover.clone();
            move |_| {
                split_hover.set_neq(Some(node_id));
            }
        })
        .on_pointer_leave({
            let split_hover = split_hover.clone();
            move |_| {
                if split_hover.get() == Some(node_id) {
                    split_hover.set_neq(None);
                }
            }
        })
        .on_pointer_down(start_drag)
        .on_pointer_move(move_drag)
        .on_pointer_up(end_drag)
        .cursor(match dir {
            SplitDir::Horizontal => CursorIcon::EwResize,
            SplitDir::Vertical => CursorIcon::NsResize,
        })
        .z_index(1500.0)
        .render_z_index(1500.0))
    .child(grabber);

    let a_view = render_node(a, registry, dock, split_hover, split_drag, key_prefix);
    let b_view = render_node(b, registry, dock, split_hover, split_drag, key_prefix);

    match dir {
        SplitDir::Horizontal => Row(track.fill_max_size().key(node_id)).child((
            Box(Modifier::new().weight(ratio)).child(a_view),
            divider,
            Box(Modifier::new().weight(1.0 - ratio)).child(b_view),
        )),
        SplitDir::Vertical => Column(track.fill_max_size().key(node_id)).child((
            Box(Modifier::new().weight(ratio)).child(a_view),
            divider,
            Box(Modifier::new().weight(1.0 - ratio)).child(b_view),
        )),
    }
}

/// Locate the tabs node holding `pid`: (node id, index within tabs).
fn find_panel_home(node: &DockNode, pid: PanelId) -> Option<(u64, usize)> {
    match &node.kind {
        DockKind::Tabs { tabs, .. } => tabs.iter().position(|t| *t == pid).map(|i| (node.id, i)),
        DockKind::Split { a, b, .. } => find_panel_home(a, pid).or_else(|| find_panel_home(b, pid)),
        DockKind::Empty => None,
    }
}

fn insert_into_first_tabs(node: &mut DockNode, pid: PanelId) -> bool {
    match &mut node.kind {
        DockKind::Tabs { tabs, active } => {
            if !tabs.contains(&pid) {
                tabs.push(pid);
            }
            if active.is_none() {
                *active = Some(pid);
            }
            true
        }
        DockKind::Split { a, b, .. } => {
            insert_into_first_tabs(a, pid) || insert_into_first_tabs(b, pid)
        }
        DockKind::Empty => false,
    }
}

fn find_node(node: &DockNode, id: u64) -> Option<&DockNode> {
    if node.id == id {
        return Some(node);
    }
    match &node.kind {
        DockKind::Split { a, b, .. } => find_node(a, id).or_else(|| find_node(b, id)),
        _ => None,
    }
}

fn find_node_mut(node: &mut DockNode, id: u64) -> Option<&mut DockNode> {
    if node.id == id {
        return Some(node);
    }
    match &mut node.kind {
        DockKind::Split { a, b, .. } => find_node_mut(a, id).or_else(|| find_node_mut(b, id)),
        _ => None,
    }
}

fn remove_panel_in_node(node: &mut DockNode, pid: PanelId) -> bool {
    match &mut node.kind {
        DockKind::Empty => false,

        DockKind::Tabs { tabs, active } => {
            let before = tabs.len();
            tabs.retain(|&x| x != pid);
            if tabs.len() != before {
                if active == &Some(pid) {
                    *active = tabs.first().copied();
                }
                if tabs.is_empty() {
                    node.kind = DockKind::Empty;
                }
                true
            } else {
                false
            }
        }

        DockKind::Split { a, b, .. } => {
            let ra = remove_panel_in_node(a, pid);
            let rb = remove_panel_in_node(b, pid);
            ra || rb
        }
    }
}

fn normalize_node(node: &mut DockNode) {
    match &mut node.kind {
        DockKind::Empty => {}
        DockKind::Tabs { tabs, active } => {
            if tabs.is_empty() {
                node.kind = DockKind::Empty;
            } else if active.is_none() || !tabs.contains(&active.unwrap()) {
                *active = tabs.first().copied();
            }
        }
        DockKind::Split { a, b, ratio, .. } => {
            *ratio = ratio.clamp(0.05, 0.95);
            normalize_node(a);
            normalize_node(b);

            let a_empty = matches!(a.kind, DockKind::Empty);
            let b_empty = matches!(b.kind, DockKind::Empty);

            // Collapse empties
            if a_empty && !b_empty {
                node.kind = std::mem::replace(&mut b.kind, DockKind::Empty);
            } else if b_empty && !a_empty {
                node.kind = std::mem::replace(&mut a.kind, DockKind::Empty);
            } else if a_empty && b_empty {
                node.kind = DockKind::Empty;
            }
        }
    }
}

fn hash_zone_key(node_id: u64, zone: DropZone) -> u64 {
    let z = match zone {
        DropZone::Center => 1u64,
        DropZone::Left => 2,
        DropZone::Right => 3,
        DropZone::Top => 4,
        DropZone::Bottom => 5,
        DropZone::Float => 6,
    };
    node_id ^ (z.wrapping_mul(0x9E3779B97F4A7C15))
}

fn hash_str_key(prefix: &str, node_id: u64) -> u64 {
    let mut h = 1469598103934665603u64;
    for b in prefix.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(1099511628211u64);
    }
    h ^ node_id.wrapping_mul(0x9E3779B97F4A7C15)
}

/// Which edge of the window a [`CollapsibleSidePanel`] is docked to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockSide {
    Left,
    Right,
    Top,
    Bottom,
}

/// Anchor captured at the start of an edge drag.
#[derive(Clone, Copy, Debug)]
struct EdgeDragAnchor {
    start_pointer: f32,
    start_size: f32,
}

/// State for a single side-docked, collapsible panel.
///
/// Wrapped in `Rc<RefCell<_>>` and remembered by the caller. The slide
/// animation is advanced inside [`CollapsibleSidePanel`] each frame.
pub struct CollapsiblePanelState {
    pub side: DockSide,
    /// Logical open/closed flag (drives the animation target).
    pub open: bool,
    /// Animated openness, 0..1 (1 = fully open). Follows the pointer while
    /// an edge drag is in progress.
    pub open_t: f32,
    /// Width (Left/Right) or height (Top/Bottom) of the open panel body, in dp.
    pub size_px: f32,
    pub min_size_px: f32,
    pub max_size_px: f32,
    /// Thickness of the draggable separator edge, in dp.
    pub separator_px: f32,
    drag_anchor: Option<EdgeDragAnchor>,
    /// Live body size while dragging (overrides `size_px * open_t`).
    drag_size_px: Option<f32>,
    last_tick: Option<web_time::Instant>,
}

impl CollapsiblePanelState {
    pub fn new(side: DockSide, size_px: f32) -> Self {
        Self {
            side,
            open: true,
            open_t: 1.0,
            size_px: size_px.clamp(120.0, 800.0),
            min_size_px: 120.0,
            max_size_px: 800.0,
            separator_px: 4.0,
            drag_anchor: None,
            drag_size_px: None,
            last_tick: None,
        }
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.last_tick = None;
    }

    /// Visible body size (excluding the separator), honoring an active drag.
    pub fn visible_body_size(&self) -> f32 {
        self.drag_size_px
            .unwrap_or(self.size_px * self.open_t)
            .max(0.0)
    }

    /// Total extent of the panel slot, including the separator hit strip.
    pub fn visible_total(&self) -> f32 {
        let body = self.visible_body_size();
        if body > 0.5 {
            body + self.separator_px
        } else {
            // Collapsed: keep a thin hit target for drag-to-reopen.
            self.separator_px.max(6.0)
        }
    }

    /// Advance the slide animation toward the logical `open` target.
    /// Returns `true` if still animating (caller should `request_frame`).
    pub fn advance(&mut self) -> bool {
        if self.drag_anchor.is_some() {
            return false;
        }
        let target = if self.open { 1.0 } else { 0.0 };
        if (self.open_t - target).abs() < 0.001 {
            self.open_t = target;
            return false;
        }
        let now = web_time::Instant::now();
        let dt = self
            .last_tick
            .map(|t| now.duration_since(t).as_secs_f32())
            .unwrap_or(0.0);
        self.last_tick = Some(now);
        let speed = 1.0 / 0.2; // full slide in ~200ms
        let dir = (target - self.open_t).signum();
        self.open_t = (self.open_t + dir * speed * dt).clamp(0.0, 1.0);
        if (self.open_t - target).abs() < 0.001 {
            self.open_t = target;
            return false;
        }
        true
    }

    pub fn begin_edge_drag(&mut self, pointer_along_axis: f32) {
        // Anchor from the current *visible* size so dragging a collapsed strip
        // back open starts from ~0 rather than jumping to the nominal size_px.
        let start_size = self.visible_body_size();
        self.drag_anchor = Some(EdgeDragAnchor {
            start_pointer: pointer_along_axis,
            start_size,
        });
        self.drag_size_px = Some(start_size);
        self.last_tick = None;
    }

    /// Update the drag from the current pointer position along the panel axis.
    pub fn edge_drag(&mut self, pointer_along_axis: f32) -> bool {
        let Some(a) = self.drag_anchor else {
            return false;
        };
        let delta = match self.side {
            DockSide::Left | DockSide::Top => pointer_along_axis - a.start_pointer,
            DockSide::Right | DockSide::Bottom => a.start_pointer - pointer_along_axis,
        };
        let size = (a.start_size + delta).clamp(0.0, self.max_size_px * 2.0);
        let old = (self.drag_size_px, self.open, self.open_t);
        self.drag_size_px = Some(size);
        if size < self.min_size_px * 0.5 {
            self.open = false;
            self.open_t = if self.size_px > 0.0 {
                (size / self.size_px).clamp(0.0, 1.0)
            } else {
                0.0
            };
        } else {
            self.open = true;
            self.open_t = 1.0;
        }
        old != (self.drag_size_px, self.open, self.open_t)
    }

    /// End the drag: snap open/closed. A partially-open pull snaps to the
    /// nearest state and animates there on subsequent frames.
    pub fn end_edge_drag(&mut self) -> bool {
        let Some(size) = self.drag_size_px.take() else {
            let had_anchor = self.drag_anchor.take().is_some();
            return had_anchor;
        };
        self.drag_anchor = None;
        if self.open && size >= self.min_size_px * 0.5 {
            self.size_px = size.clamp(self.min_size_px, self.max_size_px);
            self.open_t = 1.0;
            self.open = true;
        } else {
            self.open = false;
            self.size_px = size.max(self.min_size_px);
        }
        self.last_tick = None;
        true
    }
}

/// A side-docked panel with a draggable edge: drag inward to collapse, drag
/// the collapsed strip outward to reopen, double-click the edge to toggle.
///
/// ```ignore
/// let left = remember(|| Rc::new(RefCell::new(
///     CollapsiblePanelState::new(DockSide::Left, 280.0),
/// )));
/// Row(Modifier::new().fill_max_size()).child((
///     CollapsibleSidePanel("nav", left.clone(), || Column(Modifier::new()).child(Text("Sidebar"))),
///     Box(Modifier::new().flex_grow(1.0)).child(main),
/// ))
/// ```
pub fn CollapsibleSidePanel(
    key: impl Into<String>,
    state: Rc<RefCell<CollapsiblePanelState>>,
    content: impl Fn() -> View + 'static,
) -> View {
    let key = key.into();

    // Advance the slide animation; keep frames coming while it is in motion.
    {
        let mut s = state.borrow_mut();
        if s.advance() {
            request_frame();
        }
    }

    let th = theme();
    let (side, body_size, sep) = {
        let s = state.borrow();
        (s.side, s.visible_body_size(), s.separator_px.max(4.0))
    };
    let handle_size = if body_size < 1.0 { sep.max(6.0) } else { sep };
    let collapsed = body_size < 1.0;

    let handle = {
        let state = state.clone();
        let last_click = remember_with_key(format!("dock:edge_click:{key}"), || {
            RefCell::new(None::<web_time::Instant>)
        });

        Box(Modifier::new()
            .width(match side {
                DockSide::Left | DockSide::Right => Dp(Px(handle_size).to_dp().0),
                DockSide::Top | DockSide::Bottom => Dp::ZERO,
            })
            .height(match side {
                DockSide::Top | DockSide::Bottom => Dp(Px(handle_size).to_dp().0),
                DockSide::Left | DockSide::Right => Dp::ZERO,
            })
            .fill_max_height()
            .fill_max_width()
            .background(th.outline.with_alpha(if collapsed { 140 } else { 80 }))
            .cursor(match side {
                DockSide::Left | DockSide::Right => CursorIcon::EwResize,
                DockSide::Top | DockSide::Bottom => CursorIcon::NsResize,
            })
            .on_pointer_down({
                let state = state.clone();
                let last_click = last_click.clone();
                move |ev| {
                    let now = web_time::Instant::now();
                    let mut lc = last_click.borrow_mut();
                    if let Some(t0) = *lc
                        && now.duration_since(t0) < web_time::Duration::from_millis(350)
                    {
                        state.borrow_mut().toggle();
                        *lc = None;
                        request_frame();
                        return;
                    }
                    *lc = Some(now);
                    let axis = match state.borrow().side {
                        DockSide::Left | DockSide::Right => ev.position.x,
                        DockSide::Top | DockSide::Bottom => ev.position.y,
                    };
                    state.borrow_mut().begin_edge_drag(axis);
                    request_frame();
                }
            })
            .on_pointer_move({
                let state = state.clone();
                move |ev| {
                    let axis = {
                        let state = state.borrow();
                        state.drag_anchor.map(|_| match state.side {
                            DockSide::Left | DockSide::Right => ev.position.x,
                            DockSide::Top | DockSide::Bottom => ev.position.y,
                        })
                    };
                    if let Some(axis) = axis
                        && state.borrow_mut().edge_drag(axis)
                    {
                        request_frame();
                    }
                }
            })
            .on_pointer_up({
                let state = state.clone();
                move |_ev| {
                    if state.borrow_mut().end_edge_drag() {
                        request_frame();
                    }
                }
            }))
    };

    let body = Box(Modifier::new()
        .width(match side {
            DockSide::Left | DockSide::Right => Dp(Px(body_size).to_dp().0),
            DockSide::Top | DockSide::Bottom => Dp::ZERO,
        })
        .height(match side {
            DockSide::Top | DockSide::Bottom => Dp(Px(body_size).to_dp().0),
            DockSide::Left | DockSide::Right => Dp::ZERO,
        })
        .fill_max_height()
        .fill_max_width()
        .clip_rounded(Dp(0.0))
        .background(th.surface))
    .child(if body_size > 0.5 {
        Box(Modifier::new().fill_max_size().padding(Dp(8.0))).child(content())
    } else {
        Box(Modifier::new())
    });

    match side {
        DockSide::Left => Row(Modifier::new().fill_max_height()).child((body, handle)),
        DockSide::Right => Row(Modifier::new().fill_max_height()).child((handle, body)),
        DockSide::Top => Column(Modifier::new().fill_max_width()).child((body, handle)),
        DockSide::Bottom => Column(Modifier::new().fill_max_width()).child((handle, body)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_tab_into_center() {
        let mut st = DockState::new_with_tabs(vec![1, 2, 3]);
        // Create a second tabs node by splitting
        assert!(st.dock_panel(1, DropZone::Right, 3));
        // Root is now a Split node; docking center into a Split should fail
        assert!(!st.dock_panel(st.root.id, DropZone::Center, 2));
    }

    #[test]
    fn remove_collapses_empty_split() {
        let mut st = DockState::new_with_tabs(vec![10]);
        assert!(st.dock_panel(1, DropZone::Right, 20)); // split created
        assert!(st.remove_panel(10));
        st.normalize();
        // should still not be empty (20 remains)
        // root may collapse; ensure at least one tab exists somewhere
        fn count_tabs(n: &DockNode) -> usize {
            match &n.kind {
                DockKind::Tabs { tabs, .. } => tabs.len(),
                DockKind::Split { a, b, .. } => count_tabs(a) + count_tabs(b),
                DockKind::Empty => 0,
            }
        }
        assert_eq!(count_tabs(&st.root), 1);
    }

    #[test]
    fn drag_to_close_and_reopen() {
        let mut p = CollapsiblePanelState::new(DockSide::Left, 200.0);

        // Drag the right edge inward to collapse.
        p.begin_edge_drag(200.0);
        p.edge_drag(20.0);
        assert!(!p.open);
        p.end_edge_drag();
        assert!(!p.open);
        assert!(p.open_t < 1.0); // folding shut
        while p.advance() {}
        assert_eq!(p.open_t, 0.0);
        assert_eq!(p.visible_body_size(), 0.0);

        // Drag the collapsed strip outward to reopen.
        p.begin_edge_drag(0.0);
        p.edge_drag(150.0);
        assert!(p.open);
        assert_eq!(p.visible_body_size(), 150.0);
        p.end_edge_drag();
        assert!(p.open);
        assert_eq!(p.open_t, 1.0);
        assert_eq!(p.size_px, 150.0);
    }

    #[test]
    fn advance_animates_toward_target() {
        let mut p = CollapsiblePanelState::new(DockSide::Left, 200.0);
        p.open_t = 0.0;
        assert!(p.advance()); // starts moving toward open
        while p.advance() {
            // bounded loop: advance() returns false once it settles
        }
        assert_eq!(p.open_t, 1.0);
    }
}

#[cfg(test)]
mod ui_tests {
    use super::*;
    use repose_ui_test::UiTest;

    fn test_panel(id: u64, title: &str, color: Color) -> DockPanel {
        DockPanel {
            id,
            title: title.to_string(),
            icon: None,
            content: Rc::new(move || Box(Modifier::new().fill_max_size().background(color))),
        }
    }

    fn panel_color_present(ui: &UiTest, color: Color) -> bool {
        ui.frame().scene.nodes.iter().any(|node| {
            matches!(
                node,
                SceneNode::Rect { brush: Brush::Solid(c), rect, .. }
                    if *c == color && rect.w * rect.h > 1000.0
            )
        })
    }

    fn tab_regions(ui: &UiTest) -> Vec<Rect> {
        let mut rects: Vec<Rect> = ui
            .frame()
            .hit_regions
            .iter()
            .map(|hit| hit.rect)
            .filter(|r| r.y < 44.0 && (30.0..=34.0).contains(&r.h))
            .collect();
        rects.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
        rects.dedup_by(|a, b| (a.x - b.x).abs() < 1.0 && (a.y - b.y).abs() < 1.0);
        rects
    }

    #[test]
    fn clicking_a_tab_switches_the_visible_panel() {
        let state = Rc::new(RefCell::new(DockState::new_with_tabs(vec![1, 2])));
        let st = state.clone();
        let ui = UiTest::new((400, 300), move || {
            DockArea(
                "test",
                Modifier::new().size(Dp(400.0), Dp(300.0)).test_tag("dock"),
                st.clone(),
                vec![
                    test_panel(1, "First", Color::from_rgb(255, 0, 0)),
                    test_panel(2, "Second", Color::from_rgb(0, 0, 255)),
                ],
                DockCallbacks::default(),
            )
        });

        let red = Color::from_rgb(255, 0, 0);
        let blue = Color::from_rgb(0, 0, 255);
        assert!(
            panel_color_present(&ui, red),
            "first panel not painted initially"
        );

        let tabs = tab_regions(&ui);
        assert_eq!(tabs.len(), 2, "expected 2 tab hit regions, got {tabs:?}");
        let target = tabs[1];
        let dock_origin = ui.on_node_with_tag("dock").bounds_in_window();
        let center = Vec2 {
            x: target.x + target.w / 2.0 - dock_origin.x,
            y: target.y + target.h / 2.0 - dock_origin.y,
        };

        ui.on_node_with_tag("dock").perform_touch_input(|touch| {
            touch.down_at(center);
            touch.up();
        });

        let active = match &state.borrow().root.kind {
            DockKind::Tabs { active, .. } => *active,
            _ => None,
        };
        assert_eq!(active, Some(2), "tab click did not activate panel 2");
        assert!(
            panel_color_present(&ui, blue),
            "second panel not painted after tab click"
        );
        assert!(
            !panel_color_present(&ui, red),
            "first panel still painted after tab click"
        );
    }

    #[test]
    fn dock_survives_frames_between_press_and_release() {
        let state = Rc::new(RefCell::new(DockState::new_with_tabs(vec![1, 2])));
        let st = state.clone();
        let ui = UiTest::new((400, 300), move || {
            DockArea(
                "test2",
                Modifier::new().size(Dp(400.0), Dp(300.0)).test_tag("dock"),
                st.clone(),
                vec![
                    test_panel(1, "First", Color::from_rgb(255, 0, 0)),
                    test_panel(2, "Second", Color::from_rgb(0, 0, 255)),
                ],
                DockCallbacks::default(),
            )
        });

        let red = Color::from_rgb(255, 0, 0);
        let blue = Color::from_rgb(0, 0, 255);
        let initial_nodes = ui.frame().scene.nodes.len();
        assert!(
            initial_nodes > 10,
            "dock scene unexpectedly small: {initial_nodes}"
        );

        let tabs = tab_regions(&ui);
        assert_eq!(tabs.len(), 2, "expected 2 tab hit regions, got {tabs:?}");
        let target = tabs[1];
        let dock_origin = ui.on_node_with_tag("dock").bounds_in_window();
        let center = Vec2 {
            x: target.x + target.w / 2.0 - dock_origin.x,
            y: target.y + target.h / 2.0 - dock_origin.y,
        };

        let mut step_frames: Vec<usize> = Vec::new();
        ui.on_node_with_tag("dock").perform_touch_input(|touch| {
            touch.down_at(center);
            touch.pump();
            step_frames.push(touch.test().frame().scene.nodes.len());
            touch.move_by(Vec2 { x: 24.0, y: 0.0 });
            touch.pump();
            step_frames.push(touch.test().frame().scene.nodes.len());
            touch.up();
        });

        for (i, count) in step_frames.iter().enumerate() {
            assert!(
                *count > 10,
                "dock scene collapsed at gesture step {i}: {count} nodes (initial {initial_nodes})"
            );
        }
        assert!(
            ui.frame().scene.nodes.len() > 10,
            "dock scene collapsed after release: {} nodes",
            ui.frame().scene.nodes.len()
        );
        assert!(
            panel_color_present(&ui, blue),
            "second panel not painted after press-move-release"
        );
        assert!(
            !panel_color_present(&ui, red),
            "first panel still painted after press-move-release"
        );
    }

    #[test]
    fn dock_survives_gesture_inside_scrolling_page() {
        use repose_ui::scroll::{ScrollArea, remember_scroll_state};

        fn scroll_panel(id: u64, title: &str, color: Color, key: &'static str) -> DockPanel {
            DockPanel {
                id,
                title: title.to_string(),
                icon: None,
                content: Rc::new(move || {
                    ScrollArea(
                        Modifier::new().fill_max_size(),
                        remember_scroll_state(key),
                        Box(Modifier::new()
                            .fill_max_width()
                            .height(Dp(200.0))
                            .background(color)),
                    )
                }),
            }
        }

        let state = Rc::new(RefCell::new(DockState::new_with_tabs(vec![1, 2])));
        let st = state.clone();
        let ui = UiTest::new((400, 600), move || {
            ScrollArea(
                Modifier::new().fill_max_size(),
                remember_scroll_state("page"),
                Column(Modifier::new().fill_max_width().gap(Dp(8.0))).child((
                    Text("Hint above the dock").size(Sp(12.0)),
                    DockArea(
                        "nested",
                        Modifier::new()
                            .height(Dp(300.0))
                            .fill_max_width()
                            .border(Dp(1.0), Color::from_rgb(90, 90, 90), Dp(8.0))
                            .clip_rounded(Dp(8.0))
                            .test_tag("dock"),
                        st.clone(),
                        vec![
                            scroll_panel(1, "First", Color::from_rgb(255, 0, 0), "dock:p1"),
                            scroll_panel(2, "Second", Color::from_rgb(0, 0, 255), "dock:p2"),
                        ],
                        DockCallbacks::default(),
                    ),
                )),
            )
        });

        let red = Color::from_rgb(255, 0, 0);
        let blue = Color::from_rgb(0, 0, 255);
        let initial_nodes = ui.frame().scene.nodes.len();
        assert!(
            panel_color_present(&ui, red),
            "first panel not painted initially ({initial_nodes} nodes)"
        );

        let tabs = tab_regions(&ui);
        assert_eq!(tabs.len(), 2, "expected 2 tab hit regions, got {tabs:?}");
        let target = tabs[1];
        let dock_origin = ui.on_node_with_tag("dock").bounds_in_window();
        let center = Vec2 {
            x: target.x + target.w / 2.0 - dock_origin.x,
            y: target.y + target.h / 2.0 - dock_origin.y,
        };

        let mut step_frames: Vec<usize> = Vec::new();
        ui.on_node_with_tag("dock").perform_touch_input(|touch| {
            touch.down_at(center);
            touch.pump();
            step_frames.push(touch.test().frame().scene.nodes.len());
            touch.move_by(Vec2 { x: 24.0, y: 0.0 });
            touch.pump();
            step_frames.push(touch.test().frame().scene.nodes.len());
            touch.up();
        });

        for (i, count) in step_frames.iter().enumerate() {
            assert!(
                *count > 10,
                "nested dock scene collapsed at gesture step {i}: {count} nodes (initial {initial_nodes})"
            );
        }
        let active_after = match &state.borrow().root.kind {
            DockKind::Tabs { active, .. } => *active,
            _ => None,
        };
        let blue_now = panel_color_present(&ui, blue);
        let red_now = panel_color_present(&ui, red);
        let final_nodes = ui.frame().scene.nodes.len();
        ui.advance_frames(3);
        let blue_after_extra = panel_color_present(&ui, blue);
        assert!(
            blue_now,
            "second panel not painted after gesture: initial={initial_nodes} steps={step_frames:?} \
             final={final_nodes} active={active_after:?} red={red_now} \
             blue_after_extra_pumps={blue_after_extra} nodes_after_extra={}",
            ui.frame().scene.nodes.len()
        );
        assert!(
            !panel_color_present(&ui, red),
            "first panel still painted after gesture in scrolling page"
        );
    }

    #[test]
    fn dropping_a_tab_to_the_edge_keeps_both_panels_painted() {
        use repose_ui::scroll::{ScrollArea, remember_scroll_state};

        fn scroll_panel(id: u64, title: &str, color: Color, key: &'static str) -> DockPanel {
            DockPanel {
                id,
                title: title.to_string(),
                icon: None,
                content: Rc::new(move || {
                    ScrollArea(
                        Modifier::new().fill_max_size(),
                        remember_scroll_state(key),
                        Box(Modifier::new()
                            .fill_max_width()
                            .height(Dp(200.0))
                            .background(color)),
                    )
                }),
            }
        }

        let state = Rc::new(RefCell::new(DockState::new_with_tabs(vec![1, 2])));
        let st = state.clone();
        let ui = UiTest::new((400, 600), move || {
            ScrollArea(
                Modifier::new().fill_max_size(),
                remember_scroll_state("page2"),
                Column(Modifier::new().fill_max_width().gap(Dp(8.0))).child((
                    Text("Hint above the dock").size(Sp(12.0)),
                    DockArea(
                        "nested2",
                        Modifier::new()
                            .height(Dp(300.0))
                            .fill_max_width()
                            .border(Dp(1.0), Color::from_rgb(90, 90, 90), Dp(8.0))
                            .clip_rounded(Dp(8.0))
                            .test_tag("dock"),
                        st.clone(),
                        vec![
                            scroll_panel(1, "First", Color::from_rgb(255, 0, 0), "dock:q1"),
                            scroll_panel(2, "Second", Color::from_rgb(0, 0, 255), "dock:q2"),
                        ],
                        DockCallbacks::default(),
                    ),
                )),
            )
        });

        let red = Color::from_rgb(255, 0, 0);
        let blue = Color::from_rgb(0, 0, 255);
        assert!(
            panel_color_present(&ui, red),
            "first panel not painted initially"
        );

        let root_id = state.borrow().root.id;
        assert!(
            state.borrow_mut().dock_panel(root_id, DropZone::Left, 2),
            "dock_panel to the left edge failed"
        );
        ui.pump();

        let root_is_split = matches!(state.borrow().root.kind, DockKind::Split { .. });
        let rects_of = |color: Color| -> Vec<String> {
            ui.frame()
                .scene
                .nodes
                .iter()
                .filter_map(|node| match node {
                    SceneNode::Rect {
                        brush: Brush::Solid(c),
                        rect,
                        ..
                    } if *c == color => Some(format!(
                        "({:.0},{:.0} {:.0}x{:.0})",
                        rect.x, rect.y, rect.w, rect.h
                    )),
                    _ => None,
                })
                .collect()
        };
        let red_rects = rects_of(red);
        let blue_rects = rects_of(blue);
        assert!(
            panel_color_present(&ui, red) && panel_color_present(&ui, blue),
            "split panels not both painted after edge drop: red_rects={red_rects:?} \
             blue_rects={blue_rects:?} nodes={} root_is_split={root_is_split}",
            ui.frame().scene.nodes.len()
        );
    }

    #[test]
    fn split_with_bare_panels_paints_both() {
        use repose_ui::scroll::{ScrollArea, remember_scroll_state};

        let state = Rc::new(RefCell::new(DockState::new_with_tabs(vec![1, 2])));
        let st = state.clone();
        let ui = UiTest::new((400, 600), move || {
            ScrollArea(
                Modifier::new().fill_max_size(),
                remember_scroll_state("page3"),
                Column(Modifier::new().fill_max_width().gap(Dp(8.0))).child((
                    Text("Hint above the dock").size(Sp(12.0)),
                    DockArea(
                        "nested3",
                        Modifier::new()
                            .height(Dp(300.0))
                            .fill_max_width()
                            .border(Dp(1.0), Color::from_rgb(90, 90, 90), Dp(8.0))
                            .clip_rounded(Dp(8.0))
                            .test_tag("dock"),
                        st.clone(),
                        vec![
                            test_panel(1, "First", Color::from_rgb(255, 0, 0)),
                            test_panel(2, "Second", Color::from_rgb(0, 0, 255)),
                        ],
                        DockCallbacks::default(),
                    ),
                )),
            )
        });

        let red = Color::from_rgb(255, 0, 0);
        let blue = Color::from_rgb(0, 0, 255);
        assert!(
            panel_color_present(&ui, red),
            "first panel not painted initially"
        );

        let root_id = state.borrow().root.id;
        assert!(
            state.borrow_mut().dock_panel(root_id, DropZone::Left, 2),
            "dock_panel to the left edge failed"
        );
        ui.pump();

        let root_is_split = matches!(state.borrow().root.kind, DockKind::Split { .. });
        assert!(
            panel_color_present(&ui, red) && panel_color_present(&ui, blue),
            "bare split panels not both painted: red={} blue={} nodes={} root_is_split={root_is_split}",
            panel_color_present(&ui, red),
            panel_color_present(&ui, blue),
            ui.frame().scene.nodes.len()
        );
    }

    #[test]
    fn split_layout_variants() {
        use repose_ui::scroll::{ScrollArea, remember_scroll_state};

        let red = Color::from_rgb(255, 0, 0);
        let blue = Color::from_rgb(0, 0, 255);
        let mut diags: Vec<String> = Vec::new();

        {
            let state = Rc::new(RefCell::new(DockState::new_with_tabs(vec![1, 2])));
            let st = state.clone();
            let ui = UiTest::new((400, 300), move || {
                DockArea(
                    "var1",
                    Modifier::new().size(Dp(400.0), Dp(300.0)),
                    st.clone(),
                    vec![
                        test_panel(1, "First", Color::from_rgb(255, 0, 0)),
                        test_panel(2, "Second", Color::from_rgb(0, 0, 255)),
                    ],
                    DockCallbacks::default(),
                )
            });
            let root_id = state.borrow().root.id;
            assert!(state.borrow_mut().dock_panel(root_id, DropZone::Left, 2));
            ui.pump();
            diags.push(format!(
                "no-page-scroll split-after-first-frame: red={} blue={} nodes={}",
                panel_color_present(&ui, red),
                panel_color_present(&ui, blue),
                ui.frame().scene.nodes.len()
            ));
        }

        {
            let state = Rc::new(RefCell::new(DockState::new_with_tabs(vec![1, 2])));
            let root_id = state.borrow().root.id;
            assert!(state.borrow_mut().dock_panel(root_id, DropZone::Left, 2));
            let st = state.clone();
            let ui = UiTest::new((400, 600), move || {
                ScrollArea(
                    Modifier::new().fill_max_size(),
                    remember_scroll_state("page4"),
                    Column(Modifier::new().fill_max_width().gap(Dp(8.0))).child((
                        Text("Hint above the dock").size(Sp(12.0)),
                        DockArea(
                            "var2",
                            Modifier::new().height(Dp(300.0)).fill_max_width(),
                            st.clone(),
                            vec![
                                test_panel(1, "First", Color::from_rgb(255, 0, 0)),
                                test_panel(2, "Second", Color::from_rgb(0, 0, 255)),
                            ],
                            DockCallbacks::default(),
                        ),
                    )),
                )
            });
            diags.push(format!(
                "page-scroll split-before-first-frame: red={} blue={} nodes={}",
                panel_color_present(&ui, red),
                panel_color_present(&ui, blue),
                ui.frame().scene.nodes.len()
            ));
        }

        assert!(
            diags.iter().all(|d| d.contains("red=true blue=true")),
            "split variants failed:\n{}",
            diags.join("\n")
        );
    }
}
