use std::rc::Rc;

use repose_core::prelude::*;
use repose_material::material3::{
    SearchBarColors, SearchBarDefaults, SearchBarState, TopSearchBar, WindowInsets,
};
use repose_ui::{Box, Text, ViewExt};
use repose_ui_test::UiTest;

#[test]
fn the_top_search_bar_hosts_its_input_field() {
    let state = Rc::new(SearchBarState::new());
    let ui = UiTest::new((400, 200), move || {
        TopSearchBar(
            state.clone(),
            Box(Modifier::new()).child(Text("query")),
            Modifier::new().fill_max_width(),
            SearchBarDefaults::SHAPE_RADIUS,
            SearchBarColors::default(),
            SearchBarDefaults::TONAL_ELEVATION,
            SearchBarDefaults::SHADOW_ELEVATION,
            WindowInsets::default(),
            None,
        )
    });
    ui.advance_frames(2);
    let texts: Vec<String> = ui
        .frame()
        .scene
        .nodes
        .iter()
        .filter_map(|node| match node {
            SceneNode::Text { text, .. } => Some(text.to_string()),
            _ => None,
        })
        .collect();
    assert!(texts.iter().any(|text| text == "query"), "{texts:?}");
}
