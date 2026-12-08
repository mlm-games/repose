#![allow(non_snake_case)]

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use repose_core::*;
use repose_ui::{
    Box, TextStyle, ViewExt,
    anim::{animate_color, animate_color_directional, animate_f32, animate_f32_snapping},
};

use super::util::{apply_enabled_click, apply_m3_clickable_ex};

use super::*;

/// Configuration for [`Checkbox`].
#[derive(Clone, Debug)]
pub struct CheckboxConfig {
    pub modifier: Modifier,
    /// When false, the checkbox renders disabled colors and does not respond to clicks.
    pub enabled: bool,
    pub checked_color: Color,
    pub unchecked_color: Color,
    pub checkmark_color: Color,
    /// Border color when checked. Default: same as `checked_color`.
    pub checked_border_color: Color,
    /// Border color when unchecked. Default: same as `unchecked_color`.
    pub unchecked_border_color: Color,
    pub disabled_checked_box_color: Color,
    pub disabled_unchecked_box_color: Color,
    pub disabled_indeterminate_box_color: Color,
    pub disabled_checkmark_color: Color,
    pub disabled_checked_border_color: Color,
    pub disabled_unchecked_border_color: Color,
    pub disabled_indeterminate_border_color: Color,
    pub state_colors: StateColors,
    pub interaction_source: Option<MutableInteractionSource>,
}

impl Default for CheckboxConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            enabled: true,
            checked_color: CheckboxDefaults::checked_color(),
            unchecked_color: CheckboxDefaults::unchecked_color(),
            checkmark_color: CheckboxDefaults::checkmark_color(),
            checked_border_color: CheckboxDefaults::checked_color(),
            unchecked_border_color: CheckboxDefaults::unchecked_color(),
            disabled_checked_box_color: CheckboxDefaults::disabled_checked_box_color(),
            disabled_unchecked_box_color: Color::TRANSPARENT,
            disabled_indeterminate_box_color: CheckboxDefaults::disabled_checked_box_color(),
            disabled_checkmark_color: CheckboxDefaults::disabled_checkmark_color(),
            disabled_checked_border_color: CheckboxDefaults::disabled_checked_box_color(),
            disabled_unchecked_border_color: CheckboxDefaults::disabled_unchecked_border_color(),
            disabled_indeterminate_border_color: CheckboxDefaults::disabled_checked_box_color(),
            state_colors: CheckboxDefaults::state_colors_default(),
            interaction_source: None,
        }
    }
}

/// M3 Checkbox.
/// Renders a 40dp touch-target with an 18dp check box inside.
/// Fill, border, and check mark animate with 100ms FastOutSlowIn.
static CHECKBOX_COUNTER: AtomicU64 = AtomicU64::new(0);
pub fn Checkbox(checked: bool, on_change: impl Fn(bool) + 'static, config: CheckboxConfig) -> View {
    checkbox(checked, Some(Rc::new(on_change)), config)
}

/// A checkbox visual for rows that handle the toggle interaction themselves.
pub fn CheckboxIndicator(checked: bool, config: CheckboxConfig) -> View {
    checkbox(checked, None, config)
}

fn check_segment(
    a: (f32, f32),
    b: (f32, f32),
    extend_a: bool,
    extend_b: bool,
    color: Color,
) -> View {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len = dx.hypot(dy).max(0.001);
    let (ux, uy) = (dx / len, dy / len);
    let half = 1.0;
    let ea = if extend_a { half } else { 0.0 };
    let eb = if extend_b { half } else { 0.0 };
    let a2 = (a.0 - ux * ea, a.1 - uy * ea);
    let b2 = (b.0 + ux * eb, b.1 + uy * eb);
    let (nx, ny) = (-uy * half, ux * half);
    let path = ShapePath::new()
        .move_to(Dp(a2.0 + nx), Dp(a2.1 + ny))
        .line_to(Dp(b2.0 + nx), Dp(b2.1 + ny))
        .line_to(Dp(b2.0 - nx), Dp(b2.1 - ny))
        .line_to(Dp(a2.0 - nx), Dp(a2.1 - ny))
        .close();
    Box(Modifier::new()
        .size(Dp(18.0), Dp(18.0))
        .background_shape_color(color, Shape::path(path)))
}

