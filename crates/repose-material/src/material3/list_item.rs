#![allow(non_snake_case)]

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use repose_core::*;
use repose_ui::{
    Box, Column, Row, Text, TextStyle, ViewExt,
    anim::{animate_color, animate_f32},
    tint_content,
};

use super::util::{apply_enabled_click, apply_tonal_elevation};
use super::*;

/// Colors for [`ListItem`] -> matches Compose Material3 `ListItemColors` with
/// 4 state groups (default, disabled, selected, dragged) × 6 slots each.
#[derive(Clone, Debug)]
pub struct ListItemColors {
    pub container_color: Color,
    pub headline_color: Color,
    pub supporting_color: Color,
    pub overline_color: Color,
    pub leading_icon_color: Color,
    pub trailing_icon_color: Color,

    pub disabled_container_color: Color,
    pub disabled_headline_color: Color,
    pub disabled_supporting_color: Color,
    pub disabled_overline_color: Color,
    pub disabled_leading_icon_color: Color,
    pub disabled_trailing_icon_color: Color,

    pub selected_container_color: Color,
    pub selected_headline_color: Color,
    pub selected_supporting_color: Color,
    pub selected_overline_color: Color,
    pub selected_leading_icon_color: Color,
    pub selected_trailing_icon_color: Color,

    pub dragged_container_color: Color,
    pub dragged_headline_color: Color,
    pub dragged_supporting_color: Color,
    pub dragged_overline_color: Color,
    pub dragged_leading_icon_color: Color,
    pub dragged_trailing_icon_color: Color,
}

impl ListItemColors {
    pub fn container(&self, enabled: bool, selected: bool, dragged: bool) -> Color {
        if !enabled {
            self.disabled_container_color
        } else if dragged {
            self.dragged_container_color
        } else if selected {
            self.selected_container_color
        } else {
            self.container_color
        }
    }
    pub fn headline(&self, enabled: bool, selected: bool, dragged: bool) -> Color {
        if !enabled {
            self.disabled_headline_color
        } else if dragged {
            self.dragged_headline_color
        } else if selected {
            self.selected_headline_color
        } else {
            self.headline_color
        }
    }
    pub fn supporting(&self, enabled: bool, selected: bool, dragged: bool) -> Color {
        if !enabled {
            self.disabled_supporting_color
        } else if dragged {
            self.dragged_supporting_color
        } else if selected {
            self.selected_supporting_color
        } else {
            self.supporting_color
        }
    }
    pub fn overline(&self, enabled: bool, selected: bool, dragged: bool) -> Color {
        if !enabled {
            self.disabled_overline_color
        } else if dragged {
            self.dragged_overline_color
        } else if selected {
            self.selected_overline_color
        } else {
            self.overline_color
        }
    }
    pub fn leading_icon(&self, enabled: bool, selected: bool, dragged: bool) -> Color {
        if !enabled {
            self.disabled_leading_icon_color
        } else if dragged {
            self.dragged_leading_icon_color
        } else if selected {
            self.selected_leading_icon_color
        } else {
            self.leading_icon_color
        }
    }
    pub fn trailing_icon(&self, enabled: bool, selected: bool, dragged: bool) -> Color {
        if !enabled {
            self.disabled_trailing_icon_color
        } else if dragged {
            self.dragged_trailing_icon_color
        } else if selected {
            self.selected_trailing_icon_color
        } else {
            self.trailing_icon_color
        }
    }
}

impl Default for ListItemColors {
    fn default() -> Self {
        Self {
            container_color: theme().surface,
            headline_color: ListItemDefaults::headline_color(),
            supporting_color: ListItemDefaults::supporting_color(),
            overline_color: ListItemDefaults::overline_color(),
            leading_icon_color: ListItemDefaults::leading_icon_color(),
            trailing_icon_color: ListItemDefaults::trailing_icon_color(),
            disabled_container_color: ListItemDefaults::disabled_container_color(),
            disabled_headline_color: ListItemDefaults::disabled_headline_color(),
            disabled_supporting_color: ListItemDefaults::disabled_supporting_color(),
            disabled_overline_color: ListItemDefaults::disabled_overline_color(),
            disabled_leading_icon_color: ListItemDefaults::disabled_leading_icon_color(),
            disabled_trailing_icon_color: ListItemDefaults::disabled_trailing_icon_color(),
            selected_container_color: ListItemDefaults::selected_container_color(),
            selected_headline_color: ListItemDefaults::selected_headline_color(),
            selected_supporting_color: ListItemDefaults::selected_supporting_color(),
            selected_overline_color: ListItemDefaults::selected_overline_color(),
            selected_leading_icon_color: ListItemDefaults::selected_leading_icon_color(),
            selected_trailing_icon_color: ListItemDefaults::selected_trailing_icon_color(),
            dragged_container_color: ListItemDefaults::dragged_container_color(),
            dragged_headline_color: ListItemDefaults::dragged_headline_color(),
            dragged_supporting_color: ListItemDefaults::dragged_supporting_color(),
            dragged_overline_color: ListItemDefaults::dragged_overline_color(),
            dragged_leading_icon_color: ListItemDefaults::dragged_leading_icon_color(),
            dragged_trailing_icon_color: ListItemDefaults::dragged_trailing_icon_color(),
        }
    }
}

