#![allow(non_snake_case)]

use std::rc::Rc;

use repose_core::*;
use repose_ui::{Box, Row, TextStyle, ViewExt, ZStack, anim::animate_f32};

use super::l10n::{self, MaterialString};
use super::util::{
    apply_m3_clickable_without_indication, apply_tonal_elevation, icon_content_with_color,
};
use super::*;

/// Configuration for [`NavigationDrawer`].
#[derive(Clone, Debug)]
pub struct NavigationDrawerConfig {
    pub modifier: Modifier,
    pub container_color: Color,
    pub content_color: Color,
    pub scrim_color: Color,
    pub tonal_elevation: Dp,
    pub width: Dp,
    pub shape_radius: Dp,
    /// Whether dragging the drawer or its scrim moves it
    /// (Compose `gesturesEnabled`).
    pub gestures_enabled: bool,
    /// Window insets the drawer sheet respects (Compose `windowInsets`).
    pub window_insets: Option<repose_core::locals::WindowInsets>,
}

impl Default for NavigationDrawerConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            container_color: NavigationDrawerDefaults::container_color(),
            content_color: NavigationDrawerDefaults::content_color(),
            scrim_color: NavigationDrawerDefaults::scrim_color(),
            tonal_elevation: NavigationDrawerDefaults::TONAL_ELEVATION,
            width: NavigationDrawerDefaults::WIDTH,
            gestures_enabled: true,
            window_insets: None,
            shape_radius: NavigationDrawerDefaults::SHAPE_RADIUS,
        }
    }
}

/// State controlling drawer open/close.
pub struct DrawerState {
    visible: Signal<bool>,
    target: Signal<DrawerValue>,
    confirm_value_change: std::cell::RefCell<Option<Rc<dyn Fn(DrawerValue) -> bool>>>,
    id: u64,
}

/// Settled or requested drawer position (Compose `DrawerValue`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DrawerValue {
    #[default]
    Closed,
    Open,
}

impl DrawerState {
    pub fn new() -> Rc<Self> {
        Rc::new(Self {
            visible: signal(false),
            target: signal(DrawerValue::Closed),
            confirm_value_change: std::cell::RefCell::new(None),
            id: unique_component_id(),
        })
    }

    pub fn key(&self, suffix: &str) -> String {
        format!("drawer:{}_{}", self.id, suffix)
    }

    /// Gate every open/close transition (Compose `confirmValueChange`).
    pub fn set_confirm_value_change(&self, f: Rc<dyn Fn(DrawerValue) -> bool>) {
        *self.confirm_value_change.borrow_mut() = Some(f);
    }

    fn allows(&self, value: DrawerValue) -> bool {
        match self.confirm_value_change.borrow().as_ref() {
            Some(f) => f(value),
            None => true,
        }
    }

    pub fn is_open(&self) -> bool {
        self.visible.get()
    }

    pub fn is_closed(&self) -> bool {
        !self.visible.get()
    }

    /// The settled value (Compose `currentValue`).
    pub fn current_value(&self) -> DrawerValue {
        if self.visible.get() {
            DrawerValue::Open
        } else {
            DrawerValue::Closed
        }
    }

    /// The requested value (Compose `targetValue`).
    pub fn target_value(&self) -> DrawerValue {
        self.target.get()
    }

    /// Whether the drawer is still moving toward its target.
    pub fn is_animation_running(&self) -> bool {
        self.current_value() != self.target_value()
    }

    pub fn open(&self) {
        if self.allows(DrawerValue::Open) {
            self.target.set(DrawerValue::Open);
            self.visible.set_neq(true);
        }
    }

    pub fn close(&self) {
        if self.allows(DrawerValue::Closed) {
            self.target.set(DrawerValue::Closed);
            self.visible.set_neq(false);
        }
    }

    pub fn dismiss(&self) {
        self.close();
    }

    /// Jump to a value without the confirmation gate (Compose `snapTo`).
    pub fn snap_to(&self, value: DrawerValue) {
        self.target.set(value);
        self.visible.set_neq(value == DrawerValue::Open);
    }
}

fn drawer_closed_offset(config: &NavigationDrawerConfig, rtl: bool) -> Dp {
    let width = config
        .width
        .0
        .clamp(
            NavigationDrawerDefaults::MIN_WIDTH.0,
            NavigationDrawerDefaults::MAX_WIDTH.0,
        )
        .max(0.0);
    if rtl { Dp(width) } else { Dp(-width) }
}

