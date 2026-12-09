use repose_core::*;
use repose_ui::layout::LayoutEngine;
use repose_ui::{
    Box as RBox, Column, Interactions, LazyColumn, LazyColumnConfig, LazyColumnState, Text, ViewExt,
};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

fn frame(engine: &mut LayoutEngine, view: &View, width: u32) -> (Scene, Vec<HitRegion>) {
    let (scene, hits, _) = engine.layout_frame(
        view,
        (width, 280),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    (scene, hits)
}

fn message_rects(scene: &Scene) -> Vec<(u8, Rect)> {
    let mut rects: Vec<_> = scene
        .nodes
        .iter()
        .filter_map(|node| match node {
            SceneNode::Rect {
                rect,
                brush: Brush::Solid(Color(i, 47, 83, 255)),
                ..
            } => Some((*i, *rect)),
            _ => None,
        })
        .collect();
    rects.sort_by(|(_, a), (_, b)| a.y.total_cmp(&b.y));
    rects
}

#[test]
fn measures_wrapped_rows_on_the_first_frame_and_across_reverse_scroll() {
    let state = Rc::new(LazyColumnState::new());
    state.set_overscroll_enabled(false);
    let count = Rc::new(Cell::new(0));
    let build_count = count.clone();
    let view = RBox(Modifier::new()).child(LazyColumn(
        (0..100u8).collect(),
        |i| u64::from(*i),
        move |i, _| {
            build_count.set(build_count.get() + 1);
            Column(
                Modifier::new()
                    .fill_max_width()
                    .background(Color(i, 47, 83, 255)),
            )
            .child((
                Text("Message"),
                Text(
                    "A variable-length message with wrapping text. ".repeat(1 + usize::from(i % 3)),
                ),
                Text("Delivered"),
            ))
        },
        LazyColumnConfig {
            state: state.clone(),
            modifier: Modifier::new().width(Dp(190.0)).fill_max_height(),
            reverse_layout: true,
            spacing: Dp(6.0),
            content_padding: PaddingValues {
                bottom: Dp(10.0),
                ..Default::default()
            },
            ..Default::default()
        },
    ));
    let mut engine = LayoutEngine::new();
    let mut shown = std::collections::HashSet::new();
    for step in 0..9 {
        count.set(0);
        let (scene, hits) = frame(&mut engine, &view, 500);
        let rects = message_rects(&scene);
        assert!(rects.len() >= 2, "scroll position {step}: {rects:?}");
        assert!(count.get() < 22, "composed {} rows", count.get());
        for (i, rect) in &rects {
            shown.insert(*i);
            assert_eq!(rect.w, 190.0);
        }
        for pair in rects.windows(2) {
            assert!(
                (pair[1].1.y - (pair[0].1.y + pair[0].1.h) - 6.0).abs() <= 1.0,
                "{pair:?}"
            );
            assert_eq!(pair[0].0, pair[1].0 + 1);
        }
        if step == 0 {
            let (last, rect) = rects.last().unwrap();
            assert_eq!(*last, 0);
            assert!(((rect.y + rect.h) - 270.0).abs() <= 1.0, "{rect:?}");
        }
        let scroll = hits.iter().find_map(|hit| hit.on_scroll.as_ref()).unwrap();
        scroll(Vec2 { x: 0.0, y: -85.0 });
    }
    assert!(shown.len() >= 7, "{shown:?}");
}

#[test]
fn remeasures_after_resize_and_content_change_with_the_same_key() {
    let state = Rc::new(LazyColumnState::new());
    let compose =
        |repeat| {
            LazyColumn(
                vec![0u8, 1],
                |i| u64::from(*i),
                move |i, _| {
                    Column(
                        Modifier::new()
                            .fill_max_width()
                            .background(Color(i, 47, 83, 255)),
                    )
                    .child(Text(
                        "One more line of content. ".repeat(if i == 0 { repeat } else { 1 }),
                    ))
                },
                LazyColumnConfig {
                    state: state.clone(),
                    modifier: Modifier::new().fill_max_size(),
                    ..Default::default()
                },
            )
        };
    let mut engine = LayoutEngine::new();
    let inspect = |scene: Scene| {
        let rects = message_rects(&scene);
        assert_eq!(rects.len(), 2, "{rects:?}");
        assert!(
            ((rects[0].1.y + rects[0].1.h) - rects[1].1.y).abs() <= 1.0,
            "{rects:?}"
        );
        rects[0].1.h
    };
    let wide = inspect(frame(&mut engine, &compose(4), 350).0);
    let narrow = inspect(frame(&mut engine, &compose(4), 125).0);
    let edited = inspect(frame(&mut engine, &compose(1), 125).0);
    assert!(wide < narrow && edited < narrow, "{wide} {narrow} {edited}");
}

#[test]
fn horizontal_alignment_places_narrow_items() {
    for (alignment, expected_x) in [
        (HorizontalAlignment::Start, 0.0),
        (HorizontalAlignment::Center, 100.0),
        (HorizontalAlignment::End, 200.0),
    ] {
        let state = Rc::new(LazyColumnState::new());
        let view = LazyColumn(
            vec![7u8],
            |i| u64::from(*i),
            |_, _| {
                RBox(
                    Modifier::new()
                        .width(Dp(50.0))
                        .height(Dp(30.0))
                        .background(Color(7, 47, 83, 255)),
                )
            },
            LazyColumnConfig {
                state: state.clone(),
                modifier: Modifier::new().fill_max_size(),
                horizontal_alignment: alignment,
                ..Default::default()
            },
        );
        let mut engine = LayoutEngine::new();
        let (scene, _) = frame(&mut engine, &view, 250);
        let rects = message_rects(&scene);
        let (_, rect) = rects.iter().find(|(i, _)| *i == 7).expect("item painted");
        assert_eq!(rect.x, expected_x, "{alignment:?}: {rect:?}");
        assert_eq!(rect.w, 50.0);
    }
}

#[test]
fn distant_scroll_target_uses_measured_geometry_in_both_directions() {
    for reverse in [false, true] {
        let state = Rc::new(LazyColumnState::new());
        let view = LazyColumn(
            (0..100u8).collect(),
            |i| u64::from(*i),
            |i, _| {
                RBox(
                    Modifier::new()
                        .fill_max_width()
                        .height(Dp(30.0 + f32::from(i % 3) * 85.0))
                        .background(Color(i, 47, 83, 255)),
                )
            },
            LazyColumnConfig {
                state: state.clone(),
                modifier: Modifier::new().fill_max_size(),
                content_padding: PaddingValues {
                    left: Dp(17.0),
                    right: Dp(9.0),
                    top: Dp(12.0),
                    bottom: Dp(10.0),
                },
                spacing: Dp(7.0),
                reverse_layout: reverse,
                ..Default::default()
            },
        );
        let mut engine = LayoutEngine::new();
        state.scroll_to_item(67, 5.0);
        let (scene, _) = frame(&mut engine, &view, 250);
        let rects = message_rects(&scene);
        let (_, rect) = rects.iter().find(|(i, _)| *i == 67).unwrap();
        if reverse {
            assert!((rect.y + rect.h - 275.0).abs() <= 1.0, "{rect:?}");
        } else {
            assert!((rect.y - 7.0).abs() <= 1.0, "{rect:?}");
        }
        assert_eq!((rect.x, rect.w), (17.0, 224.0));
    }
}

#[test]
fn scroll_to_item_after_replacement_in_reverse_list() {
    let state = Rc::new(LazyColumnState::new());
    let mut engine = LayoutEngine::new();
    let build = |items: Vec<u8>| {
        LazyColumn(
            items,
            |i| u64::from(*i),
            |i, _| {
                RBox(
                    Modifier::new()
                        .fill_max_width()
                        .height(Dp(30.0 + f32::from(i % 3) * 85.0))
                        .background(Color(i, 47, 83, 255)),
                )
            },
            LazyColumnConfig {
                state: state.clone(),
                modifier: Modifier::new().fill_max_size(),
                content_padding: PaddingValues {
                    top: Dp(8.0),
                    bottom: Dp(8.0),
                    ..Default::default()
                },
                reverse_layout: true,
                ..Default::default()
            },
        )
    };
    let initial: Vec<u8> = (100..200u8).rev().collect();
    let view = build(initial.clone());
    let (scene, hits) = frame(&mut engine, &view, 250);
    let rects = message_rects(&scene);
    assert!(!rects.is_empty(), "initial list painted nothing: {rects:?}");
    for _ in 0..3 {
        let scroll = hits.iter().find_map(|hit| hit.on_scroll.as_ref()).unwrap();
        scroll(Vec2 { x: 0.0, y: -85.0 });
        let (next_scene, next_hits) = frame(&mut engine, &view, 250);
        let _ = next_scene;
        let _ = &next_hits;
    }

    let window: Vec<u8> = (135..165u8).rev().collect();
    let target_value = 150u8;
    let target_index = window.iter().position(|v| *v == target_value).unwrap();
    let view = build(window);
    state.scroll_to_item(target_index, 0.0);
    for _ in 0..3 {
        let _ = frame(&mut engine, &view, 250);
    }
    let (scene, _) = frame(&mut engine, &view, 250);
    let rects = message_rects(&scene);
    let (_, rect) = rects
        .iter()
        .find(|(i, _)| *i == target_value)
        .expect("target item painted after replacement scroll");
    assert!(
        rect.y >= -1.0 && rect.y + rect.h <= 281.0,
        "target outside viewport: {rect:?} in {rects:?}"
    );
    assert!(
        rects.len() >= 3,
        "only {} items painted after replacement scroll: {rects:?}",
        rects.len()
    );
    for pair in rects.windows(2) {
        assert!(
            (pair[1].1.y - (pair[0].1.y + pair[0].1.h)).abs() <= 1.0,
            "gap between painted items: {pair:?}"
        );
    }
}
