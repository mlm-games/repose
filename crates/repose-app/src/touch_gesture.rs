use std::collections::BTreeMap;

use repose_core::input::PointerButton;
use repose_core::scroll::{ScrollAxis, set_touch_gesture_active};
use repose_core::{Vec2, VelocityTracker1D, animation};
use web_time::Instant;

use crate::runtime::ReposeRuntime;
use repose_ui::textfield::TAP_SLOP_DP;

#[derive(Clone, Copy, Debug)]
struct DynGestureState {
    avg_distance: f32,
    avg_pos: Vec2,
    heading: f32,
}

#[derive(Clone, Debug)]
struct GestureState {
    previous: Option<DynGestureState>,
    current: DynGestureState,
}

pub struct MultiTouchDelta {
    pub zoom: f32,
    pub translation: Vec2,
    pub rotation: f32,
    pub center: Vec2,
    pub num_touches: usize,
}

pub struct TouchGestureState {
    active_touches: BTreeMap<u64, (f32, f32)>,
    prev_touch_px: Option<(f32, f32)>,
    touch_start: Option<(Instant, (f32, f32))>,
    touch_scrolled: bool,
    scroll_axis: ScrollAxis,
    velocity_x: VelocityTracker1D,
    velocity_y: VelocityTracker1D,
    gesture_state: Option<GestureState>,
    past_touch_slop: bool,
    gesture_kind: Option<GestureKind>,
    accum_pan: Vec2,
    accum_zoom: f32,
    accum_rotation: f32,
    pending_primary: Option<(Vec2, u64)>,
}

/// Which motion a multi-finger gesture committed to. Set once, when the gesture
/// first travels past slop, so a pinch never also pans.
#[derive(Clone, Copy, PartialEq, Eq)]
enum GestureKind {
    Pan,
    Zoom,
    Rotate,
}

impl Default for TouchGestureState {
    fn default() -> Self {
        Self {
            active_touches: BTreeMap::new(),
            prev_touch_px: None,
            touch_start: None,
            touch_scrolled: false,
            scroll_axis: ScrollAxis::Both,
            velocity_x: VelocityTracker1D::default(),
            velocity_y: VelocityTracker1D::default(),
            gesture_state: None,
            past_touch_slop: false,
            gesture_kind: None,
            accum_pan: Vec2 { x: 0.0, y: 0.0 },
            accum_zoom: 1.0,
            accum_rotation: 0.0,
            pending_primary: None,
        }
    }
}

pub struct TouchEnded {
    pub swipe_right: Option<bool>,
    /// Focus result of a press dispatched on release. `None` when no press
    /// ran (scroll/pinch release, cancel); `Some` carries the press's
    /// focused id (`None` inside means the tap explicitly defocused).
    pub press: Option<Option<u64>>,
}

impl TouchGestureState {
    fn reset_velocity(&mut self, pos: (f32, f32), now: Instant) {
        self.velocity_x.clear();
        self.velocity_y.clear();
        self.velocity_x.add(now, pos.0);
        self.velocity_y.add(now, pos.1);
        self.prev_touch_px = Some(pos);
    }

    fn calc_dynamic_state(&self) -> Option<DynGestureState> {
        let n = self.active_touches.len();
        if n < 2 {
            return None;
        }
        let n_recip = 1.0 / n as f32;
        let mut avg_pos = Vec2 { x: 0.0, y: 0.0 };
        for (x, y) in self.active_touches.values() {
            avg_pos.x += *x;
            avg_pos.y += *y;
        }
        avg_pos.x *= n_recip;
        avg_pos.y *= n_recip;
        let mut avg_distance = 0.0;
        for (x, y) in self.active_touches.values() {
            let dx = avg_pos.x - *x;
            let dy = avg_pos.y - *y;
            avg_distance += (dx * dx + dy * dy).sqrt();
        }
        avg_distance *= n_recip;
        let first = self.active_touches.values().next().copied()?;
        let heading = (avg_pos.y - first.1).atan2(avg_pos.x - first.0);
        Some(DynGestureState {
            avg_distance: avg_distance.max(1.0),
            avg_pos,
            heading,
        })
    }

    fn reset_gesture_epoch(&mut self) {
        self.past_touch_slop = false;
        self.gesture_kind = None;
        self.accum_pan = Vec2 { x: 0.0, y: 0.0 };
        self.accum_zoom = 1.0;
        self.accum_rotation = 0.0;
    }

