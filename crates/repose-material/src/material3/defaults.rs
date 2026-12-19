use repose_core::*;

use super::search_bar::SearchBarColors;

pub struct SurfaceDefaults;

impl SurfaceDefaults {
    pub fn color() -> Color {
        theme().surface
    }
    pub fn content_color() -> Color {
        theme().on_surface
    }
    pub const SHAPE_RADIUS: Dp = Dp(0.0);
    pub const TONAL_ELEVATION: Dp = Dp(0.0);
    pub const SHADOW_ELEVATION: Dp = Dp(0.0);
}

pub struct ToggleButtonDefaults;

impl ToggleButtonDefaults {
    pub const HEIGHT: Dp = Dp(40.0);
    pub const HORIZONTAL_PADDING: Dp = Dp(16.0);
    pub const SHAPE_RADIUS: Dp = Dp(20.0);
    pub fn container_color() -> Color {
        theme().surface_container
    }
    pub fn content_color() -> Color {
        theme().on_surface_variant
    }
    pub fn checked_container_color() -> Color {
        theme().primary
    }
    pub fn checked_content_color() -> Color {
        theme().on_primary
    }
    pub fn tonal_content_color() -> Color {
        theme().on_surface_variant
    }
    pub fn tonal_container_color() -> Color {
        theme().secondary_container
    }
    pub fn tonal_checked_container_color() -> Color {
        theme().secondary
    }
    pub fn tonal_checked_content_color() -> Color {
        theme().on_secondary
    }
    pub fn outlined_content_color() -> Color {
        theme().on_surface_variant
    }
    pub fn outlined_border_color() -> Color {
        theme().outline_variant
    }
    pub fn outlined_checked_container_color() -> Color {
        theme().inverse_surface
    }
    pub fn outlined_checked_content_color() -> Color {
        theme().inverse_on_surface
    }
    pub fn elevated_content_color() -> Color {
        theme().primary
    }
    pub fn elevated_container_color() -> Color {
        theme().surface_container_low
    }
    pub fn elevated_checked_container_color() -> Color {
        theme().primary
    }
    pub fn elevated_checked_content_color() -> Color {
        theme().on_primary
    }
    pub fn state_colors_default() -> StateColors {
        StateColors {
            default: Color::TRANSPARENT,
            hovered: Color::TRANSPARENT,
            focused: Color::TRANSPARENT,
            pressed: Color::TRANSPARENT,
            dragged: Color::TRANSPARENT,
            disabled: Color::TRANSPARENT,
        }
    }
    pub fn state_elevation_default() -> StateElevation {
        StateElevation {
            default: Dp(0.0),
            hovered: Dp(1.0),
            focused: Dp(0.0),
            pressed: Dp(0.0),
            dragged: Dp(0.0),
            disabled: Dp(0.0),
        }
    }
    pub fn elevated_state_elevation() -> StateElevation {
        let th = theme();
        StateElevation {
            default: th.elevation.level1,
            hovered: th.elevation.level2,
            focused: th.elevation.level1,
            pressed: th.elevation.level1,
            dragged: th.elevation.level1,
            disabled: Dp(0.0),
        }
    }
}

pub struct ProgressIndicatorDefaults;

impl ProgressIndicatorDefaults {
    pub fn linear_color() -> Color {
        theme().primary
    }
    pub fn linear_track_color() -> Color {
        theme().secondary_container
    }
    pub const LINEAR_INDICATOR_WIDTH: Dp = Dp(240.0);
    pub const LINEAR_INDICATOR_HEIGHT: Dp = Dp(4.0);
    pub const LINEAR_INDICATOR_GAP_SIZE: Dp = Dp(4.0);
    pub const LINEAR_TRACK_STOP_SIZE: Dp = Dp(4.0);

    pub fn circular_color() -> Color {
        theme().primary
    }
    pub fn circular_track_color() -> Color {
        theme().secondary_container
    }
    pub fn circular_indeterminate_track_color() -> Color {
        Color::TRANSPARENT
    }
    pub fn wavy_track_color() -> Color {
        theme().secondary_container
    }
    pub const CIRCULAR_INDICATOR_SIZE: Dp = Dp(40.0);
    pub const CIRCULAR_WAVE_SIZE: Dp = Dp(48.0);
    pub const CIRCULAR_WAVE_WAVELENGTH: Dp = Dp(15.0);
    pub const CIRCULAR_STROKE_WIDTH: Dp = Dp(4.0);
    pub const CIRCULAR_TRACK_ACTIVE_SPACE: Dp = Dp(4.0);
    pub const LOADING_INDICATOR_SIZE: Dp = Dp(48.0);
    pub const LOADING_ACTIVE_SIZE: Dp = Dp(38.0);

    /// M3 `ActiveHandleLeadingSpace` / `ActiveHandleTrailingSpace`
    pub const SLIDER_THUMB_TRACK_GAP: Dp = Dp(6.0);
}

pub struct ButtonDefaults;

impl ButtonDefaults {
    pub fn content_color() -> Color {
        theme().on_primary
    }
    pub fn container_color() -> Color {
        theme().primary
    }
    pub fn tonal_container_color() -> Color {
        theme().secondary_container
    }
    pub fn tonal_content_color() -> Color {
        theme().on_secondary_container
    }
    pub fn elevated_container_color() -> Color {
        theme().surface_container_low
    }
    pub fn elevated_content_color() -> Color {
        theme().primary
    }
    pub fn outlined_content_color() -> Color {
        theme().on_surface_variant
    }
    pub fn outlined_border_color() -> Color {
        theme().outline_variant
    }
    pub fn text_content_color() -> Color {
        theme().primary
    }
    pub const HEIGHT: Dp = Dp(40.0);
    pub const MIN_HEIGHT: Dp = Dp(40.0);
    pub const MIN_WIDTH: Dp = Dp(58.0);
    pub const HORIZONTAL_PADDING: Dp = Dp(24.0);
    pub const TEXT_HORIZONTAL_PADDING: Dp = Dp(12.0);
    pub const CONTENT_PADDING: PaddingValues = PaddingValues {
        left: Dp(24.0),
        right: Dp(24.0),
        top: Dp(8.0),
        bottom: Dp(8.0),
    };
    pub const TEXT_CONTENT_PADDING: PaddingValues = PaddingValues {
        left: Dp(12.0),
        right: Dp(12.0),
        top: Dp(8.0),
        bottom: Dp(8.0),
    };
    pub const ICON_CONTENT_PADDING: PaddingValues = PaddingValues {
        left: Dp(16.0),
        right: Dp(24.0),
        top: Dp(8.0),
        bottom: Dp(8.0),
    };
    pub const TEXT_BUTTON_ICON_CONTENT_PADDING: PaddingValues = PaddingValues {
        left: Dp(12.0),
        right: Dp(16.0),
        top: Dp(8.0),
        bottom: Dp(8.0),
    };
    pub const ICON_SPACING: Dp = Dp(8.0);
    pub const SHAPE_RADIUS: Dp = Dp(20.0);
    pub fn state_colors_default() -> StateColors {
        StateColors {
            default: Color::TRANSPARENT,
            hovered: Color::TRANSPARENT,
            focused: Color::TRANSPARENT,
            pressed: Color::TRANSPARENT,
            dragged: Color::TRANSPARENT,
            disabled: Color::TRANSPARENT,
        }
    }
    pub fn state_elevation_default() -> StateElevation {
        StateElevation {
            default: Dp(0.0),
            hovered: Dp(1.0),
            focused: Dp(0.0),
            pressed: Dp(0.0),
            dragged: Dp(0.0),
            disabled: Dp(0.0),
        }
    }
    pub fn elevated_state_elevation() -> StateElevation {
        let th = theme();
        StateElevation {
            default: th.elevation.level1,
            hovered: th.elevation.level2,
            focused: th.elevation.level1,
            pressed: th.elevation.level1,
            dragged: th.elevation.level1,
            disabled: Dp(0.0),
        }
    }
}

