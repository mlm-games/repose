#![allow(non_snake_case)]

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use repose_core::*;
use repose_ui::{
    Box, Column, Row, Text, TextStyle, ViewExt, ZStack,
    anim::{animate_color, animate_f32},
    tint_content,
};

use crate::ripple::{RippleConfig, ripple};

use super::l10n::{self, MaterialString};
use super::util::apply_m3_clickable_without_indication;
use super::*;

/// Configuration for [`NavigationRail`].
#[derive(Clone, Debug)]
pub struct NavigationRailConfig {
    pub modifier: Modifier,
    pub container_color: Color,
    pub content_color: Color,
    pub selected_icon_color: Color,
    pub selected_text_color: Color,
    pub unselected_icon_color: Color,
    pub unselected_text_color: Color,
    pub indicator_color: Color,
    pub width: Dp,
    pub indicator_opacity: f32,
    pub item_spacing: Dp,
    pub indicator_width: Dp,
    pub indicator_height: Dp,
    pub window_insets: Option<repose_core::locals::WindowInsets>,
    /// Extra content shown only in the expanded wide rail
    /// (Compose `expandedContent`).
    pub expanded_content: Option<View>,
    /// Extra padding inside the rail container (Compose `contentPadding`).
    pub content_padding: Option<PaddingValues>,
    /// Corner radius of the rail container (Compose `shape`).
    pub shape_radius: Option<Dp>,
    /// Vertical arrangement of the expanded rail's items
    /// (Compose `arrangement`).
    pub vertical_arrangement: JustifyContent,
}

impl Default for NavigationRailConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            container_color: NavigationRailDefaults::container_color(),
            content_color: NavigationRailDefaults::content_color(),
            selected_icon_color: NavigationRailDefaults::selected_icon_color(),
            selected_text_color: NavigationRailDefaults::selected_text_color(),
            unselected_icon_color: NavigationRailDefaults::unselected_icon_color(),
            unselected_text_color: NavigationRailDefaults::unselected_text_color(),
            indicator_color: NavigationRailDefaults::indicator_color(),
            width: NavigationRailDefaults::WIDTH,
            indicator_opacity: NavigationRailDefaults::ITEM_ACTIVE_INDICATOR_OPACITY,
            item_spacing: NavigationRailDefaults::ITEM_SPACING,
            indicator_width: NavigationRailDefaults::ACTIVE_INDICATOR_WIDTH,
            indicator_height: NavigationRailDefaults::ACTIVE_INDICATOR_HEIGHT,
            window_insets: None,
            expanded_content: None,
            content_padding: None,
            shape_radius: None,
            vertical_arrangement: JustifyContent::FLEX_START,
        }
    }
}

/// A destination entry inside a NavigationRail.
pub struct NavRailItem {
    pub icon: View,
    pub label: Option<String>,
    /// Arbitrary label content, used instead of `label` when set
    /// (Compose `label` slot).
    pub label_view: Option<View>,
    pub always_show_label: bool,
    pub disabled_icon_color: Option<Color>,
    pub disabled_label_color: Option<Color>,
    pub on_click: Rc<dyn Fn()>,
    pub badge: Option<View>,
    pub enabled: bool,
    pub interaction_source: Option<MutableInteractionSource>,
}

static NAVRAIL_COUNTER: AtomicU64 = AtomicU64::new(0);

/// M3 Navigation Rail - a compact vertical navigation sidebar.
///
/// Typically placed on the left side of the screen. Contains navigation items
/// (icon + label) with animated selection indicator.
fn rail_insets(config: &NavigationRailConfig) -> (Dp, Dp, Dp, Dp) {
    let rtl = locals::text_direction() == locals::TextDirection::Rtl;
    let insets = config.window_insets.unwrap_or_else(|| {
        let current = locals::window_insets();
        locals::WindowInsets {
            top: current.top,
            bottom: current.bottom,
            left: if rtl { 0.0 } else { current.left },
            right: if rtl { current.right } else { 0.0 },
            ime_bottom: 0.0,
            corner_radius: 0.0,
        }
    });
    (
        Px(insets.left).to_dp(),
        Px(insets.right).to_dp(),
        Px(insets.top).to_dp(),
        Px(insets.bottom).to_dp(),
    )
}