fn checkbox_check(fraction: f32, gravitation: f32, color: Color) -> View {
    let size = 18.0f32;
    let g = gravitation.clamp(0.0, 1.0);
    let p0 = (size * 0.2, size * 0.5);
    let p1 = (
        size * (0.4 + (0.5 - 0.4) * g),
        size * (0.7 + (0.5 - 0.7) * g),
    );
    let p2 = (size * 0.8, size * (0.3 + (0.5 - 0.3) * g));
    let l1 = ((p1.0 - p0.0).powi(2) + (p1.1 - p0.1).powi(2)).sqrt();
    let l2 = ((p2.0 - p1.0).powi(2) + (p2.1 - p1.1).powi(2)).sqrt();
    let total = (l1 + l2).max(0.001);
    let drawn = fraction.clamp(0.0, 1.0) * total;
    let mut children: Vec<View> = Vec::new();
    if drawn > 0.001 {
        let d1 = drawn.min(l1);
        let t1 = d1 / l1;
        let mid = (p0.0 + (p1.0 - p0.0) * t1, p0.1 + (p1.1 - p0.1) * t1);
        children.push(check_segment(p0, mid, true, drawn >= l1, color));
        if drawn > l1 {
            let t2 = ((drawn - l1) / l2).clamp(0.0, 1.0);
            let end = (p1.0 + (p2.0 - p1.0) * t2, p1.1 + (p2.1 - p1.1) * t2);
            children.push(check_segment(p1, end, false, true, color));
        }
    }
    Box(Modifier::new().size(Dp(size), Dp(size))).with_children(children)
}

fn checkbox(checked: bool, on_change: Option<Rc<dyn Fn(bool)>>, config: CheckboxConfig) -> View {
    let th = theme();
    let sz = CheckboxDefaults::BOX_SIZE;

    let id = remember(|| CHECKBOX_COUNTER.fetch_add(1, Ordering::Relaxed));
    let spec = th.motion.color_fast;

    let is_enabled = config.enabled;

    let interaction: Rc<MutableInteractionSource> = config
        .interaction_source
        .clone()
        .map(Rc::new)
        .unwrap_or_else(|| remember(MutableInteractionSource::new));
    let hover_active = is_enabled
        && on_change.is_some()
        && (interaction.source().collect_is_hovered()
            || interaction.source().collect_is_focused()
            || interaction.source().collect_is_pressed());

    let fill = animate_color_directional(
        format!("cb_fill_{}", id),
        if !is_enabled {
            if checked {
                config.disabled_checked_box_color
            } else {
                config.disabled_unchecked_box_color
            }
        } else if checked {
            config.checked_color
        } else {
            Color::TRANSPARENT
        },
        checked,
        th.motion.color,
        th.motion.color_fast,
    );
    let bd_w = animate_f32(
        format!("cb_bw_{}", id),
        if !is_enabled && checked {
            0.0
        } else if !is_enabled {
            CheckboxDefaults::STROKE_WIDTH.0
        } else if checked {
            0.0
        } else {
            CheckboxDefaults::STROKE_WIDTH.0
        },
        spec,
    );
    let bd = animate_color_directional(
        format!("cb_bd_{}", id),
        if !is_enabled {
            if checked {
                config.disabled_checked_border_color
            } else {
                config.disabled_unchecked_border_color
            }
        } else if checked {
            Color::TRANSPARENT
        } else if hover_active {
            th.on_surface
        } else {
            config.unchecked_border_color
        },
        checked,
        th.motion.color,
        th.motion.color_fast,
    );
    let check_fraction = animate_f32_snapping(
        format!("cb_ca_{}", id),
        if checked { 1.0 } else { 0.0 },
        !checked,
        th.motion.default_spatial,
    );
    let check_col = animate_color_directional(
        format!("cb_cc_{}", id),
        if !is_enabled {
            config.disabled_checkmark_color
        } else {
            config.checkmark_color
        },
        checked,
        th.motion.color,
        th.motion.color_fast,
    );

    let target_size = if on_change.is_some() {
        CheckboxDefaults::TOUCH_TARGET_SIZE
    } else {
        sz
    };
    let mut m = Modifier::new()
        .size(target_size, target_size)
        .content_alignment(Alignment::Center);

    if let Some(on_change) = on_change {
        let ripple_color = if checked {
            config.checked_color
        } else {
            th.on_surface
        };
        m = apply_m3_clickable_ex(
            m.background(Color::TRANSPARENT)
                .state_colors(config.state_colors),
            &interaction,
            ripple_color,
            is_enabled,
            move || on_change(!checked),
            false,
            Some(Dp(20.0)),
        )
        .semantics(Semantics {
            role: Role::Checkbox,
            enabled: is_enabled,
            checked: Some(checked),
            ..Default::default()
        });
    }
    Box(m.then(config.modifier)).child(
        Box(Modifier::new()
            .size(sz, sz)
            .background(fill)
            .border(Dp(bd_w), bd, CheckboxDefaults::CORNER_RADIUS)
            .clip_rounded(CheckboxDefaults::CORNER_RADIUS)
            .align_items(AlignItems::CENTER)
            .justify_content(JustifyContent::CENTER))
        .child(checkbox_check(check_fraction, 0.0, check_col)),
    )
}

