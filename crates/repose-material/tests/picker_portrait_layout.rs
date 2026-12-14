use repose_core::*;
use repose_material::material3::*;
use repose_ui::Text;
use repose_ui::overlay::{OverlayHandle, with_ambient_overlay};
use repose_ui_test::UiTest;
use std::rc::Rc;

fn extents(nodes: &[SceneNode]) -> (f32, f32, f32, f32) {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = 0.0f32;
    let mut max_y = 0.0f32;
    for node in nodes {
        let r = match node {
            SceneNode::Rect { rect, .. }
            | SceneNode::Border { rect, .. }
            | SceneNode::ShapeRect { rect, .. }
            | SceneNode::ShapeBorder { rect, .. }
            | SceneNode::Text { rect, .. }
            | SceneNode::Ellipse { rect, .. }
            | SceneNode::EllipseBorder { rect, .. }
            | SceneNode::Image { rect, .. }
            | SceneNode::ImageBlended { rect, .. }
            | SceneNode::Coverage { rect, .. }
            | SceneNode::Shadow { rect, .. } => rect,
            _ => continue,
        };
        min_x = min_x.min(r.x);
        min_y = min_y.min(r.y);
        max_x = max_x.max(r.x + r.w);
        max_y = max_y.max(r.y + r.h);
    }
    (min_x, min_y, max_x, max_y)
}

fn dialog_root<F: FnMut() -> View + 'static>(build: F) -> impl FnMut() -> View + 'static {
    let overlay = OverlayHandle::new();
    let build = Rc::new(std::cell::RefCell::new(build));
    move || {
        let overlay = overlay.clone();
        let build = build.clone();
        let view = with_ambient_overlay(overlay.clone(), move || (build.borrow_mut())());
        overlay.host(Modifier::new().fill_max_size(), view)
    }
}

fn assert_fits_width(label: &str, size: (u32, u32), content: impl FnMut() -> View + 'static) {
    let harness = UiTest::new(size, content);
    harness.pump();
    harness.pump();
    let frame = harness.frame();
    let (min_x, _, max_x, _) = extents(&frame.scene.nodes);
    assert!(
        max_x <= size.0 as f32 + 0.5 && min_x >= -0.5,
        "{label} at {size:?} escapes horizontally: x[{min_x}..{max_x}]"
    );
}

#[test]
fn date_picker_fits_narrow_portrait_widths() {
    for size in [(320, 568), (360, 640)] {
        let state: Rc<DatePickerState> = Rc::new(DatePickerState::new(2026, 11, 23));
        assert_fits_width("DatePicker", size, move || {
            DatePicker(
                state.clone(),
                Rc::new(|_, _, _| {}),
                Rc::new(|| {}),
                DatePickerConfig::default(),
            )
        });
    }
    for size in [(320, 568), (360, 640)] {
        let dialog = Rc::new(DialogState::new());
        dialog.show();
        let state: Rc<DatePickerState> = Rc::new(DatePickerState::new(2026, 11, 23));
        assert_fits_width(
            "DatePickerInDialog",
            size,
            dialog_root(move || {
                Dialog(
                    dialog.clone(),
                    Modifier::new(),
                    Default::default(),
                    DatePicker(
                        state.clone(),
                        Rc::new(|_, _, _| {}),
                        Rc::new(|| {}),
                        DatePickerConfig::default(),
                    ),
                )
            }),
        );
    }
}

#[test]
fn time_picker_dialogs_use_horizontal_layout_in_short_landscape() {
    for size in [(568, 320), (640, 360)] {
        let dialog = Rc::new(DialogState::new());
        dialog.show();
        let time = Rc::new(TimePickerState::new(9, 30));
        let harness = UiTest::new(
            size,
            dialog_root(move || {
                TimePicker24HourDialog(
                    dialog.clone(),
                    time.clone(),
                    Text("Title"),
                    TextButton(
                        Modifier::new(),
                        || {},
                        ButtonConfig::default(),
                        || Text("Cancel"),
                    ),
                    TextButton(
                        Modifier::new(),
                        || {},
                        ButtonConfig::default(),
                        || Text("OK"),
                    ),
                )
            }),
        );
        harness.pump();
        harness.pump();
        let frame = harness.frame();
        let (min_x, _, max_x, max_y) = extents(&frame.scene.nodes);
        assert!(
            max_x <= size.0 as f32 + 0.5 && min_x >= -0.5,
            "TimePicker24HourDialog at {size:?} escapes horizontally: x[{min_x}..{max_x}]"
        );
        assert!(
            max_y <= size.1 as f32 + 24.0,
            "TimePicker24HourDialog at {size:?} is taller than the window (vertical layout?): max_y={max_y}"
        );
    }
}