pub struct SnackbarDefaults;

impl SnackbarDefaults {
    pub const MIN_HEIGHT: Dp = Dp(48.0);
    pub const MIN_WIDTH: Dp = Dp(280.0);
    pub const MAX_WIDTH: Dp = Dp(600.0);
    pub const SHAPE_RADIUS: Dp = Dp(4.0);
    pub fn container_color() -> Color {
        theme().inverse_surface
    }
    pub fn content_color() -> Color {
        theme().inverse_on_surface
    }
    pub fn action_color() -> Color {
        theme().inverse_primary
    }
    pub fn dismiss_action_content_color() -> Color {
        theme().inverse_on_surface
    }
}

pub struct CardDefaults;

impl CardDefaults {
    pub fn filled_container_color() -> Color {
        theme().surface_container_highest
    }
    pub fn elevated_container_color() -> Color {
        theme().surface_container_low
    }
    pub fn outlined_container_color() -> Color {
        theme().surface
    }
    pub fn outlined_border_color() -> Color {
        theme().outline_variant
    }
    pub fn filled_content_color() -> Color {
        theme().on_surface
    }
    pub fn elevated_content_color() -> Color {
        theme().on_surface
    }
    pub fn outlined_content_color() -> Color {
        theme().on_surface
    }
    pub fn disabled_container_color() -> Color {
        theme()
            .surface_variant
            .with_alpha_f32(0.38)
            .composite_over(theme().surface_container_highest)
    }
    pub fn disabled_content_color() -> Color {
        theme().on_surface.with_alpha_f32(0.38)
    }
    pub const SHAPE_RADIUS: Dp = Dp(12.0);
    pub const ELEVATION: Dp = Dp(0.0);
}

pub struct DialogDefaults;

impl DialogDefaults {
    pub fn container_color() -> Color {
        theme().surface_container_high
    }
    pub const SHAPE_RADIUS: Dp = Dp(28.0);
    pub const MIN_WIDTH: Dp = Dp(280.0);
    pub const MAX_WIDTH: Dp = Dp(560.0);
    pub const HORIZONTAL_PADDING: Dp = Dp(24.0);
    /// Compose/Android preferred dialog widths by smallest-side bucket.
    pub const PREFERRED_WIDTH_COMPACT: Dp = Dp(320.0); // smallest < 480
    pub const PREFERRED_WIDTH_MEDIUM: Dp = Dp(440.0); // smallest < 600
    pub const PREFERRED_WIDTH_EXPANDED: Dp = Dp(560.0); // smallest >= 600
}

pub struct IconButtonDefaults;

impl IconButtonDefaults {
    pub const CONTAINER_SIZE: Dp = Dp(40.0);
    pub const FILLED_CONTAINER_SIZE: Dp = Dp(40.0);
    pub const MIN_INTERACTIVE_SIZE: Dp = Dp(48.0);
    pub const STATE_LAYER_RADIUS: Dp = Dp(20.0);

    pub fn content_color() -> Color {
        repose_core::content_color()
    }

    pub fn disabled_content_color() -> Color {
        // Compose: contentColor.copy(alpha = DisabledOpacity ≈ 0.38)
        Self::content_color().with_alpha_f32(0.38)
    }

    pub fn filled_container_color() -> Color {
        theme().primary
    }

    pub fn filled_content_color() -> Color {
        repose_core::content_color_for(Self::filled_container_color())
    }

    pub fn filled_tonal_container_color() -> Color {
        theme().secondary_container
    }

    pub fn filled_tonal_content_color() -> Color {
        repose_core::content_color_for(Self::filled_tonal_container_color())
    }

    pub fn colors() -> super::IconButtonColors {
        super::IconButtonColors {
            container_color: Color::TRANSPARENT,
            content_color: Self::content_color(),
            disabled_container_color: Color::TRANSPARENT,
            disabled_content_color: Self::disabled_content_color(),
        }
    }

    /// Compose's `filledIconButtonColors()`.
    pub fn filled_colors() -> super::IconButtonColors {
        let th = theme();
        let container = Self::filled_container_color();
        super::IconButtonColors {
            container_color: container,
            content_color: Self::filled_content_color(),
            disabled_container_color: th
                .on_surface
                .with_alpha_f32(0.10)
                .composite_over(th.surface),
            disabled_content_color: Self::disabled_content_color(),
        }
    }

    /// Compose's `filledTonalIconButtonColors()`.
    pub fn filled_tonal_colors() -> super::IconButtonColors {
        let th = theme();
        super::IconButtonColors {
            container_color: Self::filled_tonal_container_color(),
            content_color: Self::filled_tonal_content_color(),
            disabled_container_color: th
                .on_surface
                .with_alpha_f32(0.10)
                .composite_over(th.surface),
            disabled_content_color: Self::disabled_content_color(),
        }
    }

    /// Compose's `outlinedIconButtonColors()` (transparent container, local content).
    pub fn outlined_colors() -> super::IconButtonColors {
        Self::colors()
    }

    pub fn state_colors_default() -> StateColors {
        StateColors {
            default: Color::TRANSPARENT,
            hovered: Color::TRANSPARENT,
            focused: Color::TRANSPARENT,
            pressed: Color::TRANSPARENT,
            dragged: Color::TRANSPARENT,
            disabled: Color::TRANSPARENT,
        }
    }
}

pub struct CheckboxDefaults;

impl CheckboxDefaults {
    pub const TOUCH_TARGET_SIZE: Dp = Dp(48.0);
    pub const BOX_SIZE: Dp = Dp(20.0);
    pub const STROKE_WIDTH: Dp = Dp(2.0);
    pub const CORNER_RADIUS: Dp = Dp(2.0);
    pub const CHECK_ICON_SIZE: Dp = Dp(14.0);
    pub fn checked_color() -> Color {
        theme().primary
    }
    pub fn unchecked_color() -> Color {
        theme().on_surface_variant
    }
    pub fn checkmark_color() -> Color {
        theme().on_primary
    }
    pub fn disabled_checked_box_color() -> Color {
        theme().on_surface.with_alpha_f32(0.38)
    }
    pub fn disabled_checkmark_color() -> Color {
        theme().surface
    }
    pub fn disabled_unchecked_border_color() -> Color {
        theme().on_surface.with_alpha_f32(0.38)
    }
    pub fn state_colors_default() -> StateColors {
        StateColors {
            default: Color::TRANSPARENT,
            hovered: Color::TRANSPARENT,
            focused: Color::TRANSPARENT,
            pressed: Color::TRANSPARENT,
            dragged: Color::TRANSPARENT,
            disabled: Color::TRANSPARENT,
        }
    }
}

