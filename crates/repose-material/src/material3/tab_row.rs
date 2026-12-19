#![allow(non_snake_case)]

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use repose_core::*;
use repose_ui::{
    Box, Column, Row, Text, TextStyle, ViewExt,
    anim::{animate_color_directional, animate_f32_from},
    textfield::{TextMeasureConfig, measure_text},
    tint_content,
};

use super::util::apply_m3_clickable;
use super::*;

/// A single tab definition for use with `TabRow`.
pub struct Tab {
    pub label: String,
    /// Arbitrary label content, used instead of `label` when set
    /// (Compose `text` slot).
    pub label_view: Option<View>,
    pub icon: Option<View>,
    pub on_click: Rc<dyn Fn()>,
    pub enabled: bool,
    pub interaction_source: Option<MutableInteractionSource>,
}

/// Configuration for [`TabRow`].
#[derive(Clone, Debug)]
pub struct TabRowConfig {
    pub modifier: Modifier,
    pub container_color: Color,
    pub selected_content_color: Color,
    pub unselected_content_color: Color,
    pub indicator_color: Color,
    pub height: Dp,
    pub indicator_height: Dp,
    /// Optional custom indicator replacing the built-in sliding pill.
    pub indicator: Option<View>,
    /// Optional custom divider replacing the hairline.
    pub divider: Option<View>,
}

impl Default for TabRowConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            container_color: TabDefaults::container_color(),
            selected_content_color: TabDefaults::selected_content_color(),
            unselected_content_color: TabDefaults::unselected_content_color(),
            indicator_color: TabDefaults::indicator_color(),
            height: TabDefaults::HEIGHT,
            indicator_height: TabDefaults::INDICATOR_HEIGHT,
            indicator: None,
            divider: None,
        }
    }
}

static TABROW_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy)]
enum IndicatorWidth {
    Tab,
    Content,
}

fn content_width_px(label: &str, style_px: f32, has_icon: bool) -> f32 {
    let ambient = repose_core::locals::text_style();
    let cfg = TextMeasureConfig {
        font_family: repose_core::locals::font_family_default().or(Some("sans-serif")),
        // Tab labels use titleSmall (Medium); the ambient body style must
        // not change the measured width.
        font_weight: 500,
        font_style: ambient.as_ref().and_then(|s| s.font_style).unwrap_or(0),
        letter_spacing: ambient
            .as_ref()
            .map(|s| s.letter_spacing.to_px().0)
            .unwrap_or(0.0),
        ..Default::default()
    };
    let metrics = measure_text(label, style_px, cfg);
    let text = metrics.content_width();
    let icon = if has_icon { Dp(24.0).to_px().0 } else { 0.0 };
    text.max(icon).max(Dp(24.0).to_px().0)
}

fn tab_content_width(tab: &Tab, style_px: f32) -> f32 {
    match &tab.label_view {
        Some(view) => {
            let mut engine = repose_ui::layout::LayoutEngine::new();
            let (width, _) =
                engine.intrinsic_size(view, repose_ui::layout::IntrinsicSizeMode::MaxContent);
            let icon = if tab.icon.is_some() {
                Dp(24.0).to_px().0
            } else {
                0.0
            };
            width.max(icon).max(Dp(24.0).to_px().0)
        }
        None => content_width_px(&tab.label, style_px, tab.icon.is_some()),
    }
}