fn rail_top_children(header: Option<View>, fab: Option<View>) -> Vec<View> {
    let mut children: Vec<View> = Vec::new();
    if let Some(h) = header {
        children.push(h);
    }
    if let Some(f) = fab {
        children.push(f);
    }
    if !children.is_empty() {
        children.push(Box(Modifier::new().fill_max_width().height(Dp(40.0))));
    }
    children
}

fn rail_item_colors(
    config: &NavigationRailConfig,
    item: &NavRailItem,
    selected: bool,
) -> (Color, Color) {
    let enabled = item.enabled;
    let icon = if !enabled {
        item.disabled_icon_color
            .unwrap_or_else(|| config.unselected_icon_color.with_alpha_f32(0.38))
    } else if selected {
        config.selected_icon_color
    } else {
        config.unselected_icon_color
    };
    let label = if !enabled {
        item.disabled_label_color
            .unwrap_or_else(|| config.unselected_text_color.with_alpha_f32(0.38))
    } else if selected {
        config.selected_text_color
    } else {
        config.unselected_text_color
    };
    (icon, label)
}

pub fn NavigationRail(
    selected_index: usize,
    items: Vec<NavRailItem>,
    header: Option<View>,
    fab: Option<View>,
    config: NavigationRailConfig,
) -> View {
    let th = theme();
    let id = remember(|| NAVRAIL_COUNTER.fetch_add(1, Ordering::Relaxed));
    let default_effects = th.motion.default_effects;
    let (side_left, side_right, _, _) = rail_insets(&config);
    let badge_ruler = super::badge::BadgeRuler::new();
    badge_ruler.set(
        (config.width.max(NavigationRailDefaults::COLLAPSED_WIDTH) + side_left + side_right)
            .to_px()
            .0,
        0.0,
    );

    let mut item_views: Vec<View> = Vec::new();

    for (i, item) in items.into_iter().enumerate() {
        let selected = i == selected_index;
        let is_enabled = item.enabled;

        let (icon_target, label_target) = rail_item_colors(&config, &item, selected);
        let fg = animate_color(format!("nr_fg_{}_{}", id, i), icon_target, default_effects);
        let fg_label = animate_color(format!("nr_fl_{}_{}", id, i), label_target, default_effects);

        let icon_size =
            remember_mutable_with_key(format!("rail_icon_{}_{}", id, i), || (0.0f32, 0.0f32));
        let (iw_px, ih_px) = *icon_size.get();
        let has_label = item.label.is_some() || item.label_view.is_some();
        let icon_w = if iw_px > 0.0 {
            Px(iw_px).to_dp()
        } else {
            Dp(24.0)
        };
        let icon_h = if ih_px > 0.0 {
            Px(ih_px).to_dp()
        } else {
            Dp(24.0)
        };
        // The indicator is a token size (56x32), not a function of the
        // measured icon: deriving it fed the measurement back into the layout.
        let ind_w = config.indicator_width;
        let ind_h = config.indicator_height;
        let indicator = super::nav_bar::navigation_indicator(
            &format!("nr_{id}_{i}"),
            selected,
            item.always_show_label,
            ind_w,
            ind_h,
        );
        let indicator_w = indicator.width;
        let ind_radius = Dp(ind_w.0.min(ind_h.0) * 0.5);
        let bg_radius = Dp(indicator_w.0.min(ind_h.0) * 0.5);

        let cb = item.on_click.clone();
        let nr_source: Rc<MutableInteractionSource> = item
            .interaction_source
            .clone()
            .map(Rc::new)
            .unwrap_or_else(|| remember(MutableInteractionSource::new));

        let mut item_m = Modifier::new()
            .min_width(Dp(80.0))
            .min_height(NavigationRailDefaults::ITEM_MIN_HEIGHT)
            .padding_values(PaddingValues {
                left: Dp::ZERO,
                right: Dp::ZERO,
                top: Dp(4.0),
                bottom: Dp(4.0),
            })
            .align_items(AlignItems::CENTER)
            .justify_content(JustifyContent::CENTER);
        let mut sem = Semantics::new(Role::Tab).with_selected(selected);
        if let Some(label) = &item.label {
            sem = sem.with_label(label);
        }
        item_m = item_m.semantics(sem);

        item_m = apply_m3_clickable_without_indication(item_m, &nr_source, is_enabled, {
            let cb = cb.clone();
            move || cb()
        });

        // With a dynamic label the icon rises as the label fades in
        // (Compose's NavigationRailItemLayout), instead of jumping. The
        // indicator and ripple share that offset so all three stay concentric.
        let icon_rise = if has_label && !item.always_show_label {
            (Dp(8.0) * (1.0 - indicator.progress)).to_px().0
        } else {
            0.0
        };
        // The ripple/focus container keeps the token size and a fixed
        // centered spot, like Compose's `indicatorRipplePlaceable`: only the
        // background indicator animates its width, and deriving this box's x
        // from that width made the ripple slide in from the side.
        let indicator_x = (Dp(80.0) - indicator_w) / 2.0;
        let ripple_x = (Dp(80.0) - ind_w) / 2.0;
        let bg_m = Modifier::new()
            .absolute()
            .inset(Some(indicator_x), Some(Dp(4.0)), None, None)
            .width(indicator_w)
            .height(ind_h)
            .translate(0.0, icon_rise)
            .background(config.indicator_color)
            .alpha(indicator.alpha * config.indicator_opacity)
            .clip_rounded(bg_radius);

        let pill_m = Modifier::new()
            .absolute()
            .inset(Some(ripple_x), Some(Dp(4.0)), None, None)
            .width(ind_w)
            .height(ind_h)
            .translate(0.0, icon_rise)
            .clip_rounded(ind_radius)
            .interaction_source(&nr_source)
            .indication(ripple(RippleConfig {
                color: Some(config.content_color),
                bounded: true,
                ..Default::default()
            }));

        let icon_view = tint_content(item.icon, fg);
        let icon_view = match item.badge {
            Some(b) => super::badge::BadgedBox(
                b,
                icon_view,
                super::badge::BadgedBoxConfig {
                    ruler: Some(badge_ruler.clone()),
                    ..Default::default()
                },
            ),
            None => icon_view,
        };
        let icon_slot = Box(Modifier::new()
            .height(Dp(32.0))
            .align_items(AlignItems::CENTER)
            .justify_content(JustifyContent::CENTER)
            .translate(0.0, icon_rise)
            .on_size_changed({
                let captured = icon_size.clone();
                move |size| captured.set_neq((size.x, size.y))
            }))
        .child(icon_view);

        let label_content = match item.label_view.clone() {
            Some(view) => Some(with_content_color(fg_label, || view)),
            None => item.label.as_ref().map(|label| {
                Text(label.clone())
                    .color(fg_label)
                    .size(th.typography.label_medium)
                    .line_height(Sp(16.0))
                    .single_line()
            }),
        };
        let label_slot = match label_content {
            // The label stays in the layout while it fades: adding it only
            // once visible made the icon jump on every selection change.
            Some(label) => Box(Modifier::new()
                .height(Sp(16.0).to_dp())
                .justify_content(JustifyContent::CENTER)
                .align_items(AlignItems::CENTER))
            .child(label.modifier(Modifier::new().alpha(indicator.label_alpha))),
            None => Box(Modifier::new()),
        };
        item_views.push(Column(item_m).child((Box(bg_m), Box(pill_m), icon_slot, label_slot)));
    }

    let (left_inset, right_inset, top_inset, bottom_inset) = rail_insets(&config);
    let top_pad = Dp(4.0) + top_inset;
    let bottom_pad = Dp(4.0) + bottom_inset;

    let mut children: Vec<View> = Vec::new();
    let has_top = header.is_some() || fab.is_some();
    if let Some(h) = header {
        children.push(Box(Modifier::new().align_self(AlignSelf::CENTER)).child(h));
    }
    if let Some(f) = fab {
        children.push(Box(Modifier::new().align_self(AlignSelf::CENTER)).child(f));
    }
    if has_top {
        children.push(Box(Modifier::new().fill_max_width().height(Dp(8.0))));
    }
    children.extend(item_views);

    with_content_color(config.content_color, move || {
        Column(
            Modifier::new()
                .padding_values(PaddingValues {
                    left: left_inset,
                    top: top_pad,
                    bottom: bottom_pad,
                    right: right_inset,
                })
                .min_width(config.width)
                .fill_max_height()
                .background(config.container_color)
                .gap(Dp(4.0))
                .align_items(AlignItems::CENTER)
                .semantics(
                    Semantics::new(Role::Container)
                        .with_selectable_group()
                        .with_traversal_group(),
                )
                .then(config.modifier),
        )
        .with_children(children)
    })
}

