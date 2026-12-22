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
    let mut pad = config
        .content_padding
        .unwrap_or_else(|| part.padding(config.height));
    if locals::text_direction() == locals::TextDirection::Rtl {
        std::mem::swap(&mut pad.left, &mut pad.right);
    }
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
                theme().typography.label_large.font_size,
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

pub fn SplitButtonOutlinedLeadingButton(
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
        ButtonColors::outlined(),
        SplitPart::Leading,
    )
}

pub fn SplitButtonOutlinedTrailingButton(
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
        ButtonColors::outlined(),
        SplitPart::Trailing,
    )
}

pub fn SplitButtonElevatedLeadingButton(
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
        ButtonColors::elevated(),
        SplitPart::Leading,
    )
}

pub fn SplitButtonElevatedTrailingButton(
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
        ButtonColors::elevated(),
        SplitPart::Trailing,
    )
}

/// State for the overflow menu in [`ButtonGroup`] (Compose
/// `ButtonGroupMenuState`). Cloning shares the same open state, so menu
/// content can dismiss the popup from its click handlers.
#[derive(Clone)]
pub struct ButtonGroupMenuState {
    menu: Rc<super::MenuState>,
}

impl Default for ButtonGroupMenuState {
    fn default() -> Self {
        Self::new()
    }
}

impl ButtonGroupMenuState {
    pub fn new() -> Self {
        Self {
            menu: Rc::new(super::MenuState::new()),
        }
    }
    pub fn is_showing(&self) -> bool {
        self.menu.is_open()
    }
    pub fn dismiss(&mut self) {
        self.menu.dismiss();
    }
    pub fn show(&mut self) {
        self.menu.open();
    }
    pub(crate) fn menu(&self) -> Rc<super::MenuState> {
        self.menu.clone()
    }
}

/// Scope passed to [`ButtonGroup`]'s content closure.
pub struct ButtonGroupScope {
    items: Vec<ButtonGroupItem>,
}

/// Internal item held by `ButtonGroupScope`.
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
        let menu_cb = cb.clone();
        let menu_label = label.clone();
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
            menu_content: Some(Box::new(move |state| {
                let item = super::DropdownMenuItem::new(menu_label.clone(), move || {
                    (menu_cb)();
                });
                super::dropdown_menu::render_dropdown_item(
                    &theme(),
                    &item,
                    state.menu(),
                    &super::DropdownMenuConfig::default(),
                    None,
                )
            })),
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
        let menu_cb = cb.clone();
        let menu_label = label.clone();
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
            menu_content: Some(Box::new(move |state| {
                let mut item = super::DropdownMenuItem::new(menu_label.clone(), move || {
                    (menu_cb)(!checked);
                });
                item.selected = checked;
                super::dropdown_menu::render_dropdown_item(
                    &theme(),
                    &item,
                    state.menu(),
                    &super::DropdownMenuConfig::default(),
                    None,
                )
            })),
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
/// Items are added via [`ButtonGroupScope::clickable_item`],
/// [`ButtonGroupScope::toggleable_item`], and
/// [`ButtonGroupScope::custom_item`]. When the row runs out of width, the
/// trailing items collapse into an overflow button that opens them as a menu
/// (Compose's `ButtonGroup` overflow behaviour).
/// Configuration for [`ButtonGroup`].
#[derive(Clone)]
pub struct ButtonGroupConfig {
    pub modifier: Modifier,
    pub gap: Dp,
    /// Percentage of an interacted child's width it expands by while pressed,
    /// compressing its neighbours (Compose `expandedRatio`).
    pub expanded_ratio: f32,
    /// Cross-axis alignment of the items (Compose `verticalAlignment`).
    pub align_items: AlignItems,
    /// Custom overflow indicator receiving the menu state
    /// (Compose `overflowIndicator`). Defaults to a "more" icon button.
    pub overflow_indicator: Option<Rc<dyn Fn(&mut ButtonGroupMenuState) -> View>>,
}

impl Default for ButtonGroupConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            gap: Dp::ZERO,
            // Compose `ButtonGroupDefaults.ExpandedRatio`.
            expanded_ratio: 0.15,
            // Compose `verticalAlignment` defaults to Top.
            align_items: AlignItems::START,
            overflow_indicator: None,
        }
    }
}

/// Per-item width factors for [`ButtonGroup`]: the interacted item grows by
/// `ratio` while the others share the loss, like Compose's measure policy.
fn button_group_weights(count: usize, active: Option<usize>, ratio: f32) -> Vec<f32> {
    let ratio = ratio.clamp(0.0, 1.0);
    (0..count)
        .map(|i| match active {
            Some(j) if i == j => 1.0 + ratio,
            Some(_) => 1.0 - ratio / (count.max(2) - 1) as f32,
            None => 1.0,
        })
        .map(|weight| weight.max(0.1))
        .collect()
}