pub struct RadioButtonDefaults;

impl RadioButtonDefaults {
    pub const TOUCH_TARGET_SIZE: Dp = Dp(48.0);
    pub const OUTER_RADIUS: Dp = Dp(10.0);
    pub const DOT_RADIUS: Dp = Dp(5.0);
    pub const STROKE_WIDTH: Dp = Dp(2.0);
    pub fn selected_color() -> Color {
        theme().primary
    }
    pub fn unselected_color() -> Color {
        theme().on_surface_variant
    }
    pub fn disabled_selected_color() -> Color {
        theme().on_surface.with_alpha_f32(0.38)
    }
    pub fn disabled_unselected_color() -> Color {
        theme().on_surface.with_alpha_f32(0.38)
    }
    pub fn state_colors_default() -> StateColors {
        StateColors {
            default: Color::TRANSPARENT,
            hovered: Color::TRANSPARENT,
            focused: Color::TRANSPARENT,
            pressed: Color::TRANSPARENT,
            dragged: Color::TRANSPARENT,
            disabled: Color::TRANSPARENT,
        }
    }
}

pub struct SwitchDefaults;

impl SwitchDefaults {
    pub const TRACK_WIDTH: Dp = Dp(52.0);
    pub const TRACK_HEIGHT: Dp = Dp(32.0);
    pub const THUMB_CHECKED_SIZE: Dp = Dp(24.0);
    pub const THUMB_UNCHECKED_SIZE: Dp = Dp(16.0);
    pub fn checked_track_color() -> Color {
        theme().primary
    }
    pub fn unchecked_track_color() -> Color {
        theme().surface_container_highest
    }
    pub fn checked_thumb_color() -> Color {
        theme().on_primary
    }
    pub fn unchecked_thumb_color() -> Color {
        theme().outline
    }
    pub fn checked_icon_color() -> Color {
        theme().on_primary_container
    }
    pub fn unchecked_icon_color() -> Color {
        theme().surface_container_highest
    }
    pub fn unchecked_border_color() -> Color {
        theme().outline
    }
    pub fn disabled_checked_thumb_color() -> Color {
        theme().surface
    }
    pub fn disabled_checked_track_color() -> Color {
        theme()
            .on_surface
            .with_alpha_f32(0.12)
            .composite_over(theme().surface)
    }
    pub fn disabled_checked_icon_color() -> Color {
        theme()
            .on_surface
            .with_alpha_f32(0.38)
            .composite_over(theme().surface)
    }
    pub fn disabled_unchecked_thumb_color() -> Color {
        theme()
            .on_surface
            .with_alpha_f32(0.38)
            .composite_over(theme().surface)
    }
    pub fn disabled_unchecked_track_color() -> Color {
        theme()
            .surface_container_highest
            .with_alpha_f32(0.12)
            .composite_over(theme().surface)
    }
    pub fn disabled_unchecked_border_color() -> Color {
        theme()
            .on_surface
            .with_alpha_f32(0.12)
            .composite_over(theme().surface)
    }
    pub fn disabled_unchecked_icon_color() -> Color {
        theme()
            .surface_container_highest
            .with_alpha_f32(0.38)
            .composite_over(theme().surface)
    }
    pub fn state_colors_default() -> StateColors {
        StateColors {
            default: Color::TRANSPARENT,
            hovered: Color::TRANSPARENT,
            focused: Color::TRANSPARENT,
            pressed: Color::TRANSPARENT,
            dragged: Color::TRANSPARENT,
            disabled: Color::TRANSPARENT,
        }
    }
}

pub struct SliderDefaults;

impl SliderDefaults {
    pub const TRACK_HEIGHT: Dp = Dp(16.0);
    pub const THUMB_WIDTH: Dp = Dp(4.0);
    pub const THUMB_HEIGHT: Dp = Dp(44.0);
    /// State-layer diameter around the thumb (Compose SliderTokens / StateLayerSize).
    pub const STATE_LAYER_SIZE: Dp = Dp(40.0);
    /// Deprecated, kept as an alias. The painter uses [`THUMB_WIDTH`]/[`THUMB_HEIGHT`].
    pub const THUMB_SIZE: Dp = Dp(20.0);
    pub fn active_track_color() -> Color {
        theme().primary
    }
    pub fn inactive_track_color() -> Color {
        theme().secondary_container
    }
    pub fn thumb_color() -> Color {
        theme().primary
    }
    pub fn active_tick_color() -> Color {
        theme().secondary_container
    }
    pub fn inactive_tick_color() -> Color {
        theme().primary
    }
    pub fn disabled_thumb_color() -> Color {
        super::util::lerp_color(theme().surface, theme().on_surface, 0.38)
    }
    pub fn disabled_active_track_color() -> Color {
        theme().on_surface.with_alpha_f32(0.38)
    }
    pub fn disabled_inactive_track_color() -> Color {
        theme().on_surface.with_alpha_f32(0.12)
    }
    pub fn disabled_active_tick_color() -> Color {
        theme().on_surface.with_alpha_f32(0.12)
    }
    pub fn disabled_inactive_tick_color() -> Color {
        theme().on_surface.with_alpha_f32(0.38)
    }
    pub fn state_colors_default() -> StateColors {
        let th = theme();
        let c = th.primary;
        StateColors {
            default: Color::TRANSPARENT,
            hovered: c.with_alpha_f32(0.08),
            focused: c.with_alpha_f32(0.12),
            pressed: c.with_alpha_f32(0.10),
            dragged: c.with_alpha_f32(0.10),
            disabled: Color::TRANSPARENT,
        }
    }
}

pub struct DividerDefaults;

impl DividerDefaults {
    pub const THICKNESS: Dp = Dp(1.0);
    pub fn color() -> Color {
        theme().outline_variant
    }
}

pub struct BadgeDefaults;

impl BadgeDefaults {
    pub const DOT_SIZE: Dp = Dp(6.0);
    pub const LABEL_MIN_WIDTH: Dp = Dp(16.0);
    pub const LABEL_HEIGHT: Dp = Dp(16.0);
    pub const DOT_OFFSET_X: Dp = Dp(6.0);
    pub const DOT_OFFSET_Y: Dp = Dp(6.0);
    pub const CONTENT_OFFSET_X: Dp = Dp(12.0);
    pub const CONTENT_OFFSET_Y: Dp = Dp(14.0);
    pub fn container_color() -> Color {
        theme().error
    }
    pub fn content_color() -> Color {
        theme().on_error
    }
}

pub struct ListItemDefaults;