    fn update_gesture(&mut self, added_or_removed: bool) {
        if added_or_removed {
            self.gesture_state = None;
            self.reset_gesture_epoch();
        }
        let previous = self.gesture_state.as_ref().map(|state| state.current);
        self.gesture_state = self
            .calc_dynamic_state()
            .map(|current| GestureState { previous, current });
    }

    fn multi_touch_delta(&self) -> Option<(Vec2, f32, f32, Vec2)> {
        let state = self.gesture_state.as_ref()?;
        let prev = state.previous.unwrap_or(state.current);
        let curr = state.current;
        let zoom = curr.avg_distance / prev.avg_distance;
        let pan = Vec2 {
            x: curr.avg_pos.x - prev.avg_pos.x,
            y: curr.avg_pos.y - prev.avg_pos.y,
        };
        let rotation = curr.heading - prev.heading;
        let rotation = rotation.sin().atan2(rotation.cos());
        Some((pan, zoom, rotation, curr.avg_pos))
    }

    pub fn touch_started(
        &mut self,
        rt: &mut ReposeRuntime,
        tid: u64,
        pos_px: (f32, f32),
    ) -> Option<u64> {
        self.touch_started_at(rt, tid, pos_px, animation::now())
    }

    pub fn touch_started_at(
        &mut self,
        rt: &mut ReposeRuntime,
        tid: u64,
        pos_px: (f32, f32),
        time: Instant,
    ) -> Option<u64> {
        let pos = Vec2 {
            x: pos_px.0,
            y: pos_px.1,
        };
        let was_empty = self.active_touches.is_empty();
        self.active_touches.insert(tid, pos_px);
        // Every finger dispatches its own press immediately: games stage
        // per-finger contacts off these events (GML `device_mouse_*`
        // parity).
        let press = rt.handle_touch_press(Self::touch_finger(tid), pos, PointerButton::Primary);

        if was_empty {
            set_touch_gesture_active(true);
            self.touch_scrolled = false;
            self.scroll_axis = ScrollAxis::Both;
            self.touch_start = Some((time, pos_px));
            self.reset_velocity(pos_px, time);
            self.pending_primary = Some((pos, tid));
            return press.focused;
        }
        if let Some(primary_tid) = rt.primary_touch_id() {
            rt.suppress_touch_click(primary_tid);
        }
        rt.suppress_touch_click(tid);
        self.pending_primary = None;
        self.touch_start = None;
        self.update_gesture(true);
        None
    }

    pub fn touch_moved(
        &mut self,
        rt: &mut ReposeRuntime,
        tid: u64,
        pos_px: (f32, f32),
        scale: f32,
    ) -> (
        bool,
        Option<(f32, Vec2)>,
        Option<(Vec2, Vec2)>,
        Option<(f32, Vec2)>,
    ) {
        self.touch_moved_at(rt, tid, pos_px, scale, animation::now(), &[])
    }

