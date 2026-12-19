#![allow(non_snake_case)]

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use repose_core::*;
use repose_ui::{
    Box, ViewExt,
    anim::{animate_color, animate_f32},
};

use super::util::{apply_m3_clickable, with_button_semantics};
use super::*;

/// Color slots for buttons (matching Compose Material3 `ButtonColors`).
#[derive(Clone, Copy, Debug)]
pub struct ButtonColors {
    pub container_color: Color,
    pub content_color: Color,
    pub disabled_container_color: Color,
    pub disabled_content_color: Color,
}

impl ButtonColors {
    pub(super) fn filled() -> Self {
        let th = theme();
        Self {
            container_color: ButtonDefaults::container_color(),
            content_color: ButtonDefaults::content_color(),
            disabled_container_color: th.on_surface.with_alpha_f32(0.10),
            disabled_content_color: th.on_surface_variant.with_alpha_f32(0.38),
        }
    }

    pub(super) fn tonal() -> Self {
        let th = theme();
        Self {
            container_color: ButtonDefaults::tonal_container_color(),
            content_color: ButtonDefaults::tonal_content_color(),
            disabled_container_color: th.on_surface.with_alpha_f32(0.12),
            disabled_content_color: th.on_surface.with_alpha_f32(0.38),
        }
    }

    pub(super) fn outlined() -> Self {
        let th = theme();
        Self {
            container_color: Color::TRANSPARENT,
            content_color: ButtonDefaults::outlined_content_color(),
            disabled_container_color: Color::TRANSPARENT,
            disabled_content_color: th.on_surface.with_alpha_f32(0.38),
        }
    }

    pub(super) fn elevated() -> Self {
        let th = theme();
        Self {
            container_color: ButtonDefaults::elevated_container_color(),
            content_color: ButtonDefaults::elevated_content_color(),
            disabled_container_color: th.on_surface.with_alpha_f32(0.12),
            disabled_content_color: th.on_surface.with_alpha_f32(0.38),
        }
    }

    pub fn container(&self, enabled: bool) -> Color {
        if enabled {
            self.container_color
        } else {
            self.disabled_container_color
        }
    }
    pub fn content(&self, enabled: bool) -> Color {
        if enabled {
            self.content_color
        } else {
            self.disabled_content_color
        }
    }
}

/// Resting and pressed shape of a button (Compose `ButtonShapes`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ButtonShapes {
    pub shape_radius: Option<Dp>,
    pub pressed_shape_radius: Option<Dp>,
}

/// Elevation levels for buttons (matching Compose Material3 `ButtonElevation`).
/// All levels are [`Dp`].
#[derive(Clone, Copy, Debug)]
pub struct ButtonElevation {
    pub default: Dp,
    pub pressed: Dp,
    pub focused: Dp,
    pub hovered: Dp,
    pub dragged: Dp,
    pub disabled: Dp,
}

/// Configuration for button components (dimensions in [`Dp`]).
#[derive(Clone)]
pub struct ButtonConfig {
    pub modifier: Modifier,
    pub enabled: bool,
    pub content_color: Option<Color>,
    pub container_color: Option<Color>,
    pub state_colors: StateColors,
    pub state_elevation: Option<StateElevation>,
    pub border: Option<(Dp, Color, Dp)>,
    pub shape_radius: Dp,
    pub content_padding: Option<PaddingValues>,
    pub height: Dp,
    pub colors: Option<ButtonColors>,
    pub elevation: Option<ButtonElevation>,
    pub interaction_source: Option<MutableInteractionSource>,
    pub leading_icon: bool,
    /// Long-press action (Compose `combinedClickable` companion).
    pub on_long_click: Option<Rc<dyn Fn()>>,
    /// Optional label text style override; size presets scale the type.
    pub text_style: Option<repose_core::TextStyle>,
    /// Corner radius while pressed (Compose's M3 Expressive press shape morph).
    pub pressed_shape_radius: Option<Dp>,
    /// Shape pair overriding `shape_radius` / `pressed_shape_radius`.
    pub shapes: Option<ButtonShapes>,
    /// Arbitrary container shape (Compose `ButtonShapes.shape`), taking
    /// precedence over the corner radii.
    pub shape: Option<Shape>,
    /// Container shape while pressed (Compose `ButtonShapes.pressedShape`).
    pub pressed_shape: Option<Shape>,
}