/// A modal navigation drawer that slides in from the start edge with a scrim
/// overlay. While closed the drawer is not placed at all and the scrim drops
/// its label and hit target, so a hidden drawer cannot trap focus.
pub fn ModalNavigationDrawer(
    drawer_state: Rc<DrawerState>,
    drawer_content: View,
    content: View,
    config: NavigationDrawerConfig,
) -> View {
    let th = theme();
    let is_open = drawer_state.is_open();
    let rtl = locals::text_direction() == locals::TextDirection::Rtl;
    let closed = drawer_closed_offset(&config, rtl);
    let drag_x = remember_mutable_with_key(drawer_state.key("drag-x"), || 0.0f32);
    let drag_dirty = remember_mutable_with_key(drawer_state.key("drag-dirty"), || false);
    // Follow an in-flight drag: toward the closed edge only. `drag_x` is in
    // Dp because it is added straight to the drawer offset.
    let drag_shift = if is_open {
        let dx = *drag_x.get();
        if rtl {
            dx.clamp(0.0, closed.0.abs())
        } else {
            dx.clamp(-closed.0.abs(), 0.0)
        }
    } else {
        0.0
    };
    // The settle target includes the drag position, so releasing starts the
    // animation where the finger left the drawer instead of jumping back.
    let drawer_offset = animate_f32(
        drawer_state.key("modal-offset"),
        if is_open { 0.0 } else { closed.0 } + drag_shift,
        if is_open {
            th.motion.default_spatial
        } else {
            th.motion.fast_effects
        },
    );
    let effective_offset = drawer_offset;
    let openness = (1.0 - effective_offset.abs() / closed.0.abs().max(1.0)).clamp(0.0, 1.0);
    // Compose moves keyboard focus into the sheet when the drawer opens.
    let sheet_focus = remember_with_key(drawer_state.key("modal-focus"), FocusRequester::new);
    let sheet_focused = remember_mutable_with_key(drawer_state.key("modal-focused"), || false);
    let focused_yet = sheet_focused.with(|focused| *focused);
    if !is_open {
        sheet_focused.set(false);
    } else if !focused_yet && openness > 0.5 && sheet_focus.try_request_focus() {
        sheet_focused.set(true);
    }
    let drawer = if openness > 0.001 {
        let mut drawer_m = Modifier::new()
            .absolute()
            .inset(
                if rtl {
                    None
                } else {
                    Some(Dp(drawer_offset + drag_shift))
                },
                Some(Dp::ZERO),
                if rtl {
                    Some(Dp(-drawer_offset - drag_shift))
                } else {
                    None
                },
                Some(Dp::ZERO),
            )
            .fill_max_height()
            .width(config.width)
            .min_width(NavigationDrawerDefaults::MIN_WIDTH)
            .max_width(NavigationDrawerDefaults::MAX_WIDTH)
            .background(config.container_color)
            .clip_rounded_radii(if rtl {
                [config.shape_radius, Dp::ZERO, Dp::ZERO, config.shape_radius]
            } else {
                [Dp::ZERO, config.shape_radius, config.shape_radius, Dp::ZERO]
            })
            .padding_values({
                let insets = config
                    .window_insets
                    .unwrap_or_else(repose_core::locals::window_insets);
                PaddingValues {
                    left: Dp::ZERO,
                    right: Dp::ZERO,
                    top: Px(insets.top).to_dp(),
                    bottom: Px(insets.bottom).to_dp(),
                }
            })
            .focusable(true)
            .focus_requester((*sheet_focus).clone());
        drawer_m = apply_tonal_elevation(drawer_m, config.tonal_elevation, config.container_color);
        Some(Box(drawer_m).child(drawer_content))
    } else {
        None
    };
    let mut scrim_m = Modifier::new()
        .fill_max_size()
        .alpha(openness)
        .background(config.scrim_color);
    if is_open {
        let ds = drawer_state.clone();
        let scrim_source: Rc<MutableInteractionSource> = remember(MutableInteractionSource::new);
        scrim_m = apply_m3_clickable_without_indication(scrim_m, &scrim_source, true, move || {
            ds.dismiss()
        })
        .semantics(Semantics::new(Role::Button).with_label(l10n::get(MaterialString::CloseDrawer)));
    } else {
        scrim_m = scrim_m.hit_passthrough();
    }
    let on_drag = {
        let drag_x = drag_x.clone();
        let drag_dirty = drag_dirty.clone();
        move |delta: Vec2| {
            if is_open {
                drag_dirty.set(true);
                drag_x.update(|x| *x += Px(delta.x).to_dp().0);
            }
        }
    };
    let on_drag_end = {
        let drag_x = drag_x.clone();
        let drag_dirty = drag_dirty.clone();
        let ds = drawer_state.clone();
        move || {
            if !*drag_dirty.get() {
                return;
            }
            drag_dirty.set(false);
            let dx = *drag_x.get();
            drag_x.set(0.0);
            let closing = if rtl { dx } else { -dx };
            if closing > config.width.0 * 0.3 {
                ds.dismiss();
            }
        }
    };
    let on_drag = Rc::new(on_drag);
    let on_drag_end = Rc::new(on_drag_end);
    let gestures_enabled = config.gestures_enabled;
    let apply_drag = {
        let on_drag = on_drag.clone();
        let on_drag_end = on_drag_end.clone();
        move |m: Modifier| {
            if !gestures_enabled {
                return m;
            }
            m.draggable_with_end(
                {
                    let on_drag = on_drag.clone();
                    move |d| on_drag(d)
                },
                {
                    let on_drag_end = on_drag_end.clone();
                    move || on_drag_end()
                },
            )
        }
    };
    let mut children: Vec<View> = vec![
        Box(Modifier::new().fill_max_size()).child(content),
        Box(apply_drag(scrim_m)).child(Box(Modifier::new())),
    ];
    if let Some(drawer) = drawer {
        children.push(Box(apply_drag(Modifier::new())).child(drawer));
    }
    let key_state = drawer_state.clone();
    ZStack(Modifier::new().fill_max_size().on_key_event(move |ev| {
        if ev.key == Key::Escape && key_state.is_open() {
            key_state.dismiss();
            true
        } else {
            false
        }
    }))
    .with_children(children)
}

