use std::collections::HashMap;
use std::rc::Rc;

use repose_core::*;
use repose_ui::layout::LayoutEngine;
use repose_ui::scroll::{ScrollArea, ScrollState};
use repose_ui::{
    Box as RBox, Column, Interactions, LazyColumn, LazyColumnConfig, LazyColumnState, ViewExt,
};

#[test]
fn nested_scroll_moves_the_inner_list_before_its_parent() {
    let outer = ScrollState::new();
    let inner = Rc::new(LazyColumnState::new());
    let inner_view = LazyColumn(
        (0..5u8).collect::<Vec<_>>(),
        |n: &u8| *n as u64,
        |n: u8, _| {
            RBox(
                Modifier::new()
                    .fill_max_width()
                    .height(Dp(30.0))
                    .background(Color::from_rgb(n, 0, 0)),
            )
        },
        LazyColumnConfig {
            state: inner.clone(),
            modifier: Modifier::new().fill_max_width().height(Dp(100.0)),
            ..Default::default()
        },
    );
    let root = ScrollArea(
        Modifier::new().size(Dp(200.0), Dp(200.0)),
        Rc::new(outer.clone()),
        Column(Modifier::new())
            .child(inner_view)
            .child(RBox(Modifier::new().height(Dp(400.0)))),
    );
    let mut engine = LayoutEngine::new();
    let (_, hits, _) = engine.layout_frame(
        &root,
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let inner_scroll = hits
        .iter()
        .filter(|h| h.on_scroll.is_some())
        .min_by(|a, b| a.rect.h.total_cmp(&b.rect.h))
        .expect("inner scroll hit")
        .on_scroll
        .clone()
        .unwrap();

    inner_scroll(Vec2 { x: 0.0, y: 40.0 });
    assert_eq!(inner.offset(), 40.0);
    assert_eq!(
        outer.get(),
        0.0,
        "parent must not move before the inner ends"
    );

    inner_scroll(Vec2 { x: 0.0, y: 10.0 });
    assert_eq!(inner.offset(), 50.0);
    assert_eq!(outer.get(), 0.0, "inner reaches its end exactly");

    inner_scroll(Vec2 { x: 0.0, y: 10.0 });
    assert_eq!(inner.offset(), 50.0);
    assert_eq!(outer.get(), 10.0, "leftover chains to the parent");
}