/// Configuration for [`ListItem`].
#[derive(Clone, Debug)]
pub struct ListItemConfig {
    pub modifier: Modifier,
    /// When false, renders disabled colors and suppresses clicks.
    pub enabled: bool,
    pub selected: bool,
    /// Renders the M3 dragged color/elevation roles (e.g. while reordering).
    pub dragged: bool,
    pub colors: ListItemColors,
    pub state_colors: StateColors,
    pub tonal_elevation: Dp,
    /// Additional elevation applied while `dragged` (M3 drag lift, e.g. Level 4).
    pub dragged_elevation: Dp,
    pub shadow_elevation: Dp,
    pub shape_radius: Dp,
    /// Per-corner radii `[TL, TR, BR, BL]`. When set, overrides `shape_radius`.
    pub shape_radii: Option<[Dp; 4]>,
    pub horizontal_padding: Dp,
    pub trailing_padding: Dp,
    pub supporting_font_size: Option<Sp>,
    pub supporting_line_height: Option<Sp>,
    pub supporting_max_lines: Option<usize>,
    pub supporting_ellipsis: bool,
    pub one_line_height: Dp,
    pub two_line_height: Dp,
    pub three_line_height: Dp,
    pub interaction_source: Option<MutableInteractionSource>,
}

impl Default for ListItemConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            enabled: true,
            selected: false,
            dragged: false,
            colors: ListItemColors::default(),
            state_colors: ListItemDefaults::state_colors_default(),
            tonal_elevation: Dp::ZERO,
            dragged_elevation: Dp::ZERO,
            shadow_elevation: Dp::ZERO,
            shape_radius: Dp(4.0),
            shape_radii: None,
            horizontal_padding: ListItemDefaults::HORIZONTAL_PADDING,
            trailing_padding: ListItemDefaults::TRAILING_PADDING,
            supporting_font_size: None,
            supporting_line_height: None,
            supporting_max_lines: None,
            supporting_ellipsis: false,
            one_line_height: ListItemDefaults::ONE_LINE_HEIGHT,
            two_line_height: ListItemDefaults::TWO_LINE_HEIGHT,
            three_line_height: ListItemDefaults::THREE_LINE_HEIGHT,
            interaction_source: None,
        }
    }
}

static LISTITEM_COUNTER: AtomicU64 = AtomicU64::new(0);

