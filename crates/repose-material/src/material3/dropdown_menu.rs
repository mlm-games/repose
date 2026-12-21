#![allow(non_snake_case)]

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicU64, Ordering};

static DD_ITEM_COUNTER: AtomicU64 = AtomicU64::new(0);

use repose_core::timer::{TimerHandle, delay};
use repose_core::*;
use repose_ui::anim_ext::{
    AnimatedVisibility, AnimatedVisibilityConfig, EnterTransition, ExitTransition, fadeIn, fadeOut,
};
use repose_ui::{
    Box, Column, Row, Text, TextStyle, ViewExt, ZStack, anim::animate_f32_from,
    overlay::OverlayGuard, overlay::ambient_overlay,
};
use web_time::Duration;

use super::l10n::{self, MaterialString};
use super::util::apply_tonal_elevation;
use super::*;
use crate::{Icon, Symbol};

/// Configuration for [`DropdownMenu`].
#[derive(Clone, Debug)]
pub struct DropdownMenuConfig {
    pub container_color: Color,
    pub item_text_color: Color,
    pub disabled_item_text_color: Color,
    pub leading_icon_color: Color,
    pub trailing_icon_color: Color,
    pub disabled_leading_icon_color: Color,
    pub disabled_trailing_icon_color: Color,
    pub divider_color: Color,
    pub min_width: Dp,
    pub item_height: Dp,
    pub max_width: Dp,
    pub shadow_elevation: Option<Dp>,
    pub tonal_elevation: Dp,
    pub border: Option<(Dp, Color, Dp)>,
    pub shape_radius: Option<Dp>,
    pub offset_x: Dp,
    pub offset_y: Dp,
    pub vertical_margin: Dp,
    /// Size the popup to the anchor's width (Compose `ExposedDropdownMenu`'s
    /// `matchAnchorWidth`).
    pub match_anchor_width: bool,
}

impl Default for DropdownMenuConfig {
    fn default() -> Self {
        Self {
            container_color: DropdownMenuDefaults::container_color(),
            item_text_color: DropdownMenuDefaults::item_text_color(),
            disabled_item_text_color: DropdownMenuDefaults::disabled_item_text_color(),
            leading_icon_color: DropdownMenuDefaults::leading_icon_color(),
            trailing_icon_color: DropdownMenuDefaults::trailing_icon_color(),
            disabled_leading_icon_color: DropdownMenuDefaults::disabled_leading_icon_color(),
            disabled_trailing_icon_color: DropdownMenuDefaults::disabled_trailing_icon_color(),
            divider_color: DropdownMenuDefaults::divider_color(),
            min_width: DropdownMenuDefaults::MIN_WIDTH,
            item_height: DropdownMenuDefaults::ITEM_HEIGHT,
            max_width: DropdownMenuDefaults::MAX_WIDTH,
            shadow_elevation: None,
            tonal_elevation: Dp::ZERO,
            border: None,
            shape_radius: None,
            offset_x: Dp::ZERO,
            offset_y: Dp::ZERO,
            vertical_margin: DropdownMenuDefaults::VERTICAL_MARGIN,
            match_anchor_width: false,
        }
    }
}

/// A single item inside a `DropdownMenu`.
#[derive(Clone)]
pub struct DropdownMenuItem {
    pub text: String,
    pub leading_icon: Option<View>,
    pub selected_leading_icon: Option<View>,
    pub trailing_icon: Option<View>,
    pub on_click: Rc<dyn Fn()>,
    pub enabled: bool,
    pub selected: bool,
    /// Semantics role; `None` means an ordinary button.
    pub role: Option<Role>,
}

impl DropdownMenuItem {
    pub fn new(text: impl Into<String>, on_click: impl Fn() + 'static) -> Self {
        Self {
            text: text.into(),
            leading_icon: None,
            selected_leading_icon: None,
            trailing_icon: None,
            on_click: Rc::new(on_click),
            enabled: true,
            selected: false,
            role: None,
        }
    }

    /// Compose `CheckableDropdownMenuItem`: a checkbox item that toggles.
    pub fn checkable(
        text: impl Into<String>,
        checked: bool,
        on_checked_change: impl Fn(bool) + 'static,
        checked_leading_icon: Option<View>,
    ) -> Self {
        Self {
            role: Some(Role::Checkbox),
            selected: checked,
            selected_leading_icon: checked_leading_icon,
            on_click: Rc::new(move || on_checked_change(!checked)),
            ..Self::new(text, || {})
        }
    }

    /// Compose `SelectableDropdownMenuItem`: a radio item.
    pub fn selectable(
        text: impl Into<String>,
        selected: bool,
        on_click: impl Fn() + 'static,
        selected_leading_icon: Option<View>,
    ) -> Self {
        Self {
            role: Some(Role::RadioButton),
            selected,
            selected_leading_icon,
            ..Self::new(text, on_click)
        }
    }

    pub fn leading_icon(mut self, icon: View) -> Self {
        self.leading_icon = Some(icon);
        self
    }

    pub fn selected_leading_icon(mut self, icon: View) -> Self {
        self.selected_leading_icon = Some(icon);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn trailing_icon(mut self, icon: View) -> Self {
        self.trailing_icon = Some(icon);
        self
    }

    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }
}

/// A menu divider line.
pub struct MenuDivider;

/// State for controlling `DropdownMenu` visibility.
pub struct MenuState {
    visible: Signal<bool>,
    anchor: Signal<Option<Vec2>>,
}

impl Default for MenuState {
    fn default() -> Self {
        Self::new()
    }
}

impl MenuState {
    pub fn new() -> Self {
        Self {
            visible: signal(false),
            anchor: signal(None),
        }
    }

    pub fn is_open(&self) -> bool {
        self.visible.get()
    }

    /// Open anchored to the trigger element's measured rect.
    pub fn open(&self) {
        self.anchor.set(None);
        self.visible.set(true);
    }

    /// Open anchored at an explicit window-space position in Dp
    /// (e.g. a cursor position: `px_to_dp` the event's
    /// `position_in_window()` first, since pointer positions are physical
    /// pixels). Takes precedence over the trigger rect while set.
    pub fn open_at(&self, screen_pos: Vec2) {
        self.anchor.set(Some(screen_pos));
        self.visible.set(true);
    }

    pub fn dismiss(&self) {
        self.visible.set(false);
    }
}

const DDM_SCALE_FROM: f32 = 0.8;
const DDM_VERTICAL_PADDING: Dp = Dp(8.0);
const DDM_ITEM_H_PAD: Dp = Dp(12.0);
const DDM_ITEM_MIN_HEIGHT: Dp = Dp(48.0);
const DDM_MIN_OPEN_HEIGHT: Dp = Dp(48.0);
const DDM_ROOT_SCRIM_Z: f32 = 1000.0;
const DDM_CARD_Z: f32 = 1001.0;
const DDM_SUBMENU_SCRIM_Z: f32 = 1003.0;
const DDM_SUBMENU_CARD_Z: f32 = 1004.0;
/// Hit layer for everything inside the card. Must stay above the card and the
/// scrims, whose `on_scroll` barriers swallow the delta otherwise, so the
/// items scroller stays the first scroll consumer under the pointer.
const DDM_CONTENT_Z: f32 = 1005.0;
const DDM_SUBMENU_ARROW: Symbol = Symbol::new("chevron_right", '\u{E5CC}');

/// Either a menu item, a divider, or a nested submenu.
#[allow(clippy::large_enum_variant)]
#[derive(Clone)]
pub enum DropdownMenuEntry {
    Item(DropdownMenuItem),
    Divider,
    Submenu(DropdownMenuSubmenu),
    /// Arbitrary menu content, e.g. a `ButtonGroup` overflow entry or a
    /// custom `DropdownMenuItem`-shaped row.
    Custom(View),
    /// Items sharing one rounded container with an optional title
    /// (Compose `DropdownMenuGroup`).
    Group(DropdownMenuGroup),
}

/// A labelled group of menu items rendered in one rounded container.
#[derive(Clone)]
pub struct DropdownMenuGroup {
    pub title: Option<View>,
    pub items: Vec<DropdownMenuItem>,
    pub container_color: Color,
    pub shape_radius: Dp,
    pub content_padding: PaddingValues,
}

