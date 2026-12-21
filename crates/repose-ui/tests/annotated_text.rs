use std::collections::HashMap;

use repose_core::*;
use repose_ui::layout::LayoutEngine;
use repose_ui::{AnnotatedText, Interactions, TextStyle};

#[test]
fn annotated_text_spans_tile_the_line() {
    let mut builder = AnnotatedStringBuilder::new();
    builder.push("Hello ");
    builder.push_color("world", Color::from_rgb(255, 0, 0));
    builder.push(" tail");
    let annotated = builder.build();
    for direction in [TextDirection::Ltr, TextDirection::Rtl] {
        locals::with_text_direction(direction, || {
            let view = AnnotatedText(annotated.clone()).size(Sp(16.0));
            let mut engine = LayoutEngine::new();
            let (scene, _, _) = engine.layout_frame(
                &view,
                (320, 60),
                &HashMap::new(),
                &Interactions::default(),
                None,
            );
            let mut rects: Vec<Rect> = scene
                .nodes
                .iter()
                .filter_map(|node| match node {
                    SceneNode::Text { rect, .. } => Some(*rect),
                    _ => None,
                })
                .collect();
            rects.sort_by(|a, b| a.x.total_cmp(&b.x));
            assert_eq!(rects.len(), 3, "{direction:?}: {rects:?}");
            for pair in rects.windows(2) {
                assert!(
                    (pair[1].x - (pair[0].x + pair[0].w)).abs() < 0.5,
                    "{direction:?}: spans overlap or leave a gap: {rects:?}"
                );
            }
        })
    }
}