fn tab_cell(
    row_id: u64,
    index: usize,
    tab: Tab,
    selected: bool,
    config: &TabRowConfig,
    fill: bool,
    min_width: Option<Dp>,
    width_state: Mutable<f32>,
) -> View {
    let th = theme();
    let color = animate_color_directional(
        format!("tab_clr_{}_{}", row_id, index),
        if selected {
            config.selected_content_color
        } else {
            config.unselected_content_color
        },
        selected,
        th.motion.default_effects,
        th.motion.fast_effects,
    );
    let cb = tab.on_click.clone();
    let tab_source: Rc<MutableInteractionSource> = tab
        .interaction_source
        .clone()
        .map(Rc::new)
        .unwrap_or_else(|| remember(MutableInteractionSource::new));

    let mut tab_m = Modifier::new()
        .fill_max_height()
        .align_items(AlignItems::CENTER)
        .justify_content(JustifyContent::CENTER)
        .state_colors(StateColors {
            default: Color::TRANSPARENT,
            hovered: Color::TRANSPARENT,
            focused: Color::TRANSPARENT,
            pressed: Color::TRANSPARENT,
            dragged: Color::TRANSPARENT,
            disabled: Color::TRANSPARENT,
        })
        .on_size_changed({
            let width = width_state.clone();
            move |size| width.set_neq(size.x)
        })
        .semantics(
            Semantics::new(Role::Tab)
                .with_label(&tab.label)
                .with_selected(selected),
        );
    if fill {
        tab_m = tab_m.weight(1.0);
    }
    if let Some(w) = min_width {
        tab_m = tab_m.min_width(w);
    }

    tab_m = apply_m3_clickable(
        tab_m,
        &tab_source,
        config.selected_content_color,
        tab.enabled,
        move || cb(),
    );

    let gap = if tab.icon.is_some() && (!tab.label.is_empty() || tab.label_view.is_some()) {
        Dp(4.0)
    } else {
        Dp::ZERO
    };
    Column(tab_m.gap(gap)).child((
        tab.icon
            .map(|icon| tint_content(icon, color))
            .unwrap_or(Box(Modifier::new())),
        match tab.label_view {
            Some(view) => with_content_color(color, || view),
            None => Text(tab.label)
                .color(color)
                .size(th.typography.title_small)
                .font_weight(FontWeight::MEDIUM)
                .single_line(),
        },
    ))
}

fn tab_divider() -> View {
    Box(Modifier::new()
        .absolute()
        .inset(Some(Dp::ZERO), None, Some(Dp::ZERO), Some(Dp::ZERO))
        .height(Dp(1.0))
        .background(theme().outline_variant))
}

fn indicator_view(
    row_id: u64,
    left_px: f32,
    width_px: f32,
    config: &TabRowConfig,
    mode: IndicatorWidth,
) -> View {
    if width_px <= 1.0 {
        return Box(Modifier::new());
    }
    let spec = theme().motion.default_spatial;
    let left = animate_f32_from(format!("tab_ind_x_{row_id}"), left_px, left_px, spec);
    let width = animate_f32_from(format!("tab_ind_w_{row_id}"), width_px, width_px, spec);
    let offset = Some(Px(left).to_dp());
    let rtl = locals::text_direction() == locals::TextDirection::Rtl;
    let modifier = Modifier::new()
        .absolute()
        .inset(
            if rtl { None } else { offset },
            None,
            if rtl { offset } else { None },
            Some(Dp::ZERO),
        )
        .width(Px(width.max(0.0)).to_dp())
        .height(config.indicator_height)
        .background(config.indicator_color);
    Box(match mode {
        IndicatorWidth::Content => modifier.clip_rounded(TabDefaults::INDICATOR_CORNER),
        IndicatorWidth::Tab => modifier,
    })
}

fn indicator_geometry(
    cells: &[f32],
    content_widths: &[f32],
    selected: usize,
    mode: IndicatorWidth,
) -> (f32, f32) {
    if cells.is_empty() {
        return (0.0, 0.0);
    }
    let i = selected.min(cells.len() - 1);
    let cell = cells[i].max(1.0);
    let width = match mode {
        IndicatorWidth::Tab => cell,
        IndicatorWidth::Content => content_widths.get(i).copied().unwrap_or(cell).min(cell),
    };
    let left: f32 = cells.iter().take(i).sum::<f32>() + (cell - width) / 2.0;
    (left, width)
}

/// M3 Tab Row. A single indicator slides and resizes between tabs, matching Compose.
pub fn TabRow(selected_index: usize, tabs: Vec<Tab>, config: TabRowConfig) -> View {
    fixed_tab_row(selected_index, tabs, config, IndicatorWidth::Content)
}

