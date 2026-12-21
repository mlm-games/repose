#![allow(non_snake_case)]

use std::sync::atomic::AtomicU64;

use repose_core::*;
use repose_ui::{Box, ViewExt};

use crate::ripple::{RippleConfig, ripple};

pub(crate) fn predictive_back(
    guard: &std::rc::Weak<std::cell::RefCell<Option<repose_ui::overlay::OverlayGuard>>>,
) -> back::BackGesture {
    let mut gesture = guard
        .upgrade()
        .and_then(|slot| slot.borrow().as_ref().map(|guard| guard.back_gesture()))
        .unwrap_or_default();
    gesture.progress = animation::Easing::Custom(animation::CubicBezier::new(0.1, 0.1, 0.0, 1.0))
        .interpolate(gesture.progress);
    gesture
}

pub(crate) fn rect_px_to_dp(rect: Rect) -> Rect {
    Rect {
        x: Px(rect.x).to_dp().0,
        y: Px(rect.y).to_dp().0,
        w: Px(rect.w).to_dp().0,
        h: Px(rect.h).to_dp().0,
    }
}

pub(crate) fn measured_size_dp(size: Vec2) -> Vec2 {
    Vec2 {
        x: Px(size.x).to_dp().0,
        y: Px(size.y).to_dp().0,
    }
}

pub(crate) fn role_text_style_of(role: repose_core::locals::TypeStyle) -> TextStyle {
    TextStyle {
        font_size: role.font_size,
        font_weight: Some(role.font_weight),
        line_height: role.line_height,
        letter_spacing: role.letter_spacing,
        font_family: role.font_family,
        ..Default::default()
    }
}

pub(crate) fn role_text_style(size: Sp, weight: u16, line: Sp, tracking: Sp) -> TextStyle {
    TextStyle {
        font_size: size,
        font_weight: Some(weight),
        line_height: line,
        letter_spacing: tracking,
        ..Default::default()
    }
}

/// Generic component id counter (first used by filter chips).
pub(crate) static FILTERCHIP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Apply tonal elevation as a translucent primary overlay when the container
/// color matches the surface color. This mirrors CK's Surface tonalElevation:
/// the overlay is composited over the container so the base tint is preserved.
pub(crate) fn apply_tonal_elevation(m: Modifier, elevation: Dp, container: Color) -> Modifier {
    let elevation = elevation.0 + locals::absolute_tonal_elevation().0;
    if elevation <= 0.0 || !locals::tonal_elevation_enabled() {
        return m;
    }
    let th = theme();
    if container != th.surface {
        return m;
    }
    let overlay_alpha = ((4.5 * (elevation + 1.0).ln() + 2.0) / 100.0).clamp(0.0, 1.0);
    if overlay_alpha <= 0.0 {
        return m;
    }
    m.background(
        th.colors
            .surface_tint
            .with_alpha_f32(overlay_alpha)
            .composite_over(container),
    )
}