fn wide_expanded_rail(
    selected_index: usize,
    items: Vec<NavRailItem>,
    header: Option<View>,
    fab: Option<View>,
    config: NavigationRailConfig,
) -> View {
    let th = theme();
    let id = remember(|| NAVRAIL_COUNTER.fetch_add(1, Ordering::Relaxed));
    let default_effects = th.motion.default_effects;
    let width = Dp(config.width.0.clamp(220.0, 360.0));
    let rtl = locals::text_direction() == locals::TextDirection::Rtl;
    let (left_inset, right_inset, top_inset, bottom_inset) = rail_insets(&config);
    let mut top_children = rail_top_children(header, fab);
    if let Some(extra) = config.expanded_content.clone() {
        top_children.push(extra);
    }

    let mut item_views: Vec<View> = Vec::new();
    for (i, item) in items.into_iter().enumerate() {
        let selected = i == selected_index;
        let is_enabled = item.enabled;
        let (icon_target, label_target) = rail_item_colors(&config, &item, selected);
        let fg_icon = animate_color(format!("wr_fi_{}_{}", id, i), icon_target, default_effects);
        let fg_label = animate_color(format!("wr_fl_{}_{}", id, i), label_target, default_effects);
        let bg = animate_color(
            format!("wr_bg_{}_{}", id, i),
            if selected {
                config.indicator_color
            } else {
                Color::TRANSPARENT
            },
            default_effects,
        );
        let cb = item.on_click.clone();
        let wr_source: Rc<MutableInteractionSource> = item
            .interaction_source
            .clone()
            .map(Rc::new)
            .unwrap_or_else(|| remember(MutableInteractionSource::new));
        let badge = item.badge;
        let label = item.label.clone();
        let mut sem = Semantics::new(Role::Tab).with_selected(selected);
        if let Some(l) = &label {
            sem = sem.with_label(l);
        }
        let mut item_m = Modifier::new()
            .fill_max_width()
            .height(Dp(56.0))
            .semantics(sem);
        item_m =
            apply_m3_clickable_without_indication(item_m, &wr_source, is_enabled, move || cb());
        let pill_children: Vec<View> = vec![
            tint_content(item.icon, fg_icon),
            Box(Modifier::new().width(Dp(8.0))),
            label
                .map(|l| {
                    Text(l)
                        .color(fg_label)
                        .size(th.typography.label_large)
                        .single_line()
                })
                .unwrap_or_else(|| Box(Modifier::new())),
            badge
                .map(|b| {
                    Box(Modifier::new().padding_values(PaddingValues {
                        left: Dp(8.0),
                        ..PaddingValues::default()
                    }))
                    .child(b)
                })
                .unwrap_or(Box(Modifier::new())),
        ];
        let pill = Row(Modifier::new()
            .height(Dp(56.0))
            .clip_rounded(Dp(28.0))
            .background(bg)
            .interaction_source(&wr_source)
            .indication(ripple(RippleConfig {
                color: Some(config.content_color),
                bounded: true,
                ..Default::default()
            }))
            .align_items(AlignItems::CENTER)
            .padding_values(PaddingValues {
                left: Dp(16.0),
                right: Dp(16.0),
                top: Dp::ZERO,
                bottom: Dp::ZERO,
            }))
        .with_children(pill_children);
        let row = Row(Modifier::new()
            .fill_max_width()
            .height(Dp(56.0))
            .align_items(AlignItems::CENTER)
            .padding_values(PaddingValues {
                left: if rtl { Dp::ZERO } else { Dp(20.0) },
                right: if rtl { Dp(20.0) } else { Dp::ZERO },
                top: Dp::ZERO,
                bottom: Dp::ZERO,
            }))
        .child(pill);
        item_views.push(Box(item_m).child(row));
    }

    with_content_color(config.content_color, move || {
        Column(
            Modifier::new()
                .padding_values({
                    let content_padding = config.content_padding.unwrap_or(PaddingValues {
                        left: Dp::ZERO,
                        right: Dp::ZERO,
                        top: Dp(44.0),
                        bottom: Dp::ZERO,
                    });
                    PaddingValues {
                        left: content_padding.left + left_inset,
                        right: content_padding.right + right_inset,
                        top: content_padding.top + top_inset,
                        bottom: content_padding.bottom + bottom_inset,
                    }
                })
                .width(width)
                .fill_max_height()
                .background(config.container_color)
                .clip_rounded(config.shape_radius.unwrap_or(Dp::ZERO))
                .align_items(AlignItems::START)
                .semantics(
                    Semantics::new(Role::Container)
                        .with_selectable_group()
                        .with_traversal_group(),
                )
                .then(config.modifier),
        )
        .child((
            Column(Modifier::new()).with_children(top_children),
            Box(Modifier::new()
                .flex_grow(1.0)
                .justify_content(config.vertical_arrangement))
            .child(Column(Modifier::new().fill_max_width()).with_children(item_views)),
        ))
    })
}

