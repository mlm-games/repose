#![allow(non_snake_case)]

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use repose_core::animation::AnimationSpec;
use repose_core::*;
use repose_ui::{
    Box, Column, Row, Text, TextStyle, ViewExt,
    anim::{animate_color, animate_f32, animate_f32_from},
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
    pub selected_icon_color: Color,
    pub selected_text_color: Color,
    pub unselected_icon_color: Color,
    pub unselected_text_color: Color,
    pub indicator_color: Color,
    pub width: Dp,
    pub item_radius: Dp,
    pub indicator_opacity: f32,
    pub item_spacing: Dp,
    pub indicator_width: Dp,
    pub indicator_height: Dp,
    pub always_show_label: bool,
}

impl Default for NavigationRailConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            container_color: NavigationRailDefaults::container_color(),
            selected_icon_color: NavigationRailDefaults::selected_icon_color(),
            selected_text_color: NavigationRailDefaults::selected_text_color(),
            unselected_icon_color: NavigationRailDefaults::unselected_icon_color(),
            unselected_text_color: NavigationRailDefaults::unselected_text_color(),
            indicator_color: NavigationRailDefaults::indicator_color(),
            width: NavigationRailDefaults::WIDTH,
            item_radius: NavigationRailDefaults::ITEM_RADIUS,
            indicator_opacity: NavigationRailDefaults::ITEM_ACTIVE_INDICATOR_OPACITY,
            item_spacing: NavigationRailDefaults::ITEM_SPACING,
            indicator_width: NavigationRailDefaults::ACTIVE_INDICATOR_WIDTH,
            indicator_height: NavigationRailDefaults::ACTIVE_INDICATOR_HEIGHT,
            always_show_label: true,
        }
    }
}

