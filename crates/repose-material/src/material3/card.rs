#![allow(non_snake_case)]

use std::rc::Rc;

use repose_core::*;
use repose_ui::{Box, Column, TextStyle, ViewExt};

use super::util::apply_tonal_elevation;
use super::*;

/// Configuration for [`Card`].
#[derive(Clone, Debug)]
pub struct CardConfig {
    pub modifier: Modifier,
    /// When false, renders disabled colors and does not respond to clicks.
    pub enabled: bool,
    pub container_color: Color,
    pub content_color: Color,
    pub disabled_container_color: Color,
    pub disabled_content_color: Color,
    pub shape_radius: Dp,
    pub tonal_elevation: Dp,
    pub state_elevation: Option<StateElevation>,
    pub border: Option<(Dp, Color)>,
    pub interaction_source: Option<MutableInteractionSource>,
}

impl Default for CardConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            enabled: true,
            container_color: CardDefaults::filled_container_color(),
            content_color: CardDefaults::filled_content_color(),
            disabled_container_color: CardDefaults::disabled_container_color(),
            disabled_content_color: CardDefaults::disabled_content_color(),
            shape_radius: CardDefaults::SHAPE_RADIUS,
            tonal_elevation: CardDefaults::ELEVATION,
            state_elevation: None,
            border: None,
            interaction_source: None,
        }
    }
}

/// M3 Card - a configurable container surface.
pub fn Card(config: CardConfig, content: impl FnOnce() -> View) -> View {
    let bg = if !config.enabled {
        config.disabled_container_color
    } else {
        config.container_color
    };
    let fg = if !config.enabled {
        config.disabled_content_color
    } else {
        config.content_color
    };
    let source: Rc<MutableInteractionSource> = config
        .interaction_source
        .clone()
        .map(Rc::new)
        .unwrap_or_else(|| remember(MutableInteractionSource::new));
    let shape_radius = if config.shape_radius == CardDefaults::SHAPE_RADIUS {
        theme().shapes.medium
    } else {
        config.shape_radius
    };
    let mut m = config
        .modifier
        .background(bg)
        .clip_rounded(shape_radius)
        .interaction_source(&source);
    if let Some((w, c)) = config.border {
        m = m.border(w, c, shape_radius);
    }
    if let Some(se) = config.state_elevation {
        m = m.state_elevation(if config.enabled {
            se
        } else {
            StateElevation {
                default: Dp::ZERO,
                hovered: Dp::ZERO,
                focused: Dp::ZERO,
                pressed: Dp::ZERO,
                dragged: Dp::ZERO,
                disabled: se.disabled,
            }
        });
    } else if config.tonal_elevation.0 > 0.0 {
        m = apply_tonal_elevation(m, config.tonal_elevation, bg);
    }
    if !config.enabled {
        m = m.enabled(false);
    }
    Box(m).color(fg).child(with_content_color(fg, content))
}

/// M3 Elevated Card - card with elevation.
pub fn ElevatedCard(config: CardConfig, content: impl FnOnce() -> View) -> View {
    let th = theme();
    let mut config = config;
    if config.container_color == CardDefaults::filled_container_color() {
        config.container_color = CardDefaults::elevated_container_color();
    }
    if config.disabled_container_color == CardDefaults::disabled_container_color() {
        config.disabled_container_color = th.surface;
    }
    if config.state_elevation.is_none() {
        config.state_elevation = Some(StateElevation {
            default: th.elevation.level1,
            hovered: th.elevation.level2,
            focused: th.elevation.level1,
            pressed: th.elevation.level1,
            dragged: th.elevation.level4,
            disabled: th.elevation.level1,
        });
    }
    Card(config, content)
}

/// M3 Outlined Card - card with border outline.
pub fn OutlinedCard(config: CardConfig, content: impl FnOnce() -> View) -> View {
    let th = theme();
    let mut config = config;
    if config.container_color == CardDefaults::filled_container_color() {
        config.container_color = CardDefaults::outlined_container_color();
    }
    if config.disabled_container_color == CardDefaults::disabled_container_color() {
        config.disabled_container_color = th.surface;
    }
    if config.border.is_none() {
        let border_color = if config.enabled {
            CardDefaults::outlined_border_color()
        } else {
            th.outline
                .with_alpha_f32(0.12)
                .composite_over(th.surface_container_low)
        };
        config.border = Some((Dp(1.0), border_color));
    }
    Card(config, content)
}

