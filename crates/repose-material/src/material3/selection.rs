#![allow(non_snake_case)]

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use repose_core::*;
use repose_ui::{
    Box, ViewExt,
    anim::{animate_color, animate_f32, animate_f32_snapping},
};
use web_time::Duration;

use super::util::{apply_enabled_click, apply_m3_clickable_without_indication};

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
    /// Compose `ComposeMaterial3Flags.isCheckboxStylingFixEnabled`: use the
    /// corrected checkmark geometry.
    pub styling_fix: bool,
    /// Checkmark stroke width; defaults to 2dp.
    pub checkmark_stroke: Option<Dp>,
    /// Cap of the checkmark stroke (Compose `Stroke.cap`).
    pub checkmark_cap: StrokeCap,
    /// Join of the checkmark stroke (Compose `Stroke.join`).
    pub checkmark_join: StrokeJoin,
    /// Box outline stroke width; defaults to the M3 value.
    pub outline_stroke: Option<Dp>,
    /// Fill behind an unchecked box's outline.
    pub unchecked_box_fill: Option<Color>,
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
            styling_fix: false,
            checkmark_stroke: None,
            // Compose's default checkmark stroke: `Stroke(width, cap = Square)`.
            checkmark_cap: StrokeCap::Square,
            checkmark_join: StrokeJoin::Miter,
            outline_stroke: None,
            unchecked_box_fill: None,
        }
    }
}

pub fn Checkbox(checked: bool, on_change: impl Fn(bool) + 'static, config: CheckboxConfig) -> View {
    checkbox(
        TriState::from(checked),
        Some(Rc::new(move || on_change(!checked))),
        config,
    )
}

/// A checkbox visual for rows that handle the toggle interaction themselves.
pub fn CheckboxIndicator(checked: bool, config: CheckboxConfig) -> View {
    checkbox(TriState::from(checked), None, config)
}

fn check_stroke_half_dp(stroke: Dp) -> f32 {
    let px_per_dp = Dp(1.0).to_px().0.max(0.001);
    let stroke_px = (stroke.to_px().0.floor()).max(1.0);
    (stroke_px / (2.0 * px_per_dp)).max(0.5 / px_per_dp)
}

fn check_unit(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len = dx.hypot(dy);
    if len < 1e-4 {
        (1.0, 0.0)
    } else {
        (dx / len, dy / len)
    }
}

fn check_path_from_points(points: &[(f32, f32)]) -> ShapePath {
    let mut path = ShapePath::new();
    for (i, (x, y)) in points.iter().enumerate() {
        if i == 0 {
            path = path.move_to(Dp(*x), Dp(*y));
        } else {
            path = path.line_to(Dp(*x), Dp(*y));
        }
    }
    path.close()
}

fn check_miter(
    b: (f32, f32),
    u1: (f32, f32),
    u2: (f32, f32),
    n_a: (f32, f32),
    n_b: (f32, f32),
    half: f32,
) -> (f32, f32) {
    let denom = u1.0 * u2.1 - u1.1 * u2.0;
    if denom.abs() < 1e-5 {
        return (b.0 + n_b.0, b.1 + n_b.1);
    }
    let diff = (n_b.0 - n_a.0, n_b.1 - n_a.1);
    let t = (diff.0 * u2.1 - diff.1 * u2.0) / denom;
    let mut p = (b.0 + n_a.0 + t * u1.0, b.1 + n_a.1 + t * u1.1);
    let max_miter = 2.0 * half;
    let vx = p.0 - b.0;
    let vy = p.1 - b.1;
    let len = vx.hypot(vy);
    if len > max_miter {
        p = (b.0 + vx / len * max_miter, b.1 + vy / len * max_miter);
    }
    p
}

