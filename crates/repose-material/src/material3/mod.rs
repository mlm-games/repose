#![allow(non_snake_case)]

mod util;

pub mod advbuttons;
mod app_bar;
mod badge;
mod bottom_sheet;
mod buttons;
mod card;
mod carousel;
mod chips;
mod date_picker;
pub mod defaults;
pub mod dialog;
mod divider;
mod dropdown_menu;
mod fab;
mod icon_button;
mod l10n;
mod label;
mod list_item;
mod material_shapes;
mod nav_bar;
mod nav_drawer;
mod nav_rail;
mod navigation_suite;
mod progress;
mod pull_to_refresh;
mod scaffold;
mod scroll_field;
mod scrollbar;
mod search_bar;
mod segmented_button;
mod selection;
mod slider;
mod snackbar;
mod surface;
mod swipe;
mod tab_row;
mod text_field;
mod time_picker;
mod tooltip;

pub use advbuttons::*;
pub use app_bar::*;
pub use badge::*;
pub use bottom_sheet::*;
pub use buttons::*;
pub use card::*;
pub use carousel::*;
pub use chips::*;
pub use date_picker::*;
pub use defaults::*;
pub use dialog::*;
pub use divider::*;
pub use dropdown_menu::*;
pub use fab::*;
pub use icon_button::*;
pub use label::*;
pub use list_item::*;
pub use material_shapes::*;
pub use nav_bar::*;
pub use nav_drawer::*;
pub use nav_rail::*;
pub use navigation_suite::*;
pub use progress::*;
pub use pull_to_refresh::*;
pub use scaffold::*;
pub use scroll_field::*;
pub use scrollbar::*;
pub use search_bar::*;
pub use segmented_button::*;
pub use selection::*;
pub use slider::*;
pub use snackbar::*;
pub use surface::*;
pub use swipe::*;
pub use tab_row::*;
pub use text_field::*;
pub use time_picker::*;
pub use tooltip::*;

use repose_core::{
    Dp, FlexDirection, FlexWrap, JustifyContent, Modifier, PaddingValues, Theme, View,
    with_local_indication, with_theme,
};
use repose_ui::{Box, Column, Row, ViewExt};

use crate::ripple::default_ripple;

/// Wrap a subtree with a `Theme` and install the default M3 ripple indication.
///
/// Mirrors Compose's Material theme: it provides `LocalIndication` so plain
/// `.clickable()` surfaces receive a ripple with no per-component wiring.
pub fn MaterialTheme(theme: Theme, content: impl FnOnce() -> View) -> View {
    let body_large = theme.typography.body_large;
    let selection = repose_core::locals::TextSelectionColors {
        handle: theme.colors.primary,
        background: theme.colors.primary.with_alpha_f32(0.4),
    };
    with_theme(theme, || {
        repose_core::locals::with_text_selection_colors(selection, || {
            repose_core::locals::with_text_style(
                repose_core::TextStyle {
                    font_size: body_large.font_size,
                    font_weight: Some(body_large.font_weight),
                    line_height: body_large.line_height,
                    letter_spacing: body_large.letter_spacing,
                    ..Default::default()
                },
                || with_material_indication(content),
            )
        })
    })
}

/// Install the default M3 ripple indication (`LocalIndication`) for a subtree.
pub fn with_material_indication<R>(f: impl FnOnce() -> R) -> R {
    with_local_indication(Some(default_ripple()), f)
}

