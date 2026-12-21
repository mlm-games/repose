use repose_core::*;
use repose_ui::layout::LayoutEngine;
use repose_ui::{
    Box as RBox, Interactions, LazyColumn, LazyColumnConfig, LazyColumnState, LazyRow,
    LazyRowConfig, LazyRowState,
};
use std::collections::HashMap;
use std::rc::Rc;

fn visible_data(scene: &Scene) -> Vec<u8> {
    let mut out: Vec<u8> = scene
        .nodes
        .iter()
        .filter_map(|node| match node {
            SceneNode::Rect {
                rect,
                brush: Brush::Solid(color),
                ..
            } if rect.h > 1.0 && rect.y >= -10.0 && rect.y < 95.0 => Some(color.0 / 30),
            _ => None,
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

fn scrolled_visible(state: &Rc<LazyColumnState>, reverse: bool, delta_y: f32) -> Vec<u8> {
    state.set_vp_height(90.0);
    let list = LazyColumn(
        (0..6u64).collect::<Vec<_>>(),
        |item: &u64| *item,
        |item: u64, _| {
            RBox(
                Modifier::new()
                    .fill_max_width()
                    .height(Dp(30.0))
                    .background(Color::from_rgb(item as u8 * 30, 0, 0)),
            )
        },
        LazyColumnConfig {
            state: state.clone(),
            modifier: Modifier::new().fill_max_size(),
            reverse_layout: reverse,
            ..Default::default()
        },
    );
    let mut engine = LayoutEngine::new();
    let (_, hits, _) = engine.layout_frame(
        &list,
        (100, 90),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let hit = hits
        .iter()
        .find(|h| h.on_scroll.is_some())
        .expect("scroll hit region");
    (hit.on_scroll.as_ref().unwrap())(Vec2 { x: 0.0, y: delta_y });
    let (scene, _, _) = engine.layout_frame(
        &list,
        (100, 90),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    visible_data(&scene)
}

#[test]
fn reverse_lazy_column_scrolls_toward_older_items_on_drag_down() {
    let states: Vec<Rc<LazyColumnState>> =
        (0..3).map(|_| Rc::new(LazyColumnState::new())).collect();
    assert_eq!(scrolled_visible(&states[0], false, 45.0), vec![2, 3, 4]);
    assert_eq!(scrolled_visible(&states[1], true, -45.0), vec![1, 2, 3]);
    assert_eq!(scrolled_visible(&states[2], true, 45.0), vec![0, 1]);
}

#[test]
fn reverse_lazy_column_fling_after_drag_down_continues_in_drag_direction() {
    let state = Rc::new(LazyColumnState::new());
    state.set_vp_height(90.0);
    let list = || {
        LazyColumn(
            (0..6u64).collect::<Vec<_>>(),
            |item: &u64| *item,
            |item: u64, _| {
                RBox(
                    Modifier::new()
                        .fill_max_width()
                        .height(Dp(30.0))
                        .background(Color::from_rgb(item as u8 * 30, 0, 0)),
                )
            },
            LazyColumnConfig {
                state: state.clone(),
                modifier: Modifier::new().fill_max_size(),
                reverse_layout: true,
                ..Default::default()
            },
        )
    };
    let mut engine = LayoutEngine::new();
    let frame = |engine: &mut LayoutEngine, view: &View| {
        engine.layout_frame(
            view,
            (100, 90),
            &HashMap::new(),
            &Interactions::default(),
            None,
        )
    };
    let view = list();
    let (_, hits, _) = frame(&mut engine, &view);
    let scroll = hits
        .iter()
        .find_map(|h| h.on_scroll.as_ref())
        .expect("scroll hit region")
        .clone();
    // Drag down toward older items (touch delta convention): eight small
    // deltas building fling velocity without reaching the oldest edge.
    // Frames interleave with the drag like a real finger stream, so the
    // layout anchor tracks the drag instead of snapping back to it.
    for _ in 0..8 {
        scroll(Vec2 { x: 0.0, y: -6.0 });
        std::thread::sleep(std::time::Duration::from_millis(8));
        let _ = frame(&mut engine, &view);
    }
    let (scene, _, _) = frame(&mut engine, &view);
    let after_drag = visible_data(&scene);
    // After release the fling must keep travelling in the drag direction
    // (first visible index keeps increasing for reverse layout, as in
    // `reverse_lazy_column_scrolls_toward_older_items_on_drag_down`),
    // never reversing back the way it came.
    let mut last = after_drag.clone();
    let mut continued = false;
    for _ in 0..60 {
        std::thread::sleep(std::time::Duration::from_millis(16));
        let (scene, _, _) = frame(&mut engine, &view);
        let now_visible = visible_data(&scene);
        if now_visible.first() > last.first() {
            continued = true;
        }
        if now_visible.first() < last.first() {
            panic!("fling reversed against drag direction: {last:?} -> {now_visible:?}");
        }
        last = now_visible;
    }
    assert!(
        continued,
        "fling after drag down must continue in drag direction (after drag: {after_drag:?}, settled: {last:?})"
    );
    // Settled at the far edge: item 2 remains as a clipped sliver in the
    // test's rect filter (its rect starts exactly at the viewport bottom).
    assert_eq!(
        last.first(),
        Some(&2),
        "fling should settle at far edge: {last:?}"
    );
}

#[test]
fn reverse_lazy_column_reports_first_item_from_bottom_padding() {
    let state = Rc::new(LazyColumnState::new());
    state.set_vp_height(90.0);
    let compose = || {
        LazyColumn(
            (0..6).collect::<Vec<u64>>(),
            |item| *item,
            |_, _| RBox(Modifier::new().height(Dp(30.0))),
            LazyColumnConfig {
                state: state.clone(),
                reverse_layout: true,
                content_padding: PaddingValues {
                    top: Dp(12.0),
                    bottom: Dp(8.0),
                    ..Default::default()
                },
                ..Default::default()
            },
        )
    };
    let mut engine = LayoutEngine::new();
    // The measured column only learns its item sizes from a layout pass, so the
    // assertions below need a frame rather than a bare compose.
    let frame = |engine: &mut LayoutEngine| {
        engine.layout_frame(
            &compose(),
            (100, 90),
            &HashMap::new(),
            &Interactions::default(),
            None,
        )
    };
    let _ = frame(&mut engine);
    assert_eq!(state.first_visible_item(), Some((0, 0.0)));
    state.scroll_immediate(15.0, 200.0);
    let _ = frame(&mut engine);
    assert_eq!(state.first_visible_item(), Some((0, 15.0)));
    state.scroll_immediate(30.0, 200.0);
    let _ = frame(&mut engine);
    assert_eq!(state.first_visible_item(), Some((1, 15.0)));
    state.scroll_to_item(0, 0.0);
    let _ = frame(&mut engine);
    assert_eq!(state.first_visible_item(), Some((0, 0.0)));
}

fn scrolled_visible_row(state: &Rc<LazyRowState>, reverse: bool, delta_x: f32) -> Vec<u8> {
    state.set_vp_width(100.0);
    let list = LazyRow(
        (0..6u64).collect::<Vec<_>>(),
        30.0_f32,
        |item: u64, _| {
            RBox(
                Modifier::new()
                    .fill_max_height()
                    .width(Dp(30.0))
                    .background(Color::from_rgb(item as u8 * 30, 0, 0)),
            )
        },
        LazyRowConfig {
            state: state.clone(),
            modifier: Modifier::new().fill_max_size(),
            reverse_layout: reverse,
            ..Default::default()
        },
    );
    let mut engine = LayoutEngine::new();
    let (_, hits, _) = engine.layout_frame(
        &list,
        (100, 90),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let hit = hits
        .iter()
        .find(|h| h.on_scroll.is_some())
        .expect("scroll hit region");
    (hit.on_scroll.as_ref().unwrap())(Vec2 { x: delta_x, y: 0.0 });
    let (scene, _, _) = engine.layout_frame(
        &list,
        (100, 90),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let mut out: Vec<u8> = scene
        .nodes
        .iter()
        .filter_map(|node| match node {
            SceneNode::Rect {
                rect,
                brush: Brush::Solid(color),
                ..
            } if rect.w > 1.0 && rect.x >= -10.0 && rect.x < 95.0 => Some(color.0 / 30),
            _ => None,
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

#[test]
fn reverse_lazy_row_scrolls_toward_older_items_on_drag_left() {
    let states: Vec<Rc<LazyRowState>> = (0..3).map(|_| Rc::new(LazyRowState::new())).collect();
    assert_eq!(scrolled_visible_row(&states[0], false, 45.0), vec![2, 3, 4]);
    assert_eq!(
        scrolled_visible_row(&states[1], true, -45.0),
        vec![1, 2, 3, 4]
    );
    assert_eq!(scrolled_visible_row(&states[2], true, 45.0), vec![0, 1]);
}

#[test]
fn lazy_row_paints_the_visible_window_and_scrolls_from_start_in_rtl() {
    for direction in [TextDirection::Ltr, TextDirection::Rtl] {
        for reverse_layout in [false, true] {
            locals::with_text_direction(direction, || {
                let state = Rc::new(LazyRowState::new());
                state.set_overscroll_enabled(false);
                let mut engine = LayoutEngine::new();
                let mut frame = || {
                    let view = LazyRow(
                        (0..100u8).collect(),
                        30.0,
                        |n, _| {
                            RBox(
                                Modifier::new()
                                    .fill_max_size()
                                    .background(Color::from_rgb(n, 0, 0)),
                            )
                        },
                        LazyRowConfig {
                            state: state.clone(),
                            reverse_layout,
                            spacing: Dp(4.0),
                            modifier: Modifier::new().fill_max_size(),
                            ..Default::default()
                        },
                    );
                    let (scene, hits, _) = engine.layout_frame(
                        &view,
                        (98, 40),
                        &HashMap::new(),
                        &Interactions::default(),
                        None,
                    );
                    let mut items: Vec<_> = scene
                        .nodes
                        .iter()
                        .filter_map(|n| match n {
                            SceneNode::Rect {
                                rect,
                                brush: Brush::Solid(color),
                                ..
                            } if rect.x >= 0.0 && rect.x < 98.0 => Some((rect.x as i32, color.0)),
                            _ => None,
                        })
                        .collect();
                    items.sort();
                    let scroll = hits.into_iter().find_map(|h| h.on_scroll).unwrap();
                    (items, scroll)
                };
                let from_right = (direction == TextDirection::Rtl) != reverse_layout;
                let expected = |first| {
                    if from_right {
                        vec![(0, first + 2), (34, first + 1), (68, first)]
                    } else {
                        vec![(0, first), (34, first + 1), (68, first + 2)]
                    }
                };
                frame();
                let (items, scroll) = frame();
                assert_eq!(
                    items,
                    expected(0),
                    "{direction:?}, reverse={reverse_layout}"
                );
                let step = if from_right { -34.0 } else { 34.0 };
                scroll(Vec2 { x: step, y: 0.0 });
                assert_eq!(frame().0, expected(1));
                scroll(Vec2 { x: -step, y: 0.0 });
                assert_eq!(frame().0, expected(0));
                state.scroll_to_item(64, 0.0);
                assert_eq!(frame().0, expected(64));
            });
        }
    }
}

#[test]
fn rtl_horizontal_grids_keep_the_same_lanes_after_a_long_scroll() {
    use repose_ui::lazy::LazyHorizontalStaggeredGrid;
    use repose_ui::lazy_states::LazyHorizontalStaggeredGridConfig;
    use repose_ui::{LazyGridConfig, LazyHorizontalGrid};
    locals::with_text_direction(TextDirection::Rtl, || {
        for reverse_layout in [false, true] {
            for staggered in [false, true] {
                let modifier = Modifier::new().fill_max_size().column_gap(Dp(4.0));
                let grid = LazyGridConfig {
                    modifier: modifier.clone(),
                    reverse_layout,
                    ..Default::default()
                };
                let masonry = LazyHorizontalStaggeredGridConfig {
                    modifier,
                    reverse_layout,
                    ..Default::default()
                };
                let mut engine = LayoutEngine::new();
                let mut frame = || {
                    let items = (0..101u8).collect();
                    let item = |n, _| {
                        RBox(
                            Modifier::new()
                                .fill_max_size()
                                .background(Color::from_rgb(n, 0, 0)),
                        )
                    };
                    let view = if staggered {
                        LazyHorizontalStaggeredGrid(2, items, |_| 30.0, item, masonry.clone())
                    } else {
                        LazyHorizontalGrid(2, items, 30.0, item, grid.clone())
                    };
                    let (scene, hits, _) = engine.layout_frame(
                        &view,
                        (98, 60),
                        &HashMap::new(),
                        &Interactions::default(),
                        None,
                    );
                    let mut visible: Vec<_> = scene
                        .nodes
                        .iter()
                        .filter_map(|n| match n {
                            SceneNode::Rect {
                                rect,
                                brush: Brush::Solid(color),
                                ..
                            } if rect.x >= 0.0 && rect.x < 98.0 => {
                                Some((color.0, rect.x as i32, rect.y as i32))
                            }
                            _ => None,
                        })
                        .collect();
                    visible.sort();
                    (visible, hits.into_iter().find_map(|h| h.on_scroll).unwrap())
                };
                let expected = |start| {
                    (0..6)
                        .map(|i| {
                            let x = i / 2 * 34;
                            (
                                start + i as u8,
                                if reverse_layout { x } else { 68 - x },
                                i % 2 * 30,
                            )
                        })
                        .collect::<Vec<_>>()
                };
                frame();
                let (visible, scroll) = frame();
                assert_eq!(
                    visible,
                    expected(0),
                    "staggered={staggered} reverse={reverse_layout}"
                );
                scroll(Vec2 {
                    x: if reverse_layout { 1020.0 } else { -1020.0 },
                    y: 0.0,
                });
                assert_eq!(
                    frame().0,
                    expected(60),
                    "staggered={staggered} reverse={reverse_layout}"
                );
            }
        }
    });
}

#[test]
fn horizontal_scrolling_mirrors_in_rtl() {
    use repose_ui::scroll::{HorizontalScrollArea, ScrollAreaXY};
    locals::with_text_direction(TextDirection::Rtl, || {
        for both in [false, true] {
            let content = RBox(
                Modifier::new()
                    .size(Dp(300.0), Dp(150.0))
                    .background(Color::WHITE),
            );
            let view = if both {
                ScrollAreaXY(
                    Modifier::new().fill_max_size(),
                    Rc::new(ScrollStateXY::new()),
                    content,
                )
            } else {
                HorizontalScrollArea(
                    Modifier::new().fill_max_size(),
                    Rc::new(HorizontalScrollState::new()),
                    content,
                )
            };
            let mut engine = LayoutEngine::new();
            let mut frame = || {
                let (scene, hits, _) = engine.layout_frame(
                    &view,
                    (100, 80),
                    &HashMap::new(),
                    &Interactions::default(),
                    None,
                );
                let origin = scene
                    .nodes
                    .iter()
                    .find_map(|n| match n {
                        SceneNode::Rect { rect, .. } if rect.w == 300.0 => Some((rect.x, rect.y)),
                        _ => None,
                    })
                    .unwrap();
                (origin, hits.into_iter().find_map(|h| h.on_scroll).unwrap())
            };
            let (origin, scroll) = frame();
            assert_eq!(origin, (-200.0, 0.0));
            scroll(Vec2 { x: -30.0, y: 10.0 });
            assert_eq!(frame().0, (-170.0, if both { -10.0 } else { 0.0 }));
            scroll(Vec2 { x: 30.0, y: -10.0 });
            assert_eq!(frame().0, origin);
        }
    });
}