impl DropdownMenuGroup {
    pub fn new(items: Vec<DropdownMenuItem>) -> Self {
        Self {
            title: None,
            items,
            container_color: DropdownMenuDefaults::container_color(),
            shape_radius: theme().shapes.large,
            content_padding: PaddingValues {
                left: Dp::ZERO,
                right: Dp::ZERO,
                top: Dp(8.0),
                bottom: Dp(8.0),
            },
        }
    }

    pub fn title(mut self, title: View) -> Self {
        self.title = Some(title);
        self
    }

    pub fn container_color(mut self, color: Color) -> Self {
        self.container_color = color;
        self
    }

    pub fn shape_radius(mut self, radius: Dp) -> Self {
        self.shape_radius = radius;
        self
    }
}

/// A labelled group of entries rendered in a cascading popup anchored to
/// its header row.
#[derive(Clone)]
pub struct DropdownMenuSubmenu {
    pub text: String,
    pub enabled: bool,
    pub children: Vec<DropdownMenuEntry>,
}

impl DropdownMenuSubmenu {
    pub fn new(text: impl Into<String>, children: Vec<DropdownMenuEntry>) -> Self {
        Self {
            text: text.into(),
            enabled: true,
            children,
        }
    }

    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }
}

/// M3 Dropdown Menu anchored to a trigger element.
///
/// Renders as a single overlay entry with a transparent full-screen scrim and
/// positioned card, matching Compose's Popup behavior. The card is bounded in
/// height so vertical_scroll activates when content overflows.
///
/// Renders into the ambient overlay layer installed by the runtime.
pub fn DropdownMenu(
    state: Rc<MenuState>,
    modifier: Modifier,
    trigger: View,
    items: Vec<DropdownMenuEntry>,
    config: DropdownMenuConfig,
) -> View {
    let overlay = ambient_overlay();
    let th = theme();
    let ddm_id = remember(unique_component_id);
    let overlay_guard = remember_with_key(format!("ddm_oguard_{ddm_id}"), || {
        RefCell::new(None::<OverlayGuard>)
    });
    let trigger_rect = remember_state_with_key(format!("ddm_tr_{ddm_id}"), || None::<Rect>);
    let scroll_state: Rc<ScrollState> =
        remember_with_key(format!("ddm_scroll_{ddm_id}"), ScrollState::new);
    let root_popup_size = remember_state_with_key(format!("ddm_popup_size_{ddm_id}"), || {
        repose_core::Vec2 { x: 0.0, y: 0.0 }
    });
    let submenu_open = remember_state_with_key(format!("ddm_subopen_{ddm_id}"), || None::<String>);
    let submenu_anchor_rects = remember_state_with_key(
        format!("ddm_subanchor_{ddm_id}"),
        HashMap::<String, Rect>::new,
    );
    let submenu_popup_widths = remember_state_with_key(
        format!("ddm_subpopup_{ddm_id}"),
        HashMap::<String, f32>::new,
    );
    let submenu_guards = remember_state_with_key(
        format!("ddm_subguards_{ddm_id}"),
        HashMap::<String, OverlayGuard>::new,
    );
    let submenu_hovered =
        remember_state_with_key(format!("ddm_subhover_{ddm_id}"), || None::<String>);
    let submenu_popup_hovered: Rc<Cell<bool>> =
        remember_with_key(format!("ddm_subpopup_hover_{ddm_id}"), || Cell::new(false));
    let submenu_hover_timer = remember_state_with_key(
        format!("ddm_subhover_timer_{ddm_id}"),
        || None::<TimerHandle>,
    );
    let submenu_latched =
        remember_state_with_key(format!("ddm_sublatched_{ddm_id}"), || None::<String>);

    let current_items = remember_state_with_key(format!("ddm_items_{ddm_id}"), Vec::new);
    *current_items.borrow_mut() = items;
    let current_config = remember_state_with_key(format!("ddm_cfg_{ddm_id}"), || config.clone());
    *current_config.borrow_mut() = config;

    let mut trigger = trigger;
    let positioned = trigger.modifier.on_globally_positioned.take();
    trigger.modifier = trigger.modifier.on_globally_positioned({
        let tr = trigger_rect.clone();
        move |rect| {
            if let Some(callback) = &positioned {
                callback(rect);
            }
            let rect = super::util::rect_px_to_dp(rect);
            let changed = tr.borrow().as_ref() != Some(&rect);
            if changed {
                *tr.borrow_mut() = Some(rect);
                request_frame();
            }
        }
    });

    let anim = remember_state_with_key(format!("ddm_anim_{ddm_id}"), || {
        AnimatedValue::new(0.0, theme().motion.fast_spatial)
    });
    let anim_alpha = remember_state_with_key(format!("ddm_anim_alpha_{ddm_id}"), || {
        AnimatedValue::new(0.0, theme().motion.fast_effects)
    });
    let last_target = remember_state_with_key(format!("ddm_lt_{ddm_id}"), || f32::NAN);
    let anim_target = if state.is_open() { 1.0 } else { 0.0 };

    {
        let mut a = anim.borrow_mut();
        let mut alpha_a = anim_alpha.borrow_mut();
        let mut lt = last_target.borrow_mut();
        if lt.is_nan() || (*lt - anim_target).abs() > 1e-6 {
            a.set_target(anim_target);
            alpha_a.set_target(anim_target);
            *lt = anim_target;
        }
        drop(lt);
        let scale_still = a.update();
        let alpha_still = alpha_a.update();
        if scale_still || alpha_still {
            request_frame();
        }
    }

    let progress = *anim.borrow().get();
    let menu_visible = state.is_open() || progress > 0.01;
    if !state.is_open() {
        submenu_open.borrow_mut().take();
        submenu_anchor_rects.borrow_mut().clear();
        *root_popup_size.borrow_mut() = repose_core::Vec2 { x: 0.0, y: 0.0 };
        submenu_popup_widths.borrow_mut().clear();
        submenu_guards.borrow_mut().clear();
        submenu_hovered.borrow_mut().take();
        submenu_latched.borrow_mut().take();
        submenu_popup_hovered.set(false);
        submenu_hover_timer.borrow_mut().take();
    }

    if menu_visible {
        if overlay_guard.borrow().is_none()
            && let Some(overlay) = overlay.clone()
        {
            let anim = anim.clone();
            let anim_alpha = anim_alpha.clone();
            let current_items = current_items.clone();
            let state = state.clone();
            let current_config = current_config.clone();
            let trigger_rect = trigger_rect.clone();
            let scroll_state = scroll_state.clone();
            let root_popup_size = root_popup_size.clone();
            let submenu_open = submenu_open.clone();
            let submenu_anchor_rects = submenu_anchor_rects.clone();
            let submenu_popup_widths = submenu_popup_widths.clone();
            let submenu_guards = submenu_guards.clone();
            let submenu_hovered = submenu_hovered.clone();
            let submenu_popup_hovered = submenu_popup_hovered.clone();
            let submenu_hover_timer = submenu_hover_timer.clone();
            let submenu_latched = submenu_latched.clone();
            let back_state = state.clone();

            *overlay_guard.borrow_mut() = Some(overlay.show_guard_with_back(
                Rc::new(move || {
                    let items = current_items.borrow().clone();
                    let config = current_config.borrow().clone();
                    let p = *anim.borrow().get();
                    let scale = DDM_SCALE_FROM + (1.0 - DDM_SCALE_FROM) * p;
                    let alpha = *anim_alpha.borrow().get();

                    let explicit_anchor = state.anchor.get();
                    // The trigger rect arrives from the paint pass, so on the
                    // first frame a menu is open it may not be measured yet.
                    // Falling back to a default rect drew the card at the
                    // window origin for that frame; wait for the measurement.
                    let Some(rect) = explicit_anchor
                        .map(|pos| Rect {
                            x: pos.x,
                            y: pos.y,
                            w: 1.0,
                            h: 1.0,
                        })
                        .or_else(|| *trigger_rect.borrow())
                    else {
                        return Box(Modifier::new());
                    };
                    let win_w = get_window_container_width();
                    let win_h = get_window_container_height();
                    let horizontal_margin = DropdownMenuDefaults::HORIZONTAL_MARGIN.0;
                    let vertical_margin = config.vertical_margin.0;

                    let space_below =
                        (win_h - vertical_margin) - (rect.y + rect.h + config.offset_y.0);
                    let space_above = rect.y + config.offset_y.0 - vertical_margin;

                    let estimated_h = estimate_dropdown_height(&items, &config)
                        .min(space_below.max(space_above))
                        .max(DDM_MIN_OPEN_HEIGHT.0);
                    let place_below = space_below >= estimated_h
                        || (space_above < estimated_h && space_below >= space_above);
                    let available_height = (if place_below {
                        space_below
                    } else {
                        space_above
                    })
                    .max(48.0);

                    // Keep the card on-screen horizontally (cursor menus near
                    // the right edge used to overflow off-window).
                    let viewport_width = (win_w - horizontal_margin * 2.0).max(1.0);
                    let constrained_min = config.min_width.0.min(viewport_width);
                    let constrained_width =
                        config.max_width.0.min(viewport_width).max(constrained_min);
                    let mut adjusted_config = config.clone();
                    adjusted_config.min_width = Dp(constrained_min);
                    adjusted_config.max_width = Dp(constrained_width);
                    if config.match_anchor_width && rect.w > 1.0 {
                        let anchor_w = Dp(rect.w).min(Dp(viewport_width)).max(Dp(1.0));
                        adjusted_config.min_width = anchor_w;
                        adjusted_config.max_width = anchor_w;
                    }
                    // The popup width for positioning must already include the
                    // anchor-matched width, or the first frame is placed off.
                    let measured_width = root_popup_size.borrow().x;
                    let menu_w = if measured_width > 0.0 {
                        measured_width
                    } else {
                        adjusted_config.min_width.0.max(1.0)
                    };
                    let rtl = repose_core::locals::text_direction()
                        == repose_core::locals::TextDirection::Rtl;
                    let raw_x = if rtl {
                        rect.x + rect.w - menu_w - config.offset_x.0
                    } else {
                        rect.x + config.offset_x.0
                    };
                    let popup_x = raw_x.clamp(
                        horizontal_margin,
                        (win_w - horizontal_margin - menu_w).max(horizontal_margin),
                    );

                    let content = render_dropdown_menu_content(
                        &th,
                        &items,
                        state.clone(),
                        &adjusted_config,
                        scroll_state.clone(),
                        submenu_open.clone(),
                        submenu_anchor_rects.clone(),
                        submenu_popup_widths.clone(),
                        submenu_guards.clone(),
                        submenu_hovered.clone(),
                        submenu_popup_hovered.clone(),
                        submenu_hover_timer.clone(),
                        submenu_latched.clone(),
                        available_height,
                        *ddm_id,
                    );

                    let transform_origin_y = if place_below { 0.0 } else { 1.0 };
                    let pivot_x = if menu_w > 0.0 {
                        (((rect.x + rect.w * 0.5) - popup_x) / menu_w).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };

                    let mut offset_modifier = Modifier::new();
                    if place_below {
                        offset_modifier = offset_modifier.inset(
                            Some(Dp(popup_x)),
                            Some(Dp(rect.y + rect.h + config.offset_y.0)),
                            None,
                            None,
                        );
                    } else {
                        let menu_bottom_y = rect.y + config.offset_y.0;
                        let offset_bottom = (win_h - menu_bottom_y).max(0.0);
                        offset_modifier = offset_modifier.inset(
                            Some(Dp(popup_x)),
                            None,
                            None,
                            Some(Dp(offset_bottom)),
                        );
                    }

                    let mut menu_modifier = offset_modifier
                        .absolute()
                        .z_index(DDM_CARD_Z)
                        .scale(scale)
                        .alpha(alpha)
                        .transform_origin(pivot_x, transform_origin_y);
                    let popup_size = root_popup_size.clone();
                    menu_modifier = menu_modifier.on_size_changed(move |size| {
                        let size = super::util::measured_size_dp(size);
                        if *popup_size.borrow() != size {
                            *popup_size.borrow_mut() = size;
                            request_frame();
                        }
                    });
                    let menu = Box(menu_modifier).child(content);

                    let scrim = Box(Modifier::new()
                        .z_index(DDM_ROOT_SCRIM_Z)
                        .fill_max_size()
                        .focusable(false)
                        .input_blocker()
                        .on_scroll(|_| Vec2::ZERO)
                        .on_click({
                            let state = state.clone();
                            let submenu_open = submenu_open.clone();
                            let submenu_hovered = submenu_hovered.clone();
                            let submenu_popup_hovered = submenu_popup_hovered.clone();
                            let submenu_hover_timer = submenu_hover_timer.clone();
                            let submenu_latched = submenu_latched.clone();
                            move || {
                                let has_child = submenu_open.borrow().is_some();
                                if has_child {
                                    submenu_open.borrow_mut().take();
                                    submenu_hovered.borrow_mut().take();
                                    submenu_latched.borrow_mut().take();
                                    submenu_popup_hovered.set(false);
                                    submenu_hover_timer.borrow_mut().take();
                                    request_frame();
                                } else {
                                    state.dismiss();
                                }
                            }
                        }));

                    ZStack(Modifier::new().fill_max_size().absolute()).child((scrim, menu))
                }),
                repose_ui::overlay::OverlayHandle::MODAL_Z_INDEX,
                false,
                Rc::new(move || {
                    back_state.dismiss();
                    true
                }),
            ));
        }
    } else {
        *overlay_guard.borrow_mut() = None;
    }

    Box(modifier).child(trigger)
}

