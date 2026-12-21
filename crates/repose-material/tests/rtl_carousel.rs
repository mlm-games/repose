use repose_core::*;
use repose_material::material3::*;
use repose_ui::{Box, LazyRowState};
use repose_ui_test::UiTest;
use std::rc::Rc;

fn item(i: u8, _: usize) -> View {
    Box(Modifier::new()
        .fill_max_size()
        .background(Color::from_rgb(40 + i * 20, 90, 150)))
}

fn first_x(ui: &UiTest) -> f32 {
    ui.frame()
        .scene
        .nodes
        .iter()
        .find_map(|node| match node {
            SceneNode::Rect {
                rect,
                brush: Brush::Solid(c),
                ..
            } if c.0 == 40 => Some(rect.x),
            _ => None,
        })
        .unwrap()
}

#[test]
fn horizontal_carousels_follow_the_finger_and_snap_in_both_directions() {
    for direction in [TextDirection::Ltr, TextDirection::Rtl] {
        locals::with_text_direction(direction, || {
            for multi in [true, false] {
                let row = Rc::new(LazyRowState::new());
                let scroll = Rc::new(HorizontalScrollState::new());
                let state = scroll.clone();
                let list = row.clone();
                let ui = UiTest::new((360, 160), move || {
                    let modifier = Modifier::new().fill_max_size();
                    if multi {
                        HorizontalMultiBrowseCarousel(
                            (0..10).collect(),
                            state.clone(),
                            item,
                            MultiBrowseCarouselConfig {
                                modifier,
                                item_shape_radius: Dp(16.0),
                                ..Default::default()
                            },
                        )
                    } else {
                        Carousel(
                            (0..10).collect(),
                            160.0,
                            24.0,
                            list.clone(),
                            item,
                            CarouselConfig { modifier },
                        )
                    }
                });
                ui.advance_frames(3);
                let rtl = direction == TextDirection::Rtl;
                let width = if multi { 174.0 } else { 160.0 };
                let pad = if multi { 0.0 } else { 24.0 };
                assert_eq!(
                    first_x(&ui),
                    if rtl { 360.0 - pad - width } else { pad },
                    "{direction:?} multi={multi}"
                );
                let offset = || if multi { scroll.get() } else { row.offset() };
                let a = Vec2 { x: 180.0, y: 80.0 };
                let b = Vec2 {
                    x: if rtl { 240.0 } else { 120.0 },
                    y: 80.0,
                };
                ui.swipe_at(a, b);
                ui.advance_frames(80);
                assert!(
                    (offset() - width).abs() < 1.0,
                    "{direction:?} multi={multi} offset={}",
                    offset()
                );
                ui.swipe_at(b, a);
                ui.advance_frames(80);
                assert!(
                    offset() < 1.0,
                    "{direction:?} multi={multi} offset={}",
                    offset()
                );
            }
        })
    }
}