/// M3 List Item - a single row in a list with optional leading/trailing content,
/// overline text, and click handling.
pub fn ListItem(
    headline: impl Into<String>,
    supporting_text: Option<String>,
    overline_text: Option<String>,
    leading: Option<View>,
    trailing: Option<View>,
    on_click: Option<Rc<dyn Fn()>>,
    on_long_click: Option<Rc<dyn Fn()>>,
    config: ListItemConfig,
) -> View {
    let th = theme();
    let is_enabled = config.enabled;
    let is_selected = config.selected;
    let is_dragged = config.dragged;
    let c = &config.colors;
    let id = remember(|| LISTITEM_COUNTER.fetch_add(1, Ordering::Relaxed));
    let headline: String = headline.into();
    let spec = th.motion.color;

    let hd_col = animate_color(
        format!("li_hd_{}", id),
        c.headline(is_enabled, is_selected, is_dragged),
        spec,
    );
    let sp_col = animate_color(
        format!("li_sp_{}", id),
        c.supporting(is_enabled, is_selected, is_dragged),
        spec,
    );
    let ol_col = animate_color(
        format!("li_ol_{}", id),
        c.overline(is_enabled, is_selected, is_dragged),
        spec,
    );
    let ld_col = animate_color(
        format!("li_ld_{}", id),
        c.leading_icon(is_enabled, is_selected, is_dragged),
        spec,
    );
    let tr_col = animate_color(
        format!("li_tr_{}", id),
        c.trailing_icon(is_enabled, is_selected, is_dragged),
        spec,
    );
    let bg = animate_color(
        format!("li_bg_{}", id),
        c.container(is_enabled, is_selected, is_dragged),
        spec,
    );

    let between_padding = if on_click.is_some() || on_long_click.is_some() {
        Dp(12.0)
    } else {
        Dp(16.0)
    };
    let measure_icon_w = |v: &Option<View>| -> f32 {
        let Some(view) = v else {
            return 0.0;
        };
        let mut engine = repose_ui::layout::LayoutEngine::new();
        engine
            .intrinsic_size(view, repose_ui::layout::IntrinsicSizeMode::MaxContent)
            .0
    };
    let rtl = locals::text_direction() == locals::TextDirection::Rtl;
    let pad_left = if rtl {
        config.trailing_padding
    } else {
        config.horizontal_padding
    };
    let pad_right = if rtl {
        config.horizontal_padding
    } else {
        config.trailing_padding
    };
    let icon_w = measure_icon_w(&leading) + measure_icon_w(&trailing);

    let li_source: Rc<MutableInteractionSource> = config
        .interaction_source
        .clone()
        .map(Rc::new)
        .unwrap_or_else(|| remember(MutableInteractionSource::new));

    let mut modifier = Modifier::new().fill_max_width().background(bg);
    match config.shape_radii {
        Some(r) => modifier = modifier.clip_rounded_radii(r),
        None => {
            let source = li_source.source();
            let morph = config.shape_radius == Dp(4.0);
            let target = if morph && source.collect_is_pressed() {
                th.shapes.small
            } else if morph && is_dragged {
                th.shapes.large
            } else if morph && is_selected {
                th.shapes.large
            } else if morph && (source.collect_is_focused() || source.collect_is_hovered()) {
                th.shapes.large
            } else if on_click.is_none()
                && on_long_click.is_none()
                && config.shape_radius == Dp(4.0)
            {
                Dp::ZERO
            } else {
                config.shape_radius
            };
            let radius = Dp(animate_f32(
                format!("li_shape_{id}"),
                target.0,
                th.motion.fast_spatial,
            ));
            modifier = modifier.clip_rounded(radius);
        }
    }
    modifier = modifier
        .state_colors(config.state_colors)
        .interaction_source(&li_source)
        .then(config.modifier);

    {
        let dragged_delta = (config.dragged_elevation - config.tonal_elevation)
            .0
            .max(0.0);
        if dragged_delta > 0.0 {
            modifier = modifier.state_elevation(StateElevation {
                default: Dp::ZERO,
                hovered: Dp::ZERO,
                focused: Dp::ZERO,
                pressed: Dp::ZERO,
                dragged: Dp(dragged_delta),
                disabled: Dp::ZERO,
            });
        }
        modifier = apply_tonal_elevation(modifier, config.tonal_elevation, bg);
    }
    if config.shadow_elevation.0 > 0.0 {
        modifier = modifier
            .shadow(config.shadow_elevation, config.shadow_elevation * 0.5)
            .shadow_rounded(config.shape_radius);
    }

    if on_click.is_some() || on_long_click.is_some() {
        modifier = modifier.indication(crate::ripple::ripple(crate::ripple::RippleConfig {
            color: Some(theme().on_surface),
            bounded: true,
            ..Default::default()
        }));
        let click_cb = on_click.clone();
        modifier = apply_enabled_click(modifier, is_enabled, move || {
            if let Some(cb) = &click_cb {
                cb();
            }
        });
        if is_enabled && let Some(cb) = &on_long_click {
            let cb = cb.clone();
            modifier = modifier.on_long_click(move || cb());
        }
    }

    let wrap_icon = |color: Color, v: View| -> View { tint_content(v, color) };

    let supporting_size = config
        .supporting_font_size
        .unwrap_or(th.typography.body_medium.font_size);
    let supporting_line_height = config.supporting_line_height;
    let supporting_max_lines = config.supporting_max_lines;
    let supporting_ellipsis = config.supporting_ellipsis;

    // Line count depends on whether the supporting text wraps, which is only
    // known from the item's real width: compute the children inside layout.
    let mut outer = modifier;
    outer.layout_content = Some(Rc::new(move |viewport, _measure| {
        let avail_text_w = (viewport.x
            - (pad_left + pad_right + between_padding + between_padding)
                .to_px()
                .0
            - icon_w)
            .max(0.0);
        let supporting_multiline = supporting_text.as_ref().is_some_and(|st| {
            let mut measurer = repose_ui::layout::LayoutEngine::new();
            let max_w = avail_text_w.max(1.0);
            let (natural_w, _) = measurer.intrinsic_size(
                &Text(st.clone()).size(supporting_size).single_line(),
                repose_ui::layout::IntrinsicSizeMode::MaxContent,
            );
            natural_w > max_w + 0.5
        });
        let supporting_extra = supporting_multiline || supporting_max_lines.is_some_and(|n| n > 1);
        let line_count = match (overline_text.is_some(), supporting_text.is_some()) {
            (true, true) => 3,
            (true, false) => 2,
            (false, true) if supporting_extra => 3,
            (false, true) => 2,
            (false, false) => 1,
        };
        let min_h = match line_count {
            3 => config.three_line_height,
            2 => config.two_line_height,
            _ => config.one_line_height,
        };
        let top_bottom_padding = match line_count {
            3 => 12.0,
            _ => 8.0,
        };
        let vert_align = if min_h >= config.three_line_height {
            AlignItems::START
        } else {
            AlignItems::CENTER
        };
        let row = Row(Modifier::new()
            .fill_max_width()
            .min_height(min_h)
            .padding_values(PaddingValues {
                left: pad_left,
                right: pad_right,
                top: Dp(top_bottom_padding),
                bottom: Dp(top_bottom_padding),
            })
            .align_items(vert_align))
        .child((
            leading
                .clone()
                .map(|v| {
                    Box(Modifier::new().padding_values(PaddingValues {
                        left: if rtl { between_padding } else { Dp(0.0) },
                        right: if rtl { Dp(0.0) } else { between_padding },
                        top: Dp(0.0),
                        bottom: Dp(0.0),
                    }))
                    .child(wrap_icon(ld_col, v))
                })
                .unwrap_or(Box(Modifier::new())),
            Column(
                Modifier::new()
                    .weight(1.0)
                    .min_width(Dp::ZERO)
                    .justify_content(JustifyContent::CENTER),
            )
            .child((
                overline_text
                    .clone()
                    .map(|ot| {
                        Text(ot)
                            .color(ol_col)
                            .size(th.typography.label_small)
                            .single_line()
                    })
                    .unwrap_or(Box(Modifier::new())),
                Text(headline.clone())
                    .color(hd_col)
                    .size(th.typography.body_large)
                    .single_line()
                    .overflow_ellipsize(),
                supporting_text
                    .clone()
                    .map(|st| {
                        let mut text = Text(st).color(sp_col).size(supporting_size);
                        if let Some(line_height) = supporting_line_height {
                            text = text.line_height(line_height);
                        }
                        if let Some(max_lines) = supporting_max_lines {
                            text = text.max_lines(max_lines);
                        }
                        if supporting_ellipsis {
                            text = text.overflow_ellipsize();
                        }
                        text
                    })
                    .unwrap_or(Box(Modifier::new())),
            )),
            trailing
                .clone()
                .map(|v| {
                    Box(Modifier::new().padding_values(PaddingValues {
                        left: if rtl { Dp(0.0) } else { between_padding },
                        right: if rtl { between_padding } else { Dp(0.0) },
                        top: Dp(0.0),
                        bottom: Dp(0.0),
                    }))
                    .child(wrap_icon(tr_col, v))
                })
                .unwrap_or(Box(Modifier::new())),
        ));
        vec![row]
    }));
    Box(outer)
}

