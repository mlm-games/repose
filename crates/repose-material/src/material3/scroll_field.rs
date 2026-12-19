#![allow(non_snake_case)]

use std::rc::Rc;

use repose_core::*;
use repose_ui::{Box, Column, TextStyle, ViewExt};

use super::*;

/// State of a [`ScrollField`] wheel (Compose `ScrollFieldState`).
pub struct ScrollFieldState {
    item_count: usize,
    selected: Signal<usize>,
    target: Signal<usize>,
}

impl ScrollFieldState {
    pub fn new(item_count: usize, index: usize) -> Rc<Self> {
        let count = item_count.max(1);
        let index = index.min(count - 1);
        Rc::new(Self {
            item_count: count,
            selected: signal(index),
            target: signal(index),
        })
    }

    pub fn item_count(&self) -> usize {
        self.item_count
    }

    pub fn selected_option(&self) -> usize {
        self.selected.get()
    }

    /// Option the wheel is moving to (Compose `targetOption`).
    pub fn target_option(&self) -> usize {
        self.target.get()
    }

    pub fn is_scroll_in_progress(&self) -> bool {
        self.selected.get() != self.target.get()
    }

    /// Jump to an option (Compose `scrollToOption`).
    pub fn scroll_to_option(&self, option: usize) {
        let option = option.min(self.item_count.saturating_sub(1));
        self.target.set(option);
        self.selected.set(option);
    }

    /// Same as [`scroll_to_option`](Self::scroll_to_option); the wheel
    /// animates its slide from the selection change.
    pub fn animate_scroll_to_option(&self, option: usize) {
        self.scroll_to_option(option);
    }
}

/// Configuration for [`ScrollField`].
#[derive(Clone)]
pub struct ScrollFieldConfig {
    pub modifier: Modifier,
    pub enabled: bool,
    pub item_height: Dp,
    /// Rows shown at once; the middle one is selected.
    pub visible_items: usize,
    pub selected_color: Color,
    pub unselected_color: Color,
    pub divider_color: Color,
    pub on_option_change: Option<Rc<dyn Fn(usize)>>,
}

impl std::fmt::Debug for ScrollFieldConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScrollFieldConfig")
            .field("modifier", &self.modifier)
            .field("enabled", &self.enabled)
            .field("item_height", &self.item_height)
            .field("visible_items", &self.visible_items)
            .field("selected_color", &self.selected_color)
            .field("unselected_color", &self.unselected_color)
            .field("divider_color", &self.divider_color)
            .field("on_option_change", &self.on_option_change.is_some())
            .finish()
    }
}

impl Default for ScrollFieldConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            enabled: true,
            item_height: Dp(36.0),
            visible_items: 3,
            selected_color: theme().on_surface,
            unselected_color: theme().on_surface_variant,
            divider_color: theme().outline_variant,
            on_option_change: None,
        }
    }
}

/// Scrollable value wheel used by the time picker (Compose `ScrollField`).
///
/// The value in the middle row is selected; clicking a row selects it and the
/// mouse wheel steps the selection.
pub fn ScrollField(
    state: Rc<ScrollFieldState>,
    config: ScrollFieldConfig,
    item: impl Fn(usize, bool, bool) -> View + 'static,
) -> View {
    let count = state.item_count();
    let selected = state.selected_option();
    let visible = config.visible_items.max(1);
    let half = (visible - 1) / 2;
    let item_height = config.item_height;
    let enabled = config.enabled;
    let selected_color = config.selected_color;
    let unselected_color = config.unselected_color;
    let change = config.on_option_change.clone();

    let rows: Vec<View> = (0..visible)
        .map(|row| {
            let offset = row as i32 - half as i32;
            let value_index = (selected as i32 + offset).rem_euclid(count as i32) as usize;
            let is_selected = offset == 0;
            let alpha = 1.0 - offset.abs() as f32 / (half as f32 + 1.0);
            let color = if is_selected {
                selected_color
            } else {
                unselected_color
            };
            let view = item(value_index, is_selected, enabled);
            let st = state.clone();
            let change = change.clone();
            let mut row_m = Modifier::new()
                .fill_max_width()
                .height(item_height)
                .alpha(alpha)
                .align_items(AlignItems::CENTER)
                .justify_content(JustifyContent::CENTER);
            row_m = super::util::apply_enabled_click(row_m, enabled, move || {
                st.scroll_to_option(value_index);
                if let Some(cb) = &change {
                    cb(value_index);
                }
            });
            Box(row_m).child(with_content_color(color, move || view))
        })
        .collect();

    let scroll_state = state.clone();
    Column(
        config
            .modifier
            .height(item_height * visible as f32)
            .on_scroll(move |d: Vec2| {
                if !enabled {
                    return d;
                }
                // Positive d.y is wheel-down, which advances like Compose's
                // vertical pager.
                if d.y.abs() > 0.5 {
                    let current = scroll_state.selected_option();
                    let next = if d.y > 0.0 {
                        (current + 1) % count
                    } else {
                        (current + count - 1) % count
                    };
                    scroll_state.scroll_to_option(next);
                }
                d
            }),
    )
    .child((
        Box(Modifier::new()
            .absolute()
            .fill_max_width()
            .height(Dp(1.0))
            .inset(None, Some(item_height * half as f32), None, None)
            .background(config.divider_color)
            .hit_passthrough())
        .child(Box(Modifier::new())),
        Box(Modifier::new()
            .absolute()
            .fill_max_width()
            .height(Dp(1.0))
            .inset(None, Some(item_height * (half as f32 + 1.0)), None, None)
            .background(config.divider_color)
            .hit_passthrough())
        .child(Box(Modifier::new())),
    ))
    .with_children(rows)
}