pub fn ButtonGroup(config: ButtonGroupConfig, content: impl FnOnce(&mut ButtonGroupScope)) -> View {
    let modifier = config.modifier.clone();
    let gap = config.gap;
    let mut scope = ButtonGroupScope::new();
    content(&mut scope);
    let menu_state: Rc<super::MenuState> = remember(super::MenuState::new);
    let mut bg_state = ButtonGroupMenuState {
        menu: menu_state.clone(),
    };

    let mut item_views: Vec<View> = Vec::new();
    let mut menu_views: Vec<Option<View>> = Vec::new();
    for item in scope.items {
        item_views.push((item.button_group_content)());
        menu_views.push(item.menu_content.map(|f| f(&mut bg_state)));
    }
    let count = item_views.len();

    let item_widths: Vec<f32> = item_views
        .iter()
        .map(|v| {
            let mut engine = repose_ui::layout::LayoutEngine::new();
            engine
                .intrinsic_size(v, repose_ui::layout::IntrinsicSizeMode::MaxContent)
                .0
        })
        .collect();

    // The interacted item grows by `expanded_ratio` while its neighbours
    // compress, like Compose's `ButtonGroupMeasurePolicy`.
    let group_id = remember(unique_component_id);
    let pressed = remember(|| signal(None::<usize>));
    let active = pressed.get();
    let weights = button_group_weights(count, active, config.expanded_ratio);
    let item_views: Vec<View> = item_views
        .into_iter()
        .enumerate()
        .map(|(i, view)| {
            let weight = animate_f32(
                format!("bg_weight_{group_id}_{i}"),
                weights[i],
                theme().motion.fast_spatial,
            );
            let down = pressed.clone();
            let up = pressed.clone();
            let cancel = pressed.clone();
            Box(Modifier::new()
                .width(Px(item_widths[i].max(1.0)).to_dp() * weight)
                .flex_shrink(0.0)
                .on_pointer_down(move |_| down.set(Some(i)))
                .on_pointer_up(move |_| up.set(None))
                .on_pointer_cancel(move |_| cancel.set(None)))
            .child(view)
        })
        .collect();

    let custom_indicator = config.overflow_indicator.clone();
    let overflow_trigger = match custom_indicator {
        Some(build) => build(&mut bg_state),
        None => super::IconButton(
            crate::Icon(crate::Symbol::new("more_horiz", '\u{E5D3}')),
            {
                let menu = menu_state.clone();
                move || menu.open()
            },
            super::IconButtonConfig::default(),
        ),
    };
    let overflow_width = {
        let mut engine = repose_ui::layout::LayoutEngine::new();
        engine
            .intrinsic_size(
                &overflow_trigger,
                repose_ui::layout::IntrinsicSizeMode::MaxContent,
            )
            .0
            .max(40.0)
    };

    // Visible count from the last layout pass; updated by the layout closure
    // below so the overflow menu opens with the items actually hidden.
    let visible_cell = remember(|| std::cell::Cell::new(usize::MAX));
    let gap_px = gap.to_px().0;
    let count_visible = move |viewport_x: f32| -> usize {
        let mut visible = 0usize;
        let mut used = 0.0f32;
        for (i, &w) in item_widths.iter().enumerate() {
            let lead = if i == 0 { 0.0 } else { gap_px };
            let more = i + 1 < count;
            let reserve = if more { gap_px + overflow_width } else { 0.0 };
            if visible == 0 || used + lead + w + reserve <= viewport_x + 0.5 {
                used += lead + w;
                visible = i + 1;
            } else {
                break;
            }
        }
        visible
    };
    let visible_now = {
        let laid = visible_cell.get();
        if laid == usize::MAX {
            // Before the first layout pass, estimate from the requested width
            // (or the window) so the overflow trigger is right on frame 1.
            let est = modifier
                .width
                .or(modifier.max_width)
                .map(|d| d.to_px().0)
                .unwrap_or_else(|| Dp(locals::get_window_container_width()).to_px().0);
            count_visible(est).min(count)
        } else {
            laid.min(count)
        }
    };
    let entries: Vec<super::DropdownMenuEntry> = menu_views
        .get(visible_now..)
        .unwrap_or(&[])
        .iter()
        .filter_map(|v| v.clone().map(super::DropdownMenuEntry::Custom))
        .collect();
    let overflow_view: Option<View> = if visible_now < count && !entries.is_empty() {
        Some(super::DropdownMenu(
            menu_state.clone(),
            Modifier::new(),
            overflow_trigger.clone(),
            entries,
            super::DropdownMenuConfig::default(),
        ))
    } else {
        None
    };

    let mut row_modifier = modifier.gap(gap).align_items(config.align_items);
    row_modifier.layout_content = Some(Rc::new(move |viewport, _measure| {
        let visible = count_visible(viewport.x);
        let has_menu_for_hidden = count > visible
            && menu_views
                .get(visible..)
                .is_some_and(|rest| rest.iter().any(|v| v.is_some()));
        let visible = if count > visible && !has_menu_for_hidden {
            count
        } else {
            visible
        };
        if visible_cell.get() != visible {
            visible_cell.set(visible);
            request_frame();
        }
        let mut children: Vec<View> = item_views[..visible].to_vec();
        if visible < count
            && let Some(overflow) = &overflow_view
        {
            children.push(overflow.clone());
        }
        children
    }));
    Row(row_modifier)
}