fn card_clickable_elevation() -> StateElevation {
    let th = theme();
    StateElevation {
        default: Dp::ZERO,
        hovered: th.elevation.level1,
        focused: Dp::ZERO,
        pressed: Dp::ZERO,
        dragged: th.elevation.level3,
        disabled: Dp::ZERO,
    }
}

fn card_state_colors(bg: Color) -> StateColors {
    let th = theme();
    StateColors {
        default: Color::TRANSPARENT,
        hovered: Color::TRANSPARENT,
        focused: Color::TRANSPARENT,
        pressed: Color::TRANSPARENT,
        dragged: th.on_surface.with_alpha_f32(0.12).composite_over(bg),
        disabled: th.on_surface.with_alpha_f32(0.12).composite_over(bg),
    }
}

fn clickable_card_impl(
    on_click: impl Fn() + 'static,
    modifier: Modifier,
    bg: Color,
    shape_radius: Dp,
    config: CardConfig,
    content: impl FnOnce() -> View,
) -> View {
    let mut m = modifier
        .state_colors(card_state_colors(bg))
        .indication(crate::ripple::ripple(crate::ripple::RippleConfig {
            color: Some(theme().on_surface),
            bounded: true,
            ..Default::default()
        }));
    if config.enabled {
        m = m.clickable().on_click(on_click);
    } else {
        m = m.enabled(false);
    }
    Card(
        CardConfig {
            modifier: m,
            enabled: config.enabled,
            container_color: bg,
            content_color: config.content_color,
            disabled_container_color: config.disabled_container_color,
            disabled_content_color: config.disabled_content_color,
            shape_radius,
            border: config.border,
            state_elevation: config.state_elevation,
            tonal_elevation: config.tonal_elevation,
            interaction_source: config.interaction_source.clone(),
        },
        || Column(Modifier::new().fill_max_size()).child(content()),
    )
}

/// M3 Clickable Filled Card - interactive card with state coloring.
pub fn ClickableCard(
    on_click: impl Fn() + 'static,
    modifier: Modifier,
    config: CardConfig,
    content: impl FnOnce() -> View,
) -> View {
    let th = theme();
    let bg = if config.container_color != CardDefaults::filled_container_color() {
        config.container_color
    } else {
        th.surface_container_highest
    };
    let mut config = config;
    if config.state_elevation.is_none() {
        config.state_elevation = Some(card_clickable_elevation());
    }
    clickable_card_impl(on_click, modifier, bg, th.shapes.medium, config, content)
}

/// M3 Clickable Elevated Card - interactive card with elevation.
pub fn ClickableElevatedCard(
    on_click: impl Fn() + 'static,
    modifier: Modifier,
    config: CardConfig,
    content: impl FnOnce() -> View,
) -> View {
    let th = theme();
    let mut config = config;
    if config.disabled_container_color == CardDefaults::disabled_container_color() {
        config.disabled_container_color = th.surface;
    }
    if config.state_elevation.is_none() {
        config.state_elevation = Some(StateElevation {
            default: th.elevation.level1,
            hovered: th.elevation.level2,
            focused: th.elevation.level1,
            pressed: th.elevation.level1,
            dragged: th.elevation.level4,
            disabled: th.elevation.level1,
        });
    }
    let bg = if config.container_color == CardDefaults::filled_container_color() {
        CardDefaults::elevated_container_color()
    } else {
        config.container_color
    };
    clickable_card_impl(on_click, modifier, bg, th.shapes.medium, config, content)
}

/// M3 Clickable Outlined Card - interactive card with border.
pub fn ClickableOutlinedCard(
    on_click: impl Fn() + 'static,
    modifier: Modifier,
    config: CardConfig,
    content: impl FnOnce() -> View,
) -> View {
    let th = theme();
    let mut config = config;
    if config.border.is_none() {
        let border_color = if config.enabled {
            th.outline_variant
        } else {
            th.outline
                .with_alpha_f32(0.12)
                .composite_over(th.surface_container_low)
        };
        config.border = Some((Dp(1.0), border_color));
    }
    if config.state_elevation.is_none() {
        config.state_elevation = Some(card_clickable_elevation());
    }
    let bg = if config.container_color == CardDefaults::filled_container_color() {
        th.surface
    } else {
        config.container_color
    };
    clickable_card_impl(on_click, modifier, bg, th.shapes.medium, config, content)
}
