use std::cell::RefCell;
use std::rc::Rc;

use repose_app::{ReposeRuntime, TouchGestureState};
use repose_core::HitRegion;
use repose_core::runtime::Frame;
use repose_core::{Interaction, MutableInteractionSource, Rect, Vec2};

const SCALE: f32 = 2.75;

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

fn click_region(id: u64, r: Rect, on_click: Rc<dyn Fn()>) -> HitRegion {
    HitRegion {
        id,
        rect: r,
        on_click: Some(on_click),
        ..Default::default()
    }
}

fn drag_region(id: u64, r: Rect) -> HitRegion {
    let moved = Rc::new(RefCell::new(0u32));
    HitRegion {
        id,
        rect: r,
        on_pointer_move: Some(Rc::new(move |ev| {
            *moved.borrow_mut() += 1;
            ev.consume();
        })),
        ..Default::default()
    }
}

fn scroll_region(id: u64, r: Rect, scrolled: Rc<RefCell<f32>>) -> HitRegion {
    HitRegion {
        id,
        rect: r,
        on_scroll: Some(Rc::new(move |d: Vec2| {
            *scrolled.borrow_mut() += d.y;
            Vec2::default()
        })),
        ..Default::default()
    }
}

fn frame(regions: Vec<HitRegion>) -> Frame {
    Frame {
        scene: Default::default(),
        hit_regions: regions,
        semantics_nodes: Vec::new(),
        focus_chain: Vec::new(),
    }
}

#[test]
fn tap_with_finger_jitter_fires_click() {
    let clicks = Rc::new(RefCell::new(0u32));
    let c = clicks.clone();
    let mut rt = ReposeRuntime::new();
    rt.cache_frame(frame(vec![click_region(
        1,
        rect(0.0, 0.0, 400.0, 400.0),
        Rc::new(move || *c.borrow_mut() += 1),
    )]));

    let mut g = TouchGestureState::default();
    let pos = (100.0, 100.0);
    g.touch_started(&mut rt, 0, pos);
    // A real finger dwells before it lifts; the OS streams jitter moves.
    std::thread::sleep(web_time::Duration::from_millis(60));
    g.touch_moved(&mut rt, 0, (pos.0 + 1.0, pos.1), SCALE);
    g.touch_ended(&mut rt, 0, (pos.0 + 1.0, pos.1), false);

    assert_eq!(*clicks.borrow(), 1, "a jittery tap must still click");
}

#[test]
fn dragging_a_drag_surface_does_not_scroll_the_parent() {
    let scrolled = Rc::new(RefCell::new(0.0f32));
    let s = scrolled.clone();
    let mut rt = ReposeRuntime::new();
    rt.cache_frame(frame(vec![
        scroll_region(1, rect(0.0, 0.0, 400.0, 900.0), s),
        drag_region(2, rect(0.0, 0.0, 400.0, 200.0)),
    ]));

    let mut g = TouchGestureState::default();
    g.touch_started(&mut rt, 0, (100.0, 100.0));
    for step in 1..=6 {
        let y = 100.0 + step as f32 * 12.0;
        g.touch_moved(&mut rt, 0, (100.0, y), SCALE);
    }
    g.touch_ended(&mut rt, 0, (100.0, 172.0), false);

    assert_eq!(
        *scrolled.borrow(),
        0.0,
        "a drag on a drag surface must not scroll the page"
    );
}

#[test]
fn first_scroll_delta_is_only_the_distance_beyond_slop_in_both_directions() {
    for travel in [-21.0, 21.0, -100.0, 100.0] {
        let scrolled = Rc::new(RefCell::new(0.0));
        let mut rt = ReposeRuntime::new();
        rt.cache_frame(frame(vec![scroll_region(
            1,
            rect(0.0, 0.0, 400.0, 900.0),
            scrolled.clone(),
        )]));
        let mut g = TouchGestureState::default();
        g.touch_started(&mut rt, 0, (100.0, 400.0));
        g.touch_moved(&mut rt, 0, (100.0, 400.0 + travel), 1.0);
        let expected = travel.signum() * 18.0 - travel;
        assert!((*scrolled.borrow() - expected).abs() < 0.001);
        g.touch_ended(&mut rt, 0, (100.0, 400.0 + travel), false);
    }
}

