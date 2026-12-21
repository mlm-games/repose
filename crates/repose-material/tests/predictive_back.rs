use repose_core::*;
use repose_material::material3::*;
use repose_ui::{Box, ViewExt};
use repose_ui_test::UiTest;
use std::rc::Rc;

#[test]
fn predictive_back_scales_only_the_top_overlay_and_cancels() {
    let sheet = Rc::new(SheetState::new(Dp(56.0)));
    let search = Rc::new(SearchBarState::new());
    let s = sheet.clone();
    let q = search.clone();
    let ui = UiTest::new((400, 800), move || {
        Box(Modifier::new().fill_max_size()).child((
            ModalBottomSheet(
                s.clone(),
                Modifier::new(),
                Box(Modifier::new().height(Dp(300.0))),
                BottomSheetConfig {
                    show_drag_handle: false,
                    ..Default::default()
                },
            ),
            ExpandedFullScreenSearchBar(
                q.clone(),
                Box(Modifier::new()),
                Modifier::new(),
                ExpandedFullScreenSearchBarConfig::default(),
                Box(Modifier::new()),
            ),
        ))
    });
    sheet.show();
    ui.pump();
    ui.advance_frames(90);
    let scales = || {
        ui.frame()
            .scene
            .nodes
            .iter()
            .filter_map(|n| match n {
                SceneNode::PushTransform { transform }
                    if transform.scale_x != 1.0 || transform.scale_y != 1.0 =>
                {
                    Some((transform.scale_x, transform.scale_y))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    back::set_gesture(true, 1.0);
    ui.pump();
    let transforms = scales();
    assert!(
        transforms
            .iter()
            .any(|&(x, y)| (x - 0.88).abs() < 0.001 && (y - 0.92).abs() < 0.001),
        "{transforms:?}"
    );
    assert!(
        transforms
            .iter()
            .any(|&(x, y)| x == 1.0 && (y - 0.88 / 0.92).abs() < 0.001)
    );
    back::cancel();
    ui.advance_frames(32);
    assert!(scales().is_empty());
    search.collapsed_layout_rect.set((48.0, 32.0, 296.0, 56.0));
    search.expand();
    ui.pump();
    ui.advance_frames(90);
    for (edge, x) in [(back::SwipeEdge::Left, 32.0), (back::SwipeEdge::Right, 8.0)] {
        back::set_edge(edge);
        back::set_gesture(true, 1.0);
        ui.pump();
        assert!(scales().is_empty());
        assert!(ui.frame().scene.nodes.iter().any(|n| matches!(n, SceneNode::Rect {rect, ..} if rect.w == 360.0 && rect.h == 720.0 && rect.x == x)));
        back::cancel();
        ui.advance_frames(32);
        assert!(search.is_expanded());
    }
    ui.press_key(Key::Escape);
    assert!(!search.is_expanded());
    assert!(sheet.is_visible());
}