/// Append a circular arc as cubic segments.
fn check_arc(
    mut path: ShapePath,
    center: (f32, f32),
    start_angle: f32,
    sweep: f32,
    radius: f32,
) -> ShapePath {
    let segments = ((sweep.abs() / std::f32::consts::FRAC_PI_2).ceil() as usize).max(1);
    let step = sweep / segments as f32;
    let mut angle = start_angle;
    for _ in 0..segments {
        let next = angle + step;
        let k = 4.0 / 3.0 * (step / 4.0).tan() * radius;
        let p0 = (
            center.0 + radius * angle.cos(),
            center.1 + radius * angle.sin(),
        );
        let p1 = (
            center.0 + radius * next.cos(),
            center.1 + radius * next.sin(),
        );
        let t0 = (-angle.sin(), angle.cos());
        let t1 = (-next.sin(), next.cos());
        path = path.cubic_to(
            (Dp(p0.0 + k * t0.0), Dp(p0.1 + k * t0.1)),
            (Dp(p1.0 - k * t1.0), Dp(p1.1 - k * t1.1)),
            (Dp(p1.0), Dp(p1.1)),
        );
        angle = next;
    }
    path
}

/// Half-turn from `from` toward `toward`, as the signed sweep a cap needs.
fn check_half_turn(from: (f32, f32), toward: (f32, f32)) -> f32 {
    let a0 = from.1.atan2(from.0);
    let at = toward.1.atan2(toward.0);
    let mut delta = at - a0;
    while delta > std::f32::consts::PI {
        delta -= std::f32::consts::TAU;
    }
    while delta < -std::f32::consts::PI {
        delta += std::f32::consts::TAU;
    }
    if delta >= 0.0 {
        std::f32::consts::PI
    } else {
        -std::f32::consts::PI
    }
}

fn check_stroke_path(
    a: (f32, f32),
    b: (f32, f32),
    c: Option<(f32, f32)>,
    half: f32,
    cap: StrokeCap,
    join: StrokeJoin,
) -> ShapePath {
    let u1 = check_unit(a, b);
    let n1 = (-u1.1 * half, u1.0 * half);
    let reach = if cap == StrokeCap::Square { half } else { 0.0 };
    let start_side = (a.0 - u1.0 * reach, a.1 - u1.1 * reach);
    let start_cap = |path: ShapePath| match cap {
        StrokeCap::Round => check_arc(
            path,
            a,
            (-n1.1).atan2(-n1.0),
            check_half_turn((-n1.0, -n1.1), (-u1.0, -u1.1)),
            half,
        ),
        _ => path.line_to(Dp(start_side.0 + n1.0), Dp(start_side.1 + n1.1)),
    };

    let Some(c) = c else {
        let end_side = (b.0 + u1.0 * reach, b.1 + u1.1 * reach);
        let mut path = ShapePath::new()
            .move_to(Dp(start_side.0 + n1.0), Dp(start_side.1 + n1.1))
            .line_to(Dp(end_side.0 + n1.0), Dp(end_side.1 + n1.1));
        path = match cap {
            StrokeCap::Round => check_arc(path, b, n1.1.atan2(n1.0), check_half_turn(n1, u1), half),
            _ => path.line_to(Dp(end_side.0 - n1.0), Dp(end_side.1 - n1.1)),
        };
        path = path.line_to(Dp(start_side.0 - n1.0), Dp(start_side.1 - n1.1));
        return start_cap(path).close();
    };

    let u2 = check_unit(b, c);
    let n2 = (-u2.1 * half, u2.0 * half);
    let end_side = (c.0 + u2.0 * reach, c.1 + u2.1 * reach);
    let cross = u1.0 * u2.1 - u1.1 * u2.0;
    let (outer1, outer2, inner1, inner2) = if cross > 0.0 {
        (n1, n2, (-n1.0, -n1.1), (-n2.0, -n2.1))
    } else {
        ((-n1.0, -n1.1), (-n2.0, -n2.1), n1, n2)
    };

    let mut path = ShapePath::new()
        .move_to(Dp(start_side.0 + n1.0), Dp(start_side.1 + n1.1))
        .line_to(Dp(b.0 + outer1.0), Dp(b.1 + outer1.1));
    path = match join {
        StrokeJoin::Round => {
            let a0 = outer1.1.atan2(outer1.0);
            let a1 = outer2.1.atan2(outer2.0);
            let mut sweep = a1 - a0;
            while sweep > std::f32::consts::PI {
                sweep -= std::f32::consts::TAU;
            }
            while sweep < -std::f32::consts::PI {
                sweep += std::f32::consts::TAU;
            }
            check_arc(path, b, a0, sweep, half)
        }
        StrokeJoin::Bevel => path.line_to(Dp(b.0 + outer2.0), Dp(b.1 + outer2.1)),
        StrokeJoin::Miter => {
            let m = check_miter(b, u1, u2, outer1, outer2, half);
            path.line_to(Dp(m.0), Dp(m.1))
        }
    };
    path = path.line_to(Dp(end_side.0 + n2.0), Dp(end_side.1 + n2.1));
    path = match cap {
        StrokeCap::Round => check_arc(path, c, n2.1.atan2(n2.0), check_half_turn(n2, u2), half),
        _ => path.line_to(Dp(end_side.0 - n2.0), Dp(end_side.1 - n2.1)),
    };
    let inner = check_miter(b, u1, u2, inner1, inner2, half);
    path = path.line_to(Dp(inner.0), Dp(inner.1));
    path = path.line_to(Dp(start_side.0 - n1.0), Dp(start_side.1 - n1.1));
    start_cap(path).close()
}