impl ListItemDefaults {
    pub const ONE_LINE_HEIGHT: Dp = Dp(56.0);
    pub const TWO_LINE_HEIGHT: Dp = Dp(72.0);
    pub const THREE_LINE_HEIGHT: Dp = Dp(88.0);
    pub const HORIZONTAL_PADDING: Dp = Dp(16.0);
    pub const TRAILING_PADDING: Dp = Dp(16.0);
    pub fn headline_color() -> Color {
        theme().on_surface
    }
    pub fn supporting_color() -> Color {
        theme().on_surface_variant
    }
    pub fn overline_color() -> Color {
        theme().on_surface_variant
    }
    pub fn leading_icon_color() -> Color {
        theme().on_surface_variant
    }
    pub fn trailing_icon_color() -> Color {
        theme().on_surface_variant
    }
    // disabled
    pub fn disabled_container_color() -> Color {
        theme().surface
    }
    pub fn disabled_headline_color() -> Color {
        theme().on_surface.with_alpha_f32(0.38)
    }
    pub fn disabled_supporting_color() -> Color {
        theme().on_surface.with_alpha_f32(0.38)
    }
    pub fn disabled_overline_color() -> Color {
        theme().on_surface.with_alpha_f32(0.38)
    }
    pub fn disabled_leading_icon_color() -> Color {
        theme().on_surface.with_alpha_f32(0.38)
    }
    pub fn disabled_trailing_icon_color() -> Color {
        theme().on_surface.with_alpha_f32(0.38)
    }
    // selected
    pub fn selected_container_color() -> Color {
        theme().secondary_container
    }
    pub fn selected_headline_color() -> Color {
        theme().on_secondary_container
    }
    pub fn selected_supporting_color() -> Color {
        theme().on_secondary_container
    }
    pub fn selected_overline_color() -> Color {
        theme().on_secondary_container
    }
    pub fn selected_leading_icon_color() -> Color {
        theme().on_secondary_container
    }
    pub fn selected_trailing_icon_color() -> Color {
        theme().on_secondary_container
    }
    // dragged
    pub fn dragged_container_color() -> Color {
        theme().tertiary_container
    }
    pub fn dragged_headline_color() -> Color {
        theme().on_tertiary_container
    }
    pub fn dragged_supporting_color() -> Color {
        theme().on_tertiary_container
    }
    pub fn dragged_overline_color() -> Color {
        theme().on_tertiary_container
    }
    pub fn dragged_leading_icon_color() -> Color {
        theme().on_tertiary_container
    }
    pub fn dragged_trailing_icon_color() -> Color {
        theme().on_tertiary_container
    }
    pub fn state_colors_default() -> StateColors {
        StateColors {
            default: Color::TRANSPARENT,
            hovered: Color::TRANSPARENT,
            focused: Color::TRANSPARENT,
            pressed: Color::TRANSPARENT,
            dragged: Color::TRANSPARENT,
            disabled: Color::TRANSPARENT,
        }
    }
}

pub struct TopAppBarDefaults;

impl TopAppBarDefaults {
    pub const HEIGHT: Dp = Dp(64.0);
    pub fn container_color() -> Color {
        theme().surface
    }
    pub fn scrolled_container_color() -> Color {
        theme().surface_container
    }
    pub fn title_content_color() -> Color {
        theme().on_surface
    }
    pub fn subtitle_content_color() -> Color {
        theme().on_surface_variant
    }
    pub fn navigation_icon_content_color() -> Color {
        theme().on_surface
    }
    pub fn action_icon_content_color() -> Color {
        theme().on_surface_variant
    }
}

pub struct TabDefaults;

impl TabDefaults {
    pub const HEIGHT: Dp = Dp(48.0);
    pub const INDICATOR_HEIGHT: Dp = Dp(3.0);
    pub const INDICATOR_CORNER: Dp = Dp(1.5);
    pub fn container_color() -> Color {
        theme().surface
    }
    pub fn selected_content_color() -> Color {
        theme().primary
    }
    pub fn unselected_content_color() -> Color {
        theme().on_surface_variant
    }
    pub fn indicator_color() -> Color {
        theme().primary
    }
}

pub struct NavigationBarDefaults;

impl NavigationBarDefaults {
    pub const HEIGHT: Dp = Dp(80.0);
    pub const TONAL_ELEVATION: Dp = Dp(0.0);
    pub const ITEM_ACTIVE_INDICATOR_OPACITY: f32 = 1.0;
    pub const ITEM_SPACING: Dp = Dp(8.0);
    pub const ACTIVE_INDICATOR_WIDTH: Dp = Dp(56.0);
    pub const ACTIVE_INDICATOR_HEIGHT: Dp = Dp(32.0);
    pub fn container_color() -> Color {
        theme().surface_container
    }
    pub fn content_color() -> Color {
        theme().on_surface
    }
    pub fn selected_icon_color() -> Color {
        theme().on_secondary_container
    }
    pub fn selected_text_color() -> Color {
        theme().secondary
    }
    pub fn unselected_icon_color() -> Color {
        theme().on_surface_variant
    }
    pub fn unselected_text_color() -> Color {
        theme().on_surface_variant
    }
    pub fn indicator_color() -> Color {
        theme().secondary_container
    }
    pub const INDICATOR_RADIUS: Dp = Dp(16.0);
}

pub struct NavigationRailDefaults;

impl NavigationRailDefaults {
    pub const WIDTH: Dp = Dp(80.0);
    pub const COLLAPSED_WIDTH: Dp = Self::WIDTH;
    pub const EXPANDED_MIN_WIDTH: Dp = Dp(220.0);
    pub const EXPANDED_MAX_WIDTH: Dp = Dp(360.0);
    pub const ITEM_RADIUS: Dp = Dp(16.0);
    pub const ITEM_MIN_HEIGHT: Dp = Dp(56.0);
    pub const ITEM_ACTIVE_INDICATOR_OPACITY: f32 = 1.0;
    pub const ITEM_SPACING: Dp = Dp(4.0);
    pub const ACTIVE_INDICATOR_WIDTH: Dp = Dp(56.0);
    pub const ACTIVE_INDICATOR_HEIGHT: Dp = Dp(32.0);
    pub fn container_color() -> Color {
        theme().surface
    }
    pub fn content_color() -> Color {
        theme().on_surface
    }
    pub fn selected_icon_color() -> Color {
        theme().on_secondary_container
    }
    pub fn selected_text_color() -> Color {
        theme().secondary
    }
    pub fn unselected_icon_color() -> Color {
        theme().on_surface_variant
    }
    pub fn unselected_text_color() -> Color {
        theme().on_surface_variant
    }
    pub fn indicator_color() -> Color {
        theme().secondary_container
    }
}

pub struct SegmentedButtonDefaults;

impl SegmentedButtonDefaults {
    pub const HEIGHT: Dp = Dp(40.0);
    pub const SHAPE_RADIUS: Dp = Dp(20.0);
    pub const CONTENT_PADDING: PaddingValues = PaddingValues {
        left: Dp(12.0),
        right: Dp(12.0),
        top: Dp(0.0),
        bottom: Dp(0.0),
    };
    pub fn border_color() -> Color {
        theme().outline
    }
    pub fn selected_container_color() -> Color {
        theme().secondary_container
    }
    pub fn selected_content_color() -> Color {
        theme().on_secondary_container
    }
    pub fn unselected_content_color() -> Color {
        theme().on_surface
    }
    pub fn state_colors_default() -> StateColors {
        StateColors {
            default: Color::TRANSPARENT,
            hovered: Color::TRANSPARENT,
            focused: Color::TRANSPARENT,
            pressed: Color::TRANSPARENT,
            dragged: Color::TRANSPARENT,
            disabled: Color::TRANSPARENT,
        }
    }
}

pub struct FABDefaults;

