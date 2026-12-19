#![allow(non_snake_case)]

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use repose_core::*;
use repose_ui::anim_ext::{
    AnimatedVisibility, AnimatedVisibilityConfig, EnterTransition, ExitTransition, fadeIn, fadeOut,
};
use repose_ui::{Box, Row, Text, TextStyle, ViewExt};

static EXTENDED_FAB_COUNTER: AtomicU64 = AtomicU64::new(0);

use super::util::{apply_m3_clickable, with_button_semantics};
use super::*;

/// Configuration for FAB components.
#[derive(Clone, Debug)]
pub struct FABConfig {
    pub modifier: Modifier,
    pub enabled: bool,
    pub container_color: Color,
    pub content_color: Color,
    pub state_elevation: StateElevation,
    pub shape_radius: Dp,
    pub size: Dp,
    pub interaction_source: Option<MutableInteractionSource>,
    /// Extended FABs only: when false, only the icon shows (Compose `expanded`).
    pub expanded: bool,
}

impl Default for FABConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            enabled: true,
            container_color: FABDefaults::container_color(),
            content_color: FABDefaults::content_color(),
            state_elevation: FABDefaults::state_elevation(),
            shape_radius: FABDefaults::SHAPE_RADIUS,
            size: FABDefaults::SIZE,
            interaction_source: None,
            expanded: true,
        }
    }
}

fn fab_impl(icon: View, on_click: impl Fn() + 'static, config: FABConfig) -> View {
    let th = theme();
    let is_enabled = config.enabled;
    let bg = if is_enabled {
        config.container_color
    } else {
        th.on_surface
            .with_alpha_f32(0.12)
            .composite_over(th.surface_container_low)
    };
    let content_color = if is_enabled {
        config.content_color
    } else {
        th.on_surface.with_alpha_f32(0.38)
    };

    let elev = if is_enabled {
        config.state_elevation
    } else {
        StateElevation {
            default: Dp::ZERO,
            hovered: Dp::ZERO,
            focused: Dp::ZERO,
            pressed: Dp::ZERO,
            dragged: Dp::ZERO,
            disabled: Dp::ZERO,
        }
    };

    let mut m = Modifier::new()
        .min_width(config.size)
        .min_height(config.size)
        .background(bg)
        .state_colors(StateColors {
            default: Color::TRANSPARENT,
            hovered: Color::TRANSPARENT,
            focused: Color::TRANSPARENT,
            pressed: Color::TRANSPARENT,
            dragged: Color::TRANSPARENT,
            disabled: Color::TRANSPARENT,
        })
        .state_elevation(elev)
        .clip_rounded(config.shape_radius)
        .align_items(AlignItems::CENTER)
        .justify_content(JustifyContent::CENTER)
        .then(config.modifier);

    let source: Rc<MutableInteractionSource> = config
        .interaction_source
        .map(Rc::new)
        .unwrap_or_else(|| remember(MutableInteractionSource::new));
    m = apply_m3_clickable(m, &source, content_color, is_enabled, on_click);
    m = with_button_semantics(m, is_enabled);

    super::util::min_interactive_wrap(
        Box(m).child(super::util::icon_content_with_color(content_color, icon)),
    )
}

/// M3 Floating Action Button (regular, 56dp).
pub fn FAB(icon: View, on_click: impl Fn() + 'static, config: FABConfig) -> View {
    fab_impl(icon, on_click, config)
}

/// M3 Expressive toggle FAB (Compose `ToggleFloatingActionButton`): content,
/// container/content colors and elevation morph between the unchecked and
/// checked states.
pub fn ToggleFloatingActionButton(
    checked: bool,
    on_checked_change: impl Fn(bool) + 'static,
    content: impl Fn(bool) -> View + 'static,
    mut config: FABConfig,
    unchecked_container: Color,
    checked_container: Color,
    unchecked_content: Color,
    checked_content: Color,
) -> View {
    let id = remember(unique_component_id);
    let progress = repose_ui::anim::animate_f32(
        format!("toggle-fab:{id}"),
        if checked { 1.0 } else { 0.0 },
        theme().motion.default_spatial,
    )
    .clamp(0.0, 1.0);
    config.container_color =
        super::util::lerp_color(unchecked_container, checked_container, progress);
    config.content_color = super::util::lerp_color(unchecked_content, checked_content, progress);
    let icon = repose_ui::anim_ext::Crossfade(
        checked,
        repose_ui::anim_ext::CrossfadeConfig {
            key: format!("toggle-fab:{id}"),
            spec: theme().motion.fast_effects,
        },
        content,
    );
    FAB(icon, move || on_checked_change(!checked), config)
}