impl ButtonConfig {
    fn resolved_shape_radius(&self) -> Dp {
        self.shapes
            .and_then(|shapes| shapes.shape_radius)
            .unwrap_or(self.shape_radius)
    }

    fn resolved_pressed_shape_radius(&self) -> Option<Dp> {
        self.shapes
            .and_then(|shapes| shapes.pressed_shape_radius)
            .or(self.pressed_shape_radius)
    }
}

impl std::fmt::Debug for ButtonConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ButtonConfig")
            .field("modifier", &self.modifier)
            .field("enabled", &self.enabled)
            .field("content_color", &self.content_color)
            .field("container_color", &self.container_color)
            .field("state_colors", &self.state_colors)
            .field("state_elevation", &self.state_elevation)
            .field("border", &self.border)
            .field("shape_radius", &self.shape_radius)
            .field("content_padding", &self.content_padding)
            .field("height", &self.height)
            .field("colors", &self.colors)
            .field("elevation", &self.elevation)
            .field(
                "interaction_source",
                &self.interaction_source.as_ref().map(|_| ".."),
            )
            .field("leading_icon", &self.leading_icon)
            .field("on_long_click", &self.on_long_click.as_ref().map(|_| ".."))
            .finish()
    }
}

impl Default for ButtonConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            enabled: true,
            content_color: None,
            container_color: None,
            state_colors: ButtonDefaults::state_colors_default(),
            state_elevation: None,
            border: None,
            shape_radius: ButtonDefaults::SHAPE_RADIUS,
            content_padding: None,
            height: ButtonDefaults::HEIGHT,
            colors: None,
            elevation: None,
            interaction_source: None,
            leading_icon: false,
            on_long_click: None,
            text_style: None,
            pressed_shape_radius: None,
            shapes: None,
            shape: None,
            pressed_shape: None,
        }
    }
}

impl ButtonConfig {
    /// Extra-small size preset: 32dp height, compact padding, label-medium type.
    pub fn xsmall() -> Self {
        Self {
            height: Dp(32.0),
            content_padding: Some(PaddingValues {
                left: Dp(12.0),
                right: Dp(12.0),
                top: Dp(0.0),
                bottom: Dp(0.0),
            }),
            shape_radius: Dp(16.0),
            text_style: Some(repose_core::TextStyle {
                font_size: theme().typography.label_medium.font_size,
                font_weight: Some(500),
                line_height: Sp(16.0),
                letter_spacing: Sp(0.1),
                ..Default::default()
            }),
            pressed_shape_radius: Some(Dp(8.0)),
            ..Default::default()
        }
    }

    /// Medium size preset: 56dp height, 24dp horizontal padding, full-round shape.
    pub fn medium() -> Self {
        Self {
            height: Dp(56.0),
            content_padding: Some(PaddingValues {
                left: Dp(24.0),
                right: Dp(24.0),
                top: Dp(8.0),
                bottom: Dp(8.0),
            }),
            shape_radius: Dp(28.0),
            text_style: Some(repose_core::TextStyle {
                font_size: Sp(16.0),
                font_weight: Some(500),
                line_height: Sp(24.0),
                letter_spacing: Sp(0.15),
                ..Default::default()
            }),
            pressed_shape_radius: Some(Dp(12.0)),
            ..Default::default()
        }
    }

    /// Large size preset: 96dp height, 48dp horizontal padding, full-round shape.
    pub fn large() -> Self {
        Self {
            height: Dp(96.0),
            content_padding: Some(PaddingValues {
                left: Dp(48.0),
                right: Dp(48.0),
                top: Dp(8.0),
                bottom: Dp(8.0),
            }),
            shape_radius: Dp(48.0),
            text_style: Some(repose_core::TextStyle {
                font_size: Sp(22.0),
                font_weight: Some(500),
                line_height: Sp(28.0),
                letter_spacing: Sp(0.0),
                ..Default::default()
            }),
            pressed_shape_radius: Some(Dp(16.0)),
            ..Default::default()
        }
    }

    /// Extra-large size preset: 136dp height, 64dp horizontal padding, full-round shape.
    pub fn xlarge() -> Self {
        Self {
            height: Dp(136.0),
            content_padding: Some(PaddingValues {
                left: Dp(64.0),
                right: Dp(64.0),
                top: Dp(8.0),
                bottom: Dp(8.0),
            }),
            shape_radius: Dp(68.0),
            text_style: Some(repose_core::TextStyle {
                font_size: Sp(24.0),
                font_weight: Some(500),
                line_height: Sp(32.0),
                letter_spacing: Sp(0.0),
                ..Default::default()
            }),
            pressed_shape_radius: Some(Dp(16.0)),
            ..Default::default()
        }
    }
}