impl FABDefaults {
    pub const SMALL_SIZE: Dp = Dp(40.0);
    pub const SMALL_SHAPE_RADIUS: Dp = Dp(12.0);
    pub const SIZE: Dp = Dp(56.0);
    pub const SHAPE_RADIUS: Dp = Dp(16.0);
    pub const MEDIUM_SIZE: Dp = Dp(80.0);
    pub const MEDIUM_SHAPE_RADIUS: Dp = Dp(20.0);
    pub const LARGE_SIZE: Dp = Dp(96.0);
    pub const LARGE_SHAPE_RADIUS: Dp = Dp(28.0);
    pub const EXTENDED_SHAPE_RADIUS: Dp = Dp(16.0);
    pub const EXTENDED_MEDIUM_SIZE: Dp = Dp(80.0);
    pub const EXTENDED_MEDIUM_SHAPE_RADIUS: Dp = Dp(20.0);
    pub const EXTENDED_LARGE_SIZE: Dp = Dp(96.0);
    pub const EXTENDED_LARGE_SHAPE_RADIUS: Dp = Dp(28.0);
    pub fn container_color() -> Color {
        theme().primary_container
    }
    pub fn content_color() -> Color {
        repose_core::content_color_for(Self::container_color())
    }
    pub fn state_elevation() -> StateElevation {
        StateElevation {
            default: theme().elevation.level3,
            hovered: theme().elevation.level4,
            focused: theme().elevation.level3,
            pressed: theme().elevation.level3,
            dragged: theme().elevation.level3,
            disabled: Dp(0.0),
        }
    }
}

pub struct ChipDefaults;

impl ChipDefaults {
    pub const HEIGHT: Dp = Dp(32.0);
    pub const HORIZONTAL_PADDING: Dp = Dp(8.0);
    pub const SHAPE_RADIUS: Dp = Dp(8.0);
    pub const BORDER_WIDTH: Dp = Dp(1.0);

    // Colors for non-selected state
    pub fn container_color() -> Color {
        Color::TRANSPARENT
    }
    pub fn label_color() -> Color {
        theme().on_surface_variant
    }
    pub fn leading_icon_color() -> Color {
        theme().on_surface_variant
    }
    pub fn trailing_icon_color() -> Color {
        theme().on_surface_variant
    }

    // Disabled colors (non-selected)
    pub fn disabled_container_color() -> Color {
        Color::TRANSPARENT
    }
    pub fn disabled_label_color() -> Color {
        theme().on_surface.with_alpha_f32(0.38)
    }
    pub fn disabled_leading_icon_color() -> Color {
        theme().on_surface.with_alpha_f32(0.38)
    }
    pub fn disabled_trailing_icon_color() -> Color {
        theme().on_surface.with_alpha_f32(0.38)
    }

    // Colors for selected state
    pub fn selected_container_color() -> Color {
        theme().secondary_container
    }
    pub fn selected_label_color() -> Color {
        theme().on_secondary_container
    }
    pub fn selected_leading_icon_color() -> Color {
        theme().on_secondary_container
    }
    pub fn selected_trailing_icon_color() -> Color {
        theme().on_secondary_container
    }

    // Disabled selected container
    pub fn disabled_selected_container_color() -> Color {
        theme()
            .on_surface
            .with_alpha_f32(0.12)
            .composite_over(theme().secondary_container)
    }
    pub fn disabled_selected_label_color() -> Color {
        theme().on_surface.with_alpha_f32(0.38)
    }
    pub fn disabled_selected_leading_icon_color() -> Color {
        theme().on_surface.with_alpha_f32(0.38)
    }
    pub fn disabled_selected_trailing_icon_color() -> Color {
        theme().on_surface.with_alpha_f32(0.38)
    }

    // Border colors
    pub fn border_color() -> Color {
        theme().outline_variant
    }
    pub fn selected_border_color() -> Color {
        Color::TRANSPARENT
    }
    pub fn disabled_border_color() -> Color {
        theme().on_surface.with_alpha_f32(0.12)
    }
    pub fn disabled_selected_border_color() -> Color {
        Color::TRANSPARENT
    }

    // Elevation defaults (flat chip - no elevation)
    pub fn elevation_default() -> Dp {
        Dp::ZERO
    }
    pub fn elevation_hovered() -> Dp {
        Dp::ZERO
    }
    pub fn elevation_focused() -> Dp {
        Dp::ZERO
    }
    pub fn elevation_pressed() -> Dp {
        Dp::ZERO
    }
    pub fn elevation_dragged() -> Dp {
        Dp::ZERO
    }
    pub fn elevation_disabled() -> Dp {
        Dp::ZERO
    }

    // Elevated chip defaults
    pub fn elevated_elevation_default() -> Dp {
        theme().elevation.level1
    }
    pub fn elevated_elevation_hovered() -> Dp {
        theme().elevation.level2
    }
    pub fn elevated_elevation_focused() -> Dp {
        theme().elevation.level1
    }
    pub fn elevated_elevation_pressed() -> Dp {
        theme().elevation.level1
    }
    pub fn elevated_elevation_dragged() -> Dp {
        // M3 elevated chip dragged container elevation is Level 4 (8dp).
        theme().elevation.level4
    }
    pub fn elevated_elevation_disabled() -> Dp {
        Dp(0.0)
    }

    // Elevated chip container colors
    pub fn elevated_container_color() -> Color {
        theme().surface_container_low
    }
    pub fn elevated_selected_container_color() -> Color {
        theme().secondary_container
    }
    pub fn disabled_elevated_container_color() -> Color {
        theme()
            .on_surface
            .with_alpha_f32(0.12)
            .composite_over(theme().surface_container_low)
    }
}

pub struct ScaffoldDefaults;

impl ScaffoldDefaults {
    pub fn container_color() -> Color {
        theme().background
    }
    pub fn content_color() -> Color {
        theme().on_background
    }
    pub const TOP_BAR_HEIGHT: Dp = Dp(64.0);
    pub const BOTTOM_BAR_HEIGHT: Dp = Dp(80.0);
    pub const FAB_MARGIN: Dp = Dp(16.0);
}

pub struct NavigationDrawerDefaults;

impl NavigationDrawerDefaults {
    pub const WIDTH: Dp = Dp(360.0);
    pub const MIN_WIDTH: Dp = Dp(240.0);
    pub const MAX_WIDTH: Dp = Dp(360.0);
    pub const TONAL_ELEVATION: Dp = Dp(0.0);
    pub fn container_color() -> Color {
        theme().surface_container_low
    }
    pub fn content_color() -> Color {
        theme().on_surface_variant
    }
    pub fn scrim_color() -> Color {
        theme().scrim.with_alpha(82)
    }
    pub const SHAPE_RADIUS: Dp = Dp(16.0);
    pub fn item_selected_container_color() -> Color {
        theme().secondary_container
    }
    pub fn item_unselected_container_color() -> Color {
        Color::TRANSPARENT
    }
    pub fn item_selected_icon_color() -> Color {
        theme().on_secondary_container
    }
    pub fn item_selected_label_color() -> Color {
        theme().on_secondary_container
    }
    pub fn item_unselected_icon_color() -> Color {
        theme().on_surface_variant
    }
    pub fn item_unselected_label_color() -> Color {
        theme().on_surface_variant
    }
    pub fn item_disabled_container_color() -> Color {
        theme()
            .on_surface
            .with_alpha_f32(0.12)
            .composite_over(theme().surface)
    }
    pub fn item_disabled_icon_color() -> Color {
        theme().on_surface.with_alpha_f32(0.38)
    }
    pub fn item_disabled_label_color() -> Color {
        theme().on_surface.with_alpha_f32(0.38)
    }
}

