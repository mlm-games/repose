#![allow(non_snake_case)]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::Ordering;

use repose_core::*;
use repose_ui::anim_ext::{
    AnimatedVisibility, AnimatedVisibilityConfig, EnterTransition, ExitTransition, fadeIn, fadeOut,
};
use repose_ui::{Box, FlowRow, FlowRowConfig, Row, ViewExt};

use super::util::{
    FILTERCHIP_COUNTER, apply_m3_clickable, icon_content_with_color, with_button_semantics,
};
use super::*;

/// Color slots for chips (both non-selectable and selectable).
#[derive(Clone, Copy, Debug)]
pub struct ChipColors {
    pub container_color: Color,
    pub label_color: Color,
    pub leading_icon_color: Color,
    pub trailing_icon_color: Color,
    pub disabled_container_color: Color,
    pub disabled_label_color: Color,
    pub disabled_leading_icon_color: Color,
    pub disabled_trailing_icon_color: Color,
    pub selected_container_color: Color,
    pub selected_label_color: Color,
    pub selected_leading_icon_color: Color,
    pub selected_trailing_icon_color: Color,
    pub disabled_selected_container_color: Color,
    pub disabled_selected_label_color: Color,
    pub disabled_selected_leading_icon_color: Color,
    pub disabled_selected_trailing_icon_color: Color,
}

impl ChipColors {
    pub fn container(&self, enabled: bool, selected: bool) -> Color {
        match (enabled, selected) {
            (true, true) => self.selected_container_color,
            (true, false) => self.container_color,
            (false, true) => self.disabled_selected_container_color,
            (false, false) => self.disabled_container_color,
        }
    }
    pub fn label(&self, enabled: bool, selected: bool) -> Color {
        if !enabled {
            if selected {
                self.disabled_selected_label_color
            } else {
                self.disabled_label_color
            }
        } else if selected {
            self.selected_label_color
        } else {
            self.label_color
        }
    }
    pub fn leading_icon(&self, enabled: bool, selected: bool) -> Color {
        if !enabled {
            if selected {
                self.disabled_selected_leading_icon_color
            } else {
                self.disabled_leading_icon_color
            }
        } else if selected {
            self.selected_leading_icon_color
        } else {
            self.leading_icon_color
        }
    }
    pub fn trailing_icon(&self, enabled: bool, selected: bool) -> Color {
        if !enabled {
            if selected {
                self.disabled_selected_trailing_icon_color
            } else {
                self.disabled_trailing_icon_color
            }
        } else if selected {
            self.selected_trailing_icon_color
        } else {
            self.trailing_icon_color
        }
    }
}

/// Elevation levels for chips.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChipElevation {
    pub default: Dp,
    pub hovered: Dp,
    pub focused: Dp,
    pub pressed: Dp,
    pub dragged: Dp,
    pub disabled: Dp,
}

impl ChipElevation {
    pub fn to_state_elevation(&self) -> StateElevation {
        StateElevation {
            default: self.default,
            hovered: self.hovered,
            focused: self.focused,
            pressed: self.pressed,
            dragged: self.dragged,
            disabled: self.disabled,
        }
    }
}

impl Default for ChipElevation {
    fn default() -> Self {
        Self {
            default: ChipDefaults::elevation_default(),
            hovered: ChipDefaults::elevation_hovered(),
            focused: ChipDefaults::elevation_focused(),
            pressed: ChipDefaults::elevation_pressed(),
            dragged: ChipDefaults::elevation_dragged(),
            disabled: ChipDefaults::elevation_disabled(),
        }
    }
}

/// Configuration for chips.
#[derive(Clone, Debug)]
pub struct ChipConfig {
    pub modifier: Modifier,
    pub enabled: bool,
    pub colors: ChipColors,
    pub elevation: ChipElevation,
    pub border_width: Dp,
    /// Border width while selected; falls back to `border_width`.
    pub selected_border_width: Option<Dp>,
    pub border_color: Color,
    pub selected_border_color: Color,
    pub disabled_border_color: Color,
    pub disabled_selected_border_color: Color,
    pub shape_radius: Dp,
    pub horizontal_padding: Dp,
    pub start_padding: Option<Dp>,
    pub end_padding: Option<Dp>,
    pub interaction_source: Option<MutableInteractionSource>,
    /// Renders checkbox semantics (FilterChip / InputChip) instead of button
    /// semantics.
    pub selectable: bool,
}