fn variant_config(mut config: FABConfig, default_size: Dp, default_shape_radius: Dp) -> FABConfig {
    if config.size == FABDefaults::SIZE {
        config.size = default_size;
    }
    if config.shape_radius == FABDefaults::SHAPE_RADIUS {
        config.shape_radius = default_shape_radius;
    }
    config
}

/// M3 Small FAB (40dp).
pub fn SmallFAB(icon: View, on_click: impl Fn() + 'static, config: FABConfig) -> View {
    fab_impl(
        icon,
        on_click,
        variant_config(
            config,
            FABDefaults::SMALL_SIZE,
            FABDefaults::SMALL_SHAPE_RADIUS,
        ),
    )
}

/// M3 Large FAB (96dp).
pub fn LargeFAB(icon: View, on_click: impl Fn() + 'static, config: FABConfig) -> View {
    fab_impl(
        icon,
        on_click,
        variant_config(
            config,
            FABDefaults::LARGE_SIZE,
            FABDefaults::LARGE_SHAPE_RADIUS,
        ),
    )
}

/// M3 Medium FAB (80dp).
pub fn MediumFAB(icon: View, on_click: impl Fn() + 'static, config: FABConfig) -> View {
    fab_impl(
        icon,
        on_click,
        variant_config(
            config,
            FABDefaults::MEDIUM_SIZE,
            FABDefaults::MEDIUM_SHAPE_RADIUS,
        ),
    )
}

fn extended_fab_impl(
    icon: Option<View>,
    label: String,
    on_click: impl Fn() + 'static,
    config: FABConfig,
    min_width: Dp,
    pad_start_icon: Dp,
    pad_start_no_icon: Dp,
    pad_end: Dp,
    icon_gap: Dp,
    forced_icon_size: Option<Dp>,
    text_size: Sp,
) -> View {
    let th = theme();
    let has_icon = icon.is_some();
    let is_enabled = config.enabled;
    let bg = if is_enabled {
        config.container_color
    } else {
        th.on_surface
            .with_alpha_f32(0.12)
            .composite_over(th.surface_container_low)
    };
    let content_color = if is_enabled {
        config.content_color
    } else {
        th.on_surface.with_alpha_f32(0.38)
    };

    let elev = if is_enabled {
        config.state_elevation
    } else {
        StateElevation {
            default: Dp::ZERO,
            hovered: Dp::ZERO,
            focused: Dp::ZERO,
            pressed: Dp::ZERO,
            dragged: Dp::ZERO,
            disabled: Dp::ZERO,
        }
    };

    let source: Rc<MutableInteractionSource> = config
        .interaction_source
        .clone()
        .map(Rc::new)
        .unwrap_or_else(|| remember(MutableInteractionSource::new));

    let expanded = config.expanded;
    let mut m = Modifier::new()
        .height(config.size)
        .min_width(if expanded {
            config.size.max(min_width)
        } else {
            config.size
        })
        .background(bg)
        .state_colors(StateColors {
            default: Color::TRANSPARENT,
            hovered: Color::TRANSPARENT,
            focused: Color::TRANSPARENT,
            pressed: Color::TRANSPARENT,
            dragged: Color::TRANSPARENT,
            disabled: Color::TRANSPARENT,
        })
        .state_elevation(elev)
        .clip_rounded(config.shape_radius)
        .padding_values({
            let (start, end) = if expanded {
                (
                    if has_icon {
                        pad_start_icon
                    } else {
                        pad_start_no_icon
                    },
                    pad_end,
                )
            } else {
                (Dp::ZERO, Dp::ZERO)
            };
            if locals::text_direction() == locals::TextDirection::Rtl {
                PaddingValues {
                    left: end,
                    right: start,
                    top: Dp::ZERO,
                    bottom: Dp::ZERO,
                }
            } else {
                PaddingValues {
                    left: start,
                    right: end,
                    top: Dp::ZERO,
                    bottom: Dp::ZERO,
                }
            }
        })
        .align_items(AlignItems::CENTER);

    m = apply_m3_clickable(m, &source, content_color, is_enabled, on_click);
    m = with_button_semantics(m, is_enabled);
    m = m.then(config.modifier);
    let icon_view = match (icon, forced_icon_size) {
        (Some(v), Some(sz)) => Box(Modifier::new()
            .size(sz, sz)
            .content_alignment(Alignment::Center))
        .child(super::util::icon_content_with_color(content_color, v)),
        (Some(v), None) => super::util::icon_content_with_color(content_color, v),
        (None, _) => Box(Modifier::new()),
    };
    let fab_id = remember(|| EXTENDED_FAB_COUNTER.fetch_add(1, Ordering::Relaxed));
    let label_view = AnimatedVisibility(
        expanded,
        Row(Modifier::new().align_items(AlignItems::CENTER)).child((
            Box(Modifier::new().width(if has_icon { icon_gap } else { Dp::ZERO })),
            Text(label)
                .color(content_color)
                .size(text_size)
                .single_line(),
        )),
        AnimatedVisibilityConfig {
            key: format!("extfab:{fab_id}"),
            spec: th.motion.fast_spatial,
            enter: fadeIn(th.motion.default_effects)
                + EnterTransition::ExpandHorizontally {
                    clip: true,
                    expand_from: 0.0,
                    spec: Some(th.motion.fast_spatial),
                },
            exit: fadeOut(th.motion.fast_effects)
                + ExitTransition::ShrinkHorizontally {
                    clip: true,
                    shrink_towards: 0.0,
                    spec: Some(th.motion.default_spatial),
                },
        },
    );
    let row_modifier = if expanded {
        m
    } else {
        m.justify_content(JustifyContent::CENTER)
    };
    Row(row_modifier).child((icon_view, label_view))
}

