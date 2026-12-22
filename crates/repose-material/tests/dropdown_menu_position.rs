use std::rc::Rc;

use repose_core::prelude::*;
use repose_material::material3::{
    Button, ButtonConfig, DropdownMenu, DropdownMenuConfig, DropdownMenuEntry, DropdownMenuItem,
    MenuState,
};
use repose_ui::overlay::{OverlayHandle, with_ambient_overlay};
use repose_ui::scroll::{ScrollArea, remember_scroll_state};
use repose_ui::{Box, Column, Text, TextStyle, ViewExt};
use repose_ui_test::UiTest;

fn page(state: Rc<MenuState>) -> View {
    let scroll = remember_scroll_state("page");
    ScrollArea(
        Modifier::new().fill_max_size().padding(Dp(24.0)),
        scroll,
        Column(Modifier::new().fill_max_width().gap(Dp(16.0))).child((
            Box(Modifier::new().height(Dp(120.0)).fill_max_width())
                .child(Text("spacer").size(Sp(14.0))),
            DropdownMenu(
                state.clone(),
                Modifier::new().fill_max_width(),
                Button(
                    Modifier::new(),
                    {
                        let s = state.clone();
                        move || s.open()
                    },
                    ButtonConfig::default(),
                    || Text("Choose"),
                ),
                vec![DropdownMenuEntry::Item(DropdownMenuItem::new(
                    "Item 1",
                    || {},
                ))],
                DropdownMenuConfig::default(),
            ),
            Box(Modifier::new().height(Dp(600.0)).fill_max_width()),
        )),
    )
}

fn harness(state: Rc<MenuState>) -> UiTest {
    let overlay = OverlayHandle::new();
    UiTest::new((900, 700), move || {
        with_ambient_overlay(overlay.clone(), || {
            let content = page(state.clone());
            overlay.host(Modifier::new().fill_max_size(), content)
        })
    })
}

fn item_rect(ui: &UiTest) -> Option<Rect> {
    ui.frame()
        .semantics_nodes
        .iter()
        .find(|node| node.label.as_deref() == Some("Item 1") && node.role == Role::Button)
        .map(|node| node.rect)
}

#[test]
fn a_menu_opened_before_its_first_paint_is_never_drawn_at_the_origin() {
    let state = Rc::new(MenuState::new());
    state.open();
    let ui = harness(state.clone());
    for frame in 0..4 {
        if let Some(rect) = item_rect(&ui) {
            assert!(
                rect.x > 30.0 || rect.y > 100.0,
                "frame {frame}: open menu drawn at the window origin: {rect:?}"
            );
        }
        ui.pump();
    }
    ui.advance_frames(10);
    let rect = item_rect(&ui).expect("the menu stays open");
    ui.on_node_with_text("Choose").assert_does_not_exist();
    state.dismiss();
    ui.advance_frames(60);
    let trigger = ui.on_node_with_text("Choose").bounds_in_window();
    assert!(
        rect.y > trigger.y && (rect.x - trigger.x).abs() < 40.0,
        "trigger={trigger:?} item={rect:?}"
    );
}
