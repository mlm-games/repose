use repose_core::*;
use repose_ui::layout::LayoutEngine;
use repose_ui::{
    Box as RBox, Interactions, LazyColumnConfig, LazyColumnState, LazyRow, LazyRowConfig,
    LazyRowState, MeasuredLazyColumn,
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
    let list = MeasuredLazyColumn(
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
        MeasuredLazyColumn(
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
        MeasuredLazyColumn(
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
    assert_eq!(state.first_visible_item(), Some((0, -15.0)));
    state.scroll_immediate(30.0, 200.0);
    let _ = frame(&mut engine);
    assert_eq!(state.first_visible_item(), Some((1, -15.0)));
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
