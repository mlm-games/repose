#![allow(non_snake_case)]

use std::rc::Rc;

use repose_core::*;
use repose_ui::{Box, ViewExt};

use super::util::{apply_m3_clickable_ex, icon_content_with_color, with_button_semantics};
use super::*;

/// Color slots for icon buttons (Compose `IconButtonColors`).
#[derive(Clone, Copy, Debug)]
pub struct IconButtonColors {
    pub container_color: Color,
    pub content_color: Color,
    pub disabled_container_color: Color,
    pub disabled_content_color: Color,
}

impl IconButtonColors {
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

    /// When caller only sets container, derive a contrasting content color
    /// (Compose `contentColorFor` + local fallback). Prevents white-on-white.
    pub fn ensuring_contrast(mut self) -> Self {
        // Transparent container: content is drawn on parent; keep content as-is.
        if self.container_color.3 == 0 {
            return self;
        }
        let paired = content_color_for(self.container_color);
        // If content is missing contrast vs container, replace with paired/fallback.
        let cl = self.content_color.relative_luminance();
        let bl = self.container_color.relative_luminance();
        if (cl - bl).abs() < 0.25 {
            self.content_color = paired;
        }
        let dcl = self.disabled_content_color.relative_luminance();
        let dbl = self.disabled_container_color.relative_luminance();
        if self.disabled_container_color.3 != 0 && (dcl - dbl).abs() < 0.25 {
            self.disabled_content_color = theme().on_surface.with_alpha_f32(0.38);
        }
        self
    }
}

#[derive(Clone, Debug)]
pub struct IconButtonShapes {
    pub shape: Shape,
    pub pressed_shape: Shape,
    pub checked_shape: Option<Shape>,
}

impl IconButtonDefaults {
    pub fn shapes() -> IconButtonShapes {
        IconButtonShapes {
            shape: Shape::Percent(100.0),
            pressed_shape: Shape::rounded(theme().shapes.small),
            checked_shape: None,
        }
    }

    pub fn toggleable_shapes() -> IconButtonShapes {
        IconButtonShapes {
            checked_shape: Some(Shape::rounded(theme().shapes.medium)),
            ..Self::shapes()
        }
    }
}

#[derive(Clone, Debug)]
pub struct IconButtonConfig {
    pub modifier: Modifier,
    pub enabled: bool,
    pub colors: IconButtonColors,
    pub container_size: Option<DpSize>,
    pub interaction_source: Option<MutableInteractionSource>,
    pub shape_radius: Option<Dp>,
    pub shapes: Option<IconButtonShapes>,
}

impl Default for IconButtonConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            enabled: true,
            colors: IconButtonColors {
                container_color: Color::TRANSPARENT,
                content_color: Color::TRANSPARENT,
                disabled_container_color: Color::TRANSPARENT,
                disabled_content_color: Color::TRANSPARENT,
            },
            container_size: None,
            interaction_source: None,
            shape_radius: None,
            shapes: None,
        }
    }
}

/// Width of an icon button's container around its icon
/// (Compose `IconButtonWidthOption`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IconButtonWidthOption {
    Narrow,
    #[default]
    Uniform,
    Wide,
}

impl IconButtonConfig {
    fn for_toggle(mut self, checked: bool) -> Self {
        if checked
            && let Some(shapes) = &mut self.shapes
            && let Some(shape) = shapes.checked_shape.take()
        {
            shapes.shape = shape;
        }
        self
    }

    fn sized(
        height: f32,
        icon: f32,
        uniform: f32,
        narrow: f32,
        wide: f32,
        width: IconButtonWidthOption,
    ) -> Self {
        let space = match width {
            IconButtonWidthOption::Narrow => narrow,
            IconButtonWidthOption::Uniform => uniform,
            IconButtonWidthOption::Wide => wide,
        };
        Self {
            container_size: Some(DpSize::new(Dp(icon + space * 2.0), Dp(height))),
            ..Default::default()
        }
    }

    /// Extra-small preset (Compose `extraSmallContainerSize`).
    pub fn extra_small(width: IconButtonWidthOption) -> Self {
        Self::sized(32.0, 20.0, 6.0, 4.0, 10.0, width)
    }

