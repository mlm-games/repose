use std::rc::Rc;

use repose_core::*;
use repose_material::material3::*;
use repose_ui::overlay::SnackbarAction;
use repose_ui::{Column, ViewExt};
use repose_ui_test::UiTest;

fn text_rects(
    direction: TextDirection,
    size: (u32, u32),
    build: impl Fn() -> View + 'static,
) -> Vec<(String, Rect)> {
    locals::with_text_direction(direction, || {
        let ui = UiTest::new(size, build);
        ui.advance_frames(6);
        ui.frame()
            .scene
            .nodes
            .iter()
            .filter_map(|node| match node {
                SceneNode::Text { rect, text, .. } => Some((text.to_string(), *rect)),
                _ => None,
            })
            .collect()
    })
}

fn rect_of(rects: &[(String, Rect)], text: &str) -> Rect {
    rects
        .iter()
        .find(|(t, _)| t == text)
        .map(|(_, r)| *r)
        .unwrap_or_else(|| panic!("no text node {text:?} in {rects:?}"))
}

#[test]
fn snackbar_content_mirrors_in_rtl() {
    let build = || {
        Snackbar(
            "Message text",
            Some(SnackbarAction {
                label: "Action".into(),
                on_click: Rc::new(|| {}),
            }),
            Modifier::new(),
            SnackbarConfig::default(),
            false,
        )
    };
    let ltr = text_rects(TextDirection::Ltr, (400, 120), build);
    let rtl = text_rects(TextDirection::Rtl, (400, 120), build);
    let (lm, la) = (rect_of(&ltr, "Message text"), rect_of(&ltr, "Action"));
    let (rm, ra) = (rect_of(&rtl, "Message text"), rect_of(&rtl, "Action"));
    assert!(
        lm.x < la.x,
        "ltr message should lead the action: {lm:?} {la:?}"
    );
    assert!(
        ra.x < rm.x,
        "rtl action should lead the message: {ra:?} {rm:?}"
    );
    assert!(lm.x < 40.0, "ltr message hugs the start edge: {lm:?}");
    assert!(
        rm.x + rm.w > 360.0,
        "rtl message hugs the start edge: {rm:?}"
    );
}

#[test]
fn outlined_text_field_label_sits_in_the_border_cutout_in_both_directions() {
    for direction in [TextDirection::Ltr, TextDirection::Rtl] {
        locals::with_text_direction(direction, || {
            let ui = UiTest::new((320, 96), || {
                Column(Modifier::new().fill_max_size().padding(Dp(8.0))).child(OutlinedTextField(
                    Modifier::new().fill_max_width(),
                    "Text".to_string(),
                    |_| {},
                    OutlinedTextFieldConfig {
                        label: Some("Label".into()),
                        ..Default::default()
                    },
                ))
            });
            ui.advance_until_settled();
            let frame = ui.frame();
            let label = frame
                .scene
                .nodes
                .iter()
                .find_map(|node| match node {
                    SceneNode::Text { rect, text, .. } if text.as_ref() == "Label" => Some(*rect),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{direction:?}: no label text"));
            let hole = frame
                .scene
                .nodes
                .iter()
                .find_map(|node| match node {
                    SceneNode::PushClip {
                        rect,
                        op: ClipOp::Difference,
                        ..
                    } if rect.h < 30.0 => Some(*rect),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{direction:?}: no border cutout"));
            let center = label.x + label.w * 0.5;
            assert!(
                hole.x <= center && center <= hole.x + hole.w,
                "{direction:?}: label {label:?} outside cutout {hole:?}"
            );
            match direction {
                TextDirection::Ltr => assert!(label.x < 40.0, "{label:?}"),
                TextDirection::Rtl => assert!(label.x + label.w > 280.0, "{label:?}"),
            }
        })
    }
}