pub struct BottomSheetDefaults;

impl BottomSheetDefaults {
    pub const TONAL_ELEVATION: Dp = Dp(1.0);
    pub fn container_color() -> Color {
        theme().surface_container_low
    }
    pub fn content_color() -> Color {
        theme().on_surface
    }
    pub fn drag_handle_color() -> Color {
        theme().on_surface_variant
    }
    pub fn scrim_color() -> Color {
        theme().scrim.with_alpha(82)
    }
    pub const DRAG_HANDLE_WIDTH: Dp = Dp(32.0);
    pub const DRAG_HANDLE_HEIGHT: Dp = Dp(4.0);
    pub const SHAPE_RADIUS: Dp = Dp(28.0);
    pub const PEEK_HEIGHT: Dp = Dp(56.0);
    pub const MAX_WIDTH: Dp = Dp(640.0);
}

pub struct SearchBarDefaults;

impl SearchBarDefaults {
    pub const HEIGHT: Dp = Dp(56.0);
    pub const EXPANDED_WIDTH: Dp = Dp(360.0);
    pub const COLLAPSED_WIDTH: Dp = Dp(360.0);
    pub const DOCKED_HEIGHT: Dp = Dp(400.0);
    pub const TONAL_ELEVATION: Dp = Dp(0.0);
    pub const SHADOW_ELEVATION: Dp = Dp(0.0);
    pub const SHAPE_RADIUS: Dp = Dp(28.0); // full round
    pub const ACTIVE_SHAPE_RADIUS: Dp = Dp(28.0);
    pub const DOCKED_SHAPE_RADIUS: Dp = Dp(28.0);
    pub const DROPDOWN_SHAPE_RADIUS: Dp = Dp(12.0);
    pub const DROPDOWN_GAP_SIZE: Dp = Dp(2.0);
    pub const MIN_WIDTH: Dp = Self::COLLAPSED_WIDTH;
    pub const MAX_WIDTH: Dp = Dp(720.0);
    pub const VERTICAL_PADDING: Dp = Dp(8.0);
    pub const CONTAINED_TOP_PADDING: Dp = Dp(4.0);
    pub const DOCKED_HEIGHT_RATIO: f32 = 2.0 / 3.0;
    pub const DOCKED_WITH_GAP_HEIGHT_RATIO: f32 = 1.0 / 2.0;
    pub const DOCKED_MIN_HEIGHT: Dp = Dp(240.0);

    pub const CONTENT_PADDING: PaddingValues = PaddingValues {
        left: Dp(16.0),
        right: Dp(16.0),
        top: Dp(0.0),
        bottom: Dp(0.0),
    };

    pub fn container_color() -> Color {
        theme().surface_container_high
    }
    pub fn active_container_color() -> Color {
        theme().surface_container_high
    }
    pub fn content_color() -> Color {
        theme().on_surface
    }
    pub fn placeholder_color() -> Color {
        theme().on_surface_variant
    }
    pub fn divider_color() -> Color {
        theme().outline
    }
    pub fn scrim_color() -> Color {
        theme().scrim.with_alpha(85)
    }
    pub fn scrolled_container_color() -> Color {
        theme().surface_container_highest
    }
    pub fn app_bar_container_color() -> Color {
        theme().surface
    }
    pub fn scrolled_app_bar_container_color() -> Color {
        theme().surface_container
    }
    pub fn navigation_icon_content_color() -> Color {
        theme().on_surface
    }
    pub fn action_icon_content_color() -> Color {
        theme().on_surface_variant
    }
    pub fn dropdown_scrim_color() -> Color {
        theme().scrim.with_alpha(82)
    }
    pub fn contained_active_container_color() -> Color {
        theme().surface_container_low
    }
    pub fn contained_colors() -> SearchBarColors {
        SearchBarColors {
            container_color: Self::container_color(),
            active_container_color: Self::contained_active_container_color(),
            divider_color: Self::divider_color(),
            content_color: Self::content_color(),
            placeholder_color: Self::placeholder_color(),
            scrim_color: Self::scrim_color(),
        }
    }
}

pub struct DropdownMenuDefaults;

impl DropdownMenuDefaults {
    pub const MIN_WIDTH: Dp = Dp(112.0);
    pub const ITEM_HEIGHT: Dp = Dp(48.0);
    pub const VERTICAL_MARGIN: Dp = Dp(48.0);
    pub const HORIZONTAL_MARGIN: Dp = Dp(8.0);
    pub const MAX_WIDTH: Dp = Dp(280.0);
    pub fn container_color() -> Color {
        theme().surface_container
    }
    pub fn item_text_color() -> Color {
        theme().on_surface
    }
    pub fn disabled_item_text_color() -> Color {
        theme().on_surface.with_alpha_f32(0.38)
    }
    pub fn leading_icon_color() -> Color {
        theme().on_surface_variant
    }
    pub fn trailing_icon_color() -> Color {
        theme().on_surface_variant
    }
    pub fn disabled_leading_icon_color() -> Color {
        theme().on_surface_variant.with_alpha_f32(0.38)
    }
    pub fn disabled_trailing_icon_color() -> Color {
        theme().on_surface_variant.with_alpha_f32(0.38)
    }
    pub fn divider_color() -> Color {
        theme().outline_variant
    }
}

pub struct TooltipDefaults;

impl TooltipDefaults {
    pub const SPACING: Dp = Dp(4.0);
    pub const PLAIN_HORIZONTAL_PADDING: Dp = Dp(8.0);
    pub const PLAIN_VERTICAL_PADDING: Dp = Dp(4.0);
    pub const PLAIN_MAX_WIDTH: Dp = Dp(200.0);
    pub const RICH_MAX_WIDTH: Dp = Dp(320.0);
    pub const RICH_HORIZONTAL_PADDING: Dp = Dp(16.0);
    pub const RICH_TITLE_TOP: Dp = Dp(28.0);
    pub const RICH_TEXT_TOP: Dp = Dp(4.0);
    pub const RICH_TEXT_BOTTOM: Dp = Dp(4.0);
    pub const RICH_TEXT_BASELINE_TOP: Dp = Dp(24.0);
    pub const RICH_TEXT_BASELINE_BOTTOM: Dp = Dp(16.0);
    pub const RICH_ACTION_MIN_HEIGHT: Dp = Dp(36.0);
    pub const RICH_ACTION_BOTTOM: Dp = Dp(8.0);
    pub const RICH_SHADOW_ELEVATION: Dp = Dp(3.0);
    pub const MIN_WIDTH: Dp = Dp(40.0);
    pub const MIN_HEIGHT: Dp = Dp(24.0);
    pub const CARET_SIZE: DpSize = DpSize {
        width: Dp(16.0),
        height: Dp(8.0),
    };
    pub const AUTO_DISMISS_TIMEOUT_MS: u64 = 1500;
    pub fn container_color() -> Color {
        theme().inverse_surface
    }
    pub fn content_color() -> Color {
        theme().inverse_on_surface
    }
    pub fn rich_container_color() -> Color {
        theme().surface_container
    }
    pub fn rich_content_color() -> Color {
        theme().on_surface_variant
    }
    pub fn rich_title_color() -> Color {
        theme().on_surface_variant
    }
    pub fn rich_action_color() -> Color {
        theme().primary
    }
}