fn fixed_tab_row(
    selected_index: usize,
    tabs: Vec<Tab>,
    config: TabRowConfig,
    mode: IndicatorWidth,
) -> View {
    let th = theme();
    let id = remember(|| TABROW_COUNTER.fetch_add(1, Ordering::Relaxed));
    let label_size = th.typography.title_small.font_size;
    let content_widths: Vec<f32> = tabs
        .iter()
        .map(|tab| tab_content_width(tab, label_size.to_px().0))
        .collect();
    let row_height = if tabs
        .iter()
        .any(|tab| tab.icon.is_some() && (!tab.label.is_empty() || tab.label_view.is_some()))
    {
        Dp(72.0)
    } else {
        config.height
    };

    let widths: Vec<Mutable<f32>> = (0..tabs.len())
        .map(|i| remember_mutable_with_key(format!("tab_w_{}_{}", id, i), || 0.0f32))
        .collect();

    let children: Vec<View> = tabs
        .into_iter()
        .enumerate()
        .map(|(i, tab)| {
            tab_cell(
                *id,
                i,
                tab,
                i == selected_index,
                &config,
                true,
                None,
                widths[i].clone(),
            )
        })
        .collect();
    let divider = config.divider.clone().unwrap_or_else(tab_divider);
    let custom_indicator = config.indicator.clone();
    let indicator_config = config.clone();
    let indicator_content_widths = content_widths.clone();
    let count = children.len().max(1);
    // The indicator is computed inside layout, where the row width is known:
    // weight(1.0) makes every cell exactly viewport / count, so there is no
    // frame-1 guess from the window width.
    let mut indicator_slot_m = Modifier::new()
        .absolute()
        .inset(
            Some(Dp::ZERO),
            Some(Dp::ZERO),
            Some(Dp::ZERO),
            Some(Dp::ZERO),
        )
        .hit_passthrough();
    indicator_slot_m.layout_content = Some(Rc::new(move |viewport, _| {
        let cell = viewport.x / count as f32;
        let cells = vec![cell; count];
        let (left, width) =
            indicator_geometry(&cells, &indicator_content_widths, selected_index, mode);
        vec![
            custom_indicator
                .clone()
                .unwrap_or_else(|| indicator_view(*id, left, width, &indicator_config, mode)),
        ]
    }));

    Row(Modifier::new()
        .fill_max_width()
        .height(row_height)
        .background(config.container_color)
        .then(config.modifier)
        .semantics(Semantics::new(Role::Container).with_selectable_group()))
    .with_children(children)
    .child((
        Box(Modifier::new()
            .absolute()
            .inset(Some(Dp::ZERO), None, Some(Dp::ZERO), Some(Dp::ZERO))
            .height(divider_height(&divider))
            .hit_passthrough())
        .child(divider),
        Box(indicator_slot_m),
    ))
}

/// Rows place the divider as a bottom hairline regardless of the view's own
/// sizing, so the overlay gives it the row width and its natural height.
fn divider_height(divider: &View) -> Dp {
    let mut engine = repose_ui::layout::LayoutEngine::new();
    let (_, h) = engine.intrinsic_size(divider, repose_ui::layout::IntrinsicSizeMode::MaxContent);
    Px(h).to_dp()
}

pub fn PrimaryTabRow(selected_index: usize, tabs: Vec<Tab>, config: TabRowConfig) -> View {
    TabRow(selected_index, tabs, config)
}

pub fn SecondaryTabRow(selected_index: usize, tabs: Vec<Tab>, mut config: TabRowConfig) -> View {
    let th = theme();
    if config.selected_content_color == TabDefaults::selected_content_color() {
        config.selected_content_color = th.on_surface;
    }
    fixed_tab_row(selected_index, tabs, config, IndicatorWidth::Tab)
}

#[derive(Clone, Debug)]
pub struct ScrollableTabRowConfig {
    pub modifier: Modifier,
    pub container_color: Color,
    pub selected_content_color: Color,
    pub unselected_content_color: Color,
    pub indicator_color: Color,
    pub height: Dp,
    pub indicator_height: Dp,
    pub min_tab_width: Dp,
    pub edge_padding: Dp,
    pub indicator: Option<View>,
    pub divider: Option<View>,
}

impl Default for ScrollableTabRowConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            container_color: TabDefaults::container_color(),
            selected_content_color: TabDefaults::selected_content_color(),
            unselected_content_color: TabDefaults::unselected_content_color(),
            indicator_color: TabDefaults::indicator_color(),
            height: TabDefaults::HEIGHT,
            indicator_height: TabDefaults::INDICATOR_HEIGHT,
            min_tab_width: Dp(90.0),
            edge_padding: Dp(52.0),
            indicator: None,
            divider: None,
        }
    }
}

