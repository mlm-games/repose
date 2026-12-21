use std::rc::Rc;

use repose_core::*;
use repose_material::material3::{PullToRefresh, PullToRefreshConfig, PullToRefreshState};
use repose_ui::scroll::{ScrollArea, ScrollState, remember_scroll_state};
use repose_ui::{Box, Column, Text, TextStyle, ViewExt};
use repose_ui_test::UiTest;

fn setup(
    item_count: usize,
) -> (
    UiTest,
    Rc<ScrollState>,
    Rc<ScrollState>,
    Rc<PullToRefreshState>,
) {
    let outer = Rc::new(ScrollState::new());
    let inner = remember_scroll_state("ptr_nested_inner");
    let ptr = Rc::new(PullToRefreshState::new());
    let (outer_view, inner_view, ptr_view) = (outer.clone(), inner.clone(), ptr.clone());
    let ui = UiTest::new((360, 600), move || {
        ScrollArea(
            Modifier::new().fill_max_size(),
            outer_view.clone(),
            Column(Modifier::new().fill_max_width()).child((
                Box(Modifier::new()
                    .fill_max_width()
                    .height(Dp(250.0))
                    .nested_scroll_chain({
                        let p = ptr_view.clone();
                        move |parent| p.nested_scroll_connection(parent)
                    }))
                .child(ScrollArea(
                    Modifier::new().fill_max_size(),
                    inner_view.clone(),
                    PullToRefresh(
                        ptr_view.clone(),
                        Modifier::new().fill_max_width(),
                        Rc::new({
                            let p = ptr_view.clone();
                            move || p.set_refreshing(true)
                        }),
                        Column(Modifier::new().fill_max_width()).child(
                            (0..item_count)
                                .map(|i| {
                                    Box(Modifier::new()
                                        .fill_max_width()
                                        .height(Dp(40.0))
                                        .background(Color::from_rgb(80, 0, 0)))
                                    .child(Text(format!("Item {i}")).size(Sp(14.0)))
                                })
                                .collect::<Vec<_>>(),
                        ),
                        PullToRefreshConfig::default(),
                    ),
                )),
                Box(Modifier::new()
                    .fill_max_width()
                    .height(Dp(900.0))
                    .background(Color::from_rgb(0, 0, 80))),
            )),
        )
    });
    ui.advance_frames(4);
    outer.set_offset(40.0);
    ui.advance_frames(2);
    (ui, outer, inner, ptr)
}

#[test]
fn pull_to_refresh_keeps_the_pull_from_escaping_to_the_page() {
    let (ui, outer, _inner, ptr) = setup(20);
    ui.swipe_at(Vec2 { x: 180.0, y: 20.0 }, Vec2 { x: 180.0, y: 200.0 });
    ui.advance_frames(8);
    assert_eq!(outer.get(), 40.0, "the page must not move while pulling");
    assert!(ptr.is_refreshing(), "a pull past the threshold refreshes");
}

#[test]
fn pull_to_refresh_works_when_the_list_is_shorter_than_its_viewport() {
    let (ui, outer, _inner, _ptr) = setup(3);
    ui.swipe_at(Vec2 { x: 180.0, y: 20.0 }, Vec2 { x: 180.0, y: 120.0 });
    ui.advance_frames(8);
    assert_eq!(outer.get(), 40.0, "the page must not move while pulling");
}

#[test]
fn ordinary_scroll_still_reaches_the_page_through_pull_to_refresh() {
    let (ui, outer, _inner, _ptr) = setup(3);
    ui.swipe_at(Vec2 { x: 180.0, y: 140.0 }, Vec2 { x: 180.0, y: 40.0 });
    ui.advance_frames(8);
    assert!(
        outer.get() > 40.0,
        "leftover scroll must still chain to the page, outer={}",
        outer.get()
    );
}
