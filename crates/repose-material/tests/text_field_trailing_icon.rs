use repose_core::locals::{Density, with_density};
use repose_core::*;
use repose_material::material3::{OutlinedTextFieldConfig, OutlinedTextFieldState};
use repose_ui::TextFieldState;
use repose_ui::layout::LayoutEngine;
use repose_ui::{Box as RBox, Interactions, Row, ViewExt};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[test]
fn long_text_keeps_the_trailing_icon_inside_the_field() {
    with_density(Density { scale: 1.0 }, || {
        let state = Rc::new(RefCell::new(TextFieldState::new()));
        state.borrow_mut().text = "https://matrix-client.matrix.org/".to_string();
        let root = Row(Modifier::new().fill_max_width()).child(OutlinedTextFieldState(
            Modifier::new().width(Dp(280.0)),
            state,
            |_| {},
            OutlinedTextFieldConfig {
                single_line: true,
                trailing_icon: Some(RBox(
                    Modifier::new()
                        .size(Dp(24.0), Dp(24.0))
                        .background(Color::WHITE),
                )),
                ..Default::default()
            },
        ));
        let (scene, _, _) = LayoutEngine::new().layout_frame(
            &root,
            (400, 200),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        let icon = scene
            .nodes
            .iter()
            .filter_map(|node| match node {
                SceneNode::Rect { rect, .. }
                    if (rect.w - 24.0).abs() < 2.0 && (rect.h - 24.0).abs() < 2.0 =>
                {
                    Some(*rect)
                }
                _ => None,
            })
            .next()
            .expect("the trailing icon is painted");
        assert!(
            icon.x >= 0.0 && icon.x + icon.w <= 280.0 + 0.5,
            "the trailing icon must stay inside the field: {icon:?}"
        );
    });
}
