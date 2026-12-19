#![allow(non_snake_case)]

use std::rc::Rc;

use repose_core::*;
use repose_ui::{Box, TextStyle, ViewExt};

use super::util::{apply_m3_clickable, apply_tonal_elevation};
use super::*;

/// Configuration for [`Surface`].
#[derive(Clone, Debug)]
pub struct SurfaceConfig {
    pub modifier: Modifier,
    pub enabled: bool,
    pub color: Color,
    /// Compose `contentColor`. `None` resolves to `contentColorFor(color)`,
    /// which falls back to the ambient `LocalContentColor`.
    pub content_color: Option<Color>,
    pub shape_radius: Dp,
    /// Per-corner radii `[TL, TR, BR, BL]`; overrides `shape_radius`.
    pub shape_radii: Option<[Dp; 4]>,
    pub tonal_elevation: Dp,
    pub shadow_elevation: Dp,
    pub border: Option<(Dp, Color)>,
    pub interaction_source: Option<MutableInteractionSource>,
}

impl Default for SurfaceConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            enabled: true,
            color: SurfaceDefaults::color(),
            content_color: None,
            shape_radius: SurfaceDefaults::SHAPE_RADIUS,
            shape_radii: None,
            tonal_elevation: SurfaceDefaults::TONAL_ELEVATION,
            shadow_elevation: SurfaceDefaults::SHADOW_ELEVATION,
            border: None,
            interaction_source: None,
        }
    }
}

fn surface_modifier(config: SurfaceConfig, source: &Rc<MutableInteractionSource>) -> Modifier {
    let mut m = Modifier::new().background(config.color);
    m = apply_tonal_elevation(m, config.tonal_elevation, config.color);
    if config.shadow_elevation.0 > 0.0 {
        m = m.shadow(config.shadow_elevation, config.shadow_elevation * 0.5);
        m = match config.shape_radii {
            Some(r) => m.shadow_rounded_radii(r),
            None => m.shadow_rounded(config.shape_radius),
        };
    }
    m = match config.shape_radii {
        Some(r) => m.clip_rounded_radii(r),
        None => m.clip_rounded(config.shape_radius),
    }
    .interaction_source(source)
    .then(config.modifier);
    if let Some((w, c)) = config.border {
        m = match config.shape_radii {
            Some(r) => m.border_radii(w, c, r),
            None => m.border(w, c, config.shape_radius),
        };
    }
    if !config.enabled {
        m = m.enabled(false);
    }
    m
}

/// M3 Surface - a basic container with shape, color, elevation, and border.
/// Sets the ContentColor and absolute tonal elevation locals for children.
pub fn Surface(config: SurfaceConfig, content: impl FnOnce() -> View) -> View {
    let sf_source: Rc<MutableInteractionSource> = config
        .interaction_source
        .clone()
        .map(Rc::new)
        .unwrap_or_else(|| remember(MutableInteractionSource::new));
    let content_color = config
        .content_color
        .unwrap_or_else(|| locals::content_color_for(config.color));
    let absolute = locals::absolute_tonal_elevation() + config.tonal_elevation;
    let m = surface_modifier(config, &sf_source)
        .input_blocker()
        .semantics(Semantics::new(Role::Container));
    Box(m.propagate_min_constraints(true))
        .color(content_color)
        .child(locals::with_absolute_tonal_elevation(absolute, || {
            with_content_color(content_color, content)
        }))
}

/// M3 Clickable Surface - Compose `Surface(onClick = ...)` equivalent.
///
/// The painted surface keeps the caller's visual size while the layout slot
/// reserves the minimum interactive size (centered), so a 24dp clickable
/// surface stays 24dp visually and 48dp for touch.
pub fn ClickableSurface(
    on_click: impl Fn() + 'static,
    config: SurfaceConfig,
    content: impl FnOnce() -> View,
) -> View {
    let sf_source: Rc<MutableInteractionSource> = config
        .interaction_source
        .clone()
        .map(Rc::new)
        .unwrap_or_else(|| remember(MutableInteractionSource::new));
    let content_color = config
        .content_color
        .unwrap_or_else(|| locals::content_color_for(config.color));
    let absolute = locals::absolute_tonal_elevation() + config.tonal_elevation;
    let mut m = Modifier::new().background(config.color);
    m = apply_tonal_elevation(m, config.tonal_elevation, config.color);
    if config.shadow_elevation.0 > 0.0 {
        m = m.shadow(config.shadow_elevation, config.shadow_elevation * 0.5);
        m = match config.shape_radii {
            Some(r) => m.shadow_rounded_radii(r),
            None => m.shadow_rounded(config.shape_radius),
        };
    }
    m = match config.shape_radii {
        Some(r) => m.clip_rounded_radii(r),
        None => m.clip_rounded(config.shape_radius),
    }
    .interaction_source(&sf_source)
    .then(config.modifier);
    if let Some((w, c)) = config.border {
        m = match config.shape_radii {
            Some(r) => m.border_radii(w, c, r),
            None => m.border(w, c, config.shape_radius),
        };
    }
    let visual = Box(m.propagate_min_constraints(true))
        .color(content_color)
        .child(locals::with_absolute_tonal_elevation(absolute, || {
            with_content_color(content_color, content)
        }));
    // The click lives on the interactive slot, not only the visual inside it,
    // so the whole minimum-size target responds.
    let mut wrapped = super::util::min_interactive_wrap(visual);
    wrapped.modifier = apply_m3_clickable(
        wrapped.modifier,
        &sf_source,
        content_color,
        config.enabled,
        on_click,
    );
    wrapped
}