impl Default for ChipConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            enabled: true,
            colors: ChipColors {
                container_color: ChipDefaults::container_color(),
                label_color: ChipDefaults::label_color(),
                leading_icon_color: ChipDefaults::leading_icon_color(),
                trailing_icon_color: ChipDefaults::trailing_icon_color(),
                disabled_container_color: ChipDefaults::disabled_container_color(),
                disabled_label_color: ChipDefaults::disabled_label_color(),
                disabled_leading_icon_color: ChipDefaults::disabled_leading_icon_color(),
                disabled_trailing_icon_color: ChipDefaults::disabled_trailing_icon_color(),
                selected_container_color: ChipDefaults::selected_container_color(),
                selected_label_color: ChipDefaults::selected_label_color(),
                selected_leading_icon_color: ChipDefaults::selected_leading_icon_color(),
                selected_trailing_icon_color: ChipDefaults::selected_trailing_icon_color(),
                disabled_selected_container_color: ChipDefaults::disabled_selected_container_color(
                ),
                disabled_selected_label_color: ChipDefaults::disabled_selected_label_color(),
                disabled_selected_leading_icon_color:
                    ChipDefaults::disabled_selected_leading_icon_color(),
                disabled_selected_trailing_icon_color:
                    ChipDefaults::disabled_selected_trailing_icon_color(),
            },
            elevation: ChipElevation::default(),
            border_width: ChipDefaults::BORDER_WIDTH,
            selected_border_width: None,
            border_color: ChipDefaults::border_color(),
            selected_border_color: ChipDefaults::selected_border_color(),
            disabled_border_color: ChipDefaults::disabled_border_color(),
            disabled_selected_border_color: ChipDefaults::disabled_selected_border_color(),
            shape_radius: ChipDefaults::SHAPE_RADIUS,
            horizontal_padding: ChipDefaults::HORIZONTAL_PADDING,
            start_padding: None,
            end_padding: None,
            interaction_source: None,
            selectable: false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChipStyle {
    /// Outlined variant: draws a border, no elevation.
    Bordered,
    /// Filled variant: draws elevation, no border.
    Elevated,
}

#[derive(Clone, Copy)]
struct ChipAnim {
    prefix: &'static str,
    id: u64,
    animate_size: bool,
    fade_in_spec: AnimationSpec,
    fade_out_spec: AnimationSpec,
    expand_spec: AnimationSpec,
    shrink_spec: AnimationSpec,
}

/// The label plus its optional leading/trailing adornments.
struct ChipContent {
    label: View,
    leading: Option<View>,
    avatar: Option<View>,
    trailing: Option<View>,
    leading_gap: Dp,
    trailing_gap: Dp,
}

fn chip_icon_slot(view: View, color: Color, gap: Dp, leading: bool) -> View {
    let rtl = locals::text_direction() == locals::TextDirection::Rtl;
    let pad_start = if leading { Dp(0.0) } else { gap };
    let pad_end = if leading { gap } else { Dp(0.0) };
    Box(Modifier::new().padding_values(PaddingValues {
        left: if rtl { pad_end } else { pad_start },
        right: if rtl { pad_start } else { pad_end },
        top: Dp(0.0),
        bottom: Dp(0.0),
    }))
    .child(icon_content_with_color(color, view))
}