/// Resolve effective button colors from config, given the variant's default colors.
/// When `config.colors` is set, it takes priority over individual fields.
pub(super) fn resolve_button_colors(
    config: &ButtonConfig,
    def: ButtonColors,
) -> (Color, Option<Color>, StateColors, Option<StateElevation>) {
    let colors = config.colors.unwrap_or(ButtonColors {
        container_color: config.container_color.unwrap_or(def.container_color),
        content_color: config.content_color.unwrap_or(def.content_color),
        disabled_container_color: def.disabled_container_color,
        disabled_content_color: def.disabled_content_color,
    });

    let bg = colors.container(config.enabled);
    let cc = colors.content(config.enabled);

    let sc = if config.enabled {
        config.state_colors
    } else {
        StateColors {
            default: Color::TRANSPARENT,
            hovered: Color::TRANSPARENT,
            focused: Color::TRANSPARENT,
            pressed: Color::TRANSPARENT,
            dragged: Color::TRANSPARENT,
            disabled: config.state_colors.disabled,
        }
    };

    let se = config
        .elevation
        .map(|e| StateElevation {
            default: e.default,
            hovered: e.hovered,
            focused: e.focused,
            pressed: e.pressed,
            dragged: e.dragged,
            disabled: e.disabled,
        })
        .or(config.state_elevation);

    (cc, Some(bg), sc, se)
}

static BTN_COUNTER: AtomicU64 = AtomicU64::new(0);

fn button_impl(
    outer_modifier: Modifier,
    on_click: impl Fn() + 'static,
    content: impl FnOnce() -> View,
    content_color: Color,
    container_color: Option<Color>,
    state_colors: StateColors,
    state_elevation: Option<StateElevation>,
    border: Option<(Dp, Color, Dp)>,
    pad: PaddingValues,
    height: Dp,
    shape_radius: Dp,
    enabled: bool,
    on_long_click: Option<Rc<dyn Fn()>>,
    text_style: Option<repose_core::TextStyle>,
    pressed_shape_radius: Option<Dp>,
    interaction_source: Option<MutableInteractionSource>,
    shape: Option<Shape>,
    pressed_shape: Option<Shape>,
) -> View {
    let source: Rc<MutableInteractionSource> =
        interaction_source
            .map(Rc::new)
            .unwrap_or_else(|| match outer_modifier.key {
                Some(k) => {
                    remember_with_key(format!("m3_btn_src:{k}"), MutableInteractionSource::new)
                }
                None => remember(MutableInteractionSource::new),
            });
    let shape_radius = if let Some(pressed_r) = pressed_shape_radius {
        let pressed = enabled && source.source().collect_is_pressed();
        let anim_id = remember(|| BTN_COUNTER.fetch_add(1, Ordering::Relaxed));
        let target = if pressed { pressed_r.0 } else { shape_radius.0 };
        Dp(animate_f32(
            format!("btn_shape_{anim_id}"),
            target,
            theme().motion.fast_spatial,
        ))
    } else {
        shape_radius
    };
    // Content padding is start/end in Compose, but PaddingValues here is
    // physical, so mirror it under RTL.
    let pad = if locals::text_direction() == locals::TextDirection::Rtl {
        PaddingValues {
            left: pad.right,
            right: pad.left,
            ..pad
        }
    } else {
        pad
    };
    let mut m = Modifier::new()
        .min_height(height)
        .min_width(ButtonDefaults::MIN_WIDTH.max(Dp(48.0)))
        .flex_shrink(0.0);
    let active_shape = if enabled && source.source().collect_is_pressed() {
        pressed_shape.or(shape)
    } else {
        shape
    };
    if let Some(ref shape) = active_shape {
        m = m.clip(shape.clone());
    }
    if let Some(bg) = container_color {
        m = match &active_shape {
            Some(shape) => m.background_shape_color(bg, shape.clone()),
            None => m.background(bg),
        };
    }
    m = m.state_colors(state_colors);
    if let Some(se) = state_elevation {
        m = m.state_elevation(se);
    }
    if let Some((w, c, r)) = border {
        m = match &active_shape {
            Some(shape) => m.border_with_shape(w, Brush::Solid(c), shape.clone()),
            None => {
                // An unspecified radius follows the animated shape, so a
                // pressed shape morph moves the border with the fill.
                let r = if r.0.is_finite() { r } else { shape_radius };
                m.border(w, c, r)
            }
        };
    }
    if active_shape.is_none() {
        m = m.clip_rounded(shape_radius);
    }
    m = m
        .padding_values(pad)
        .align_items(AlignItems::CENTER)
        .justify_content(JustifyContent::CENTER);

    m = apply_m3_clickable(m, &source, content_color, enabled, on_click);
    if enabled && let Some(callback) = on_long_click {
        m = m.on_long_click(move || callback());
    }
    m = with_button_semantics(m, enabled);
    m = m.then(outer_modifier);
    let content = with_content_color(content_color, || {
        let style = text_style
            .unwrap_or_else(|| super::util::role_text_style_of(theme().typography.label_large));
        repose_core::locals::with_text_style(style, content)
    });
    super::util::min_interactive_wrap(Box(m).child(content))
}

