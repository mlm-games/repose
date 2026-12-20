#![allow(non_snake_case)]

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{Icon, Symbol};

use repose_core::*;
use repose_ui::anim::animate_f32;
use repose_ui::anim_ext::{
    AnimatedVisibility, AnimatedVisibilityConfig, EnterTransition, ExitTransition, fadeIn,
};
use repose_ui::{Box, Row, Text, TextStyle, ViewExt, ZStack, tint_content};

use super::util::apply_m3_clickable;
use super::*;

/// Configuration for a single segment in [`SegmentedButton`].
#[derive(Clone)]
pub struct SegmentConfig {
    pub label: String,
    pub icon: Option<View>,
    pub on_click: Rc<dyn Fn()>,
    pub enabled: bool,
    pub interaction_source: Option<MutableInteractionSource>,
}

impl Default for SegmentConfig {
    fn default() -> Self {
        Self {
            label: String::new(),
            icon: None,
            on_click: Rc::new(|| {}),
            enabled: true,
            interaction_source: None,
        }
    }
}

/// Configuration for [`SegmentedButton`].
#[derive(Clone, Debug)]
pub struct SegmentedButtonConfig {
    pub modifier: Modifier,
    pub border_color: Color,
    pub selected_container_color: Color,
    pub disabled_active_container_color: Color,
    pub selected_content_color: Color,
    pub unselected_content_color: Color,
    pub state_colors: StateColors,
    pub height: Dp,
    pub shape_radius: Dp,
    pub content_padding: PaddingValues,
    /// Any number of segments can be selected (Compose
    /// `MultiChoiceSegmentedButtonRow`); otherwise it is a single choice group.
    pub multi_select: bool,
}

impl Default for SegmentedButtonConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            border_color: SegmentedButtonDefaults::border_color(),
            selected_container_color: SegmentedButtonDefaults::selected_container_color(),
            disabled_active_container_color: theme().on_surface.with_alpha_f32(0.12),
            selected_content_color: SegmentedButtonDefaults::selected_content_color(),
            unselected_content_color: SegmentedButtonDefaults::unselected_content_color(),
            state_colors: SegmentedButtonDefaults::state_colors_default(),
            height: SegmentedButtonDefaults::HEIGHT,
            shape_radius: SegmentedButtonDefaults::SHAPE_RADIUS,
            content_padding: SegmentedButtonDefaults::CONTENT_PADDING,
            multi_select: false,
        }
    }
}

static SEGBUTTON_COUNTER: AtomicU64 = AtomicU64::new(0);