fn chip_impl(
    style: ChipStyle,
    selected: bool,
    anim: Option<ChipAnim>,
    on_click: impl Fn() + 'static,
    content: ChipContent,
    config: ChipConfig,
) -> View {
    let ChipContent {
        label,
        leading: leading_icon,
        avatar,
        trailing: trailing_icon,
        leading_gap,
        trailing_gap,
    } = content;
    let has_avatar = avatar.is_some();
    let has_leading = leading_icon.is_some();
    let th = theme();
    let is_enabled = config.enabled;
    let colors = &config.colors;

    let bg = colors.container(is_enabled, selected);
    let label_color = colors.label(is_enabled, selected);
    let leading_color = colors.leading_icon(is_enabled, selected);
    let trailing_color = colors.trailing_icon(is_enabled, selected);

    let shape = config.shape_radius;
    let ch_source: Rc<MutableInteractionSource> = config
        .interaction_source
        .clone()
        .map(Rc::new)
        .unwrap_or_else(|| remember(MutableInteractionSource::new));

    let mut m = Modifier::new()
        .flex_shrink(0.0)
        .min_height(ChipDefaults::HEIGHT)
        .state_colors(StateColors {
            default: Color::TRANSPARENT,
            hovered: Color::TRANSPARENT,
            focused: Color::TRANSPARENT,
            pressed: Color::TRANSPARENT,
            dragged: Color::TRANSPARENT,
            disabled: Color::TRANSPARENT,
        });

    if style == ChipStyle::Elevated
        || config.elevation.default.0 > 0.0
        || config.elevation.dragged.0 > 0.0
    {
        m = m.state_elevation(config.elevation.to_state_elevation());
    }

    m = m
        .padding_values(PaddingValues {
            left: config.start_padding.unwrap_or(config.horizontal_padding),
            right: config.end_padding.unwrap_or(config.horizontal_padding),
            top: Dp(0.0),
            bottom: Dp(0.0),
        })
        .background(bg)
        .clip_rounded(shape)
        .align_items(AlignItems::CENTER)
        .justify_content(JustifyContent::CENTER)
        .then(config.modifier);

    if style == ChipStyle::Bordered {
        let border = match (is_enabled, selected) {
            (true, true) => config.selected_border_color,
            (true, false) => config.border_color,
            (false, true) => config.disabled_selected_border_color,
            (false, false) => config.disabled_border_color,
        };
        let border_width = if selected {
            config.selected_border_width.unwrap_or(config.border_width)
        } else {
            config.border_width
        };
        if border_width.0 > 0.0 && border != Color::TRANSPARENT {
            m = m.border(border_width, border, shape);
        }
    }

    if anim.is_some_and(|animation| animation.animate_size) {
        m = m.animate_content_size(th.motion.fast_spatial);
    }

    m = apply_m3_clickable(m, &ch_source, label_color, is_enabled, on_click);
    m = if config.selectable {
        m.semantics(Semantics {
            role: Role::Checkbox,
            checked: Some(selected),
            enabled: is_enabled,
            ..Default::default()
        })
    } else {
        with_button_semantics(m, is_enabled)
    };

    let lead_slot = if let Some(v) = avatar.as_ref() {
        let rtl = locals::text_direction() == locals::TextDirection::Rtl;
        let pad_end = leading_gap;
        Some(
            Box(Modifier::new()
                .padding_values(PaddingValues {
                    left: if rtl { pad_end } else { Dp::ZERO },
                    right: if rtl { Dp::ZERO } else { pad_end },
                    top: Dp::ZERO,
                    bottom: Dp::ZERO,
                })
                .alpha(if is_enabled { 1.0 } else { 0.38 }))
            .child(
                Box(Modifier::new()
                    .size(Dp(24.0), Dp(24.0))
                    .clip_rounded(Dp(12.0))
                    .content_alignment(Alignment::Center))
                .child(v.clone()),
            ),
        )
    } else {
        leading_icon
            .as_ref()
            .map(|v| chip_icon_slot(v.clone(), leading_color, leading_gap, true))
    };
    let trail_slot = trailing_icon
        .as_ref()
        .map(|v| chip_icon_slot(v.clone(), trailing_color, trailing_gap, false));
    let (lead, trail) = match anim {
        Some(anim) => {
            let lead_retained =
                remember_with_key(format!("{}-lead-{}", anim.prefix, anim.id), || {
                    RefCell::new(None::<View>)
                });
            if let Some(slot) = &lead_slot {
                *lead_retained.borrow_mut() = Some(slot.clone());
            }
            let lead_content = lead_slot
                .clone()
                .or_else(|| lead_retained.borrow().clone())
                .unwrap_or_else(|| Box(Modifier::new()));
            let lead = AnimatedVisibility(
                has_avatar || has_leading,
                lead_content,
                AnimatedVisibilityConfig {
                    key: format!("{}-lead-{id}", anim.prefix, id = anim.id),
                    spec: anim.expand_spec,
                    enter: EnterTransition::ExpandHorizontally {
                        clip: true,
                        expand_from: 0.0,
                        spec: Some(anim.expand_spec),
                    } + fadeIn(anim.fade_in_spec),
                    exit: ExitTransition::ShrinkHorizontally {
                        clip: true,
                        shrink_towards: 0.0,
                        spec: Some(anim.shrink_spec),
                    } + fadeOut(anim.fade_out_spec),
                },
            );
            let trail_retained =
                remember_with_key(format!("{}-trail-{}", anim.prefix, anim.id), || {
                    RefCell::new(None::<View>)
                });
            if let Some(slot) = &trail_slot {
                *trail_retained.borrow_mut() = Some(slot.clone());
            }
            let trail_content = trail_slot
                .clone()
                .or_else(|| trail_retained.borrow().clone())
                .unwrap_or_else(|| Box(Modifier::new()));
            let trail = AnimatedVisibility(
                trailing_icon.is_some(),
                trail_content,
                AnimatedVisibilityConfig {
                    key: format!("{}-trail-{id}", anim.prefix, id = anim.id),
                    spec: anim.expand_spec,
                    enter: EnterTransition::ExpandHorizontally {
                        clip: true,
                        expand_from: 1.0,
                        spec: Some(anim.expand_spec),
                    } + fadeIn(anim.fade_in_spec),
                    exit: ExitTransition::ShrinkHorizontally {
                        clip: true,
                        shrink_towards: 1.0,
                        spec: Some(anim.shrink_spec),
                    } + fadeOut(anim.fade_out_spec),
                },
            );
            (lead, trail)
        }
        None => (
            lead_slot.unwrap_or_else(|| Box(Modifier::new())),
            trail_slot.unwrap_or_else(|| Box(Modifier::new())),
        ),
    };
    let row = Row(Modifier::new().align_items(AlignItems::CENTER));
    super::util::min_interactive_wrap(Box(m).child(row.child((
        lead,
        icon_content_with_color(label_color, label),
        trail,
    ))))
}