    /// Small preset (Compose `smallContainerSize`).
    pub fn small(width: IconButtonWidthOption) -> Self {
        Self::sized(40.0, 24.0, 8.0, 4.0, 14.0, width)
    }

    /// Medium preset (Compose `mediumContainerSize`).
    pub fn medium(width: IconButtonWidthOption) -> Self {
        Self::sized(56.0, 24.0, 16.0, 12.0, 24.0, width)
    }

    /// Large preset (Compose `largeContainerSize`).
    pub fn large(width: IconButtonWidthOption) -> Self {
        Self::sized(96.0, 32.0, 32.0, 16.0, 48.0, width)
    }

    /// Extra-large preset (Compose `extraLargeContainerSize`).
    pub fn xlarge(width: IconButtonWidthOption) -> Self {
        Self::sized(136.0, 40.0, 48.0, 32.0, 72.0, width)
    }
}

/// Compose `IconToggleButtonColors`: the standard variant carries a separate
/// checked content color and keeps its disabled container transparent.
#[derive(Clone, Copy, Debug)]
pub struct IconToggleButtonColors {
    pub container_color: Color,
    pub content_color: Color,
    pub disabled_container_color: Color,
    pub disabled_content_color: Color,
    pub checked_container_color: Color,
    pub checked_content_color: Color,
}

impl Default for IconToggleButtonColors {
    fn default() -> Self {
        let th = theme();
        Self {
            container_color: Color::TRANSPARENT,
            content_color: repose_core::content_color(),
            disabled_container_color: Color::TRANSPARENT,
            disabled_content_color: repose_core::content_color().with_alpha_f32(0.38),
            checked_container_color: Color::TRANSPARENT,
            checked_content_color: th.primary,
        }
    }
}

impl IconToggleButtonColors {
    /// Compose `IconButtonDefaults.iconToggleButtonColors()`.
    pub fn standard() -> Self {
        Self::default()
    }

    /// Compose `filledIconToggleButtonColors()`.
    pub fn filled() -> Self {
        let th = theme();
        Self {
            container_color: th.surface_container_highest,
            content_color: th.primary,
            disabled_container_color: th.on_surface.with_alpha_f32(0.12),
            disabled_content_color: th.on_surface.with_alpha_f32(0.38),
            checked_container_color: th.primary,
            checked_content_color: th.on_primary,
        }
    }

    /// Compose `filledTonalIconToggleButtonColors()`.
    pub fn filled_tonal() -> Self {
        let th = theme();
        Self {
            container_color: th.surface_container_highest,
            content_color: th.on_surface_variant,
            disabled_container_color: th.on_surface.with_alpha_f32(0.12),
            disabled_content_color: th.on_surface.with_alpha_f32(0.38),
            checked_container_color: th.secondary_container,
            checked_content_color: th.on_secondary_container,
        }
    }

    /// Compose `outlinedIconToggleButtonColors()`.
    pub fn outlined() -> Self {
        let th = theme();
        Self {
            container_color: Color::TRANSPARENT,
            content_color: th.on_surface_variant,
            disabled_container_color: Color::TRANSPARENT,
            disabled_content_color: th.on_surface.with_alpha_f32(0.38),
            checked_container_color: th.inverse_surface,
            checked_content_color: th.inverse_on_surface,
        }
    }

    fn resolve(&self, enabled: bool, checked: bool) -> (Color, Color) {
        let (container, content) = if checked {
            (self.checked_container_color, self.checked_content_color)
        } else {
            (self.container_color, self.content_color)
        };
        if enabled {
            (container, content)
        } else {
            (self.disabled_container_color, self.disabled_content_color)
        }
    }
}

fn is_default_colors(c: &IconButtonColors) -> bool {
    c.container_color == Color::TRANSPARENT
        && c.disabled_container_color == Color::TRANSPARENT
        && c.content_color == Color::TRANSPARENT
        && c.disabled_content_color == Color::TRANSPARENT
}