/// Compose `lerp(start, stop, fraction)` for colors: premultiplied alpha in
/// linear sRGB, so cross-fades between two translucent roles do not dim or
/// darken mid-animation the way naive u8 channel lerps do.
pub(crate) fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    let la = a.to_linear();
    let lb = b.to_linear();
    let alpha = la[3] + (lb[3] - la[3]) * t;
    let channel = |i: usize| {
        let pa = la[i] * la[3];
        let pb = lb[i] * lb[3];
        (pa + (pb - pa) * t) / alpha.max(1e-6)
    };
    let to_u8 = |lin: f32| {
        let c = lin.clamp(0.0, 1.0);
        let srgb = if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        (srgb * 255.0).round().clamp(0.0, 255.0) as u8
    };
    Color(
        to_u8(channel(0)),
        to_u8(channel(1)),
        to_u8(channel(2)),
        (alpha * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}
/// Disable a control's interactions without attaching a clickable. Use on any
/// interactive modifier chain so a future "disabled still receives hover/focus"
/// bug cannot reappear.
pub(crate) fn apply_enabled(m: Modifier, enabled: bool) -> Modifier {
    if enabled { m } else { m.enabled(false) }
}

/// Wire clickable when enabled, or disable the control when not. Centralizes
/// the "still clickable when disabled" class of bugs across M3 controls.
pub(crate) fn apply_enabled_click(
    m: Modifier,
    enabled: bool,
    on_click: impl Fn() + 'static,
) -> Modifier {
    if enabled {
        m.clickable().on_click(on_click)
    } else {
        apply_enabled(m, enabled)
    }
}

/// Wire source + M3 ripple (content-tinted) + clickable in one consistent path.
/// Use this for every interactive M3 control so hover/press/focus feedback is
/// uniform across buttons, chips, icon buttons, FABs, toggles, etc.
///
/// `bounded`/`radius` let selection controls pass unbounded 20dp (Compose parity).
pub(crate) fn apply_m3_clickable(
    m: Modifier,
    source: &MutableInteractionSource,
    ripple_color: Color,
    enabled: bool,
    on_click: impl Fn() + 'static,
) -> Modifier {
    apply_m3_clickable_ex(m, source, ripple_color, enabled, on_click, true, None)
}

pub(crate) fn apply_m3_clickable_ex(
    mut m: Modifier,
    source: &MutableInteractionSource,
    ripple_color: Color,
    enabled: bool,
    on_click: impl Fn() + 'static,
    bounded: bool,
    radius: Option<Dp>,
) -> Modifier {
    m = m.interaction_source(source);
    // The component's color stands in for LocalContentColor, so a
    // LocalRippleConfiguration color takes precedence over it.
    let color = locals::ripple_configuration().color.unwrap_or(ripple_color);
    m = m.indication(ripple(RippleConfig {
        color: Some(color),
        bounded,
        radius,
        ..Default::default()
    }));
    apply_enabled_click(m, enabled, on_click)
}

pub(crate) fn apply_m3_clickable_without_indication(
    mut m: Modifier,
    source: &MutableInteractionSource,
    enabled: bool,
    on_click: impl Fn() + 'static,
) -> Modifier {
    m = m.interaction_source(source);
    // No indication either way: a disabled control must not keep one.
    m.indication = None;
    if enabled {
        m = m.clickable().on_click(on_click);
    } else {
        m = m.enabled(false);
    }
    m
}

/// Attach Compose-equivalent action semantics (role + enabled) to a control's
/// modifier.
pub(crate) fn with_button_semantics(m: Modifier, enabled: bool) -> Modifier {
    m.semantics(Semantics {
        role: Role::Button,
        enabled,
        ..Default::default()
    })
}

/// Reserve the Compose minimum interactive size around `inner`, centering
/// components whose visual box is smaller than the touch target. Reads
/// `LocalMinimumInteractiveComponentSize`; a zero size disables the reserve.
pub(crate) fn min_interactive_wrap(mut inner: View) -> View {
    let local = repose_core::locals::minimum_interactive_component_size().0;
    if local.width.0 <= 0.0 && local.height.0 <= 0.0 {
        return inner;
    }
    let m = &mut inner.modifier;
    let mut outer = Modifier::new();
    // Placement and flex-slot properties belong to the interactive slot, not
    // the visual inside it, or a Button could not be weighted, aligned or
    // positioned by its caller.
    outer.key = m.key.take();
    outer.z_index = std::mem::take(&mut m.z_index);
    outer.render_z_index = m.render_z_index.take();
    outer.align_self = m.align_self.take();
    outer.margin_left = m.margin_left.take();
    outer.margin_right = m.margin_right.take();
    outer.margin_top = m.margin_top.take();
    outer.margin_bottom = m.margin_bottom.take();
    outer.position_type = m.position_type.take();
    outer.offset_left = m.offset_left.take();
    outer.offset_top = m.offset_top.take();
    outer.offset_right = m.offset_right.take();
    outer.offset_bottom = m.offset_bottom.take();
    outer.weight_value = m.weight_value.take();
    outer.weight_fill = m.weight_fill;
    // Sizing is mirrored: the slot takes the requested size from the parent,
    // and the visual fills the slot so the surface paints edge to edge.
    outer.width = m.width;
    outer.height = m.height;
    outer.size = m.size;
    outer.fill_max = m.fill_max;
    outer.fill_max_w = m.fill_max_w;
    outer.fill_max_h = m.fill_max_h;
    outer.required_size = m.required_size;
    outer.flex_grow = m.flex_grow;
    outer.flex_shrink = m.flex_shrink;
    outer.flex_basis = m.flex_basis;
    // Fractions must not compound: the slot already took its share of the
    // parent, so the visual fills the slot completely.
    if outer.fill_max.is_some() {
        m.fill_max = Some(1.0);
    }
    if outer.fill_max_w.is_some() {
        m.fill_max_w = Some(1.0);
    }
    if outer.fill_max_h.is_some() {
        m.fill_max_h = Some(1.0);
    }
    if outer.weight_value.is_some()
        && outer.weight_fill
        && m.fill_max.is_none()
        && m.fill_max_w.is_none()
        && m.width.is_none()
    {
        m.fill_max_w = Some(1.0);
    }
    Box(outer
        .min_width(local.width)
        .min_height(local.height)
        .align_items(AlignItems::CENTER)
        .justify_content(JustifyContent::CENTER))
    .child(inner)
}

/// Compose IconButton/FAB/Surface provide `LocalContentColor` *before* content
/// composes. Repose `Text`/`Icon` bake color at construction, so an eager `View`
/// passed into IconButton never sees `with_content_color`.
pub(crate) fn force_content_color_on_view(view: &mut View, to: Color) {
    // Material icons are font glyphs (Text). Leave Image tints alone, and
    // never overwrite a color the caller chose explicitly.
    if !view.text_color_explicit
        && let ViewKind::Text {
            inline_content: None,
            color,
            ..
        } = &mut view.kind
    {
        *color = to;
    }
    for child in &mut view.children {
        force_content_color_on_view(child, to);
    }
}

/// Build icon content under the correct LocalContentColor, then harden baked
/// text colors so eager `View` call sites (repadio-style) stay correct.
pub(crate) fn icon_content_with_color(content_color: Color, icon: View) -> View {
    let mut icon = icon;
    force_content_color_on_view(&mut icon, content_color);
    icon
}