pub fn WideNavigationRail(
    selected_index: usize,
    items: Vec<NavRailItem>,
    header: Option<View>,
    fab: Option<View>,
    config: NavigationRailConfig,
) -> View {
    if config.width >= NavigationRailDefaults::EXPANDED_MIN_WIDTH {
        return wide_expanded_rail(selected_index, items, header, fab, config);
    }
    let mut config = config;
    if config.width < NavigationRailDefaults::COLLAPSED_WIDTH {
        config.width = NavigationRailDefaults::COLLAPSED_WIDTH;
    }
    let items = items
        .into_iter()
        .map(|mut item| {
            item.always_show_label = true;
            item
        })
        .collect();
    NavigationRail(selected_index, items, header, fab, config)
}

/// Wide navigation rail whose width can be dragged between the collapsed and
/// expanded sizes (Compose's wide rail drag handle).
///
/// The width follows `state`, animates on change, and a strip on the trailing
/// edge drags it: past a quarter of the range the state expands or collapses.
pub fn WideNavigationRailDraggable(
    selected_index: usize,
    items: Vec<NavRailItem>,
    header: Option<View>,
    fab: Option<View>,
    state: Rc<WideNavigationRailState>,
    mut config: NavigationRailConfig,
) -> View {
    let id = remember(|| NAVRAIL_COUNTER.fetch_add(1, Ordering::Relaxed));
    let collapsed = NavigationRailDefaults::COLLAPSED_WIDTH.0;
    let expanded = NavigationRailDefaults::EXPANDED_MIN_WIDTH.0;
    let animated = animate_f32(
        format!("wide_rail_width_{id}"),
        if state.is_expanded() {
            expanded
        } else {
            collapsed
        },
        theme().motion.default_spatial,
    );
    let drag = remember_mutable_with_key(format!("wide_rail_drag_{id}"), || 0.0f32);
    let rtl = locals::text_direction() == locals::TextDirection::Rtl;
    let width = Dp((animated + *drag.get()).clamp(collapsed, expanded));
    config.width = width;
    let rail = WideNavigationRail(selected_index, items, header, fab, config);

    let settle = {
        let state = state.clone();
        let drag = drag.clone();
        move || {
            let travelled = drag.with(|offset| *offset);
            drag.set(0.0);
            let range = expanded - collapsed;
            if travelled.abs() > range * 0.25 {
                if travelled > 0.0 {
                    state.expand();
                } else {
                    state.collapse();
                }
            }
            request_frame();
        }
    };
    let on_drag = {
        let drag = drag.clone();
        move |delta: Vec2| {
            let dx = if rtl { -delta.x } else { delta.x };
            drag.update(|offset| *offset += dx);
            request_frame();
        }
    };
    ZStack(Modifier::new().fill_max_height()).child((
        rail,
        Box(Modifier::new()
            .absolute()
            .inset(None, Some(Dp::ZERO), Some(Dp::ZERO), Some(Dp::ZERO))
            .width(Dp(12.0))
            .align_items(AlignItems::CENTER)
            .cursor(CursorIcon::EwResize)
            .draggable_with_end(on_drag, settle))
        .child(Box(Modifier::new()
            .width(Dp(4.0))
            .height(Dp(32.0))
            .offset(Dp(-2.0), Dp(0.0))
            .clip_rounded(Dp(2.0))
            .background(theme().outline_variant))),
    ))
}

