#![allow(non_snake_case)]

use std::rc::Rc;

use super::buttons::resolve_button_colors;
use super::util::apply_m3_clickable;
use super::{ButtonColors, ButtonConfig, SplitButtonDefaults, ToggleButtonConfig};
use repose_core::{locals::with_content_color, *};
use repose_ui::{Box, Row, Text, TextStyle, ViewExt, anim::animate_f32};

/// Configuration for [`SplitButtonLayout`].
#[derive(Clone)]
pub struct SplitButtonConfig {
    pub modifier: Modifier,
    pub spacing: Dp,
}

impl Default for SplitButtonConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            spacing: SplitButtonDefaults::SPACING,
        }
    }
}

/// M3 SplitButtonLayout -> places leading and trailing buttons side by side.
///
/// Pass styled buttons (via [`Button`], [`FilledTonalButton`], etc.) or use
/// the factory helpers below for properly-shaped split button parts.
pub fn SplitButtonLayout(
    leading_button: View,
    trailing_button: View,
    config: SplitButtonConfig,
) -> View {
    Row(config
        .modifier
        .min_height(Dp(48.0))
        .gap(config.spacing)
        .align_items(AlignItems::CENTER))
    .child((leading_button, trailing_button))
}

#[derive(Clone, Copy)]
enum SplitPart {
    Leading,
    Trailing,
    Toggle(bool),
}

impl SplitPart {
    fn padding(self, height: Dp) -> PaddingValues {
        use SplitButtonDefaults as D;
        let leading = matches!(self, Self::Leading);
        match (leading, height.0) {
            (true, h) if h < D::SMALL_CONTAINER_HEIGHT.0 => D::xsmall_leading_content_padding(),
            (true, h) if h < D::MEDIUM_CONTAINER_HEIGHT.0 => D::small_leading_content_padding(),
            (true, h) if h < D::LARGE_CONTAINER_HEIGHT.0 => D::medium_leading_content_padding(),
            (true, h) if h < D::XLARGE_CONTAINER_HEIGHT.0 => D::large_leading_content_padding(),
            (true, _) => D::xlarge_leading_content_padding(),
            (false, h) if h < D::SMALL_CONTAINER_HEIGHT.0 => D::xsmall_trailing_content_padding(),
            (false, h) if h < D::MEDIUM_CONTAINER_HEIGHT.0 => D::small_trailing_content_padding(),
            (false, h) if h < D::LARGE_CONTAINER_HEIGHT.0 => D::medium_trailing_content_padding(),
            (false, h) if h < D::XLARGE_CONTAINER_HEIGHT.0 => D::large_trailing_content_padding(),
            (false, _) => D::xlarge_trailing_content_padding(),
        }
    }

    fn radii(self, height: Dp, pressed: bool) -> [Dp; 4] {
        use SplitButtonDefaults as D;
        let (rest, down) =
            if height.0 <= (D::XSMALL_CONTAINER_HEIGHT + D::SMALL_CONTAINER_HEIGHT).0 * 0.5 {
                (
                    D::XSMALL_INNER_CORNER_SIZE,
                    D::XSMALL_INNER_CORNER_SIZE_PRESSED,
                )
            } else if height.0 <= (D::SMALL_CONTAINER_HEIGHT + D::MEDIUM_CONTAINER_HEIGHT).0 * 0.5 {
                (
                    D::SMALL_INNER_CORNER_SIZE,
                    D::SMALL_INNER_CORNER_SIZE_PRESSED,
                )
            } else if height.0 <= (D::MEDIUM_CONTAINER_HEIGHT + D::LARGE_CONTAINER_HEIGHT).0 * 0.5 {
                (
                    D::MEDIUM_INNER_CORNER_SIZE,
                    D::MEDIUM_INNER_CORNER_SIZE_PRESSED,
                )
            } else if height.0 <= (D::LARGE_CONTAINER_HEIGHT + D::XLARGE_CONTAINER_HEIGHT).0 * 0.5 {
                (
                    D::LARGE_INNER_CORNER_SIZE,
                    D::LARGE_INNER_CORNER_SIZE_PRESSED,
                )
            } else {
                (
                    D::XLARGE_INNER_CORNER_SIZE,
                    D::XLARGE_INNER_CORNER_SIZE_PRESSED,
                )
            };
        let outer = height * 0.5;
        let target = if pressed {
            down
        } else if matches!(self, Self::Toggle(true)) {
            outer
        } else {
            rest
        };
        let id = remember(unique_component_id);
        let inner = Dp(animate_f32(
            format!("split:{id}"),
            target.0,
            theme().motion.default_effects,
        ));
        let rtl = locals::text_direction() == locals::TextDirection::Rtl;
        if matches!(self, Self::Leading) != rtl {
            [outer, inner, inner, outer]
        } else {
            [inner, outer, outer, inner]
        }
    }
}

