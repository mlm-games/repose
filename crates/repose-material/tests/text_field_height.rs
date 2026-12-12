use repose_core::locals::{Density, with_density};
use repose_core::*;
use repose_material::material3::{OutlinedTextFieldConfig, OutlinedTextFieldState};
use repose_ui::TextFieldState;
use repose_ui::layout::LayoutEngine;
use repose_ui::{Interactions, Row, ViewExt};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

fn field_height(engine: &mut LayoutEngine, root: &repose_core::View) -> f32 {
    let (scene, _, _) = engine.layout_frame(
        root,
        (1080, 2400),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    scene
        .nodes
        .iter()
        .filter_map(|node| match node {
            SceneNode::Rect { rect, .. } if rect.w > 500.0 => Some(rect.h),
            _ => None,
        })
        .fold(0.0f32, f32::max)
}

#[test]
fn multiline_field_hugs_line_count() {
    with_density(Density { scale: 2.75 }, || {
        let state = Rc::new(RefCell::new(TextFieldState::new()));
        state.borrow_mut().text = "hello".to_string();
        let build = |state: Rc<RefCell<TextFieldState>>| {
            Row(Modifier::new().fill_max_width()).child(OutlinedTextFieldState(
                Modifier::new().weight(1.0),
                state,
                |_| {},
                OutlinedTextFieldConfig {
                    single_line: false,
                    ..Default::default()
                },
            ))
        };
        let mut engine = LayoutEngine::new();
        let one_line = field_height(&mut engine, &build(state.clone()));
        assert!(
            one_line >= 56.0 * 2.75 - 1.0,
            "field should keep the 56dp minimum, got {one_line}px"
        );
        assert!(
            one_line < 72.0 * 2.75,
            "one-line field should hug one line, got {one_line}px"
        );

        state.borrow_mut().text = "one\ntwo\nthree".to_string();
        let three_lines = field_height(&mut engine, &build(state.clone()));
        assert!(
            three_lines > one_line + 44.0,
            "three-line field should grow past the minimum, was {one_line}px now {three_lines}px"
        );
        assert!(
            three_lines < 100.0 * 2.75,
            "three-line field should not use the old fixed height, got {three_lines}px"
        );

        state.borrow_mut().text =
            "one two three four five six seven eight nine ten eleven twelve thirteen fourteen"
                .to_string();
        let wrapped = field_height(&mut engine, &build(state.clone()));
        assert!(
            wrapped > one_line + 10.0,
            "long text should wrap and grow past the minimum, was {one_line}px got {wrapped}px"
        );
        assert!(
            wrapped < 120.0 * 2.75,
            "wrapped field should hug its lines, got {wrapped}px"
        );
    });
}
