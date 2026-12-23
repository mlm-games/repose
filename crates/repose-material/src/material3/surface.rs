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
    let mut m = surface_modifier(config, &sf_source).input_blocker();
    m.semantics
        .get_or_insert_with(|| Semantics::new(Role::Container));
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
    interactive_surface(
        config,
        &sf_source,
        content,
        move |m, source, color, enabled| apply_m3_clickable(m, source, color, enabled, on_click),
    )
}

/// M3 Selectable Surface - Compose `Surface(selected, onClick = ...)`.
pub fn SelectableSurface(
    selected: bool,
    on_click: impl Fn() + 'static,
    config: SurfaceConfig,
    content: impl FnOnce() -> View,
) -> View {
    let sf_source: Rc<MutableInteractionSource> = config
        .interaction_source
        .clone()
        .map(Rc::new)
        .unwrap_or_else(|| remember(MutableInteractionSource::new));
    interactive_surface(
        config,
        &sf_source,
        content,
        move |m, source, color, enabled| {
            let mut m = apply_m3_clickable(m, source, color, enabled, on_click);
            m.semantics.get_or_insert_with(Default::default).selected = Some(selected);
            m
        },
    )
}

/// M3 Toggleable Surface - Compose `Surface(checked, onCheckedChange = ...)`.
pub fn ToggleableSurface(
    checked: bool,
    on_checked_change: impl Fn(bool) + 'static,
    config: SurfaceConfig,
    content: impl FnOnce() -> View,
) -> View {
    let sf_source: Rc<MutableInteractionSource> = config
        .interaction_source
        .clone()
        .map(Rc::new)
        .unwrap_or_else(|| remember(MutableInteractionSource::new));
    interactive_surface(
        config,
        &sf_source,
        content,
        move |m, source, color, enabled| {
            let mut m = apply_m3_clickable(m, source, color, enabled, {
                let cb = on_checked_change;
                move || cb(!checked)
            });
            m.semantics.get_or_insert_with(Default::default).checked = Some(checked);
            m
        },
    )
}

fn interactive_surface(
    config: SurfaceConfig,
    sf_source: &Rc<MutableInteractionSource>,
    content: impl FnOnce() -> View,
    interact: impl FnOnce(Modifier, &Rc<MutableInteractionSource>, Color, bool) -> Modifier,
) -> View {
    let content_color = config
        .content_color
        .unwrap_or_else(|| locals::content_color_for(config.color));
    let absolute = locals::absolute_tonal_elevation() + config.tonal_elevation;
    let enabled = config.enabled && !config.modifier.disabled;
    let mut visual = surface_modifier(config, sf_source);
    let mut semantic = visual.semantics.take().unwrap_or_default();
    semantic.enabled &= enabled;
    let mut target = Modifier::new().semantics(semantic);
    target.focusable = visual.focusable.take();
    target.focus_requester = visual.focus_requester.take();
    target.on_focus_changed = visual.on_focus_changed.take();
    target.on_long_click = visual.on_long_click.take();
    target.on_double_click = visual.on_double_click.take();
    target.click = true;
    target = interact(target, sf_source, content_color, enabled);
    visual.click = visual.on_click.is_some();
    let indication = target.indication.take();
    if enabled {
        visual.indication = indication;
    }
    let visual = Box(visual.propagate_min_constraints(true))
        .color(content_color)
        .child(locals::with_absolute_tonal_elevation(absolute, || {
            with_content_color(content_color, content)
        }));
    // The click lives on the interactive slot, not only the visual inside it,
    // so the whole minimum-size target responds.
    super::util::min_interactive_wrap(visual).modifier(target)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use repose_ui_test::UiTest;

    use super::*;

    #[test]
    fn a_selectable_surface_reports_selection_and_clicks() {
        let clicks = Rc::new(Cell::new(0));
        let counter = clicks.clone();
        let ui = UiTest::new((200, 200), move || {
            let counter = counter.clone();
            SelectableSurface(
                true,
                move || counter.set(counter.get() + 1),
                SurfaceConfig {
                    modifier: Modifier::new().test_tag("surface"),
                    ..Default::default()
                },
                || Box(Modifier::new().size(Dp(50.0), Dp(50.0))),
            )
        });
        ui.advance_frames(2);
        assert!(
            ui.frame()
                .semantics_nodes
                .iter()
                .any(|node| node.selected == Some(true)),
            "selected state exposed"
        );
        ui.on_node_with_tag("surface").perform_click();
        assert_eq!(clicks.get(), 1, "click reported");
    }

    #[test]
    fn a_toggleable_surface_reports_checked_and_toggles() {
        let toggled = Rc::new(Cell::new(None::<bool>));
        let sink = toggled.clone();
        let ui = UiTest::new((200, 200), move || {
            let sink = sink.clone();
            ToggleableSurface(
                false,
                move |value| sink.set(Some(value)),
                SurfaceConfig {
                    modifier: Modifier::new().test_tag("surface"),
                    ..Default::default()
                },
                || Box(Modifier::new().size(Dp(50.0), Dp(50.0))),
            )
        });
        ui.advance_frames(2);
        assert!(
            ui.frame()
                .semantics_nodes
                .iter()
                .any(|node| node.checked == Some(false)),
            "checked state exposed"
        );
        ui.on_node_with_tag("surface").perform_click();
        assert_eq!(
            toggled.get(),
            Some(true),
            "the toggle reports its next value"
        );
    }
}
