use std::collections::HashMap;
use std::rc::Rc;

use repose_core::runtime::Frame;
use repose_core::{HitRegion, Vec2, request_frame};
use web_time::{Duration, Instant};

use super::{
    DOUBLE_CLICK_MS, DOUBLE_TAP_MIN_MS, LONG_PRESS_MS, LONG_PRESS_SLOP_DP, MOUSE_TAP_SLOP_DP,
    PointerButtonResult, ReposeRuntime, is_tf_hit, moved_past_slop,
};

const DOUBLE_WINDOW: Duration = Duration::from_millis(DOUBLE_CLICK_MS as u64);

struct Press {
    id: u64,
    origin: Vec2,
    double: bool,
    focus_on_click: bool,
    long_at: Option<Instant>,
}

struct PendingTap {
    id: u64,
    touch: bool,
    pos: Vec2,
    at: Instant,
    click: Option<Rc<dyn Fn()>>,
}

#[derive(Default)]
pub(super) struct TapState {
    active: HashMap<Option<u64>, Press>,
    pending: Vec<PendingTap>,
}

fn enabled(frame: &Frame, id: u64) -> Option<&HitRegion> {
    frame
        .hit_regions
        .iter()
        .find(|hit| hit.id == id && !hit.disabled)
}

fn within_extended_bounds(hit: &HitRegion, pos: Vec2, scale: f32) -> bool {
    repose_ui::hit_region_extended_contains(hit, pos, scale)
}

impl TapState {
    pub(super) fn begin(
        &mut self,
        touch: Option<u64>,
        hit: &HitRegion,
        pos: Vec2,
        _scale: f32,
        frame: &Frame,
    ) {
        if self.active.values().any(|p| p.id == hit.id) {
            return;
        }
        let now = Instant::now();
        let mut double = false;
        if let Some(index) = self
            .pending
            .iter()
            .position(|tap| tap.id == hit.id && tap.touch == touch.is_some())
        {
            let elapsed = now.duration_since(self.pending[index].at);
            double = hit.on_double_click.is_some()
                && elapsed.as_millis() >= DOUBLE_TAP_MIN_MS
                && elapsed < DOUBLE_WINDOW;
            if !double {
                // Not a double-tap candidate: settle the first tap now.
                let first = self.pending.remove(index);
                if let Some(click) = first.click {
                    click();
                }
            }
            // A candidate stays pending until the second press resolves, so a
            // cancelled second press still lets it click at its deadline.
        }
        self.active.insert(
            touch,
            Press {
                id: hit.id,
                origin: pos,
                double,
                // Compose's `focusableInNonTouchMode`: pointer input leaves the
                // manager in Touch mode, where clickables cannot take focus.
                focus_on_click: hit.focusable
                    && !is_tf_hit(frame, hit.id)
                    && repose_core::input::input_mode() != repose_core::input::InputMode::Touch,
                long_at: hit
                    .on_long_click
                    .as_ref()
                    .map(|_| now + Duration::from_millis(LONG_PRESS_MS as u64)),
            },
        );
    }

    pub(super) fn moved(&mut self, touch: Option<u64>, pos: Vec2, scale: f32, frame: &Frame) {
        let Some(press_id) = self.active.get(&touch).map(|p| p.id) else {
            return;
        };
        let outside =
            enabled(frame, press_id).is_none_or(|hit| !within_extended_bounds(hit, pos, scale));
        if outside {
            self.cancel(touch);
            return;
        }
        let Some(press) = self.active.get_mut(&touch) else {
            return;
        };
        let long_slop = if touch.is_some() {
            LONG_PRESS_SLOP_DP
        } else {
            MOUSE_TAP_SLOP_DP
        };
        if press.long_at.is_some()
            && (moved_past_slop(press.origin.x, press.origin.y, pos, long_slop, scale)
                || enabled(frame, press_id)
                    .is_none_or(|hit| !repose_ui::hit_region_contains(hit, pos)))
        {
            press.long_at = None;
        }
    }

    pub(super) fn cancel(&mut self, touch: Option<u64>) {
        self.active.remove(&touch);
    }