/// M3 Selectable List Item -> single-selection variant with `selected` state and
/// `Role::RadioButton` semantics.
pub fn SelectableListItem(
    headline: impl Into<String>,
    selected: bool,
    supporting_text: Option<String>,
    overline_text: Option<String>,
    leading: Option<View>,
    trailing: Option<View>,
    on_click: Option<Rc<dyn Fn()>>,
    mut config: ListItemConfig,
) -> View {
    config.selected = selected;
    let semantics = Semantics::new(Role::RadioButton).with_selected(selected);
    let mut m = Modifier::new().semantics(semantics);
    m = m.then(config.modifier);
    config.modifier = m;
    ListItem(
        headline,
        supporting_text,
        overline_text,
        leading,
        trailing,
        on_click,
        None,
        config,
    )
}

/// M3 Toggleable List Item -> multi-selection variant with `checked` state and
/// `Role::Checkbox` semantics. Clicking toggles the checked state.
pub fn ToggleableListItem(
    headline: impl Into<String>,
    checked: bool,
    on_checked_change: impl Fn(bool) + 'static,
    supporting_text: Option<String>,
    overline_text: Option<String>,
    leading: Option<View>,
    trailing: Option<View>,
    config: ListItemConfig,
) -> View {
    let mut cfg = config.clone();
    cfg.selected = checked;
    let cb = Rc::new(on_checked_change);
    let cb2 = cb.clone();
    let semantics = Semantics::new(Role::Checkbox).with_checked(checked);
    let mut m = Modifier::new().semantics(semantics);
    m = m.then(cfg.modifier);
    cfg.modifier = m;
    ListItem(
        headline,
        supporting_text,
        overline_text,
        leading,
        trailing,
        Some(Rc::new(move || (cb2)(!checked))),
        None,
        cfg,
    )
}