/// M3 Segmented Button - a row of toggle segments. `selected` contains the
/// indices of selected segments (single-select: pass a single-element set).
/// Each segment is shaped independently: first has rounded left corners,
/// last has rounded right corners, middle segments are rectangular.
pub fn SegmentedButton(
    selected: &[usize],
    segments: Vec<SegmentConfig>,
    config: SegmentedButtonConfig,
) -> View {
    let th = theme();
    let count = segments.len();
    let _id = remember(|| SEGBUTTON_COUNTER.fetch_add(1, Ordering::Relaxed));
    let shape_r = config.shape_radius;
    let multi_select = config.multi_select;
    let segment_enabled: Vec<bool> = segments.iter().map(|s| s.enabled).collect();

    // corner order: [TL, TR, BR, BL]; mirrored in RTL so the rounded ends
    // stay on the group's outer edges (Compose shapes start/end, not left/right).
    let rtl = repose_core::locals::text_direction() == repose_core::locals::TextDirection::Rtl;
    let segment_radii = |i: usize| -> [Dp; 4] {
        if count == 1 {
            [shape_r, shape_r, shape_r, shape_r]
        } else if i == 0 {
            if rtl {
                [Dp::ZERO, shape_r, shape_r, Dp::ZERO]
            } else {
                [shape_r, Dp::ZERO, Dp::ZERO, shape_r]
            }
        } else if i == count - 1 {
            if rtl {
                [shape_r, Dp::ZERO, Dp::ZERO, shape_r]
            } else {
                [Dp::ZERO, shape_r, shape_r, Dp::ZERO]
            }
        } else {
            [Dp::ZERO, Dp::ZERO, Dp::ZERO, Dp::ZERO]
        }
    };

    // Each segment draws its own outline, so a disabled segment no longer
    // inherits the group's full-strength border.
    super::util::min_interactive_wrap(
        Row(Modifier::new().height(config.height).then(config.modifier)).child(
            segments
                .into_iter()
                .enumerate()
                .map(|(i, seg)| {
                    let is_selected = selected.contains(&i);
                    let is_enabled = seg.enabled;

                    let bg = if is_selected {
                        if is_enabled {
                            config.selected_container_color
                        } else {
                            config.disabled_active_container_color
                        }
                    } else {
                        Color::TRANSPARENT
                    };
                    let fg = if !is_enabled {
                        th.on_surface.with_alpha_f32(0.38)
                    } else if is_selected {
                        config.selected_content_color
                    } else {
                        config.unselected_content_color
                    };

                    let cb = seg.on_click.clone();
                    let radii = segment_radii(i);
                    let seg_source: Rc<MutableInteractionSource> = seg
                        .interaction_source
                        .clone()
                        .map(Rc::new)
                        .unwrap_or_else(|| remember(MutableInteractionSource::new));

                    let state_colors = config.state_colors;
                    let border_color = if !is_enabled {
                        th.outline.with_alpha_f32(0.12)
                    } else if is_selected {
                        config.selected_content_color
                    } else {
                        config.border_color
                    };
                    let content_modifier = Modifier::new()
                        .weight(1.0)
                        .min_width(Dp(58.0))
                        .fill_max_height()
                        // Keep the interacted segment's outline above its
                        // neighbours' shared edges; a checked one sits above
                        // them all (Compose `interactionCount + CheckedZIndexFactor`).
                        .z_index(
                            if seg_source.source().collect_is_pressed() {
                                1.0
                            } else {
                                0.0
                            } + if is_selected { 5.0 } else { 0.0 },
                        )
                        .clip_rounded_radii(radii)
                        .border_radii(Dp(1.0), border_color, radii)
                        .background(bg)
                        .state_colors(state_colors)
                        .align_items(AlignItems::CENTER)
                        .justify_content(JustifyContent::CENTER)
                        .padding_values(config.content_padding);

                    // Compose overlaps neighbouring segments by exactly the
                    // border width (`spacedBy(-space)`), so the shared edge is
                    // one stroke, not two.
                    let mut content_modifier = content_modifier;
                    if i > 0 {
                        if rtl {
                            content_modifier.margin_right = Some(Dp(-1.0));
                        } else {
                            content_modifier.margin_left = Some(Dp(-1.0));
                        }
                    }

                    let content_modifier = apply_m3_clickable(
                        content_modifier,
                        &seg_source,
                        fg,
                        is_enabled,
                        move || cb(),
                    )
                    .semantics(Semantics {
                        role: if multi_select {
                            Role::Checkbox
                        } else {
                            Role::RadioButton
                        },
                        label: Some(seg.label.clone()),
                        selected: Some(is_selected),
                        checked: multi_select.then_some(is_selected),
                        enabled: is_enabled,
                        ..Default::default()
                    });

                    let check_view = Box(Modifier::new()
                        .size(Dp(18.0), Dp(18.0))
                        .content_alignment(Alignment::Center))
                    .child(
                        Icon(Symbol::new("check", '\u{E5CA}'))
                            .size(Sp(18.0))
                            .color(fg),
                    );
                    let (icon_view, label_offset_dp) = match seg.icon.clone() {
                        Some(custom) => {
                            let fade_in = animate_f32(
                                format!("segx:{_id}:{i}:in"),
                                if is_selected { 1.0 } else { 0.0 },
                                th.motion.default_effects,
                            );
                            let fade_out = animate_f32(
                                format!("segx:{_id}:{i}:out"),
                                if is_selected { 0.0 } else { 1.0 },
                                th.motion.default_effects,
                            );
                            (
                                ZStack(Modifier::new()).child((
                                    Box(Modifier::new().alpha(fade_out).hit_passthrough())
                                        .child(tint_content(custom, fg)),
                                    Box(Modifier::new().alpha(fade_in)).child(check_view),
                                )),
                                0.0,
                            )
                        }
                        None => {
                            let progress = animate_f32(
                                format!("segoff:{_id}:{i}"),
                                if is_selected { 1.0 } else { 0.0 },
                                th.motion.fast_spatial,
                            );
                            let av = AnimatedVisibility(
                                is_selected,
                                check_view,
                                AnimatedVisibilityConfig {
                                    key: format!("segv:{_id}:{i}"),
                                    enter: fadeIn(th.motion.default_effects)
                                        + EnterTransition::ScaleIn {
                                            initial: 0.0,
                                            origin_x: 0.0,
                                            origin_y: 1.0,
                                            spec: Some(th.motion.fast_spatial),
                                        },
                                    exit: ExitTransition::None,
                                    ..Default::default()
                                },
                            );
                            (
                                Box(Modifier::new()
                                    .width(Dp(18.0))
                                    .content_alignment(Alignment::Center))
                                .child(av),
                                -13.0 * (1.0 - progress),
                            )
                        }
                    };
                    let label_offset_px = {
                        let v = Dp(label_offset_dp.abs()).to_px().0 * label_offset_dp.signum();
                        if rtl { -v } else { v }
                    };
                    Row(Modifier::new().flex_grow(1.0).fill_max_height()).child((
                        Row(content_modifier).child((
                            icon_view,
                            Box(Modifier::new().width(Dp(8.0))),
                            Box(Modifier::new().translate(label_offset_px, 0.0)).child(
                                Text(seg.label)
                                    .color(fg)
                                    .size(th.typography.label_large)
                                    .single_line(),
                            ),
                        )),
                        if i < count - 1 {
                            Box(Modifier::new().width(Dp(1.0)).fill_max_height().background(
                                if is_enabled && segment_enabled.get(i + 1).copied().unwrap_or(true)
                                {
                                    config.border_color
                                } else {
                                    th.outline.with_alpha_f32(0.12)
                                },
                            ))
                        } else {
                            Box(Modifier::new())
                        },
                    ))
                })
                .collect::<Vec<_>>(),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use repose_ui_test::UiTest;

    #[test]
    fn the_checked_segment_is_lifted_above_its_neighbours() {
        let ui = UiTest::new((300, 80), move || {
            SegmentedButton(
                &[0],
                vec![
                    SegmentConfig {
                        label: "A".into(),
                        ..Default::default()
                    },
                    SegmentConfig {
                        label: "B".into(),
                        ..Default::default()
                    },
                ],
                SegmentedButtonConfig::default(),
            )
        });
        ui.advance_frames(2);
        let frame = ui.frame();
        let z_index = |label: &str| {
            let id = frame
                .semantics_nodes
                .iter()
                .find(|node| node.label.as_deref() == Some(label))
                .unwrap_or_else(|| panic!("{label} semantics"))
                .id;
            frame
                .hit_regions
                .iter()
                .find(|hit| hit.id == id)
                .unwrap_or_else(|| panic!("{label} hit"))
                .z_index
        };
        assert!(
            z_index("A") > z_index("B"),
            "the checked segment is lifted: A {} B {}",
            z_index("A"),
            z_index("B")
        );
    }
}