    pub fn touch_moved_at(
        &mut self,
        rt: &mut ReposeRuntime,
        tid: u64,
        pos_px: (f32, f32),
        scale: f32,
        time: Instant,
        history: &[(Instant, Vec2)],
    ) -> (
        bool,
        Option<(f32, Vec2)>,
        Option<(Vec2, Vec2)>,
        Option<(f32, Vec2)>,
    ) {
        let Some(contact) = self.active_touches.get_mut(&tid) else {
            return (false, None, None, None);
        };
        *contact = pos_px;
        let pos = Vec2 {
            x: pos_px.0,
            y: pos_px.1,
        };
        let mut dirty;
        let mut pinch: Option<(f32, Vec2)> = None;
        let mut pan: Option<(Vec2, Vec2)> = None;
        let mut rotation: Option<(f32, Vec2)> = None;
        rt.handle_touch_move(Self::touch_finger(tid), pos);
        dirty = true;

        if self.active_touches.len() >= 2 && rt.touch_scroll_owner().is_none() {
            self.update_gesture(false);
            if let Some((raw_pan, raw_zoom, raw_rot, center)) = self.multi_touch_delta() {
                let centroid_size = self
                    .gesture_state
                    .as_ref()
                    .map(|s| s.current.avg_distance)
                    .unwrap_or(1.0);
                let touch_slop = TAP_SLOP_DP * scale;
                if !self.past_touch_slop {
                    self.accum_pan.x += raw_pan.x;
                    self.accum_pan.y += raw_pan.y;
                    self.accum_zoom *= raw_zoom;
                    self.accum_rotation += raw_rot;
                    let zoom_motion = (self.accum_zoom - 1.0).abs() * centroid_size;
                    let rotation_motion = self.accum_rotation.abs() * centroid_size;
                    let pan_motion = (self.accum_pan.x * self.accum_pan.x
                        + self.accum_pan.y * self.accum_pan.y)
                        .sqrt();
                    if zoom_motion > touch_slop
                        || rotation_motion > touch_slop
                        || pan_motion > touch_slop
                    {
                        self.past_touch_slop = true;
                        // Whichever motion travelled furthest commits the
                        // gesture. A real pinch also moves its centroid, so
                        // without this a pinch pans and zooms at once - the
                        // view lurches while it scales.
                        self.gesture_kind = Some(
                            if zoom_motion >= rotation_motion && zoom_motion >= pan_motion {
                                GestureKind::Zoom
                            } else if rotation_motion >= pan_motion {
                                GestureKind::Rotate
                            } else {
                                GestureKind::Pan
                            },
                        );
                    }
                }
                match self.gesture_kind {
                    Some(GestureKind::Zoom) => pinch = Some((raw_zoom, center)),
                    Some(GestureKind::Rotate) => {
                        if raw_rot != 0.0 {
                            rotation = Some((raw_rot, center));
                        }
                    }
                    Some(GestureKind::Pan) => pan = Some((raw_pan, center)),
                    None => {}
                }
                if self.past_touch_slop {
                    self.touch_scrolled = true;
                    dirty = true;
                } else {
                    dirty = false;
                }
            }
            if rt.primary_touch_id() == Some(tid) {
                self.prev_touch_px = Some(pos_px);
            }
            return (dirty, pinch, pan, rotation);
        }

        if rt.primary_touch_id() != Some(tid) {
            return (dirty, None, None, None);
        }
        for &(t, point) in history {
            self.velocity_x.add(t, point.x);
            self.velocity_y.add(t, point.y);
        }
        self.velocity_x.add(time, pos.x);
        self.velocity_y.add(time, pos.y);

        // Tap-slop grace period: while the finger stays within slop of the
        // press point, swallow the move so a tap cannot jitter the page and
        // the click survives the release. Only travel past slop turns the
        // gesture into a drag/scroll, matching Compose `detectTapGestures`
        // (a dwell time alone never cancels a tap).
        if let Some((pending_pos, pending_tid)) = self.pending_primary {
            let slop = TAP_SLOP_DP * scale;
            let dx = pos_px.0 - pending_pos.x;
            let dy = pos_px.1 - pending_pos.y;
            let Some(axis) = rt.touch_scroll_axis(tid, Vec2 { x: dx, y: dy }, slop) else {
                self.prev_touch_px = Some(pos_px);
                return (dirty, None, None, None);
            };
            self.scroll_axis = axis;
            rt.suppress_touch_click(pending_tid);
            self.pending_primary = None;
            // Compose's touch slop detector reports only the travel beyond
            // slop as the first drag delta. Without this a single large move
            // event that jumps past slop makes the list lurch on frame one.
            let travel = axis.project(Vec2 { x: dx, y: dy });
            let fraction = slop / travel.x.hypot(travel.y).max(f32::EPSILON);
            self.prev_touch_px = Some((
                pending_pos.x + travel.x * fraction,
                pending_pos.y + travel.y * fraction,
            ));
        }

        if let Some(prev) = self.prev_touch_px {
            let dx_px = pos_px.0 - prev.0;
            let dy_px = pos_px.1 - prev.1;

            let delta = self.scroll_axis.project(Vec2 {
                x: -dx_px,
                y: -dy_px,
            });
            if delta != Vec2::ZERO
                && !rt.touch_owns_drag(tid)
                && rt.handle_touch_scroll(tid, delta).is_some()
            {
                self.touch_scrolled = true;
            }
            dirty = true;
        }

        self.prev_touch_px = Some(pos_px);
        (dirty, None, None, None)
    }