fn resolve_colors(
    config: &IconButtonConfig,
    variant_defaults: IconButtonColors,
) -> IconButtonColors {
    // Every slot falls back independently, like Compose's color parameters
    // (an unset container must not swallow the variant's other defaults).
    let mut c = config.colors;
    if c.container_color == Color::TRANSPARENT {
        c.container_color = variant_defaults.container_color;
    }
    if c.content_color == Color::TRANSPARENT {
        c.content_color = variant_defaults.content_color;
    }
    if c.disabled_container_color == Color::TRANSPARENT {
        c.disabled_container_color = variant_defaults.disabled_container_color;
    }
    if c.disabled_content_color == Color::TRANSPARENT {
        c.disabled_content_color = variant_defaults.disabled_content_color;
    }
    c
}

#[allow(clippy::too_many_arguments)]
fn icon_button_render(
    icon: View,
    on_click: impl Fn() + 'static,
    config: &IconButtonConfig,
    colors: IconButtonColors,
    sz: DpSize,
    bg: Option<Color>,
    bdr: Option<(Dp, Color)>,
    state_colors: StateColors,
    ripple_bounded: bool,
) -> View {
    let is_enabled = config.enabled;
    let content_color = colors.content(is_enabled);
    let source: Rc<MutableInteractionSource> = config
        .interaction_source
        .clone()
        .map(Rc::new)
        .unwrap_or_else(|| match config.modifier.key {
            Some(key) => remember_with_key(
                format!("m3_icon_btn_src:{key}"),
                MutableInteractionSource::new,
            ),
            None => remember_auto("interaction", MutableInteractionSource::new),
        });
    let local = locals::minimum_interactive_component_size().0;
    let touch_w = local.width.max(sz.width);
    let touch_h = local.height.max(sz.height);

    let outer = Modifier::new()
        .size(touch_w, touch_h)
        .align_items(AlignItems::CENTER)
        .justify_content(JustifyContent::CENTER)
        .then(config.modifier.clone());

    let mut inner = Modifier::new()
        .size(sz.width, sz.height)
        .overflow(Overflow::Visible)
        .state_colors(state_colors)
        .align_items(AlignItems::CENTER)
        .justify_content(JustifyContent::CENTER);

    let shape = if let Some(shapes) = &config.shapes {
        let target = if is_enabled && source.source().collect_is_pressed() {
            &shapes.pressed_shape
        } else {
            &shapes.shape
        };
        if matches!(shapes.shape, Shape::Path(_)) || matches!(shapes.pressed_shape, Shape::Path(_))
        {
            target.clone()
        } else {
            let half = sz.width.min(sz.height) * 0.5;
            let radii = match target {
                Shape::Rectangle => [Dp::ZERO; 4],
                Shape::Rounded { radii } => radii.map(|r| r.min(half)),
                Shape::Percent(p) => [half * (p.clamp(0.0, 100.0) / 100.0); 4],
                Shape::Circle => [half; 4],
                Shape::Path(_) => unreachable!(),
            };
            let id = remember(unique_component_id);
            let spec = theme().motion.default_effects;
            Shape::Rounded {
                radii: std::array::from_fn(|i| {
                    Dp(repose_ui::anim::animate_f32(
                        format!("icon_button:{id}:{i}"),
                        radii[i].0,
                        spec,
                    ))
                }),
            }
        }
    } else {
        Shape::rounded(config.shape_radius.unwrap_or(sz.height * 0.5))
    };
    if let Shape::Rounded { radii } = shape {
        inner = inner.clip_rounded_radii(radii);
        if let Some(bg_color) = bg {
            inner = inner.background(bg_color);
        }
        if let Some((w, c)) = bdr {
            inner = inner.border_radii(w, c, radii);
        }
    } else {
        inner = inner.clip(shape.clone());
        if let Some(bg_color) = bg {
            inner = inner.background_shape_color(bg_color, shape.clone());
        }
        if let Some((w, c)) = bdr {
            inner = inner.border_with_shape(w, c.into(), shape);
        }
    }

    let (bounded, r) = if ripple_bounded {
        (true, None)
    } else {
        (false, Some(IconButtonDefaults::STATE_LAYER_RADIUS))
    };

    inner = apply_m3_clickable_ex(
        inner,
        &source,
        content_color,
        is_enabled,
        on_click,
        bounded,
        r,
    );
    inner = with_button_semantics(inner, is_enabled);

    let icon = icon_content_with_color(content_color, icon);

    Box(outer).child(Box(inner).child(icon))
}