/// Three-state value for [`TriStateCheckbox`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TriState {
    Checked,
    Unchecked,
    Indeterminate,
}

/// M3 Tri-State Checkbox - cycles through Checked -> Indeterminate -> Unchecked.
/// Indeterminate shows a dash instead of a checkmark.
pub fn TriStateCheckbox(
    state: TriState,
    on_change: impl Fn(TriState) + 'static,
    config: CheckboxConfig,
) -> View {
    let th = theme();
    let sz = CheckboxDefaults::BOX_SIZE;

    let id = remember(|| CHECKBOX_COUNTER.fetch_add(1, Ordering::Relaxed));
    let spec = th.motion.color_fast;

    let is_checked = state == TriState::Checked;
    let is_indeterminate = state == TriState::Indeterminate;
    let has_fill = is_checked || is_indeterminate;
    let is_enabled = config.enabled;

    let tc_source: Rc<MutableInteractionSource> = config
        .interaction_source
        .clone()
        .map(Rc::new)
        .unwrap_or_else(|| remember(MutableInteractionSource::new));
    let hover_active = is_enabled
        && (tc_source.source().collect_is_hovered()
            || tc_source.source().collect_is_focused()
            || tc_source.source().collect_is_pressed());

    let fill = animate_color_directional(
        format!("tc_fill_{}", id),
        if !is_enabled {
            if has_fill {
                config.disabled_indeterminate_box_color
            } else {
                config.disabled_unchecked_box_color
            }
        } else if has_fill {
            config.checked_color
        } else {
            Color::TRANSPARENT
        },
        has_fill,
        th.motion.color,
        th.motion.color_fast,
    );
    let bd_w = animate_f32(
        format!("tc_bw_{}", id),
        if !is_enabled {
            if has_fill {
                0.0
            } else {
                CheckboxDefaults::STROKE_WIDTH.0
            }
        } else if has_fill {
            0.0
        } else {
            CheckboxDefaults::STROKE_WIDTH.0
        },
        spec,
    );
    let bd = animate_color_directional(
        format!("tc_bd_{}", id),
        if !is_enabled {
            if has_fill {
                config.disabled_indeterminate_border_color
            } else {
                config.disabled_unchecked_border_color
            }
        } else if has_fill {
            Color::TRANSPARENT
        } else if hover_active {
            th.on_surface
        } else {
            config.unchecked_border_color
        },
        has_fill,
        th.motion.color,
        th.motion.color_fast,
    );
    let check_fraction = animate_f32_snapping(
        format!("tc_sa_{}", id),
        if has_fill { 1.0 } else { 0.0 },
        !has_fill,
        th.motion.default_spatial,
    );
    let gravitation = animate_f32(
        format!("tc_gv_{}", id),
        if is_indeterminate { 1.0 } else { 0.0 },
        th.motion.default_spatial,
    );
    let symbol_col = if !is_enabled {
        config.disabled_checkmark_color
    } else {
        config.checkmark_color
    };

    // Compose parity: state-layer color = indicator (checked container / on_surface).
    let ripple_col = if has_fill {
        config.checked_color
    } else {
        th.on_surface
    };

    let mut m = Modifier::new()
        .width(CheckboxDefaults::TOUCH_TARGET_SIZE)
        .height(CheckboxDefaults::TOUCH_TARGET_SIZE)
        .padding(Dp(0.0))
        .background(Color::TRANSPARENT)
        .state_colors(config.state_colors)
        .align_items(AlignItems::CENTER)
        .justify_content(JustifyContent::CENTER);

    m = apply_m3_clickable_ex(
        m,
        &tc_source,
        ripple_col,
        is_enabled,
        move || {
            on_change(match state {
                TriState::Checked => TriState::Unchecked,
                TriState::Indeterminate => TriState::Checked,
                TriState::Unchecked => TriState::Checked,
            })
        },
        false, // unbounded
        Some(Dp(20.0)),
    );
    m = m.semantics(Semantics {
        role: Role::Checkbox,
        enabled: is_enabled,
        checked: if is_indeterminate {
            None
        } else {
            Some(is_checked)
        },
        ..Default::default()
    });
    Box(m.then(config.modifier)).child(
        Box(Modifier::new()
            .size(sz, sz)
            .background(fill)
            .border(Dp(bd_w), bd, CheckboxDefaults::CORNER_RADIUS)
            .clip_rounded(CheckboxDefaults::CORNER_RADIUS)
            .align_items(AlignItems::CENTER)
            .justify_content(JustifyContent::CENTER))
        .child(checkbox_check(check_fraction, gravitation, symbol_col)),
    )
}