fn apply_assist_chip_defaults(colors: &mut ChipColors) {
    if colors.label_color == ChipDefaults::label_color() {
        colors.label_color = theme().on_surface;
    }
    if colors.trailing_icon_color == ChipDefaults::trailing_icon_color() {
        colors.trailing_icon_color = theme().primary;
    }
}

/// M3 Assist Chip - a chip for triggering actions.
pub fn AssistChip(
    on_click: impl Fn() + 'static,
    label: View,
    leading_icon: Option<View>,
    trailing_icon: Option<View>,
    mut config: ChipConfig,
) -> View {
    apply_assist_chip_defaults(&mut config.colors);
    chip_impl(
        ChipStyle::Bordered,
        false,
        None,
        on_click,
        ChipContent {
            label,
            avatar: None,
            leading: leading_icon,
            trailing: trailing_icon,
            leading_gap: Dp(8.0),
            trailing_gap: Dp(8.0),
        },
        config,
    )
}

/// M3 Elevated Assist Chip - like [`AssistChip`] but with elevated container.
fn apply_elevated_chip_defaults(config: &mut ChipConfig) {
    if config.colors.container_color == ChipDefaults::container_color() {
        config.colors.container_color = ChipDefaults::elevated_container_color();
    }
    if config.colors.selected_container_color == ChipDefaults::selected_container_color() {
        config.colors.selected_container_color = ChipDefaults::elevated_selected_container_color();
    }
    if config.colors.disabled_container_color == ChipDefaults::disabled_container_color() {
        config.colors.disabled_container_color = ChipDefaults::disabled_elevated_container_color();
    }
    if config.elevation != ChipElevation::default() {
        return;
    }
    config.elevation = ChipElevation {
        default: ChipDefaults::elevated_elevation_default(),
        hovered: ChipDefaults::elevated_elevation_hovered(),
        focused: ChipDefaults::elevated_elevation_focused(),
        pressed: ChipDefaults::elevated_elevation_pressed(),
        dragged: ChipDefaults::elevated_elevation_dragged(),
        disabled: ChipDefaults::elevated_elevation_disabled(),
    };
}