fn estimate_dropdown_height(items: &[DropdownMenuEntry], config: &DropdownMenuConfig) -> f32 {
    let mut h = 2.0 * DDM_VERTICAL_PADDING.0;
    for entry in items {
        match entry {
            DropdownMenuEntry::Item(_) | DropdownMenuEntry::Submenu(_) => {
                h += config.item_height.max(DDM_ITEM_MIN_HEIGHT).0;
            }
            DropdownMenuEntry::Custom(view) => {
                let mut engine = repose_ui::layout::LayoutEngine::new();
                let (_, h_px) =
                    engine.intrinsic_size(view, repose_ui::layout::IntrinsicSizeMode::MaxContent);
                h += Px(h_px).to_dp().0.max(DDM_ITEM_MIN_HEIGHT.0);
            }
            DropdownMenuEntry::Group(group) => {
                h += group.items.len() as f32 * config.item_height.max(DDM_ITEM_MIN_HEIGHT).0
                    + group.content_padding.top.0
                    + group.content_padding.bottom.0
                    + 4.0
                    + if group.title.is_some() { 24.0 } else { 0.0 };
            }
            DropdownMenuEntry::Divider => h += 1.0 + 2.0 * 2.0,
        }
    }
    h
}

/// Window-space placement of a cascading submenu: its top-left corner and the
/// card height budget it gets. `est_h` must be the content's natural height: a
/// measured height feeds the budget back into the fit test and the card
/// oscillates between two sizes every frame.
fn place_submenu_popup(
    anchor: Rect,
    config: &DropdownMenuConfig,
    win_w: f32,
    win_h: f32,
    menu_w: f32,
    est_h: f32,
    horizontal_margin: f32,
) -> (f32, f32, f32) {
    let vertical_margin = config.vertical_margin.0;
    let menu_w = menu_w.min((win_w - horizontal_margin * 2.0).max(1.0));
    let rtl = repose_core::locals::text_direction() == repose_core::locals::TextDirection::Rtl;
    let after = anchor.x + anchor.w + config.offset_x.0;
    let before = anchor.x - menu_w - config.offset_x.0;
    let max_x = (win_w - horizontal_margin - menu_w).max(horizontal_margin);
    // The submenu opens toward the end edge: right in LTR, left in RTL.
    let x = if rtl {
        if before >= horizontal_margin {
            before
        } else {
            after.clamp(horizontal_margin, max_x)
        }
    } else if after + menu_w > win_w - horizontal_margin {
        before.max(horizontal_margin)
    } else {
        after
    };
    let header_bottom = anchor.y + anchor.h + config.offset_y.0;
    let card_bottom = header_bottom.min(win_h);
    let space_below = (win_h - vertical_margin) - (anchor.y + config.offset_y.0);
    let space_above = header_bottom - vertical_margin;
    let est_h = est_h
        .min(space_below.max(space_above))
        .max(DDM_MIN_OPEN_HEIGHT.0);
    let place_above = space_below < est_h && (space_above >= est_h || space_above > space_below);
    let available_height = (if place_above {
        card_bottom - vertical_margin
    } else {
        space_below
    })
    .max(DDM_MIN_OPEN_HEIGHT.0);
    let y = if place_above {
        (card_bottom - est_h.min(available_height)).max(vertical_margin)
    } else {
        (anchor.y + config.offset_y.0).max(vertical_margin)
    };
    (x, y, available_height)
}

