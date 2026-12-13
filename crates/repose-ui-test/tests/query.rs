use std::time::Duration;

use repose_core::Vec2;
use repose_core::animation::{AnimationSpec, Easing};
use repose_core::prelude::*;
use repose_ui::Box as RBox;
use repose_ui::*;
use repose_ui_test::{AccessibilityIssueKind, Screenshot, UiNode, UiTest};

fn match_tree() -> View {
    Column(Modifier::new().fill_max_size()).child((
        RBox(
            Modifier::new()
                .test_tag("card")
                .size(Dp(200.0), Dp(80.0))
                .clickable()
                .on_click(|| {}),
        )
        .child(Text("Glass Tiles").size(Sp(14.0))),
        Text("Glass").size(Sp(14.0)),
    ))
}

#[test]
fn text_match_modes_and_counts() {
    let ui = UiTest::new((400, 300), match_tree);
    ui.on_node_with_text("Glass").assert_count(1);
    ui.on_node_with_text_contains("Glass").assert_count(2);
    ui.on_node_with_text_prefix("Glass T").assert_exists();
    ui.on_node_with_text("lass").assert_does_not_exist();
}

#[test]
fn ancestor_descendant_and_clickable_queries() {
    let ui = UiTest::new((400, 300), match_tree);
    ui.on_node_with_text("Glass Tiles")
        .descendant_of(&ui.on_node_with_tag("card"))
        .assert_exists();
    ui.on_node_with_tag("card")
        .ancestor_of(&ui.on_node_with_text("Glass Tiles"))
        .assert_exists();
    let clickable = UiNode::clickable_ancestor_of(&ui.on_node_with_text("Glass Tiles")).fetch_all();
    assert_eq!(clickable.len(), 1, "expected one clickable ancestor");
    assert!(
        clickable[0].test_tag.as_deref() == Some("card"),
        "clickable ancestor should be the card, got {:?}",
        clickable[0].test_tag
    );
}

#[test]
fn dump_contains_tree_text() {
    let ui = UiTest::new((400, 300), match_tree);
    let dump = ui.dump_semantics_tree();
    assert!(dump.contains("Glass Tiles"), "dump missing label:\n{dump}");
    assert!(dump.contains("\"card\""), "dump missing tag:\n{dump}");
}

fn audit_tree() -> View {
    let button = |label: Option<&str>, w: f32, h: f32, child: Option<View>| {
        let mut m = Modifier::new()
            .size(Dp(w), Dp(h))
            .clickable()
            .on_click(|| {})
            .semantics(Semantics {
                role: Role::Button,
                label: label.map(str::to_string),
                ..Semantics::default()
            });
        if let Some(c) = child {
            RBox(m).child(c)
        } else {
            m = m.background(Color::from_rgb(40, 40, 40));
            RBox(m)
        }
    };
    Column(Modifier::new().fill_max_size()).child((
        button(None, 60.0, 60.0, None),
        button(Some("Tiny"), 12.0, 12.0, None),
        button(Some("OK"), 48.0, 48.0, None),
        button(Some("Same"), 48.0, 48.0, None),
        button(Some("Same"), 48.0, 48.0, None),
        button(None, 48.0, 48.0, Some(Text("Play").size(Sp(14.0)))),
    ))
}

#[test]
fn accessibility_audit_finds_issues() {
    let ui = UiTest::new((400, 600), audit_tree);
    let issues = ui.audit_accessibility();
    let kinds: Vec<AccessibilityIssueKind> = issues.iter().map(|i| i.kind).collect();
    assert!(
        kinds.contains(&AccessibilityIssueKind::NoName),
        "{issues:?}"
    );
    assert!(
        kinds.contains(&AccessibilityIssueKind::SmallTarget),
        "{issues:?}"
    );
    assert!(
        kinds.contains(&AccessibilityIssueKind::SameName),
        "{issues:?}"
    );
    assert_eq!(
        kinds
            .iter()
            .filter(|k| **k == AccessibilityIssueKind::SameName)
            .count(),
        2,
        "{issues:?}"
    );
}

#[test]
fn accessibility_audit_passes_named_controls() {
    let ui = UiTest::new((400, 300), || {
        RBox(
            Modifier::new()
                .size(Dp(48.0), Dp(48.0))
                .clickable()
                .on_click(|| {})
                .semantics(Semantics {
                    role: Role::Button,
                    label: Some("OK".to_string()),
                    ..Semantics::default()
                }),
        )
    });
    ui.assert_accessible();
}