pub struct PullToRefreshDefaults;

impl PullToRefreshDefaults {
    pub const THRESHOLD: Dp = Dp(80.0);
    pub fn indicator_color() -> Color {
        theme().on_surface_variant
    }
    pub fn container_color() -> Color {
        Color::TRANSPARENT
    }
}

pub struct AlertDialogDefaults;

impl AlertDialogDefaults {
    pub const MIN_WIDTH: Dp = Dp(280.0);
    pub const MAX_WIDTH: Dp = Dp(560.0);
    pub const HORIZONTAL_PADDING: Dp = Dp(24.0);
    pub fn scrim_color() -> Color {
        theme().scrim.with_alpha(153)
    }
}

pub struct OutlinedTextFieldDefaults;

impl OutlinedTextFieldDefaults {
    pub const MIN_HEIGHT: Dp = Dp(56.0);
    pub const MIN_WIDTH: Dp = Dp(280.0);
    pub const UNFOCUSED_BORDER_THICKNESS: Dp = Dp(1.0);
    pub const FOCUSED_BORDER_THICKNESS: Dp = Dp(2.0);
    pub const TEXT_FIELD_PADDING: Dp = Dp(16.0);
    pub const VERTICAL_PADDING_WITH_LABEL: Dp = Dp(8.0);

    pub fn label_color() -> Color {
        theme().on_surface_variant
    }
    pub fn focused_label_color() -> Color {
        theme().primary
    }
    pub fn error_label_color() -> Color {
        theme().error
    }
    pub fn input_color() -> Color {
        theme().on_surface
    }
    pub fn disabled_input_color() -> Color {
        theme().on_surface.with_alpha_f32(0.38)
    }
    pub fn supporting_color() -> Color {
        theme().on_surface_variant
    }
    pub fn placeholder_color() -> Color {
        theme().on_surface_variant
    }
    pub fn leading_icon_color() -> Color {
        theme().on_surface_variant
    }
    pub fn trailing_icon_color() -> Color {
        theme().on_surface_variant
    }
    pub fn unfocused_border_color() -> Color {
        theme().outline
    }
    pub fn focused_border_color() -> Color {
        theme().primary
    }
    pub fn error_border_color() -> Color {
        theme().error
    }
    pub fn cursor_color() -> Color {
        theme().primary
    }
    pub fn container_color() -> Color {
        Color::TRANSPARENT
    }
}

pub struct DatePickerDefaults;

impl DatePickerDefaults {
    pub const CONTAINER_WIDTH: Dp = Dp(360.0);
    pub const CONTAINER_HEIGHT: Dp = Dp(568.0);
    pub const HEADER_CONTAINER_HEIGHT: Dp = Dp(120.0);
    pub const DATE_CELL_SIZE: Dp = Dp(40.0);
    pub const STATE_LAYER_HEIGHT: Dp = Dp(40.0);
    pub const YEAR_CELL_HEIGHT: Dp = Dp(36.0);
    pub const YEAR_CELL_WIDTH: Dp = Dp(72.0);
    pub const TODAY_BORDER_WIDTH: Dp = Dp(1.0);
    pub const HORIZONTAL_PADDING: Dp = Dp(12.0);
    pub const CONFIRM_LABEL: &str = "OK";
    pub const DISMISS_LABEL: &str = "Cancel";

    pub fn container_color() -> Color {
        theme().surface_container_high
    }
    pub fn header_color() -> Color {
        theme().on_surface_variant
    }
    pub fn weekday_color() -> Color {
        theme().on_surface
    }
    pub fn day_color() -> Color {
        theme().on_surface
    }
    pub fn selected_day_color() -> Color {
        theme().on_primary
    }
    pub fn selected_day_container_color() -> Color {
        theme().primary
    }
    pub fn today_content_color() -> Color {
        theme().primary
    }
    pub fn today_border_color() -> Color {
        theme().primary
    }
    pub fn year_selected_container_color() -> Color {
        theme().primary
    }
    pub fn year_selected_content_color() -> Color {
        theme().on_primary
    }
    pub fn year_unselected_content_color() -> Color {
        theme().on_surface_variant
    }
}

pub struct TimePickerDefaults;

impl TimePickerDefaults {
    pub const CLOCK_DIAL_CONTAINER_SIZE: Dp = Dp(256.0);
    pub const CLOCK_DIAL_MIN_CONTAINER_SIZE: Dp = Dp(200.0);
    pub const PERIOD_SELECTOR_HORIZONTAL_WIDTH: Dp = Dp(216.0);
    pub const PERIOD_SELECTOR_HORIZONTAL_HEIGHT: Dp = Dp(38.0);
    pub const PERIOD_SELECTOR_VERTICAL_WIDTH: Dp = Dp(52.0);
    pub const PERIOD_SELECTOR_VERTICAL_HEIGHT: Dp = Dp(80.0);
    pub const TIME_SELECTOR_CONTAINER_WIDTH: Dp = Dp(96.0);
    pub const TIME_SELECTOR_CONTAINER_HEIGHT: Dp = Dp(80.0);
    pub const TIME_SELECTOR_24H_WIDTH: Dp = Dp(114.0);
    pub const MAX_HEIGHT: Dp = Dp(384.0);
    pub const CONFIRM_LABEL: &str = "OK";
    pub const DISMISS_LABEL: &str = "Cancel";

    pub fn clock_dial_color() -> Color {
        theme().surface_container_highest
    }
    pub fn clock_dial_selected_content_color() -> Color {
        theme().on_primary
    }
    pub fn clock_dial_unselected_content_color() -> Color {
        theme().on_surface
    }
    pub fn selector_color() -> Color {
        theme().primary
    }
    pub fn container_color() -> Color {
        theme().surface_container_high
    }
    pub fn period_selector_selected_container_color() -> Color {
        theme().tertiary_container
    }
    pub fn period_selector_unselected_container_color() -> Color {
        Color::TRANSPARENT
    }
    pub fn period_selector_selected_content_color() -> Color {
        theme().on_tertiary_container
    }
    pub fn period_selector_unselected_content_color() -> Color {
        theme().on_surface_variant
    }
    pub fn period_selector_border_color() -> Color {
        theme().outline
    }
    pub fn time_selector_selected_container_color() -> Color {
        theme().primary_container
    }
    pub fn time_selector_selected_content_color() -> Color {
        theme().on_primary_container
    }
    pub fn time_selector_unselected_container_color() -> Color {
        theme().surface_container_highest
    }
    pub fn time_selector_unselected_content_color() -> Color {
        theme().on_surface
    }
    pub fn time_selector_separator_color() -> Color {
        theme().on_surface
    }
}

pub struct SwipeToDismissDefaults;

impl SwipeToDismissDefaults {
    pub const POSITIONAL_THRESHOLD: Dp = Dp(56.0);
    pub const DISMISS_THRESHOLD: Dp = Dp(150.0);
    pub const DISMISSED_OFFSET: Dp = Dp(300.0);
    pub const MAX_WIDTH: Dp = Dp(400.0);
}

pub struct SplitButtonDefaults;

impl SplitButtonDefaults {
    pub const SPACING: Dp = Dp(2.0);
    pub const LEADING_BUTTON_MIN_WIDTH: Dp = Dp(48.0);