/// M3 Button - prominent action button with primary color fill.
/// (Equivalent to Compose Material3's `Button`.)
pub fn Button(
    modifier: Modifier,
    on_click: impl Fn() + 'static,
    config: ButtonConfig,
    content: impl FnOnce() -> View,
) -> View {
    let (cc, bg, sc, se) = resolve_button_colors(&config, ButtonColors::filled());
    let pad = config.content_padding.unwrap_or(if config.leading_icon {
        ButtonDefaults::ICON_CONTENT_PADDING
    } else {
        ButtonDefaults::CONTENT_PADDING
    });
    button_impl(
        modifier.then(config.modifier),
        on_click,
        content,
        cc,
        bg,
        sc,
        se.or(Some(ButtonDefaults::state_elevation_default())),
        config.border,
        pad,
        config.height,
        config
            .shapes
            .and_then(|shapes| shapes.shape_radius)
            .unwrap_or(config.shape_radius),
        config.enabled,
        config.on_long_click.clone(),
        config.text_style,
        config
            .shapes
            .and_then(|shapes| shapes.pressed_shape_radius)
            .or(config.pressed_shape_radius),
        config.interaction_source.clone(),
        config.shape.clone(),
        config.pressed_shape.clone(),
    )
}

/// M3 Filled Tonal Button - uses secondary container colors.
pub fn FilledTonalButton(
    modifier: Modifier,
    on_click: impl Fn() + 'static,
    config: ButtonConfig,
    content: impl FnOnce() -> View,
) -> View {
    let (cc, bg, sc, se) = resolve_button_colors(&config, ButtonColors::tonal());
    let pad = config.content_padding.unwrap_or(if config.leading_icon {
        ButtonDefaults::ICON_CONTENT_PADDING
    } else {
        ButtonDefaults::CONTENT_PADDING
    });
    button_impl(
        modifier.then(config.modifier),
        on_click,
        content,
        cc,
        bg,
        sc,
        se.or(Some(ButtonDefaults::state_elevation_default())),
        config.border,
        pad,
        config.height,
        config
            .shapes
            .and_then(|shapes| shapes.shape_radius)
            .unwrap_or(config.shape_radius),
        config.enabled,
        config.on_long_click.clone(),
        config.text_style,
        config
            .shapes
            .and_then(|shapes| shapes.pressed_shape_radius)
            .or(config.pressed_shape_radius),
        config.interaction_source.clone(),
        config.shape.clone(),
        config.pressed_shape.clone(),
    )
}

