#![allow(non_snake_case)]

use repose_core::*;
use repose_ui::{Box, Text, TextStyle as _, ViewExt};

use super::*;

/// Configuration for [`Badge`].
#[derive(Clone, Debug)]
pub struct BadgeConfig {
    pub modifier: Modifier,
    pub container_color: Color,
    pub content_color: Color,
}

impl Default for BadgeConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            container_color: BadgeDefaults::container_color(),
            content_color: BadgeDefaults::content_color(),
        }
    }
}

/// M3 Badge - a small notification indicator. If `content` is `None`, shows a
/// small 6dp dot. Otherwise shows the content inside a 16dp pill.
pub fn Badge(content: Option<View>, config: BadgeConfig) -> View {
    match content {
        None => Box(Modifier::new()
            .min_width(BadgeDefaults::DOT_SIZE)
            .min_height(BadgeDefaults::DOT_SIZE)
            .background(config.container_color)
            .clip_rounded(BadgeDefaults::DOT_SIZE * 0.5)
            .flex_shrink(0.0)
            .then(config.modifier)),
        Some(view) => Box(Modifier::new()
            .min_width(BadgeDefaults::LABEL_MIN_WIDTH)
            .min_height(BadgeDefaults::LABEL_HEIGHT)
            .background(config.container_color)
            .clip_rounded(BadgeDefaults::LABEL_HEIGHT * 0.5)
            .padding_values(PaddingValues {
                left: Dp(4.0),
                right: Dp(4.0),
                top: Dp(0.0),
                bottom: Dp(0.0),
            })
            .align_items(AlignItems::CENTER)
            .justify_content(JustifyContent::CENTER)
            .flex_shrink(0.0)
            .then(config.modifier))
        .child(view),
    }
}

pub fn TextBadge(label: impl Into<String>, config: BadgeConfig) -> View {
    Badge(
        Some(
            Text(label)
                .size(theme().typography.label_small)
                .font_weight(FontWeight::MEDIUM)
                .letter_spacing(Sp(0.5))
                .line_height(Sp(16.0))
                .color(config.content_color),
        ),
        config,
    )
}

/// Configuration for [`BadgedBox`].
#[derive(Clone, Debug)]
pub struct BadgedBoxConfig {
    pub modifier: Modifier,
    /// Horizontal offset for the badge when it's a small dot.
    pub dot_offset_x: Dp,
    /// Vertical offset for the badge when it's a small dot.
    pub dot_offset_y: Dp,
    /// Horizontal offset for the badge when it has content.
    pub content_offset_x: Dp,
    /// Vertical offset for the badge when it has content.
    pub content_offset_y: Dp,
    /// When true, use `content_offset_*` (labeled badge). When false, use `dot_offset_*`.
    pub has_content: bool,
}

impl Default for BadgedBoxConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            dot_offset_x: BadgeDefaults::DOT_OFFSET_X,
            dot_offset_y: BadgeDefaults::DOT_OFFSET_Y,
            content_offset_x: BadgeDefaults::CONTENT_OFFSET_X,
            content_offset_y: BadgeDefaults::CONTENT_OFFSET_Y,
            has_content: false,
        }
    }
}

/// Wraps `content` and shows a `badge` anchored to the top-end corner.
pub fn BadgedBox(badge: View, content: View, config: BadgedBoxConfig) -> View {
    let instance_id = remember(unique_component_id);
    let badge_size =
        remember_mutable_with_key(format!("badged_size_{instance_id}"), || (0.0f32, 0.0f32));
    let (measured_w, measured_h) = *badge_size.get();
    let has_content = config.has_content || measured_w > Dp(6.0).to_px().0;
    let (top, right) = if has_content {
        (
            config.content_offset_y - Px(measured_h).to_dp(),
            config.content_offset_x - Px(measured_w).to_dp(),
        )
    } else {
        (
            config.dot_offset_y - Px(measured_h).to_dp(),
            config.dot_offset_x - Px(measured_w).to_dp(),
        )
    };
    let size_capture = badge_size.clone();
    Box(config.modifier.flex_shrink(0.0)).child((
        content,
        Box(Modifier::new()
            .absolute()
            .inset(None, Some(top), Some(right), None)
            .flex_shrink(0.0)
            .on_size_changed(move |size| {
                let current = *size_capture.get();
                if current != (size.x, size.y) {
                    size_capture.set((size.x, size.y));
                }
            })
            .hit_passthrough())
        .child(badge),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_badge_uses_label_small_and_badge_foreground() {
        let foreground = Color::from_rgb(20, 40, 60);
        let badge = TextBadge(
            "99+",
            BadgeConfig {
                content_color: foreground,
                ..Default::default()
            },
        );
        let ViewKind::Text {
            color,
            font_size,
            font_weight,
            letter_spacing,
            line_height,
            ..
        } = &badge.children[0].kind
        else {
            panic!("expected badge text");
        };
        assert_eq!(*color, foreground);
        assert_eq!(*font_size, theme().typography.label_small);
        assert_eq!(*font_weight, FontWeight::MEDIUM);
        assert_eq!(*letter_spacing, Sp(0.5));
        assert_eq!(*line_height, Sp(16.0));
    }
}