/// M3 Extended FAB - FAB with icon + label.
pub fn ExtendedFAB(
    icon: Option<View>,
    label: impl Into<String>,
    on_click: impl Fn() + 'static,
    config: FABConfig,
) -> View {
    let text_size = theme().typography.label_large.font_size;
    extended_fab_impl(
        icon,
        label.into(),
        on_click,
        config,
        Dp(80.0),
        Dp(16.0),
        Dp(20.0),
        Dp(20.0),
        Dp(12.0),
        None,
        text_size,
    )
}

/// M3 Small Extended FAB (56dp, 16dp paddings, TitleMedium label).
pub fn SmallExtendedFAB(
    icon: Option<View>,
    label: impl Into<String>,
    on_click: impl Fn() + 'static,
    config: FABConfig,
) -> View {
    let text_size = theme().typography.title_medium.font_size;
    extended_fab_impl(
        icon,
        label.into(),
        on_click,
        variant_config(config, FABDefaults::SIZE, FABDefaults::SHAPE_RADIUS),
        FABDefaults::SIZE,
        Dp(16.0),
        Dp(16.0),
        Dp(16.0),
        Dp(8.0),
        Some(Dp(24.0)),
        text_size,
    )
}

/// M3 Medium Extended FAB (80dp, 26dp paddings, TitleLarge label).
pub fn MediumExtendedFAB(
    icon: Option<View>,
    label: impl Into<String>,
    on_click: impl Fn() + 'static,
    config: FABConfig,
) -> View {
    let text_size = theme().typography.title_large.font_size;
    extended_fab_impl(
        icon,
        label.into(),
        on_click,
        variant_config(
            config,
            FABDefaults::EXTENDED_MEDIUM_SIZE,
            FABDefaults::EXTENDED_MEDIUM_SHAPE_RADIUS,
        ),
        FABDefaults::EXTENDED_MEDIUM_SIZE,
        Dp(26.0),
        Dp(26.0),
        Dp(26.0),
        Dp(12.0),
        Some(Dp(28.0)),
        text_size,
    )
}

/// M3 Large Extended FAB (96dp, 28dp paddings, HeadlineSmall label).
pub fn LargeExtendedFAB(
    icon: Option<View>,
    label: impl Into<String>,
    on_click: impl Fn() + 'static,
    config: FABConfig,
) -> View {
    let text_size = theme().typography.headline_small.font_size;
    extended_fab_impl(
        icon,
        label.into(),
        on_click,
        variant_config(
            config,
            FABDefaults::EXTENDED_LARGE_SIZE,
            FABDefaults::EXTENDED_LARGE_SHAPE_RADIUS,
        ),
        FABDefaults::EXTENDED_LARGE_SIZE,
        Dp(28.0),
        Dp(28.0),
        Dp(28.0),
        Dp(16.0),
        Some(Dp(32.0)),
        text_size,
    )
}