/// M3 Outlined Button - button with an outline border and no fill.
pub fn OutlinedButton(
    modifier: Modifier,
    on_click: impl Fn() + 'static,
    config: ButtonConfig,
    content: impl FnOnce() -> View,
) -> View {
    let th = theme();
    let def = ButtonColors {
        container_color: Color::TRANSPARENT,
        content_color: ButtonDefaults::outlined_content_color(),
        disabled_container_color: Color::TRANSPARENT,
        disabled_content_color: th.on_surface_variant.with_alpha_f32(0.38),
    };
    let (cc, bg, sc, se) = resolve_button_colors(&config, def);
    let border = config.border.unwrap_or_else(|| {
        let c = if config.enabled {
            ButtonDefaults::outlined_border_color()
        } else {
            th.outline_variant.with_alpha_f32(0.10)
        };
        (Dp(1.0), c, Dp::UNSPECIFIED)
    });
    let pad = config.content_padding.unwrap_or(if config.leading_icon {
        ButtonDefaults::ICON_CONTENT_PADDING
    } else {
        ButtonDefaults::CONTENT_PADDING
    });
    button_impl(
        modifier.then(config.modifier),
        on_click,
        content,
        cc,
        bg,
        sc,
        se,
        Some(border),
        pad,
        config.height,
        config
            .shapes
            .and_then(|shapes| shapes.shape_radius)
            .unwrap_or(config.shape_radius),
        config.enabled,
        config.on_long_click.clone(),
        config.text_style,
        config
            .shapes
            .and_then(|shapes| shapes.pressed_shape_radius)
            .or(config.pressed_shape_radius),
        config.interaction_source.clone(),
        config.shape.clone(),
        config.pressed_shape.clone(),
    )
}

/// M3 Text Button - a low-emphasis button.
pub fn TextButton(
    modifier: Modifier,
    on_click: impl Fn() + 'static,
    config: ButtonConfig,
    content: impl FnOnce() -> View,
) -> View {
    let th = theme();
    let def = ButtonColors {
        container_color: Color::TRANSPARENT,
        content_color: ButtonDefaults::text_content_color(),
        disabled_container_color: Color::TRANSPARENT,
        disabled_content_color: th.on_surface_variant.with_alpha_f32(0.38),
    };
    let (cc, bg, sc, se) = resolve_button_colors(&config, def);
    let pad = config.content_padding.unwrap_or(if config.leading_icon {
        ButtonDefaults::TEXT_BUTTON_ICON_CONTENT_PADDING
    } else {
        ButtonDefaults::TEXT_CONTENT_PADDING
    });
    button_impl(
        modifier.then(config.modifier),
        on_click,
        content,
        cc,
        bg,
        sc,
        se,
        None,
        pad,
        config.height,
        config
            .shapes
            .and_then(|shapes| shapes.shape_radius)
            .unwrap_or(config.shape_radius),
        config.enabled,
        config.on_long_click.clone(),
        config.text_style,
        config
            .shapes
            .and_then(|shapes| shapes.pressed_shape_radius)
            .or(config.pressed_shape_radius),
        config.interaction_source.clone(),
        config.shape.clone(),
        config.pressed_shape.clone(),
    )
}

/// M3 Elevated Button - uses `surface_container_low` background with elevation.
pub fn ElevatedButton(
    modifier: Modifier,
    on_click: impl Fn() + 'static,
    config: ButtonConfig,
    content: impl FnOnce() -> View,
) -> View {
    let th = theme();
    let def = ButtonColors {
        container_color: ButtonDefaults::elevated_container_color(),
        content_color: ButtonDefaults::elevated_content_color(),
        disabled_container_color: th.on_surface.with_alpha_f32(0.10),
        disabled_content_color: th.on_surface_variant.with_alpha_f32(0.38),
    };
    let (cc, bg, sc, se) = resolve_button_colors(&config, def);
    let pad = config.content_padding.unwrap_or(if config.leading_icon {
        ButtonDefaults::ICON_CONTENT_PADDING
    } else {
        ButtonDefaults::CONTENT_PADDING
    });
    button_impl(
        modifier.then(config.modifier),
        on_click,
        content,
        cc,
        bg,
        sc,
        se.or(Some(ButtonDefaults::elevated_state_elevation())),
        config.border,
        pad,
        config.height,
        config
            .shapes
            .and_then(|shapes| shapes.shape_radius)
            .unwrap_or(config.shape_radius),
        config.enabled,
        config.on_long_click.clone(),
        config.text_style,
        config
            .shapes
            .and_then(|shapes| shapes.pressed_shape_radius)
            .or(config.pressed_shape_radius),
        config.interaction_source.clone(),
        config.shape.clone(),
        config.pressed_shape.clone(),
    )
}

static TOGGLE_BUTTON_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Configuration for toggle button components.
#[derive(Clone, Debug)]
pub struct ToggleButtonConfig {
    pub modifier: Modifier,
    pub enabled: bool,
    pub container_color: Option<Color>,
    pub content_color: Option<Color>,
    pub checked_container_color: Option<Color>,
    pub checked_content_color: Option<Color>,
    pub state_colors: StateColors,
    pub state_elevation: Option<StateElevation>,
    pub border: Option<(Dp, Color, Dp)>,
    pub shape_radius: Dp,
    pub height: Dp,
    pub content_padding: Option<PaddingValues>,
    pub interaction_source: Option<MutableInteractionSource>,
    /// Shape while checked; defaults to the 12dp expressive shape.
    pub checked_shape_radius: Option<Dp>,
    /// Shape while pressed; defaults to the 8dp expressive shape.
    pub pressed_shape_radius: Option<Dp>,
}