/// Configuration for [`RadioButton`].
#[derive(Clone, Debug)]
pub struct RadioButtonConfig {
    pub modifier: Modifier,
    /// When false, renders disabled colors and does not respond to clicks.
    pub enabled: bool,
    pub selected_color: Color,
    pub unselected_color: Color,
    pub disabled_selected_color: Color,
    pub disabled_unselected_color: Color,
    pub state_colors: StateColors,
    pub interaction_source: Option<MutableInteractionSource>,
}

impl Default for RadioButtonConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            enabled: true,
            selected_color: RadioButtonDefaults::selected_color(),
            unselected_color: RadioButtonDefaults::unselected_color(),
            disabled_selected_color: RadioButtonDefaults::disabled_selected_color(),
            disabled_unselected_color: RadioButtonDefaults::disabled_unselected_color(),
            state_colors: RadioButtonDefaults::state_colors_default(),
            interaction_source: None,
        }
    }
}

/// M3 RadioButton.
/// Renders a 40dp touch-target with a 20dp outer circle + inner dot.
/// Ring color animates with 100ms FastOutSlowIn. Dot size animates with spring.
static RADIO_COUNTER: AtomicU64 = AtomicU64::new(0);
pub fn RadioButton(
    selected: bool,
    on_select: impl Fn() + 'static,
    config: RadioButtonConfig,
) -> View {
    let th = theme();
    let d = RadioButtonDefaults::OUTER_RADIUS * 2.0;

    let id = remember(|| RADIO_COUNTER.fetch_add(1, Ordering::Relaxed));
    let spring = th.motion.fast_spatial;

    let rb_source: Rc<MutableInteractionSource> = config
        .interaction_source
        .clone()
        .map(Rc::new)
        .unwrap_or_else(|| remember(MutableInteractionSource::new));
    let hover_active = config.enabled
        && (rb_source.source().collect_is_hovered()
            || rb_source.source().collect_is_focused()
            || rb_source.source().collect_is_pressed());

    let ring_col = animate_color(
        format!("rb_ring_{}", id),
        if !config.enabled {
            if selected {
                config.disabled_selected_color
            } else {
                config.disabled_unselected_color
            }
        } else if selected {
            config.selected_color
        } else if hover_active {
            th.on_surface
        } else {
            config.unselected_color
        },
        th.motion.color,
    );
    let dot_size = animate_f32(
        format!("rb_dot_{}", id),
        if selected {
            (RadioButtonDefaults::DOT_RADIUS * 2.0).0
        } else {
            0.0
        },
        spring,
    );
    let dot_col = if !config.enabled {
        config.disabled_selected_color
    } else {
        config.selected_color
    };

    let cb = move || {
        if config.enabled {
            on_select()
        }
    };

    // Compose parity: state-layer color = indicator (selected / on_surface).
    let ripple_col = if selected {
        config.selected_color
    } else {
        th.on_surface
    };

    let mut m = Modifier::new()
        .width(RadioButtonDefaults::TOUCH_TARGET_SIZE)
        .height(RadioButtonDefaults::TOUCH_TARGET_SIZE)
        .padding(Dp(0.0))
        .background(Color::TRANSPARENT)
        .state_colors(config.state_colors)
        .align_items(AlignItems::CENTER)
        .justify_content(JustifyContent::CENTER);

    m = apply_m3_clickable_ex(
        m,
        &rb_source,
        ripple_col,
        config.enabled,
        cb,
        false,
        Some(Dp(20.0)),
    );
    m = m.semantics(Semantics {
        role: Role::RadioButton,
        enabled: config.enabled,
        selected: Some(selected),
        ..Default::default()
    });
    Box(m.then(config.modifier)).child(
        Box(Modifier::new()
            .size(d, d)
            .border(RadioButtonDefaults::STROKE_WIDTH, ring_col, d * 0.5)
            .clip_rounded(d * 0.5)
            .align_items(AlignItems::CENTER)
            .justify_content(JustifyContent::CENTER))
        .child(if dot_size > 0.5 {
            Box(Modifier::new()
                .size(Dp(dot_size), Dp(dot_size))
                .background(dot_col)
                .clip_rounded(Dp(dot_size * 0.5)))
        } else {
            Box(Modifier::new())
        }),
    )
}