pub(crate) fn render_dropdown_group(
    th: &Theme,
    group: &DropdownMenuGroup,
    state: Rc<MenuState>,
    config: &DropdownMenuConfig,
) -> View {
    let mut rows: Vec<View> = Vec::new();
    if let Some(title) = &group.title {
        rows.push(
            Box(Modifier::new()
                .fill_max_width()
                .padding_values(PaddingValues {
                    left: DDM_ITEM_H_PAD,
                    right: DDM_ITEM_H_PAD,
                    top: Dp(4.0),
                    bottom: Dp(4.0),
                }))
            .child(title.clone()),
        );
    }
    for item in &group.items {
        rows.push(render_dropdown_item(th, item, state.clone(), config));
    }
    Box(Modifier::new()
        .fill_max_width()
        .padding_values(PaddingValues {
            left: Dp(4.0),
            right: Dp(4.0),
            top: Dp(2.0),
            bottom: Dp(2.0),
        }))
    .child(
        Column(
            Modifier::new()
                .fill_max_width()
                .clip_rounded(group.shape_radius)
                .background(group.container_color)
                .padding_values(group.content_padding),
        )
        .with_children(rows),
    )
}

pub(crate) fn render_dropdown_item(
    th: &Theme,
    item: &DropdownMenuItem,
    state: Rc<MenuState>,
    config: &DropdownMenuConfig,
) -> View {
    let text_color = if item.enabled {
        config.item_text_color
    } else {
        config.disabled_item_text_color
    };
    let (leading_icon_color, trailing_icon_color) = if item.enabled {
        (config.leading_icon_color, config.trailing_icon_color)
    } else {
        (
            config.disabled_leading_icon_color,
            config.disabled_trailing_icon_color,
        )
    };
    let on_click = item.on_click.clone();
    let state = state.clone();
    let item_source: Rc<MutableInteractionSource> = remember(MutableInteractionSource::new);

    let mut modifier = Modifier::new()
        .z_index(DDM_CONTENT_Z)
        .fill_max_width()
        .min_height(config.item_height.max(DDM_ITEM_MIN_HEIGHT))
        .padding_values(PaddingValues {
            left: DDM_ITEM_H_PAD,
            right: DDM_ITEM_H_PAD,
            top: Dp::ZERO,
            bottom: Dp::ZERO,
        })
        .align_items(AlignItems::CENTER);

    if item.enabled {
        modifier = modifier
            .state_colors(StateColors {
                default: Color::TRANSPARENT,
                hovered: Color::TRANSPARENT,
                focused: Color::TRANSPARENT,
                pressed: Color::TRANSPARENT,
                dragged: Color::TRANSPARENT,
                disabled: Color::TRANSPARENT,
            })
            .interaction_source(&item_source)
            .indication(crate::ripple::ripple(crate::ripple::RippleConfig {
                color: Some(th.on_surface),
                bounded: true,
                ..Default::default()
            }))
            .clickable()
            .on_click(move || {
                on_click();
                state.dismiss();
            });
    }

    let mut row_children: Vec<View> = Vec::new();
    let item_id = remember(|| DD_ITEM_COUNTER.fetch_add(1, Ordering::Relaxed));
    match (
        item.leading_icon.clone(),
        item.selected_leading_icon.clone(),
    ) {
        (None, Some(selected_icon)) => {
            let slot = Box(Modifier::new().min_width(Dp(24.0))).child(
                super::util::icon_content_with_color(leading_icon_color, selected_icon),
            );
            row_children.push(AnimatedVisibility(
                item.selected,
                slot,
                AnimatedVisibilityConfig {
                    key: format!("ddsel:{item_id}"),
                    spec: th.motion.fast_spatial,
                    enter: EnterTransition::ExpandHorizontally {
                        clip: true,
                        expand_from: 0.0,
                        spec: Some(th.motion.fast_spatial),
                    } + fadeIn(th.motion.fast_effects),
                    exit: ExitTransition::ShrinkHorizontally {
                        clip: true,
                        shrink_towards: 0.0,
                        spec: Some(th.motion.fast_spatial),
                    } + fadeOut(th.motion.fast_effects),
                },
            ));
            row_children.push(Box(Modifier::new().width(DDM_ITEM_H_PAD)));
        }
        (leading, Some(selected_icon)) => {
            let icon = if item.selected {
                selected_icon
            } else {
                leading.unwrap_or_else(|| Box(Modifier::new()))
            };
            row_children.push(Box(Modifier::new().min_width(Dp(24.0))).child(
                super::util::icon_content_with_color(leading_icon_color, icon),
            ));
            row_children.push(Box(Modifier::new().width(DDM_ITEM_H_PAD)));
        }
        (Some(icon), None) => {
            row_children.push(Box(Modifier::new().min_width(Dp(24.0))).child(
                super::util::icon_content_with_color(leading_icon_color, icon),
            ));
            row_children.push(Box(Modifier::new().width(DDM_ITEM_H_PAD)));
        }
        (None, None) => {}
    }
    row_children.push(
        Box(Modifier::new().flex_grow(1.0)).child(
            Text(item.text.clone())
                .color(text_color)
                .size(th.typography.label_large)
                .single_line()
                .overflow_ellipsize(),
        ),
    );
    if let Some(icon) = item.trailing_icon.clone() {
        row_children.push(Box(Modifier::new().width(DDM_ITEM_H_PAD)));
        row_children.push(Box(Modifier::new().min_width(Dp(24.0))).child(
            super::util::icon_content_with_color(trailing_icon_color, icon),
        ));
    }
    Row(modifier.semantics(Semantics {
        role: item.role.unwrap_or(Role::Button),
        enabled: item.enabled,
        selected: Some(item.selected),
        label: Some(item.text.clone()),
        ..Default::default()
    }))
    .child(row_children)
}

#[derive(Clone)]
struct DropdownSubmenuHost {
    parent_state: Rc<MenuState>,
    open_child: Rc<RefCell<Option<String>>>,
    anchor_rects: Rc<RefCell<HashMap<String, Rect>>>,
    popup_widths: Rc<RefCell<HashMap<String, f32>>>,
    hovered_child: Rc<RefCell<Option<String>>>,
    popup_hovered: Rc<Cell<bool>>,
    hover_timer: Rc<RefCell<Option<TimerHandle>>>,
    latched_child: Rc<RefCell<Option<String>>>,
    guards: Weak<RefCell<HashMap<String, OverlayGuard>>>,
}

fn schedule_submenu_close(
    open_child: &Rc<RefCell<Option<String>>>,
    hovered_child: &Rc<RefCell<Option<String>>>,
    popup_hovered: &Rc<Cell<bool>>,
    latched_child: &Rc<RefCell<Option<String>>>,
    hover_timer: &Rc<RefCell<Option<TimerHandle>>>,
    text: &str,
) {
    hover_timer.borrow_mut().take();
    let open_child = open_child.clone();
    let hovered_child = hovered_child.clone();
    let popup_hovered = popup_hovered.clone();
    let latched_child = latched_child.clone();
    let text = text.to_string();
    *hover_timer.borrow_mut() = Some(delay(Duration::from_millis(120), move || {
        let should_close = !popup_hovered.get()
            && hovered_child.borrow().is_none()
            && latched_child.borrow().as_deref() != Some(text.as_str())
            && open_child.borrow().as_deref() == Some(text.as_str());
        if should_close {
            open_child.borrow_mut().take();
            request_frame();
        }
    }));
}

