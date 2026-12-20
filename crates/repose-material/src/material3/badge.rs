#![allow(non_snake_case)]

use std::cell::Cell;
use std::rc::Rc;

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
            .clip_rounded(Dp(999.0))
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
        .child(repose_ui::tint_content(view, config.content_color)),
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

/// Size of the enclosing navigation item in px, shared with the badges it
/// contains (Compose's `BadgeEndRuler` / `BadgeTopRuler`).
#[derive(Clone, Debug, Default)]
pub struct BadgeRuler {
    size: Rc<Cell<(f32, f32)>>,
}

impl BadgeRuler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&self, width_px: f32, height_px: f32) {
        self.size.set((width_px, height_px));
    }

    pub fn get(&self) -> (f32, f32) {
        self.size.get()
    }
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
    /// Bounds of the enclosing navigation item, when there is one.
    pub ruler: Option<BadgeRuler>,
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
            ruler: None,
        }
    }
}

/// Wraps `content` and shows a `badge` anchored to the top-end corner.
///
/// The badge is measured before layout (Compose's ruler-based placement), so
/// it lands in the right spot on the first frame. Placement mirrors under RTL
/// and clamps to the enclosing item's bounds when a [`BadgeRuler`] is given,
/// like Compose's `BadgeEndRuler` / `BadgeTopRuler`; without one the badge may
/// extend past the anchor, exactly like Compose's infinite default rulers.
pub fn BadgedBox(badge: View, content: View, config: BadgedBoxConfig) -> View {
    let mut measurer = repose_ui::layout::LayoutEngine::new();
    let (w_px, h_px) =
        measurer.intrinsic_size(&badge, repose_ui::layout::IntrinsicSizeMode::MaxContent);
    let measured_w = Px(w_px).to_dp();
    let measured_h = Px(h_px).to_dp();
    let has_content = config.has_content || measured_w > Dp(6.0);
    let (offset_x, offset_y) = if has_content {
        (config.content_offset_x, config.content_offset_y)
    } else {
        (config.dot_offset_x, config.dot_offset_y)
    };
    let rtl = locals::text_direction() == locals::TextDirection::Rtl;
    let offset_x_px = offset_x.to_px().0;
    let offset_y_px = offset_y.to_px().0;
    let measured_h_px = measured_h.to_px().0;
    let badge_w_px = w_px.max(1.0);
    let badge_h_px = h_px.max(1.0);
    let ruler = config.ruler.clone();
    let content_child = content;
    let badge_child = badge;
    let mut outer = Modifier::new().flex_shrink(0.0).then(config.modifier);
    outer.layout_content = Some(std::rc::Rc::new(move |viewport, _measure| {
        let parent_w = viewport.x.max(0.0);
        // Compose's rulers are supplied by the enclosing item and default to
        // infinity; the anchor is centered inside a navigation item.
        let (end_bound, top_bound) = match &ruler {
            Some(ruler) => {
                let (cw, ch) = ruler.get();
                if cw > 0.5 {
                    (
                        (cw + w_px) * 0.5 - badge_w_px,
                        if ch > 0.5 {
                            -(ch - badge_h_px) * 0.5
                        } else {
                            f32::NEG_INFINITY
                        },
                    )
                } else {
                    (f32::INFINITY, f32::NEG_INFINITY)
                }
            }
            None => (f32::INFINITY, f32::NEG_INFINITY),
        };
        let top = (offset_y_px - measured_h_px).max(top_bound);
        // Compose places with placeRelative, so RTL mirrors the LTR x: the
        // badge stays on the top-end corner, which is the left side in RTL.
        let left = if rtl {
            (offset_x_px - badge_w_px).max(parent_w - end_bound)
        } else {
            (parent_w - offset_x_px).min(end_bound)
        };
        let badge_mod = Modifier::new().absolute().inset(
            Some(Px(left).to_dp()),
            Some(Px(top).to_dp()),
            None,
            None,
        );
        vec![
            content_child.clone(),
            Box(badge_mod.flex_shrink(0.0).hit_passthrough()).child(badge_child.clone()),
        ]
    }));
    Box(outer)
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
                inline_content: None,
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
        assert_eq!(*font_size, theme().typography.label_small.font_size);
        assert_eq!(*font_weight, FontWeight::MEDIUM);
        assert_eq!(*letter_spacing, Sp(0.5));
        assert_eq!(*line_height, Sp(16.0));
    }
}
