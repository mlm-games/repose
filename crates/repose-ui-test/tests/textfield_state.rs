use std::cell::RefCell;
use std::rc::Rc;

use repose_core::modifier::TextInputConfig;
use repose_core::prelude::*;
use repose_ui::{
    Box, Column, ViewExt,
    scroll::{ScrollArea, remember_scroll_state},
};
use repose_ui_test::UiTest;

#[test]
fn textfield_data_survives_scrolling_offscreen_and_back() {
    let value = Rc::new(RefCell::new(String::new()));
    let val_in = value.clone();
    let ui = UiTest::new((240, 120), move || {
        let th = repose_core::theme();
        let scroll = remember_scroll_state("offscreen-probe");
        let v = val_in.borrow().clone();
        let v2 = val_in.clone();
        ScrollArea(
            Modifier::new().fill_max_size().background(th.background),
            scroll,
            Column(Modifier::new().fill_max_width()).with_children(vec![
                Box(Modifier::new().height(Dp(300.0)).fill_max_width()),
                Box(Modifier::new()
                    .fill_max_width()
                    .height(Dp(40.0))
                    .text_input(TextInputConfig {
                        value: v.clone(),
                        on_change: Some(Rc::new(move |text, _| *v2.borrow_mut() = text)),
                        ..Default::default()
                    })),
            ]),
        )
    });
    ui.advance_frames(2);
    let scroll = ui.frame().hit_regions.len();
    assert_eq!(scroll, 2);
    // Scroll to reveal the field, focus it and type.
    for _ in 0..10 {
        ui.scroll_at(Vec2 { x: 120.0, y: 60.0 }, Vec2 { x: 0.0, y: -40.0 });
    }
    ui.advance_frames(2);
    ui.press_key(Key::Tab);
    ui.type_text("hello");
    assert_eq!(&*value.borrow(), "hello");
    // Scroll the field offscreen and back.
    for _ in 0..10 {
        ui.scroll_at(Vec2 { x: 120.0, y: 60.0 }, Vec2 { x: 0.0, y: 40.0 });
    }
    ui.advance_frames(2);
    for _ in 0..10 {
        ui.scroll_at(Vec2 { x: 120.0, y: 60.0 }, Vec2 { x: 0.0, y: -40.0 });
    }
    ui.advance_frames(2);
    let text = ui.frame().scene.nodes.iter().find_map(|n| match n {
        repose_core::SceneNode::Text { text, .. } if !text.is_empty() => Some(text.to_string()),
        _ => None,
    });
    assert_eq!(
        text.as_deref(),
        Some("hello"),
        "typed text survives offscreen"
    );
}