    pub const XSMALL_CONTAINER_HEIGHT: Dp = Dp(32.0);
    pub const SMALL_CONTAINER_HEIGHT: Dp = Dp(40.0); // SplitButtonSmallTokens.ContainerHeight
    pub const MEDIUM_CONTAINER_HEIGHT: Dp = Dp(56.0);
    pub const LARGE_CONTAINER_HEIGHT: Dp = Dp(96.0);
    pub const XLARGE_CONTAINER_HEIGHT: Dp = Dp(136.0);

    pub const OUTER_CORNER_SIZE: Dp = Dp(f32::INFINITY); // ShapeDefaults.CornerFull equivalent
    pub const SMALL_INNER_CORNER_SIZE: Dp = Dp(4.0);
    pub const XSMALL_INNER_CORNER_SIZE: Dp = Dp(4.0);
    pub const MEDIUM_INNER_CORNER_SIZE: Dp = Dp(4.0);
    pub const LARGE_INNER_CORNER_SIZE: Dp = Dp(8.0);
    pub const XLARGE_INNER_CORNER_SIZE: Dp = Dp(12.0);

    pub const XSMALL_INNER_CORNER_SIZE_PRESSED: Dp = Dp(8.0);
    pub const SMALL_INNER_CORNER_SIZE_PRESSED: Dp = Dp(12.0);
    pub const MEDIUM_INNER_CORNER_SIZE_PRESSED: Dp = Dp(12.0);
    pub const LARGE_INNER_CORNER_SIZE_PRESSED: Dp = Dp(20.0);
    pub const XLARGE_INNER_CORNER_SIZE_PRESSED: Dp = Dp(20.0);

    pub const LEADING_ICON_SIZE: Dp = Dp(18.0);
    pub const TRAILING_ICON_SIZE: Dp = Dp(22.0);
    pub const XSMALL_TRAILING_ICON_SIZE: Dp = Dp(22.0);
    pub const MEDIUM_TRAILING_ICON_SIZE: Dp = Dp(26.0);
    pub const LARGE_TRAILING_ICON_SIZE: Dp = Dp(38.0);
    pub const XLARGE_TRAILING_ICON_SIZE: Dp = Dp(50.0);

    /// `LeadingButtonTrailingSpace` (12.0).
    pub fn small_leading_content_padding() -> PaddingValues {
        PaddingValues {
            left: Dp(16.0),
            right: Dp(12.0),
            top: Dp(0.0),
            bottom: Dp(0.0),
        }
    }

    /// `TrailingButtonTrailingSpace` (13.0).
    pub fn small_trailing_content_padding() -> PaddingValues {
        PaddingValues {
            left: Dp(13.0),
            right: Dp(13.0),
            top: Dp(0.0),
            bottom: Dp(0.0),
        }
    }

    /// Content padding for an extra-small leading button.
    /// `LeadingButtonTrailingSpace` (10.0).
    pub fn xsmall_leading_content_padding() -> PaddingValues {
        PaddingValues {
            left: Dp(12.0),
            right: Dp(10.0),
            top: Dp(0.0),
            bottom: Dp(0.0),
        }
    }

    /// Content padding for an extra-small trailing button.
    /// `TrailingButtonTrailingSpace` (13.0).
    pub fn xsmall_trailing_content_padding() -> PaddingValues {
        PaddingValues {
            left: Dp(13.0),
            right: Dp(13.0),
            top: Dp(0.0),
            bottom: Dp(0.0),
        }
    }

    /// `LeadingButtonTrailingSpace` (24.0).
    pub fn medium_leading_content_padding() -> PaddingValues {
        PaddingValues {
            left: Dp(24.0),
            right: Dp(24.0),
            top: Dp(0.0),
            bottom: Dp(0.0),
        }
    }

    /// `TrailingButtonTrailingSpace` (15.0).
    pub fn medium_trailing_content_padding() -> PaddingValues {
        PaddingValues {
            left: Dp(15.0),
            right: Dp(15.0),
            top: Dp(0.0),
            bottom: Dp(0.0),
        }
    }

    pub fn large_leading_content_padding() -> PaddingValues {
        PaddingValues {
            left: Dp(48.0),
            right: Dp(48.0),
            top: Dp(0.0),
            bottom: Dp(0.0),
        }
    }

    pub fn large_trailing_content_padding() -> PaddingValues {
        PaddingValues {
            left: Dp(29.0),
            right: Dp(29.0),
            top: Dp(0.0),
            bottom: Dp(0.0),
        }
    }

    pub fn xlarge_leading_content_padding() -> PaddingValues {
        PaddingValues {
            left: Dp(64.0),
            right: Dp(64.0),
            top: Dp(0.0),
            bottom: Dp(0.0),
        }
    }

    pub fn xlarge_trailing_content_padding() -> PaddingValues {
        PaddingValues {
            left: Dp(43.0),
            right: Dp(43.0),
            top: Dp(0.0),
            bottom: Dp(0.0),
        }
    }
}

pub struct ButtonGroupDefaults;

impl ButtonGroupDefaults {
    pub const EXPANDED_RATIO: f32 = 0.15;

    /// -> used for unconnected (standard) button groups.
    pub const STANDARD_GAP: Dp = Dp(12.0);

    /// -> used for connected button groups.
    pub const CONNECTED_GAP: Dp = Dp(2.0);

    pub const CONTAINER_HEIGHT: Dp = Dp(40.0);

    // Connected button group shape helpers (shapes for leading/middle/trailing items)

    pub const CONNECTED_INNER_CORNER: Dp = Dp(8.0); // ConnectedButtonGroupSmallTokens.InnerCornerCornerSize
    pub const CONNECTED_PRESSED_INNER_CORNER: Dp = Dp(4.0); // PressedInnerCornerCornerSize
    pub const CONNECTED_CHECKED_CORNER: Dp = Dp(f32::INFINITY);
    pub const CONNECTED_OUTER_CORNER: Dp = Dp(f32::INFINITY);
}

pub struct CarouselDefaults;

impl CarouselDefaults {
    pub const MIN_SMALL_ITEM_SIZE: Dp = Dp(40.0);
    pub const MAX_SMALL_ITEM_SIZE: Dp = Dp(56.0);
    pub const ANCHOR_SIZE: Dp = Dp(10.0);
}

pub struct FloatingToolbarDefaults;

impl FloatingToolbarDefaults {
    pub const SHAPE_RADIUS: Dp = Dp(28.0);
    pub const CONTAINER_HEIGHT: Dp = Dp(64.0);
    pub const CONTAINER_EXPANDED_ELEVATION: Dp = Dp(1.0);
    pub const CONTAINER_COLLAPSED_ELEVATION: Dp = Dp(0.0);
    pub fn container_color() -> Color {
        theme().surface_container
    }
    pub fn content_color() -> Color {
        theme().on_surface_variant
    }
    /// Vibrant toolbar container (Compose `FloatingToolbarTokens.VibrantContainerColor`
    /// = `primaryContainer`).
    pub fn vibrant_container_color() -> Color {
        theme().primary_container
    }
    pub fn vibrant_content_color() -> Color {
        theme().on_primary_container
    }
    pub fn vibrant_fab_container_color() -> Color {
        theme().tertiary_container
    }
    pub fn vibrant_fab_content_color() -> Color {
        theme().on_tertiary_container
    }
}