fn split_button_impl(
    outer_modifier: Modifier,
    on_click: impl Fn() + 'static,
    content: impl FnOnce() -> View,
    config: ButtonConfig,
    defaults: ButtonColors,
    part: SplitPart,
) -> View {
    let (fg, bg, state_colors, elevation) = resolve_button_colors(&config, defaults);
    let source = config
        .interaction_source
        .map(Rc::new)
        .unwrap_or_else(|| remember(MutableInteractionSource::new));
    let radii = part.radii(
        config.height,
        config.enabled && source.source().collect_is_pressed(),
    );
    let pad = config
        .content_padding
        .unwrap_or_else(|| part.padding(config.height));
    let mut m = Modifier::new()
        .height(config.height)
        .min_width(SplitButtonDefaults::LEADING_BUTTON_MIN_WIDTH)
        .padding_values(pad)
        .clip_rounded_radii(radii)
        .background(bg.unwrap_or(Color::TRANSPARENT))
        .state_colors(state_colors)
        .state_elevation(elevation.unwrap_or_else(super::ButtonDefaults::state_elevation_default))
        .align_items(AlignItems::CENTER)
        .justify_content(JustifyContent::CENTER);
    if let Some((w, c, r)) = config.border {
        m = m.border(w, c, r);
    }
    if matches!(part, SplitPart::Toggle(true)) {
        m = m.draw_with_content(move |scene, rect, alpha| {
            scene.nodes.push(SceneNode::Rect {
                rect,
                radius: radii.map(|r| r.to_px()),
                brush: fg
                    .with_alpha_f32(0.10 * alpha * (fg.3 as f32 / 255.0))
                    .into(),
            });
        });
    }
    m = apply_m3_clickable(m, &source, fg, config.enabled, on_click)
        .semantics(Semantics {
            role: Role::Button,
            enabled: config.enabled,
            checked: match part {
                SplitPart::Toggle(checked) => Some(checked),
                _ => None,
            },
            ..Default::default()
        })
        .then(outer_modifier)
        .then(config.modifier);
    with_content_color(fg, || {
        repose_core::locals::with_text_style(
            super::util::role_text_style(
                theme().typography.label_large,
                500,
                Sp(20.0),
                Sp(0.1),
            ),
            || Box(m).child(content()),
        )
    })
}

pub fn SplitButtonLeadingButton(
    modifier: Modifier,
    on_click: impl Fn() + 'static,
    config: super::ButtonConfig,
    content: impl FnOnce() -> View,
) -> View {
    split_button_impl(
        modifier,
        on_click,
        content,
        config,
        ButtonColors::filled(),
        SplitPart::Leading,
    )
}

pub fn SplitButtonTrailingButton(
    modifier: Modifier,
    on_click: impl Fn() + 'static,
    config: super::ButtonConfig,
    content: impl FnOnce() -> View,
) -> View {
    split_button_impl(
        modifier,
        on_click,
        content,
        config,
        ButtonColors::filled(),
        SplitPart::Trailing,
    )
}

fn trailing_config(config: ToggleButtonConfig, checked: bool) -> ButtonConfig {
    ButtonConfig {
        modifier: config.modifier,
        enabled: config.enabled,
        content_color: if checked {
            config.checked_content_color.or(config.content_color)
        } else {
            config.content_color
        },
        container_color: if checked {
            config.checked_container_color.or(config.container_color)
        } else {
            config.container_color
        },
        state_colors: config.state_colors,
        state_elevation: config.state_elevation,
        border: config.border,
        content_padding: config.content_padding,
        height: config.height,
        interaction_source: config.interaction_source,
        ..Default::default()
    }
}

pub fn SplitButtonTrailingToggleButton(
    checked: bool,
    on_checked_change: impl Fn(bool) + 'static,
    modifier: Modifier,
    config: super::ToggleButtonConfig,
    content: impl FnOnce(bool) -> View,
) -> View {
    split_button_impl(
        modifier,
        move || on_checked_change(!checked),
        || content(checked),
        trailing_config(config, checked),
        ButtonColors::filled(),
        SplitPart::Toggle(checked),
    )
}

pub fn SplitButtonTonalLeadingButton(
    modifier: Modifier,
    on_click: impl Fn() + 'static,
    config: super::ButtonConfig,
    content: impl FnOnce() -> View,
) -> View {
    split_button_impl(
        modifier,
        on_click,
        content,
        config,
        ButtonColors::tonal(),
        SplitPart::Leading,
    )
}