/// Expanded/collapsed value of a wide navigation rail
/// (Compose `WideNavigationRailValue`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WideNavigationRailValue {
    #[default]
    Collapsed,
    Expanded,
}

/// State for [`ModalWideNavigationRail`]: collapsed, or expanded over a scrim.
pub struct WideNavigationRailState {
    expanded: Signal<bool>,
    target: Signal<bool>,
}

impl Default for WideNavigationRailState {
    fn default() -> Self {
        Self::new()
    }
}

impl WideNavigationRailState {
    pub fn new() -> Self {
        Self {
            expanded: signal(false),
            target: signal(false),
        }
    }

    pub fn is_expanded(&self) -> bool {
        self.expanded.get()
    }

    pub fn current_value(&self) -> WideNavigationRailValue {
        if self.expanded.get() {
            WideNavigationRailValue::Expanded
        } else {
            WideNavigationRailValue::Collapsed
        }
    }

    pub fn target_value(&self) -> WideNavigationRailValue {
        if self.target.get() {
            WideNavigationRailValue::Expanded
        } else {
            WideNavigationRailValue::Collapsed
        }
    }

    /// The rail switches value immediately, so this is only true between a
    /// request and the next composition.
    pub fn is_animating(&self) -> bool {
        self.expanded.get() != self.target.get()
    }