pub struct FABMenuItem {
    pub icon: View,
    pub label: String,
    pub on_click: Rc<dyn Fn()>,
}

#[derive(Clone, Debug)]
pub struct FABMenuConfig {
    pub modifier: Modifier,
    pub fab_config: FABConfig,
    pub item_spacing: Dp,
    /// Arbitrary menu content replacing the built-in `items` pills
    /// (Compose `menuContent`).
    pub menu_content: Option<View>,
    /// Horizontal alignment of the menu column
    /// (Compose `horizontalAlignment`).
    pub horizontal_alignment: AlignItems,
}

impl Default for FABMenuConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            fab_config: FABConfig::default(),
            item_spacing: Dp(12.0),
            menu_content: None,
            horizontal_alignment: AlignItems::END,
        }
    }
}

pub fn FloatingActionButtonMenu(
    expanded: bool,
    on_expanded_change: impl Fn(bool) + 'static,
    toggle_icon: View,
    items: Vec<FABMenuItem>,
    config: FABMenuConfig,
) -> View {
    let th = theme();
    let id = remember(unique_component_id);
    let reveal = repose_ui::anim::animate_f32(
        format!("fabmenu:{id}:reveal"),
        if expanded { 1.0 } else { 0.0 },
        th.motion.fast_effects,
    );
    let on_expanded_change = Rc::new(on_expanded_change);
    if reveal <= 0.01 && !expanded {
        let opener = on_expanded_change.clone();
        let mut fab_config = config.fab_config.clone();
        let key_opener = on_expanded_change.clone();
        // Tab or Down from the toggle enters the menu (Compose's focus
        // traversal into the expanded actions).
        fab_config.modifier = fab_config.modifier.on_key_event(move |ev| {
            if ev.event_type == KeyEventType::Down && matches!(ev.key, Key::Tab | Key::ArrowDown) {
                key_opener(true);
                true
            } else {
                false
            }
        });
        return FAB(toggle_icon, move || opener(true), fab_config);
    }
    let menu_content = config.menu_content.clone();
    let mut sub_views: Vec<View> = match menu_content {
        Some(content) => vec![content],
        None => items
            .into_iter()
            .map(|item| {
                let cb = item.on_click.clone();
                let closer = on_expanded_change.clone();
                let item_source: Rc<MutableInteractionSource> =
                    remember(MutableInteractionSource::new);
                let pill_m = Modifier::new()
                    .min_height(Dp(56.0))
                    .background(th.primary_container)
                    .clip_rounded(Dp(28.0))
                    .padding_values(PaddingValues {
                        left: Dp(24.0),
                        right: Dp(24.0),
                        top: Dp::ZERO,
                        bottom: Dp::ZERO,
                    })
                    .align_items(AlignItems::CENTER)
                    .justify_content(JustifyContent::CENTER);
                let pill_m = apply_m3_clickable(
                    pill_m,
                    &item_source,
                    th.on_primary_container,
                    true,
                    move || {
                        cb();
                        closer(false);
                    },
                );
                repose_ui::Row(
                    Modifier::new()
                        .align_items(AlignItems::CENTER)
                        .justify_content(JustifyContent::END),
                )
                .child(
                    Box(pill_m).child(
                        Row(Modifier::new().align_items(AlignItems::CENTER)).child((
                            Box(Modifier::new()
                                .size(Dp(24.0), Dp(24.0))
                                .content_alignment(Alignment::Center))
                            .child(super::util::icon_content_with_color(
                                th.on_primary_container,
                                item.icon,
                            )),
                            Box(Modifier::new().width(Dp(12.0))),
                            Text(item.label)
                                .color(th.on_primary_container)
                                .size(th.typography.label_large)
                                .single_line(),
                        )),
                    ),
                )
            })
            .collect::<Vec<_>>(),
    };
    // Only the menu items fade; the toggle button stays opaque and can
    // reverse the animation while it is still running.
    let menu = repose_ui::Column(
        Modifier::new()
            .alpha(reveal)
            .row_gap(config.item_spacing)
            .align_items(config.horizontal_alignment),
    )
    .with_children(sub_views);
    let toggle = FAB(
        toggle_icon,
        move || on_expanded_change(!expanded),
        config.fab_config.clone(),
    );
    repose_ui::Column(
        Modifier::new()
            .row_gap(config.item_spacing)
            .align_items(config.horizontal_alignment)
            .then(config.modifier),
    )
    .child((menu, toggle))
}