/// M3 standard Icon Button (transparent container).
pub fn IconButton(icon: View, on_click: impl Fn() + 'static, config: IconButtonConfig) -> View {
    let colors = resolve_colors(&config, IconButtonDefaults::colors());
    let sz = config.container_size.unwrap_or(DpSize::new(
        IconButtonDefaults::CONTAINER_SIZE,
        IconButtonDefaults::CONTAINER_SIZE,
    ));
    let cc = colors.content(config.enabled);
    icon_button_render(
        icon,
        on_click,
        &config,
        colors,
        sz,
        Some(colors.container(config.enabled)),
        None,
        StateColors {
            default: Color::TRANSPARENT,
            hovered: Color::TRANSPARENT,
            focused: Color::TRANSPARENT,
            pressed: Color::TRANSPARENT,
            dragged: Color::TRANSPARENT,
            disabled: Color::TRANSPARENT,
        },
        true,
    )
}

pub fn FilledIconButton(
    icon: View,
    on_click: impl Fn() + 'static,
    config: IconButtonConfig,
) -> View {
    let colors = resolve_colors(&config, IconButtonDefaults::filled_colors());
    let is_enabled = config.enabled;
    let sz = config.container_size.unwrap_or(DpSize::new(
        IconButtonDefaults::FILLED_CONTAINER_SIZE,
        IconButtonDefaults::FILLED_CONTAINER_SIZE,
    ));
    let bg = colors.container(is_enabled);
    let content_color = colors.content(is_enabled);
    icon_button_render(
        icon,
        on_click,
        &config,
        colors,
        sz,
        Some(bg),
        None,
        StateColors {
            default: Color::TRANSPARENT,
            hovered: Color::TRANSPARENT,
            focused: Color::TRANSPARENT,
            pressed: Color::TRANSPARENT,
            dragged: Color::TRANSPARENT,
            disabled: Color::TRANSPARENT,
        },
        true,
    )
}

pub fn FilledTonalIconButton(
    icon: View,
    on_click: impl Fn() + 'static,
    config: IconButtonConfig,
) -> View {
    let colors = resolve_colors(&config, IconButtonDefaults::filled_tonal_colors());
    let is_enabled = config.enabled;
    let sz = config.container_size.unwrap_or(DpSize::new(
        IconButtonDefaults::FILLED_CONTAINER_SIZE,
        IconButtonDefaults::FILLED_CONTAINER_SIZE,
    ));
    let bg = colors.container(is_enabled);
    let content_color = colors.content(is_enabled);
    icon_button_render(
        icon,
        on_click,
        &config,
        colors,
        sz,
        Some(bg),
        None,
        StateColors {
            default: Color::TRANSPARENT,
            hovered: Color::TRANSPARENT,
            focused: Color::TRANSPARENT,
            pressed: Color::TRANSPARENT,
            dragged: Color::TRANSPARENT,
            disabled: Color::TRANSPARENT,
        },
        true,
    )
}

pub fn OutlinedIconButton(
    icon: View,
    on_click: impl Fn() + 'static,
    config: IconButtonConfig,
) -> View {
    let colors = resolve_colors(&config, IconButtonDefaults::outlined_colors());
    let sz = config.container_size.unwrap_or(DpSize::new(
        IconButtonDefaults::CONTAINER_SIZE,
        IconButtonDefaults::CONTAINER_SIZE,
    ));
    let border_color = colors.content(config.enabled);
    icon_button_render(
        icon,
        on_click,
        &config,
        colors,
        sz,
        Some(colors.container(config.enabled)),
        Some((Dp(1.0), border_color)),
        StateColors {
            default: Color::TRANSPARENT,
            hovered: Color::TRANSPARENT,
            focused: Color::TRANSPARENT,
            pressed: Color::TRANSPARENT,
            dragged: Color::TRANSPARENT,
            disabled: Color::TRANSPARENT,
        },
        true,
    )
}

