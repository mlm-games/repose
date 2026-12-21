use std::rc::Rc;

use repose_core::animation::AnimationSpec;
use repose_core::*;
use repose_ui::{Box as RBox, LazyColumn, LazyColumnConfig, LazyColumnState, ViewExt};
use repose_ui_test::UiTest;

fn painted_items(ui: &UiTest) -> usize {
    ui.frame()
        .scene
        .nodes
        .iter()
        .filter(|n| matches!(n, SceneNode::Rect { rect, .. } if rect.h > 1.0))
        .count()
}

#[test]
fn removing_and_adding_items_keeps_the_animated_list_visible() {
    let items = signal((1u64..=8).collect::<Vec<_>>());
    let state = Rc::new(LazyColumnState::new());
    let state_view = state.clone();
    let items_view = items.clone();
    let ui = UiTest::new((200, 220), move || {
        LazyColumn(
            items_view.get(),
            |item: &u64| *item,
            |item: u64, _| {
                RBox(
                    Modifier::new()
                        .fill_max_width()
                        .height(Dp(44.0))
                        .background(Color::from_rgb(item as u8 * 10, 0, 0)),
                )
            },
            LazyColumnConfig {
                state: state_view.clone(),
                modifier: Modifier::new().fill_max_size(),
                animate_spec: Some(AnimationSpec::spring_gentle()),
                ..Default::default()
            },
        )
    });
    ui.advance_frames(6);
    let initial = painted_items(&ui);
    assert!(initial > 0);
    items.update(|v| {
        v.remove(0);
    });
    ui.advance_frames(1);
    assert_eq!(
        painted_items(&ui),
        initial,
        "the removed item fades out instead of vanishing the list"
    );
    ui.advance_frames(60);
    assert_eq!(
        painted_items(&ui),
        initial - 1,
        "the exiting item retires once faded"
    );
    items.update(|v| v.insert(0, 9));
    ui.advance_frames(1);
    assert_eq!(
        painted_items(&ui),
        initial,
        "an added item is rendered again"
    );
}