#[cfg(test)]
mod tests {
    use super::*;
    use repose_ui_test::UiTest;

    fn button_widths(ui: &UiTest) -> Vec<f32> {
        let mut rects: Vec<Rect> = ui
            .frame()
            .scene
            .nodes
            .iter()
            .filter_map(|node| match node {
                SceneNode::Rect { rect, .. } if rect.h > 20.0 && rect.w > 20.0 => Some(*rect),
                _ => None,
            })
            .collect();
        rects.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
        rects.into_iter().map(|r| r.w).collect()
    }

    #[test]
    fn split_button_dropdown_keeps_its_gap_in_rtl() {
        use crate::material3::{DropdownMenu, DropdownMenuConfig, MenuState};
        let parts = |direction| {
            locals::with_text_direction(direction, || {
                let ui = UiTest::new((300, 80), || {
                    SplitButtonLayout(
                        SplitButtonLeadingButton(
                            Modifier::new(),
                            || {},
                            ButtonConfig::default(),
                            || {
                                Box(Modifier::new()
                                    .size(Dp(32.0), Dp(16.0))
                                    .background(Color::WHITE))
                            },
                        ),
                        DropdownMenu(
                            remember(MenuState::new),
                            Modifier::new(),
                            SplitButtonTrailingButton(
                                Modifier::new(),
                                || {},
                                ButtonConfig::default(),
                                || Box(Modifier::new().size(Dp(18.0), Dp(18.0))),
                            ),
                            Vec::new(),
                            DropdownMenuConfig::default(),
                        ),
                        SplitButtonConfig::default(),
                    )
                });
                let rects: Vec<_> = ui
                    .frame()
                    .scene
                    .nodes
                    .iter()
                    .filter_map(|node| match node {
                        SceneNode::Rect { rect, radius, .. }
                            if rect.h == 40.0 || rect.h == 16.0 =>
                        {
                            Some((*rect, *radius))
                        }
                        _ => None,
                    })
                    .collect();
                assert_eq!(rects.len(), 3);
                rects
            })
        };
        let ltr = parts(TextDirection::Ltr);
        let rtl = parts(TextDirection::Rtl);
        assert_eq!(ltr[2].0.x - ltr[0].0.x - ltr[0].0.w, 2.0);
        assert_eq!(rtl[0].0.x - rtl[2].0.x - rtl[2].0.w, 2.0);
        for ((left, r), (right, mirrored)) in ltr.iter().zip(&rtl) {
            assert_eq!(left.x + right.x + right.w, 300.0);
            assert_eq!(*mirrored, [r[1], r[0], r[3], r[2]]);
        }
    }

    #[test]
    fn group_weights_match_the_expanded_ratio() {
        assert_eq!(button_group_weights(3, None, 0.15), vec![1.0, 1.0, 1.0]);
        let pressed = button_group_weights(2, Some(0), 0.15);
        assert!((pressed[0] - 1.15).abs() < 1e-6, "{pressed:?}");
        assert!((pressed[1] - 0.85).abs() < 1e-6, "{pressed:?}");
        let pressed = button_group_weights(3, Some(1), 0.15);
        assert!((pressed[1] - 1.15).abs() < 1e-6, "{pressed:?}");
        for neighbour in [pressed[0], pressed[2]] {
            assert!((neighbour - 0.925).abs() < 1e-6, "{pressed:?}");
        }
        assert!(
            button_group_weights(4, Some(2), 1.0)[0] >= 0.1,
            "weights never collapse"
        );
    }
}