/// M3 Dismissible Navigation Drawer - slides alongside content without scrim.
/// Uses [`DrawerState`] to control open/close. The content shifts by the
/// drawer's width as it opens, matching Compose's push behaviour.
pub fn DismissibleNavigationDrawer(
    drawer_state: Rc<DrawerState>,
    drawer_content: View,
    content: View,
    mut config: NavigationDrawerConfig,
) -> View {
    let th = theme();
    config.shape_radius = Dp::ZERO;
    if config.container_color == NavigationDrawerDefaults::container_color() {
        config.container_color = th.surface;
    }
    let is_open = drawer_state.is_open();
    let rtl = locals::text_direction() == locals::TextDirection::Rtl;
    let closed = drawer_closed_offset(&config, rtl);
    let drawer_offset = animate_f32(
        drawer_state.key("dismissible-offset"),
        if is_open { 0.0 } else { closed.0 },
        if is_open {
            th.motion.default_spatial
        } else {
            th.motion.fast_effects
        },
    );
    // Content is pushed aside by however much of the drawer is on screen,
    // never by more: when closed the drawer sits fully off-screen.
    let content_shift = Dp((closed.0.abs() - drawer_offset.abs()).max(0.0));
    let sheet_focus = remember_with_key(drawer_state.key("dismissible-focus"), FocusRequester::new);
    let sheet_focused =
        remember_mutable_with_key(drawer_state.key("dismissible-focused"), || false);
    let focused_yet = sheet_focused.with(|focused| *focused);
    if !is_open {
        sheet_focused.set(false);
    } else if !focused_yet && sheet_focus.try_request_focus() {
        sheet_focused.set(true);
    }
    let mut drawer_m = Modifier::new()
        .absolute()
        .inset(
            if rtl { None } else { Some(Dp(drawer_offset)) },
            Some(Dp::ZERO),
            if rtl { Some(Dp(-drawer_offset)) } else { None },
            Some(Dp::ZERO),
        )
        .fill_max_height()
        .width(config.width)
        .min_width(NavigationDrawerDefaults::MIN_WIDTH)
        .max_width(NavigationDrawerDefaults::MAX_WIDTH)
        .background(config.container_color)
        .focusable(true)
        .focus_requester((*sheet_focus).clone());
    drawer_m = apply_tonal_elevation(drawer_m, config.tonal_elevation, config.container_color);
    ZStack(Modifier::new().fill_max_size()).child((
        // Translate, don't pad: padding reflows the content on every frame.
        Box(Modifier::new().fill_max_size().translate(
            if rtl {
                -content_shift.0
            } else {
                content_shift.0
            },
            0.0,
        ))
        .child(content),
        Box(drawer_m).child(drawer_content),
    ))
}