/// Shared layout helper for alert dialog content.
pub(crate) fn alert_dialog_body(
    title: View,
    text: View,
    confirm_button: View,
    dismiss_button: Option<View>,
    horizontal_padding: Dp,
    icon: Option<View>,
) -> View {
    let th = repose_core::locals::theme();
    let title = repose_ui::apply_text_style(
        repose_ui::tint_content(title, th.on_surface),
        &repose_core::TextStyle {
            font_size: th.typography.headline_small.font_size,
            font_weight: Some(400),
            line_height: repose_core::Sp(32.0),
            ..Default::default()
        },
    );
    let text = repose_ui::apply_text_style(
        repose_ui::tint_content(text, th.on_surface_variant),
        &repose_core::TextStyle {
            font_size: th.typography.body_medium.font_size,
            font_weight: Some(400),
            line_height: repose_core::Sp(20.0),
            letter_spacing: repose_core::Sp(0.25),
            ..Default::default()
        },
    );
    let rtl = repose_core::locals::text_direction() == repose_core::locals::TextDirection::Rtl;
    let mut modifier = Modifier::new()
        .padding_values(PaddingValues {
            left: horizontal_padding,
            right: horizontal_padding,
            top: Dp(24.0),
            bottom: Dp(24.0),
        })
        .fill_max_width();
    modifier.layout_content = Some(std::rc::Rc::new(move |viewport, measure| {
        let has_icon = icon.is_some();
        let mut title_modifier = Modifier::new().fill_max_width().flex_shrink(0.0);
        if has_icon {
            title_modifier = title_modifier.justify_content(JustifyContent::CENTER);
        }
        let title_box = Box(title_modifier).child(title.clone());
        let mut button_views = vec![confirm_button.clone()];
        if let Some(dismiss) = dismiss_button.clone() {
            button_views.push(dismiss);
        }
        let buttons = Row(Modifier::new()
            .fill_max_width()
            .flex_shrink(0.0)
            .flex_dir(if rtl {
                FlexDirection::Row
            } else {
                FlexDirection::RowReverse
            })
            .flex_wrap(FlexWrap::Wrap)
            .justify_content(JustifyContent::FLEX_START)
            .column_gap(Dp(8.0))
            .row_gap({
                // Each button already reserves the interactive size, so the
                // cross-axis gap shrinks by that reserve (Compose's
                // buttonPaddingFromMICS).
                let local = repose_core::locals::minimum_interactive_component_size().0;
                let mics_pad = (local.height.0 - ButtonDefaults::MIN_HEIGHT.0).max(0.0);
                Dp((12.0 - mics_pad).clamp(0.0, 12.0))
            }))
        .with_children(button_views);
        let pad24 = Dp(24.0).to_px().0;
        let content_w = (viewport.x - horizontal_padding.to_px().0 * 2.0).max(0.0);
        let icon_box = icon.clone().map(|icon| {
            Box(Modifier::new()
                .fill_max_width()
                .flex_shrink(0.0)
                .justify_content(JustifyContent::CENTER))
            .child(repose_ui::tint_content(
                icon,
                repose_core::locals::theme().secondary,
            ))
        });
        let icon_h = icon_box
            .as_ref()
            .map(|b| measure(b, content_w) + Dp(16.0).to_px().0)
            .unwrap_or(0.0);
        let title_h = measure(&title_box, content_w);
        let buttons_h = measure(&buttons, content_w);
        let text_h = measure(&text, content_w);
        let insets = repose_core::locals::window_insets();
        let window_h = Dp(repose_core::locals::get_window_container_height())
            .to_px()
            .0
            - insets.bottom
            - insets.ime_bottom;
        let avail_h = if window_h > 0.5 { window_h } else { viewport.y };
        let title_gap = if title_h > 0.5 {
            Dp(16.0).to_px().0
        } else {
            0.0
        };
        let slot_avail = avail_h - (pad24 + icon_h + title_h + title_gap + buttons_h + pad24);
        let mut text_modifier = Modifier::new()
            .fill_max_width()
            .min_height(Dp::ZERO)
            .padding_values(PaddingValues {
                left: Dp::ZERO,
                right: Dp::ZERO,
                top: Dp::ZERO,
                bottom: if text_h > 0.5 { Dp(24.0) } else { Dp::ZERO },
            });
        text_modifier = if text_h + pad24 > slot_avail + 0.5 {
            text_modifier.height(repose_core::Px(slot_avail.max(0.0)).to_dp())
        } else {
            text_modifier.weight_with_fill(1.0, false)
        };
        let mut views = Vec::new();
        if let Some(icon) = icon_box {
            views.push(icon);
            views.push(Box(Modifier::new()
                .fill_max_width()
                .height(Dp(16.0))
                .flex_shrink(0.0)));
        }
        views.push(title_box);
        if title_h > 0.5 {
            views.push(Box(Modifier::new()
                .fill_max_width()
                .height(Dp(16.0))
                .flex_shrink(0.0)));
        }
        views.push(Box(text_modifier).child(text.clone()));
        views.push(buttons);
        views
    }));
    Column(modifier)
}
