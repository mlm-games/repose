use super::*;
use crate::Interactions;
use crate::{Box as RBox, Column, Row, Text, TextStyle, ViewExt, row_scope};
use repose_core::*;
use std::collections::HashMap;

#[test]
fn explicit_text_line_height_sets_the_measured_height() {
    let root = Column(Modifier::new()).child(Text("Settings").size(Sp(12.0)).line_height(Sp(16.0)));
    let (scene, _, _) = LayoutEngine::new().layout_frame(
        &root,
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let height = scene.nodes.iter().find_map(|node| match node {
        SceneNode::Text { rect, text, .. } if text.as_ref() == "Settings" => Some(rect.h),
        _ => None,
    });
    assert_eq!(height, Some(16.0));
}

fn innermost_clip_bottom(clips: &[repose_core::Rect]) -> f32 {
    clips.last().map_or(f32::INFINITY, |rect| rect.y + rect.h)
}

#[test]
fn field_clip_contains_rasterized_descenders_and_accents() {
    for (value, hint, size, height, multiline) in [
        ("matrix.org", "", 0.0, 0.0, false),
        ("", "Ágjpqy", 0.0, 0.0, false),
        ("Ágjpqy", "", 32.0, 0.0, false),
        ("Ágjpqy", "", 16.0, 32.0, false),
        ("Ágjpqy\nmatrix.org", "", 0.0, 0.0, true),
        ("Ágjpqy\nmatrix.org", "", 27.5, 0.0, true),
    ] {
        let input = repose_core::modifier::TextInputConfig {
            value: value.into(),
            hint: hint.into(),
            multiline,
            text_style: Some(repose_core::TextStyle {
                font_size: Sp(size),
                line_height: Sp(height),
                ..Default::default()
            }),
            ..Default::default()
        };
        let root = Column(Modifier::new()).child(RBox(Modifier::new().text_input(input)));
        let (scene, _, _) = LayoutEngine::new().layout_frame(
            &root,
            (480, 240),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        let mut clips = Vec::new();
        let mut lines = 0;
        for node in &scene.nodes {
            match node {
                SceneNode::PushClip { rect, .. } => clips.push(*rect),
                SceneNode::PopClip => {
                    clips.pop();
                }
                SceneNode::Text {
                    rect,
                    text,
                    size,
                    style,
                    ..
                } => {
                    lines += 1;
                    assert!(!clips.is_empty());
                    assert_eq!(rect.h, style.line_height.0);
                    assert!(
                        rect.h >= height && rect.y + rect.h <= innermost_clip_bottom(&clips) + 1e-3
                    );
                    let glyphs = repose_text::shape_line(
                        text,
                        size.0,
                        rect.h / size.0,
                        style.font_family,
                        style.font_weight.0,
                        0,
                        style.letter_spacing.0,
                        None,
                    );
                    assert!(glyphs.iter().any(|g| g.rasterized && g.h > 0.0));
                    for glyph in glyphs.iter().filter(|g| g.rasterized) {
                        let top = rect.y + glyph.y - glyph.bearing_y;
                        for clip in &clips {
                            assert!(
                                top >= clip.y && top + glyph.h <= clip.y + clip.h,
                                "{text:?}: ink {top}..{} outside {clip:?}",
                                top + glyph.h
                            );
                        }
                    }
                }
                _ => {}
            }
        }
        assert_eq!(lines, if multiline { 2 } else { 1 });
    }
}

#[test]
fn nested_clickable_child_is_first_hit_over_ancestors() {
    use std::cell::RefCell;
    use std::rc::Rc;
    let fired: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));
    let avatar_fired = fired.clone();
    let avatar = RBox(
        Modifier::new()
            .clickable()
            .on_click(move || avatar_fired.borrow_mut().push("avatar")),
    )
    .child(RBox(Modifier::new().size(Dp(36.0), Dp(36.0))));
    let bubble_fired = fired.clone();
    let bubble_long_fired = fired.clone();
    let bubble = RBox(
        Modifier::new()
            .clickable()
            .on_click(move || bubble_fired.borrow_mut().push("bubble"))
            .on_long_click(move || bubble_long_fired.borrow_mut().push("bubble-long")),
    )
    .child(avatar);
    let row_fired = fired.clone();
    let row_long_fired = fired.clone();
    let root = RBox(
        Modifier::new()
            .clickable()
            .on_click(move || row_fired.borrow_mut().push("row"))
            .on_long_click(move || row_long_fired.borrow_mut().push("row-long")),
    )
    .child(bubble);
    let (scene, hits, _) = LayoutEngine::new().layout_frame(
        &root,
        (400, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let innermost = hits
        .iter()
        .filter(|h| h.rect.w > 0.0)
        .min_by(|a, b| a.rect.w.total_cmp(&b.rect.w))
        .expect("innermost hit");
    let center = Vec2 {
        x: innermost.rect.x + innermost.rect.w / 2.0,
        y: innermost.rect.y + innermost.rect.h / 2.0,
    };
    let mut frame = Frame {
        scene,
        hit_regions: hits,
        semantics_nodes: Vec::new(),
        focus_chain: Vec::new(),
    };
    let path = crate::hit_testing::hit_test_frame_path(&frame, center);
    let first = frame
        .hit_regions
        .iter()
        .find(|h| Some(h.id) == path.first().copied())
        .expect("first hit");
    let click = first.on_click.clone().expect("first hit has on_click");
    click();
    assert_eq!(
        *fired.borrow(),
        vec!["avatar"],
        "innermost clickable must own the tap, hit path was {path:?}"
    );
    assert!(first.on_long_click.is_none() || path.len() >= 1);
}

#[test]
fn fractional_max_width_caps_long_content_and_preserves_short_content() {
    let long = Color::from_rgb(255, 0, 0);
    let short = Color::from_rgb(0, 255, 0);
    let row = |width, color| {
        Row(Modifier::new().max_width_frac(0.9).background(color))
            .child(RBox(Modifier::new().size(Dp(width), Dp(24.0))))
    };
    let root = RBox(Modifier::new()).child(
        Column(
            Modifier::new()
                .width(Dp(400.0))
                .align_items(AlignItems::START),
        )
        .child((row(500.0, long), row(120.0, short))),
    );
    let (scene, _, _) = LayoutEngine::new().layout_frame(
        &root,
        (600, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let width = |color| {
        scene.nodes.iter().find_map(|node| match node {
            SceneNode::Rect {
                rect,
                brush: Brush::Solid(fill),
                ..
            } if *fill == color => Some(rect.w),
            _ => None,
        })
    };
    assert_eq!(width(long), Some(360.0));
    assert_eq!(width(short), Some(120.0));
}

#[test]
fn multiline_text_input_starts_at_the_top_unless_centering_is_asked_for() {
    let first_line_y = |center: bool| {
        let input = repose_core::modifier::TextInputConfig {
            value: "one\ntwo".into(),
            multiline: true,
            center_content_vertically: center,
            ..Default::default()
        };
        let root = Column(Modifier::new().size(Dp(200.0), Dp(100.0)))
            .child(RBox(Modifier::new().fill_max_size().text_input(input)));
        let (scene, _, _) = LayoutEngine::new().layout_frame(
            &root,
            (200, 100),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        scene
            .nodes
            .iter()
            .find_map(|node| match node {
                SceneNode::Text { rect, text, .. } if text.as_ref() == "one" => Some(rect.y),
                _ => None,
            })
            .expect("first line painted")
    };
    assert_eq!(first_line_y(false), 0.0, "multiline text is top-aligned");
    assert!(
        first_line_y(true) > 20.0,
        "explicit centering still moves the block down"
    );
}

#[test]
fn filled_viewport_reserves_the_header_and_rail_and_wraps_capped_cards() {
    let cards = crate::FlowRow(
        Modifier::new().fill_max_width().gap(Dp(12.0)),
        Default::default(),
    )
    .child(
        (0..4)
            .map(|_| {
                RBox(
                    Modifier::new()
                        .fill_max_width()
                        .max_width(Dp(280.0))
                        .height(Dp(64.0))
                        .background(Color::WHITE),
                )
            })
            .collect::<Vec<_>>(),
    );
    let page = Column(Modifier::new().fill_max_width().max_width(Dp(1180.0))).child((
        RBox(Modifier::new().fill_max_width()).child(
            Column(Modifier::new().align_items(AlignItems::CENTER)).child((
                RBox(
                    Modifier::new()
                        .size(Dp(80.0), Dp(24.0))
                        .background(Color::BLACK),
                ),
                RBox(Modifier::new().fill_max_width().height(Dp(16.0))),
            )),
        ),
        cards,
    ));
    let root = Column(Modifier::new().fill_max_size()).child((
        RBox(Modifier::new().height(Dp(88.0)).fill_max_width()),
        Row(Modifier::new().fill_max_size()).child((
            RBox(Modifier::new().width(Dp(292.0)).fill_max_height()),
            crate::scroll::ScrollArea(
                Modifier::new()
                    .fill_max_size()
                    .padding(Dp(24.0))
                    .background(Color::WHITE),
                std::rc::Rc::new(crate::scroll::ScrollState::new()),
                page,
            ),
        )),
    ));
    let mut engine = LayoutEngine::new();
    for (width, columns) in [(1600, 4), (1200, 2), (560, 1), (1600, 4)] {
        let (scene, _, _) = engine.layout_frame(
            &root,
            (width, 800),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        let rects: Vec<_> = scene
            .nodes
            .iter()
            .filter_map(|node| match node {
                SceneNode::Rect { rect, .. } => Some(*rect),
                _ => None,
            })
            .collect();
        let pane = rects[0];
        assert_eq!(
            (pane.x, pane.y, pane.w, pane.h),
            (292.0, 88.0, width as f32 - 292.0, 712.0)
        );
        let page_width = (pane.w - 48.0).min(1180.0);
        assert_eq!(rects[1].x + 40.0, pane.x + 24.0 + page_width / 2.0);
        assert_eq!(rects.len(), 6);
        for (i, card) in rects[2..].iter().enumerate() {
            assert_eq!(card.w, page_width.min(280.0));
            assert_eq!(card.x, pane.x + 24.0 + (i % columns) as f32 * 292.0);
            assert_eq!(card.y, rects[2].y + (i / columns) as f32 * 76.0);
        }
    }
}

#[test]
fn fractional_fills_use_remaining_space_before_weight_distribution() {
    let root = Row(Modifier::new()
        .fill_max_size()
        .padding(Dp(10.0))
        .gap(Dp(8.0)))
    .child((
        RBox(
            Modifier::new()
                .weight(1.0)
                .height(Dp(20.0))
                .background(Color::BLACK),
        ),
        RBox(
            Modifier::new()
                .fill_max_size()
                .width(Dp(72.0))
                .background(Color::WHITE),
        ),
        RBox(
            Modifier::new()
                .fill_max_width_frac(0.5)
                .height(Dp(20.0))
                .background(Color::WHITE),
        ),
        RBox(
            Modifier::new()
                .fill_max_width_frac(0.5)
                .height(Dp(20.0))
                .background(Color::WHITE),
        ),
    ));
    let mut engine = LayoutEngine::new();
    for (width, expected) in [
        (500, [88.0, 72.0, 200.0, 96.0]),
        (300, [38.0, 72.0, 100.0, 46.0]),
        (500, [88.0, 72.0, 200.0, 96.0]),
    ] {
        let (scene, _, _) = engine.layout_frame(
            &root,
            (width, 80),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        let widths: Vec<_> = scene
            .nodes
            .iter()
            .filter_map(|node| match node {
                SceneNode::Rect { rect, .. } => Some(rect.w),
                _ => None,
            })
            .collect();
        assert_eq!(widths, expected);
    }
}

#[test]
fn fractional_fill_width_sizes_box_in_zstack_row() {
    let red = Color::from_rgb(255, 0, 0);
    let width_of = |inner: View| {
        let root = Column(
            Modifier::new()
                .width(Dp(600.0))
                .height(Dp(200.0))
                .align_items(AlignItems::START),
        )
        .child(inner);
        let (scene, _, _) = LayoutEngine::new().layout_frame(
            &root,
            (600, 200),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        scene.nodes.iter().find_map(|node| match node {
            SceneNode::Rect {
                rect,
                brush: Brush::Solid(fill),
                ..
            } if *fill == red => Some((rect.w, rect.h)),
            _ => None,
        })
    };
    let direct = crate::ZStack(
        Modifier::new()
            .width(Dp(300.0))
            .height(Dp(42.0))
            .background(Color::from_rgb(0, 0, 0)),
    )
    .child(RBox(
        Modifier::new()
            .fill_max_height()
            .fill_max_width_frac(0.5)
            .background(red),
    ));
    assert_eq!(width_of(direct), Some((150.0, 42.0)), "direct box");
    let wrapped = crate::ZStack(
        Modifier::new()
            .width(Dp(300.0))
            .height(Dp(42.0))
            .background(Color::from_rgb(0, 0, 0)),
    )
    .child(
        Row(Modifier::new().fill_max_size()).child(RBox(
            Modifier::new()
                .fill_max_height()
                .fill_max_width_frac(0.5)
                .background(red),
        )),
    );
    assert_eq!(width_of(wrapped), Some((150.0, 42.0)), "row wrapped box");
}

#[test]
fn weighted_text_ellipsizes_inside_weighted_column_row() {
    // Mirrors a chat room row: outer Row > avatar + Column(weight) > Row >
    // Text(weight, ellipsize). The weighted text must resolve against the
    // definite width from the outer Row, not collapse to its zero basis
    // inside the shrink-wrapped inner Row, nor overflow at intrinsic width.
    let long = "server: Hello and welcome! Your account has been created successfully";
    let short = "hi";
    let root = Row(Modifier::new().fill_max_width().width(Dp(300.0))).child((
        RBox(Modifier::new().size(Dp(52.0), Dp(52.0))),
        Column(Modifier::new().weight(1.0).min_width(Dp(0.0))).child((
            Row(Modifier::new()).child(
                Text(long)
                    .size(Sp(14.0))
                    .max_lines(1)
                    .overflow_ellipsize()
                    .modifier(Modifier::new().weight_with_fill(1.0, false)),
            ),
            Row(Modifier::new()).child(
                Text(long)
                    .size(Sp(14.0))
                    .max_lines(1)
                    .overflow_ellipsize()
                    .modifier(Modifier::new().weight(1.0)),
            ),
            Row(Modifier::new()).child(
                Text(short)
                    .size(Sp(14.0))
                    .max_lines(1)
                    .overflow_ellipsize()
                    .modifier(Modifier::new().weight(1.0)),
            ),
        )),
    ));
    let (scene, _, _) = LayoutEngine::new().layout_frame(
        &root,
        (300, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let widths: Vec<f32> = scene
        .nodes
        .iter()
        .filter_map(|node| match node {
            SceneNode::Text { rect, text, .. } if text.as_ref().starts_with("server:") => {
                Some(rect.w)
            }
            _ => None,
        })
        .collect();
    assert_eq!(widths.len(), 2, "both long texts laid out: {widths:?}");
    for w in &widths {
        assert!(
            *w > 0.0 && *w <= 248.0,
            "ellipsized text width {w} must fit the 300dp row minus avatar"
        );
    }
    let short_w = scene.nodes.iter().find_map(|node| match node {
        SceneNode::Text { rect, text, .. } if text.as_ref() == short => Some(rect.w),
        _ => None,
    });
    assert!(
        short_w.is_some_and(|w| w > 0.0),
        "short weighted text keeps its width: {short_w:?}"
    );
}

#[test]
fn test_render_z_index_paints_last() {
    // 1. A red box (painted first, no render_z_index)
    // 2. A blue box with render_z_index(100.0) (should be painted last)

    let red = Color::from_rgb(255, 0, 0);
    let blue = Color::from_rgb(0, 0, 255);

    let red_box = RBox(Modifier::new().size(Dp(100.0), Dp(100.0)).background(red));
    let blue_box = RBox(
        Modifier::new()
            .size(Dp(100.0), Dp(100.0))
            .background(blue)
            .render_z_index(100.0),
    );

    let root = Column(Modifier::new().size(Dp(200.0), Dp(200.0))).child((red_box, blue_box));

    let mut engine = LayoutEngine::new();
    let (scene, _hits, _sems) = engine.layout_frame(
        &root,
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );

    // Find the rect nodes - there should be two (red and blue backgrounds)
    let rects: Vec<_> = scene
        .nodes
        .iter()
        .filter_map(|n| {
            if let SceneNode::Rect { brush, .. } = n {
                Some(*brush)
            } else {
                None
            }
        })
        .collect();

    assert!(
        rects.len() >= 2,
        "Expected at least 2 rect nodes, got {}",
        rects.len()
    );

    // The blue box (with render_z_index) should be painted LAST
    // So its brush should be the last rect in the scene
    let last_rect_brush = rects.last().unwrap();
    assert!(
        matches!(last_rect_brush, Brush::Solid(c) if *c == blue),
        "Expected blue box to be painted last, but got {:?}",
        last_rect_brush
    );

    // And the red box should be painted before the blue
    let second_to_last = rects.get(rects.len() - 2);
    assert!(second_to_last.is_some(), "Expected at least 2 rect nodes");
    let second_brush = second_to_last.unwrap();
    assert!(
        matches!(second_brush, Brush::Solid(c) if *c == red),
        "Expected red box to be painted before blue, but got {:?}",
        second_brush
    );
}

#[test]
fn test_render_z_index_order_by_value() {
    // Test that higher render_z_index values are painted later

    let red = Color::from_rgb(255, 0, 0);
    let green = Color::from_rgb(0, 255, 0);
    let blue = Color::from_rgb(0, 0, 255);

    let box1 = RBox(
        Modifier::new()
            .size(Dp(50.0), Dp(50.0))
            .background(red)
            .render_z_index(10.0),
    );
    let box2 = RBox(
        Modifier::new()
            .size(Dp(50.0), Dp(50.0))
            .background(green)
            .render_z_index(20.0),
    );
    let box3 = RBox(
        Modifier::new()
            .size(Dp(50.0), Dp(50.0))
            .background(blue)
            .render_z_index(5.0),
    );

    let root = Column(Modifier::new().size(Dp(200.0), Dp(200.0))).child((box1, box2, box3));

    let mut engine = LayoutEngine::new();
    let (scene, _hits, _sems) = engine.layout_frame(
        &root,
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );

    let rects: Vec<_> = scene
        .nodes
        .iter()
        .filter_map(|n| {
            if let SceneNode::Rect { brush, .. } = n {
                Some(*brush)
            } else {
                None
            }
        })
        .collect();

    // Order should be: BLUE (z=5), RED (z=10), GREEN (z=20)
    assert!(rects.len() >= 3, "Expected at least 3 rects");

    let len = rects.len();
    assert!(
        matches!(&rects[len - 3], Brush::Solid(c) if *c == blue),
        "Expected BLUE (z=5) third from last"
    );
    assert!(
        matches!(&rects[len - 2], Brush::Solid(c) if *c == red),
        "Expected RED (z=10) second from last"
    );
    assert!(
        matches!(&rects[len - 1], Brush::Solid(c) if *c == green),
        "Expected GREEN (z=20) last"
    );
}

#[test]
fn test_render_z_index_with_nested_children() {
    // This test mimics the showcase scenario:
    // Stack {
    //   Column { red_box, green_box }  // This is like the main content
    //   blue_box with render_z_index(1000)  // This is like the hint overlay
    // }
    // The blue_box should be painted AFTER all contents of Column

    let red = Color::from_rgb(255, 0, 0);
    let green = Color::from_rgb(0, 255, 0);
    let blue = Color::from_rgb(0, 0, 255);

    let red_box = RBox(Modifier::new().size(Dp(50.0), Dp(50.0)).background(red));
    let green_box = RBox(Modifier::new().size(Dp(50.0), Dp(50.0)).background(green));

    let content = Column(Modifier::new()).child((red_box, green_box));

    let overlay = RBox(
        Modifier::new()
            .size(Dp(30.0), Dp(30.0))
            .background(blue)
            .render_z_index(1000.0),
    );

    let root = Column(Modifier::new().size(Dp(200.0), Dp(200.0))).child((content, overlay));

    let mut engine = LayoutEngine::new();
    let (scene, _hits, _sems) = engine.layout_frame(
        &root,
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );

    let rects: Vec<_> = scene
        .nodes
        .iter()
        .filter_map(|n| {
            if let SceneNode::Rect { brush, .. } = n {
                Some(*brush)
            } else {
                None
            }
        })
        .collect();

    // Order should be: RED, GREEN, then BLUE (because blue has render_z_index)
    assert!(
        rects.len() >= 3,
        "Expected at least 3 rects, got {}",
        rects.len()
    );

    let len = rects.len();
    // Blue should be LAST
    assert!(
        matches!(&rects[len - 1], Brush::Solid(c) if *c == blue),
        "Expected BLUE (z=1000) to be painted last, but got {:?}",
        rects[len - 1]
    );

    // Red and Green should be before blue
    // Find their positions
    let blue_pos = rects
        .iter()
        .position(|b| matches!(b, Brush::Solid(c) if *c == blue))
        .unwrap();
    let red_pos = rects
        .iter()
        .position(|b| matches!(b, Brush::Solid(c) if *c == red))
        .unwrap();
    let green_pos = rects
        .iter()
        .position(|b| matches!(b, Brush::Solid(c) if *c == green))
        .unwrap();

    assert!(red_pos < blue_pos, "Red should be painted before blue");
    assert!(green_pos < blue_pos, "Green should be painted before blue");
}

#[test]
fn test_render_z_index_paints_over_scrollbars() {
    // This test verifies that a node with render_z_index paints AFTER scrollbars
    // Structure:
    // Stack {
    //   Scroll(tall content)  // This will show a scrollbar
    //   Box with render_z_index(1000)  // This should paint LAST
    // }

    let content_color = Color::from_rgb(100, 100, 100);
    let overlay_color = Color::from_rgb(0, 0, 255);

    // Tall content inside scroll - 500px tall in 200px viewport
    let tall_content = RBox(
        Modifier::new()
            .size(Dp(180.0), Dp(500.0))
            .background(content_color),
    );

    let scroll = RBox(Modifier::new().size(Dp(200.0), Dp(200.0)).vertical_scroll(
        ScrollAxisBinding {
            show_scrollbar: true,
            ..Default::default()
        },
    ))
    .child(tall_content);

    let overlay = RBox(
        Modifier::new()
            .size(Dp(50.0), Dp(50.0))
            .background(overlay_color)
            .render_z_index(1000.0),
    );

    let root = Column(Modifier::new().size(Dp(200.0), Dp(200.0))).child((scroll, overlay));

    let mut engine = LayoutEngine::new();
    let (scene, _hits, _sems) = engine.layout_frame(
        &root,
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );

    // Collect all rect nodes (this includes content, scrollbar track, scrollbar thumb, and overlay)
    let rects: Vec<_> = scene
        .nodes
        .iter()
        .filter_map(|n| {
            if let SceneNode::Rect { brush, .. } = n {
                Some(*brush)
            } else {
                None
            }
        })
        .collect();

    // The overlay (blue) should be painted LAST
    let overlay_pos = rects
        .iter()
        .position(|b| matches!(b, Brush::Solid(c) if *c == overlay_color));
    assert!(
        overlay_pos.is_some(),
        "Overlay should be present in scene, rects: {:?}",
        rects
    );
    let overlay_pos = overlay_pos.unwrap();

    // Check that overlay is painted last (after scrollbar)
    assert_eq!(
        overlay_pos,
        rects.len() - 1,
        "Overlay should be the last rect, but it's at position {} of {}. Rects: {:?}",
        overlay_pos,
        rects.len(),
        rects
    );
}

#[test]
fn test_render_z_index_with_overlay_host() {
    // This test mimics the showcase app structure more closely:
    // Stack {
    //   OverlayHost { content with Scroll }
    //   Box with render_z_index(1000)  // Hint box
    // }
    use crate::overlay::OverlayHandle;

    let content_color = Color::from_rgb(100, 100, 100);
    let overlay_color = Color::from_rgb(0, 0, 255);

    // Tall content inside scroll - 500px tall in 200px viewport
    let tall_content = RBox(
        Modifier::new()
            .size(Dp(180.0), Dp(500.0))
            .background(content_color),
    );
    let scroll = RBox(Modifier::new().size(Dp(200.0), Dp(200.0)).vertical_scroll(
        ScrollAxisBinding {
            show_scrollbar: true,
            ..Default::default()
        },
    ))
    .child(tall_content);

    // Create an OverlayHost wrapping the scroll content
    let overlay_handle = OverlayHandle::new();
    let overlay_host = overlay_handle.host(Modifier::new().fill_max_size(), scroll);

    // The hint box with render_z_index should paint on top
    let hint_box = RBox(
        Modifier::new()
            .size(Dp(50.0), Dp(50.0))
            .background(overlay_color)
            .render_z_index(1000.0),
    );

    // Final structure: Stack { OverlayHost, HintBox }
    let root = Column(Modifier::new().size(Dp(200.0), Dp(200.0))).child((overlay_host, hint_box));

    let mut engine = LayoutEngine::new();
    let (scene, _hits, _sems) = engine.layout_frame(
        &root,
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );

    // Collect all rect nodes
    let rects: Vec<_> = scene
        .nodes
        .iter()
        .filter_map(|n| {
            if let SceneNode::Rect { brush, .. } = n {
                Some(*brush)
            } else {
                None
            }
        })
        .collect();

    // The hint box (blue) should be painted LAST
    let overlay_pos = rects
        .iter()
        .position(|b| matches!(b, Brush::Solid(c) if *c == overlay_color));
    assert!(
        overlay_pos.is_some(),
        "Hint box should be present in scene, rects: {:?}",
        rects
    );
    let overlay_pos = overlay_pos.unwrap();

    // Check that hint box is painted last (after scrollbar)
    assert_eq!(
        overlay_pos,
        rects.len() - 1,
        "Hint box should be the last rect, but it's at position {} of {}. Rects: {:?}",
        overlay_pos,
        rects.len(),
        rects
    );
}

#[test]
fn test_subcompose_layout_runs_closure_and_lays_out() {
    use crate::subcompose::SubcomposeLayout;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let red = Color::from_rgb(255, 0, 0);
    let call_count = Arc::new(AtomicUsize::new(0));
    let count_clone = call_count.clone();

    let sub = SubcomposeLayout(Modifier::new().size(Dp(200.0), Dp(100.0)), move |scope| {
        count_clone.fetch_add(1, Ordering::SeqCst);
        assert!(
            scope.max_width.0 > 0.0,
            "scope.max_width should be positive"
        );
        RBox(Modifier::new().size(Dp(100.0), Dp(50.0)).background(red))
    });

    let root = Column(Modifier::new()).child(sub);

    let mut engine = LayoutEngine::new();
    let (scene, _hits, _sems) = engine.layout_frame(
        &root,
        (400, 400),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );

    assert!(
        call_count.load(Ordering::SeqCst) >= 1,
        "SubcomposeLayout closure should have been invoked"
    );

    let has_red_rect = scene
        .nodes
        .iter()
        .any(|n| matches!(n, SceneNode::Rect { brush: Brush::Solid(c), .. } if *c == red));
    assert!(
        has_red_rect,
        "Subcomposed child (red box) should produce a Rect scene node"
    );
}

#[test]
fn test_subcompose_layout_caches_closure_across_frames() {
    use crate::subcompose::SubcomposeLayout;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let call_count = Arc::new(AtomicUsize::new(0));
    let count_clone = call_count.clone();

    let sub = SubcomposeLayout(Modifier::new().size(Dp(200.0), Dp(100.0)), move |_scope| {
        count_clone.fetch_add(1, Ordering::SeqCst);
        RBox(Modifier::new().size(Dp(50.0), Dp(50.0)))
    });

    let root = Column(Modifier::new()).child(sub);
    let mut engine = LayoutEngine::new();

    // First frame - closure runs.
    let _ = engine.layout_frame(
        &root,
        (400, 400),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let after_first = call_count.load(Ordering::SeqCst);
    assert_eq!(after_first, 1, "closure should run once on first frame");

    // Subsequent frames with no changes - closure stays cached.
    for _ in 0..10 {
        let _ = engine.layout_frame(
            &root,
            (400, 400),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
    }
    assert_eq!(
        call_count.load(Ordering::SeqCst),
        1,
        "closure should NOT re-run when content and scope are stable"
    );
}

#[test]
fn test_subcompose_layout_ancestor_modifier_narrows_scope_through_engine() {
    use crate::subcompose::SubcomposeLayout;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    let captured_max_w = Arc::new(AtomicU32::new(0));
    let cap = captured_max_w.clone();

    // Box(width=320) -> SubcomposeLayout(closure) - closure should see
    // max_width == 320.0, not the window's 800.0.
    let sub = SubcomposeLayout(Modifier::new(), move |scope| {
        cap.store(scope.max_width.to_bits(), Ordering::SeqCst);
        RBox(Modifier::new().size(Dp(100.0), Dp(50.0)))
    });
    let root =
        Column(Modifier::new()).child(crate::Box(Modifier::new().width(Dp(320.0))).child(sub));

    let mut engine = LayoutEngine::new();
    let _ = engine.layout_frame(
        &root,
        (800, 600),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );

    let observed = f32::from_bits(captured_max_w.load(Ordering::SeqCst));
    assert_eq!(observed, 320.0, "ancestor width should propagate to scope");
}

#[test]
fn test_subcompose_scope_honors_fractional_max_width() {
    use crate::subcompose::SubcomposeLayout;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    let captured_max_w = Arc::new(AtomicU32::new(0));
    let cap = captured_max_w.clone();

    let sub = SubcomposeLayout(Modifier::new(), move |scope| {
        cap.store(scope.max_width.to_bits(), Ordering::SeqCst);
        RBox(Modifier::new().size(Dp(100.0), Dp(50.0)))
    });
    let root = Column(Modifier::new()).child(
        RBox(Modifier::new().width(Dp(400.0)))
            .child(Row(Modifier::new().max_width_frac(0.9)).child(sub)),
    );

    let _ = LayoutEngine::new().layout_frame(
        &root,
        (800, 600),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );

    let observed = f32::from_bits(captured_max_w.load(Ordering::SeqCst));
    assert_eq!(
        observed, 360.0,
        "a fractional max width should cap the subcompose scope"
    );
}

fn make_engine() -> LayoutEngine {
    LayoutEngine::new()
}

#[test]
fn test_vertical_scroll_content_can_exceed_viewport() {
    use crate::scroll::{ScrollArea, ScrollState};
    use std::rc::Rc;

    let state = ScrollState::new();
    // Tall content inside fixed-height scroll
    let root = ScrollArea(
        Modifier::new().height(Dp(100.0)).width(Dp(200.0)),
        Rc::new(state),
        Column(Modifier::new())
            .child(RBox(
                Modifier::new().height(Dp(80.0)).background(Color::WHITE),
            ))
            .child(RBox(
                Modifier::new().height(Dp(80.0)).background(Color::BLACK),
            )),
    );
    let mut eng = LayoutEngine::new();
    let (_scene, hits, _) = eng.layout_frame(
        &root,
        (200, 100),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    // Content is taller than the viewport -> a scroll hit region must exist.
    assert!(
        hits.iter().any(|h| h.on_scroll.is_some()),
        "scroll container should emit a scroll hit region when content overflows"
    );
}

#[test]
fn focused_node_is_revealed_in_scroll_viewport() {
    use crate::scroll::{ScrollArea, ScrollState};
    use std::rc::Rc;

    let state = ScrollState::new();
    let root = ScrollArea(
        Modifier::new().height(Dp(100.0)).width(Dp(200.0)),
        Rc::new(state.clone()),
        Column(Modifier::new())
            .child(RBox(Modifier::new().height(Dp(80.0))))
            .child(RBox(
                Modifier::new()
                    .height(Dp(20.0))
                    .background(Color::BLACK)
                    .text_input(repose_core::modifier::TextInputConfig::default()),
            ))
            .child(RBox(Modifier::new().height(Dp(80.0)))),
    );
    let mut eng = LayoutEngine::new();
    eng.layout_frame(
        &root,
        (200, 100),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let input_nid = eng
        .view_ids
        .keys()
        .copied()
        .find(|nid| {
            eng.tree
                .get(*nid)
                .is_some_and(|n| n.modifier.text_input.is_some())
        })
        .expect("text input laid out");
    let parent_nid = eng.tree.get(input_nid).unwrap().parent.unwrap();
    let target_vid = eng.view_ids[&parent_nid];
    eng.layout_frame(
        &root,
        (200, 100),
        &HashMap::new(),
        &Interactions::default(),
        Some(target_vid),
    );
    assert!(
        state.get() > 0.0,
        "focusing an off-viewport node should scroll it into view, offset={}",
        state.get()
    );
}

#[test]
fn test_nested_scroll_nav_like() {
    use crate::scroll::{ScrollArea, ScrollState};
    use std::rc::Rc;

    // Outer column fill + inner ScrollArea with tall page (showcase nav pattern).
    // Inner content layout height must exceed the viewport while the outer
    // container still lays out without panicking.
    let white = Color::WHITE;
    let state = ScrollState::new();
    let inner = ScrollArea(
        Modifier::new().height(Dp(100.0)).fill_max_width(),
        Rc::new(state),
        Column(Modifier::new()).child(RBox(Modifier::new().height(Dp(300.0)).background(white))),
    );
    let root = Column(Modifier::new().size(Dp(200.0), Dp(200.0))).child(inner);

    let mut eng = LayoutEngine::new();
    let (scene, hits, _) = eng.layout_frame(
        &root,
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    assert!(
        hits.iter().any(|h| h.on_scroll.is_some()),
        "inner ScrollArea should emit a scroll hit region"
    );
    // The 300dp-tall page must still be laid out (taller than the 100dp viewport),
    // proving scroll content styles let it grow on the scroll axis.
    assert!(
        scene.nodes.iter().any(|n| matches!(
            n,
            SceneNode::Rect {
                brush: Brush::Solid(c),
                rect,
                ..
            } if *c == white && (rect.h - 300.0).abs() < 1.0
        )),
        "tall page should be laid out at its full height inside the scroller"
    );
}

#[test]
fn probe_nested_scroll_max_height_in_dialog_like_outer() {
    use crate::scroll::{ScrollArea, ScrollState};
    use std::rc::Rc;

    let white = Color::WHITE;
    let run = |label: &str, inner_mod: Modifier, outer_scroll: bool| {
        let inner_state = ScrollState::new();
        let inner = ScrollArea(
            inner_mod,
            Rc::new(inner_state),
            Column(Modifier::new())
                .child(RBox(Modifier::new().height(Dp(600.0)).background(white))),
        );
        let body = Column(Modifier::new()).child((
            RBox(Modifier::new().height(Dp(40.0))),
            inner,
            RBox(Modifier::new().height(Dp(48.0))),
        ));
        let root = if outer_scroll {
            let outer_state = ScrollState::new();
            ScrollArea(
                Modifier::new().fill_max_width().max_height(Dp(800.0)),
                Rc::new(outer_state),
                body,
            )
        } else {
            RBox(Modifier::new().size(Dp(400.0), Dp(900.0))).child(body)
        };
        let mut eng = LayoutEngine::new();
        let (scene, hits, _) = eng.layout_frame(
            &root,
            (400, 900),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        let scroll_heights: Vec<f32> = hits
            .iter()
            .filter(|h| h.on_scroll.is_some())
            .map(|h| h.rect.h)
            .collect();
        let white_h = scene.nodes.iter().find_map(|n| match n {
            SceneNode::Rect {
                brush: Brush::Solid(c),
                rect,
                ..
            } if *c == white => Some(rect.h),
            _ => None,
        });
        eprintln!("PROBE {label}: scroll_heights={scroll_heights:?} white={white_h:?}");
        for (i, h) in hits.iter().enumerate() {
            eprintln!(
                "PROBE {label} hit{i}: y={} h={} scroll={}",
                h.rect.y,
                h.rect.h,
                h.on_scroll.is_some()
            );
        }
    };
    run(
        "max_height+outer_scroll",
        Modifier::new().fill_max_width().max_height(Dp(360.0)),
        true,
    );
    run(
        "max_height+plain_parent",
        Modifier::new().fill_max_width().max_height(Dp(360.0)),
        false,
    );
    run(
        "height+outer_scroll",
        Modifier::new().fill_max_width().height(Dp(360.0)),
        true,
    );
    run(
        "max+min_height+outer_scroll",
        Modifier::new()
            .fill_max_width()
            .max_height(Dp(360.0))
            .min_height(Dp(360.0)),
        true,
    );
    // Dialog shape: Box + vertical_scroll (no ScrollArea wrapper fn).
    {
        use repose_core::scroll::ScrollBinding;
        let inner_state = ScrollState::new();
        let inner = ScrollArea(
            Modifier::new().fill_max_width().max_height(Dp(360.0)),
            Rc::new(inner_state),
            Column(Modifier::new())
                .child(RBox(Modifier::new().height(Dp(600.0)).background(white))),
        );
        let body = Column(Modifier::new()).child((
            RBox(Modifier::new().height(Dp(40.0))),
            inner,
            RBox(Modifier::new().height(Dp(48.0))),
        ));
        let outer_state = ScrollState::new();
        let binding = match outer_state.to_binding() {
            ScrollBinding::Vertical(b) => b,
            _ => unreachable!(),
        };
        let root = crate::Box(
            Modifier::new()
                .fill_max_width()
                .max_height(Dp(800.0))
                .vertical_scroll(binding),
        )
        .child(body);
        let mut eng = LayoutEngine::new();
        let (_scene, hits, _) = eng.layout_frame(
            &root,
            (400, 900),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        let scroll_heights: Vec<f32> = hits
            .iter()
            .filter(|h| h.on_scroll.is_some())
            .map(|h| h.rect.h)
            .collect();
        eprintln!("PROBE dialog_box_scroll: {scroll_heights:?}");
    }
    // Inner scroller as direct child of outer scroller (no Column).
    {
        let outer_state = ScrollState::new();
        let inner_state = ScrollState::new();
        let inner = ScrollArea(
            Modifier::new().fill_max_width().max_height(Dp(360.0)),
            Rc::new(inner_state),
            Column(Modifier::new())
                .child(RBox(Modifier::new().height(Dp(600.0)).background(white))),
        );
        let root = ScrollArea(
            Modifier::new().fill_max_width().max_height(Dp(800.0)),
            Rc::new(outer_state),
            inner,
        );
        let mut eng = LayoutEngine::new();
        let (_scene, hits, _) = eng.layout_frame(
            &root,
            (400, 900),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        let scroll_heights: Vec<f32> = hits
            .iter()
            .filter(|h| h.on_scroll.is_some())
            .map(|h| h.rect.h)
            .collect();
        eprintln!("PROBE direct_child: {scroll_heights:?}");
    }
}

#[test]
fn test_intrinsic_size_scroll_content_height() {
    use crate::scroll::{ScrollArea, ScrollState};
    use std::rc::Rc;

    let state = ScrollState::new();
    let v = ScrollArea(
        Modifier::new().width(Dp(200.0)),
        Rc::new(state),
        Column(Modifier::new())
            .child(RBox(Modifier::new().height(Dp(80.0))))
            .child(RBox(Modifier::new().height(Dp(80.0)))),
    );
    let mut eng = make_engine();
    let (w, h) = eng.intrinsic_size(&v, IntrinsicSizeMode::MaxContent);
    assert!(
        h >= 160.0 - 1.0,
        "scroll max-content height should reach child sum, got {}",
        h
    );
    assert!(w > 0.0, "width should be positive, got {}", w);
}

#[test]
fn test_intrinsic_size_text_max_content() {
    let mut eng = make_engine();
    let v = Column(Modifier::new()).child(Text("Hello"));
    let (w, h) = eng.intrinsic_size(&v, IntrinsicSizeMode::MaxContent);
    assert!(
        w > 0.0 && h > 0.0,
        "text must have positive size, got ({}, {})",
        w,
        h
    );
}

#[test]
fn test_intrinsic_size_min_content_shrinks() {
    let mut eng = make_engine();
    let v = Column(Modifier::new()).child(Text("Hello"));
    let (min_w, _) = eng.intrinsic_size(&v, IntrinsicSizeMode::MinContent);
    let (max_w, _) = eng.intrinsic_size(&v, IntrinsicSizeMode::MaxContent);
    assert!(
        min_w <= max_w,
        "min-content width should be <= max-content width (min={}, max={})",
        min_w,
        max_w
    );
}

#[test]
fn test_intrinsic_size_column_uses_max_child_width() {
    let mut eng = make_engine();
    let v = Column(Modifier::new())
        .child(Text("Hi"))
        .child(Text("Hello world"));
    let (max_w, _) = eng.intrinsic_size(&v, IntrinsicSizeMode::MaxContent);
    let single_w = eng
        .intrinsic_size(
            &Column(Modifier::new()).child(Text("Hello world")),
            IntrinsicSizeMode::MaxContent,
        )
        .0;
    assert!(
        (max_w - single_w).abs() < 1.0,
        "column max-content width should match widest child (col={}, single={})",
        max_w,
        single_w
    );
}

#[cfg(test)]
mod layer_tests {
    use super::*;

    use crate::{Column, Text, ViewExt};
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    fn collect_nodes(view: &View, _font_px: &dyn Fn(f32) -> f32) -> Vec<SceneNode> {
        let mut engine = LayoutEngine::new();
        let state: HashMap<u64, Rc<RefCell<crate::TextFieldState>>> = HashMap::new();
        let interactions = crate::Interactions::default();
        let (scene, _, _) = engine.layout_frame(view, (400, 400), &state, &interactions, None);
        scene.nodes
    }

    #[test]
    fn test_graphics_layer_emits_begin_end() {
        let view = Column(Modifier::new().graphics_layer(0.5)).child(Text("hello"));
        let nodes = collect_nodes(&view, &|d| d);
        let begin_count = nodes
            .iter()
            .filter(|n| matches!(n, SceneNode::BeginLayer { .. }))
            .count();
        let end_count = nodes
            .iter()
            .filter(|n| matches!(n, SceneNode::EndLayer { .. }))
            .count();
        assert_eq!(
            begin_count, 1,
            "expected exactly one BeginLayer, got {}",
            begin_count
        );
        assert_eq!(
            end_count, 1,
            "expected exactly one EndLayer, got {}",
            end_count
        );
    }

    #[test]
    fn test_no_graphics_layer_means_no_begin_end() {
        let view = Column(Modifier::new()).child(Text("hello"));
        let nodes = collect_nodes(&view, &|d| d);
        let begin_count = nodes
            .iter()
            .filter(|n| matches!(n, SceneNode::BeginLayer { .. }))
            .count();
        let end_count = nodes
            .iter()
            .filter(|n| matches!(n, SceneNode::EndLayer { .. }))
            .count();
        assert_eq!(begin_count, 0);
        assert_eq!(end_count, 0);
    }

    #[test]
    fn test_nested_graphics_layers_emit_nested_pairs() {
        let view = Column(Modifier::new().graphics_layer(0.9))
            .child(Column(Modifier::new().graphics_layer(0.5)).child(Text("nested")));
        let nodes = collect_nodes(&view, &|d| d);
        let begin_count = nodes
            .iter()
            .filter(|n| matches!(n, SceneNode::BeginLayer { .. }))
            .count();
        let end_count = nodes
            .iter()
            .filter(|n| matches!(n, SceneNode::EndLayer { .. }))
            .count();
        assert_eq!(
            begin_count, 2,
            "expected two BeginLayer nodes for nested layers"
        );
        assert_eq!(
            end_count, 2,
            "expected two EndLayer nodes for nested layers"
        );
    }

    #[test]
    fn test_begin_end_are_balanced() {
        // Walk through nodes; BeginLayer +1, EndLayer -1; final depth should be 0.
        let view = Column(Modifier::new().graphics_layer(0.7))
            .child(Column(Modifier::new()).child(Text("inner")));
        let nodes = collect_nodes(&view, &|d| d);
        let mut depth: i32 = 0;
        for n in &nodes {
            match n {
                SceneNode::BeginLayer { .. } => depth += 1,
                SceneNode::EndLayer { .. } => depth -= 1,
                _ => {}
            }
        }
        assert_eq!(depth, 0, "Begin/EndLayer must be balanced");
    }

    #[test]
    fn test_graphics_layer_passes_alpha_through() {
        let view = Column(Modifier::new().graphics_layer(0.42)).child(Text("x"));
        let nodes = collect_nodes(&view, &|d| d);
        let begin = nodes.iter().find_map(|n| match n {
            SceneNode::BeginLayer { alpha, .. } => Some(*alpha),
            _ => None,
        });
        assert_eq!(
            begin,
            Some(0.42),
            "graphics_layer alpha should pass through"
        );
    }

    #[test]
    fn test_transformed_graphics_layer_uses_plain_origin_shift() {
        let view = crate::Box(
            Modifier::new()
                .size(Dp(40.0), Dp(40.0))
                .absolute()
                .inset(Some(Dp(40.0)), Some(Dp(30.0)), None, None)
                .graphics_layer(0.5)
                .scale(0.8),
        )
        .child(Text("x"));
        let nodes = collect_nodes(&view, &|d| d);
        let begin_index = nodes
            .iter()
            .position(|node| matches!(node, SceneNode::BeginLayer { .. }))
            .expect("graphics layer");
        let layer_rect = match &nodes[begin_index] {
            SceneNode::BeginLayer { rect, .. } => *rect,
            _ => unreachable!(),
        };
        let transform = match &nodes[begin_index + 1] {
            SceneNode::PushTransform { transform } => *transform,
            node => panic!("expected transform after BeginLayer, got {node:?}"),
        };
        assert_eq!(transform.translate_x, -layer_rect.x);
        assert_eq!(transform.translate_y, -layer_rect.y);
        assert!(nodes.iter().any(|node| matches!(
            node,
            SceneNode::Text { text, .. } if text.as_ref() == "x"
        )));
    }

    #[test]
    fn test_transformed_graphics_layer_preserves_hit_rect() {
        let view = crate::Box(
            Modifier::new()
                .size(Dp(200.0), Dp(160.0))
                .translate(100.0, 50.0)
                .scale(0.8)
                .transform_origin(0.0, 0.0),
        )
        .child(crate::Box(
            Modifier::new()
                .size(Dp(100.0), Dp(80.0))
                .graphics_layer(1.0)
                .input_blocker(),
        ));
        let mut engine = LayoutEngine::new();
        let state: HashMap<u64, Rc<RefCell<crate::TextFieldState>>> = HashMap::new();
        let (_, hits, _) = engine.layout_frame(
            &view,
            (800, 600),
            &state,
            &crate::Interactions::default(),
            None,
        );
        let hit = hits
            .iter()
            .find(|hit| hit.rect.w > 0.0 && hit.rect.h > 0.0)
            .expect("graphics layer hit");
        assert!((hit.rect.x - 100.0).abs() < 0.01);
        assert!((hit.rect.y - 50.0).abs() < 0.01);
        assert!((hit.rect.w - 80.0).abs() < 0.01);
        assert!((hit.rect.h - 64.0).abs() < 0.01);
    }

    #[test]
    fn test_graphics_layer_alpha_is_clamped() {
        let m = Modifier::new().graphics_layer(2.0);
        assert_eq!(
            m.graphics_layer,
            Some(1.0),
            "alpha above 1.0 should clamp to 1.0"
        );
        let m = Modifier::new().graphics_layer(-0.5);
        assert_eq!(
            m.graphics_layer,
            Some(0.0),
            "negative alpha should clamp to 0.0"
        );
    }
}

#[test]
fn annotated_text_keeps_hard_breaks_when_every_line_fits() {
    let annotated = build_annotated_string(|builder| {
        builder.push_with_style("Heading", SpanStyle::default().font_size(Sp(32.0)));
        builder.push("\nParagraph");
    });
    let root = Column(Modifier::new().width(Dp(500.0))).child(crate::AnnotatedText(annotated));
    let (scene, _, _) = LayoutEngine::new().layout_frame(
        &root,
        (500, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let lines: Vec<_> = scene
        .nodes
        .iter()
        .filter_map(|node| match node {
            SceneNode::Text { rect, text, .. } => Some((text.as_ref(), rect.y)),
            _ => None,
        })
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].0, "Heading");
    assert_eq!(lines[1].0, "Paragraph");
    assert!(lines[1].1 - lines[0].1 >= 32.0);
}

#[test]
fn badge_icon_is_centered_inside_an_end_aligned_overlay() {
    let root = Column(Modifier::new().width(Dp(200.0))).child(
        RBox(Modifier::new().size(Dp(128.0), Dp(128.0))).child((
            RBox(
                Modifier::new()
                    .size(Dp(128.0), Dp(128.0))
                    .background(Color::BLACK),
            ),
            RBox(
                Modifier::new()
                    .fill_max_size()
                    .align_items(AlignItems::END)
                    .justify_content(JustifyContent::FLEX_END),
            )
            .child(
                RBox(
                    Modifier::new()
                        .size(Dp(40.0), Dp(40.0))
                        .align_items(AlignItems::CENTER)
                        .justify_content(JustifyContent::CENTER),
                )
                .child(Text("X").size(Sp(24.0))),
            ),
        )),
    );
    let (scene, _, _) = LayoutEngine::new().layout_frame(
        &root,
        (300, 300),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let text = scene
        .nodes
        .iter()
        .find_map(|node| match node {
            SceneNode::Text { rect, .. } => Some(*rect),
            _ => None,
        })
        .expect("the badge icon is painted");
    let center = (text.x + text.w / 2.0, text.y + text.h / 2.0);
    assert!(
        (center.0 - (128.0 - 20.0)).abs() < 1.0,
        "the badge icon is horizontally centered: {text:?} center {center:?}"
    );
}

#[test]
fn inline_content_is_measured_at_its_placeholder() {
    use repose_core::text::{AnnotatedStringBuilder, Placeholder};
    let mut builder = AnnotatedStringBuilder::new();
    builder.push("ab ");
    builder.push_inline_content(
        "X",
        Placeholder {
            width: Sp(40.0),
            height: Sp(28.0),
        },
        crate::Box(
            Modifier::new()
                .width(Dp(40.0))
                .height(Dp(28.0))
                .background(Color::WHITE),
        ),
    );
    builder.push(" cd");
    let annotated = builder.build();
    let root = Column(Modifier::new().width(Dp(300.0))).child(crate::AnnotatedText(annotated));
    let (scene, _, _) = LayoutEngine::new().layout_frame(
        &root,
        (300, 100),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let rect = scene
        .nodes
        .iter()
        .filter_map(|node| match node {
            SceneNode::Rect { rect, .. } if rect.w >= 39.0 && rect.h >= 27.0 => Some(*rect),
            _ => None,
        })
        .next()
        .expect("the inline content is painted at its placeholder size");
    let texts: Vec<(&str, Rect)> = scene
        .nodes
        .iter()
        .filter_map(|node| match node {
            SceneNode::Text { rect, text, .. } => Some((text.as_ref(), *rect)),
            _ => None,
        })
        .collect();
    assert!(!texts.is_empty(), "the line is painted");
    for (text, text_rect) in &texts {
        assert!(
            text_rect.h >= 27.0,
            "placeholder height raises the line: {text:?} {text_rect:?}"
        );
    }
    let tail = texts
        .iter()
        .find(|(_, text_rect)| text_rect.x >= rect.x + 39.0);
    assert!(
        tail.is_some(),
        "the text after the placeholder is painted: texts={texts:?} placeholder={rect:?}"
    );
}

#[test]
fn test_annotated_text_large_font_not_clipped() {
    use repose_core::SpanStyle;
    let big = SpanStyle::default().font_size(Sp(24.0));
    let anno = build_annotated_string(|b| {
        b.push("Normal ");
        b.push_with_style("Big", big.clone());
        b.push(" normal");
    });
    let v = crate::AnnotatedText(anno).size(Sp(14.0));
    let mut eng = make_engine();
    let (w_anno, h_anno) = eng.intrinsic_size(&v, IntrinsicSizeMode::MaxContent);
    let (w_base, h_base) = eng.intrinsic_size(
        &crate::Text("Normal Big normal").size(Sp(14.0)),
        IntrinsicSizeMode::MaxContent,
    );
    assert!(
        w_anno > w_base,
        "annotated big span should be wider: anno={} base={}",
        w_anno,
        w_base
    );
    assert!(
        h_anno >= 24.0 - 1.0,
        "height must fit 24dp big span, got {}",
        h_anno
    );
    assert!(
        h_anno > h_base,
        "height with big span should exceed base 14dp line"
    );
}

#[test]
fn test_annotated_stroke_expands_bounds() {
    use repose_core::{DrawStyle, SpanStyle};
    let s = SpanStyle::default()
        .draw_style(DrawStyle::stroke(0.1))
        .font_size(Sp(20.0));
    let anno = build_annotated_string(|b| {
        b.push_with_style("Stroked", s);
    });
    let v = crate::AnnotatedText(anno).size(Sp(16.0));
    let mut eng = make_engine();
    let (w, h) = eng.intrinsic_size(&v, IntrinsicSizeMode::MaxContent);
    let (w0, h0) = eng.intrinsic_size(
        &crate::Text("Stroked").size(Sp(16.0)),
        IntrinsicSizeMode::MaxContent,
    );
    assert!(w > w0, "stroke should expand width");
    assert!(h > h0, "stroke should expand height");
}

#[test]
fn test_annotated_superscript_expands_height() {
    use repose_core::{BaselineShift, SpanStyle};
    let sp = SpanStyle::default()
        .font_size(Sp(14.0))
        .baseline_shift(BaselineShift::Superscript);
    let anno = build_annotated_string(|b| {
        b.push("a");
        b.push_with_style("super", sp);
        b.push("b");
    });
    let v = crate::AnnotatedText(anno).size(Sp(16.0));
    let mut eng = make_engine();
    let (_, h) = eng.intrinsic_size(&v, IntrinsicSizeMode::MaxContent);
    assert!(
        h > 16.0,
        "superscript should increase measured height, got {}",
        h
    );
}

#[cfg(test)]
mod shadow_tests {
    use super::*;

    use crate::{Column, Text, ViewExt};
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    fn collect_nodes(view: &View) -> Vec<SceneNode> {
        let mut engine = LayoutEngine::new();
        let state: HashMap<u64, Rc<RefCell<crate::TextFieldState>>> = HashMap::new();
        let interactions = crate::Interactions::default();
        let (scene, _, _) = engine.layout_frame(view, (400, 400), &state, &interactions, None);
        scene.nodes
    }

    #[test]
    fn test_shadow_alone_promotes_to_composite_shadow_layer() {
        // Compose promotes shadowElevation to a graphicsLayer automatically.
        let view = Column(Modifier::new().shadow(Dp(8.0), Dp(4.0))).child(Text("x"));
        let nodes = collect_nodes(&view);
        let count = nodes
            .iter()
            .filter(|n| matches!(n, SceneNode::CompositeShadow { .. }))
            .count();
        assert_eq!(
            count, 1,
            "shadow alone must promote to a layer and emit CompositeShadow"
        );
    }

    #[test]
    fn test_layer_with_shadow_emits_composite_shadow() {
        let view =
            Column(Modifier::new().graphics_layer(1.0).shadow(Dp(8.0), Dp(4.0))).child(Text("x"));
        let nodes = collect_nodes(&view);
        let count = nodes
            .iter()
            .filter(|n| matches!(n, SceneNode::CompositeShadow { .. }))
            .count();
        assert_eq!(count, 1, "expected one CompositeShadow");
    }

    #[test]
    fn test_shadow_appears_after_end_layer() {
        // Order: BeginLayer, ...content..., EndLayer, CompositeShadow, (any)CompositeLayer.
        let view =
            Column(Modifier::new().graphics_layer(1.0).shadow(Dp(8.0), Dp(4.0))).child(Text("x"));
        let nodes = collect_nodes(&view);
        let end_idx = nodes
            .iter()
            .position(|n| matches!(n, SceneNode::EndLayer { .. }))
            .expect("EndLayer should be present");
        let shadow_idx = nodes
            .iter()
            .position(|n| matches!(n, SceneNode::CompositeShadow { .. }))
            .expect("CompositeShadow should be present");
        assert!(
            shadow_idx > end_idx,
            "CompositeShadow (idx {}) should come after EndLayer (idx {})",
            shadow_idx,
            end_idx
        );
    }

    #[test]
    fn test_shadow_passes_through_blur_and_offset() {
        let view = Column(
            Modifier::new()
                .graphics_layer(1.0)
                .shadow(Dp(10.0), Dp(6.0)),
        )
        .child(Text("x"));
        let nodes = collect_nodes(&view);
        let shadow = nodes
            .iter()
            .find_map(|n| match n {
                SceneNode::CompositeShadow {
                    blur_px, offset_px, ..
                } => Some((*blur_px, *offset_px)),
                _ => None,
            })
            .expect("CompositeShadow present");
        let (blur, offset) = shadow;
        // 1 dp = 1 px in tests (density scale = 1).
        assert!(blur.0 > 0.0, "blur should be > 0, got {}", blur);
        assert!(offset.1.0 > 0.0, "offset_y should be > 0, got {}", offset.1);
    }

    #[test]
    fn test_elevation_helper_sets_shadow() {
        let m4 = Modifier::new().elevation(Dp(4.0));
        assert!(m4.shadow.is_some(), "elevation(4) should set shadow");
        let m0 = Modifier::new().elevation(Dp(0.0));
        assert!(m0.shadow.is_none(), "elevation(0) should not set shadow");
    }

    #[test]
    fn test_shadow_shape_reaches_the_scene_node() {
        let shape_of = |modifier: Modifier| {
            let view = Column(modifier).child(Text("x"));
            collect_nodes(&view)
                .iter()
                .find_map(|n| match n {
                    SceneNode::CompositeShadow { shape_px, .. } => Some(*shape_px),
                    _ => None,
                })
                .expect("CompositeShadow present")
        };
        let plain = Modifier::new().graphics_layer(1.0).shadow(Dp(8.0), Dp(4.0));
        // Shaped chained before `shadow` on purpose: the shape is an
        // independent modifier field, so ordering must not matter.
        let shaped = Modifier::new()
            .graphics_layer(1.0)
            .shadow_rounded(Dp(12.0))
            .shadow(Dp(8.0), Dp(4.0));
        assert_eq!(shape_of(plain), [Px::ZERO; 4]);
        assert_eq!(shape_of(shaped), [Px(12.0); 4]);
    }

    #[test]
    fn test_zstack_unkeyed_text_reuse_no_stale() {
        use crate::{Column, ZStack};
        let bigname_at = |label: &str, gx: f32, gy: f32| {
            Column(
                Modifier::new()
                    .fill_max_size()
                    .padding_values(PaddingValues {
                        left: Dp(gx - 60.0),
                        top: Dp(gy - 11.0),
                        right: Dp::ZERO,
                        bottom: Dp::ZERO,
                    }),
            )
            .child(
                Column(
                    Modifier::new()
                        .width(Dp(120.0))
                        .height(Dp(22.0))
                        .justify_content(JustifyContent::CENTER)
                        .align_items(AlignItems::CENTER),
                )
                .child(
                    Text(label.to_string())
                        .size(Sp(10.0))
                        .font_family("Silkscreen"),
                ),
            )
        };
        let normal_at = |label: String, gx: f32, gy: f32| {
            Column(
                Modifier::new()
                    .fill_max_size()
                    .padding_values(PaddingValues {
                        left: Dp(gx),
                        top: Dp(gy),
                        right: Dp::ZERO,
                        bottom: Dp::ZERO,
                    }),
            )
            .child(
                Column(Modifier::new().width(Dp(200.0)).height(Dp(16.0)))
                    .child(Text(label).size(Sp(7.0)).font_family("Silkscreen")),
            )
        };
        let hitbox_at = |x: f32, y: f32| {
            Column(
                Modifier::new()
                    .fill_max_size()
                    .padding_values(PaddingValues {
                        left: Dp(x),
                        top: Dp(y),
                        right: Dp::ZERO,
                        bottom: Dp::ZERO,
                    }),
            )
            .child(Column(
                Modifier::new()
                    .width(Dp(24.0))
                    .height(Dp(16.0))
                    .clickable()
                    .on_click(|| {}),
            ))
        };
        let make_page = |page: u8| {
            let mut layers: Vec<View> = Vec::new();
            layers.push(Column(
                Modifier::new()
                    .fill_max_size()
                    .background(Color::from_rgba(0, 0, 0, 230)),
            ));
            if page == 0 {
                for i in 0..4 {
                    let gy = 56.0 + i as f32 * 20.0;
                    layers.push(normal_at(format!("VOL {}", i), 80.0, gy));
                    layers.push(normal_at(format!("{}%", 80 + i * 5), 200.0, gy));
                    layers.push(hitbox_at(40.0, gy - 6.0));
                    layers.push(hitbox_at(240.0, gy - 6.0));
                    layers.push(normal_at("<".into(), 44.0, gy));
                    layers.push(normal_at(">".into(), 252.0, gy));
                }
                layers.push(bigname_at("BACK", 160.0, 200.0));
            } else {
                for i in 0..6 {
                    let gy = 48.0 + i as f32 * 18.0;
                    layers.push(normal_at(format!("V Row {}", i), 80.0, gy));
                    layers.push(hitbox_at(40.0, gy - 6.0));
                    layers.push(hitbox_at(240.0, gy - 6.0));
                }
                for (j, label) in ["VIEW CREDITS", "PROFILE", "COLOR"].iter().enumerate() {
                    let gy = 140.0 + j as f32 * 20.0;
                    layers.push(bigname_at(label, 160.0, gy));
                }
                layers.push(bigname_at("BACK", 160.0, 200.0));
            }
            ZStack(Modifier::new().fill_max_size()).child(layers)
        };
        let mut engine = LayoutEngine::new();
        let root0 = Column(Modifier::new().fill_max_size()).child(make_page(0));
        let _ = engine.layout_frame(
            &root0,
            (800, 600),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        let root1 = Column(Modifier::new().fill_max_size()).child(make_page(1));
        let _ = engine.layout_frame(
            &root1,
            (800, 600),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        let _ = engine.layout_frame(
            &root0,
            (800, 600),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        let (scene, _, _) = engine.layout_frame(
            &root1,
            (800, 600),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        let mut backs: Vec<Rect> = Vec::new();
        for node in &scene.nodes {
            if let SceneNode::Text { rect, text, .. } = node
                && text.as_ref() == "BACK"
            {
                backs.push(*rect);
            }
        }
        assert_eq!(backs.len(), 1, "expected 1 BACK, got {:?}", backs);
        let r = backs[0];
        assert!(r.x > 100.0 && r.x < 200.0, "BACK x off: {}", r.x);
        assert!(
            r.y > 150.0 && r.y < 250.0,
            "BACK y off: {} rect {:?}",
            r.y,
            r
        );
        let mut Credits: Vec<Rect> = Vec::new();
        for node in &scene.nodes {
            if let SceneNode::Text { rect, text, .. } = node
                && text.as_ref() == "VIEW CREDITS"
            {
                Credits.push(*rect);
            }
        }
        assert_eq!(Credits.len(), 1);
        let rc = Credits[0];
        assert!(
            rc.y > 100.0 && rc.y < 200.0,
            "VIEW CREDITS y off: {} {:?}",
            rc.y,
            rc
        );
    }
}

#[test]
fn test_row_baseline_alignment() {
    // Compose-style: the RowScope-flagged children form the baseline group
    // and coincide; a lone flagged child would define the group alone and
    // not move, and unflagged siblings keep normal alignment.
    let root = Row(Modifier::new().size(Dp(400.0), Dp(200.0))).child(row_scope(|s| {
        vec![
            s.align_by_baseline(Text("Ag").size(Sp(32.0)).single_line()),
            s.align_by_baseline(Text("Ag").size(Sp(16.0)).single_line()),
        ]
    }));

    let mut eng = make_engine();
    let (scene, _, _) = eng.layout_frame(
        &root,
        (400, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let mut baselines = Vec::new();
    for node in &scene.nodes {
        if let SceneNode::Text { rect, size, .. } = node {
            let (ascent, _) =
                repose_text::primary_font_vertical_metrics(Some("sans-serif"), 400, size.0);
            baselines.push(rect.y + ascent);
        }
    }
    assert_eq!(baselines.len(), 2, "expected two text runs: {baselines:?}");
    assert!(
        (baselines[0] - baselines[1]).abs() < 2.0,
        "first baselines should coincide: {baselines:?}"
    );
}

#[test]
fn test_row_baseline_alignment_grows_row() {
    // Compose parity: aligning a multi-line child's first baseline to a
    // deep single-line baseline pushes the child's later lines below the
    // row's natural height, so an auto-sized row must grow to fit them
    // (a fixed-size row keeps its height and clips instead).
    let root = Column(Modifier::new()).child((
        Row(Modifier::new()).child(row_scope(|s| {
            vec![
                s.align_by_baseline(Text("Ag").size(Sp(64.0)).single_line()),
                s.align_by_baseline(Text("Ag\nAg").size(Sp(32.0))),
            ]
        })),
        RBox(
            Modifier::new()
                .size(Dp(400.0), Dp(10.0))
                .background(Color::WHITE),
        ),
    ));
    let mut eng = make_engine();
    let (scene, _, _) = eng.layout_frame(
        &root,
        (400, 400),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    // (baseline, top, bottom, height) per text run; the multi-line child
    // paints one run per line, so group by font size.
    let mut big = Vec::new();
    let mut small = Vec::new();
    for node in &scene.nodes {
        if let SceneNode::Text { rect, size, .. } = node {
            let (ascent, _) =
                repose_text::primary_font_vertical_metrics(Some("sans-serif"), 400, size.0);
            let run = (rect.y + ascent, rect.y, rect.y + rect.h, rect.h);
            if size.0 >= 64.0 {
                big.push(run);
            } else {
                small.push(run);
            }
        }
    }
    assert_eq!(big.len(), 1, "expected the 64sp run");
    assert_eq!(small.len(), 2, "expected two 32sp runs, got {small:?}");
    let first_small_baseline = small.iter().map(|r| r.0).fold(f32::INFINITY, f32::min);
    assert!(
        (big[0].0 - first_small_baseline).abs() < 2.5,
        "first baselines should coincide: {big:?} {small:?}"
    );
    let bottom = big
        .iter()
        .chain(small.iter())
        .map(|r| r.2)
        .fold(f32::NEG_INFINITY, f32::max);
    let small_top = small.iter().map(|r| r.1).fold(f32::INFINITY, f32::min);
    let small_bottom = small.iter().map(|r| r.2).fold(f32::NEG_INFINITY, f32::max);
    let tallest = big[0].3.max(small_bottom - small_top);
    // The sentinel box sits directly below the row, so its y is the row height.
    let boxes: Vec<f32> = scene
        .nodes
        .iter()
        .filter_map(|n| match n {
            SceneNode::Rect { rect, .. } => Some(rect.y),
            _ => None,
        })
        .collect();
    assert_eq!(boxes.len(), 1, "expected the sentinel box");
    let row_h = boxes[0];
    assert!(
        row_h > tallest,
        "row should grow beyond its tallest child ({tallest}): {row_h}"
    );
    assert!(
        row_h >= bottom - 1.0,
        "shifted children must fit inside the row (bottom {bottom}): {row_h}"
    );
    assert!(
        row_h <= bottom + 1.0,
        "row should grow exactly enough (bottom {bottom}): {row_h}"
    );
}

#[test]
fn reversed_lazy_column_anchors_short_content_to_bottom() {
    use crate::{LazyColumn, LazyColumnConfig, LazyColumnState};

    let newest = Color::from_rgb(180, 30, 60);
    let state = std::rc::Rc::new(LazyColumnState::new());
    state.set_vp_height(100.0);
    let list = LazyColumn(
        vec![1, 2],
        |item: &i32| *item as u64,
        move |item: i32, _| {
            let color = if item == 1 { newest } else { Color::BLACK };
            RBox(
                Modifier::new()
                    .fill_max_width()
                    .height(Dp(20.0))
                    .background(color),
            )
        },
        LazyColumnConfig {
            state,
            modifier: Modifier::new().fill_max_size(),
            reverse_layout: true,
            ..Default::default()
        },
    );
    let (scene, _, _) = LayoutEngine::new().layout_frame(
        &list,
        (100, 100),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let item = scene
        .nodes
        .iter()
        .find_map(|node| match node {
            SceneNode::Rect {
                rect,
                brush: Brush::Solid(color),
                ..
            } if *color == newest => Some(rect),
            _ => None,
        })
        .expect("newest row is visible");
    assert!((item.y - 80.0).abs() < 1.0);
}

#[test]
fn layout_content_uses_resolved_viewport_under_a_weighted_parent() {
    let heights = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut viewport = Modifier::new().fill_max_width().fill_max_height();
    viewport.layout_content = Some(std::rc::Rc::new({
        let heights = heights.clone();
        move |viewport, _| {
            heights.borrow_mut().push(viewport.y);
            Vec::new()
        }
    }));
    let mut engine = LayoutEngine::new();
    for header in [20.0, 40.0, 40.0, 40.0] {
        let root = Column(Modifier::new().fill_max_size()).child((
            RBox(Modifier::new().height(Dp(header))),
            Column(Modifier::new().fill_max_width().weight(1.0)).child(RBox(viewport.clone())),
        ));
        engine.layout_frame(
            &root,
            (100, 100),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
    }
    assert_eq!(&heights.borrow()[1..], &[80.0, 60.0, 60.0]);
}

#[test]
fn weighted_text_stays_within_lazy_row_bounds() {
    use crate::{LazyColumn, LazyColumnConfig};

    let description = "supercalifragilisticexpialidocious-supercalifragilisticexpialidocious-supercalifragilisticexpialidocious-supercalifragilisticexpialidocious";
    let leading_color = Color::from_rgb(255, 0, 0);
    let action_color = Color::from_rgb(0, 0, 255);
    let list = LazyColumn(
        vec![description],
        |text: &&str| text.len() as u64,
        move |text: &str, _| {
            Row(Modifier::new()
                .fill_max_width()
                .height(Dp(104.0))
                .padding(Dp(12.0))
                .align_items(AlignItems::CENTER))
            .child((
                RBox(
                    Modifier::new()
                        .size(Dp(40.0), Dp(40.0))
                        .flex_shrink(0.0)
                        .background(leading_color),
                ),
                RBox(Modifier::new().width(Dp(12.0)).flex_shrink(0.0)),
                Column(Modifier::new().weight(1.0).gap(Dp(3.0))).child((
                    Text("PackageName").single_line().overflow_ellipsize(),
                    Text(text)
                        .max_lines(2)
                        .overflow_ellipsize()
                        .modifier(Modifier::new().fill_max_width().min_width(Dp(0.0))),
                    Text("v1").single_line(),
                )),
                RBox(Modifier::new().width(Dp(12.0)).flex_shrink(0.0)),
                RBox(
                    Modifier::new()
                        .width(Dp(92.0))
                        .height(Dp(40.0))
                        .flex_shrink(0.0)
                        .background(action_color),
                ),
            ))
        },
        LazyColumnConfig {
            modifier: Modifier::new().fill_max_width().weight(1.0),
            ..Default::default()
        },
    );
    let root = Row(Modifier::new().fill_max_size()).child((
        RBox(Modifier::new().width(Dp(224.0)).fill_max_height()),
        RBox(Modifier::new().weight(1.0).fill_max_height()).child(list),
    ));

    let mut engine = make_engine();
    let _ = engine.layout_frame(
        &root,
        (1200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let (scene, _, _) = engine.layout_frame(
        &root,
        (900, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let texts: Vec<_> = scene
        .nodes
        .iter()
        .filter_map(|node| match node {
            SceneNode::Text { text, .. } => Some(text.as_ref()),
            _ => None,
        })
        .collect();
    let name_index = texts
        .iter()
        .position(|text| *text == "PackageName")
        .expect("package name text");
    let version_index = texts
        .iter()
        .position(|text| *text == "v1")
        .expect("package version text");
    let description_lines = &texts[name_index + 1..version_index];
    assert_eq!(description_lines.len(), 2, "texts: {texts:?}");
    let joined: String = description_lines.iter().copied().collect();
    let ellipsized = description_lines
        .last()
        .is_some_and(|line| line.ends_with('…'));
    assert!(
        ellipsized || joined == description,
        "bounded description should be ellipsized or complete: {texts:?}"
    );

    let action = scene
        .nodes
        .iter()
        .find_map(|node| match node {
            SceneNode::Rect {
                rect,
                brush: Brush::Solid(color),
                ..
            } if *color == action_color => Some(*rect),
            _ => None,
        })
        .expect("fixed action bounds");
    assert!(
        action.x + action.w <= 900.5,
        "fixed action pushed outside shell: {action:?}"
    );
    for node in &scene.nodes {
        if let SceneNode::Text { rect, text, .. } = node
            && description_lines.contains(&text.as_ref())
        {
            assert!(
                rect.x + rect.w <= action.x + 0.5,
                "description {:?} exceeds action bounds: {:?} vs {:?}",
                text,
                rect,
                action
            );
        }
    }
}

#[test]
fn test_intrinsic_and_fit_content_sizing() {
    // `intrinsic_width(Max)` sizes to max-content; `fit_content_width(limit)`
    // shrink-wraps clamped to the limit.
    let wide = Text("hello world hello world").single_line();
    let root = Column(Modifier::new().size(Dp(400.0), Dp(400.0)))
        .child(RBox(Modifier::new().intrinsic_width(IntrinsicSize::Max)).child(wide));
    let mut eng = make_engine();
    let (scene, _, _) = eng.layout_frame(
        &root,
        (400, 400),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    assert!(
        !scene.nodes.is_empty(),
        "intrinsic-width subtree should lay out"
    );

    let narrow = Text("hello world hello world").single_line();
    let root = Column(Modifier::new().size(Dp(400.0), Dp(400.0)))
        .child(RBox(Modifier::new().fit_content_width(Dp(50.0))).child(narrow));
    let mut eng = make_engine();
    let (scene, _, _) = eng.layout_frame(
        &root,
        (400, 400),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    assert!(
        !scene.nodes.is_empty(),
        "fit-content-width subtree should lay out"
    );
}

#[test]
fn test_balanced_flow_row_lays_out() {
    use crate::{FlowColumnConfig, FlowRowConfig};

    let white = Color::WHITE;
    let root = crate::FlowRow(
        Modifier::new().size(Dp(300.0), Dp(300.0)),
        FlowRowConfig {
            balanced: true,
            min_lines: 2,
            ..Default::default()
        },
    )
    .child(RBox(
        Modifier::new().size(Dp(100.0), Dp(20.0)).background(white),
    ))
    .child(RBox(
        Modifier::new().size(Dp(100.0), Dp(20.0)).background(white),
    ))
    .child(RBox(
        Modifier::new().size(Dp(100.0), Dp(20.0)).background(white),
    ));
    let mut eng = make_engine();
    let (scene, _, _) = eng.layout_frame(
        &root,
        (300, 300),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    assert!(
        !scene.nodes.is_empty(),
        "balanced flow row should lay out without errors"
    );

    // Same for the vertical variant.
    let root = crate::FlowColumn(
        Modifier::new().size(Dp(300.0), Dp(300.0)),
        FlowColumnConfig {
            balanced: true,
            min_lines: 2,
            ..Default::default()
        },
    )
    .child(RBox(
        Modifier::new().size(Dp(20.0), Dp(100.0)).background(white),
    ));
    let mut eng = make_engine();
    let (scene, _, _) = eng.layout_frame(
        &root,
        (300, 300),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    assert!(
        !scene.nodes.is_empty(),
        "balanced flow column should lay out without errors"
    );
}

#[test]
fn test_contain_modifiers_lay_out() {
    // Containment must not break layout of ordinary content.
    let white = Color::WHITE;
    let root = Column(Modifier::new().size(Dp(200.0), Dp(200.0)).contain_content())
        .child(RBox(
            Modifier::new().size(Dp(50.0), Dp(50.0)).background(white),
        ))
        .child(Column(Modifier::new().contain_layout()).child(RBox(
            Modifier::new().size(Dp(30.0), Dp(30.0)).background(white),
        )));
    let mut eng = make_engine();
    let (scene, _, _) = eng.layout_frame(
        &root,
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    assert!(!scene.nodes.is_empty(), "contained subtree should lay out");
}

#[test]
fn test_safe_center_alignment_lays_out() {
    use crate::Center;

    // Safe centering keeps content reachable; at minimum it must lay out
    // identically to unsafe centering for fitting content.
    let white = Color::WHITE;
    let root = Center(Modifier::new().size(Dp(200.0), Dp(200.0))).child(RBox(
        Modifier::new().size(Dp(50.0), Dp(50.0)).background(white),
    ));
    let mut eng = make_engine();
    let (scene, _, _) = eng.layout_frame(
        &root,
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    assert!(!scene.nodes.is_empty());

    let safe = Text("hi").single_line();
    let root = Column(
        Modifier::new()
            .size(Dp(200.0), Dp(200.0))
            .content_alignment_safe(Alignment::Center),
    )
    .child(safe);
    let mut eng = make_engine();
    let (scene, _, _) = eng.layout_frame(
        &root,
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    assert!(!scene.nodes.is_empty());
}

#[test]
fn test_debug_taffy_subtree_and_grid_summary() {
    use repose_tree::NodeId;

    let white = Color::WHITE;
    // Grid container with 2 columns; devtools helpers must report it.
    let root = Column(Modifier::new().size(Dp(300.0), Dp(300.0))).child(
        RBox(
            Modifier::new()
                .size(Dp(300.0), Dp(200.0))
                .grid(2, Dp(4.0), Dp(4.0)),
        )
        .child(RBox(
            Modifier::new().size(Dp(50.0), Dp(50.0)).background(white),
        ))
        .child(RBox(
            Modifier::new().size(Dp(50.0), Dp(50.0)).background(white),
        )),
    );
    let mut eng = make_engine();
    let (scene, _, _) = eng.layout_frame(
        &root,
        (300, 300),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    assert!(!scene.nodes.is_empty());

    // Find the grid container's ViewTree NodeId via its size: it is the only
    // 300x200 node. We walk the engine instead: every mapped node that yields
    // a grid summary must be exactly one.
    let mut grid_nodes = 0;
    let mut other_node = None;
    let ids: Vec<NodeId> = eng.taffy_map.keys().copied().collect();
    for nid in &ids {
        if eng.debug_grid_summary(*nid).is_some() {
            grid_nodes += 1;
        } else {
            other_node = Some(*nid);
        }
    }
    assert_eq!(grid_nodes, 1, "expected exactly one grid container");
    // Non-grid nodes yield no grid summary.
    assert!(
        eng.debug_grid_summary(other_node.expect("leaf node"))
            .is_none()
    );

    // debug_taffy_subtree returns non-empty dumps for mapped nodes.
    let some_id = *ids.first().expect("mapped nodes");
    assert!(!eng.debug_taffy_subtree(some_id).is_empty());
}

#[test]
fn test_scrollbar_image_visuals_preserve_thumb_geometry() {
    let track = ControlVisual::image(7, Some(ImageSourceRect::new(0, 0, 4, 16)), Color::WHITE)
        .image_filter(ImageFilter::Nearest);
    let thumb = ControlVisual::image(7, Some(ImageSourceRect::new(4, 0, 8, 16)), Color::WHITE)
        .image_filter(ImageFilter::Nearest);
    let style = ScrollbarStyle::default()
        .with_thickness(Dp(16.0))
        .with_track_inset(Dp(0.0))
        .with_fade_enabled(false)
        .with_fixed_thumb_length(Some(Dp(16.0)))
        .with_track_visuals(ControlVisualSet::default().with_normal(track))
        .with_thumb_visuals(ControlVisualSet::default().with_normal(thumb));
    let scroll_state = ScrollState::new();
    scroll_state.set_show_scrollbar(true);
    let scroll = crate::scroll::ScrollArea(
        Modifier::new()
            .size(Dp(100.0), Dp(200.0))
            .scrollbar_style(style),
        std::rc::Rc::new(scroll_state),
        RBox(Modifier::new().size(Dp(100.0), Dp(400.0))),
    );
    let root = scroll;
    let mut engine = LayoutEngine::new();
    let (scene, hits, _) = engine.layout_frame(
        &root,
        (100, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let images: Vec<_> = scene
        .nodes
        .iter()
        .filter_map(|node| match node {
            SceneNode::Image { rect, style, .. } => Some((*rect, style.source_rect)),
            _ => None,
        })
        .collect();
    assert_eq!(images.len(), 2);
    assert_eq!(images[0].1, Some(ImageSourceRect::new(0, 0, 4, 16)));
    assert_eq!(images[1].1, Some(ImageSourceRect::new(4, 0, 8, 16)));
    assert_eq!(images[1].0.h, 16.0);
    assert!(hits.iter().any(|hit| hit.rect.h == 16.0));

    let default_state = ScrollState::new();
    default_state.set_show_scrollbar(true);
    let default_scroll = crate::scroll::ScrollArea(
        Modifier::new()
            .size(Dp(100.0), Dp(200.0))
            .scrollbar_style(ScrollbarStyle::default().with_fade_enabled(false)),
        std::rc::Rc::new(default_state),
        RBox(Modifier::new().size(Dp(100.0), Dp(400.0))),
    );
    let mut engine = LayoutEngine::new();
    let (scene, _, _) = locals::with_density(locals::Density { scale: 2.0 }, || {
        engine.layout_frame(
            &default_scroll,
            (200, 400),
            &HashMap::new(),
            &Interactions::default(),
            None,
        )
    });
    let radii: Vec<_> = scene
        .nodes
        .iter()
        .filter_map(|node| match node {
            SceneNode::Rect { radius, .. } => Some(*radius),
            _ => None,
        })
        .collect();
    assert_eq!(radii.len(), 2);
    assert!(radii.iter().all(|radius| *radius == [Px(4.0); 4]));
}

/// Compose `scrollbarDrag` parity for the built-in scrollbars: the press grabs
/// without jumping, moves apply relative deltas against the live offset, and
/// overshoot past an end is banked so reversing out stays pinned (Compose
/// `unscrolledDragDistance`). The move handler must exist on the press-time
/// snapshot, which paint-then-dispatch only guarantees when it is installed
/// unconditionally.
#[test]
fn test_scrollbar_thumb_drag_is_relative_with_banked_overshoot() {
    use repose_core::input::{Modifiers, PointerButton, PointerEventKind, PointerId, PointerKind};

    let state = ScrollState::new();
    state.set_show_scrollbar(true);
    let scroll = crate::scroll::ScrollArea(
        Modifier::new().size(Dp(200.0), Dp(200.0)),
        std::rc::Rc::new(state.clone()),
        RBox(Modifier::new().size(Dp(180.0), Dp(500.0))),
    );
    let mut engine = LayoutEngine::new();
    let (_, hits, _) = engine.layout_frame(
        &scroll,
        (200, 200),
        &HashMap::new(),
        // Pressed is empty here: this is the exact frame a fresh press
        // hit-tests, so a move handler gated on "already pressed" would be
        // missing from the gesture snapshot.
        &Interactions::default(),
        None,
    );
    let thumb = hits
        .iter()
        .find(|hit| (hit.z_index - 1000.0).abs() < f32::EPSILON)
        .expect("thumb hit region");
    assert!(
        thumb.on_pointer_down.is_some() && thumb.on_pointer_move.is_some(),
        "thumb must install down+move unconditionally"
    );

    let center = Vec2 {
        x: thumb.rect.x + thumb.rect.w * 0.5,
        y: thumb.rect.y + thumb.rect.h * 0.5,
    };
    let event = |pos: Vec2, kind: PointerEventKind| {
        PointerEvent::new(
            PointerId(0),
            PointerKind::Mouse,
            kind,
            pos,
            1.0,
            Modifiers::default(),
        )
    };

    // Press grabs: no jump.
    thumb.on_pointer_down.as_ref().unwrap()(event(
        center,
        PointerEventKind::Down(PointerButton::Primary),
    ));
    assert_eq!(state.get(), 0.0);

    // Relative delta against the live offset: +40px of thumb travel maps to
    // 40/scale of content, where scale = thumb travel per content px.
    let max_scroll = 500.0 - 200.0;
    let track = hits
        .iter()
        .find(|hit| (hit.z_index - 999.0).abs() < f32::EPSILON)
        .expect("track hit region");
    let max_p = track.rect.h - thumb.rect.h;
    assert!(max_p > 40.0, "test needs room to drag");
    thumb.on_pointer_move.as_ref().unwrap()(event(
        Vec2 {
            x: center.x,
            y: center.y + 40.0,
        },
        PointerEventKind::Move,
    ));
    let expected = 40.0 / (max_p / max_scroll);
    assert!(
        (state.get() - expected).abs() < 1e-3,
        "offset {} != mapped {}",
        state.get(),
        expected
    );

    // Overshoot clamps, then a halfway return stays pinned: the banked
    // overshoot absorbs the reversal instead of jumping to the top.
    thumb.on_pointer_move.as_ref().unwrap()(event(
        Vec2 {
            x: center.x,
            y: center.y + 10_000.0,
        },
        PointerEventKind::Move,
    ));
    assert_eq!(state.get(), max_scroll);
    thumb.on_pointer_move.as_ref().unwrap()(event(
        Vec2 {
            x: center.x,
            y: center.y + 5_000.0,
        },
        PointerEventKind::Move,
    ));
    assert_eq!(
        state.get(),
        max_scroll,
        "banked overshoot must absorb the reversal"
    );

    thumb.on_pointer_up.as_ref().unwrap()(event(
        center,
        PointerEventKind::Up(PointerButton::Primary),
    ));
}

/// Compose `scrollOnPressTrack` parity: pressing the track outside the thumb
/// pages one viewport immediately and arms the 300ms/100ms auto-repeat;
/// release disarms it.
#[test]
fn test_scrollbar_track_press_pages_viewport_and_arms_repeat() {
    use repose_core::input::{Modifiers, PointerButton, PointerEventKind, PointerId, PointerKind};

    let state = ScrollState::new();
    state.set_show_scrollbar(true);
    let scroll = crate::scroll::ScrollArea(
        Modifier::new().size(Dp(200.0), Dp(200.0)),
        std::rc::Rc::new(state.clone()),
        RBox(Modifier::new().size(Dp(180.0), Dp(500.0))),
    );
    let mut engine = LayoutEngine::new();
    let (_, hits, _) = engine.layout_frame(
        &scroll,
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let thumb = hits
        .iter()
        .find(|hit| (hit.z_index - 1000.0).abs() < f32::EPSILON)
        .expect("thumb hit region");
    let track = hits
        .iter()
        .find(|hit| (hit.z_index - 999.0).abs() < f32::EPSILON)
        .expect("track hit region");
    assert!(track.on_pointer_down.is_some());

    let event = |pos: Vec2, kind: PointerEventKind| {
        PointerEvent::new(
            PointerId(0),
            PointerKind::Mouse,
            kind,
            pos,
            1.0,
            Modifiers::default(),
        )
    };
    // Below the thumb, still on the track.
    let below = Vec2 {
        x: track.rect.x + track.rect.w * 0.5,
        y: (thumb.rect.y + thumb.rect.h + 10.0).min(track.rect.y + track.rect.h - 1.0),
    };
    assert!(
        below.y > thumb.rect.y + thumb.rect.h,
        "test press must land outside the thumb"
    );

    track.on_pointer_down.as_ref().unwrap()(event(
        below,
        PointerEventKind::Down(PointerButton::Primary),
    ));
    assert_eq!(
        state.get(),
        200.0,
        "track press must page exactly one viewport"
    );
    assert!(
        crate::scrollbar_repeat::track_repeat_deadline().is_some(),
        "track press must arm auto-repeat"
    );

    track.on_pointer_up.as_ref().unwrap()(event(
        below,
        PointerEventKind::Up(PointerButton::Primary),
    ));
    assert!(
        crate::scrollbar_repeat::track_repeat_deadline().is_none(),
        "release must disarm auto-repeat"
    );
    crate::scrollbar_repeat::cancel_all_track_repeats();
}

/// M3 draws the vertical bar at the end edge respecting layout direction:
/// right in LTR, left in RTL.
#[test]
fn test_scrollbar_vertical_bar_sits_on_end_edge_for_direction() {
    use repose_core::locals::{TextDirection, with_text_direction};

    let build = || {
        let state = ScrollState::new();
        state.set_show_scrollbar(true);
        crate::scroll::ScrollArea(
            Modifier::new().size(Dp(200.0), Dp(200.0)),
            std::rc::Rc::new(state),
            RBox(Modifier::new().size(Dp(180.0), Dp(500.0))),
        )
    };
    let track_at = |hits: &[repose_core::HitRegion]| {
        hits.iter()
            .find(|hit| (hit.z_index - 999.0).abs() < f32::EPSILON)
            .expect("track hit region")
            .rect
    };
    // Same engine for both: the paint cache must invalidate on direction.
    let mut engine = LayoutEngine::new();
    let (_, hits_ltr, _) = engine.layout_frame(
        &build(),
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let ltr = track_at(&hits_ltr);
    assert!(
        ltr.x + ltr.w >= 200.0 - 0.5,
        "LTR bar must sit at the right edge, x={} w={}",
        ltr.x,
        ltr.w
    );

    let (_, hits_rtl, _) = with_text_direction(TextDirection::Rtl, || {
        engine.layout_frame(
            &build(),
            (200, 200),
            &HashMap::new(),
            &Interactions::default(),
            None,
        )
    });
    let rtl = track_at(&hits_rtl);
    assert!(
        rtl.x <= 0.5,
        "RTL bar must sit at the left edge, x={} w={}",
        rtl.x,
        rtl.w
    );
}

/// M3 mirrors the horizontal thumb in RTL: at offset 0 it sits at the track
/// end, not the track start.
#[test]
fn test_scrollbar_horizontal_thumb_mirrors_in_rtl() {
    use repose_core::locals::{TextDirection, with_text_direction};

    let build = || {
        let state = crate::scroll::HorizontalScrollState::new();
        state.set_show_scrollbar(true);
        crate::scroll::HorizontalScrollArea(
            Modifier::new().size(Dp(200.0), Dp(200.0)),
            std::rc::Rc::new(state),
            RBox(Modifier::new().size(Dp(500.0), Dp(180.0))),
        )
    };
    let thumbs = |hits: &[repose_core::HitRegion]| {
        let thumb = hits
            .iter()
            .find(|hit| (hit.z_index - 1000.0).abs() < f32::EPSILON)
            .expect("thumb hit region")
            .rect;
        let track = hits
            .iter()
            .find(|hit| (hit.z_index - 999.0).abs() < f32::EPSILON)
            .expect("track hit region")
            .rect;
        (thumb, track)
    };
    let mut engine = LayoutEngine::new();
    let (_, hits_ltr, _) = engine.layout_frame(
        &build(),
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let (thumb, track) = thumbs(&hits_ltr);
    assert!(
        (thumb.x - track.x).abs() < 1.0,
        "LTR thumb starts at the track start, thumb.x={} track.x={}",
        thumb.x,
        track.x
    );

    let (_, hits_rtl, _) = with_text_direction(TextDirection::Rtl, || {
        engine.layout_frame(
            &build(),
            (200, 200),
            &HashMap::new(),
            &Interactions::default(),
            None,
        )
    });
    let (thumb, track) = thumbs(&hits_rtl);
    assert!(
        ((thumb.x + thumb.w) - (track.x + track.w)).abs() < 1.0,
        "RTL thumb starts at the track end, thumb.right={} track.right={}",
        thumb.x + thumb.w,
        track.x + track.w
    );
}

/// Reverse layout (Compose `reverseLayout`): offset 0 sits at the track end
/// and dragging runs the mapping backwards.
#[test]
fn test_scrollbar_reversed_layout_runs_thumb_backwards() {
    use repose_core::input::{Modifiers, PointerButton, PointerEventKind, PointerId, PointerKind};

    let state = ScrollState::new();
    state.set_show_scrollbar(true);
    state.set_reversed(true);
    let scroll = crate::scroll::ScrollArea(
        Modifier::new().size(Dp(200.0), Dp(200.0)),
        std::rc::Rc::new(state.clone()),
        RBox(Modifier::new().size(Dp(180.0), Dp(500.0))),
    );
    let mut engine = LayoutEngine::new();
    let (_, hits, _) = engine.layout_frame(
        &scroll,
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let thumb = hits
        .iter()
        .find(|hit| (hit.z_index - 1000.0).abs() < f32::EPSILON)
        .expect("thumb hit region")
        .rect;
    let track = hits
        .iter()
        .find(|hit| (hit.z_index - 999.0).abs() < f32::EPSILON)
        .expect("track hit region")
        .rect;
    assert!(
        ((thumb.y + thumb.h) - (track.y + track.h)).abs() < 1.0,
        "reversed thumb must start at the track end at offset 0"
    );

    let event = |pos: Vec2, kind: PointerEventKind| {
        PointerEvent::new(
            PointerId(0),
            PointerKind::Mouse,
            kind,
            pos,
            1.0,
            Modifiers::default(),
        )
    };
    let thumb_hit = hits
        .iter()
        .find(|hit| (hit.z_index - 1000.0).abs() < f32::EPSILON)
        .expect("thumb hit region");
    let center = Vec2 {
        x: thumb.x + thumb.w * 0.5,
        y: thumb.y + thumb.h * 0.5,
    };
    thumb_hit.on_pointer_down.as_ref().unwrap()(event(
        center,
        PointerEventKind::Down(PointerButton::Primary),
    ));
    // Dragging up (negative delta) must increase the offset when reversed.
    thumb_hit.on_pointer_move.as_ref().unwrap()(event(
        Vec2 {
            x: center.x,
            y: center.y - 40.0,
        },
        PointerEventKind::Move,
    ));
    let max_scroll = 500.0 - 200.0;
    let max_p = track.h - thumb.h;
    let expected = 40.0 / (max_p / max_scroll);
    assert!(
        (state.get() - expected).abs() < 1e-3,
        "reversed drag must raise the offset, got {} want {}",
        state.get(),
        expected
    );
    thumb_hit.on_pointer_up.as_ref().unwrap()(event(
        center,
        PointerEventKind::Up(PointerButton::Primary),
    ));
}

/// M3 fade: hidden while idle, wakeup armed once scrolling starts.
#[test]
fn test_scrollbar_fade_hides_when_idle_and_arms_deadline_on_scroll() {
    repose_core::shutdown_composition();
    crate::scrollbar_fade::reset_fade_for_tests();

    let state = ScrollState::new();
    state.set_show_scrollbar(true);
    let scroll = crate::scroll::ScrollArea(
        Modifier::new().size(Dp(200.0), Dp(200.0)),
        std::rc::Rc::new(state.clone()),
        RBox(
            Modifier::new()
                .size(Dp(180.0), Dp(500.0))
                .background(Color::from_rgb(100, 100, 100)),
        ),
    );
    let mut engine = LayoutEngine::new();
    let (scene, _, _) = engine.layout_frame(
        &scroll,
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    // M3 starts hidden when fading is enabled: no 4px scrollbar rects.
    let bars: Vec<_> = scene
        .nodes
        .iter()
        .filter_map(|node| match node {
            SceneNode::Rect { rect, .. } if rect.w == 4.0 => Some(*rect),
            _ => None,
        })
        .collect();
    assert!(
        bars.is_empty(),
        "idle scrollbar must paint nothing, found {bars:?}"
    );
    assert!(crate::scrollbar_fade::scrollbar_fade_deadline().is_none());

    state.set_offset(120.0);
    let _ = engine.layout_frame(
        &scroll,
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    assert!(
        crate::scrollbar_fade::scrollbar_fade_deadline().is_some(),
        "scroll activity must arm the fade-out wakeup"
    );
}

/// Locks the sizing table from Compose's `PainterNode.modifyConstraints`, which
/// `NodeContext::Image` ports: an unspecified axis takes the image's natural
/// size, a definite one (size/fill modifier) wins outright, and the pair is
/// scaled by `ImageFit` before being clamped to the incoming constraints.
#[test]
fn image_reports_compose_intrinsic_size() {
    // A handle no renderer will allocate, so the global size registry is only
    // ever populated by this test.
    const H: u64 = 0xFFFF_FFFF_FFFF;
    set_image_intrinsic_size(H, 100, 50);

    // `FlexStart` keeps the Column from stretching the leaf across the cross
    // axis, so these assert the image's own measured constraints rather than
    // the container's fill behaviour.
    let sized = |m: Modifier| {
        let root = Column(
            Modifier::new()
                .size(Dp(400.0), Dp(400.0))
                .align_items(AlignItems::FLEX_START),
        )
        .child(crate::Image(m, H));
        let mut eng = make_engine();
        let (scene, _, _) = eng.layout_frame(
            &root,
            (400, 400),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        scene.nodes.iter().find_map(|n| match n {
            SceneNode::Image { rect, .. } => Some(*rect),
            _ => None,
        })
    };

    // Unsized: the intrinsic size on both axes, in a Column and in a Row.
    let r = sized(Modifier::new()).expect("image rect");
    assert_eq!(
        (r.w, r.h),
        (100.0, 50.0),
        "unsized image is its natural size"
    );

    // A definite axis wins; the other keeps the natural size unscaled, because
    // the default Contain never upscales.
    let r = sized(Modifier::new().width(Dp(120.0))).expect("image rect");
    assert_eq!(
        (r.w, r.h),
        (120.0, 50.0),
        "width(120) keeps the natural height"
    );

    // Narrower than the source: the whole image scales down, aspect kept.
    let r = sized(Modifier::new().width(Dp(30.0))).expect("image rect");
    assert!(
        (r.w - 30.0).abs() < 1e-3 && (r.h - 15.0).abs() < 1e-3,
        "width(30) scales the pair down, got {r:?}"
    );

    let r = sized(Modifier::new().height(Dp(25.0))).expect("image rect");
    assert_eq!((r.w, r.h), (50.0, 25.0), "height(25) scales the pair down");

    // An explicit size ignores the intrinsic size entirely.
    let r = sized(Modifier::new().size(Dp(200.0), Dp(200.0))).expect("image rect");
    assert_eq!((r.w, r.h), (200.0, 200.0), "an explicit size wins");

    // fill_max fills the parent; fill_max_width only pins the width.
    let fill = |m: Modifier| {
        let root = Column(Modifier::new().size(Dp(400.0), Dp(400.0))).child(
            RBox(
                Modifier::new()
                    .size(Dp(300.0), Dp(150.0))
                    .align_items(AlignItems::FLEX_START),
            )
            .child(crate::Image(m, H)),
        );
        let mut eng = make_engine();
        let (scene, _, _) = eng.layout_frame(
            &root,
            (400, 400),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        scene.nodes.iter().find_map(|n| match n {
            SceneNode::Image { rect, .. } => Some(*rect),
            _ => None,
        })
    };
    let r = fill(Modifier::new().fill_max_size()).expect("image rect");
    assert_eq!((r.w, r.h), (300.0, 150.0), "fill_max fills the parent");
    let r = fill(Modifier::new().fill_max_width()).expect("image rect");
    assert_eq!(
        (r.w, r.h),
        (300.0, 50.0),
        "fill_max_width keeps natural height"
    );

    // An image whose size is not known yet measures to zero, which the renderer
    // then skips. This is Compose's documented behavior for a `Painter` with an
    // unspecified `intrinsicSize`.
    let r = sized(Modifier::new());
    assert!(r.is_some(), "node still exists");
    let unknown = crate::Image(Modifier::new(), H.wrapping_sub(1));
    let root = Column(
        Modifier::new()
            .size(Dp(400.0), Dp(400.0))
            .align_items(AlignItems::FLEX_START),
    )
    .child(unknown);
    let mut eng = make_engine();
    let (scene, _, _) = eng.layout_frame(
        &root,
        (400, 400),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let rect = scene.nodes.iter().find_map(|n| match n {
        SceneNode::Image { rect, .. } => Some(*rect),
        _ => None,
    });
    assert_eq!(
        rect.map(|r| (r.w, r.h)),
        Some((0.0, 0.0)),
        "unknown natural size measures to zero"
    );
}

/// Compose parity: `Column` defaults to `Alignment.Start` on the cross axis,
/// so a child keeps its own width instead of filling the parent. Stretching
/// the cross axis is an explicit `align_items` / `align_self` choice.
#[test]
fn children_do_not_stretch_on_the_cross_axis_by_default() {
    let root = Column(Modifier::new().size(Dp(200.0), Dp(200.0))).child(RBox(
        Modifier::new()
            .height(Dp(20.0))
            .background(Color::from_rgb(255, 0, 0)),
    ));
    let mut eng = make_engine();
    let (scene, _, _) = eng.layout_frame(
        &root,
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let rect = scene.nodes.iter().find_map(|n| match n {
        SceneNode::Rect { rect, .. } => Some(*rect),
        _ => None,
    });
    assert_eq!(
        rect.map(|r| r.h),
        Some(20.0),
        "a child must keep its cross-axis height by default"
    );
    assert_eq!(
        rect.map(|r| r.w),
        Some(0.0),
        "a child without a width must not stretch to fill"
    );

    let stretch = Column(
        Modifier::new()
            .size(Dp(200.0), Dp(200.0))
            .align_items(AlignItems::STRETCH),
    )
    .child(RBox(
        Modifier::new()
            .height(Dp(20.0))
            .background(Color::from_rgb(255, 0, 0)),
    ));
    let mut eng = make_engine();
    let (scene, _, _) = eng.layout_frame(
        &stretch,
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let rect = scene.nodes.iter().find_map(|n| match n {
        SceneNode::Rect { rect, .. } => Some(*rect),
        _ => None,
    });
    assert_eq!(
        rect.map(|r| r.w),
        Some(200.0),
        "align_items(STRETCH) must fill the cross axis"
    );
}

#[test]
fn text_inherits_the_ambient_local_text_style() {
    let themed = repose_core::Theme {
        typography: repose_core::Typography::default().with_font_family("serif"),
        ..repose_core::Theme::default()
    };
    let plain = crate::Text("x");
    let (family, weight) = match &plain.kind {
        ViewKind::Text {
            inline_content: None,
            font_family,
            font_weight,
            ..
        } => (*font_family, *font_weight),
        _ => panic!("expected text"),
    };
    assert_eq!(family, Some("sans-serif"));
    assert_eq!(weight, FontWeight::NORMAL);

    let styled = repose_core::locals::with_theme(themed, || {
        repose_core::locals::with_text_style(
            repose_core::TextStyle {
                font_weight: Some(700),
                ..Default::default()
            },
            || crate::Text("x"),
        )
    });
    let (family, weight) = match &styled.kind {
        ViewKind::Text {
            inline_content: None,
            font_family,
            font_weight,
            ..
        } => (*font_family, *font_weight),
        _ => panic!("expected text"),
    };
    assert_eq!(family, Some("sans-serif"), "explicit style family wins");
    assert_eq!(weight, FontWeight(700));

    let themed_only = repose_core::locals::with_theme(
        repose_core::Theme {
            typography: repose_core::Typography::default().with_font_family("serif"),
            ..repose_core::Theme::default()
        },
        || crate::Text("x"),
    );
    let family = match &themed_only.kind {
        ViewKind::Text {
            inline_content: None,
            font_family,
            ..
        } => *font_family,
        _ => panic!("expected text"),
    };
    assert_eq!(
        family,
        Some("serif"),
        "theme typography family is the fallback"
    );
}

#[test]
fn weight_without_fill_keeps_the_intrinsic_basis() {
    let root = Row(Modifier::new().size(Dp(200.0), Dp(40.0))).child((
        RBox(
            Modifier::new()
                .width(Dp(50.0))
                .height(Dp(40.0))
                .weight_with_fill(1.0, false)
                .background(Color::from_rgb(255, 0, 0)),
        ),
        RBox(
            Modifier::new()
                .height(Dp(40.0))
                .weight(1.0)
                .background(Color::from_rgb(0, 0, 255)),
        ),
    ));
    let mut eng = make_engine();
    let (scene, _, _) = eng.layout_frame(
        &root,
        (200, 40),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let widths: Vec<f32> = scene
        .nodes
        .iter()
        .filter_map(|n| match n {
            SceneNode::Rect { rect, .. } => Some(rect.w),
            _ => None,
        })
        .collect();
    assert_eq!(
        widths,
        vec![50.0, 100.0],
        "unfilled keeps its intrinsic size capped at its share; the filled sibling gets only its own share"
    );
}

#[test]
fn layout_callbacks_report_physical_pixels_and_distinguish_moves_from_resizes() {
    use std::cell::RefCell;
    use std::rc::Rc;

    let positions = Rc::new(RefCell::new(Vec::new()));
    let sizes = Rc::new(RefCell::new(Vec::new()));
    let mut engine = make_engine();
    locals::with_density(locals::Density { scale: 2.0 }, || {
        let positions_cb = {
            let positions = positions.clone();
            move |r: Rect| positions.borrow_mut().push((r.x, r.y, r.w, r.h))
        };
        let sizes_cb = {
            let sizes = sizes.clone();
            move |s: Vec2| sizes.borrow_mut().push((s.x, s.y))
        };
        for (x, w) in [(3.0, 20.0), (3.0, 20.0), (7.0, 20.0), (7.0, 24.0)] {
            let modifier = Modifier::new()
                .size(Dp(w), Dp(10.0))
                .offset(Dp(x), Dp(4.0))
                .repaint_boundary()
                .on_globally_positioned(positions_cb.clone())
                .on_size_changed(sizes_cb.clone());
            let root = Column(Modifier::new()).child(RBox(modifier));
            engine.layout_frame(
                &root,
                (200, 100),
                &HashMap::new(),
                &Interactions::default(),
                None,
            );
        }
    });
    assert_eq!(
        *positions.borrow(),
        [
            (6.0, 8.0, 40.0, 20.0),
            (14.0, 8.0, 40.0, 20.0),
            (14.0, 8.0, 48.0, 20.0)
        ]
    );
    assert_eq!(*sizes.borrow(), [(40.0, 20.0), (48.0, 20.0)]);
}

#[test]
fn explicit_size_clamps_to_tight_parent() {
    let root = Row(Modifier::new().size(Dp(200.0), Dp(40.0))).child((
        RBox(
            Modifier::new()
                .size(Dp(150.0), Dp(20.0))
                .background(Color::from_rgb(255, 0, 0)),
        ),
        RBox(
            Modifier::new()
                .size(Dp(150.0), Dp(20.0))
                .background(Color::from_rgb(0, 0, 255)),
        ),
    ));
    let (scene, _, _) = LayoutEngine::new().layout_frame(
        &root,
        (200, 40),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let widths: Vec<f32> = scene
        .nodes
        .iter()
        .filter_map(|n| match n {
            SceneNode::Rect { rect, .. } => Some(rect.w),
            _ => None,
        })
        .collect();
    assert_eq!(widths, vec![150.0, 50.0]);
}

#[test]
fn exact_child_inside_padded_parent_clamps_at_measure_time() {
    let root = Row(Modifier::new().size(Dp(200.0), Dp(40.0)).padding(Dp(10.0))).child((
        RBox(
            Modifier::new()
                .size(Dp(150.0), Dp(20.0))
                .background(Color::from_rgb(255, 0, 0)),
        ),
        RBox(
            Modifier::new()
                .size(Dp(150.0), Dp(20.0))
                .background(Color::from_rgb(0, 0, 255)),
        ),
    ));
    let (scene, _, _) = LayoutEngine::new().layout_frame(
        &root,
        (200, 40),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let rects: Vec<Rect> = scene
        .nodes
        .iter()
        .filter_map(|n| match n {
            SceneNode::Rect { rect, .. } => Some(*rect),
            _ => None,
        })
        .collect();
    assert_eq!(rects.len(), 2);
    assert_eq!((rects[0].w, rects[0].h), (150.0, 20.0));
    assert_eq!((rects[1].w, rects[1].h), (30.0, 20.0));
    assert_eq!(rects[1].x, 160.0);
}

#[test]
fn required_size_child_overflows_instead_of_clamping() {
    let root = Row(Modifier::new().size(Dp(200.0), Dp(40.0))).child((
        RBox(
            Modifier::new()
                .required_size(Dp(150.0), Dp(20.0))
                .background(Color::from_rgb(255, 0, 0)),
        ),
        RBox(
            Modifier::new()
                .required_size(Dp(150.0), Dp(20.0))
                .background(Color::from_rgb(0, 0, 255)),
        ),
    ));
    let (scene, _, _) = LayoutEngine::new().layout_frame(
        &root,
        (200, 40),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let widths: Vec<f32> = scene
        .nodes
        .iter()
        .filter_map(|n| match n {
            SceneNode::Rect { rect, .. } => Some(rect.w),
            _ => None,
        })
        .collect();
    assert_eq!(widths, vec![150.0, 150.0]);
}

#[test]
fn exact_child_in_scroll_column_keeps_its_size() {
    use crate::scroll::{ScrollArea, ScrollState};
    use std::rc::Rc;

    let state = ScrollState::new();
    let root = ScrollArea(
        Modifier::new().height(Dp(100.0)).width(Dp(200.0)),
        Rc::new(state),
        Column(Modifier::new())
            .child(RBox(
                Modifier::new().height(Dp(80.0)).background(Color::WHITE),
            ))
            .child(RBox(
                Modifier::new().height(Dp(80.0)).background(Color::BLACK),
            )),
    );
    let (scene, _, _) = LayoutEngine::new().layout_frame(
        &root,
        (200, 100),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let heights: Vec<f32> = scene
        .nodes
        .iter()
        .filter_map(|n| match n {
            SceneNode::Rect { rect, .. } => Some(rect.h),
            _ => None,
        })
        .collect();
    assert!(
        heights.contains(&80.0),
        "scroll content keeps exact height: {heights:?}"
    );
    assert_eq!(heights.iter().filter(|h| **h == 80.0).count(), 2);
}

#[test]
fn weighted_text_keeps_its_intrinsic_cross_size() {
    let root = Row(Modifier::new().size(Dp(300.0), Dp(10.0))).child(
        Text("Package name")
            .single_line()
            .modifier(Modifier::new().weight(1.0)),
    );
    let mut eng = make_engine();
    let (scene, _, _) = eng.layout_frame(
        &root,
        (300, 10),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let rect = scene.nodes.iter().find_map(|n| match n {
        SceneNode::Text { rect, .. } => Some(*rect),
        _ => None,
    });
    let rect = rect.expect("weighted text painted");
    assert!(
        rect.h >= 20.0,
        "weighted text must not shrink below its line height: {rect:?}"
    );
    assert_eq!(
        rect.w, 300.0,
        "weighted text takes the row's main-axis share"
    );
}

#[test]
fn box_overlays_children_at_top_start_and_sizes_to_the_largest() {
    let root = RBox(Modifier::new()).child((
        RBox(
            Modifier::new()
                .size(Dp(100.0), Dp(20.0))
                .background(Color::from_rgb(255, 0, 0)),
        ),
        RBox(
            Modifier::new()
                .size(Dp(40.0), Dp(60.0))
                .background(Color::from_rgb(0, 0, 255)),
        ),
    ));
    let mut eng = make_engine();
    let (scene, _, _) = eng.layout_frame(
        &root,
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let rects: Vec<(f32, f32, f32, f32)> = scene
        .nodes
        .iter()
        .filter_map(|n| match n {
            SceneNode::Rect { rect, .. } => Some((rect.x, rect.y, rect.w, rect.h)),
            _ => None,
        })
        .collect();
    assert!(
        rects.contains(&(0.0, 0.0, 100.0, 20.0)),
        "first child at origin: {rects:?}"
    );
    assert!(
        rects.contains(&(0.0, 0.0, 40.0, 60.0)),
        "second child overlays at origin: {rects:?}"
    );
}

#[test]
fn zstack_defaults_to_top_start() {
    use crate::ZStack;

    let root = ZStack(Modifier::new().size(Dp(200.0), Dp(200.0))).child(RBox(
        Modifier::new()
            .size(Dp(50.0), Dp(50.0))
            .background(Color::from_rgb(255, 0, 0)),
    ));
    let mut eng = make_engine();
    let (scene, _, _) = eng.layout_frame(
        &root,
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let rect = scene.nodes.iter().find_map(|n| match n {
        SceneNode::Rect { rect, .. } => Some(*rect),
        _ => None,
    });
    assert_eq!(
        rect.map(|r| (r.x, r.y)),
        Some((0.0, 0.0)),
        "an auto-sized layer must sit at the top-start corner"
    );
}

#[test]
fn animated_visibility_action_does_not_fill_the_row() {
    use crate::anim_ext::{AnimatedVisibility, AnimatedVisibilityConfig, EnterTransition};
    use repose_core::runtime::ComposeGuard;
    use repose_core::scope::Scope;

    let scope = Scope::new();
    let compose = |visible| {
        let guard = ComposeGuard::begin();
        let view = scope.run(|| {
            Row(Modifier::new().fill_max_width()).child((
                RBox(
                    Modifier::new()
                        .weight(1.0)
                        .height(Dp(32.0))
                        .background(Color::BLACK),
                ),
                AnimatedVisibility(
                    visible,
                    RBox(Modifier::new().size(Dp(48.0), Dp(32.0))),
                    AnimatedVisibilityConfig {
                        enter: EnterTransition::fade_in(),
                        ..AnimatedVisibilityConfig::with_key("title:clear-action")
                    },
                ),
            ))
        });
        drop(guard);
        view
    };
    let _ = compose(false);
    let row = compose(true);
    let (scene, _, _) = LayoutEngine::new().layout_frame(
        &row,
        (400, 32),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let field = scene.nodes.iter().find_map(|node| match node {
        SceneNode::Rect {
            rect,
            brush: Brush::Solid(color),
            ..
        } if *color == Color::BLACK => Some(rect.w),
        _ => None,
    });
    assert_eq!(field, Some(352.0));
    scope.dispose();
}

#[test]
fn animated_visibility_overlay_fills_parent_height() {
    use crate::ZStack;
    use crate::anim_ext::{
        AnimatedVisibility, AnimatedVisibilityConfig, EnterTransition, ExitTransition,
    };
    use repose_core::animation::{SystemClock, TestClock, set_clock};
    use repose_core::animation_driver;
    use repose_core::prelude::JustifyContent;
    use repose_core::runtime::ComposeGuard;
    use repose_core::scope::Scope;
    use web_time::Duration;
    use web_time::Instant;

    let mut clock = TestClock { t: Instant::now() };
    set_clock(Box::new(clock.clone()));

    let config = AnimatedVisibilityConfig {
        key: "overlay".into(),
        enter: EnterTransition::scale_in(0.95),
        exit: ExitTransition::scale_out(0.95),
        ..Default::default()
    };
    let scope = Scope::new();
    let compose = |visible: bool| {
        let guard = ComposeGuard::begin();
        let view = scope.run(|| {
            ZStack(Modifier::new().fill_max_size()).child(AnimatedVisibility(
                visible,
                Column(
                    Modifier::new()
                        .fill_max_size()
                        .justify_content(JustifyContent::CENTER)
                        .align_items(AlignItems::CENTER)
                        .background(Color::from_rgb(0, 0, 0)),
                )
                .child(RBox(
                    Modifier::new()
                        .size(Dp(340.0), Dp(300.0))
                        .background(Color::from_rgb(255, 255, 255)),
                )),
                config.clone(),
            ))
        });
        drop(guard);
        view
    };

    // Hidden, then shown: the second pass bumps the transition version so the
    // enter wrapper exists, and a settled animation paints it opaque.
    let _ = compose(false);
    let _ = compose(true);
    clock.t += Duration::from_secs(5);
    set_clock(Box::new(clock.clone()));
    animation_driver::tick();
    let view = compose(true);

    let mut engine = LayoutEngine::new();
    let (scene, _, _) = engine.layout_frame(
        &view,
        (1280, 720),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let rect_of = |c: Color| {
        scene.nodes.iter().find_map(|n| match n {
            SceneNode::Rect {
                rect,
                brush: Brush::Solid(b),
                ..
            } if *b == c => Some(*rect),
            _ => None,
        })
    };

    let scrim = rect_of(Color::from_rgb(0, 0, 0)).expect("scrim is painted");
    assert_eq!(
        (scrim.x, scrim.y, scrim.w, scrim.h),
        (0.0, 0.0, 1280.0, 720.0),
        "enter wrapper must not shrink a fill_max_size overlay to content height"
    );
    let panel = rect_of(Color::from_rgb(255, 255, 255)).expect("panel is painted");
    assert_eq!(
        (panel.x, panel.y, panel.w, panel.h),
        (470.0, 210.0, 340.0, 300.0),
        "overlay content must stay centered inside the full-height scrim"
    );

    scope.dispose();
    set_clock(Box::new(SystemClock));
}

#[test]
fn animated_visibility_exit_keeps_absolute_offset() {
    use crate::ZStack;
    use crate::anim_ext::{
        AnimatedVisibility, AnimatedVisibilityConfig, EnterTransition, ExitTransition,
    };
    use repose_core::animation::{SystemClock, TestClock, set_clock};
    use repose_core::animation_driver;
    use repose_core::runtime::ComposeGuard;
    use repose_core::scope::Scope;
    use web_time::{Duration, Instant};

    let mut clock = TestClock { t: Instant::now() };
    set_clock(Box::new(clock.clone()));
    let config = AnimatedVisibilityConfig {
        key: "abs-exit".into(),
        enter: EnterTransition::fade_in().and(EnterTransition::scale_in(0.92)),
        exit: ExitTransition::fade_out().and(ExitTransition::scale_out(0.92)),
        ..Default::default()
    };
    let scope = Scope::new();
    let red = Color::from_rgb(255, 0, 0);
    let compose = |visible: bool| {
        let guard = ComposeGuard::begin();
        let view = scope.run(|| {
            ZStack(Modifier::new().fill_max_size()).child(AnimatedVisibility(
                visible,
                Row(Modifier::new()
                    .fill_max_width()
                    .absolute()
                    .offset_top(Dp(12.0))
                    .justify_content(JustifyContent::CENTER))
                .child(RBox(
                    Modifier::new().size(Dp(80.0), Dp(30.0)).background(red),
                )),
                config.clone(),
            ))
        });
        drop(guard);
        view
    };
    let rect_of = |view: &View| {
        let mut engine = LayoutEngine::new();
        let (scene, _, _) = engine.layout_frame(
            view,
            (400, 600),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        scene.nodes.iter().find_map(|n| match n {
            SceneNode::Rect {
                rect,
                brush: Brush::Solid(b),
                ..
            } if *b == red => Some(*rect),
            _ => None,
        })
    };

    let _ = compose(false);
    let _ = compose(true);
    clock.t += Duration::from_secs(5);
    set_clock(Box::new(clock.clone()));
    animation_driver::tick();
    let shown = compose(true);
    let rect = rect_of(&shown).expect("chip painted while visible");
    assert_eq!((rect.x, rect.y), (160.0, 12.0), "enter keeps top offset");

    let hidden = compose(false);
    let rect = rect_of(&hidden).expect("chip painted while exiting");
    assert_eq!(
        (rect.x, rect.y),
        (160.0, 12.0),
        "exit must keep the same top offset"
    );

    scope.dispose();
    set_clock(Box::new(SystemClock));
}

#[test]
fn state_elevation_follows_most_recent_interaction() {
    use repose_core::animation::{SystemClock, TestClock, set_clock};
    use repose_core::animation_driver;
    use repose_core::runtime::ComposeGuard;
    use repose_core::scope::Scope;
    use std::rc::Rc;
    use web_time::{Duration, Instant};

    let mut clock = TestClock { t: Instant::now() };
    set_clock(Box::new(clock.clone()));
    let source = Rc::new(MutableInteractionSource::new());
    let scope = Scope::new();
    let elevations = StateElevation {
        default: Dp(1.0),
        hovered: Dp(6.0),
        focused: Dp(2.0),
        pressed: Dp(3.0),
        dragged: Dp(4.0),
        disabled: Dp(0.0),
    };
    let compose = |scope: &Scope| {
        let guard = ComposeGuard::begin();
        let view = scope.run(|| {
            Column(Modifier::new().fill_max_size()).child(RBox(
                Modifier::new()
                    .size(Dp(100.0), Dp(40.0))
                    .background(Color::WHITE)
                    .state_elevation(elevations)
                    .interaction_source(&source)
                    .clickable()
                    .on_click(|| {}),
            ))
        });
        drop(guard);
        view
    };
    let shadow_elev = |scene: &Scene| {
        scene.nodes.iter().rev().find_map(|n| match n {
            SceneNode::Shadow { elevation, .. } => Some(elevation.0),
            _ => None,
        })
    };
    let mut engine = LayoutEngine::new();
    let run = |engine: &mut LayoutEngine,
               view: &View,
               interactions: &Interactions,
               focused: Option<u64>| {
        engine.layout_frame(view, (200, 100), &HashMap::new(), interactions, focused)
    };
    let mut settle = |clock: &mut TestClock| {
        clock.t += Duration::from_millis(300);
        set_clock(Box::new(clock.clone()));
        animation_driver::tick();
    };

    let view = compose(&scope);
    let (scene, hits, _) = run(&mut engine, &view, &Interactions::default(), None);
    let view_id = hits.iter().find(|h| h.rect.w == 100.0).expect("box hit").id;
    assert_eq!(shadow_elev(&scene), Some(1.0), "default elevation");

    source.emit(Interaction::Focus);
    let view = compose(&scope);
    let _ = run(&mut engine, &view, &Interactions::default(), Some(view_id));
    settle(&mut clock);
    let view = compose(&scope);
    let (scene, _, _) = run(&mut engine, &view, &Interactions::default(), Some(view_id));
    assert_eq!(shadow_elev(&scene), Some(2.0), "focused elevation");

    source.emit(Interaction::HoverEnter);
    let hovered = Interactions {
        hover: Some(view_id),
        ..Default::default()
    };
    let view = compose(&scope);
    let _ = run(&mut engine, &view, &hovered, Some(view_id));
    settle(&mut clock);
    let view = compose(&scope);
    let (scene, _, _) = run(&mut engine, &view, &hovered, Some(view_id));
    assert_eq!(
        shadow_elev(&scene),
        Some(6.0),
        "hover started after focus must win the elevation"
    );

    source.emit(Interaction::HoverLeave);
    let view = compose(&scope);
    let _ = run(&mut engine, &view, &Interactions::default(), Some(view_id));
    settle(&mut clock);
    let view = compose(&scope);
    let (scene, _, _) = run(&mut engine, &view, &Interactions::default(), Some(view_id));
    assert_eq!(
        shadow_elev(&scene),
        Some(2.0),
        "leaving hover falls back to the still-focused elevation"
    );

    scope.dispose();
    set_clock(Box::new(SystemClock));
}

#[test]
fn zstack_centers_an_auto_sized_layer() {
    use crate::ZStack;

    let root = ZStack(
        Modifier::new()
            .fill_max_size()
            .content_alignment_safe(Alignment::Center),
    )
    .child(RBox(
        Modifier::new()
            .size(Dp(100.0), Dp(60.0))
            .background(Color::WHITE),
    ));

    let mut eng = make_engine();
    let (scene, _, _) = eng.layout_frame(
        &root,
        (400, 300),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );

    let rect = scene
        .nodes
        .iter()
        .find_map(|n| match n {
            SceneNode::Rect { rect, .. } => Some(*rect),
            _ => None,
        })
        .expect("layer is painted");

    assert_eq!(
        (rect.x, rect.y),
        (150.0, 120.0),
        "auto-sized layer must be centred in both axes: {rect:?}"
    );
}

#[test]
fn zstack_without_a_box_pins_layers_to_its_origin() {
    // Out-of-flow children contribute nothing to the container's own size, so an
    // auto-sized `ZStack` resolves to 0x0. Unsafe centring would place the layer at
    // -(size / 2) relative to that box and drag a popup off its anchor.
    use crate::ZStack;

    let root = Column(Modifier::new().fill_max_size()).child(
        RBox(
            Modifier::new()
                .absolute()
                .inset(Some(Dp(200.0)), Some(Dp(150.0)), None, None),
        )
        .child(
            ZStack(Modifier::new()).child(RBox(
                Modifier::new()
                    .size(Dp(100.0), Dp(60.0))
                    .background(Color::WHITE),
            )),
        ),
    );

    let mut eng = make_engine();
    let (scene, _, _) = eng.layout_frame(
        &root,
        (400, 300),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );

    let rect = scene
        .nodes
        .iter()
        .find_map(|n| match n {
            SceneNode::Rect { rect, .. } => Some(*rect),
            _ => None,
        })
        .expect("layer is painted");

    assert_eq!(
        (rect.x, rect.y),
        (200.0, 150.0),
        "layer must stay pinned to its auto-sized container's origin: {rect:?}"
    );
}

#[test]
fn nested_absolute_overlay_resolves_against_its_containing_block() {
    // The overlay's nearest positioned ancestor is the middle box, whose own
    // origin is (30,40) via the outer box's padding. Padding moves an in-flow
    // child but is not part of a containing block's origin, so the overlay
    // lands at (30,40)+(10,20). If a plain `Box` stopped being a containing
    // block (taffy 0.15's `Static` default) it would resolve against the root
    // at (0,0) and land at (10,20) instead.
    let view = crate::Box(Modifier::new().size(Dp(400.0), Dp(300.0)).padding_values(
        repose_core::PaddingValues {
            left: Dp(30.0),
            top: Dp(40.0),
            ..Default::default()
        },
    ))
    .child(
        crate::Box(Modifier::new().size(Dp(200.0), Dp(100.0))).child(crate::Box(
            Modifier::new()
                .absolute()
                .inset(Some(Dp(10.0)), Some(Dp(20.0)), None, None)
                .size(Dp(50.0), Dp(25.0))
                .background(Color::WHITE),
        )),
    );
    let (scene, _, _) = LayoutEngine::new().layout_frame(
        &view,
        (400, 300),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let rect = scene
        .nodes
        .into_iter()
        .find_map(|node| match node {
            SceneNode::Rect { rect, .. } => Some(rect),
            SceneNode::ShapeRect { rect, .. } => Some(rect),
            _ => None,
        })
        .expect("overlay box painted");
    assert_eq!(
        (rect.x, rect.y),
        (40.0, 60.0),
        "overlay must resolve against the middle box (30,40), not the root"
    );
}

#[test]
fn pager_height_inside_scroll_area() {
    use crate::pager::{HorizontalPager, PagerConfig, PagerState};
    use crate::scroll::{ScrollArea, ScrollState};
    use std::rc::Rc;

    let face = Color::from_rgb(255, 0, 0);
    let controls_color = Color::from_rgb(0, 0, 255);
    let state = Rc::new(PagerState::new(3));
    let pager = HorizontalPager(
        "probe3",
        state,
        move |_p| RBox(Modifier::new().fill_max_size().background(face)),
        PagerConfig {
            modifier: Modifier::new()
                .fill_max_size()
                .height(Dp(200.0))
                .margin(Dp(8.0)),
            ..Default::default()
        },
    );
    let body = Column(Modifier::new().fill_max_size()).child((
        RBox(Modifier::new().height(Dp(28.0))),
        pager,
        RBox(Modifier::new().height(Dp(48.0)).background(controls_color)),
    ));
    let card = RBox(Modifier::new().fill_max_width().padding(Dp(24.0))).child(
        Column(
            Modifier::new()
                .fill_max_size()
                .align_items(AlignItems::STRETCH),
        )
        .child(body),
    );
    let section = Column(Modifier::new().fill_max_width().gap(Dp(8.0)))
        .child((RBox(Modifier::new().height(Dp(28.0))), card));
    let scroll_state = ScrollState::new();
    scroll_state.set_show_scrollbar(true);
    let root = ScrollArea(
        Modifier::new().fill_max_size().padding(Dp(24.0)),
        Rc::new(scroll_state),
        Column(
            Modifier::new()
                .fill_max_width()
                .max_width(Dp(1180.0))
                .gap(Dp(24.0)),
        )
        .child((
            RBox(Modifier::new().height(Dp(150.0))),
            section,
            RBox(Modifier::new().height(Dp(300.0))),
        )),
    );
    let (scene, _, _) = LayoutEngine::new().layout_frame(
        &root,
        (400, 400),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let find = |scene: &Scene, color: Color| {
        scene.nodes.iter().find_map(|node| match node {
            SceneNode::Rect {
                rect,
                brush: Brush::Solid(c),
                ..
            } if *c == color => Some(*rect),
            _ => None,
        })
    };
    let face_rect = find(&scene, face).expect("page face painted");
    let controls_rect = find(&scene, controls_color).expect("controls painted");
    assert!(
        (face_rect.h - 200.0).abs() < 1.0,
        "face height {} (y={})",
        face_rect.h,
        face_rect.y
    );
    assert!(
        controls_rect.y >= face_rect.y + face_rect.h - 1.0,
        "controls y {} overlaps face bottom {}",
        controls_rect.y,
        face_rect.y + face_rect.h
    );
}

#[test]
fn fill_content_inside_weighted_column_wrapper_fills_definite_cross_axis() {
    let red = Color::from_rgb(255, 0, 0);
    let root = Column(Modifier::new().fill_max_size()).child(
        Column(Modifier::new().size(Dp(400.0), Dp(300.0))).child((
            RBox(Modifier::new().weight(1.0))
                .child(RBox(Modifier::new().fill_max_size().background(red))),
            RBox(Modifier::new().height(Dp(50.0))),
        )),
    );
    let (scene, _, _) = LayoutEngine::new().layout_frame(
        &root,
        (400, 400),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let rect = scene
        .nodes
        .iter()
        .find_map(|node| match node {
            SceneNode::Rect {
                rect,
                brush: Brush::Solid(c),
                ..
            } if *c == red => Some(*rect),
            _ => None,
        })
        .expect("weighted pane not painted");
    assert!(
        (rect.w - 400.0).abs() < 1.0,
        "pane width {} should fill the 400dp column",
        rect.w
    );
    assert!(
        (rect.h - 250.0).abs() < 1.0,
        "pane height {} should be the remaining 250dp",
        rect.h
    );
}

#[test]
fn paint_boundary_sibling_hits_after_unrelated_mutation() {
    let red = Color::from_rgb(255, 0, 0);
    let blue = Color::from_rgb(0, 0, 255);
    let make = |a: &str| {
        Column(Modifier::new().fill_max_size()).child((
            RBox(
                Modifier::new()
                    .size(Dp(100.0), Dp(20.0))
                    .background(red)
                    .repaint_boundary(),
            )
            .child(Text(a.to_string())),
            RBox(
                Modifier::new()
                    .size(Dp(100.0), Dp(20.0))
                    .background(blue)
                    .repaint_boundary(),
            )
            .child(Text("B".to_string())),
        ))
    };
    let mut engine = LayoutEngine::new();
    let _ = engine.layout_frame(
        &make("A"),
        (400, 400),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    assert_eq!(engine.stats.paint_cache_hits, 0);

    let (scene, _, _) = engine.layout_frame(
        &make("A2"),
        (400, 400),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let has_text = |scene: &Scene, text: &str| {
        scene
            .nodes
            .iter()
            .any(|node| matches!(node, SceneNode::Text { text: t, .. } if t.as_ref() == text))
    };
    let has_color = |scene: &Scene, color: Color| {
        scene.nodes.iter().any(
            |node| matches!(node, SceneNode::Rect { brush: Brush::Solid(c), .. } if *c == color),
        )
    };
    assert!(has_text(&scene, "A2"), "mutated sibling must repaint");
    assert!(
        has_color(&scene, blue),
        "untouched sibling must still paint"
    );
    assert!(
        engine.stats.paint_cache_hits >= 1,
        "untouched sibling should hit boundary cache, hits={} misses={}",
        engine.stats.paint_cache_hits,
        engine.stats.paint_cache_misses
    );
}

#[test]
fn fill_content_inside_weighted_wrapper_fills_definite_cross_axis() {
    let red = Color::from_rgb(255, 0, 0);
    let blue = Color::from_rgb(0, 0, 255);
    let root = Column(Modifier::new().fill_max_size()).child(
        Row(Modifier::new().height(Dp(100.0)).fill_max_width()).child((
            RBox(Modifier::new().weight(0.5))
                .child(RBox(Modifier::new().fill_max_size().background(red))),
            RBox(Modifier::new().weight(0.5))
                .child(RBox(Modifier::new().fill_max_size().background(blue))),
        )),
    );
    let (scene, _, _) = LayoutEngine::new().layout_frame(
        &root,
        (400, 400),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let find = |color: Color| {
        scene.nodes.iter().find_map(|node| match node {
            SceneNode::Rect {
                rect,
                brush: Brush::Solid(c),
                ..
            } if *c == color => Some(*rect),
            _ => None,
        })
    };
    for (name, color) in [("red", red), ("blue", blue)] {
        let rect = find(color).unwrap_or_else(|| panic!("{name} pane not painted"));
        assert!(
            (rect.h - 100.0).abs() < 1.0,
            "{name} pane height {} should fill the 100dp row",
            rect.h
        );
        assert!(
            (rect.w - 200.0).abs() < 1.0,
            "{name} pane width {} should be half of 400",
            rect.w
        );
    }
}

#[test]
fn vertical_scroll_definite_viewport_fills_flex_body() {
    let panel = Color::from_rgb(20, 40, 60);
    let binding = ScrollAxisBinding {
        show_scrollbar: true,
        ..Default::default()
    };
    let page = RBox(Modifier::new().fill_max_size().vertical_scroll(binding)).child(
        Column(Modifier::new().fill_max_size()).child((
            RBox(Modifier::new().fill_max_width().height(Dp(50.0))),
            RBox(Modifier::new().fill_max_width().flex_grow(1.0))
                .child(RBox(Modifier::new().fill_max_size().background(panel))),
            RBox(Modifier::new().fill_max_width().height(Dp(30.0))),
        )),
    );
    let root = Column(Modifier::new().fill_max_size()).child(page);
    let (scene, _, _) = LayoutEngine::new().layout_frame(
        &root,
        (400, 300),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let rect = scene
        .nodes
        .iter()
        .find_map(|node| match node {
            SceneNode::Rect {
                rect,
                brush: Brush::Solid(c),
                ..
            } if *c == panel => Some(*rect),
            _ => None,
        })
        .expect("flex pane painted");
    assert!(
        (rect.h - 220.0).abs() < 1.0,
        "pane height {} should fill the viewport between the bars",
        rect.h
    );
    assert!((rect.y - 50.0).abs() < 1.0, "pane y {}", rect.y);
}

#[test]
fn scroll_area_xy_page_fills_viewport_width_and_centers() {
    use crate::scroll::{ScrollAreaXY, ScrollStateXY};
    use std::rc::Rc;

    let marker = Color::from_rgb(10, 200, 30);
    let state = Rc::new(ScrollStateXY::new());
    let body = Column(
        Modifier::new()
            .fill_max_width()
            .align_items(AlignItems::CENTER),
    )
    .child(RBox(
        Modifier::new()
            .width(Dp(100.0))
            .height(Dp(50.0))
            .background(marker),
    ));
    let root = ScrollAreaXY(Modifier::new().fill_max_size(), state, body);
    let (scene, _, _) = LayoutEngine::new().layout_frame(
        &root,
        (400, 300),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let rect = scene
        .nodes
        .iter()
        .find_map(|node| match node {
            SceneNode::Rect {
                rect,
                brush: Brush::Solid(c),
                ..
            } if *c == marker => Some(*rect),
            _ => None,
        })
        .expect("centered marker painted");
    assert!(
        (rect.x - 150.0).abs() < 1.0,
        "marker x {} should center in the 400 wide viewport",
        rect.x
    );
}

#[test]
fn vertical_scroll_nested_row_panes_fill_body() {
    let panel = Color::from_rgb(30, 60, 90);
    let binding = ScrollAxisBinding {
        show_scrollbar: true,
        ..Default::default()
    };
    let body = Row(Modifier::new().fill_max_size()).child((
        RBox(Modifier::new().fill_max_height().flex_grow(1.0))
            .child(RBox(Modifier::new().fill_max_size().background(panel))),
        RBox(Modifier::new().fill_max_height().flex_grow(1.0)),
    ));
    let inner = Column(Modifier::new().fill_max_size()).child((
        RBox(Modifier::new().fill_max_width().height(Dp(50.0))),
        RBox(Modifier::new().fill_max_width().flex_grow(1.0)).child(body),
        RBox(Modifier::new().fill_max_width().height(Dp(30.0))),
    ));
    let page = RBox(Modifier::new().fill_max_size().vertical_scroll(binding)).child(inner);
    let root = RBox(Modifier::new().fill_max_size()).child(page);
    let (scene, _, _) = LayoutEngine::new().layout_frame(
        &root,
        (400, 300),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let rect = scene
        .nodes
        .iter()
        .find_map(|node| match node {
            SceneNode::Rect {
                rect,
                brush: Brush::Solid(c),
                ..
            } if *c == panel => Some(*rect),
            _ => None,
        })
        .expect("pane painted");
    assert!(
        (rect.h - 220.0).abs() < 1.0,
        "pane height {} should fill the body row",
        rect.h
    );
}

#[test]
fn a_changed_click_callback_is_not_served_from_the_paint_cache() {
    use std::cell::RefCell;
    use std::rc::Rc;

    let calls = Rc::new(RefCell::new(Vec::new()));
    let make = |name: &'static str| {
        let calls = calls.clone();
        Column(Modifier::new().fill_max_size()).child(RBox(
            Modifier::new()
                .size(Dp(100.0), Dp(50.0))
                .repaint_boundary()
                .clickable()
                .on_click(move || calls.borrow_mut().push(name)),
        ))
    };
    let mut engine = LayoutEngine::new();
    let _ = engine.layout_frame(
        &make("first"),
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let (_, hits, _) = engine.layout_frame(
        &make("second"),
        (200, 200),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let click = hits
        .iter()
        .find_map(|hit| hit.on_click.clone())
        .expect("the clickable hit");
    click();
    assert_eq!(
        *calls.borrow(),
        vec!["second"],
        "the fresh callback runs, not a cached one"
    );
}

#[test]
fn a_text_scale_change_remeasures_text() {
    let mut engine = LayoutEngine::new();
    let width = |engine: &mut LayoutEngine| {
        let root = Column(Modifier::new()).child(Text("hello world").size(Sp(16.0)));
        let (scene, _, _) = engine.layout_frame(
            &root,
            (300, 200),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        scene
            .nodes
            .iter()
            .find_map(|node| match node {
                SceneNode::Text { rect, .. } => Some(rect.w),
                _ => None,
            })
            .expect("text painted")
    };
    let base = width(&mut engine);
    let scaled =
        repose_core::locals::with_text_scale(repose_core::TextScale(2.0), || width(&mut engine));
    assert!(
        (scaled - base * 2.0).abs() < base * 0.1,
        "text is remeasured after the scale change: {base} -> {scaled}"
    );
}

#[test]
fn sibling_subcompose_slots_with_the_same_id_keep_distinct_view_ids() {
    let column = |label: &'static str| {
        crate::subcompose_with_key_slots(0u8, Modifier::new().size(Dp(50.0), Dp(50.0)), move |_| {
            vec![(
                7u64,
                RBox(
                    Modifier::new()
                        .size(Dp(20.0), Dp(20.0))
                        .clickable()
                        .on_click(|| {}),
                )
                .child(Text(label)),
            )]
        })
    };
    let root = Row(Modifier::new()).child((column("a"), column("b")));
    let (_, hits, _) = LayoutEngine::new().layout_frame(
        &root,
        (200, 100),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let clickable: Vec<u64> = hits
        .iter()
        .filter(|hit| hit.on_click.is_some())
        .map(|hit| hit.id)
        .collect();
    assert_eq!(clickable.len(), 2, "both slots are interactive");
    assert_ne!(
        clickable[0], clickable[1],
        "slot ids are namespaced by their parent"
    );
}

#[test]
fn consumed_window_insets_reduce_descendant_inset_padding() {
    use repose_core::locals::{WindowInsets, consume_window_insets, with_window_insets};

    let view = with_window_insets(
        WindowInsets {
            top: 24.0,
            bottom: 30.0,
            ..Default::default()
        },
        || {
            consume_window_insets(
                WindowInsets {
                    top: 10.0,
                    ..Default::default()
                },
                || {
                    Column(Modifier::new().system_bars_padding()).child(RBox(
                        Modifier::new()
                            .size(Dp(20.0), Dp(20.0))
                            .background(Color::BLACK),
                    ))
                },
            )
        },
    );
    let (scene, _, _) = LayoutEngine::new().layout_frame(
        &view,
        (100, 100),
        &HashMap::new(),
        &Interactions::default(),
        None,
    );
    let inner = scene
        .nodes
        .iter()
        .find_map(|node| match node {
            SceneNode::Rect {
                rect,
                brush: Brush::Solid(color),
                ..
            } if *color == Color::BLACK => Some(*rect),
            _ => None,
        })
        .expect("inner child rect");
    assert_eq!((inner.x, inner.y), (0.0, 14.0));
    assert_eq!((inner.w, inner.h), (20.0, 20.0));
}

#[test]
fn visibility_clips_on_the_parent_axis_through_interruption() {
    use crate::anim_ext::{
        AnimatedVisibility, AnimatedVisibilityConfig, EnterTransition, ExitTransition,
    };
    use repose_core::animation::{Easing, ManualClock, SystemClock, set_clock};
    use repose_core::runtime::ComposeGuard;
    use repose_core::scope::Scope;
    use web_time::{Duration, Instant};

    let clock = ManualClock::new(Instant::now());
    set_clock(Box::new(clock.clone()));
    for (parent, explicit, expected) in [
        (ViewKind::Column, false, (80.0, 16.0)),
        (ViewKind::Row, false, (40.0, 32.0)),
        (ViewKind::Box, false, (40.0, 16.0)),
        (ViewKind::Column, true, (40.0, 16.0)),
    ] {
        let scope = Scope::new();
        let blue = Color::from_rgb(0, 0, 255);
        let mut config = AnimatedVisibilityConfig {
            key: format!("axis:{parent:?}:{explicit}"),
            spec: AnimationSpec::tween(Duration::from_millis(200), Easing::Linear),
            ..Default::default()
        };
        if explicit {
            config.enter = EnterTransition::expand_in();
            config.exit = ExitTransition::shrink_out();
        }
        let mut engine = LayoutEngine::new();
        let mut frame = |visible, advance| {
            clock.advance(Duration::from_millis(advance));
            animation_driver::tick();
            let _guard = ComposeGuard::begin();
            let view = scope.run(|| {
                View::new(0, parent.clone())
                    .modifier(Modifier::new().fill_max_size())
                    .child(AnimatedVisibility(
                        visible,
                        RBox(Modifier::new().size(Dp(80.0), Dp(32.0)).background(blue)),
                        config.clone(),
                    ))
            });
            let (scene, _, _) = engine.layout_frame(
                &view,
                (400, 200),
                &HashMap::new(),
                &Interactions::default(),
                None,
            );
            let mut clip = None;
            let mut offset = Vec2::ZERO;
            for node in scene.nodes {
                match node {
                    SceneNode::PushClip { rect, .. } => clip = Some(rect),
                    SceneNode::PushTransform { transform } => {
                        offset.x += transform.translate_x;
                        offset.y += transform.translate_y;
                    }
                    SceneNode::Rect {
                        rect,
                        brush: Brush::Solid(Color(0, 0, 255, _)),
                        ..
                    } => {
                        return clip.map(|clip| (clip, rect, offset));
                    }
                    _ => {}
                }
            }
            None
        };
        frame(false, 0);
        frame(true, 0);
        let (clip, rect, offset) = frame(true, 100).expect("half-open");
        assert_eq!((clip.w, clip.h), expected, "{parent:?} explicit={explicit}");
        assert_eq!((rect.w, rect.h), (80.0, 32.0));
        assert_eq!(rect.x + offset.x + rect.w, clip.x + clip.w);
        assert_eq!(rect.y + offset.y + rect.h, clip.y + clip.h);
        assert_eq!(frame(false, 0).unwrap().0, clip);
        let closing = frame(false, 50).unwrap().0;
        assert!(closing.w * closing.h < clip.w * clip.h);
        assert_eq!(frame(true, 0).unwrap().0, closing);
        let reopened = frame(true, 50).unwrap().0;
        assert!(reopened.w * reopened.h > closing.w * closing.h);
        scope.dispose();
    }
    set_clock(Box::new(SystemClock));
}

#[test]
fn visibility_preserves_tab_widths_on_first_exit_and_reversal() {
    use crate::anim_ext::{
        AnimatedVisibility, AnimatedVisibilityConfig, EnterTransition, ExitTransition,
    };
    use repose_core::animation::{Easing, ManualClock, SystemClock, set_clock};
    use repose_core::runtime::ComposeGuard;
    use repose_core::scope::Scope;
    use web_time::{Duration, Instant};

    let clock = ManualClock::new(Instant::now());
    set_clock(Box::new(clock.clone()));
    let blue = Color::from_rgb(0, 0, 255);
    for centered in [false, true] {
        let scope = Scope::new();
        let fraction = 1.0;
        let mut config = AnimatedVisibilityConfig {
            key: format!("tabs:{centered}:{fraction}"),
            spec: AnimationSpec::tween(Duration::from_millis(100), Easing::Linear),
            ..Default::default()
        };
        if centered {
            config.enter = EnterTransition::fade_in()
                + EnterTransition::ExpandVertically {
                    clip: true,
                    expand_from: 0.5,
                    spec: None,
                };
            config.exit = ExitTransition::fade_out()
                + ExitTransition::ShrinkVertically {
                    clip: true,
                    shrink_towards: 0.5,
                    spec: None,
                };
        }
        let mut engine = LayoutEngine::new();
        let mut frame = |visible, advance, width| {
            clock.advance(Duration::from_millis(advance));
            animation_driver::tick();
            let _guard = ComposeGuard::begin();
            let view = scope.run(|| {
                let tabs = Row(Modifier::new()
                    .fill_max_width_frac(fraction)
                    .height(Dp(72.0)))
                .child(std::array::from_fn::<_, 3, _>(|_| {
                    Column(
                        Modifier::new()
                            .weight(1.0)
                            .fill_max_height()
                            .background(blue),
                    )
                    .child(RBox(Modifier::new().size(Dp(48.0), Dp(24.0))))
                }));
                Column(Modifier::new().fill_max_size()).child((
                    AnimatedVisibility(visible, tabs, config.clone()),
                    RBox(
                        Modifier::new()
                            .fill_max_width()
                            .height(Dp(12.0))
                            .background(Color::BLACK),
                    ),
                ))
            });
            let (scene, _, _) = engine.layout_frame(
                &view,
                (width, 200),
                &HashMap::new(),
                &Interactions::default(),
                None,
            );
            let mut cells = Vec::new();
            let mut body_y = None;
            for node in scene.nodes {
                match node {
                    SceneNode::PushTransform { transform } => {
                        assert_eq!(transform.translate_x, 0.0)
                    }
                    SceneNode::Rect {
                        rect,
                        brush: Brush::Solid(Color(0, 0, 255, _)),
                        ..
                    } => cells.push((rect.x, rect.w)),
                    SceneNode::Rect {
                        rect,
                        brush: Brush::Solid(Color::BLACK),
                        ..
                    } => body_y = Some(rect.y),
                    _ => {}
                }
            }
            let w = width as f32 * fraction / 3.0;
            assert_eq!(
                cells,
                [(0.0, w), (w, w), (2.0 * w, w)],
                "centered={centered} fraction={fraction} visible={visible} advance={advance} width={width}"
            );
            body_y.unwrap()
        };
        assert_eq!(frame(true, 0, 420), 72.0);
        assert_eq!(frame(false, 0, 420), 72.0);
        assert_eq!(frame(false, 50, 420), 36.0);
        assert_eq!(frame(true, 0, 420), 36.0);
        assert_eq!(frame(true, 50, 360), 54.0);
        assert_eq!(frame(true, 50, 360), 72.0);
        scope.dispose();
    }
    set_clock(Box::new(SystemClock));
}

#[test]
fn animated_visibility_keeps_child_align_self() {
    use crate::anim_ext::{AnimatedVisibility, AnimatedVisibilityConfig, EnterTransition};
    use repose_core::animation::{SystemClock, TestClock, set_clock};
    use repose_core::animation_driver;
    use repose_core::runtime::ComposeGuard;
    use repose_core::scope::Scope;
    use web_time::{Duration, Instant};

    let mut clock = TestClock { t: Instant::now() };
    set_clock(Box::new(clock.clone()));
    let blue = Color::from_rgb(0, 0, 255);
    let config = AnimatedVisibilityConfig {
        key: "align-self".into(),
        enter: EnterTransition::fade_in(),
        ..Default::default()
    };
    let scope = Scope::new();
    let compose = |visible: bool| {
        let guard = ComposeGuard::begin();
        let view = scope.run(|| {
            Column(Modifier::new().fill_max_width()).child(AnimatedVisibility(
                visible,
                RBox(
                    Modifier::new()
                        .size(Dp(80.0), Dp(32.0))
                        .align_self(AlignSelf::END)
                        .background(blue),
                ),
                config.clone(),
            ))
        });
        drop(guard);
        view
    };
    let x_of = |view: &View| {
        let mut engine = LayoutEngine::new();
        let (scene, _, _) = engine.layout_frame(
            view,
            (400, 200),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        scene.nodes.iter().find_map(|n| match n {
            SceneNode::Rect {
                rect,
                brush: Brush::Solid(b),
                ..
            } if *b == blue => Some(rect.x),
            _ => None,
        })
    };

    let _ = compose(false);
    let _ = compose(true);
    clock.t += Duration::from_secs(5);
    set_clock(Box::new(clock.clone()));
    animation_driver::tick();
    let shown = compose(true);
    assert_eq!(
        x_of(&shown),
        Some(320.0),
        "an AnimatedVisibility child keeps its end alignment"
    );

    scope.dispose();
    set_clock(Box::new(SystemClock));
}

fn scoped_box(key: &str, children: Vec<View>) -> View {
    let mut view = RBox(Modifier::new()).with_children(children);
    view.scope_key = Some(key.to_string());
    view
}

fn keyed_text(key: u64, text: &str) -> View {
    Text(text).modifier(Modifier::new().key(key))
}

#[test]
fn incremental_scope_maps_match_full_rebuild_golden() {
    let scroll =
        || Modifier::new().vertical_scroll(repose_core::scroll::ScrollAxisBinding::default());

    let frames: Vec<(View, (u32, u32))> = vec![
        (
            Column(Modifier::new()).with_children(vec![
                scoped_box(
                    "outer",
                    vec![
                        keyed_text(1, "alpha"),
                        scoped_box("inner", vec![keyed_text(2, "beta")]),
                        keyed_text(3, "gamma"),
                    ],
                ),
                scoped_box("dup", vec![Text("first")]),
                scoped_box("dup", vec![Text("second")]),
                RBox(scroll()).with_children(vec![Text("scrollable")]),
            ]),
            (200, 200),
        ),
        (
            Column(Modifier::new()).with_children(vec![
                scoped_box(
                    "outer",
                    vec![
                        keyed_text(1, "alpha longer text that wraps across lines"),
                        scoped_box("inner", vec![keyed_text(2, "beta")]),
                        keyed_text(3, "gamma"),
                    ],
                ),
                scoped_box("dup", vec![Text("first")]),
                scoped_box("dup", vec![Text("second")]),
                RBox(scroll()).with_children(vec![Text("scrollable")]),
            ]),
            (200, 200),
        ),
        (
            Column(Modifier::new()).with_children(vec![
                scoped_box(
                    "outer",
                    vec![
                        keyed_text(3, "gamma"),
                        keyed_text(1, "alpha"),
                        scoped_box("inner", vec![keyed_text(2, "beta")]),
                    ],
                ),
                scoped_box("dup", vec![Text("first")]),
                scoped_box("dup", vec![Text("second")]),
                RBox(scroll()).with_children(vec![Text("scrollable")]),
            ]),
            (200, 200),
        ),
        (
            Column(Modifier::new()).with_children(vec![
                scoped_box(
                    "outer",
                    vec![keyed_text(3, "gamma"), keyed_text(1, "alpha")],
                ),
                scoped_box("dup", vec![Text("first")]),
                scoped_box("dup", vec![Text("second")]),
                RBox(scroll()).with_children(vec![Text("scrollable")]),
            ]),
            (200, 200),
        ),
        (
            Column(Modifier::new()).with_children(vec![
                scoped_box(
                    "outer",
                    vec![
                        keyed_text(1, "alpha"),
                        scoped_box(
                            "inner2",
                            vec![
                                keyed_text(2, "beta"),
                                scoped_box("deep", vec![Text("deep text")]),
                            ],
                        ),
                        keyed_text(3, "gamma"),
                    ],
                ),
                scoped_box("dup", vec![Text("first")]),
                scoped_box("dup", vec![Text("second")]),
                RBox(scroll()).with_children(vec![Text("scrollable")]),
            ]),
            (200, 200),
        ),
        (
            Column(Modifier::new()).with_children(vec![
                scoped_box(
                    "outer",
                    vec![
                        keyed_text(1, "alpha"),
                        scoped_box(
                            "inner3",
                            vec![
                                keyed_text(2, "beta"),
                                scoped_box("deep", vec![Text("deep text")]),
                            ],
                        ),
                        keyed_text(3, "gamma"),
                    ],
                ),
                scoped_box("dup", vec![Text("first")]),
                scoped_box("dup", vec![Text("second")]),
                RBox(scroll()).with_children(vec![Text("scrollable")]),
            ]),
            (200, 200),
        ),
        (
            Column(Modifier::new()).with_children(vec![
                RBox(Modifier::new())
                    .with_children(vec![keyed_text(1, "alpha"), keyed_text(3, "gamma")]),
                scoped_box("dup", vec![Text("first")]),
                RBox(scroll()).with_children(vec![Text("scrollable")]),
            ]),
            (200, 200),
        ),
        (
            Column(Modifier::new()).with_children(vec![
                RBox(scroll()).with_children(vec![keyed_text(1, "alpha"), keyed_text(3, "gamma")]),
                scoped_box("dup", vec![Text("first")]),
                RBox(Modifier::new()).with_children(vec![Text("scrollable")]),
            ]),
            (200, 200),
        ),
        (
            Column(Modifier::new()).with_children(vec![
                scoped_box(
                    "dup",
                    vec![Text("first"), scoped_box("nested_dup", vec![Text("third")])],
                ),
                scoped_box("dup", vec![Text("second")]),
                RBox(scroll()).with_children(vec![Text("scrollable")]),
            ]),
            (300, 240),
        ),
    ];

    let mut incremental = LayoutEngine::new();
    let mut golden = LayoutEngine::new();
    for (step, (root, size)) in frames.iter().enumerate() {
        let (scene, _, _) =
            incremental.layout_frame(root, *size, &HashMap::new(), &Interactions::default(), None);
        let (golden_scene, _, _) =
            golden.layout_frame(root, *size, &HashMap::new(), &Interactions::default(), None);
        golden.build_scope_maps();

        assert_eq!(
            incremental.scope_root_map, golden.scope_root_map,
            "scope_root_map mismatch at frame {step}"
        );
        assert_eq!(
            incremental.node_to_scope, golden.node_to_scope,
            "node_to_scope mismatch at frame {step}"
        );
        let mut inc_roots: Vec<_> = incremental
            .scope_root_ids
            .iter()
            .map(|(key, ids)| {
                let mut ids = ids.clone();
                ids.sort();
                (key.clone(), ids)
            })
            .collect();
        let mut golden_roots: Vec<_> = golden
            .scope_root_ids
            .iter()
            .map(|(key, ids)| {
                let mut ids = ids.clone();
                ids.sort();
                (key.clone(), ids)
            })
            .collect();
        inc_roots.sort();
        golden_roots.sort();
        assert_eq!(
            inc_roots, golden_roots,
            "scope_root_ids mismatch at frame {step}"
        );
        let mut inc_scroll = incremental.scroll_node_ids.clone();
        let mut golden_scroll = golden.scroll_node_ids.clone();
        inc_scroll.sort();
        golden_scroll.sort();
        assert_eq!(
            inc_scroll, golden_scroll,
            "scroll_node_ids set mismatch at frame {step}"
        );
        for pair in incremental.scroll_node_ids.windows(2) {
            let a = incremental.tree.get(pair[0]).unwrap().depth;
            let b = incremental.tree.get(pair[1]).unwrap().depth;
            assert!(a <= b, "scroll_node_ids not ancestor-first at frame {step}");
        }
        assert_eq!(
            format!("{:?}", scene.nodes),
            format!("{:?}", golden_scene.nodes),
            "scene mismatch at frame {step}"
        );
    }
}

#[ignore]
#[test]
fn animation_stress_profile() {
    use crate::anim::animate_f32;
    use repose_core::animation::{AnimationSpec, Easing};
    use web_time::Duration;

    let tail = |v: &[f32]| -> f32 {
        let mut s = v[v.len() / 2..].to_vec();
        s.sort_by(|a, b| a.total_cmp(b));
        s[s.len() * 95 / 100]
    };
    let mut report = String::new();
    for count in [100usize, 300, 1000] {
        let mut engine = LayoutEngine::new();
        let mut build_ms = Vec::new();
        let mut tick_ms = Vec::new();
        let mut total_ms = Vec::new();
        let mut reconcile_ms = Vec::new();
        let mut sync_ms = Vec::new();
        let mut measure_ms = Vec::new();
        let mut paint_ms = Vec::new();
        let mut tree_update_ms = Vec::new();
        let mut invalidation_ms = Vec::new();
        let mut tick_flush_ms = Vec::new();
        let mut tick_prune_ms = Vec::new();
        let mut tick_callbacks_ms = Vec::new();
        let mut tick_cleanup_ms = Vec::new();

        for frame in 0..30 {
            let _ = repose_core::animation_driver::take_tick_profile();
            let target = if frame % 2 == 0 { 1.0 } else { 0.3 };
            let t = web_time::Instant::now();
            let root = Column(Modifier::new().fill_max_size()).with_children(
                (0..count)
                    .map(|i| {
                        let a = animate_f32(
                            format!("stress:{count}:alpha:{i}"),
                            target,
                            AnimationSpec::tween(Duration::from_millis(400), Easing::EaseInOut),
                        );
                        RBox(Modifier::new().size(Dp(40.0), Dp(40.0)).alpha(a))
                    })
                    .collect(),
            );
            build_ms.push((web_time::Instant::now() - t).as_secs_f32() * 1000.0);
            let t = web_time::Instant::now();
            repose_core::animation_driver::tick();
            tick_ms.push((web_time::Instant::now() - t).as_secs_f32() * 1000.0);
            let tp = repose_core::animation_driver::take_tick_profile();
            tick_flush_ms.push(tp[0]);
            tick_prune_ms.push(tp[1]);
            tick_callbacks_ms.push(tp[2]);
            tick_cleanup_ms.push(tp[3]);
            let t = web_time::Instant::now();
            let _ = engine.layout_frame(
                &root,
                (1280, 800),
                &HashMap::new(),
                &Interactions::default(),
                None,
            );
            total_ms.push((web_time::Instant::now() - t).as_secs_f32() * 1000.0);
            reconcile_ms.push(engine.stats.reconcile_time_ms);
            sync_ms.push(engine.stats.taffy_sync_time_ms);
            measure_ms.push(engine.stats.measure_time_ms);
            paint_ms.push(engine.stats.paint_time_ms);
            tree_update_ms.push(engine.stats.tree_update_time_ms);
            invalidation_ms.push(engine.stats.invalidation_time_ms);
        }
        report.push_str(&format!(
            "\n  n={count}: build_view={:.3} animation_tick={:.3} layout_frame={:.3} reconcile={:.3} (tree_update={:.3} invalidation={:.3}) taffy_sync={:.3} measure={:.3} paint={:.3} | tick(flush={:.3} prune={:.3} callbacks={:.3} cleanup={:.3})",
            tail(&build_ms),
            tail(&tick_ms),
            tail(&total_ms),
            tail(&reconcile_ms),
            tail(&tree_update_ms),
            tail(&invalidation_ms),
            tail(&sync_ms),
            tail(&measure_ms),
            tail(&paint_ms),
            tail(&tick_flush_ms),
            tail(&tick_prune_ms),
            tail(&tick_callbacks_ms),
            tail(&tick_cleanup_ms),
        ));
    }
    panic!("PROFILE p95 ms of frames 15..30:{report}");
}

#[test]
fn node_text_cache_matches_flat_map_golden() {
    use rustc_hash::{FxHashMap, FxHashSet};

    fn make_layout(bits: u32) -> TextLayout {
        TextLayout {
            lines: vec![format!("line-{bits}")],
            truncated: false,
            suffix_width: 0.0,
            line_ranges: vec![(0, 7)],
            wrap_w_px: f32::from_bits(bits),
            style: TextMeasureStyle {
                size_px: 12.0,
                font_family: None,
                font_weight: FontWeight::NORMAL,
                font_style: FontStyle::Normal,
                letter_spacing_px: 0.0,
                regular_line_h: 16.0,
                soft_wrap: true,
                max_lines: None,
                overflow: TextOverflow::Visible,
                font_variation_settings: None,
                annotations: None,
                inline_content: None,
            },
            line_h_px: 16.0,
            line_widths: vec![40.0],
            line_heights: vec![],
        }
    }

    fn signature(
        tl: Option<&TextLayout>,
    ) -> Option<(
        Vec<String>,
        bool,
        f32,
        Vec<(usize, usize)>,
        f32,
        f32,
        Vec<f32>,
    )> {
        tl.map(|t| {
            (
                t.lines.clone(),
                t.truncated,
                t.wrap_w_px,
                t.line_ranges.clone(),
                t.style.size_px,
                t.line_h_px,
                t.line_widths.clone(),
            )
        })
    }

    struct FlatTextCache {
        entries: FxHashMap<(repose_tree::NodeId, u32), TextLayout>,
        order: Vec<(repose_tree::NodeId, u32)>,
    }

    impl FlatTextCache {
        fn insert(&mut self, id: repose_tree::NodeId, bits: u32, layout: TextLayout) {
            while self
                .entries
                .keys()
                .filter(|(n, b)| *n == id && *b != bits)
                .count()
                >= 4
            {
                let stale =
                    self.order.iter().copied().find(|(n, b)| {
                        *n == id && *b != bits && self.entries.contains_key(&(*n, *b))
                    });
                match stale {
                    Some(key) => {
                        self.entries.remove(&key);
                    }
                    None => break,
                }
            }
            if !self.entries.contains_key(&(id, bits)) {
                self.order.push((id, bits));
            }
            self.entries.insert((id, bits), layout);
        }

        fn remove(&mut self, id: repose_tree::NodeId) {
            self.entries.retain(|(n, _), _| *n != id);
            self.order.retain(|(n, _)| *n != id);
        }
    }

    let mut id_tree = repose_tree::ViewTree::new();
    id_tree.update(&Column(Modifier::new()).with_children(vec![
        Text("a"),
        Text("b"),
        Text("c"),
        Text("d"),
    ]));
    let ids: Vec<_> = id_tree.iter_with_ids().map(|(id, _)| id).collect();
    let widths: Vec<u32> = [40.0_f32, 80.0, 120.0, 160.0, 200.0, 240.0]
        .into_iter()
        .map(f32::to_bits)
        .collect();

    let mut cache = NodeTextCache::default();
    let mut flat = FlatTextCache {
        entries: FxHashMap::default(),
        order: Vec::new(),
    };

    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        seed >> 32
    };

    for step in 0..240 {
        let id = ids[(next() as usize) % ids.len()];
        let bits = widths[(next() as usize) % widths.len()];
        match next() % 8 {
            0..=4 => {
                let layout = make_layout(bits);
                cache.insert(id, bits, layout.clone());
                flat.insert(id, bits, layout);
            }
            5 => {
                cache.remove(id);
                flat.remove(id);
            }
            6 => {
                let mut dirty = FxHashSet::default();
                dirty.insert(id);
                dirty.insert(ids[(next() as usize) % ids.len()]);
                cache.retain_dirty(&dirty);
                for &d in &dirty {
                    flat.remove(d);
                }
            }
            _ => {
                cache.clear();
                flat.entries.clear();
                flat.order.clear();
            }
        }
        assert_eq!(
            cache.len(),
            flat.entries.len(),
            "entry count at step {step}"
        );
        for &nid in &ids {
            for &b in &widths {
                assert_eq!(
                    signature(cache.get(nid, b)),
                    signature(flat.entries.get(&(nid, b))),
                    "lookup mismatch at step {step} for ({nid:?}, {b})"
                );
            }
        }
    }
}