    pub(super) fn retain_live(&mut self, frame: &Frame) {
        self.pending.retain(|tap| enabled(frame, tap.id).is_some());
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.active
            .values()
            .filter_map(|press| press.long_at)
            .chain(
                self.pending
                    .iter()
                    .filter(|tap| !self.active.values().any(|press| press.id == tap.id))
                    .map(|tap| tap.at + DOUBLE_WINDOW),
            )
            .min()
    }
}

impl ReposeRuntime {
    pub(super) fn finish_tap(
        &mut self,
        touch: Option<u64>,
        pos: Vec2,
        result: &mut PointerButtonResult,
    ) {
        let Some(frame) = self.frame_cache.clone() else {
            self.taps.cancel(touch);
            return;
        };
        self.taps.moved(touch, pos, self.scale, &frame);
        let Some(press) = self.taps.active.remove(&touch) else {
            return;
        };
        let Some(hit) = enabled(&frame, press.id) else {
            return;
        };
        if result.capture_id != Some(press.id) {
            return;
        }
        let now = Instant::now();
        if !within_extended_bounds(hit, pos, self.scale)
            || (touch.is_none() && !repose_ui::hit_region_contains(hit, pos))
        {
            return;
        } else if press.long_at.is_some_and(|at| now >= at)
            && let Some(long) = &hit.on_long_click
        {
            long();
            if press.double {
                // Same as the timer path: a held second press cancels the
                // first tap instead of leaving a stray click behind.
                self.taps
                    .pending
                    .retain(|tap| tap.id != hit.id || tap.touch != touch.is_some());
            }
        } else {
            if press.focus_on_click && hit.focusable {
                if self.sched.focused != Some(hit.id) {
                    self.finish_compositions();
                }
                self.sched.focused = Some(hit.id);
                result.focused = Some(hit.id);
            }
            if let Some(double) = &hit.on_double_click {
                if !press.double {
                    self.taps.pending.push(PendingTap {
                        id: hit.id,
                        touch: touch.is_some(),
                        pos,
                        at: now,
                        click: hit.on_click.clone(),
                    });
                    result.consumed = true;
                    return;
                }
                if let Some(index) = self
                    .taps
                    .pending
                    .iter()
                    .position(|tap| tap.id == hit.id && tap.touch == touch.is_some())
                {
                    self.taps.pending.remove(index);
                }
                double();
            } else if let Some(click) = &hit.on_click {
                click();
            }
        }
        result.clicked_id = Some(hit.id);
        result.needs_a11y_announce = true;
        result.consumed = true;
    }

    pub(super) fn poll_taps(&mut self) {
        let now = Instant::now();
        for touch in std::iter::once(None).chain(self.touch_primary.map(Some)) {
            let Some(press) = self.taps.active.get(&touch) else {
                continue;
            };
            if press.long_at.is_none_or(|at| now < at) {
                continue;
            }
            let id = press.id;
            let was_double = press.double;
            self.taps.cancel(touch);
            if was_double {
                // Compose cancels the first tap once a second press begins,
                // so a second press that becomes a long press leaves no
                // stray click behind.
                self.taps
                    .pending
                    .retain(|tap| tap.id != id || tap.touch != touch.is_some());
            }
            let pos = match touch {
                Some(tid) => self.touch_positions.get(&tid).copied(),
                None => self.sched.pointer_pos_px.map(|(x, y)| Vec2 { x, y }),
            };
            if let Some(pos) = pos
                && let Some(frame) = &self.frame_cache
                && let Some(hit) = enabled(frame, id)
                && repose_ui::hit_region_contains(hit, pos)
                && let Some(long) = &hit.on_long_click
            {
                long();
                request_frame();
            }
        }
        let mut waiting = Vec::new();
        for tap in std::mem::take(&mut self.taps.pending) {
            let second_press = self.taps.active.values().any(|press| press.id == tap.id);
            if tap.at + DOUBLE_WINDOW <= now && !second_press {
                if let Some(click) = tap.click {
                    click();
                    request_frame();
                }
            } else {
                waiting.push(tap);
            }
        }
        self.taps.pending = waiting;
    }
}