fn render_dropdown_submenu(
    th: &Theme,
    sub: &DropdownMenuSubmenu,
    parent: &DropdownSubmenuHost,
    config: &DropdownMenuConfig,
    ddm_id: u64,
) -> View {
    let header_color = if sub.enabled {
        config.item_text_color
    } else {
        config.disabled_item_text_color
    };
    // Each nesting level owns its open/latched/hover slots. Sharing them let a
    // nested submenu overwrite its ancestor's state, which closed the ancestor
    // while the nested popup's guard was left in the shared map.
    let level = remember_with_key(format!("ddm_level_{ddm_id}_{}", sub.text), || {
        DropdownSubmenuHost {
            parent_state: parent.parent_state.clone(),
            open_child: Rc::new(RefCell::new(None)),
            anchor_rects: parent.anchor_rects.clone(),
            popup_widths: parent.popup_widths.clone(),
            hovered_child: Rc::new(RefCell::new(None)),
            popup_hovered: Rc::new(Cell::new(false)),
            hover_timer: Rc::new(RefCell::new(None)),
            latched_child: Rc::new(RefCell::new(None)),
            guards: parent.guards.clone(),
        }
    });
    let open = sub.enabled && level.open_child.borrow().as_ref() == Some(&sub.text);
    let parent = level.clone();
    let text = sub.text.clone();
    let enabled = sub.enabled;
    if !enabled {
        if parent.open_child.borrow().as_ref() == Some(&text) {
            parent.open_child.borrow_mut().take();
        }
        if parent.latched_child.borrow().as_ref() == Some(&text) {
            parent.latched_child.borrow_mut().take();
        }
        if parent.hovered_child.borrow().as_ref() == Some(&text) {
            parent.hovered_child.borrow_mut().take();
        }
    }
    let header_source: Rc<MutableInteractionSource> = remember(MutableInteractionSource::new);
    let mut header_modifier = Modifier::new()
        .z_index(DDM_CONTENT_Z)
        .fill_max_width()
        .min_height(config.item_height.max(DDM_ITEM_MIN_HEIGHT))
        .padding_values(PaddingValues {
            left: DDM_ITEM_H_PAD,
            right: DDM_ITEM_H_PAD,
            top: Dp::ZERO,
            bottom: Dp::ZERO,
        })
        .align_items(AlignItems::CENTER);
    if enabled {
        let parent_toggle = parent.clone();
        let text_toggle = text.clone();
        let parent_enter = parent.clone();
        let text_enter = text.clone();
        let parent_leave = parent.clone();
        let text_leave = text.clone();
        header_modifier = header_modifier
            .state_colors(StateColors {
                default: Color::TRANSPARENT,
                hovered: Color::TRANSPARENT,
                focused: Color::TRANSPARENT,
                pressed: Color::TRANSPARENT,
                dragged: Color::TRANSPARENT,
                disabled: Color::TRANSPARENT,
            })
            .interaction_source(&header_source)
            .indication(crate::ripple::ripple(crate::ripple::RippleConfig {
                color: Some(th.on_surface),
                bounded: true,
                ..Default::default()
            }))
            .clickable()
            .on_click(move || {
                parent_toggle.hover_timer.borrow_mut().take();
                let mut slot = parent_toggle.open_child.borrow_mut();
                let mut latched = parent_toggle.latched_child.borrow_mut();
                if latched.as_ref() == Some(&text_toggle) {
                    *latched = None;
                    *slot = None;
                } else {
                    *latched = Some(text_toggle.clone());
                    *slot = Some(text_toggle.clone());
                }
                request_frame();
            })
            .on_pointer_enter(move |event| {
                if event.kind == PointerKind::Touch {
                    return;
                }
                parent_enter.hover_timer.borrow_mut().take();
                *parent_enter.hovered_child.borrow_mut() = Some(text_enter.clone());
                *parent_enter.open_child.borrow_mut() = Some(text_enter.clone());
                request_frame();
            })
            .on_pointer_leave(move |event| {
                if event.kind == PointerKind::Touch {
                    return;
                }
                let was_hovered = parent_leave.hovered_child.borrow().as_ref() == Some(&text_leave);
                if was_hovered {
                    parent_leave.hovered_child.borrow_mut().take();
                }
                schedule_submenu_close(
                    &parent_leave.open_child,
                    &parent_leave.hovered_child,
                    &parent_leave.popup_hovered,
                    &parent_leave.latched_child,
                    &parent_leave.hover_timer,
                    &text_leave,
                );
                request_frame();
            });
    }
    let header = Row(header_modifier).child((
        Box(Modifier::new().flex_grow(1.0)).child(
            Text(sub.text.clone())
                .color(header_color)
                .size(th.typography.label_large)
                .single_line()
                .overflow_ellipsize(),
        ),
        Box(Modifier::new().width(DDM_ITEM_H_PAD)),
        Icon(DDM_SUBMENU_ARROW).color(header_color).size(Sp(20.0)),
    ));

    let animation_key = format!("ddm_sub_progress_{ddm_id}_{}", sub.text);
    let animation_target = if open { 1.0 } else { 0.0 };
    let progress = animate_f32_from(
        animation_key.clone(),
        0.0,
        animation_target,
        th.motion.fast_spatial,
    );
    let visible = open || progress > 0.01;
    let anchor_rect = parent.anchor_rects.borrow().get(&sub.text).cloned();
    let guard_key = format!("ddm_sub_{ddm_id}_{}", sub.text);
    let Some(guards) = parent.guards.upgrade() else {
        return header;
    };
    let anchor_modifier = Modifier::new().on_globally_positioned({
        let parent = parent.clone();
        let text = sub.text.clone();
        move |rect| {
            let rect = super::util::rect_px_to_dp(rect);
            if parent.anchor_rects.borrow().get(&text) != Some(&rect) {
                parent.anchor_rects.borrow_mut().insert(text.clone(), rect);
                request_frame();
            }
        }
    });
    if !visible {
        guards.borrow_mut().remove(&guard_key);
        return Box(anchor_modifier.clone()).child(header);
    }
    let Some(initial_anchor) = anchor_rect else {
        return Box(anchor_modifier.clone()).child(header);
    };

    let overlay = ambient_overlay();
    if !guards.borrow().contains_key(&guard_key)
        && let Some(overlay) = overlay
    {
        let parent_state = parent.parent_state.clone();
        let back_parent = parent.clone();
        let back_text = sub.text.clone();
        let parent = parent.clone();
        let text = sub.text.clone();
        let children = sub.children.clone();
        let config = config.clone();
        let th = *th;
        let popup_hovered = parent.popup_hovered.clone();
        let popup_hovered_child = parent.hovered_child.clone();
        let popup_hover_timer = parent.hover_timer.clone();
        let popup_latched = parent.latched_child.clone();
        let popup_text = text.clone();
        let guard = overlay.show_guard_with_back(
            Rc::new(move || {
                let animation_target = if parent.open_child.borrow().as_ref() == Some(&text) {
                    1.0
                } else {
                    0.0
                };
                let progress = animate_f32_from(
                    animation_key.clone(),
                    0.0,
                    animation_target,
                    th.motion.fast_spatial,
                );
                let alpha_progress = animate_f32_from(
                    format!("{}:alpha", animation_key),
                    0.0,
                    animation_target,
                    th.motion.fast_effects,
                );
                let scale = DDM_SCALE_FROM + (1.0 - DDM_SCALE_FROM) * progress;
                let alpha = alpha_progress;
                let win_w = get_window_container_width();
                let win_h = get_window_container_height();
                let horizontal_margin = DropdownMenuDefaults::HORIZONTAL_MARGIN.0;
                // Unlike the height, this may be a measurement: the card is laid
                // out by taffy against the whole overlay, so its width never
                // depends on the x it is placed at.
                let measured_w = parent
                    .popup_widths
                    .borrow()
                    .get(&text)
                    .copied()
                    .unwrap_or(0.0);
                let menu_w = if measured_w > 0.0 {
                    measured_w
                } else {
                    config.min_width.0.max(1.0)
                };
                let anchor = parent
                    .anchor_rects
                    .borrow()
                    .get(&text)
                    .copied()
                    .unwrap_or(initial_anchor);
                let (x, y, available_height) = place_submenu_popup(
                    anchor,
                    &config,
                    win_w,
                    win_h,
                    menu_w,
                    estimate_dropdown_height(&children, &config),
                    horizontal_margin,
                );
                let items: Vec<View> = children
                    .iter()
                    .map(|entry| match entry {
                        DropdownMenuEntry::Item(item) => {
                            render_dropdown_item(&th, item, parent_state.clone(), &config)
                        }
                        DropdownMenuEntry::Submenu(nested) => {
                            render_dropdown_submenu(&th, nested, &parent, &config, ddm_id)
                        }
                        DropdownMenuEntry::Divider => render_dropdown_divider(&config),
                        DropdownMenuEntry::Custom(view) => view.clone(),
                        DropdownMenuEntry::Group(group) => {
                            render_dropdown_group(&th, group, parent_state.clone(), &config)
                        }
                    })
                    .collect();
                let scroll_state: Rc<ScrollState> =
                    remember_with_key(format!("ddm_sub_scroll_{ddm_id}_{text}"), ScrollState::new);
                let binding = scroll_state.to_binding();
                let axis_binding = match &binding {
                    ScrollBinding::Vertical(axis) => axis.clone(),
                    _ => unreachable!(),
                };
                let popup_enter_hovered = popup_hovered.clone();
                let popup_enter_timer = popup_hover_timer.clone();
                let popup_leave_hovered = popup_hovered.clone();
                let popup_leave_hovered_child = popup_hovered_child.clone();
                let popup_leave_timer = popup_hover_timer.clone();
                let popup_leave_latched = popup_latched.clone();
                let popup_leave_open = parent.open_child.clone();
                let popup_leave_text = popup_text.clone();
                let items_column = Box(Modifier::new()
                    .fill_max_width()
                    .max_height(Dp(
                        (available_height - 2.0 * DDM_VERTICAL_PADDING.0).max(0.0)
                    ))
                    .z_index(DDM_CONTENT_Z)
                    .vertical_scroll(axis_binding))
                .child(Column(Modifier::new().fill_max_width()).with_children(items));
                let popup_widths = parent.popup_widths.clone();
                let popup_width_text = text.clone();
                let card_modifier = render_dropdown_card_modifier(&th, &config)
                    .z_index(DDM_SUBMENU_CARD_Z)
                    .on_pointer_enter(move |event| {
                        if event.kind == PointerKind::Touch {
                            return;
                        }
                        popup_enter_hovered.set(true);
                        popup_enter_timer.borrow_mut().take();
                    })
                    .on_pointer_leave(move |event| {
                        if event.kind == PointerKind::Touch {
                            return;
                        }
                        popup_leave_hovered.set(false);
                        schedule_submenu_close(
                            &popup_leave_open,
                            &popup_leave_hovered_child,
                            &popup_leave_hovered,
                            &popup_leave_latched,
                            &popup_leave_timer,
                            &popup_leave_text,
                        );
                    })
                    .on_size_changed(move |size| {
                        let width = Px(size.x).to_dp().0;
                        let mut widths = popup_widths.borrow_mut();
                        if widths.get(&popup_width_text) != Some(&width) {
                            widths.insert(popup_width_text.clone(), width);
                            drop(widths);
                            request_frame();
                        }
                    });
                let card = Box(card_modifier).child(items_column);
                let pivot_x = if menu_w > 0.0 {
                    (((anchor.x + anchor.w * 0.5) - x) / menu_w).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let pivot_y = if available_height > 0.0 {
                    (((anchor.y + anchor.h * 0.5) - y) / available_height).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let popup = Box(Modifier::new()
                    .absolute()
                    .z_index(DDM_SUBMENU_CARD_Z)
                    .inset(Some(Dp(x)), Some(Dp(y)), None, None)
                    .scale(scale)
                    .alpha(alpha)
                    .transform_origin(pivot_x, pivot_y))
                .child(card);
                let scrim = Box(Modifier::new()
                    .z_index(DDM_SUBMENU_SCRIM_Z)
                    .fill_max_size()
                    .on_click({
                        let open_child = parent.open_child.clone();
                        let text = text.clone();
                        let hovered_child = parent.hovered_child.clone();
                        let latched_child = parent.latched_child.clone();
                        let hover_timer = parent.hover_timer.clone();
                        let popup_hovered = parent.popup_hovered.clone();
                        move || {
                            if open_child.borrow().as_deref() == Some(text.as_str()) {
                                open_child.borrow_mut().take();
                                hovered_child.borrow_mut().take();
                                latched_child.borrow_mut().take();
                                popup_hovered.set(false);
                                hover_timer.borrow_mut().take();
                                request_frame();
                            }
                        }
                    }));
                ZStack(Modifier::new().fill_max_size().absolute()).child((scrim, popup))
            }),
            repose_ui::overlay::OverlayHandle::MODAL_Z_INDEX,
            true,
            Rc::new(move || {
                let was_open = back_parent.open_child.borrow().as_ref() == Some(&back_text);
                if was_open {
                    back_parent.open_child.borrow_mut().take();
                    let was_latched =
                        back_parent.latched_child.borrow().as_ref() == Some(&back_text);
                    if was_latched {
                        back_parent.latched_child.borrow_mut().take();
                    }
                    let was_hovered =
                        back_parent.hovered_child.borrow().as_ref() == Some(&back_text);
                    if was_hovered {
                        back_parent.hovered_child.borrow_mut().take();
                    }
                    back_parent.popup_hovered.set(false);
                    back_parent.hover_timer.borrow_mut().take();
                    request_frame();
                }
                was_open
            }),
        );
        guards.borrow_mut().insert(guard_key, guard);
    }
    Box(anchor_modifier.clone()).child(header)
}

fn render_dropdown_divider(config: &DropdownMenuConfig) -> View {
    Box(Modifier::new()
        .fill_max_width()
        .height(Dp(1.0))
        .margin_vertical(Dp(2.0))
        .background(config.divider_color))
}
fn render_dropdown_menu_content(
    th: &Theme,
    items: &[DropdownMenuEntry],
    state: Rc<MenuState>,
    config: &DropdownMenuConfig,
    scroll_state: Rc<ScrollState>,
    submenu_open: Rc<RefCell<Option<String>>>,
    submenu_anchor_rects: Rc<RefCell<HashMap<String, Rect>>>,
    submenu_popup_widths: Rc<RefCell<HashMap<String, f32>>>,
    submenu_guards: Rc<RefCell<HashMap<String, OverlayGuard>>>,
    submenu_hovered: Rc<RefCell<Option<String>>>,
    submenu_popup_hovered: Rc<Cell<bool>>,
    submenu_hover_timer: Rc<RefCell<Option<TimerHandle>>>,
    submenu_latched: Rc<RefCell<Option<String>>>,
    max_height: f32,
    ddm_id: u64,
) -> View {
    let host = DropdownSubmenuHost {
        parent_state: state,
        open_child: submenu_open,
        anchor_rects: submenu_anchor_rects,
        popup_widths: submenu_popup_widths,
        hovered_child: submenu_hovered,
        popup_hovered: submenu_popup_hovered,
        hover_timer: submenu_hover_timer,
        latched_child: submenu_latched,
        guards: Rc::downgrade(&submenu_guards),
    };
    let children: Vec<View> = items
        .iter()
        .map(|entry| match entry {
            DropdownMenuEntry::Item(item) => {
                render_dropdown_item(th, item, host.parent_state.clone(), config)
            }
            DropdownMenuEntry::Submenu(sub) => {
                render_dropdown_submenu(th, sub, &host, config, ddm_id)
            }
            DropdownMenuEntry::Divider => render_dropdown_divider(config),
            DropdownMenuEntry::Custom(view) => view.clone(),
            DropdownMenuEntry::Group(group) => {
                render_dropdown_group(th, group, host.parent_state.clone(), config)
            }
        })
        .collect();

    let binding = scroll_state.to_binding();
    let axis_binding = match &binding {
        ScrollBinding::Vertical(a) => a.clone(),
        _ => unreachable!(),
    };

    let items_column = Box(Modifier::new()
        .fill_max_width()
        .max_height(Dp((max_height - 2.0 * DDM_VERTICAL_PADDING.0).max(0.0)))
        .z_index(DDM_CONTENT_Z)
        .vertical_scroll(axis_binding))
    .child(Column(Modifier::new().fill_max_width()).with_children(children));

    Box(render_dropdown_card_modifier(th, config)).child(items_column)
}

fn render_dropdown_card_modifier(th: &Theme, config: &DropdownMenuConfig) -> Modifier {
    let shadow_elevation = config.shadow_elevation.unwrap_or(th.elevation.level2);

    let mut card_modifier = Modifier::new()
        .graphics_layer(1.0)
        .z_index(DDM_CARD_Z)
        .focus_group()
        .input_blocker()
        .on_scroll(|_| Vec2::ZERO)
        .shadow(shadow_elevation, shadow_elevation * 0.5)
        .shadow_rounded(config.shape_radius.unwrap_or(th.shapes.extra_small))
        .min_width(config.min_width)
        .max_width(config.max_width)
        .padding_values(PaddingValues {
            left: Dp::ZERO,
            right: Dp::ZERO,
            top: DDM_VERTICAL_PADDING,
            bottom: DDM_VERTICAL_PADDING,
        })
        .background(config.container_color)
        .clip_rounded(config.shape_radius.unwrap_or(th.shapes.extra_small));

    card_modifier = apply_tonal_elevation(
        card_modifier,
        config.tonal_elevation,
        config.container_color,
    );

    if let Some((border_width, border_color, border_radius)) = config.border {
        card_modifier = card_modifier.border(border_width, border_color, border_radius);
    }

    card_modifier
}

#[cfg(test)]
mod keyed_lifetime_tests {
    use super::*;
    use repose_core::runtime::ComposeGuard;
    use repose_core::scope::Scope;
    use repose_ui::overlay::OverlayHandle;

    fn entry_count(overlay: &OverlayHandle) -> usize {
        overlay.entry_count()
    }

    fn compose_menu(scope: &Scope, overlay: &OverlayHandle, state: &Rc<MenuState>) {
        let guard = ComposeGuard::begin();
        repose_ui::overlay::with_ambient_overlay(overlay.clone(), || {
            scope.run(|| {
                let _ = DropdownMenu(
                    state.clone(),
                    Modifier::new(),
                    Box(Modifier::new()),
                    vec![DropdownMenuEntry::Item(DropdownMenuItem::new("A", || {}))],
                    DropdownMenuConfig {
                        min_width: Dp(100.0),
                        ..Default::default()
                    },
                );
            });
        });
        drop(guard);
    }

    /// A host that stops composing a `DropdownMenu` (a context menu closing, say)
    /// must not strand the overlay entry. The guard lives in a keyed slot, so
    /// this only works if a slot abandoned inside a still-composed scope is
    /// collected rather than pinned to the scope's lifetime.
    #[test]
    fn dropdown_entry_released_when_host_stops_composing_it() {
        let scope = Scope::new();
        let overlay = OverlayHandle::new();
        let state = Rc::new(MenuState::new());
        state.open();
        compose_menu(&scope, &overlay, &state);
        assert_eq!(entry_count(&overlay), 1, "menu should be showing");

        state.dismiss();
        for _ in 0..4 {
            let guard = ComposeGuard::begin();
            scope.run(|| {
                let _ = View::new(0, ViewKind::Box);
            });
            drop(guard);
        }
        assert_eq!(
            entry_count(&overlay),
            0,
            "overlay entry outlived the host that owned it"
        );
    }

    /// The counterpart that must keep working: a menu whose host stays composed
    /// releases the entry once the exit animation finishes.
    #[test]
    fn dropdown_entry_released_after_exit_animation() {
        let scope = Scope::new();
        let overlay = OverlayHandle::new();
        let state = Rc::new(MenuState::new());
        let mut clock = repose_core::animation::TestClock {
            t: web_time::Instant::now(),
        };
        repose_core::animation::set_clock(Box::new(repose_core::animation::TestClock {
            t: clock.t,
        }));
        state.open();
        for frame in 0..120u32 {
            compose_menu(&scope, &overlay, &state);
            if frame == 0 {
                state.dismiss();
            }
            clock.t += Duration::from_millis(16);
        }
        let left = entry_count(&overlay);
        repose_core::animation::set_clock(Box::new(repose_core::animation::SystemClock));
        assert_eq!(left, 0, "entry survived the exit animation");
    }
}

#[cfg(test)]
mod cached_scope_overlay_tests {
    use super::*;
    use repose_core::runtime::{ComposeGuard, Scheduler};
    use repose_core::scope::Scope;
    use repose_ui::overlay::OverlayHandle;

    thread_local! {
        static RUNS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }

    fn entry_count(overlay: &OverlayHandle) -> usize {
        overlay.entry_count()
    }

    /// A menu hosted inside a `scope!` that serves from cache does not re-run, so
    /// it never re-registers its overlay entry. The entry survives only because
    /// the remembered guard is preserved for cached scopes.
    ///
    /// Guards against a tempting refactor: pruning overlay entries that were not
    /// re-registered during a compose. `OverlayHandle::host` builds every
    /// registered entry unconditionally, so a compose-anchored sweep cannot
    /// distinguish an owner that re-composed from one being served from cache -
    /// it makes an open menu vanish the moment its scope goes clean.
    #[test]
    fn open_menu_inside_a_cached_scope_keeps_its_entry() {
        let scope = Scope::new();
        let mut scheduler = Scheduler::new();
        let overlay = OverlayHandle::new();
        let state = Rc::new(MenuState::new());
        state.open();

        for _ in 0..3 {
            let guard = ComposeGuard::begin();
            // Mirrors the runtime: compose under the ambient overlay, then host
            // the entries. `host` is what prunes unrefreshed entries.
            repose_ui::overlay::with_ambient_overlay(overlay.clone(), || {
                let content = scope.run(|| {
                    repose_core::scope!("cached_menu_scope", &mut scheduler, [0u32], {
                        RUNS.with(|c| c.set(c.get() + 1));
                        DropdownMenu(
                            state.clone(),
                            Modifier::new(),
                            Box(Modifier::new()),
                            vec![DropdownMenuEntry::Item(DropdownMenuItem::new("A", || {}))],
                            DropdownMenuConfig {
                                min_width: Dp(100.0),
                                ..Default::default()
                            },
                        )
                    })
                });
                let _ = overlay.host(Modifier::new(), content);
            });
            drop(guard);
            assert_eq!(
                RUNS.with(|c| c.get()),
                1,
                "the scope must actually be served from cache for this test to mean anything"
            );
        }
        assert_eq!(
            entry_count(&overlay),
            1,
            "an open menu must survive its scope being served from cache"
        );
    }
}

#[cfg(test)]
mod submenu_placement_tests {
    use super::*;

    fn config() -> DropdownMenuConfig {
        DropdownMenuConfig {
            min_width: Dp(220.0),
            max_width: Dp(280.0),
            ..Default::default()
        }
    }

    fn entries(count: usize) -> Vec<DropdownMenuEntry> {
        (0..count)
            .map(|_| DropdownMenuEntry::Item(DropdownMenuItem::new("A", || {})))
            .collect()
    }

    fn place(anchor_y: f32, win_h: f32, entries: &[DropdownMenuEntry]) -> (f32, f32, f32) {
        let config = config();
        place_submenu_popup(
            Rect {
                x: 220.0,
                y: anchor_y,
                w: 220.0,
                h: 48.0,
            },
            &config,
            1200.0,
            win_h,
            220.0,
            estimate_dropdown_height(entries, &config),
            DropdownMenuDefaults::HORIZONTAL_MARGIN.0,
        )
    }

    #[test]
    fn submenu_opens_below_its_header_row_when_it_fits() {
        assert_eq!(place(200.0, 760.0, &entries(6)), (440.0, 200.0, 512.0));
    }

    #[test]
    fn submenu_opens_above_its_header_row_when_it_does_not_fit_below() {
        assert_eq!(place(600.0, 760.0, &entries(6)), (440.0, 344.0, 600.0));
    }

    #[test]
    fn submenu_stays_inside_the_window_when_its_header_row_overhangs_the_bottom() {
        assert_eq!(place(716.0, 760.0, &entries(1)), (440.0, 696.0, 712.0));
    }

    #[test]
    fn submenu_opens_above_when_neither_side_fits() {
        assert_eq!(place(380.0, 760.0, &entries(8)), (440.0, 48.0, 380.0));
    }
}

pub fn ExposedDropdownMenuBox(
    expanded: bool,
    on_expanded_change: impl Fn(bool) + 'static,
    text_field: View,
    menu_state: Rc<MenuState>,
    modifier: Modifier,
    menu_modifier: Modifier,
    items: Vec<DropdownMenuEntry>,
    config: DropdownMenuConfig,
) -> View {
    // Only follow changes of the hoisted flag: a menu the user dismissed
    // (outside click, back) must not be reopened by the next compose.
    let previous_expanded = remember_mutable_with_key(
        format!("edm_prev_{}", Rc::as_ptr(&menu_state) as usize),
        || !expanded,
    );
    if expanded != *previous_expanded.get() {
        previous_expanded.set(expanded);
        if expanded {
            menu_state.open();
        } else {
            menu_state.dismiss();
        }
    }
    let on_expanded_change = Rc::new(on_expanded_change);
    let toggle = {
        let on_expanded_change = on_expanded_change.clone();
        move || on_expanded_change(!expanded)
    };
    let field = Box(Modifier::new()
        .fill_max_width()
        .focusable(true)
        .on_key_event({
            let on_expanded_change = on_expanded_change.clone();
            let menu_state = menu_state.clone();
            move |ev| match (ev.event_type, ev.key) {
                (KeyEventType::Down, Key::ArrowDown) => {
                    on_expanded_change(true);
                    true
                }
                (KeyEventType::Down, Key::Escape) => {
                    on_expanded_change(false);
                    true
                }
                // Compose toggles on key-up for Enter and Spacebar
                // (`KeyEvent.isClick` in ExposedDropdownMenuBox).
                (KeyEventType::Up, Key::Enter | Key::NumpadEnter | Key::Space) => {
                    on_expanded_change(!menu_state.is_open());
                    true
                }
                _ => false,
            }
        })
        .semantics(
            Semantics::new(Role::Button)
                .with_label(l10n::get(MaterialString::ToggleDropdownMenu))
                .with_expanded(expanded),
        )
        .on_click(toggle))
    .child(text_field);
    let mut config = config;
    config.match_anchor_width = true;
    Box(modifier.semantics(
        Semantics::new(Role::DropdownList)
            .with_expanded(expanded)
            .with_state_description(l10n::get(if expanded {
                MaterialString::MenuExpanded
            } else {
                MaterialString::MenuCollapsed
            })),
    ))
    .child(DropdownMenu(
        menu_state,
        menu_modifier,
        field,
        items,
        config,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use repose_core::SceneNode;
    use repose_core::runtime::ComposeGuard;
    use repose_core::scope::Scope;
    use repose_ui::layout::LayoutEngine;
    use repose_ui::overlay::{OverlayHandle, with_ambient_overlay};
    use std::collections::HashMap;

    #[test]
    fn exposed_dropdown_trigger_fills_the_width() {
        let overlay = OverlayHandle::new();
        let state = Rc::new(MenuState::new());
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        scope.run(|| {
            let mut engine = LayoutEngine::new();
            let view = with_ambient_overlay(overlay.clone(), || {
                ExposedDropdownMenuBox(
                    false,
                    |_| {},
                    Box(Modifier::new()
                        .fill_max_width()
                        .height(Dp(40.0))
                        .background(Color::WHITE)),
                    state.clone(),
                    Modifier::new().fill_max_width(),
                    Modifier::new(),
                    Vec::new(),
                    DropdownMenuConfig::default(),
                )
            });
            let root = overlay.host(Modifier::new().fill_max_size(), view);
            let (scene, _, _) = engine.layout_frame(
                &root,
                (800, 600),
                &HashMap::new(),
                &repose_ui::Interactions::default(),
                None,
            );
            let height = Dp(40.0).to_px().0;
            let width = scene.nodes.iter().find_map(|node| match node {
                SceneNode::Rect { rect, .. } if (rect.h - height).abs() < 0.5 => Some(rect.w),
                _ => None,
            });
            assert_eq!(width, Some(800.0), "the anchor row must span the box");
        });
        drop(guard);
        scope.dispose();
    }

    #[test]
    fn exposed_dropdown_menu_opens_below_field() {
        let overlay = OverlayHandle::new();
        let state = Rc::new(MenuState::new());
        let field = Box(Modifier::new().size(Dp(200.0), Dp(56.0))).child(Text("Field"));
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        let mut card_rects = Vec::new();
        let compose_and_layout = |engine: &mut LayoutEngine, collect: &mut Vec<Rect>| {
            let view = with_ambient_overlay(overlay.clone(), || {
                Column(Modifier::new()).child((
                    Box(Modifier::new().height(Dp(100.0))),
                    ExposedDropdownMenuBox(
                        true,
                        |_| {},
                        field.clone(),
                        state.clone(),
                        Modifier::new().fill_max_width(),
                        Modifier::new(),
                        vec![DropdownMenuEntry::Item(DropdownMenuItem::new("One", || {}))],
                        DropdownMenuConfig::default(),
                    ),
                ))
            });
            let root = overlay.host(Modifier::new().fill_max_size(), view);
            let (scene, _, _) = engine.layout_frame(
                &root,
                (800, 600),
                &HashMap::new(),
                &repose_ui::Interactions::default(),
                None,
            );
            for node in &scene.nodes {
                match node {
                    SceneNode::Rect { rect, .. } | SceneNode::ShapeRect { rect, .. } => {
                        collect.push(*rect);
                    }
                    SceneNode::Text { rect, text, .. } if text.as_ref() == "One" => {
                        collect.push(*rect);
                    }
                    _ => {}
                }
            }
        };
        scope.run(|| {
            let mut engine = LayoutEngine::new();
            let mut sink = Vec::new();
            compose_and_layout(&mut engine, &mut sink);
            compose_and_layout(&mut engine, &mut card_rects);
        });
        drop(guard);
        scope.dispose();
        let below = card_rects.iter().any(|r| r.y >= 155.0 && r.h > 20.0);
        assert!(below, "menu card below field; rects={card_rects:?}");
    }

    #[test]
    fn enter_space_and_arrows_toggle_the_exposed_dropdown() {
        let press = |initial: bool, key: Key, event_type: KeyEventType| -> bool {
            let overlay = OverlayHandle::new();
            let state = Rc::new(MenuState::new());
            let open = signal(initial);
            let setter = open.clone();
            let reader = open.clone();
            let scope = Scope::new();
            let guard = ComposeGuard::begin();
            scope.run(|| {
                let view = with_ambient_overlay(overlay.clone(), || {
                    Column(Modifier::new()).child(ExposedDropdownMenuBox(
                        reader.get(),
                        move |value| setter.set(value),
                        Box(Modifier::new().size(Dp(200.0), Dp(56.0))).child(Text("Field")),
                        state.clone(),
                        Modifier::new().fill_max_width(),
                        Modifier::new(),
                        vec![],
                        DropdownMenuConfig::default(),
                    ))
                });
                let root = overlay.host(Modifier::new().fill_max_size(), view);
                let mut engine = LayoutEngine::new();
                let (_, hits, _) = engine.layout_frame(
                    &root,
                    (800, 600),
                    &HashMap::new(),
                    &repose_ui::Interactions::default(),
                    None,
                );
                let dispatch = hits
                    .iter()
                    .find_map(|hit| hit.on_key_event.clone())
                    .expect("field handles keys");
                dispatch(KeyEvent {
                    key,
                    modifiers: Modifiers::default(),
                    is_repeat: false,
                    event_type,
                    utf16_code_point: 0,
                    physical: None,
                });
            });
            drop(guard);
            scope.dispose();
            open.get()
        };
        assert!(press(false, Key::Enter, KeyEventType::Up), "enter opens");
        assert!(press(false, Key::Space, KeyEventType::Up), "space opens");
        assert!(
            press(false, Key::ArrowDown, KeyEventType::Down),
            "down opens"
        );
        assert!(!press(true, Key::Space, KeyEventType::Up), "space closes");
        assert!(!press(true, Key::Enter, KeyEventType::Up), "enter closes");
        assert!(
            !press(true, Key::Escape, KeyEventType::Down),
            "escape closes"
        );
    }
}