/// M3 Permanent Navigation Drawer - always visible alongside content.
pub fn PermanentNavigationDrawer(
    drawer_content: View,
    content: View,
    mut config: NavigationDrawerConfig,
) -> View {
    if config.container_color == NavigationDrawerDefaults::container_color() {
        config.container_color = theme().surface;
    }
    Row(Modifier::new().fill_max_size()).child((
        Box(Modifier::new()
            .width(config.width)
            .min_width(NavigationDrawerDefaults::MIN_WIDTH)
            .max_width(NavigationDrawerDefaults::MAX_WIDTH)
            .fill_max_height()
            .background(config.container_color))
        .child(
            Box(Modifier::new())
                .color(config.content_color)
                .child(drawer_content),
        ),
        Box(Modifier::new().weight(1.0).fill_max_height()).child(content),
    ))
}

/// A destination entry inside a NavigationDrawer.
#[derive(Clone)]
pub struct NavigationDrawerItemConfig {
    pub modifier: Modifier,
    pub icon: Option<View>,
    pub badge: Option<View>,
    pub enabled: bool,
    pub shape_radius: Dp,
    pub interaction_source: Option<MutableInteractionSource>,
    pub selected_container_color: Color,
    pub unselected_container_color: Color,
    pub selected_icon_color: Color,
    pub selected_label_color: Color,
    pub unselected_icon_color: Color,
    pub unselected_label_color: Color,
    pub disabled_container_color: Color,
    pub disabled_icon_color: Color,
    pub disabled_label_color: Color,
}

impl Default for NavigationDrawerItemConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            icon: None,
            badge: None,
            enabled: true,
            shape_radius: repose_core::locals::theme().shapes.extra_large,
            interaction_source: None,
            selected_container_color: NavigationDrawerDefaults::item_selected_container_color(),
            unselected_container_color: NavigationDrawerDefaults::item_unselected_container_color(),
            selected_icon_color: NavigationDrawerDefaults::item_selected_icon_color(),
            selected_label_color: NavigationDrawerDefaults::item_selected_label_color(),
            unselected_icon_color: NavigationDrawerDefaults::item_unselected_icon_color(),
            unselected_label_color: NavigationDrawerDefaults::item_unselected_label_color(),
            disabled_container_color: NavigationDrawerDefaults::item_disabled_container_color(),
            disabled_icon_color: NavigationDrawerDefaults::item_disabled_icon_color(),
            disabled_label_color: NavigationDrawerDefaults::item_disabled_label_color(),
        }
    }
}

pub fn NavigationDrawerItem(
    label: View,
    selected: bool,
    on_click: impl Fn() + 'static,
    config: NavigationDrawerItemConfig,
) -> View {
    let th = theme();
    let bg = if !config.enabled {
        config.disabled_container_color
    } else if selected {
        config.selected_container_color
    } else {
        config.unselected_container_color
    };
    let fg_icon = if !config.enabled {
        config.disabled_icon_color
    } else if selected {
        config.selected_icon_color
    } else {
        config.unselected_icon_color
    };
    let fg_label = if !config.enabled {
        config.disabled_label_color
    } else if selected {
        config.selected_label_color
    } else {
        config.unselected_label_color
    };
    let fg = fg_icon;

    let nd_source: Rc<MutableInteractionSource> = config
        .interaction_source
        .clone()
        .map(Rc::new)
        .unwrap_or_else(|| remember(MutableInteractionSource::new));

    let mut m = Modifier::new()
        .fill_max_width()
        .min_height(Dp(56.0))
        .content_alignment(Alignment::Center)
        .semantics(Semantics::new(Role::Tab).with_selected(selected))
        .background(bg)
        .clip_rounded(config.shape_radius)
        .interaction_source(&nd_source)
        .indication(crate::ripple::ripple(crate::ripple::RippleConfig {
            color: Some(fg),
            bounded: true,
            ..Default::default()
        }))
        .then(config.modifier);

    if config.enabled {
        m = m.clickable().on_click(on_click);
    } else {
        m = m.enabled(false);
    }

    let mut children: Vec<View> = Vec::new();
    if let Some(icon) = config.icon {
        children.push(icon_content_with_color(fg, icon));
        children.push(Box(Modifier::new().width(Dp(12.0)).height(Dp(1.0))));
    }
    children.push(Box(Modifier::new().weight(1.0)).child(icon_content_with_color(fg_label, label)));
    if let Some(badge) = config.badge {
        children.push(Box(Modifier::new().width(Dp(12.0)).height(Dp(1.0))));
        children.push(icon_content_with_color(fg, badge));
    }
    Box(m).child(
        Row(Modifier::new()
            .fill_max_width()
            .align_items(AlignItems::CENTER)
            .padding_values(PaddingValues {
                left: Dp(16.0),
                right: Dp(24.0),
                top: Dp(0.0),
                bottom: Dp(0.0),
            }))
        .with_children(children),
    )
}