    pub fn touch_ended(
        &mut self,
        rt: &mut ReposeRuntime,
        tid: u64,
        pos_px: (f32, f32),
        cancelled: bool,
    ) -> TouchEnded {
        self.touch_ended_at(rt, tid, pos_px, cancelled, animation::now())
    }

    pub fn touch_ended_at(
        &mut self,
        rt: &mut ReposeRuntime,
        tid: u64,
        pos_px: (f32, f32),
        cancelled: bool,
        time: Instant,
    ) -> TouchEnded {
        if self.active_touches.remove(&tid).is_none() {
            return TouchEnded {
                swipe_right: None,
                press: None,
            };
        }
        let pos = Vec2 {
            x: pos_px.0,
            y: pos_px.1,
        };

        let is_primary = rt.primary_touch_id() == Some(tid);
        let dragging = rt.touch_owns_drag(tid);
        let handoff = is_primary
            && !cancelled
            && !dragging
            && rt
                .touch_scroll_owner()
                .zip(rt.next_touch_id(tid))
                .is_some_and(|(owner, next)| rt.touch_scroll_release(next, owner).is_some());
        if is_primary && !handoff && rt.touch_scroll_owner().is_some() {
            let cap = 8000.0;
            let velocity = if cancelled
                || dragging
                || !self.touch_scrolled
                || self.gesture_kind.is_some()
                || !self.active_touches.is_empty()
            {
                Vec2::ZERO
            } else {
                self.scroll_axis.project(Vec2 {
                    x: -self.velocity_x.velocity(time).clamp(-cap, cap),
                    y: -self.velocity_y.velocity(time).clamp(-cap, cap),
                })
            };
            rt.stop_touch_scroll(velocity);
        }
        let press = if cancelled {
            rt.handle_touch_cancel_at(tid, pos);
            None
        } else {
            let release =
                rt.handle_touch_release(Self::touch_finger(tid), pos, PointerButton::Primary);
            let tap = is_primary
                && self.touch_start.is_some()
                && !dragging
                && self.pending_primary.is_some_and(|(start, _)| {
                    let dx = pos.x - start.x;
                    let dy = pos.y - start.y;
                    dx * dx + dy * dy <= (TAP_SLOP_DP * rt.scale).powi(2)
                });
            tap.then_some(release.focused)
        };
        let mut swipe_right = None;
        if is_primary
            && !cancelled
            && !dragging
            && !self.touch_scrolled
            && let Some((t0, p0)) = self.touch_start
        {
            let dt = time.saturating_duration_since(t0).as_secs_f32();
            let dx = pos_px.0 - p0.0;
            let dy = pos_px.1 - p0.1;
            if dt < 0.35 && dy.abs() < 40.0 && dx.abs() > 80.0 {
                swipe_right = Some(dx > 0.0);
            }
        }
        if is_primary {
            self.pending_primary = None;
            self.touch_start = None;
            self.prev_touch_px = None;
        }
        if (is_primary || rt.touch_scroll_owner().is_none())
            && let Some(primary) = rt.primary_touch_id()
            && let Some(&remaining) = self.active_touches.get(&primary)
        {
            self.reset_velocity(remaining, time);
            if handoff {
                rt.cancel_press_before_scroll(primary, rt.touch_scroll_owner());
            }
            if self.active_touches.len() == 1 && rt.touch_scroll_owner().is_none() {
                self.scroll_axis = ScrollAxis::Both;
                self.pending_primary = Some((
                    Vec2 {
                        x: remaining.0,
                        y: remaining.1,
                    },
                    primary,
                ));
            }
        }
        self.update_gesture(true);
        TouchEnded { swipe_right, press }
    }

    /// Live touch contacts in physical px, keyed by winit touch id.
    /// Single source for game touch zones (unlike the press
    /// edge, which fires once and is gone).
    /// Finger id carried on gesture-dispatched pointer events, so
    /// game viewports can attribute each touch to its finger.
    fn touch_finger(tid: u64) -> Option<u64> {
        Some(tid)
    }

    pub fn active_touches(&self) -> &BTreeMap<u64, (f32, f32)> {
        &self.active_touches
    }