#[test]
fn release_velocity_follows_sample_time_across_android_batches() {
    use web_time::{Duration, Instant};
    for direction in [-1.0, 1.0] {
        for batch in [1u64, 4, 12] {
            for (hold_ms, cancel) in [(0, false), (41, false), (0, true)] {
                let mut rt = ReposeRuntime::new();
                let distance = Rc::new(RefCell::new(0.0));
                let mut area = scroll_region(1, rect(0.0, 0.0, 400.0, 900.0), distance.clone());
                let release = Rc::new(RefCell::new(None));
                let result = release.clone();
                area.on_scroll_stopped = Some(Rc::new(move |v| *result.borrow_mut() = Some(v.y)));
                rt.cache_frame(frame(vec![area]));
                let mut g = TouchGestureState::default();
                let start = Instant::now();
                let time = |i: u64| start + Duration::from_millis(i * 10);
                let y = |i| 400.0 + direction * i as f32 * 10.0;
                g.touch_started_at(&mut rt, 0, (100.0, y(0)), start);
                for i in (batch..=12).step_by(batch as usize) {
                    let history = (i - batch + 1..i)
                        .map(|n| (time(n), Vec2 { x: 100.0, y: y(n) }))
                        .collect::<Vec<_>>();
                    g.touch_moved_at(&mut rt, 0, (100.0, y(i)), SCALE, time(i), &history);
                }
                g.touch_ended_at(
                    &mut rt,
                    0,
                    (100.0, y(12)),
                    cancel,
                    time(12) + Duration::from_millis(hold_ms),
                );
                assert!((*distance.borrow() + direction * (120.0 - 18.0 * SCALE)).abs() < 0.01);
                let expected = if cancel || hold_ms > 40 {
                    0.0
                } else {
                    -direction * 1000.0
                };
                assert!((release.borrow().unwrap() - expected).abs() < 0.01);
            }
        }
    }
}

#[test]
fn dragging_the_page_scrolls() {
    let scrolled = Rc::new(RefCell::new(0.0f32));
    let s = scrolled.clone();
    let mut rt = ReposeRuntime::new();
    rt.cache_frame(frame(vec![scroll_region(
        1,
        rect(0.0, 0.0, 400.0, 900.0),
        s,
    )]));

    let mut g = TouchGestureState::default();
    g.touch_started(&mut rt, 0, (100.0, 500.0));
    for step in 1..=6 {
        let y = 500.0 - step as f32 * 12.0;
        g.touch_moved(&mut rt, 0, (100.0, y), SCALE);
    }
    g.touch_ended(&mut rt, 0, (100.0, 428.0), false);

    assert!(*scrolled.borrow() > 0.0, "page drag must scroll");
}

#[test]
fn scrolling_cancels_child_press() {
    let scrolled = Rc::new(RefCell::new(0.0f32));
    let s = scrolled.clone();
    let source = MutableInteractionSource::new();
    let mutable = source.clone();
    let mut press_region = click_region(2, rect(0.0, 0.0, 400.0, 200.0), Rc::new(|| {}));
    press_region.interaction_source = Some(source.source());
    press_region.on_pointer_down = Some(Rc::new(move |ev| {
        mutable.emit(Interaction::new_press(ev.position));
    }));
    let mut rt = ReposeRuntime::new();
    rt.cache_frame(frame(vec![
        scroll_region(1, rect(0.0, 0.0, 400.0, 900.0), s),
        press_region,
    ]));

    let mut g = TouchGestureState::default();
    g.touch_started(&mut rt, 0, (100.0, 100.0));
    assert!(source.source().collect_is_pressed(), "press registered");
    for step in 1..=6 {
        let y = 100.0 - step as f32 * 12.0;
        g.touch_moved(&mut rt, 0, (100.0, y), SCALE);
    }
    assert!(*scrolled.borrow() > 0.0, "page drag must scroll");
    assert!(
        !source.source().collect_is_pressed(),
        "scroll taking over must cancel the child press"
    );
    g.touch_ended(&mut rt, 0, (100.0, 28.0), false);
}
