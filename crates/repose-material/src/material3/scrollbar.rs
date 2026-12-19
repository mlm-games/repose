#![allow(non_snake_case)]

use repose_core::*;

/// M3 scrollbar colours (Compose `NonInteractiveScrollbarDefaults`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarColors {
    pub thumb: Color,
    pub track: Color,
    pub disabled_thumb: Color,
    pub disabled_track: Color,
}

impl ScrollbarColors {
    pub fn colors() -> Self {
        let th = theme();
        let opacity = NonInteractiveScrollbarDefaults::THUMB_OPACITY;
        Self {
            thumb: th.outline.with_alpha_f32(opacity),
            track: Color::TRANSPARENT,
            disabled_thumb: th.outline.with_alpha_f32(0.38 * opacity),
            disabled_track: Color::TRANSPARENT,
        }
    }
}

pub struct NonInteractiveScrollbarDefaults;

impl NonInteractiveScrollbarDefaults {
    pub const THUMB_OPACITY: f32 = 0.7;
    pub const THUMB_FADE_DURATION_MS: u64 = 250;
    pub const THUMB_FADE_DELAY_MS: u64 = 400;
    pub const THICKNESS: Dp = Dp(4.0);
    pub const THUMB_MIN_LENGTH: Dp = Dp(24.0);
    pub const THUMB_MAX_LENGTH_FRACTION: f32 = 0.9;
    pub const MAIN_AXIS_TRACK_INSET: Dp = Dp(2.0);
    pub const CROSS_AXIS_TRACK_INSET: Dp = Dp(0.0);
}

/// Configuration for [`ScrollbarModifiers::nonInteractiveScrollbar`].
#[derive(Clone, Debug, PartialEq)]
pub struct NonInteractiveScrollbarConfig {
    pub thickness: Dp,
    pub thumb_min_length: Dp,
    pub thumb_max_length_fraction: f32,
    pub is_fade_enabled: bool,
    pub fade_duration_ms: u64,
    pub fade_delay_ms: u64,
    pub main_axis_track_inset: Dp,
    pub cross_axis_track_inset: Dp,
}

impl Default for NonInteractiveScrollbarConfig {
    fn default() -> Self {
        Self {
            thickness: NonInteractiveScrollbarDefaults::THICKNESS,
            thumb_min_length: NonInteractiveScrollbarDefaults::THUMB_MIN_LENGTH,
            thumb_max_length_fraction: NonInteractiveScrollbarDefaults::THUMB_MAX_LENGTH_FRACTION,
            is_fade_enabled: true,
            fade_duration_ms: NonInteractiveScrollbarDefaults::THUMB_FADE_DURATION_MS,
            fade_delay_ms: NonInteractiveScrollbarDefaults::THUMB_FADE_DELAY_MS,
            main_axis_track_inset: NonInteractiveScrollbarDefaults::MAIN_AXIS_TRACK_INSET,
            cross_axis_track_inset: NonInteractiveScrollbarDefaults::CROSS_AXIS_TRACK_INSET,
        }
    }
}

fn visual_set(color: Color, disabled: Color, radius: [Px; 4]) -> ControlVisualSet {
    let rect = |color: Color| {
        Some(ControlVisual::Rect {
            brush: Brush::Solid(color),
            radius,
        })
    };
    ControlVisualSet {
        normal: rect(color),
        hovered: rect(color),
        pressed: rect(color),
        focused: rect(color),
        dragged: rect(color),
        disabled: rect(disabled),
    }
}

pub trait ScrollbarModifiers {
    /// Themes the enclosing scrollable's scrollbar with Material colours
    /// (Compose `Modifier.nonInteractiveScrollbar`).
    fn nonInteractiveScrollbar(
        self,
        colors: ScrollbarColors,
        config: NonInteractiveScrollbarConfig,
    ) -> Modifier;
}

impl ScrollbarModifiers for Modifier {
    fn nonInteractiveScrollbar(
        self,
        colors: ScrollbarColors,
        config: NonInteractiveScrollbarConfig,
    ) -> Modifier {
        let radius = [Px(config.thickness.0 * 0.5); 4];
        self.scrollbar_style(
            ScrollbarStyle::default()
                .with_thickness(config.thickness)
                .with_track_inset(config.main_axis_track_inset)
                .with_track_cross_inset(config.cross_axis_track_inset)
                .with_min_thumb_length(config.thumb_min_length)
                .with_thumb_max_length_fraction(config.thumb_max_length_fraction)
                .with_fade_enabled(config.is_fade_enabled)
                .with_fade_duration_ms(config.fade_duration_ms)
                .with_fade_delay_ms(config.fade_delay_ms)
                .with_thumb_visuals(visual_set(colors.thumb, colors.disabled_thumb, radius))
                .with_track_visuals(visual_set(colors.track, colors.disabled_track, radius)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_material_scrollbar_sets_the_toolkit_style() {
        let modifier = Modifier::new().nonInteractiveScrollbar(
            ScrollbarColors::colors(),
            NonInteractiveScrollbarConfig::default(),
        );
        let style = modifier.scrollbar_style.expect("a scrollbar style");
        assert_eq!(style.thickness, NonInteractiveScrollbarDefaults::THICKNESS);
        assert_eq!(style.track_inset, Dp(2.0));
        assert_eq!(style.min_thumb_length, Dp(24.0));
        assert_eq!(style.thumb_max_length_fraction, 0.9);
        assert_eq!(style.fade_delay_ms, 400);
        assert_eq!(style.fade_duration_ms, 250);
        assert!(style.fade_enabled);
        assert!(style.thumb_visuals.normal.is_some());
    }
}