    pub fn expand(&self) {
        self.target.set(true);
        self.expanded.set(true);
    }

    pub fn collapse(&self) {
        self.target.set(false);
        self.expanded.set(false);
    }

    pub fn toggle(&self) {
        if self.expanded.get() {
            self.collapse();
        } else {
            self.expand();
        }
    }

    /// Jump straight to a value (Compose `snapTo`).
    pub fn snap_to(&self, value: WideNavigationRailValue) {
        let expanded = value == WideNavigationRailValue::Expanded;
        self.target.set(expanded);
        self.expanded.set(expanded);
    }
}

/// M3 modal wide navigation rail.
///
/// Collapsed it renders the compact [`NavigationRail`] (or nothing when
/// `hide_on_collapse`); expanded it covers the screen with a scrim and the
/// expanded wide rail above it. Tapping the scrim collapses it.
pub fn ModalWideNavigationRail(
    state: Rc<WideNavigationRailState>,
    selected_index: usize,
    items: Vec<NavRailItem>,
    header: Option<View>,
    fab: Option<View>,
    config: NavigationRailConfig,
    hide_on_collapse: bool,
) -> View {
    if !state.is_expanded() {
        if hide_on_collapse {
            return Box(Modifier::new());
        }
        let mut collapsed = config.clone();
        collapsed.width = NavigationRailDefaults::COLLAPSED_WIDTH;
        let items = items
            .into_iter()
            .map(|mut item| {
                item.always_show_label = true;
                item
            })
            .collect();
        return NavigationRail(selected_index, items, header, fab, collapsed);
    }
    let mut expanded_config = config.clone();
    if expanded_config.width < NavigationRailDefaults::EXPANDED_MIN_WIDTH {
        expanded_config.width = NavigationRailDefaults::EXPANDED_MIN_WIDTH;
    }
    let rtl = locals::text_direction() == locals::TextDirection::Rtl;
    let panel = Box(Modifier::new()
        .absolute()
        .inset(
            if rtl { None } else { Some(Dp::ZERO) },
            Some(Dp::ZERO),
            if rtl { Some(Dp::ZERO) } else { None },
            Some(Dp::ZERO),
        )
        .semantics(
            Semantics::new(Role::Container)
                .with_pane_title(l10n::get(MaterialString::WideNavigationRailPaneTitle)),
        ))
    .child(wide_expanded_rail(
        selected_index,
        items,
        header,
        fab,
        expanded_config,
    ));
    let collapse_state = state.clone();
    let scrim_source = remember(MutableInteractionSource::new);
    let mut scrim_m = Modifier::new()
        .fill_max_size()
        .background(theme().scrim.with_alpha(82))
        .semantics(Semantics::new(Role::Button).with_label(l10n::get(MaterialString::CloseRail)));
    scrim_m = apply_m3_clickable_without_indication(scrim_m, &scrim_source, true, {
        let collapse_state = collapse_state.clone();
        move || collapse_state.collapse()
    });
    let scrim = Box(scrim_m);
    let key_state = state.clone();
    repose_ui::ZStack(
        Modifier::new()
            .fill_max_size()
            .on_key_event(move |ev| {
                let action = repose_core::shortcuts::resolve_action(
                    repose_core::shortcuts::KeyChord::new(ev.key.clone(), ev.modifiers),
                );
                let is_back = ev.key == Key::Escape
                    || matches!(action, Some(repose_core::shortcuts::Action::Back));
                if is_back
                    && ev.event_type == KeyEventType::Down
                    && !ev.is_repeat
                    && key_state.is_expanded()
                {
                    key_state.collapse();
                    true
                } else {
                    false
                }
            })
            .then(config.modifier),
    )
    .child((scrim, panel))
}