pub fn ElevatedAssistChip(
    on_click: impl Fn() + 'static,
    label: View,
    leading_icon: Option<View>,
    trailing_icon: Option<View>,
    mut config: ChipConfig,
) -> View {
    apply_assist_chip_defaults(&mut config.colors);
    apply_elevated_chip_defaults(&mut config);
    chip_impl(
        ChipStyle::Elevated,
        false,
        None,
        on_click,
        ChipContent {
            label,
            avatar: None,
            leading: leading_icon,
            trailing: trailing_icon,
            leading_gap: Dp(8.0),
            trailing_gap: Dp(8.0),
        },
        config,
    )
}

pub fn FilterChip(
    selected: bool,
    on_click: impl Fn() + 'static,
    label: View,
    leading_icon: Option<View>,
    trailing_icon: Option<View>,
    mut config: ChipConfig,
) -> View {
    config.selectable = true;
    let id = remember(|| FILTERCHIP_COUNTER.fetch_add(1, Ordering::Relaxed));
    chip_impl(
        ChipStyle::Bordered,
        selected,
        Some(ChipAnim {
            prefix: "fc",
            id: *id,
            animate_size: true,
            fade_in_spec: theme().motion.default_effects,
            fade_out_spec: theme().motion.default_effects,
            expand_spec: theme().motion.fast_spatial,
            shrink_spec: theme().motion.fast_spatial,
        }),
        on_click,
        ChipContent {
            label,
            avatar: None,
            leading: leading_icon,
            trailing: trailing_icon,
            leading_gap: Dp(8.0),
            trailing_gap: Dp(8.0),
        },
        config,
    )
}

/// M3 Elevated Filter Chip - like [`FilterChip`] but with elevation and filled container.
pub fn ElevatedFilterChip(
    selected: bool,
    on_click: impl Fn() + 'static,
    label: View,
    leading_icon: Option<View>,
    trailing_icon: Option<View>,
    mut config: ChipConfig,
) -> View {
    apply_elevated_chip_defaults(&mut config);
    config.selectable = true;
    let id = remember(|| FILTERCHIP_COUNTER.fetch_add(1, Ordering::Relaxed));
    chip_impl(
        ChipStyle::Elevated,
        selected,
        Some(ChipAnim {
            prefix: "efc",
            id: *id,
            animate_size: true,
            fade_in_spec: theme().motion.default_effects,
            fade_out_spec: theme().motion.default_effects,
            expand_spec: theme().motion.fast_spatial,
            shrink_spec: theme().motion.fast_spatial,
        }),
        on_click,
        ChipContent {
            label,
            avatar: None,
            leading: leading_icon,
            trailing: trailing_icon,
            leading_gap: Dp(8.0),
            trailing_gap: Dp(8.0),
        },
        config,
    )
}

pub fn SuggestionChip(
    on_click: impl Fn() + 'static,
    label: View,
    icon: Option<View>,
    config: ChipConfig,
) -> View {
    chip_impl(
        ChipStyle::Bordered,
        false,
        None,
        on_click,
        ChipContent {
            label,
            avatar: None,
            leading: icon,
            trailing: None,
            leading_gap: Dp(8.0),
            trailing_gap: Dp(8.0),
        },
        config,
    )
}