#[test]
fn screenshot_diff_and_golden_tolerances() {
    let base = Screenshot::from_rgba(100, 1, vec![0u8; 400]).unwrap();
    let mut tiny = vec![0u8; 400];
    tiny[0] = 2;
    let tiny = Screenshot::from_rgba(100, 1, tiny).unwrap();
    assert!(tiny.matches_golden(&base));

    let mut noisy = vec![0u8; 400];
    noisy[0] = 50;
    let noisy = Screenshot::from_rgba(100, 1, noisy).unwrap();
    assert!(noisy.matches_golden(&base), "1 byte in 400 is within 1%");

    let small = Screenshot::from_rgba(2, 1, vec![0u8; 8]).unwrap();
    let mut small_noisy = vec![0u8; 8];
    small_noisy[0] = 50;
    let small_noisy = Screenshot::from_rgba(2, 1, small_noisy).unwrap();
    assert!(!small_noisy.matches_golden(&small));

    let diff = noisy.diff_stats(&base).unwrap();
    assert_eq!(diff.differing_bytes, 1);
    assert_eq!(diff.max_delta, 50);
    assert_eq!(diff.first, Some((0, 0)));
    assert_eq!(noisy.pixel(0, 0), Some([50, 0, 0, 0]));
    assert!(Screenshot::from_rgba(3, 3, vec![0u8; 4]).is_none());
    let crop = noisy.crop(10, 0, 5, 1).unwrap();
    assert_eq!((crop.width, crop.height), (5, 1));
}

#[test]
fn scale_and_settled_and_gestures() {
    let ui = UiTest::new_with_scale((400, 400), 2.0, || {
        Column(Modifier::new().fill_max_size()).child(RBox(
            Modifier::new()
                .size(Dp(50.0), Dp(50.0))
                .background(Color::from_rgb(255, 0, 0))
                .test_tag("box"),
        ))
    });
    let rect = ui.on_node_with_tag("box").bounds_in_window();
    assert!(
        (rect.w - 100.0).abs() < 1.0,
        "50dp at scale 2 should be 100px, got {}",
        rect.w
    );
    let before = ui.composition_count();
    ui.pump();
    assert!(ui.composition_count() >= before + 1);
    ui.on_node_with_tag("box")
        .perform_swipe(Vec2 { x: 10.0, y: 10.0 });
    ui.on_node_with_tag("box").perform_long_press();
    ui.on_node_with_tag("box").assert_exists();

    let ui = UiTest::new((300, 100), || {
        let w = repose_ui::anim::animate_f32_from(
            "settle-w",
            0.0,
            100.0,
            AnimationSpec::tween(Duration::from_millis(64), Easing::Linear),
        );
        Column(Modifier::new().fill_max_size())
            .child(RBox(Modifier::new().size(Dp(w), Dp(10.0)).test_tag("anim")))
    });
    ui.advance_until_settled();
    let rect = ui.on_node_with_tag("anim").bounds_in_window();
    assert!(
        (rect.w - 100.0).abs() < 1.0,
        "animated width should settle at 100, got {}",
        rect.w
    );
}

#[test]
fn keyboard_dispatch_reaches_focused_handler() {
    use repose_core::input::{Key, KeyEventType};
    use std::cell::RefCell;
    use std::rc::Rc;

    let seen = Rc::new(RefCell::new(Vec::new()));
    let seen2 = seen.clone();
    let ui = UiTest::new((400, 300), move || {
        let seen3 = seen2.clone();
        RBox(
            Modifier::new()
                .size(Dp(200.0), Dp(80.0))
                .test_tag("keys")
                .focusable(true)
                .clickable()
                .on_key_event(move |ev| {
                    if ev.event_type == KeyEventType::Down {
                        seen3.borrow_mut().push(ev.key.clone());
                    }
                    true
                }),
        )
    });
    ui.on_node_with_tag("keys").perform_click();
    ui.press_key(Key::Character('a'));
    ui.type_text("bc");
    ui.press_key(Key::Enter);
    assert_eq!(
        *seen.borrow(),
        vec![
            Key::Character('a'),
            Key::Character('b'),
            Key::Character('c'),
            Key::Enter
        ]
    );
}

