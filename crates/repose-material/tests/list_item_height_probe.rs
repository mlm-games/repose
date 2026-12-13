use repose_core::locals::{Density, with_density};
use repose_core::*;
use repose_material::material3::{ListItem, ListItemConfig};
use repose_ui::layout::LayoutEngine;
use repose_ui::scroll::{ScrollArea, ScrollState};
use repose_ui::{Box as RBox, Column, Interactions, ViewExt};
use std::collections::HashMap;
use std::rc::Rc;

#[test]
fn list_item_keeps_min_height_after_view_modifier_alpha() {
    with_density(Density { scale: 2.75 }, || {
        let mk = |title: &str, sub: Option<String>, modify: bool| {
            let item = ListItem(
                title.to_string(),
                sub,
                None,
                Some(RBox(Modifier::new().size(Dp(24.0), Dp(24.0)))),
                None,
                Some(Rc::new(|| {})),
                None,
                ListItemConfig {
                    supporting_font_size: Some(Sp(12.0)),
                    supporting_line_height: Some(Sp(16.0)),
                    ..Default::default()
                },
            );
            if modify {
                item.modifier(Modifier::new().alpha(1.0))
            } else {
                item
            }
        };
        for modify in [false, true] {
            let body = Column(Modifier::new().fill_max_width()).child((
                mk(
                    "Verify User",
                    Some("Start verification".to_string()),
                    modify,
                ),
                mk(
                    "Share profile",
                    Some("https://matrix.to/#/@x:m".to_string()),
                    modify,
                ),
                mk("Ignore user", Some("Hide messages".to_string()), modify),
            ));
            let root = ScrollArea(
                Modifier::new().fill_max_width(),
                Rc::new(ScrollState::new()),
                body,
            );
            let mut engine = LayoutEngine::new();
            let (scene, _, _) = engine.layout_frame(
                &root,
                (1080, 2400),
                &HashMap::new(),
                &Interactions::default(),
                None,
            );
            let texts: Vec<(String, f32, f32)> = scene
                .nodes
                .iter()
                .filter_map(|node| match node {
                    SceneNode::Text { rect, text, .. } => Some((text.to_string(), rect.x, rect.y)),
                    _ => None,
                })
                .collect();
            let y = |needle: &str| {
                texts
                    .iter()
                    .find(|(t, _, _)| t.contains(needle))
                    .map(|(_, _, y)| *y)
                    .expect(needle)
            };
            let x = texts
                .iter()
                .find(|(t, _, _)| t.contains("Verify User"))
                .map(|(_, x, _)| *x)
                .expect("verify x");
            assert!(
                y("Share profile") - y("Verify User") > 150.0,
                "modify={modify} two-line pitch should be ~198px, texts={texts:?}"
            );
            assert!(
                y("Ignore user") - y("Share profile") > 150.0,
                "modify={modify} two-line pitch should be ~198px, texts={texts:?}"
            );
            assert!(
                x > 100.0,
                "modify={modify} headline should clear leading icon+padding, x={x}"
            );
        }
    });
}