struct TabScroll {
    selected: Option<usize>,
    last_target: Option<f32>,
    last_offset: f32,
    motion: AnimatedValue<f32>,
}

impl TabScroll {
    fn center(&mut self, scroll: &HorizontalScrollState, selected: usize, target: f32) {
        let offset = scroll.get();
        let manual = self.selected.is_some() && (offset - self.last_offset).abs() > 0.01;
        if manual {
            self.motion.snap_to(offset);
            self.last_target = Some(target);
        } else if self.selected != Some(selected) || self.last_target != Some(target) {
            self.selected = Some(selected);
            self.last_target = Some(target);
            scroll.cancel_fling();
            let velocity = self.motion.current_velocity();
            self.motion.snap_to(offset);
            self.motion.set_target_with_velocity_value(target, velocity);
        }
        if self.motion.is_animating() {
            if self.motion.update() {
                request_frame();
            }
            scroll.set_offset(*self.motion.get());
        }
        self.last_offset = scroll.get();
    }
}

pub fn ScrollableTabRow(
    selected_index: usize,
    tabs: Vec<Tab>,
    mut config: ScrollableTabRowConfig,
) -> View {
    if config.unselected_content_color == TabDefaults::unselected_content_color() {
        config.unselected_content_color = config.selected_content_color;
    }
    let th = theme();
    let id = remember(|| TABROW_COUNTER.fetch_add(1, Ordering::Relaxed));
    let scroll: Rc<HorizontalScrollState> =
        remember_with_key(format!("stab_scroll_{id}"), HorizontalScrollState::new);
    let viewport = remember_mutable_with_key(format!("stab_vp_{id}"), || 0.0f32);

    let label_size = th.typography.title_small.font_size;
    let content_widths: Vec<f32> = tabs
        .iter()
        .map(|tab| tab_content_width(tab, label_size.to_px().0))
        .collect();
    let widths: Vec<Mutable<f32>> = (0..tabs.len())
        .map(|i| remember_mutable_with_key(format!("stab_w_{}_{}", id, i), || 0.0f32))
        .collect();
    let min_tab_px = config.min_tab_width.to_px().0.max(1.0);
    let cells: Vec<f32> = widths
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let v = *w.get();
            if v > 0.5 {
                v
            } else {
                min_tab_px.max(content_widths.get(i).copied().unwrap_or(0.0))
            }
        })
        .collect();
    let (left, width) = indicator_geometry(
        &cells,
        &content_widths,
        selected_index,
        IndicatorWidth::Content,
    );
    let edge_px = config.edge_padding.to_px().0;
    let row_height = if tabs
        .iter()
        .any(|tab| tab.icon.is_some() && (!tab.label.is_empty() || tab.label_view.is_some()))
    {
        Dp(72.0)
    } else {
        config.height
    };

    let total: f32 = cells.iter().sum::<f32>() + edge_px * 2.0;
    let vp = *viewport.get();
    let centering = remember_state_with_key(format!("stab_off_{id}"), || TabScroll {
        selected: None,
        last_target: None,
        last_offset: 0.0,
        motion: AnimatedValue::new(0.0, th.motion.default_spatial),
    });
    if vp > 0.0 && selected_index < cells.len() && cells.iter().all(|v| *v > 0.0) {
        let center = edge_px + left + width * 0.5;
        let center = if locals::text_direction() == locals::TextDirection::Rtl {
            total - center
        } else {
            center
        };
        let target = (center - vp / 2.0).clamp(0.0, (total - vp).max(0.0));
        centering
            .borrow_mut()
            .center(&scroll, selected_index, target);
    }

    let base = TabRowConfig {
        modifier: Modifier::new(),
        container_color: config.container_color,
        selected_content_color: config.selected_content_color,
        unselected_content_color: config.unselected_content_color,
        indicator_color: config.indicator_color,
        height: row_height,
        indicator_height: config.indicator_height,
        indicator: None,
        divider: None,
    };
    let mut children: Vec<View> = tabs
        .into_iter()
        .enumerate()
        .map(|(i, tab)| {
            tab_cell(
                *id,
                i,
                tab,
                i == selected_index,
                &base,
                false,
                Some(config.min_tab_width),
                widths[i].clone(),
            )
        })
        .collect();
    let divider = config.divider.clone().unwrap_or_else(tab_divider);
    let indicator = config.indicator.clone().unwrap_or_else(|| {
        indicator_view(*id, left + edge_px, width, &base, IndicatorWidth::Content)
    });

    // Edge padding as spacers keeps the tab row's content box equal to the
    // full scrolled width, so the divider and indicator overlay the whole row
    // (Compose places them in the scrolled layout, not between tabs).
    let mut row_children: Vec<View> = Vec::with_capacity(children.len() + 4);
    row_children.push(Box(Modifier::new().width(config.edge_padding)));
    row_children.extend(children);
    row_children.push(Box(Modifier::new().width(config.edge_padding)));
    row_children.push(
        Box(Modifier::new()
            .absolute()
            .inset(Some(Dp::ZERO), None, Some(Dp::ZERO), Some(Dp::ZERO))
            .height(divider_height(&divider))
            .hit_passthrough())
        .child(divider),
    );
    row_children.push(
        Box(Modifier::new()
            .absolute()
            .inset(
                Some(Dp::ZERO),
                Some(Dp::ZERO),
                Some(Dp::ZERO),
                Some(Dp::ZERO),
            )
            .content_alignment(Alignment::BottomStart)
            .hit_passthrough())
        .child(indicator),
    );

    let row = Row(Modifier::new()
        .fill_max_height()
        .background(config.container_color)
        .semantics(Semantics::new(Role::Container).with_selectable_group()))
    .with_children(row_children);

    repose_ui::scroll::HorizontalScrollArea(
        Modifier::new()
            .fill_max_width()
            .height(row_height)
            .then(config.modifier)
            .on_size_changed({
                let vp = viewport.clone();
                move |size| vp.set_neq(size.x)
            }),
        scroll,
        row,
    )
}