/// Configuration for [`Switch`].
#[derive(Clone, Debug)]
pub struct SwitchConfig {
    pub modifier: Modifier,
    /// When false, renders disabled colors and does not respond to clicks.
    pub enabled: bool,
    pub checked_track_color: Color,
    pub unchecked_track_color: Color,
    pub checked_thumb_color: Color,
    pub unchecked_thumb_color: Color,
    /// Icon color for the thumb content when checked. Default: `on_primary`.
    pub checked_icon_color: Color,
    /// Icon color for the thumb content when unchecked. Default: `outline`.
    pub unchecked_icon_color: Color,
    /// Border color when checked. Default: transparent.
    pub checked_border_color: Color,
    /// Border color when unchecked.
    pub unchecked_border_color: Color,
    pub disabled_checked_thumb_color: Color,
    pub disabled_checked_track_color: Color,
    pub disabled_checked_border_color: Color,
    pub disabled_checked_icon_color: Color,
    pub disabled_unchecked_thumb_color: Color,
    pub disabled_unchecked_track_color: Color,
    pub disabled_unchecked_border_color: Color,
    pub disabled_unchecked_icon_color: Color,
    pub state_colors: StateColors,
    pub thumb_content: Option<View>,
    pub interaction_source: Option<MutableInteractionSource>,
}

impl Default for SwitchConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            enabled: true,
            checked_track_color: SwitchDefaults::checked_track_color(),
            unchecked_track_color: SwitchDefaults::unchecked_track_color(),
            checked_thumb_color: SwitchDefaults::checked_thumb_color(),
            unchecked_thumb_color: SwitchDefaults::unchecked_thumb_color(),
            checked_icon_color: SwitchDefaults::checked_icon_color(),
            unchecked_icon_color: SwitchDefaults::unchecked_icon_color(),
            checked_border_color: Color::TRANSPARENT,
            unchecked_border_color: SwitchDefaults::unchecked_border_color(),
            disabled_checked_thumb_color: SwitchDefaults::disabled_checked_thumb_color(),
            disabled_checked_track_color: SwitchDefaults::disabled_checked_track_color(),
            disabled_checked_border_color: Color::TRANSPARENT,
            disabled_checked_icon_color: SwitchDefaults::disabled_checked_icon_color(),
            disabled_unchecked_thumb_color: SwitchDefaults::disabled_unchecked_thumb_color(),
            disabled_unchecked_track_color: SwitchDefaults::disabled_unchecked_track_color(),
            disabled_unchecked_border_color: SwitchDefaults::disabled_unchecked_border_color(),
            disabled_unchecked_icon_color: SwitchDefaults::disabled_unchecked_icon_color(),
            state_colors: SwitchDefaults::state_colors_default(),
            thumb_content: None,
            interaction_source: None,
        }
    }
}

/// M3 Switch.
/// Renders a pill track with an animated thumb knob.
/// Thumb position and size animate with a spring; colors snap like Compose.
static SWITCH_COUNTER: AtomicU64 = AtomicU64::new(0);
pub fn Switch(checked: bool, on_change: impl Fn(bool) + 'static, config: SwitchConfig) -> View {
    switch(checked, Some(Rc::new(on_change)), config)
}

/// A switch visual for rows that handle the toggle interaction themselves.
pub fn SwitchIndicator(checked: bool, config: SwitchConfig) -> View {
    switch(checked, None, config)
}