fn checkbox_check(
    fraction: f32,
    gravitation: f32,
    color: Color,
    styling_fix: bool,
    stroke: Dp,
    cap: StrokeCap,
    join: StrokeJoin,
) -> View {
    let size = CheckboxDefaults::BOX_SIZE.0;
    let g = gravitation.clamp(0.0, 1.0);
    let (left_x, cross_x, cross_y, right_x) = if styling_fix {
        (0.25, 0.4, 0.65, 0.75)
    } else {
        (0.2, 0.4, 0.7, 0.8)
    };
    let p0 = (size * left_x, size * 0.5);
    let p1 = (
        size * (cross_x + (0.5 - cross_x) * g),
        size * (cross_y + (0.5 - cross_y) * g),
    );
    let p2 = (size * right_x, size * (0.3 + (0.5 - 0.3) * g));
    let l1 = ((p1.0 - p0.0).powi(2) + (p1.1 - p0.1).powi(2)).sqrt();
    let l2 = ((p2.0 - p1.0).powi(2) + (p2.1 - p1.1).powi(2)).sqrt();
    let total = (l1 + l2).max(0.001);
    let drawn = fraction.clamp(0.0, 1.0) * total;
    let half = check_stroke_half_dp(stroke);
    let path = if drawn <= 0.001 {
        None
    } else if drawn <= l1 {
        let t1 = drawn / l1.max(0.001);
        let mid = (p0.0 + (p1.0 - p0.0) * t1, p0.1 + (p1.1 - p0.1) * t1);
        Some(check_stroke_path(p0, mid, None, half, cap, join))
    } else {
        let t2 = ((drawn - l1) / l2.max(0.001)).clamp(0.0, 1.0);
        let end = (p1.0 + (p2.0 - p1.0) * t2, p1.1 + (p2.1 - p1.1) * t2);
        Some(check_stroke_path(p0, p1, Some(end), half, cap, join))
    };
    match path {
        Some(path) => Box(Modifier::new()
            .size(Dp(size), Dp(size))
            .background_shape_color(color, Shape::path(path))),
        None => repose_ui::ZStack(Modifier::new().size(Dp(size), Dp(size))),
    }
}