/// Toggle variants keep the caller's custom colors when they set any: only a
/// config still on the plain icon-button defaults falls back to the toggle
/// palette (Compose's `IconToggleButtonColors` is a separate parameter set).
fn toggle_colors(
    config: &IconButtonConfig,
    defaults: IconToggleButtonColors,
) -> IconToggleButtonColors {
    if is_default_colors(&config.colors) {
        defaults
    } else {
        IconToggleButtonColors {
            container_color: config.colors.container_color,
            content_color: config.colors.content_color,
            disabled_container_color: config.colors.disabled_container_color,
            disabled_content_color: config.colors.disabled_content_color,
            checked_container_color: config.colors.container_color,
            checked_content_color: config.colors.content_color,
        }
    }
}

/// Replace the button semantics already attached by the icon button render,
/// so role, checked state and the activation action stay on one node.
fn replace_semantics(view: &mut View, semantics: &Semantics) -> bool {
    if let Some(existing) = &mut view.modifier.semantics
        && existing.role == Role::Button
    {
        existing.role = semantics.role;
        existing.enabled = semantics.enabled;
        existing.checked = semantics.checked;
        if semantics.label.is_some() {
            existing.label = semantics.label.clone();
        }
        return true;
    }
    for child in &mut view.children {
        if replace_semantics(child, semantics) {
            return true;
        }
    }
    false
}

fn toggle_semantics(mut view: View, checked: bool, enabled: bool, label: Option<String>) -> View {
    let mut semantics = Semantics {
        role: Role::Checkbox,
        enabled,
        checked: Some(checked),
        ..Default::default()
    };
    if let Some(label) = label {
        semantics.label = Some(label);
    }
    if replace_semantics(&mut view, &semantics) {
        view
    } else {
        view.semantics(semantics)
    }
}

pub fn IconToggleButton(
    checked: bool,
    on_checked_change: impl Fn(bool) + 'static,
    icon: View,
    label: Option<String>,
    config: IconButtonConfig,
) -> View {
    let mut config = config.for_toggle(checked);
    let colors = toggle_colors(&config, IconToggleButtonColors::standard());
    let (_, content) = colors.resolve(config.enabled, checked);
    config.colors = IconButtonColors {
        container_color: Color::TRANSPARENT,
        content_color: content,
        disabled_container_color: Color::TRANSPARENT,
        disabled_content_color: colors.disabled_content_color,
    };
    let enabled = config.enabled;
    toggle_semantics(
        IconButton(icon, move || on_checked_change(!checked), config),
        checked,
        enabled,
        label,
    )
}

pub fn FilledIconToggleButton(
    checked: bool,
    on_checked_change: impl Fn(bool) + 'static,
    icon: View,
    label: Option<String>,
    config: IconButtonConfig,
) -> View {
    let mut config = config.for_toggle(checked);
    let colors = toggle_colors(&config, IconToggleButtonColors::filled());
    let (container, content) = colors.resolve(config.enabled, checked);
    config.colors = IconButtonColors {
        container_color: container,
        content_color: content,
        disabled_container_color: colors.disabled_container_color,
        disabled_content_color: colors.disabled_content_color,
    };
    let enabled = config.enabled;
    toggle_semantics(
        FilledIconButton(icon, move || on_checked_change(!checked), config),
        checked,
        enabled,
        label,
    )
}

pub fn FilledTonalIconToggleButton(
    checked: bool,
    on_checked_change: impl Fn(bool) + 'static,
    icon: View,
    label: Option<String>,
    config: IconButtonConfig,
) -> View {
    let mut config = config.for_toggle(checked);
    let colors = toggle_colors(&config, IconToggleButtonColors::filled_tonal());
    let (container, content) = colors.resolve(config.enabled, checked);
    config.colors = IconButtonColors {
        container_color: container,
        content_color: content,
        disabled_container_color: colors.disabled_container_color,
        disabled_content_color: colors.disabled_content_color,
    };
    let enabled = config.enabled;
    toggle_semantics(
        FilledTonalIconButton(icon, move || on_checked_change(!checked), config),
        checked,
        enabled,
        label,
    )
}