/// A destination entry inside a NavigationRail.
pub struct NavRailItem {
    pub icon: View,
    pub label: String,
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
fn rail_top_children(
    header: Option<View>,
    fab: Option<View>,
    horizontal: Dp,
    centered: bool,
) -> Vec<View> {
    let mut children: Vec<View> = Vec::new();
    let has_header = header.is_some();
    let has_fab = fab.is_some();
    let align = |m: Modifier| {
        if centered {
            m.align_self(AlignSelf::CENTER)
        } else {
            m
        }
    };
    if let Some(h) = header {
        children.push(
            Box(align(Modifier::new().padding_values(PaddingValues {
                left: horizontal,
                right: horizontal,
                top: Dp(12.0),
                bottom: Dp(12.0),
            })))
            .child(h),
        );
    }
    if let Some(f) = fab {
        children.push(
            Box(align(Modifier::new().padding_values(PaddingValues {
                left: horizontal,
                right: horizontal,
                top: Dp(8.0),
                bottom: Dp(8.0),
            })))
            .child(f),
        );
    }
    if has_header || has_fab {
        children.push(Box(Modifier::new().fill_max_width().height(Dp(8.0))));
    }
    children
}

fn rail_item_colors(
    config: &NavigationRailConfig,
    selected: bool,
    enabled: bool,
) -> (Color, Color) {
    let icon = if !enabled {
        config.unselected_icon_color.with_alpha_f32(0.38)
    } else if selected {
        config.selected_icon_color
    } else {
        config.unselected_icon_color
    };
    let label = if !enabled {
        config.unselected_text_color.with_alpha_f32(0.38)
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
    let default_effects = AnimationSpec::spring_crit(40.0);

    let top_children = rail_top_children(header, fab, Dp(12.0), true);
    let mut item_views: Vec<View> = Vec::new();

    for (i, item) in items.into_iter().enumerate() {
        let selected = i == selected_index;
        let is_enabled = item.enabled;

        let (icon_target, label_target) = rail_item_colors(&config, selected, is_enabled);
        let fg = animate_color(format!("nr_fg_{}_{}", id, i), icon_target, default_effects);
        let fg_label = animate_color(format!("nr_fl_{}_{}", id, i), label_target, default_effects);
        let bg = animate_color(
            format!("nr_bg_{}_{}", id, i),
            if selected {
                config.indicator_color
            } else {
                Color::TRANSPARENT
            },
            default_effects,
        );
        let label_alpha = animate_f32(
            format!("nr_la_{}_{}", id, i),
            if config.always_show_label || selected {
                1.0
            } else {
                0.0
            },
            default_effects,
        );
        let indicator_w = Dp(animate_f32_from(
            format!("nr_iw_{}_{}", id, i),
            0.0,
            if selected {
                config.indicator_width.0
            } else {
                0.0
            },
            th.motion.fast_spatial,
        ));

        let cb = item.on_click.clone();
        let nr_source: Rc<MutableInteractionSource> = item
            .interaction_source
            .clone()
            .map(Rc::new)
            .unwrap_or_else(|| remember(MutableInteractionSource::new));

        let item_width = remember_mutable_with_key(format!("rail_w_{}_{}", id, i), || 0.0f32);
        let mut item_m = Modifier::new()
            .fill_max_width()
            .min_height(NavigationRailDefaults::ITEM_MIN_HEIGHT)
            .propagate_min_constraints(true)
            .padding_values(PaddingValues {
                left: Dp(4.0),
                right: Dp(4.0),
                top: Dp(4.0),
                bottom: Dp(4.0),
            })
            .align_items(AlignItems::CENTER)
            .justify_content(JustifyContent::CENTER)
            .on_size_changed({
                let w = item_width.clone();
                move |size| w.set_neq(size.x)
            })
            .semantics(Semantics::new(Role::Tab).with_label(&item.label));

        item_m = apply_m3_clickable_without_indication(item_m, &nr_source, is_enabled, {
            let cb = cb.clone();
            move || cb()
        });

        let measured_width = *item_width.get();
        let bg_m = Modifier::new()
            .absolute()
            .inset(
                Some((Dp(24.0) - indicator_w) / 2.0),
                Some((Dp(24.0) - config.indicator_height) / 2.0),
                None,
                None,
            )
            .width(indicator_w)
            .height(config.indicator_height)
            .background(bg)
            .clip_rounded(config.item_radius);

        let dx = (Dp(measured_width) - config.indicator_width) / 2.0;
        let pill_m = Modifier::new()
            .absolute()
            .inset(
                Some((Dp(24.0) - config.indicator_width) / 2.0),
                Some((Dp(24.0) - config.indicator_height) / 2.0),
                None,
                None,
            )
            .width(config.indicator_width)
            .height(config.indicator_height)
            .clip_rounded(config.item_radius)
            .interaction_source(&nr_source)
            .indication(ripple(RippleConfig {
                color: Some(th.on_surface),
                bounded: true,
                press_offset: if measured_width > 0.0 {
                    Some(Vec2 {
                        x: dx.to_px().0,
                        y: 0.0,
                    })
                } else {
                    None
                },
                ..Default::default()
            }));

        item_views.push(
            Column(item_m).child((
                Column(Modifier::new()).child((
                    Box(Modifier::new().size(Dp(24.0), Dp(24.0))).child((
                        Box(bg_m),
                        with_content_color(fg, move || item.icon),
                        Box(pill_m),
                    )),
                    item.badge
                        .map(|b| {
                            Box(Modifier::new()
                                .absolute()
                                .inset(None, None, None, Some(Dp(0.0))))
                            .child(b)
                        })
                        .unwrap_or(Box(Modifier::new())),
                )),
                Box(Modifier::new()
                    .fill_max_width()
                    .height(Dp(20.0 * label_alpha))
                    .clip_rounded(Dp::ZERO))
                .child(
                    Column(Modifier::new()).child((
                        Box(Modifier::new().fill_max_width().height(Dp(4.0))),
                        Text(item.label)
                            .color(fg_label)
                            .size(th.typography.label_medium)
                            .single_line()
                            .modifier(Modifier::new().alpha(label_alpha)),
                    )),
                ),
            )),
        );
    }

    Column(
        Modifier::new()
            .padding_values(PaddingValues {
                top: Dp(4.0),
                ..PaddingValues::default()
            })
            .min_width(config.width)
            .fill_max_height()
            .background(config.container_color)
            .align_items(AlignItems::CENTER)
            .semantics(Semantics::new(Role::Container).with_selectable_group())
            .then(config.modifier),
    )
    .child((
        Column(Modifier::new()).with_children(top_children),
        Box(Modifier::new().flex_grow(1.0)).child(
            Column(
                Modifier::new()
                    .fill_max_width()
                    .gap(NavigationRailDefaults::ITEM_SPACING)
                    .align_items(AlignItems::CENTER),
            )
            .with_children(item_views),
        ),
    ))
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
    let default_effects = AnimationSpec::spring_crit(40.0);
    let width = Dp(config.width.0.clamp(220.0, 360.0));

    let top_children = rail_top_children(header, fab, Dp(16.0), false);

    let mut item_views: Vec<View> = Vec::new();
    for (i, item) in items.into_iter().enumerate() {
        let selected = i == selected_index;
        let is_enabled = item.enabled;
        let (icon_target, label_target) = rail_item_colors(&config, selected, is_enabled);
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
        let mut item_m = Modifier::new()
            .fill_max_width()
            .min_height(Dp(56.0))
            .clip_rounded(Dp(28.0))
            .semantics(Semantics::new(Role::Tab).with_label(&label));
        item_m =
            super::util::apply_m3_clickable(item_m, &wr_source, fg_icon, is_enabled, move || cb());
        let row_children: View = Row(Modifier::new()
            .fill_max_width()
            .align_items(AlignItems::CENTER)
            .padding_values(PaddingValues {
                left: Dp(20.0),
                right: Dp(20.0),
                top: Dp::ZERO,
                bottom: Dp::ZERO,
            }))
        .child((
            Box(Modifier::new()
                .size(Dp(56.0), Dp(56.0))
                .content_alignment(Alignment::Center))
            .child(with_content_color(fg_icon, move || item.icon)),
            Box(Modifier::new().width(Dp(8.0))),
            Text(label)
                .color(fg_label)
                .size(th.typography.label_large)
                .single_line(),
            badge
                .map(|b| {
                    Box(Modifier::new().padding_values(PaddingValues {
                        left: Dp(8.0),
                        ..PaddingValues::default()
                    }))
                    .child(b)
                })
                .unwrap_or(Box(Modifier::new())),
        ));
        item_views.push(
            Box(item_m).child((
                Box(Modifier::new()
                    .absolute()
                    .inset(
                        Some(Dp::ZERO),
                        Some(Dp::ZERO),
                        Some(Dp::ZERO),
                        Some(Dp::ZERO),
                    )
                    .fill_max_size()
                    .background(bg)
                    .clip_rounded(Dp(28.0))),
                row_children,
            )),
        );
    }

    Column(
        Modifier::new()
            .padding_values(PaddingValues {
                top: Dp(4.0),
                ..PaddingValues::default()
            })
            .width(width)
            .fill_max_height()
            .background(config.container_color)
            .align_items(AlignItems::START)
            .semantics(
                Semantics::new(Role::Container)
                    .with_selectable_group()
                    .with_pane_title(l10n::get(MaterialString::WideNavigationRailPaneTitle)),
            )
            .then(config.modifier),
    )
    .child((
        Column(Modifier::new()).with_children(top_children),
        Box(Modifier::new().flex_grow(1.0)).child(
            Column(
                Modifier::new()
                    .fill_max_width()
                    .gap(config.item_spacing)
                    .padding_values(PaddingValues {
                        left: Dp(12.0),
                        right: Dp(12.0),
                        ..PaddingValues::default()
                    }),
            )
            .with_children(item_views),
        ),
    ))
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
    NavigationRail(selected_index, items, header, fab, config)
}

/// State for [`ModalWideNavigationRail`]: collapsed, or expanded over a scrim.
pub struct WideNavigationRailState {
    expanded: Signal<bool>,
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
        }
    }

    pub fn is_expanded(&self) -> bool {
        self.expanded.get()
    }

    pub fn expand(&self) {
        self.expanded.set(true);
    }

    pub fn collapse(&self) {
        self.expanded.set(false);
    }

    pub fn toggle(&self) {
        self.expanded.set(!self.expanded.get());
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
        return NavigationRail(selected_index, items, header, fab, collapsed);
    }
    let mut expanded_config = config.clone();
    if expanded_config.width < NavigationRailDefaults::EXPANDED_MIN_WIDTH {
        expanded_config.width = NavigationRailDefaults::EXPANDED_MIN_WIDTH;
    }
    let panel = wide_expanded_rail(selected_index, items, header, fab, expanded_config);
    let collapse_state = state.clone();
    let scrim = Box(Modifier::new()
        .fill_max_size()
        .background(theme().scrim.with_alpha(82))
        .semantics(Semantics::new(Role::Button).with_label(l10n::get(MaterialString::CloseRail)))
        .clickable()
        .on_click(move || collapse_state.collapse()));
    repose_ui::ZStack(Modifier::new().fill_max_size().then(config.modifier)).child((scrim, panel))
}