impl Default for ToggleButtonConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            enabled: true,
            container_color: None,
            content_color: None,
            checked_container_color: None,
            checked_content_color: None,
            state_colors: ToggleButtonDefaults::state_colors_default(),
            state_elevation: None,
            border: None,
            shape_radius: ToggleButtonDefaults::SHAPE_RADIUS,
            height: ToggleButtonDefaults::HEIGHT,
            content_padding: None,
            interaction_source: None,
            checked_shape_radius: None,
            pressed_shape_radius: None,
        }
    }
}

fn toggle_button_impl(
    checked: bool,
    on_checked_change: impl Fn(bool) + 'static,
    content: impl FnOnce(bool) -> View,
    content_color: Color,
    container_color: Option<Color>,
    checked_container_color: Option<Color>,
    checked_content_color: Option<Color>,
    state_colors: StateColors,
    state_elevation: StateElevation,
    border: Option<(Dp, Color, Dp)>,
    pad_left: Dp,
    pad_right: Dp,
    height: Dp,
    shape_radius: Dp,
    pressed_shape_radius: Dp,
    enabled: bool,
    interaction_source: Option<MutableInteractionSource>,
    tonal: bool,
) -> View {
    let th = theme();
    let tg_source: Rc<MutableInteractionSource> = interaction_source
        .clone()
        .map(Rc::new)
        .unwrap_or_else(|| remember(MutableInteractionSource::new));
    let pressed = tg_source.source().collect_is_pressed();
    let radius_target = if pressed && enabled {
        pressed_shape_radius
    } else {
        shape_radius
    };
    let toggle_id = remember(|| TOGGLE_BUTTON_COUNTER.fetch_add(1, Ordering::Relaxed));
    let animated_radius = Dp(animate_f32(
        format!("tb_r_{}", toggle_id),
        radius_target.0,
        th.motion.fast_spatial,
    ));
    let disabled_bg = {
        let enabled_bg = if checked {
            checked_container_color.unwrap_or(th.primary)
        } else {
            container_color.unwrap_or(Color::TRANSPARENT)
        };
        if enabled_bg.3 == 0 {
            Color::TRANSPARENT
        } else if tonal {
            th.on_surface.with_alpha_f32(0.12)
        } else {
            th.on_surface.with_alpha_f32(0.10)
        }
    };
    let bg = if !enabled {
        disabled_bg
    } else if checked {
        checked_container_color.unwrap_or(th.primary)
    } else {
        container_color.unwrap_or(Color::TRANSPARENT)
    };
    let fg = if !enabled {
        if tonal {
            th.on_surface.with_alpha_f32(0.38)
        } else {
            th.on_surface_variant.with_alpha_f32(0.38)
        }
    } else if checked {
        checked_content_color.unwrap_or(th.on_primary)
    } else {
        content_color
    };
    let border_width = animate_f32(
        format!("tb_width_{toggle_id}"),
        border.map_or(0.0, |(width, _, _)| width.0),
        th.motion.fast_spatial,
    );
    let border_color = animate_color(
        format!("tb_border_{toggle_id}"),
        match border {
            None => Color::TRANSPARENT,
            Some(_) if !enabled => th.on_surface.with_alpha_f32(0.12),
            Some((_, color, _)) => color,
        },
        th.motion.default_effects,
    );
    let se = if enabled {
        state_elevation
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
    // Content padding is start/end in Compose, so it mirrors in RTL.
    let (pad_left, pad_right) = if locals::text_direction() == locals::TextDirection::Rtl {
        (pad_right, pad_left)
    } else {
        (pad_left, pad_right)
    };
    let mut m = Modifier::new()
        .min_height(height)
        .padding_values(PaddingValues {
            left: pad_left,
            right: pad_right,
            top: Dp(8.0),
            bottom: Dp(8.0),
        })
        .background(bg)
        .clip_rounded(animated_radius)
        .align_items(AlignItems::CENTER)
        .justify_content(JustifyContent::CENTER)
        .state_colors(state_colors)
        .state_elevation(se);
    if border_width > 0.0 {
        m = m.border(Dp(border_width), border_color, animated_radius);
    }
    let cb = on_checked_change;
    m = apply_m3_clickable(m, &tg_source, fg, enabled, move || cb(!checked));
    m = m.semantics(Semantics {
        role: Role::Checkbox,
        enabled,
        checked: Some(checked),
        ..Default::default()
    });
    with_content_color(fg, || {
        repose_core::locals::with_text_style(
            super::util::role_text_style_of(theme().typography.label_large),
            || super::util::min_interactive_wrap(Box(m).child(content(checked))),
        )
    })
}

/// M3 Toggle Button - a button that toggles between checked/unchecked states.
pub fn ToggleButton(
    checked: bool,
    on_checked_change: impl Fn(bool) + 'static,
    config: ToggleButtonConfig,
    content: impl FnOnce(bool) -> View,
) -> View {
    let cc = config
        .content_color
        .unwrap_or_else(ToggleButtonDefaults::content_color);
    let checked_cc = config
        .checked_content_color
        .unwrap_or_else(ToggleButtonDefaults::checked_content_color);
    let checked_bg = config
        .checked_container_color
        .unwrap_or_else(ToggleButtonDefaults::checked_container_color);
    let se = config
        .state_elevation
        .unwrap_or_else(ToggleButtonDefaults::state_elevation_default);
    let pad_l = config
        .content_padding
        .map(|p| p.left)
        .unwrap_or(ToggleButtonDefaults::HORIZONTAL_PADDING);
    let pad_r = config
        .content_padding
        .map(|p| p.right)
        .unwrap_or(ToggleButtonDefaults::HORIZONTAL_PADDING);
    toggle_button_impl(
        checked,
        on_checked_change,
        content,
        cc,
        Some(
            config
                .container_color
                .unwrap_or_else(ToggleButtonDefaults::container_color),
        ),
        Some(checked_bg),
        Some(checked_cc),
        config.state_colors,
        se,
        config.border,
        pad_l,
        pad_r,
        config.height,
        if checked {
            config.checked_shape_radius.unwrap_or(Dp(12.0))
        } else {
            config.shape_radius
        },
        config.pressed_shape_radius.unwrap_or(Dp(8.0)),
        config.enabled,
        config.interaction_source.clone(),
        false,
    )
}

/// M3 Tonal Toggle Button - uses secondary container colors.
pub fn FilledTonalToggleButton(
    checked: bool,
    on_checked_change: impl Fn(bool) + 'static,
    config: ToggleButtonConfig,
    content: impl FnOnce(bool) -> View,
) -> View {
    let cc = config
        .content_color
        .unwrap_or_else(ToggleButtonDefaults::tonal_content_color);
    let checked_cc = config
        .checked_content_color
        .unwrap_or_else(ToggleButtonDefaults::tonal_checked_content_color);
    let checked_bg = config
        .checked_container_color
        .unwrap_or_else(ToggleButtonDefaults::tonal_checked_container_color);
    let se = config
        .state_elevation
        .unwrap_or_else(ToggleButtonDefaults::state_elevation_default);
    toggle_button_impl(
        checked,
        on_checked_change,
        content,
        cc,
        Some(
            config
                .container_color
                .unwrap_or_else(ToggleButtonDefaults::tonal_container_color),
        ),
        Some(checked_bg),
        Some(checked_cc),
        config.state_colors,
        se,
        config.border,
        config
            .content_padding
            .map(|p| p.left)
            .unwrap_or(ToggleButtonDefaults::HORIZONTAL_PADDING),
        config
            .content_padding
            .map(|p| p.right)
            .unwrap_or(ToggleButtonDefaults::HORIZONTAL_PADDING),
        config.height,
        if checked {
            config.checked_shape_radius.unwrap_or(Dp(12.0))
        } else {
            config.shape_radius
        },
        config.pressed_shape_radius.unwrap_or(Dp(8.0)),
        config.enabled,
        config.interaction_source.clone(),
        true,
    )
}

/// M3 Outlined Toggle Button - outlined button that toggles between states.
pub fn OutlinedToggleButton(
    checked: bool,
    on_checked_change: impl Fn(bool) + 'static,
    config: ToggleButtonConfig,
    content: impl FnOnce(bool) -> View,
) -> View {
    let cc = config
        .content_color
        .unwrap_or_else(ToggleButtonDefaults::outlined_content_color);
    let checked_cc = config
        .checked_content_color
        .unwrap_or_else(ToggleButtonDefaults::outlined_checked_content_color);
    let checked_bg = config
        .checked_container_color
        .unwrap_or_else(ToggleButtonDefaults::outlined_checked_container_color);
    let se = config
        .state_elevation
        .unwrap_or_else(ToggleButtonDefaults::state_elevation_default);
    let border = if !checked {
        Some(config.border.unwrap_or((
            Dp(1.0),
            ToggleButtonDefaults::outlined_border_color(),
            config.shape_radius,
        )))
    } else {
        config.border
    };
    toggle_button_impl(
        checked,
        on_checked_change,
        content,
        cc,
        config.container_color,
        Some(checked_bg),
        Some(checked_cc),
        config.state_colors,
        se,
        border,
        config
            .content_padding
            .map(|p| p.left)
            .unwrap_or(ToggleButtonDefaults::HORIZONTAL_PADDING),
        config
            .content_padding
            .map(|p| p.right)
            .unwrap_or(ToggleButtonDefaults::HORIZONTAL_PADDING),
        config.height,
        if checked {
            config.checked_shape_radius.unwrap_or(Dp(12.0))
        } else {
            config.shape_radius
        },
        config.pressed_shape_radius.unwrap_or(Dp(8.0)),
        config.enabled,
        config.interaction_source.clone(),
        false,
    )
}

/// M3 Elevated Toggle Button - elevated button that toggles between states.
pub fn ElevatedToggleButton(
    checked: bool,
    on_checked_change: impl Fn(bool) + 'static,
    config: ToggleButtonConfig,
    content: impl FnOnce(bool) -> View,
) -> View {
    let cc = config
        .content_color
        .unwrap_or_else(ToggleButtonDefaults::elevated_content_color);
    let checked_cc = config
        .checked_content_color
        .unwrap_or_else(ToggleButtonDefaults::elevated_checked_content_color);
    let checked_bg = config
        .checked_container_color
        .unwrap_or_else(ToggleButtonDefaults::elevated_checked_container_color);
    let se = config
        .state_elevation
        .unwrap_or_else(ToggleButtonDefaults::elevated_state_elevation);
    toggle_button_impl(
        checked,
        on_checked_change,
        content,
        cc,
        Some(
            config
                .container_color
                .unwrap_or_else(ToggleButtonDefaults::elevated_container_color),
        ),
        Some(checked_bg),
        Some(checked_cc),
        config.state_colors,
        se,
        config.border,
        config
            .content_padding
            .map(|p| p.left)
            .unwrap_or(ToggleButtonDefaults::HORIZONTAL_PADDING),
        config
            .content_padding
            .map(|p| p.right)
            .unwrap_or(ToggleButtonDefaults::HORIZONTAL_PADDING),
        config.height,
        if checked {
            config.checked_shape_radius.unwrap_or(Dp(12.0))
        } else {
            config.shape_radius
        },
        config.pressed_shape_radius.unwrap_or(Dp(8.0)),
        config.enabled,
        config.interaction_source.clone(),
        false,
    )
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use repose_core::runtime::ComposeGuard;
    use repose_core::scope::Scope;
    use repose_ui::layout::LayoutEngine;
    use repose_ui::{Interactions, Text};

    use super::*;

    fn paints_shape_rect(shape: Option<Shape>) -> bool {
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        let painted = scope.run(|| {
            let view = Button(
                Modifier::new().width(Dp(200.0)),
                || {},
                ButtonConfig {
                    shape,
                    ..Default::default()
                },
                || Text("Go"),
            );
            let mut engine = LayoutEngine::new();
            let (scene, _, _) = engine.layout_frame(
                &view,
                (300, 100),
                &HashMap::new(),
                &Interactions::default(),
                None,
            );
            scene
                .nodes
                .iter()
                .any(|node| matches!(node, SceneNode::ShapeRect { .. }))
        });
        drop(guard);
        scope.dispose();
        painted
    }

    #[test]
    fn a_button_can_take_an_arbitrary_shape() {
        assert!(
            paints_shape_rect(Some(Shape::Circle)),
            "the circle container is painted"
        );
        assert!(
            !paints_shape_rect(None),
            "the default paints rounded rects, not a shape"
        );
    }
}