/// M3 Elevated Suggestion Chip - like [`SuggestionChip`] but with elevation and filled bg.
pub fn ElevatedSuggestionChip(
    on_click: impl Fn() + 'static,
    label: View,
    icon: Option<View>,
    mut config: ChipConfig,
) -> View {
    apply_elevated_chip_defaults(&mut config);
    chip_impl(
        ChipStyle::Elevated,
        false,
        None,
        on_click,
        ChipContent {
            label,
            avatar: None,
            leading: icon,
            trailing: None,
            leading_gap: Dp(8.0),
            trailing_gap: Dp(8.0),
        },
        config,
    )
}

pub fn InputChip(
    selected: bool,
    on_click: impl Fn() + 'static,
    label: View,
    leading_icon: Option<View>,
    avatar: Option<View>,
    trailing_icon: Option<View>,
    mut config: ChipConfig,
) -> View {
    config.selectable = true;
    if config.colors.leading_icon_color == ChipDefaults::leading_icon_color() {
        config.colors.leading_icon_color = theme().on_surface_variant;
    }
    if config.colors.selected_leading_icon_color == ChipDefaults::selected_leading_icon_color() {
        config.colors.selected_leading_icon_color = theme().primary;
    }
    config
        .start_padding
        .get_or_insert(if avatar.is_some() || leading_icon.is_none() {
            Dp(4.0)
        } else {
            Dp(8.0)
        });
    config
        .end_padding
        .get_or_insert(if trailing_icon.is_some() {
            Dp(8.0)
        } else {
            Dp(4.0)
        });
    let id = remember(|| FILTERCHIP_COUNTER.fetch_add(1, Ordering::Relaxed));
    chip_impl(
        ChipStyle::Bordered,
        selected,
        Some(ChipAnim {
            prefix: "ic",
            id: *id,
            animate_size: false,
            fade_in_spec: theme().motion.slow_effects,
            fade_out_spec: theme().motion.fast_effects,
            expand_spec: theme().motion.fast_spatial,
            shrink_spec: theme().motion.default_effects,
        }),
        on_click,
        ChipContent {
            label,
            avatar,
            leading: leading_icon,
            trailing: trailing_icon,
            leading_gap: Dp(4.0),
            trailing_gap: Dp(4.0),
        },
        config,
    )
}

/// Shared layout for the M3 chip group composables: a full-width wrapping
/// `FlowRow` whose chips keep their intrinsic width (via `flex_shrink(0)`)
/// instead of shrinking under constrained/centered parents.
pub fn chip_group_flow(modifier: Modifier, children: impl repose_ui::IntoChildren) -> View {
    FlowRow(
        Modifier::new()
            .fill_max_width()
            .gap(Dp(8.0))
            .align_items(AlignItems::CENTER)
            .then(modifier),
        FlowRowConfig::default(),
    )
    .child(children)
}

/// M3 Filter Chip Group.
pub fn FilterChipGroup(modifier: Modifier, children: impl repose_ui::IntoChildren) -> View {
    chip_group_flow(modifier, children)
}

/// M3 Elevated Filter Chip Group.
pub fn ElevatedFilterChipGroup(modifier: Modifier, children: impl repose_ui::IntoChildren) -> View {
    chip_group_flow(modifier, children)
}

/// M3 Assist Chip Group.
pub fn AssistChipGroup(modifier: Modifier, children: impl repose_ui::IntoChildren) -> View {
    chip_group_flow(modifier, children)
}

/// M3 Elevated Assist Chip Group.
/// [`ElevatedAssistChip`]s.
pub fn ElevatedAssistChipGroup(modifier: Modifier, children: impl repose_ui::IntoChildren) -> View {
    chip_group_flow(modifier, children)
}

/// M3 Suggestion Chip Group.
pub fn SuggestionChipGroup(modifier: Modifier, children: impl repose_ui::IntoChildren) -> View {
    chip_group_flow(modifier, children)
}

/// M3 Elevated Suggestion Chip Group.
pub fn ElevatedSuggestionChipGroup(
    modifier: Modifier,
    children: impl repose_ui::IntoChildren,
) -> View {
    chip_group_flow(modifier, children)
}

/// M3 Input Chip Group.
pub fn InputChipGroup(modifier: Modifier, children: impl repose_ui::IntoChildren) -> View {
    chip_group_flow(modifier, children)
}