fn checkbox(state: TriState, on_click: Option<Rc<dyn Fn()>>, config: CheckboxConfig) -> View {
    let th = theme();
    // The styling fix switches to the 18dp container with no padding
    // (Checkbox.kt:459-466).
    let sz = if config.styling_fix {
        Dp(18.0)
    } else {
        CheckboxDefaults::BOX_SIZE
    };
    let id = remember(unique_component_id);
    let previous = remember(|| Cell::new(state)).replace(state);
    let filled = state != TriState::Unchecked;
    let spec = if filled {
        th.motion.default_effects
    } else {
        th.motion.fast_effects
    };
    let (fill, border) = match (config.enabled, state) {
        (true, _) => (
            animate_color(
                format!("cb_fill_{id}"),
                if filled {
                    config.checked_color
                } else {
                    Color::TRANSPARENT
                },
                spec,
            ),
            animate_color(
                format!("cb_bd_{id}"),
                if filled {
                    config.checked_border_color
                } else {
                    config.unchecked_border_color
                },
                spec,
            ),
        ),
        (false, TriState::Checked) => (
            config.disabled_checked_box_color,
            config.disabled_checked_border_color,
        ),
        (false, TriState::Unchecked) => (
            config.disabled_unchecked_box_color,
            config.disabled_unchecked_border_color,
        ),
        (false, TriState::Indeterminate) => (
            config.disabled_indeterminate_box_color,
            config.disabled_indeterminate_border_color,
        ),
    };
    // The styling flag is what makes the checkmark enabled-aware; the legacy
    // path keys only off the toggle state (Checkbox.kt:438-445).
    let check_target = if !filled {
        Color::TRANSPARENT
    } else if config.enabled || !config.styling_fix {
        config.checkmark_color
    } else {
        config.disabled_checkmark_color
    };
    // Compose snaps every color when the checkbox is disabled.
    let check_col = if config.enabled {
        animate_color(format!("cb_cc_{id}"), check_target, spec)
    } else {
        check_target
    };
    let mark_spec = if filled {
        th.motion.default_spatial
    } else {
        AnimationSpec {
            delay: Duration::from_millis(100),
            ..AnimationSpec::tween(Duration::ZERO, Easing::Linear)
        }
    };
    let check_fraction = animate_f32(
        format!("cb_ca_{id}"),
        if filled { 1.0 } else { 0.0 },
        mark_spec,
    );
    let gravitation = animate_f32_snapping(
        format!("cb_gv_{id}"),
        if state == TriState::Indeterminate {
            1.0
        } else {
            0.0
        },
        previous == TriState::Unchecked && filled,
        mark_spec,
    );
    let visual_layout = if config.styling_fix { sz } else { sz + Dp(4.0) };
    let (target_w, target_h) = if on_click.is_some() {
        let local = locals::minimum_interactive_component_size().0;
        (
            visual_layout.max(local.width),
            visual_layout.max(local.height),
        )
    } else {
        (visual_layout, visual_layout)
    };
    let mut m = Modifier::new()
        .size(target_w, target_h)
        .content_alignment(Alignment::Center);

    let mut indication_source: Option<Rc<MutableInteractionSource>> = None;
    if let Some(on_click) = on_click {
        let interaction = config
            .interaction_source
            .map(Rc::new)
            .unwrap_or_else(|| remember(MutableInteractionSource::new));
        indication_source = Some(interaction.clone());
        m = apply_m3_clickable_without_indication(
            m.background(Color::TRANSPARENT)
                .state_colors(config.state_colors),
            &interaction,
            config.enabled,
            move || on_click(),
        )
        .semantics({
            let mut sem = Semantics {
                role: Role::Checkbox,
                enabled: config.enabled,
                checked: (state != TriState::Indeterminate).then_some(filled),
                ..Default::default()
            };
            if state == TriState::Indeterminate {
                sem.mixed = true;
            }
            sem
        });
    }
    let mut box_mod = Modifier::new()
        .size(sz, sz)
        .clip_rounded(CheckboxDefaults::CORNER_RADIUS);
    let mut children = Vec::new();
    if fill == border {
        box_mod = box_mod.background(fill);
    } else {
        let stroke = config
            .outline_stroke
            .unwrap_or(CheckboxDefaults::STROKE_WIDTH);
        box_mod = box_mod.border(stroke, border, CheckboxDefaults::CORNER_RADIUS);
        if fill.3 == 0
            && let Some(unchecked_fill) = config.unchecked_box_fill
        {
            box_mod = box_mod.background(unchecked_fill);
        }
        if fill.3 != 0 {
            let inner = sz - stroke * 2.0;
            children.push(Box(Modifier::new()
                .size(inner, inner)
                .background(fill)
                .clip_rounded(Dp(
                    (CheckboxDefaults::CORNER_RADIUS.0 - stroke.0).max(0.0)
                ))));
        }
    }
    children.push(checkbox_check(
        check_fraction,
        gravitation,
        check_col,
        config.styling_fix,
        config.checkmark_stroke.unwrap_or(Dp(2.0)),
        config.checkmark_cap,
        config.checkmark_join,
    ));
    let visual =
        repose_ui::ZStack(box_mod.content_alignment(Alignment::Center)).with_children(children);
    let visual = match &indication_source {
        Some(source) => Box(Modifier::new()
            .size(visual_layout, visual_layout)
            .content_alignment(Alignment::Center)
            .interaction_source(source)
            .indication(crate::ripple::ripple(crate::ripple::RippleConfig {
                // The styling fix tints the ripple with the indicator colour
                // instead of the ambient content colour (Checkbox.kt:439-445).
                color: Some(if config.styling_fix {
                    if filled {
                        config.checked_color
                    } else {
                        config.unchecked_border_color
                    }
                } else {
                    locals::content_color()
                }),
                bounded: false,
                radius: Some(Dp(20.0)),
                ..Default::default()
            })))
        .child(visual),
        None => visual,
    };
    Box(m.then(config.modifier)).child(visual)
}

