#![allow(non_snake_case)]

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use repose_core::*;
use repose_ui::{
    Box, Column, Row, Text, TextStyle, ViewExt,
    anim::{animate_color, animate_f32},
    tint_content,
};

use crate::ripple::{RippleConfig, ripple};

use super::util::{apply_m3_clickable_without_indication, apply_tonal_elevation};
use super::*;

static NAVBAR_COUNTER: AtomicU64 = AtomicU64::new(0);

pub(super) struct NavigationIndicator {
    pub width: Dp,
    pub alpha: f32,
    pub label_alpha: f32,
    pub offset: f32,
    pub gap: Dp,
    /// Selection progress, 0 unselected .. 1 selected.
    pub progress: f32,
}

pub(super) fn navigation_indicator(
    key: &str,
    selected: bool,
    show_label: bool,
    width: Dp,
    height: Dp,
) -> NavigationIndicator {
    let motion = theme().motion;
    let target = if selected { 1.0 } else { 0.0 };
    let alpha = animate_f32(format!("{key}:alpha"), target, motion.default_effects).clamp(0.0, 1.0);
    let size = animate_f32(format!("{key}:size"), target, motion.fast_spatial).max(0.0);
    let gap = (height - Dp(24.0)) * 0.5 + Dp(4.0);
    let offset = if show_label {
        0.0
    } else {
        (gap + Sp(16.0).to_dp()).to_px().0 * 0.5 * (1.0 - size)
    };
    NavigationIndicator {
        width: width * size,
        alpha,
        label_alpha: if show_label { 1.0 } else { alpha },
        offset,
        gap,
        progress: size.clamp(0.0, 1.0),
    }
}

/// Configuration for [`NavigationBar`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ShortNavigationBarArrangement {
    #[default]
    EqualWeight,
    Centered,
}

pub struct NavigationBarConfig {
    pub modifier: Modifier,
    pub container_color: Color,
    pub content_color: Color,
    pub selected_icon_color: Color,
    pub selected_text_color: Color,
    pub unselected_icon_color: Color,
    pub unselected_text_color: Color,
    pub indicator_color: Color,
    pub height: Dp,
    pub tonal_elevation: Dp,
    pub indicator_opacity: f32,
    pub indicator_radius: Dp,
    pub item_spacing: Dp,
    pub indicator_width: Dp,
    pub indicator_height: Dp,
    pub always_show_label: bool,
    pub disabled_icon_color: Color,
    pub disabled_text_color: Color,
    pub window_insets: Option<repose_core::locals::WindowInsets>,
    /// Short navigation bar arrangement (Compose
    /// `ShortNavigationBarArrangement`): equal-width items or content-width
    /// items centered in the bar.
    pub arrangement: ShortNavigationBarArrangement,
    /// Lay items out horizontally (icon before label) like short navigation
    /// bars on medium/expanded windows.
    pub horizontal_items: bool,
}

impl Default for NavigationBarConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            container_color: NavigationBarDefaults::container_color(),
            content_color: NavigationBarDefaults::content_color(),
            selected_icon_color: NavigationBarDefaults::selected_icon_color(),
            selected_text_color: NavigationBarDefaults::selected_text_color(),
            unselected_icon_color: NavigationBarDefaults::unselected_icon_color(),
            unselected_text_color: NavigationBarDefaults::unselected_text_color(),
            indicator_color: NavigationBarDefaults::indicator_color(),
            height: NavigationBarDefaults::HEIGHT,
            tonal_elevation: NavigationBarDefaults::TONAL_ELEVATION,
            indicator_opacity: NavigationBarDefaults::ITEM_ACTIVE_INDICATOR_OPACITY,
            indicator_radius: NavigationBarDefaults::INDICATOR_RADIUS,
            item_spacing: NavigationBarDefaults::ITEM_SPACING,
            indicator_width: NavigationBarDefaults::ACTIVE_INDICATOR_WIDTH,
            indicator_height: NavigationBarDefaults::ACTIVE_INDICATOR_HEIGHT,
            always_show_label: true,
            disabled_icon_color: theme().on_surface.with_alpha_f32(0.38),
            disabled_text_color: theme().on_surface.with_alpha_f32(0.38),
            window_insets: None,
            arrangement: ShortNavigationBarArrangement::EqualWeight,
            horizontal_items: false,
        }
    }
}

