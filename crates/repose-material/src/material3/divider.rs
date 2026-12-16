#![allow(non_snake_case)]

use repose_core::*;
use repose_ui::Box;

use super::*;

/// Configuration for divider components.
#[derive(Clone, Debug)]
pub struct DividerConfig {
    pub modifier: Modifier,
    pub thickness: Dp,
    pub color: Color,
}

impl Default for DividerConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            thickness: DividerDefaults::THICKNESS,
            color: DividerDefaults::color(),
        }
    }
}

fn line_px(thickness: Dp) -> Dp {
    if thickness == Dp::HAIRLINE {
        Px(1.0).to_dp()
    } else {
        thickness
    }
}

/// M3 Horizontal Divider - a thin 1dp line.
/// (Equivalent to Compose Material3's `HorizontalDivider`.)
/// The caller's modifier (padding, width, ...) applies to the line itself, so
/// `Modifier::new().padding_horizontal(16.dp)` insets the divider instead of
/// growing a filled band around it.
pub fn HorizontalDivider(config: DividerConfig) -> View {
    Box(Modifier::new()
        .then(config.modifier)
        .height(line_px(config.thickness))
        .fill_max_width()
        .background(config.color))
}

#[deprecated(since = "0.19.5", note = "renamed to HorizontalDivider")]
pub fn Divider(config: DividerConfig) -> View {
    HorizontalDivider(config)
}

/// M3 Vertical Divider - a thin 1dp vertical line.
pub fn VerticalDivider(config: DividerConfig) -> View {
    Box(Modifier::new()
        .then(config.modifier)
        .width(line_px(config.thickness))
        .fill_max_height()
        .background(config.color))
}
