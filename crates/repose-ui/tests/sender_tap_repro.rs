use repose_core::gesture::DragOrientation;
use repose_core::*;
use repose_ui::layout::LayoutEngine;
use repose_ui::{
    Box as RBox, Column, Interactions, LazyColumn, LazyColumnConfig, LazyColumnState, Row, Text,
    TextStyle, ViewExt,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[test]
fn sender_row_tap_wins_over_row_and_bubble_in_lazy_column() {
    let fired: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let state = Rc::new(LazyColumnState::new());
    let items: Vec<u8> = (0..24).collect();
    let fired_items = fired.clone();
    let view = LazyColumn(
        items,
        |i| u64::from(*i),
        move |i, _| {
            let sender_fired = fired_items.clone();
            let sender = move || sender_fired.borrow_mut().push(format!("sender:{i}"));
            let avatar_fired = fired_items.clone();
            let avatar_sender = move || avatar_fired.borrow_mut().push(format!("avatar:{i}"));
            let row_fired = fired_items.clone();
            let row_long = move || row_fired.borrow_mut().push(format!("row-long:{i}"));
            let bubble_fired = fired_items.clone();
            let bubble_long = move || bubble_fired.borrow_mut().push(format!("bubble-long:{i}"));

            let sender_row = Row(Modifier::new()
                .padding_values(PaddingValues {
                    left: Dp(16.0),
                    right: Dp(16.0),
                    top: Dp(2.0),
                    bottom: Dp(2.0),
                })
                .align_items(AlignItems::CENTER))
            .with_children(vec![
                RBox(
                    Modifier::new()
                        .clickable()
                        .clip_rounded(Dp(18.0))
                        .on_click(avatar_sender),
                )
                .child(RBox(Modifier::new().size(Dp(36.0), Dp(36.0)))),
                RBox(Modifier::new().width(Dp(8.0)).height(Dp(1.0))),
                Row(Modifier::new()
                    .clickable()
                    .on_click(sender)
                    .align_items(AlignItems::CENTER))
                .child(Text("Ragebreaker").size(Sp(11.0))),
            ]);
            let bubble = RBox(
                Modifier::new()
                    .padding(Dp(16.0))
                    .clickable()
                    .on_long_click(bubble_long),
            )
            .child(Text("hello world").size(Sp(14.0)));
            let bubble_row = Row(Modifier::new()
                .max_width_frac(0.9)
                .align_items(AlignItems::CENTER)
                .justify_content(JustifyContent::START))
            .child(bubble);
            let column = Column(
                Modifier::new()
                    .fill_max_width()
                    .align_items(AlignItems::START)
                    .padding_values(PaddingValues {
                        left: Dp(16.0),
                        right: Dp(72.0),
                        top: Dp(8.0),
                        bottom: Dp(2.0),
                    }),
            )
            .with_children(vec![sender_row, bubble_row]);
            let highlight = RBox(Modifier::new().fill_max_width()).child(column);
            let foreground =
                RBox(Modifier::new().fill_max_width().translate(0.0, 0.0)).child(highlight);
            let behind = RBox(Modifier::new().absolute().inset(
                Some(Dp::ZERO),
                Some(Dp::ZERO),
                Some(Dp::ZERO),
                Some(Dp::ZERO),
            ))
            .child(RBox(Modifier::new().fill_max_size()));
            let row_modifier = Modifier::new()
                .clickable()
                .fill_max_width()
                .on_long_click(row_long)
                .on_pointer_down(|_| {})
                .clip_to_bounds()
                .draggable_with_config(DragOrientation::horizontal(), || {}, |_| {}, |_| {});
            RBox(row_modifier).child((behind, foreground))
        },
        LazyColumnConfig {
            state: state.clone(),
            modifier: Modifier::new().fill_max_size(),
            reverse_layout: true,
            content_padding: PaddingValues {
                top: Dp(8.0),
                bottom: Dp(8.0),
                ..Default::default()
            },
            ..Default::default()
        },
    );
    let mut engine = LayoutEngine::new();
    let mut scene = None;
    let mut hits = Vec::new();
    for _ in 0..4 {
        let (s, h, _) = engine.layout_frame(
            &view,
            (400, 600),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        scene = Some(s);
        hits = h;
    }
    let _ = scene;
    let frame = Frame {
        scene: Scene {
            clear_color: Color::TRANSPARENT,
            nodes: Vec::new(),
        },
        hit_regions: hits,
        semantics_nodes: Vec::new(),
        focus_chain: Vec::new(),
    };
    let mut checked = 0;
    for hit in &frame.hit_regions {
        let Some(click) = &hit.on_click else { continue };
        if hit.rect.w < 40.0 || hit.rect.w > 120.0 || hit.rect.h > 30.0 {
            continue;
        }
        fired.borrow_mut().clear();
        click();
        let expected = fired.borrow().clone();
        if expected.is_empty() || !expected[0].starts_with("sender:") {
            continue;
        }
        checked += 1;
        let center = Vec2 {
            x: hit.rect.x + hit.rect.w / 2.0,
            y: hit.rect.y + hit.rect.h / 2.0,
        };
        let path = repose_ui::hit_test_frame_path(&frame, center);
        let first = frame
            .hit_regions
            .iter()
            .find(|h| Some(h.id) == path.first().copied());
        fired.borrow_mut().clear();
        if let Some(first) = first
            && let Some(first_click) = &first.on_click
        {
            first_click();
        }
        let got = fired.borrow().clone();
        assert_eq!(
            got,
            expected,
            "tap at {center:?} on sender hit id={} rect={:?} path={path:?} containing={:?}",
            hit.id,
            hit.rect,
            frame
                .hit_regions
                .iter()
                .filter(|h| h.rect.contains(center))
                .map(|h| (
                    h.id,
                    h.rect,
                    h.on_click.is_some(),
                    h.on_long_click.is_some()
                ))
                .collect::<Vec<_>>()
        );
    }
    assert!(checked >= 2, "checked {checked} sender rows");
}

#[test]
fn zstack_inside_scrollarea_measures_content_height() {
    use repose_core::locals::{Density, with_density};
    use repose_ui::scroll::{ScrollArea, ScrollState};
    with_density(Density { scale: 2.75 }, || {
        let body = Column(Modifier::new().fill_max_width()).with_children(vec![
            Text("first row").size(Sp(16.0)),
            Text("second row").size(Sp(16.0)),
            Text("third row").size(Sp(16.0)),
        ]);
        let zstack = repose_ui::ZStack(Modifier::new().fill_max_width())
            .child((body, repose_ui::Box(Modifier::new())));
        let root = ScrollArea(
            Modifier::new().fill_max_width().max_height(Dp(800.0)),
            Rc::new(ScrollState::new()),
            zstack,
        );
        let mut engine = LayoutEngine::new();
        let (scene, _, _) = engine.layout_frame(
            &root,
            (1080, 2400),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        let mut ys: Vec<f32> = scene
            .nodes
            .iter()
            .filter_map(|node| match node {
                SceneNode::Text { rect, text, .. } if text.starts_with("first") => Some(rect.y),
                _ => None,
            })
            .collect();
        let mut last_y = ys.pop().unwrap_or(-1.0);
        let third_y = scene
            .nodes
            .iter()
            .find_map(|node| match node {
                SceneNode::Text { rect, text, .. } if text.starts_with("third") => Some(rect.y),
                _ => None,
            })
            .unwrap_or(-1.0);
        assert!(
            third_y > last_y + 40.0,
            "zstack content should stack at natural heights, first_y={last_y} third_y={third_y}"
        );
    });
}

#[test]
fn sender_hit_ids_stable_across_frames() {
    let state = Rc::new(LazyColumnState::new());
    let items: Vec<u8> = (0..24).collect();
    let view = LazyColumn(
        items,
        |i| u64::from(*i),
        move |i, _| {
            let alpha = (16 + i as u8 * 8, 47, 83, 255);
            let column = Column(
                Modifier::new()
                    .fill_max_width()
                    .background(Color(alpha.0, alpha.1, alpha.2, alpha.3))
                    .padding(Dp(8.0)),
            )
            .with_children(vec![
                Row(Modifier::new().clickable().on_click(|| {})).child(Text("Ragebreaker")),
                Text("hello world"),
            ]);
            let row_modifier = Modifier::new()
                .clickable()
                .fill_max_width()
                .on_long_click(|| {})
                .clip_to_bounds()
                .draggable_with_config(DragOrientation::horizontal(), || {}, |_| {}, |_| {});
            RBox(row_modifier).child(column)
        },
        LazyColumnConfig {
            state: state.clone(),
            modifier: Modifier::new().fill_max_size(),
            reverse_layout: true,
            ..Default::default()
        },
    );
    let mut engine = LayoutEngine::new();
    let frame_ids = |engine: &mut LayoutEngine| {
        let (_, hits, _) = engine.layout_frame(
            &view,
            (400, 600),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        hits.iter()
            .filter(|h| h.on_click.is_some())
            .map(|h| (h.id, h.rect.y))
            .collect::<Vec<_>>()
    };
    let first = frame_ids(&mut engine);
    let _ = frame_ids(&mut engine);
    let third = frame_ids(&mut engine);
    assert!(!first.is_empty());
    assert_eq!(
        first, third,
        "click hit ids/rects must be stable across frames"
    );
}