pub fn OutlinedIconToggleButton(
    checked: bool,
    on_checked_change: impl Fn(bool) + 'static,
    icon: View,
    label: Option<String>,
    config: IconButtonConfig,
) -> View {
    let mut config = config.for_toggle(checked);
    let colors = toggle_colors(&config, IconToggleButtonColors::outlined());
    let (container, content) = colors.resolve(config.enabled, checked);
    config.colors = IconButtonColors {
        container_color: container,
        content_color: content,
        disabled_container_color: colors.disabled_container_color,
        disabled_content_color: colors.disabled_content_color,
    };
    let enabled = config.enabled;
    let sz = config.container_size.unwrap_or(DpSize::new(
        IconButtonDefaults::CONTAINER_SIZE,
        IconButtonDefaults::CONTAINER_SIZE,
    ));
    let border = if checked {
        None
    } else {
        Some((Dp(1.0), content))
    };
    toggle_semantics(
        icon_button_render(
            icon,
            move || on_checked_change(!checked),
            &config,
            config.colors,
            sz,
            Some(container),
            border,
            StateColors {
                default: Color::TRANSPARENT,
                hovered: Color::TRANSPARENT,
                focused: Color::TRANSPARENT,
                pressed: Color::TRANSPARENT,
                dragged: Color::TRANSPARENT,
                disabled: Color::TRANSPARENT,
            },
            true,
        ),
        checked,
        enabled,
        label,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expressive_icon_button_animates_pressed_before_checked() {
        let ui = repose_ui_test::UiTest::new((80, 80), move || {
            FilledIconToggleButton(
                true,
                |_| {},
                Box(Modifier::new()),
                None,
                IconButtonConfig {
                    shapes: Some(IconButtonDefaults::toggleable_shapes()),
                    modifier: Modifier::new().test_tag("button"),
                    ..Default::default()
                },
            )
        });
        let radius = || {
            ui.frame()
                .scene
                .nodes
                .iter()
                .find_map(|node| match node {
                    SceneNode::Rect { radius, rect, .. } if rect.w == 40.0 => Some(radius[0].0),
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(radius(), 12.0);
        ui.on_node_with_tag("button").perform_touch_input(|touch| {
            touch.down_center();
            touch.pump();
            ui.advance_frames(2);
            assert!(radius() < 12.0 && radius() > 8.0);
            ui.advance_until_settled();
            assert_eq!(radius(), 8.0);
            touch.up();
        });
        ui.advance_until_settled();
        assert_eq!(radius(), 12.0);
    }

    #[test]
    fn size_presets_match_the_tokens() {
        let size = |config: IconButtonConfig| {
            let size = config.container_size.expect("a preset has a size");
            (size.width.0, size.height.0)
        };
        use IconButtonWidthOption::{Narrow, Uniform, Wide};
        assert_eq!(size(IconButtonConfig::extra_small(Uniform)), (32.0, 32.0));
        assert_eq!(size(IconButtonConfig::extra_small(Narrow)), (28.0, 32.0));
        assert_eq!(size(IconButtonConfig::extra_small(Wide)), (40.0, 32.0));
        assert_eq!(size(IconButtonConfig::small(Uniform)), (40.0, 40.0));
        assert_eq!(size(IconButtonConfig::small(Narrow)), (32.0, 40.0));
        assert_eq!(size(IconButtonConfig::small(Wide)), (52.0, 40.0));
        assert_eq!(size(IconButtonConfig::medium(Uniform)), (56.0, 56.0));
        assert_eq!(size(IconButtonConfig::medium(Narrow)), (48.0, 56.0));
        assert_eq!(size(IconButtonConfig::medium(Wide)), (72.0, 56.0));
        assert_eq!(size(IconButtonConfig::large(Uniform)), (96.0, 96.0));
        assert_eq!(size(IconButtonConfig::xlarge(Uniform)), (136.0, 136.0));
    }
}
