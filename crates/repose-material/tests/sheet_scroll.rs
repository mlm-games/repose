use repose_core::*;
use repose_material::material3::*;
use repose_ui::scroll::{ScrollArea, ScrollState};
use repose_ui::{Box, Column};
use repose_ui_test::UiTest;
use std::rc::Rc;

fn sheet() -> (UiTest, Rc<SheetState>, Rc<ScrollState>) {
    let sheet = Rc::new(SheetState::modal());
    let scroll = Rc::new(ScrollState::new());
    let state = sheet.clone();
    let child = scroll.clone();
    let ui = UiTest::new_with_scale((1080, 2400), 2.75, move || {
        ModalBottomSheet(
            state.clone(),
            Modifier::new(),
            ScrollArea(
                Modifier::new().fill_max_width(),
                child.clone(),
                Column(Modifier::new().fill_max_width()).with_children(
                    (0..40)
                        .map(|_| Box(Modifier::new().fill_max_width().height(Dp(56.0))))
                        .collect(),
                ),
            ),
            BottomSheetConfig::default(),
        )
    });
    sheet.show();
    ui.pump();
    ui.advance_frames(90);
    (ui, sheet, scroll)
}

#[test]
fn tall_modal_expands_then_scrolls_and_returns_through_partial() {
    let (ui, sheet, scroll) = sheet();
    let point = |y| Vec2 { x: 500.0, y };
    assert_eq!(sheet.current_anchor(), SheetAnchor::Partial);
    assert!(
        (2100.0..2400.0).contains(&scroll.viewport_height()),
        "viewport {}",
        scroll.viewport_height()
    );
    assert_eq!(scroll.get(), 0.0);
    ui.swipe_at(point(1900.0), point(1420.0));
    ui.advance_frames(90);
    assert_eq!(sheet.current_anchor(), SheetAnchor::Expanded);
    assert_eq!(scroll.get(), 0.0);
    ui.swipe_at(point(1500.0), point(1000.0));
    assert!(
        (445.0..455.0).contains(&scroll.get()),
        "up {}",
        scroll.get()
    );
    ui.swipe_at(point(1000.0), point(1250.0));
    assert!(
        (245.0..255.0).contains(&scroll.get()),
        "down {}",
        scroll.get()
    );
    assert_eq!(sheet.current_anchor(), SheetAnchor::Expanded);
    ui.swipe_at(point(1100.0), point(1650.0));
    ui.advance_frames(90);
    assert_eq!(scroll.get(), 0.0);
    assert_eq!(sheet.current_anchor(), SheetAnchor::Partial);
    ui.swipe_at(point(1700.0), point(2100.0));
    ui.advance_frames(90);
    assert_eq!(sheet.current_anchor(), SheetAnchor::Hidden);
}
