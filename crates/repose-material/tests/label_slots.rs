use std::rc::Rc;

use repose_core::*;
use repose_material::material3::{
    NavItem, NavRailItem, NavigationBar, NavigationBarConfig, NavigationRail, NavigationRailConfig,
};
use repose_ui::{Box, Column, Text, TextStyle, ViewExt};
use repose_ui_test::UiTest;

fn texts(ui: &UiTest) -> Vec<String> {
    ui.frame()
        .scene
        .nodes
        .iter()
        .filter_map(|node| match node {
            SceneNode::Text { text, .. } => Some(text.to_string()),
            _ => None,
        })
        .collect()
}

#[test]
fn navigation_items_render_their_label_views() {
    let marker = Color::from_rgb(0, 200, 0);
    let ui = UiTest::new((400, 200), move || {
        Column(Modifier::new()).child((
            NavigationBar(
                0,
                vec![NavItem {
                    icon: Box(Modifier::new()),
                    label: "plain-bar".into(),
                    label_view: Some(Text("rich-bar").color(marker)),
                    on_click: Rc::new(|| {}),
                    enabled: true,
                    interaction_source: None,
                    always_show_label: true,
                }],
                NavigationBarConfig::default(),
            ),
            NavigationRail(
                0,
                vec![NavRailItem {
                    icon: Box(Modifier::new()),
                    label: Some("plain-rail".into()),
                    label_view: Some(Text("rich-rail").color(marker)),
                    always_show_label: true,
                    disabled_icon_color: None,
                    disabled_label_color: None,
                    on_click: Rc::new(|| {}),
                    badge: None,
                    enabled: true,
                    interaction_source: None,
                }],
                None,
                None,
                NavigationRailConfig::default(),
            ),
        ))
    });
    ui.advance_frames(3);
    let texts = texts(&ui);
    assert!(texts.iter().any(|text| text == "rich-bar"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "rich-rail"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "plain-bar"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "plain-rail"), "{texts:?}");
}