#[cfg(test)]
mod tests {
    use super::*;
    use repose_ui_test::UiTest;

    fn rail_width(ui: &UiTest) -> f32 {
        ui.frame()
            .scene
            .nodes
            .iter()
            .filter_map(|node| match node {
                SceneNode::Rect { rect, .. } => Some(rect.w),
                _ => None,
            })
            .fold(0.0f32, f32::max)
    }

    #[test]
    fn rail_item_content_stays_inside_its_hit_rect() {
        let ui = UiTest::new((300, 500), move || {
            let item = |label: &str| NavRailItem {
                icon: Box(Modifier::new().size(Dp(24.0), Dp(24.0))),
                label: Some(label.into()),
                label_view: None,
                always_show_label: true,
                disabled_icon_color: None,
                disabled_label_color: None,
                on_click: Rc::new(|| {}),
                badge: None,
                enabled: true,
                interaction_source: None,
            };
            NavigationRail(
                0,
                vec![item("A"), item("B"), item("C")],
                None,
                None,
                NavigationRailConfig::default(),
            )
        });
        ui.advance_frames(3);
        let frame = ui.frame();
        for node in &frame.scene.nodes {
            if let SceneNode::Rect { rect, brush, .. } = node
                && rect.w > 8.0
            {
                println!("R {:?} {:?}", rect, brush);
            }
        }
        let items: Vec<Rect> = frame
            .hit_regions
            .iter()
            .filter(|hit| hit.rect.w > 30.0)
            .map(|hit| hit.rect)
            .collect();
        assert_eq!(items.len(), 3, "three rail items");
        for (index, label) in ["A", "B", "C"].iter().enumerate() {
            let rect = frame
                .scene
                .nodes
                .iter()
                .find_map(|node| match node {
                    SceneNode::Text { text, rect, .. } if text.as_ref() == *label => Some(*rect),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{label} painted"));
            let item = items[index];
            assert!(
                rect.y >= item.y - 0.5 && rect.y + rect.h <= item.y + item.h + 0.5,
                "label {label} at {rect:?} outside item {item:?}"
            );
        }
    }

    #[test]
    fn the_wide_rail_drags_between_widths() {
        let state = Rc::new(WideNavigationRailState::new());
        let read = state.clone();
        let ui = UiTest::new((400, 800), move || {
            let state = state.clone();
            WideNavigationRailDraggable(
                0,
                vec![NavRailItem {
                    icon: Box(Modifier::new().size(Dp(24.0), Dp(24.0))),
                    label: None,
                    label_view: None,
                    always_show_label: false,
                    disabled_icon_color: None,
                    disabled_label_color: None,
                    on_click: Rc::new(|| {}),
                    badge: None,
                    enabled: true,
                    interaction_source: None,
                }],
                None,
                None,
                state,
                NavigationRailConfig::default(),
            )
        });
        ui.advance_frames(3);
        let collapsed = rail_width(&ui);
        assert!((collapsed - 80.0).abs() < 1.0, "collapsed {collapsed}");

        let hit = ui
            .frame()
            .hit_regions
            .iter()
            .find(|hit| {
                hit.on_pointer_down.is_some()
                    && hit.on_pointer_move.is_some()
                    && hit.on_pointer_up.is_some()
            })
            .expect("the drag handle is interactive")
            .clone();
        let down = hit.on_pointer_down.clone().unwrap();
        let moved = hit.on_pointer_move.clone().unwrap();
        let up = hit.on_pointer_up.clone().unwrap();
        let event = |kind: PointerEventKind, x: f32| {
            PointerEvent::new(
                PointerId(0),
                PointerKind::Mouse,
                kind,
                Vec2 { x, y: 400.0 },
                1.0,
                Modifiers::default(),
            )
        };
        down(event(PointerEventKind::Down(PointerButton::Primary), 100.0));
        moved(event(PointerEventKind::Move, 200.0));
        up(event(PointerEventKind::Up(PointerButton::Primary), 200.0));
        assert!(read.is_expanded(), "a rightward drag expands the rail");
        ui.advance_frames(40);
        let expanded = rail_width(&ui);
        assert!((expanded - 220.0).abs() < 2.0, "expanded {expanded}");
    }
}