fn switch(checked: bool, on_change: Option<Rc<dyn Fn(bool)>>, config: SwitchConfig) -> View {
    let th = theme();
    let track_w = SwitchDefaults::TRACK_WIDTH;
    let track_h = SwitchDefaults::TRACK_HEIGHT;

    let id = remember(|| SWITCH_COUNTER.fetch_add(1, Ordering::Relaxed));
    let sw_source: Rc<MutableInteractionSource> = config
        .interaction_source
        .clone()
        .map(Rc::new)
        .unwrap_or_else(|| remember(MutableInteractionSource::new));

    // Thumb: spring-animated position and size
    let has_content = config.thumb_content.is_some();
    let pressed = sw_source.source().collect_is_pressed();
    let max_bound = (track_w - SwitchDefaults::THUMB_CHECKED_SIZE - Dp(4.0)).0;
    let min_bound = if has_content { 4.0 } else { 8.0 };
    let thumb_target_pos = if pressed {
        if checked { max_bound - 2.0 } else { 2.0 }
    } else if checked {
        max_bound
    } else {
        min_bound
    };
    let thumb_target_d = if pressed {
        28.0
    } else if checked || has_content {
        SwitchDefaults::THUMB_CHECKED_SIZE.0
    } else {
        SwitchDefaults::THUMB_UNCHECKED_SIZE.0
    };
    let spring = th.motion.fast_spatial;

    let thumb_left =
        animate_f32_snapping(format!("sw_pos_{}", id), thumb_target_pos, pressed, spring);
    let thumb_d = animate_f32_snapping(format!("sw_d_{}", id), thumb_target_d, pressed, spring);
    let thumb_top = (track_h - Dp(thumb_d)) * 0.5;

    let is_enabled = config.enabled;
    let track_bg = if !is_enabled {
        if checked {
            config.disabled_checked_track_color
        } else {
            config.disabled_unchecked_track_color
        }
    } else if checked {
        config.checked_track_color
    } else {
        config.unchecked_track_color
    };
    let thumb_hover_active = is_enabled
        && (sw_source.source().collect_is_hovered()
            || sw_source.source().collect_is_focused()
            || pressed);
    let thumb_bg = if !is_enabled {
        if checked {
            config.disabled_checked_thumb_color
        } else {
            config.disabled_unchecked_thumb_color
        }
    } else if thumb_hover_active {
        if checked {
            th.primary_container
        } else {
            th.on_surface_variant
        }
    } else if checked {
        config.checked_thumb_color
    } else {
        config.unchecked_thumb_color
    };
    let border_color = if !is_enabled {
        if checked {
            config.disabled_checked_border_color
        } else {
            config.disabled_unchecked_border_color
        }
    } else if checked {
        config.checked_border_color
    } else {
        config.unchecked_border_color
    };

    // Compose reserves a 48dp minimum interactive size while the visual
    // pill stays 32dp tall, centred inside the touch host.
    let track_visual = Modifier::new()
        .size(track_w, track_h)
        .padding(Dp(0.0))
        .clip_rounded(track_h * 0.5)
        .background(track_bg)
        .border(Dp(2.0), border_color, track_h * 0.5);

    let host = if let Some(on_change) = on_change {
        apply_enabled_click(
            Modifier::new()
                .size(track_w, Dp(48.0))
                .align_items(AlignItems::CENTER)
                .interaction_source(&sw_source),
            is_enabled,
            move || on_change(!checked),
        )
        .semantics(Semantics {
            role: Role::Switch,
            enabled: is_enabled,
            checked: Some(checked),
            ..Default::default()
        })
    } else {
        Modifier::new().size(track_w, track_h).hit_passthrough()
    };

    Box(host.then(config.modifier)).child(
        Box(track_visual).child((
            Box(Modifier::new()
                .size(Dp(thumb_d), Dp(thumb_d))
                .background(thumb_bg)
                .clip_rounded(Dp(thumb_d * 0.5))
                .hit_passthrough()
                .align_items(AlignItems::CENTER)
                .justify_content(JustifyContent::CENTER)
                .absolute()
                .inset(Some(Dp(thumb_left)), Some(thumb_top), None, None))
            .child(
                config
                    .thumb_content
                    .map(|v| {
                        let icon_col = if !is_enabled {
                            if checked {
                                config.disabled_checked_icon_color
                            } else {
                                config.disabled_unchecked_icon_color
                            }
                        } else if checked {
                            config.checked_icon_color
                        } else {
                            config.unchecked_icon_color
                        };
                        with_content_color(icon_col, move || v)
                    })
                    .unwrap_or(Box(Modifier::new())),
            ),
            Box(Modifier::new()
                .size(Dp(40.0), Dp(40.0))
                .hit_passthrough()
                .interaction_source(&sw_source)
                .indication(crate::ripple::ripple(crate::ripple::RippleConfig {
                    color: Some(th.on_surface),
                    bounded: false,
                    radius: Some(Dp(20.0)),
                    ..Default::default()
                }))
                .absolute()
                .inset(
                    Some(Dp(thumb_left + thumb_d * 0.5 - 20.0)),
                    Some(track_h * 0.5 - Dp(20.0)),
                    None,
                    None,
                )),
        )),
    )
}