/// M3 Navigation Bar - a bottom navigation bar with animated selection.
/// Colors and indicator background transition with 200ms FastOutSlowIn.
pub fn NavigationBar(
    selected_index: usize,
    items: Vec<NavItem>,
    config: NavigationBarConfig,
) -> View {
    let th = theme();
    let id = remember(|| NAVBAR_COUNTER.fetch_add(1, Ordering::Relaxed));
    let insets = config.window_insets.unwrap_or_else(|| {
        let current = repose_core::locals::window_insets();
        repose_core::locals::WindowInsets {
            top: 0.0,
            bottom: current.bottom,
            left: current.left,
            right: current.right,
            ime_bottom: 0.0,
            corner_radius: 0.0,
        }
    });
    let bottom_inset = Px(insets.bottom).to_dp();
    let side_insets = (Px(insets.left).to_dp(), Px(insets.right).to_dp());

    let mut bar_m = Modifier::new()
        .fill_max_width()
        .min_height(config.height + bottom_inset)
        .background(config.container_color)
        .then(config.modifier);
    bar_m = apply_tonal_elevation(bar_m, config.tonal_elevation, config.container_color);

    Box(bar_m).child(
        Row(Modifier::new()
            .fill_max_size()
            .align_items(AlignItems::CENTER)
            .justify_content(
                if config.arrangement == ShortNavigationBarArrangement::Centered {
                    JustifyContent::CENTER
                } else {
                    JustifyContent::FLEX_START
                },
            )
            .column_gap(config.item_spacing)
            .padding_values(PaddingValues {
                left: side_insets.0,
                right: side_insets.1,
                top: Dp::ZERO,
                bottom: bottom_inset,
            })
            .semantics(Semantics::new(Role::Container).with_selectable_group()))
        .child(
            items
                .into_iter()
                .enumerate()
                .map(|(i, item)| {
                    let selected = i == selected_index;
                    let is_enabled = item.enabled;
                    let default_effects = th.motion.default_effects;
                    let disabled_icon = config.disabled_icon_color;
                    let disabled_text = config.disabled_text_color;
                    let icon_target = if !is_enabled {
                        disabled_icon
                    } else if selected {
                        config.selected_icon_color
                    } else {
                        config.unselected_icon_color
                    };
                    let label_target = if !is_enabled {
                        disabled_text
                    } else if selected {
                        config.selected_text_color
                    } else {
                        config.unselected_text_color
                    };
                    let fg_icon =
                        animate_color(format!("nb_fi_{}_{}", id, i), icon_target, default_effects);
                    let fg_label =
                        animate_color(format!("nb_fl_{}_{}", id, i), label_target, default_effects);
                    let indicator = navigation_indicator(
                        &format!("nb_{id}_{i}"),
                        selected,
                        item.always_show_label && config.always_show_label,
                        config.indicator_width,
                        config.indicator_height,
                    );
                    let indicator_w = indicator.width;
                    let indicator_bg = config.indicator_color.with_alpha_f32(
                        indicator.alpha
                            * config.indicator_opacity
                            * config.indicator_color.3 as f32
                            / 255.0,
                    );
                    let cb = item.on_click.clone();
                    let nb_source: Rc<MutableInteractionSource> = item
                        .interaction_source
                        .clone()
                        .map(Rc::new)
                        .unwrap_or_else(|| {
                            remember_with_key(
                                format!("nb_src_{}_{}", id, i),
                                MutableInteractionSource::new,
                            )
                        });

                    let item_width =
                        remember_mutable_with_key(format!("nb_w_{}_{}", id, i), || 0.0f32);
                    let mut item_m = Modifier::new()
                        .fill_max_height()
                        .propagate_min_constraints(true)
                        .on_size_changed({
                            let w = item_width.clone();
                            move |size| w.set_neq(size.x)
                        })
                        .semantics(
                            Semantics::new(Role::Tab)
                                .with_label(&item.label)
                                .with_selected(selected),
                        );
                    item_m = if config.arrangement == ShortNavigationBarArrangement::Centered {
                        item_m.min_width(Dp(48.0))
                    } else {
                        item_m.weight(1.0)
                    };

                    item_m =
                        apply_m3_clickable_without_indication(item_m, &nb_source, is_enabled, {
                            let cb = cb.clone();
                            move || cb()
                        });

                    let measured_width = *item_width.get();
                    let icon_view = tint_content(item.icon, fg_icon);
                    let label_view = match item.label_view.clone() {
                        Some(view) => with_content_color(fg_label, || view)
                            .modifier(Modifier::new().alpha(indicator.label_alpha)),
                        None => Text(item.label)
                            .color(fg_label)
                            .size(th.typography.label_medium)
                            .line_height(Sp(16.0))
                            .single_line()
                            .modifier(Modifier::new().alpha(indicator.label_alpha)),
                    };
                    let view = if config.horizontal_items {
                        // Compose's horizontal item puts the active indicator
                        // behind the whole icon+label pill, not just the icon.
                        // The horizontal item's indicator is taller than the
                        // vertical one (NavigationBarHorizontalItemTokens).
                        let pill = Row(Modifier::new()
                            .height(Dp(40.0))
                            .align_items(AlignItems::CENTER)
                            .justify_content(JustifyContent::CENTER)
                            .padding_values(PaddingValues {
                                left: Dp(16.0),
                                right: Dp(16.0),
                                top: Dp(0.0),
                                bottom: Dp(0.0),
                            })
                            .clip_rounded(config.indicator_radius)
                            .background(indicator_bg)
                            .interaction_source(&nb_source)
                            .indication(ripple(RippleConfig {
                                color: Some(config.content_color),
                                bounded: true,
                                ..Default::default()
                            })))
                        .child((
                            icon_view,
                            Box(Modifier::new().width(Dp(4.0))),
                            // The start-icon item never hides its label.
                            label_view.modifier(Modifier::new().alpha(1.0)),
                        ));
                        Box(item_m).child(
                            Row(Modifier::new()
                                .fill_max_size()
                                .align_items(AlignItems::CENTER)
                                .justify_content(JustifyContent::CENTER))
                            .child(pill),
                        )
                    } else {
                        let pill_dx = (Px(measured_width).to_dp() - config.indicator_width) / 2.0;
                        let pill_dy = Dp(12.0);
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
                            .clip_rounded(config.indicator_radius)
                            .interaction_source(&nb_source)
                            .indication(ripple(RippleConfig {
                                color: Some(config.content_color),
                                bounded: true,
                                press_offset: if measured_width > 0.0 {
                                    Some(Vec2 {
                                        x: pill_dx.to_px().0,
                                        y: pill_dy.to_px().0,
                                    })
                                } else {
                                    None
                                },
                                ..Default::default()
                            }));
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
                            .background(indicator_bg)
                            .clip_rounded(config.indicator_radius)
                            .state_colors(StateColors {
                                default: Color::TRANSPARENT,
                                hovered: Color::TRANSPARENT,
                                focused: Color::TRANSPARENT,
                                pressed: Color::TRANSPARENT,
                                dragged: Color::TRANSPARENT,
                                disabled: Color::TRANSPARENT,
                            });

                        let icon_slot = Column(
                            Modifier::new()
                                .size(Dp(24.0), Dp(24.0))
                                .align_items(AlignItems::CENTER)
                                .justify_content(JustifyContent::CENTER),
                        )
                        .child((Box(bg_m), icon_view, Box(pill_m)));
                        Box(item_m).child(
                            Column(
                                Modifier::new()
                                    .fill_max_size()
                                    .translate(0.0, indicator.offset)
                                    .align_items(AlignItems::CENTER)
                                    .justify_content(JustifyContent::CENTER),
                            )
                            .child((
                                icon_slot,
                                Box(Modifier::new().height(indicator.gap)),
                                label_view,
                            )),
                        )
                    };
                    view
                })
                .collect::<Vec<_>>(),
        ),
    )
}

pub struct NavItem {
    pub icon: View,
    pub label: String,
    /// Arbitrary label content, used instead of `label` when set
    /// (Compose `label` slot).
    pub label_view: Option<View>,
    pub on_click: Rc<dyn Fn()>,
    pub enabled: bool,
    pub interaction_source: Option<MutableInteractionSource>,
    pub always_show_label: bool,
}

impl NavItem {
    /// Construct with every optional slot empty, so a new field here does not
    /// break hosts that build items in a struct literal.
    pub fn new(icon: View, label: impl Into<String>, on_click: impl Fn() + 'static) -> Self {
        Self {
            icon,
            label: label.into(),
            label_view: None,
            on_click: Rc::new(on_click),
            enabled: true,
            interaction_source: None,
            always_show_label: false,
        }
    }
}

pub fn ShortNavigationBar(
    selected_index: usize,
    items: Vec<NavItem>,
    config: NavigationBarConfig,
) -> View {
    let mut config = config;
    config.height = Dp(64.0);
    NavigationBar(selected_index, items, config)
}