pub fn ModalDrawerSheet(modifier: Modifier, content: View) -> View {
    let th = theme();
    let rtl = locals::text_direction() == locals::TextDirection::Rtl;
    let radius = NavigationDrawerDefaults::SHAPE_RADIUS;
    Box(Modifier::new()
        .fill_max_height()
        .width(NavigationDrawerDefaults::WIDTH)
        .min_width(NavigationDrawerDefaults::MIN_WIDTH)
        .max_width(NavigationDrawerDefaults::MAX_WIDTH)
        .background(NavigationDrawerDefaults::container_color())
        .clip_rounded_radii(if rtl {
            [radius, Dp::ZERO, Dp::ZERO, radius]
        } else {
            [Dp::ZERO, radius, radius, Dp::ZERO]
        })
        .then(modifier)
        .semantics(
            Semantics::new(Role::Dialog).with_pane_title(l10n::get(MaterialString::NavigationMenu)),
        ))
    .child(repose_ui::tint_content(content, th.on_surface_variant))
}

pub fn DismissibleDrawerSheet(modifier: Modifier, content: View) -> View {
    let th = theme();
    Box(Modifier::new()
        .fill_max_height()
        .width(NavigationDrawerDefaults::WIDTH)
        .min_width(NavigationDrawerDefaults::MIN_WIDTH)
        .max_width(NavigationDrawerDefaults::MAX_WIDTH)
        .background(th.surface)
        .then(modifier)
        .semantics(
            Semantics::new(Role::Dialog).with_pane_title(l10n::get(MaterialString::NavigationMenu)),
        ))
    .child(repose_ui::tint_content(content, th.on_surface_variant))
}

pub fn PermanentDrawerSheet(modifier: Modifier, content: View) -> View {
    DismissibleDrawerSheet(modifier, content)
}

#[cfg(test)]
mod tests {
    use super::*;
    use repose_ui_test::UiTest;

    fn focused_tag(ui: &UiTest, tag: &str) -> bool {
        ui.frame()
            .semantics_nodes
            .iter()
            .any(|node| node.test_tag.as_deref() == Some(tag) && node.focused)
    }

    #[test]
    fn opening_the_modal_drawer_moves_focus_into_it() {
        let state = DrawerState::new();
        let opener = state.clone();
        let ui = UiTest::new((400, 300), move || {
            ModalNavigationDrawer(
                state.clone(),
                Column(Modifier::new()).child(Box(Modifier::new()
                    .size(Dp(80.0), Dp(48.0))
                    .focusable(true)
                    .test_tag("inside"))),
                Box(Modifier::new().fill_max_size()).child(Box(Modifier::new()
                    .size(Dp(80.0), Dp(48.0))
                    .focusable(true)
                    .test_tag("outside"))),
                NavigationDrawerConfig::default(),
            )
        });
        ui.press_key(Key::Tab);
        assert!(
            focused_tag(&ui, "outside"),
            "closed drawer leaves the page first"
        );
        opener.open();
        ui.advance_frames(40);
        let frame = ui.frame();
        let inside = frame
            .semantics_nodes
            .iter()
            .find(|node| node.test_tag.as_deref() == Some("inside"))
            .expect("drawer content")
            .id;
        let mut subtree = vec![];
        let mut current = Some(inside);
        while let Some(id) = current {
            subtree.push(id);
            current = frame
                .hit_regions
                .iter()
                .find(|hit| hit.id == id)
                .and_then(|hit| hit.parent);
        }
        assert!(
            frame
                .focus_chain
                .iter()
                .any(|focused| subtree.contains(focused)),
            "an opening drawer takes keyboard focus: chain {:?} subtree {subtree:?}",
            frame.focus_chain
        );
        ui.press_key(Key::Tab);
        assert!(
            focused_tag(&ui, "inside"),
            "tabbing enters the drawer content"
        );
    }
}