/// M3 Expressive `LeadingIconTab`: an icon leading a label.
pub fn LeadingIconTab(
    icon: View,
    label: impl Into<String>,
    selected: bool,
    on_click: impl Fn() + 'static,
    config: TabRowConfig,
) -> View {
    let th = theme();
    let label: String = label.into();
    let color = if selected {
        config.selected_content_color
    } else {
        config.unselected_content_color
    };
    let source: Rc<MutableInteractionSource> = remember(MutableInteractionSource::new);
    let cb = Rc::new(on_click);
    let mut m = Modifier::new()
        .fill_max_height()
        .padding_values(PaddingValues {
            left: Dp(16.0),
            right: Dp(16.0),
            top: Dp(0.0),
            bottom: Dp(0.0),
        })
        .align_items(AlignItems::CENTER)
        .justify_content(JustifyContent::CENTER);
    m = apply_m3_clickable(m, &source, color, true, {
        let cb = cb.clone();
        move || cb()
    });
    Row(m.gap(Dp(8.0)))
        .child((
            tint_content(icon, color),
            Text(label.clone())
                .color(color)
                .size(th.typography.title_small)
                .single_line(),
        ))
        .semantics(
            Semantics::new(Role::Tab)
                .with_label(label)
                .with_selected(selected),
        )
}

/// Primary scrollable tab row (M3 Expressive alias of [`ScrollableTabRow`]).
pub fn PrimaryScrollableTabRow(
    selected_index: usize,
    tabs: Vec<Tab>,
    config: ScrollableTabRowConfig,
) -> View {
    ScrollableTabRow(selected_index, tabs, config)
}

/// Secondary scrollable tab row (M3 Expressive alias of [`ScrollableTabRow`]).
pub fn SecondaryScrollableTabRow(
    selected_index: usize,
    tabs: Vec<Tab>,
    mut config: ScrollableTabRowConfig,
) -> View {
    if config.selected_content_color == TabDefaults::selected_content_color() {
        config.selected_content_color = theme().on_surface;
    }
    ScrollableTabRow(selected_index, tabs, config)
}