    pub fn multi_touch_info(&self) -> Option<MultiTouchDelta> {
        let (translation, zoom, rotation, center) = self.multi_touch_delta()?;
        Some(MultiTouchDelta {
            zoom,
            translation,
            rotation,
            center,
            num_touches: self.active_touches.len(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A twist travels furthest around the centroid, so it must commit the
    /// gesture to rotation and report nothing else. When the channels were
    /// independent a twist also zoomed and panned, so the view lurched while
    /// it turned.
    #[test]
    fn twist_reports_rotation_once_past_slop() {
        let mut rt = ReposeRuntime::new();
        let mut g = TouchGestureState::default();
        g.touch_started(&mut rt, 0, (0.0, 0.0));
        g.touch_started(&mut rt, 1, (100.0, 0.0));
        let (_, pinch, pan, rotation) = g.touch_moved(&mut rt, 1, (100.0, 20.0), 1.0);
        assert!(pinch.is_none() && pan.is_none() && rotation.is_none());
        let (_, _, _, _) = g.touch_moved(&mut rt, 1, (50.0, 80.0), 1.0);
        let (dirty, pinch, pan, rotation) = g.touch_moved(&mut rt, 1, (0.0, 100.0), 1.0);
        assert!(dirty, "twist past slop must mark dirty");
        assert!(pinch.is_none(), "a twist must not also zoom");
        assert!(pan.is_none(), "a twist must not also pan");
        let (delta_rot, center) = rotation.expect("rotation must be propagated, not dropped");
        assert!(
            delta_rot > 0.1,
            "expected non-trivial twist, got {delta_rot}"
        );
        assert!(center.x.is_finite() && center.y.is_finite());
        let info = g.multi_touch_info().expect("info mirrors deltas");
        assert!(info.rotation.abs() > 0.0);
    }

    /// The mirror image: a pure pinch (fingers moving apart without the
    /// centroid following) must commit to zoom and not slide the view.
    #[test]
    fn pinch_reports_zoom_once_past_slop() {
        let mut rt = ReposeRuntime::new();
        let mut g = TouchGestureState::default();
        g.touch_started(&mut rt, 0, (40.0, 50.0));
        g.touch_started(&mut rt, 1, (60.0, 50.0));
        // Spread the fingers to 3x their separation while the centroid holds.
        let (dirty, pinch, pan, _) = g.touch_moved(&mut rt, 1, (70.0, 50.0), 1.0);
        assert!(!dirty && pinch.is_none() && pan.is_none());
        g.touch_moved(&mut rt, 0, (30.0, 50.0), 1.0);
        let (dirty, pinch, pan, _) = g.touch_moved(&mut rt, 1, (90.0, 50.0), 1.0);
        assert!(dirty, "pinch past slop must mark dirty");
        assert!(pinch.is_some(), "pinch must report zoom");
        assert!(pan.is_none(), "a pinch must not also pan");
    }

    #[test]
    fn cancel_and_multiple_contacts_cannot_swipe_or_recreate_a_contact() {
        let mut rt = ReposeRuntime::new();
        let mut g = TouchGestureState::default();
        for cancel in [true, false] {
            g.touch_started(&mut rt, 0, (10.0, 10.0));
            if !cancel {
                g.touch_started(&mut rt, 1, (50.0, 10.0));
                g.touch_ended(&mut rt, 1, (50.0, 10.0), false);
            }
            let ended = g.touch_ended(&mut rt, 0, (120.0, 10.0), cancel);
            assert!(ended.swipe_right.is_none() && ended.press.is_none());
            g.touch_moved(&mut rt, 0, (150.0, 10.0), 1.0);
            assert!(g.active_touches().is_empty());
        }
    }

    #[test]
    fn pure_pinch_reports_no_rotation_spam() {
        let mut rt = ReposeRuntime::new();
        let mut g = TouchGestureState::default();
        g.touch_started(&mut rt, 0, (0.0, 0.0));
        g.touch_started(&mut rt, 1, (100.0, 0.0));
        let (_, _, _, _) = g.touch_moved(&mut rt, 1, (140.0, 0.0), 1.0);
        let (dirty, pinch, _, rotation) = g.touch_moved(&mut rt, 1, (180.0, 0.0), 1.0);
        assert!(dirty);
        assert!(pinch.is_some());
        assert!(
            rotation.is_none(),
            "exact-zero rotation must not spam Rotate gestures"
        );
    }

    #[test]
    fn second_finger_down_registers_before_any_move() {
        let mut rt = ReposeRuntime::new();
        let mut g = TouchGestureState::default();
        g.touch_started(&mut rt, 1, (10.0, 10.0));
        g.touch_started(&mut rt, 2, (200.0, 200.0));
        assert_eq!(
            g.active_touches().len(),
            2,
            "both fingers visible while held still"
        );
        assert!(
            g.active_touches().contains_key(&1) && g.active_touches().contains_key(&2),
            "no finger dropped before its first move"
        );
    }

    #[test]
    fn fresh_finger_cannot_click_until_all_previous_contacts_end() {
        use std::cell::Cell;

        let clicks = Rc::new(Cell::new(0));
        let count = clicks.clone();
        let mut rt = ReposeRuntime::new();
        rt.cache_frame(repose_core::runtime::Frame {
            scene: Default::default(),
            hit_regions: vec![repose_core::HitRegion {
                id: 1,
                rect: repose_core::Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 100.0,
                    h: 100.0,
                },
                on_click: Some(Rc::new(move || count.set(count.get() + 1))),
                ..Default::default()
            }],
            semantics_nodes: Vec::new(),
            focus_chain: Vec::new(),
        });
        let mut gesture = TouchGestureState::default();
        let position = (20.0, 20.0);
        gesture.touch_started(&mut rt, 1, position);
        gesture.touch_started(&mut rt, 2, (200.0, 20.0));
        gesture.touch_ended(&mut rt, 1, position, false);
        gesture.touch_started(&mut rt, 3, position);
        gesture.touch_ended(&mut rt, 3, position, false);
        assert_eq!(clicks.get(), 0);
        gesture.touch_ended(&mut rt, 2, (200.0, 20.0), false);

        gesture.touch_started(&mut rt, 4, position);
        gesture.touch_ended(&mut rt, 4, position, false);
        assert_eq!(clicks.get(), 1);
    }

    #[test]
    fn every_finger_dispatches_its_own_press_move_release() {
        use repose_core::input::{PointerEvent, PointerEventKind, PointerKind};
        use std::collections::HashMap;
        let mut rt = ReposeRuntime::new();
        let seen: Rc<RefCell<HashMap<u64, Vec<PointerEventKind>>>> =
            Rc::new(RefCell::new(HashMap::new()));
        let seen_down = seen.clone();
        let mk = move |_kind: PointerKind| {
            let seen_down = seen_down.clone();
            Rc::new(move |ev: PointerEvent| {
                seen_down
                    .borrow_mut()
                    .entry(ev.id.0)
                    .or_default()
                    .push(ev.event);
            })
        };
        rt.cache_frame(repose_core::runtime::Frame {
            scene: Default::default(),
            hit_regions: vec![repose_core::HitRegion {
                id: 1,
                rect: repose_core::Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 400.0,
                    h: 400.0,
                },
                on_pointer_down: Some(mk(PointerKind::Touch)),
                on_pointer_move: Some(mk(PointerKind::Touch)),
                on_pointer_up: Some(mk(PointerKind::Touch)),
                ..Default::default()
            }],
            semantics_nodes: Vec::new(),
            focus_chain: Vec::new(),
        });
        let mut g = TouchGestureState::default();
        g.touch_started(&mut rt, 1, (10.0, 10.0));
        g.touch_started(&mut rt, 2, (200.0, 200.0));
        g.touch_moved(&mut rt, 1, (12.0, 10.0), 1.0);
        g.touch_moved(&mut rt, 2, (200.0, 202.0), 1.0);
        g.touch_ended(&mut rt, 1, (12.0, 10.0), false);
        g.touch_ended(&mut rt, 2, (200.0, 202.0), false);
        let seen = seen.borrow();
        for fid in [1u64, 2u64] {
            let kinds: Vec<_> = seen.get(&fid).cloned().unwrap_or_default();
            assert!(
                kinds.iter().any(|k| matches!(k, PointerEventKind::Down(_))),
                "finger {fid} must dispatch its own press, got {kinds:?}"
            );
            assert!(
                kinds.iter().any(|k| matches!(k, PointerEventKind::Move)),
                "finger {fid} must dispatch its own move, got {kinds:?}"
            );
            assert!(
                kinds.iter().any(|k| matches!(k, PointerEventKind::Up(_))),
                "finger {fid} must dispatch its own release, got {kinds:?}"
            );
        }
        assert!(
            rt.touch_paths.is_empty(),
            "both finger paths must drop on release"
        );
    }
}