#[cfg(feature = "screenshot")]
#[test]
fn offscreen_render_returns_frame_pixels_when_gpu_available() {
    let ui = UiTest::new((120, 80), || {
        RBox(
            Modifier::new()
                .size(Dp(120.0), Dp(80.0))
                .background(Color::from_rgb(200, 30, 30))
                .test_tag("box"),
        )
    });
    if let Some(shot) = ui.try_render_rgba() {
        assert_eq!((shot.width, shot.height), (120, 80));
        let center = shot.pixel(60, 40).expect("center pixel");
        assert!(
            center[0] > 150 && center[1] < 100,
            "center pixel should be the red box, got {center:?}"
        );
    }
}

#[test]
fn json_dump_and_script_replay() {
    use std::cell::Cell;
    use std::rc::Rc;

    let count = Rc::new(Cell::new(0));
    let count2 = count.clone();
    let count3 = count.clone();
    let ui = UiTest::new((400, 300), move || {
        let c = count2.clone();
        let value = count3.clone();
        Column(Modifier::new().fill_max_size()).child((
            RBox(
                Modifier::new()
                    .size(Dp(100.0), Dp(50.0))
                    .clickable()
                    .on_click(move || c.set(c.get() + 1)),
            ),
            Text(format!("Count {}", value.get())).size(Sp(14.0)),
        ))
    });

    let json = ui.dump_semantics_tree_json();
    assert!(json.contains("\"label\":\"Count 0\""), "json dump: {json}");
    assert!(json.contains("\"truncated\":false"), "json dump: {json}");

    ui.run_script("# bump twice\nclick 50 25\nclick 50 25\nassert_text Count 2\n")
        .expect("script should succeed");
    assert_eq!(count.get(), 2);
    ui.run_script("key Enter\nwait 16\npump 2\n")
        .expect("key script should succeed");

    let err = ui.run_script("bogus 1 2 3").unwrap_err();
    assert!(err.contains("line 1"), "error should name the line: {err}");
}

#[test]
fn scroll_into_view_reveals_offscreen_node() {
    use repose_ui::scroll::{ScrollArea, remember_scroll_state};

    let ui = UiTest::new((400, 300), || {
        ScrollArea(
            Modifier::new().fill_max_size(),
            remember_scroll_state("q-scroll"),
            Column(Modifier::new().fill_max_width()).child(
                (0..20)
                    .map(|i| {
                        RBox(
                            Modifier::new()
                                .fill_max_width()
                                .height(Dp(50.0))
                                .test_tag(format!("item{i}"))
                                .background(if i == 19 {
                                    Color::from_rgb(255, 0, 0)
                                } else {
                                    Color::from_rgb(30, 30, 30)
                                }),
                        )
                    })
                    .collect::<Vec<_>>(),
            ),
        )
    });
    ui.on_node_with_tag("item19").scroll_into_view();
    ui.on_node_with_tag("item19").assert_is_displayed();
}

#[test]
fn updated_callback_calls_latest_closure() {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    let source = Rc::new(Cell::new(1));
    let source2 = source.clone();
    let log = Rc::new(RefCell::new(Vec::new()));
    let log2 = log.clone();
    let slot: Rc<RefCell<Option<Rc<UpdatedCallback<()>>>>> = Rc::new(RefCell::new(None));
    let slot2 = slot.clone();
    let ui = UiTest::new((200, 100), move || {
        let captured = source2.get();
        let lg = log2.clone();
        let holder = remember_updated_callback(move |_: ()| lg.borrow_mut().push(captured));
        *slot2.borrow_mut() = Some(holder);
        RBox(Modifier::new().size(Dp(50.0), Dp(50.0)))
    });

    let first = slot.borrow().clone().expect("holder stored");
    first.call(());
    assert_eq!(*log.borrow(), vec![1]);

    source.set(2);
    ui.pump();
    let second = slot.borrow().clone().expect("holder stored");
    assert!(
        Rc::ptr_eq(&first, &second),
        "holder identity must be stable"
    );
    assert!(
        Rc::ptr_eq(first.as_fn(), second.as_fn()),
        "forwarder identity must be stable"
    );
    second.call(());
    assert_eq!(*log.borrow(), vec![1, 2], "latest closure must win");
}
