#![allow(non_snake_case)]

use repose_core::*;
use repose_ui::{Box, ViewExt, ZStack};

/// Small label shown above its content (Compose `Label`).
///
/// The label floats over the content - shown while it is pressed, dragged or
/// hovered through `interaction_source` - and never takes layout space.
pub fn Label(label: View, modifier: Modifier, content: View) -> View {
    LabelWithInteractions(label, modifier, None, false, content)
}

/// [`Label`] with the interaction source that drives it and a persistent mode
/// (Compose `Label(interactionSource, isPersistent)`).
pub fn LabelWithInteractions(
    label: View,
    modifier: Modifier,
    interaction_source: Option<MutableInteractionSource>,
    is_persistent: bool,
    content: View,
) -> View {
    let id = remember(unique_component_id);
    let source = interaction_source.unwrap_or_else(|| {
        (*remember_with_key(format!("label_source_{id}"), MutableInteractionSource::new)).clone()
    });
    let read = source.source();
    let visible = is_persistent
        || read.collect_is_hovered()
        || read.collect_is_pressed()
        || read.collect_is_dragged();

    let mut stack = ZStack(modifier);
    stack = stack.child(content);
    if visible {
        let mut engine = repose_ui::layout::LayoutEngine::new();
        let (_, height) =
            engine.intrinsic_size(&label, repose_ui::layout::IntrinsicSizeMode::MaxContent);
        let lift = Px(height).to_dp().0 + LabelDefaults::SPACING.0;
        stack = stack.child(
            Box(Modifier::new()
                .absolute()
                .inset(Some(Dp::ZERO), Some(Dp::ZERO), Some(Dp::ZERO), None)
                .offset(Dp::ZERO, Dp(-lift))
                .align_items(AlignItems::CENTER)
                .justify_content(JustifyContent::CENTER)
                .hit_passthrough())
            .child(label),
        );
    }
    stack
}

pub struct LabelDefaults;

impl LabelDefaults {
    pub const SPACING: Dp = Dp(4.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use repose_ui::Interactions;
    use repose_ui::layout::LayoutEngine;
    use std::collections::HashMap;

    fn rect_of(scene: &Scene, color: Color) -> Option<Rect> {
        scene.nodes.iter().find_map(|node| match node {
            SceneNode::Rect {
                rect,
                brush: Brush::Solid(fill),
                ..
            } if *fill == color => Some(*rect),
            _ => None,
        })
    }

    #[test]
    fn the_label_floats_above_the_content_without_taking_space() {
        let source = MutableInteractionSource::new();
        let config = source.clone();
        let white = Color::WHITE;
        let black = Color::BLACK;
        let mut engine = LayoutEngine::new();
        let mut layout = |emit: Option<Interaction>| {
            if let Some(interaction) = emit {
                source.emit(interaction);
            }
            let view = Box(Modifier::new().padding(Dp(50.0))).child(LabelWithInteractions(
                Box(Modifier::new().size(Dp(60.0), Dp(20.0)).background(white)),
                Modifier::new(),
                Some(config.clone()),
                false,
                Box(Modifier::new().size(Dp(100.0), Dp(40.0)).background(black)),
            ));
            let (scene, _, _) = engine.layout_frame(
                &view,
                (300, 200),
                &HashMap::new(),
                &Interactions::default(),
                None,
            );
            (rect_of(&scene, black), rect_of(&scene, white))
        };

        let (content, label) = layout(None);
        assert_eq!(
            content,
            Some(Rect {
                x: 50.0,
                y: 50.0,
                w: 100.0,
                h: 40.0
            })
        );
        assert_eq!(label, None, "hidden until interacted with");

        let (content, label) = layout(Some(Interaction::HoverEnter));
        assert_eq!(
            content,
            Some(Rect {
                x: 50.0,
                y: 50.0,
                w: 100.0,
                h: 40.0
            }),
            "the label must not move the content"
        );
        let label = label.expect("label shown on hover");
        assert_eq!(
            (label.x, label.w),
            (70.0, 60.0),
            "label centered over the content"
        );
        assert!(
            (label.y + label.h - (50.0 - LabelDefaults::SPACING.0)).abs() < 0.01,
            "label sits above the content: {label:?}"
        );

        let (_, label) = layout(Some(Interaction::HoverLeave));
        assert_eq!(label, None, "label hides when the interaction ends");
    }
}