pub fn SplitButtonTonalTrailingToggleButton(
    checked: bool,
    on_checked_change: impl Fn(bool) + 'static,
    modifier: Modifier,
    config: super::ToggleButtonConfig,
    content: impl FnOnce(bool) -> View,
) -> View {
    split_button_impl(
        modifier,
        move || on_checked_change(!checked),
        || content(checked),
        trailing_config(config, checked),
        ButtonColors::tonal(),
        SplitPart::Toggle(checked),
    )
}

/// State for the overflow menu in [`ButtonGroup`].
pub struct ButtonGroupMenuState {
    pub is_showing: bool,
}

impl ButtonGroupMenuState {
    pub fn dismiss(&mut self) {
        self.is_showing = false;
    }
    pub fn show(&mut self) {
        self.is_showing = true;
    }
}

/// Scope passed to [`ButtonGroup`]'s content closure.
pub struct ButtonGroupScope {
    items: Vec<ButtonGroupItem>,
}

/// Internal item held by `ButtonGroupScope`.
#[allow(dead_code)] // `menu_content` is populated via the public API (WIP overflow menus).
struct ButtonGroupItem {
    button_group_content: Box<dyn FnOnce() -> View>,
    menu_content: Option<Box<dyn FnOnce(&mut ButtonGroupMenuState) -> View>>,
}

impl ButtonGroupScope {
    fn new() -> Self {
        Self { items: Vec::new() }
    }

    /// Add a clickable item (rendered as a [`Button`] internally).
    pub fn clickable_item(
        &mut self,
        on_click: impl Fn() + 'static,
        label: String,
        icon: Option<View>,
    ) {
        let cb = Rc::new(on_click);
        let cb2 = cb.clone();
        self.items.push(ButtonGroupItem {
            button_group_content: Box::new(move || {
                let cb = cb2.clone();
                let config = super::ButtonConfig {
                    shape_radius: Dp(0.0),
                    ..Default::default()
                };
                super::Button(
                    Modifier::new().flex_grow(1.0),
                    move || (cb)(),
                    config,
                    move || {
                        let label = label.clone();
                        let t = Text(label).single_line();
                        match icon.clone() {
                            Some(ic) => Box(Modifier::new()).child((ic, t)),
                            None => t,
                        }
                    },
                )
            }),
            menu_content: None,
        });
    }

    /// Add a toggleable item (rendered as a [`ToggleButton`] internally).
    pub fn toggleable_item(
        &mut self,
        checked: bool,
        on_checked_change: impl Fn(bool) + 'static,
        label: String,
        icon: Option<View>,
    ) {
        let cb = Rc::new(on_checked_change);
        let cb2 = cb.clone();
        self.items.push(ButtonGroupItem {
            button_group_content: Box::new(move || {
                let cb = cb2.clone();
                let config = super::ToggleButtonConfig {
                    shape_radius: Dp(0.0),
                    ..Default::default()
                };
                super::ToggleButton(
                    checked,
                    move |b| (cb)(b),
                    config,
                    move |_| {
                        let label = label.clone();
                        let t = Text(label).single_line();
                        match icon.clone() {
                            Some(ic) => Box(Modifier::new()).child((ic, t)),
                            None => t,
                        }
                    },
                )
            }),
            menu_content: None,
        });
    }

    /// Add a custom item with a button group composable and an optional overflow menu content.
    pub fn custom_item(
        &mut self,
        button_group_content: impl FnOnce() -> View + 'static,
        menu_content: Option<impl FnOnce(&mut ButtonGroupMenuState) -> View + 'static>,
    ) {
        self.items.push(ButtonGroupItem {
            button_group_content: Box::new(button_group_content),
            menu_content: menu_content.map(|f| {
                let b: Box<dyn FnOnce(&mut ButtonGroupMenuState) -> View> = Box::new(f);
                b
            }),
        });
    }
}

/// M3 ButtonGroup -> a horizontal sequence of related action items.
///
/// Items are added via [`ButtonGroupScope::clickable_item`] and
/// [`ButtonGroupScope::toggleable_item`].
pub fn ButtonGroup(
    modifier: Modifier,
    gap: Dp,
    content: impl FnOnce(&mut ButtonGroupScope),
) -> View {
    let mut scope = ButtonGroupScope::new();
    content(&mut scope);
    Row(modifier.gap(gap).align_items(AlignItems::CENTER)).with_children(
        scope
            .items
            .into_iter()
            .map(|item| (item.button_group_content)())
            .collect::<Vec<View>>(),
    )
}