/// Compute per-index corner radii `[TL, TR, BR, BL]` for a segmented list
/// item: the expressive base shape (extra small) everywhere, with the outer
/// corners of the first and last item overridden by the large container shape.
fn segmented_item_radii(index: usize, count: usize, outer: Dp, inner: Dp) -> [Dp; 4] {
    if count <= 1 {
        [outer, outer, outer, outer]
    } else if index == 0 {
        [outer, outer, inner, inner]
    } else if index == count - 1 {
        [inner, inner, outer, outer]
    } else {
        [inner, inner, inner, inner]
    }
}

/// M3 Segmented List Item -> clickable variant with segmented (per-index) corner radii.
pub fn SegmentedListItem(
    index: usize,
    count: usize,
    headline: impl Into<String>,
    supporting_text: Option<String>,
    overline_text: Option<String>,
    leading: Option<View>,
    trailing: Option<View>,
    on_click: Option<Rc<dyn Fn()>>,
    mut config: ListItemConfig,
) -> View {
    config.shape_radii = Some(segmented_item_radii(
        index,
        count,
        theme().shapes.large,
        theme().shapes.extra_small,
    ));
    ListItem(
        headline,
        supporting_text,
        overline_text,
        leading,
        trailing,
        on_click,
        None,
        config,
    )
}

/// M3 Segmented List Item -> single-selection variant.
pub fn SegmentedSelectableListItem(
    index: usize,
    count: usize,
    headline: impl Into<String>,
    selected: bool,
    supporting_text: Option<String>,
    overline_text: Option<String>,
    leading: Option<View>,
    trailing: Option<View>,
    on_click: Option<Rc<dyn Fn()>>,
    mut config: ListItemConfig,
) -> View {
    config.selected = selected;
    config.shape_radii = Some(segmented_item_radii(
        index,
        count,
        theme().shapes.large,
        theme().shapes.extra_small,
    ));
    let mut m = Modifier::new().semantics(Semantics::new(Role::RadioButton));
    m = m.then(config.modifier);
    config.modifier = m;
    ListItem(
        headline,
        supporting_text,
        overline_text,
        leading,
        trailing,
        on_click,
        None,
        config,
    )
}

/// M3 Segmented List Item -> multi-selection (toggleable) variant.
pub fn SegmentedToggleableListItem(
    index: usize,
    count: usize,
    headline: impl Into<String>,
    checked: bool,
    on_checked_change: impl Fn(bool) + 'static,
    supporting_text: Option<String>,
    overline_text: Option<String>,
    leading: Option<View>,
    trailing: Option<View>,
    config: ListItemConfig,
) -> View {
    let mut cfg = config.clone();
    cfg.selected = checked;
    cfg.shape_radii = Some(segmented_item_radii(
        index,
        count,
        theme().shapes.large,
        theme().shapes.extra_small,
    ));
    let cb2 = Rc::new(on_checked_change);
    let mut m = Modifier::new().semantics(Semantics::new(Role::Checkbox));
    m = m.then(cfg.modifier);
    cfg.modifier = m;
    ListItem(
        headline,
        supporting_text,
        overline_text,
        leading,
        trailing,
        Some(Rc::new(move || (cb2)(!checked))),
        None,
        cfg,
    )
}