/// Three-state value for [`TriStateCheckbox`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TriState {
    Checked,
    Unchecked,
    Indeterminate,
}

impl From<bool> for TriState {
    fn from(checked: bool) -> Self {
        if checked {
            Self::Checked
        } else {
            Self::Unchecked
        }
    }
}

/// M3 Tri-State Checkbox. The callback receives the toggled state the way a
/// parent checkbox behaves: Indeterminate becomes Checked, and Checked becomes
/// Unchecked.
/// Indeterminate shows a dash instead of a checkmark.
/// M3 Tri-State Checkbox. Like Compose, the caller decides the next state in
/// `on_click`; the checkbox only reports the activation.
pub fn TriStateCheckbox(
    state: TriState,
    on_click: impl Fn() + 'static,
    config: CheckboxConfig,
) -> View {
    checkbox(state, Some(Rc::new(on_click) as Rc<dyn Fn()>), config)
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

static RADIO_COUNTER: AtomicU64 = AtomicU64::new(0);
pub fn RadioButton(
    selected: bool,
    on_select: impl Fn() + 'static,
    config: RadioButtonConfig,
) -> View {
    radio_button(selected, Some(Rc::new(on_select)), config)
}

/// A radio button visual for rows that handle the selection themselves.
/// Layout is the 24dp visual (20dp circle + 2dp padding per side), matching
/// Compose's non-interactive `RadioButton` form.
pub fn RadioButtonIndicator(selected: bool, config: RadioButtonConfig) -> View {
    radio_button(selected, None, config)
}

fn radio_button(
    selected: bool,
    on_select: Option<Rc<dyn Fn()>>,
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
    let ring_col = if config.enabled {
        animate_color(
            format!("rb_ring_{id}"),
            if selected {
                config.selected_color
            } else {
                config.unselected_color
            },
            th.motion.default_effects,
        )
    } else if selected {
        config.disabled_selected_color
    } else {
        config.disabled_unselected_color
    };
    let dot_target = if selected {
        (RadioButtonDefaults::DOT_RADIUS * 2.0 + RadioButtonDefaults::STROKE_WIDTH).0
    } else {
        0.0
    };
    // Disabled radios snap both ring and dot.
    let dot_size = if config.enabled {
        animate_f32(format!("rb_dot_{}", id), dot_target, spring)
    } else {
        dot_target
    } - RadioButtonDefaults::STROKE_WIDTH.0;

    let visual_layout = d + Dp(4.0);
    let interactive = on_select.is_some();
    let (host_w, host_h) = if interactive {
        let local = locals::minimum_interactive_component_size().0;
        (
            visual_layout.max(local.width),
            visual_layout.max(local.height),
        )
    } else {
        (visual_layout, visual_layout)
    };

    let mut m = Modifier::new()
        .width(host_w)
        .height(host_h)
        .padding(Dp(0.0))
        .background(Color::TRANSPARENT)
        .state_colors(config.state_colors)
        .align_items(AlignItems::CENTER)
        .justify_content(JustifyContent::CENTER);

    if let Some(on_select) = on_select {
        let enabled = config.enabled;
        m = apply_m3_clickable_without_indication(m, &rb_source, enabled, move || {
            if enabled {
                on_select()
            }
        });
    }
    // Compose only marks a radio button as such when it can actually be
    // selected; a bare indicator stays a plain container.
    if interactive {
        m = m.semantics(Semantics {
            role: Role::RadioButton,
            enabled: config.enabled,
            selected: Some(selected),
            ..Default::default()
        });
    }
    let circle = Box(Modifier::new()
        .size(d, d)
        .border(RadioButtonDefaults::STROKE_WIDTH, ring_col, d * 0.5)
        .clip_rounded(d * 0.5)
        .align_items(AlignItems::CENTER)
        .justify_content(JustifyContent::CENTER))
    .child(if dot_size > 0.0 {
        Box(Modifier::new()
            .size(Dp(dot_size), Dp(dot_size))
            .background(ring_col)
            .clip_rounded(Dp(dot_size * 0.5)))
    } else {
        Box(Modifier::new())
    });
    let visual = if interactive {
        Box(Modifier::new()
            .size(visual_layout, visual_layout)
            .content_alignment(Alignment::Center)
            .interaction_source(&rb_source)
            .indication(crate::ripple::ripple(crate::ripple::RippleConfig {
                color: Some(locals::content_color()),
                bounded: false,
                radius: Some(Dp(20.0)),
                ..Default::default()
            })))
        .child(circle)
    } else {
        circle
    };
    Box(m.then(config.modifier)).child(visual)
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

    // Compose grows the handle only when the thumb content actually measures
    // (Switch.kt: `maxIntrinsicHeight != 0 && maxIntrinsicWidth != 0`).
    let has_content = config.thumb_content.as_ref().is_some_and(|v| {
        let mut engine = repose_ui::layout::LayoutEngine::new();
        let (w, h) = engine.intrinsic_size(v, repose_ui::layout::IntrinsicSizeMode::MaxContent);
        w > 0.5 && h > 0.5
    });
    // Compose grows the handle while pressed or dragged, and both the size
    // and the offset animate, so a press never snaps the thumb.
    let pressed = config.enabled && sw_source.source().collect_is_pressed();
    let drag_offset = remember_mutable_with_key(format!("sw_drag_{}", id), || 0.0f32);
    let drag_dirty = remember_mutable_with_key(format!("sw_drag0_{}", id), || false);
    let drag_start = remember_with_key(format!("sw_dragt_{}", id), || {
        Cell::new(None::<web_time::Instant>)
    });

    let max_bound = (track_w - SwitchDefaults::THUMB_CHECKED_SIZE - Dp(4.0)).0;
    let min_bound = if has_content { 4.0 } else { 8.0 };
    let rest_pos = if pressed {
        if checked { max_bound - 2.0 } else { 2.0 }
    } else if checked {
        max_bound
    } else {
        min_bound
    };
    let is_rtl = locals::text_direction() == locals::TextDirection::Rtl;
    let dragging = *drag_dirty.get();
    let thumb_target_d = if pressed || dragging {
        28.0
    } else if checked || has_content {
        SwitchDefaults::THUMB_CHECKED_SIZE.0
    } else {
        SwitchDefaults::THUMB_UNCHECKED_SIZE.0
    };
    let thumb_d = if config.enabled {
        animate_f32_snapping(
            format!("sw_d_{}", id),
            thumb_target_d,
            false,
            th.motion.fast_spatial,
        )
    } else {
        thumb_target_d
    };
    let logical_pos = animate_f32_snapping(
        format!("sw_pos_{}", id),
        rest_pos,
        false,
        th.motion.fast_spatial,
    ) + *drag_offset.get();
    let logical_pos = logical_pos.clamp(2.0, (track_w.0 - thumb_d - 2.0).max(2.0));
    let thumb_left = if is_rtl {
        track_w.0 - logical_pos - thumb_d
    } else {
        logical_pos
    };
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
    let thumb_bg = if !is_enabled {
        if checked {
            config.disabled_checked_thumb_color
        } else {
            config.disabled_unchecked_thumb_color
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

    let track_visual = Modifier::new()
        .size(track_w, track_h)
        .clip_rounded(track_h * 0.5)
        .overflow(Overflow::Visible)
        .background(track_bg)
        .border(Dp(2.0), border_color, track_h * 0.5);

    let has_on_change = on_change.is_some();
    let (host_w, host_h) = if has_on_change {
        let local = locals::minimum_interactive_component_size().0;
        (track_w.max(local.width), track_h.max(local.height))
    } else {
        (track_w, track_h)
    };
    let mut host = Modifier::new()
        .size(host_w, host_h)
        .align_items(AlignItems::CENTER)
        .justify_content(JustifyContent::CENTER)
        .interaction_source(&sw_source);
    if let Some(on_change) = on_change {
        let cb = on_change.clone();
        // A drag already committed on release, so the tap that follows the
        // same gesture must not toggle again.
        let drag_consumed = remember_with_key(format!("sw_dragc_{}", id), || Cell::new(false));
        let consumed_click = drag_consumed.clone();
        host = apply_m3_clickable_without_indication(host, &sw_source, is_enabled, move || {
            if consumed_click.replace(false) {
                return;
            }
            cb(!checked)
        })
        .semantics(Semantics {
            role: Role::Switch,
            enabled: is_enabled,
            checked: Some(checked),
            ..Default::default()
        });
        if is_enabled {
            // Compose drags the thumb with AnchoredDraggable(Switch) and
            // commits on release by where the thumb sits.
            host = host.draggable_with_end(
                {
                    let drag_offset = drag_offset.clone();
                    let drag_dirty = drag_dirty.clone();
                    let drag_start = drag_start.clone();
                    let drag_consumed = drag_consumed.clone();
                    move |delta| {
                        drag_consumed.set(false);
                        if !*drag_dirty.get() {
                            drag_start.set(Some(web_time::Instant::now()));
                        }
                        drag_dirty.set(true);
                        let dx = if is_rtl { -delta.x } else { delta.x };
                        let dx = Px(dx).to_dp().0;
                        drag_offset.update(|off| *off += dx);
                    }
                },
                {
                    let drag_offset = drag_offset.clone();
                    let drag_dirty = drag_dirty.clone();
                    let drag_start = drag_start.clone();
                    let cb = on_change.clone();
                    move || {
                        if !*drag_dirty.get() {
                            return;
                        }
                        drag_dirty.set(false);
                        let travelled = {
                            let t = *drag_offset.get();
                            drag_offset.set(0.0);
                            t
                        };
                        drag_consumed.set(travelled.abs() > 0.5);
                        // A quick flick toggles even under the positional
                        // threshold, like AnchoredDraggable's fling behavior.
                        let velocity = drag_start.take().map_or(0.0, |start| {
                            let dt = start.elapsed().as_secs_f32().max(0.008);
                            travelled / dt
                        });
                        let threshold = (max_bound - min_bound) * 0.5;
                        let velocity_threshold = 125.0;
                        if !checked && (travelled > threshold || velocity > velocity_threshold) {
                            cb(true);
                        } else if checked
                            && (travelled < -threshold || velocity < -velocity_threshold)
                        {
                            cb(false);
                        }
                    }
                },
            );
        }
    } else {
        host = host.hit_passthrough();
    }

    let thumb = Box(Modifier::new()
        .size(Dp(thumb_d), Dp(thumb_d))
        .background(thumb_bg)
        .clip_rounded(Dp(thumb_d * 0.5))
        .align_items(AlignItems::CENTER)
        .justify_content(JustifyContent::CENTER))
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
                repose_ui::tint_content(v, icon_col)
            })
            .unwrap_or(Box(Modifier::new())),
    );
    // The 40dp state layer is unbounded and centered on the thumb, so it lives
    // on an unclipped wrapper: the painted circle's own clip would cut it back
    // inside the knob.
    let mut thumb_layer = Modifier::new()
        .absolute()
        .inset(Some(Dp(thumb_left)), Some(thumb_top), None, None)
        .size(Dp(thumb_d), Dp(thumb_d))
        .overflow(Overflow::Visible)
        .hit_passthrough();
    if is_enabled && has_on_change {
        thumb_layer = thumb_layer
            .interaction_source(&sw_source)
            .indication(crate::ripple::ripple(crate::ripple::RippleConfig {
                color: Some(locals::content_color()),
                bounded: false,
                radius: Some(Dp(20.0)),
                ..Default::default()
            }));
    }
    Box(host.then(config.modifier)).child(Box(track_visual).child(Box(thumb_layer).child(thumb)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use repose_ui_test::UiTest;

    #[test]
    fn checkmark_stroke_caps_and_joins() {
        let a = (0.0, 0.0);
        let b = (10.0, 10.0);
        let c = (20.0, 0.0);
        let commands = |cap, join| check_stroke_path(a, b, Some(c), 1.0, cap, join).commands;
        let has_cubic = |cmds: &[PathCommand]| {
            cmds.iter()
                .any(|cmd| matches!(cmd, PathCommand::CubicTo { .. }))
        };
        assert!(
            !has_cubic(&commands(StrokeCap::Butt, StrokeJoin::Miter)),
            "the default is a straight polygon"
        );
        assert!(
            has_cubic(&commands(StrokeCap::Round, StrokeJoin::Miter)),
            "round caps use arcs"
        );
        assert!(
            has_cubic(&commands(StrokeCap::Butt, StrokeJoin::Round)),
            "round joins use arcs"
        );
        let first_x = |cmds: &[PathCommand]| match cmds.first() {
            Some(PathCommand::MoveTo(x, _)) => x.0,
            _ => panic!("starts with a move"),
        };
        let butt = commands(StrokeCap::Butt, StrokeJoin::Miter);
        let square = commands(StrokeCap::Square, StrokeJoin::Miter);
        assert!(
            (first_x(&butt) - first_x(&square) - 1.0 / 2f32.sqrt()).abs() < 1e-3,
            "a square cap extends along the stroke direction"
        );
    }

    #[test]
    fn the_styling_fix_uses_the_compact_checkbox() {
        let box_width = |styling_fix: bool| {
            let config = CheckboxConfig {
                styling_fix,
                ..Default::default()
            };
            let checked_color = config.checked_color;
            let ui = UiTest::new((100, 100), move || Checkbox(true, |_| {}, config.clone()));
            ui.advance_frames(40);
            ui.frame()
                .scene
                .nodes
                .iter()
                .find_map(|node| match node {
                    SceneNode::Rect {
                        rect,
                        brush: Brush::Solid(color),
                        ..
                    } if *color == checked_color => Some(rect.w),
                    _ => None,
                })
                .expect("the box is painted")
        };
        assert_eq!(box_width(true), 18.0, "styling fix container");
        assert_eq!(box_width(false), 20.0, "legacy container");
    }

    #[test]
    fn hovering_the_switch_leaves_it_unfocused() {
        let source = MutableInteractionSource::new();
        let read = source.clone();
        let config = SwitchConfig {
            interaction_source: Some(source),
            ..Default::default()
        };
        let ui = UiTest::new((200, 100), move || {
            repose_ui::Column(Modifier::new().padding(Dp(20.0))).child(Switch(
                false,
                |_| {},
                config.clone(),
            ))
        });
        ui.move_mouse(Vec2 { x: 46.0, y: 44.0 });
        assert!(
            read.source().collect_is_hovered(),
            "pointer over the switch"
        );
        assert!(
            !read.source().collect_is_focused(),
            "hover must not focus the switch"
        );
        ui.on_node_with_role(repose_core::semantics::Role::Switch)
            .perform_click();
        assert!(
            !read.source().collect_is_focused(),
            "a pointer click must not focus the switch"
        );
        ui.move_mouse(Vec2 { x: 180.0, y: 90.0 });
        assert!(
            !read.source().collect_is_hovered(),
            "hover clears when the pointer leaves"
        );
        assert!(
            !read.source().collect_is_focused(),
            "no focus lingers after leaving"
        );
    }
}
