#![allow(non_snake_case)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use repose_core::*;
use repose_ui::{Box, ViewExt, anim::animate_f32_from};

use super::*;

/// Configuration for pull-to-refresh.
#[derive(Clone, Debug)]
pub struct PullToRefreshConfig {
    pub modifier: Modifier,
    pub indicator_color: Color,
    pub threshold: Dp,
    pub content_alignment: AlignItems,
    /// Custom indicator content replacing the default arrow/spinner glyph.
    pub indicator: Option<View>,
}

impl Default for PullToRefreshConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            indicator_color: PullToRefreshDefaults::indicator_color(),
            threshold: PullToRefreshDefaults::THRESHOLD,
            content_alignment: AlignItems::FLEX_START,
            indicator: None,
        }
    }
}

/// State for `PullToRefresh` - tracks pull progress and refresh trigger.
///
/// Connect to a [`ScrollState`](repose_ui::scroll::ScrollState) via
/// [`set_scroll_state`](PullToRefreshState::set_scroll_state) so that the
/// pull offset is automatically driven by scroll overscroll.
pub struct PullToRefreshState {
    refreshing: Signal<bool>,
    scroll_state: RefCell<Option<Rc<repose_ui::scroll::ScrollState>>>,
    threshold: Cell<f32>,
    triggered: Cell<bool>,
    /// Highest pull seen during the current gesture, in px.
    peak: Cell<f32>,
    /// Consecutive frames the pull has shrunk since its peak.
    decaying: Cell<u32>,
    id: u64,
}

impl Default for PullToRefreshState {
    fn default() -> Self {
        Self::new()
    }
}

impl PullToRefreshState {
    pub fn new() -> Self {
        Self {
            refreshing: signal(false),
            scroll_state: RefCell::new(None),
            threshold: Cell::new(PullToRefreshDefaults::THRESHOLD.to_px().0),
            triggered: Cell::new(false),
            peak: Cell::new(0.0),
            decaying: Cell::new(0),
            id: unique_component_id(),
        }
    }

    pub fn key(&self, suffix: &str) -> String {
        format!("pull:{}_{}", self.id, suffix)
    }

    /// Connect this PullToRefresh state to a scroll state.
    /// The pull offset is then derived from the scroll state's overscroll.
    pub fn set_scroll_state(&self, state: Rc<repose_ui::scroll::ScrollState>) {
        *self.scroll_state.borrow_mut() = Some(state);
    }

    /// Nested-scroll layer that keeps a pull from escaping to ancestor
    /// scrollers while forwarding every other delta to `parent`.
    ///
    /// Install it with [`Modifier::nested_scroll_chain`] on (or above) the
    /// scroll container whose state is connected to this pull:
    /// `Box(Modifier::new().nested_scroll_chain(move |p| state.nested_scroll_connection(p)))`.
    pub fn nested_scroll_connection(
        &self,
        parent: NestedScrollConnection,
    ) -> NestedScrollConnection {
        let scroll = self.scroll_state.borrow().clone();
        let refreshing = self.refreshing.clone();
        let pre_scroll = scroll.clone();
        let pre_parent = parent.clone();
        let post_parent = parent.clone();
        let pre_fling_parent = parent.clone();
        NestedScrollConnection::new()
            .on_pre_scroll(move |available: Vec2, source| {
                let Some(sc) = pre_scroll.as_ref() else {
                    return pre_parent.dispatch_pre_scroll(available, source);
                };
                let band = sc.overscroll_offset();
                if available.y > 0.0 && band < 0.0 {
                    let retract = available.y.min(-band);
                    sc.set_overscroll(band + retract);
                    Vec2 { x: 0.0, y: retract }
                } else {
                    pre_parent.dispatch_pre_scroll(available, source)
                }
            })
            .on_post_scroll(move |consumed: Vec2, available: Vec2, source| {
                let Some(sc) = scroll.as_ref() else {
                    return post_parent.dispatch_post_scroll(consumed, available, source);
                };
                // Claim the pull so it neither scrolls the list nor escapes to
                // an ancestor; the band itself is what the indicator reads.
                if available.y < 0.0 && sc.get() <= 0.0 && !refreshing.get() {
                    let leftover = sc.apply_overscroll(available.y);
                    Vec2 {
                        x: 0.0,
                        y: available.y - leftover,
                    }
                } else {
                    post_parent.dispatch_post_scroll(consumed, available, source)
                }
            })
            .on_pre_fling(move |available: Vec2, source| {
                pre_fling_parent.dispatch_pre_fling(available, source)
            })
            .on_post_fling(move |consumed: Vec2, available: Vec2, source| {
                parent.dispatch_post_fling(consumed, available, source)
            })
    }

    pub fn is_refreshing(&self) -> bool {
        self.refreshing.get()
    }

    pub fn set_refreshing(&self, v: bool) {
        self.refreshing.set_neq(v);
        if !v {
            self.peak.set(0.0);
            self.decaying.set(0);
            self.triggered.set(false);
            if let Some(sc) = self.scroll_state.borrow().as_ref() {
                sc.set_overscroll(0.0);
            }
        }
    }

    /// Pull distance in px, after the Compose `DragMultiplier` of 0.5.
    pub fn pull_distance(&self) -> f32 {
        self.pull_offset() * 0.5
    }

    /// Distance fraction toward the refresh threshold (Compose
    /// `distanceFraction`).
    pub fn distance_fraction(&self) -> f32 {
        self.pull_distance() / self.threshold.get().max(1e-6)
    }

    /// Read the current pull offset from the connected scroll state's overscroll.
    ///
    /// The rubber band is damped and saturates, so the undamped pull is
    /// recovered from it (the same inverse the scroll core uses when it
    /// accumulates). Reading the band directly capped the pull below the
    /// refresh threshold, so a refresh could never trigger.
    pub fn pull_offset(&self) -> f32 {
        if let Some(sc) = self.scroll_state.borrow().as_ref() {
            let os = sc.overscroll_offset();
            if os < 0.0 {
                let band = (-os).min(repose_core::scroll::SCROLL_OVERSROLL_BAND_MAX * 0.999);
                let max = repose_core::scroll::SCROLL_OVERSROLL_BAND_MAX;
                band * max / (max - band)
            } else {
                0.0
            }
        } else {
            0.0
        }
    }

    /// Trigger a refresh if the gesture ended past the threshold.
    pub fn on_release(&self, on_refresh: impl Fn()) {
        let pulled = self.peak.replace(0.0).max(self.pull_offset());
        self.decaying.set(0);
        if !self.refreshing.get() && pulled * 0.5 > self.threshold.get() {
            self.triggered.set(true);
            self.refreshing.set_neq(true);
            on_refresh();
        }
    }

    /// Track the pull during the gesture and report when it has been let go.
    ///
    /// A wheel has no pointer up, and the overscroll has already snapped back
    /// when a touch lifts, so the release is read from the pull shrinking
    /// after it passed the threshold.
    fn released_past_threshold(&self, pull: f32, threshold: f32) -> bool {
        if pull > self.peak.get() {
            self.peak.set(pull);
            self.decaying.set(0);
        } else if pull < self.peak.get() - 0.5 {
            self.decaying.set(self.decaying.get() + 1);
        }
        !self.refreshing.get()
            && !self.triggered.get()
            && self.peak.get() * 0.5 > threshold
            && self.decaying.get() >= 3
    }
}

impl Drop for PullToRefreshState {
    fn drop(&mut self) {
        // The driver's registry is thread local: a state dropped during or
        // after runtime teardown must not panic the process.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            repose_core::animation_driver::unregister(&format!(
                "anim:f32:{}",
                self.key("fraction")
            ));
            repose_core::animation_driver::unregister(&format!("anim:f32:{}", self.key("alpha")));
        }));
    }
}

/// Wraps scrollable content with a pull-to-refresh indicator.
///
/// Renders a small spinner at the top when the user pulls down past a threshold,
/// or shows the current pull offset as a visual indicator.
///
/// The `state` must be connected to a [`ScrollState`](repose_ui::scroll::ScrollState)
/// via [`set_scroll_state`](PullToRefreshState::set_scroll_state) for the pull
/// offset to be derived from the scroll overscroll automatically.
pub fn PullToRefresh(
    state: Rc<PullToRefreshState>,
    modifier: Modifier,
    on_refresh: Rc<dyn Fn()>,
    content: View,
    config: PullToRefreshConfig,
) -> View {
    let pull = state.pull_offset();
    let refreshing = state.is_refreshing();
    // `config.threshold` is the single owner of the trigger threshold; the
    // state only caches it in px for the release callback.
    let threshold = config.threshold.to_px().0;
    if (state.threshold.get() - threshold).abs() > 1e-3 {
        state.threshold.set(threshold);
    }
    if state.triggered.get() && !refreshing && pull * 0.5 < threshold {
        state.triggered.set(false);
    }
    // The overscroll is gone by the time the pointer lifts, so the
    // gesture's peak is what the release threshold is judged on.
    if state.released_past_threshold(pull, threshold) {
        state.triggered.set(true);
        state.refreshing.set_neq(true);
        let refresh = on_refresh.clone();
        side_effect(move || refresh());
    }
    let adjusted = pull * 0.5;
    let raw_frac = if refreshing {
        1.0
    } else if threshold > 0.0 {
        adjusted / threshold
    } else {
        0.0
    };
    let animated_fraction =
        animate_f32_from(state.key("fraction"), 0.0, raw_frac, theme().motion.color);
    let distance_fraction = if pull > 0.0 {
        raw_frac
    } else {
        animated_fraction
    };
    let overshoot_percent = (distance_fraction - 1.0).max(0.0);
    let linear_tension = overshoot_percent.min(2.0);
    let tension_percent = linear_tension - linear_tension.powi(2) / 4.0;
    let disp_px = if refreshing {
        threshold
    } else if adjusted <= threshold {
        adjusted
    } else {
        threshold + threshold * tension_percent
    };
    let progress = if threshold > 0.0 {
        disp_px / threshold
    } else {
        0.0
    };
    let adjusted_percent = (progress.min(1.0) - 0.4).max(0.0) * 5.0 / 3.0;
    let glyph_overshoot = (progress - 1.0).max(0.0);
    let glyph_linear = glyph_overshoot.min(2.0);
    let glyph_tension = glyph_linear - glyph_linear.powi(2) / 4.0;
    let rotation_turns = (-0.25 + 0.4 * adjusted_percent + glyph_tension) * 0.5;
    let alpha_target = if refreshing || progress >= 1.0 {
        1.0
    } else {
        0.3
    };
    // Animate both directions: snapping to 1.0 at the threshold left the
    // fade-in missing and the next transition starting from a stale value.
    let alpha = animate_f32_from(state.key("alpha"), 0.3, alpha_target, theme().motion.color);
    let indicator_y_px = progress * Dp(80.0).to_px().0 - Dp(40.0).to_px().0;

    let glyph: View = if refreshing {
        CircularProgressIndicator(
            None,
            CircularProgressIndicatorConfig {
                size: Dp(16.0),
                stroke_width: Dp(2.5),
                color: config.indicator_color,
                track_color: Color::TRANSPARENT,
                indeterminate_track_color: Color::TRANSPARENT,
                ..Default::default()
            },
        )
    } else {
        let arrow_color = config.indicator_color.with_alpha_f32(alpha);
        Box(Modifier::new().size(Dp(16.0), Dp(16.0)).painter(
            move |scene: &mut Scene, rect: Rect, _alpha: f32| {
                let stroke_px = Dp(2.5).to_px().0;
                let cx = rect.x + rect.w * 0.5;
                let cy = rect.y + rect.h * 0.5;
                let r = rect.w.min(rect.h) * 0.5 - stroke_px * 0.5;
                let circle_rect = Rect {
                    x: cx - r,
                    y: cy - r,
                    w: r * 2.0,
                    h: r * 2.0,
                };
                let canvas_deg = rotation_turns;
                let start_deg = rotation_turns * 360.0 + canvas_deg;
                let sweep_deg = adjusted_percent * 0.8 * 360.0;
                scene.nodes.push(SceneNode::Arc {
                    rect: circle_rect,
                    start_angle: start_deg.to_radians(),
                    sweep_angle: sweep_deg.to_radians(),
                    stroke_width: Px(stroke_px),
                    brush: Brush::Solid(arrow_color),
                    cap: StrokeCap::Butt,
                });
                let scale = adjusted_percent.min(1.0);
                if scale > 0.001 {
                    let arrow_w = Dp(10.0).to_px().0 * scale;
                    let arrow_h = Dp(5.0).to_px().0 * scale;
                    let inset = arrow_w * 0.5;
                    let ax = cx + r - inset;
                    let ay = cy - stroke_px;
                    let pts = [
                        (ax, ay),
                        (ax + arrow_w * 0.5, ay + arrow_h),
                        (ax + arrow_w, ay),
                    ];
                    let end_deg = (rotation_turns + adjusted_percent * 0.8) * 360.0;
                    let rot = (end_deg - stroke_px + canvas_deg).to_radians();
                    let (sin, cos) = rot.sin_cos();
                    let rot_pt = |(x, y): (f32, f32)| {
                        let dx = x - cx;
                        let dy = y - cy;
                        (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos)
                    };
                    let lp = |p: (f32, f32)| (Px(p.0 - rect.x).to_dp(), Px(p.1 - rect.y).to_dp());
                    let a = lp(rot_pt(pts[0]));
                    let b = lp(rot_pt(pts[1]));
                    let c = lp(rot_pt(pts[2]));
                    let path = ShapePath::new()
                        .move_to(a.0, a.1)
                        .line_to(b.0, b.1)
                        .line_to(c.0, c.1);
                    scene.nodes.push(SceneNode::ShapeBorder {
                        rect,
                        resolved: Shape::path(path).resolve(rect),
                        brush: Brush::Solid(arrow_color),
                        width: Px(stroke_px),
                    });
                }
            },
        ))
    };

    let indicator: View = if refreshing || distance_fraction > 0.01 {
        let lift = theme().elevation.level2;
        Box(Modifier::new()
            .absolute()
            .inset(
                Some(Dp::ZERO),
                Some(Dp::ZERO),
                Some(Dp::ZERO),
                Some(Dp::ZERO),
            )
            .content_alignment(Alignment::TopCenter)
            .clip_rect(
                Dp(-100_000.0),
                Dp(0.0),
                Dp(100_000.0),
                Dp(100_000.0),
                ClipOp::Intersect,
            )
            .hit_passthrough())
        .child(
            Box(Modifier::new()
                .translate(0.0, indicator_y_px)
                .size(Dp(40.0), Dp(40.0))
                .clip_rounded(Dp(20.0))
                .background(theme().surface_container_high)
                .state_elevation(StateElevation {
                    default: lift,
                    hovered: lift,
                    focused: lift,
                    pressed: lift,
                    dragged: lift,
                    disabled: Dp::ZERO,
                })
                .content_alignment(Alignment::Center)
                .semantics(Semantics {
                    // Compose `PullToRefreshDefaults.Indicator`: progress is
                    // only exposed while the user is pulling.
                    progress: (progress > 0.0).then(|| ProgressRangeInfo {
                        current: progress.clamp(0.0, 1.0),
                        min: 0.0,
                        max: 1.0,
                        step: None,
                    }),
                    ..Default::default()
                }))
            .child(config.indicator.clone().unwrap_or_else(|| glyph.clone())),
        )
    } else {
        Box(Modifier::new())
    };

    let up_state = state.clone();
    let release_cb = on_refresh.clone();
    let on_up = move |_e: PointerEvent| {
        let cb = release_cb.clone();
        up_state.on_release(move || cb());
    };

    Box(modifier
        .align_items(config.content_alignment)
        .on_pointer_up(on_up))
    .child((content, indicator))
}

impl PullToRefreshDefaults {
    /// Morphing loading-indicator variant of the pull indicator
    /// (Compose 1.5 `PullToRefreshDefaults.LoadingIndicator`). Pass it as
    /// [`PullToRefreshConfig::indicator`] to replace the classic arrow.
    pub fn loading_indicator(state: Rc<PullToRefreshState>) -> View {
        let progress = state.distance_fraction().clamp(0.0, 1.0);
        Box(Modifier::new().size(Dp(16.0), Dp(16.0))).child(LoadingIndicator(
            Some(progress),
            LoadingIndicatorConfig {
                diameter: Dp(16.0),
                color: theme().on_surface_variant,
                ..Default::default()
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use repose_ui::scroll::ScrollState;
    use repose_ui_test::UiTest;

    #[test]
    fn a_damped_band_still_reaches_the_refresh_threshold() {
        let scroll = Rc::new(ScrollState::new());
        let pull = Rc::new(PullToRefreshState::new());
        pull.set_scroll_state(scroll.clone());
        scroll.set_overscroll(-100.0);
        assert!(
            pull.distance_fraction() > 1.0,
            "the recovered pull passes the threshold: {}",
            pull.distance_fraction()
        );
        let refreshed = Rc::new(Cell::new(false));
        let flag = refreshed.clone();
        pull.on_release(move || flag.set(true));
        assert!(refreshed.get(), "releasing past the threshold refreshes");
        assert!(pull.is_refreshing());
    }

    #[test]
    fn the_indicator_can_be_the_morphing_loading_indicator() {
        use repose_ui::scroll::ScrollState;
        use repose_ui_test::UiTest;

        let scroll = Rc::new(ScrollState::new());
        let pull = Rc::new(PullToRefreshState::new());
        pull.set_scroll_state(scroll.clone());
        let indicator_state = pull.clone();
        let ui = UiTest::new((300, 400), move || {
            PullToRefresh(
                pull.clone(),
                Modifier::new().fill_max_size(),
                Rc::new(|| {}),
                Column(Modifier::new()).child(Box(Modifier::new().size(Dp(50.0), Dp(50.0)))),
                PullToRefreshConfig {
                    indicator: Some(PullToRefreshDefaults::loading_indicator(
                        indicator_state.clone(),
                    )),
                    ..Default::default()
                },
            )
        });
        scroll.set_overscroll(-120.0);
        ui.advance_frames(3);
        let nodes = &ui.frame().scene.nodes;
        assert!(
            nodes
                .iter()
                .any(|node| matches!(node, SceneNode::ShapeRect { .. })),
            "the morphing indicator paints its polygon"
        );
        assert!(
            !nodes
                .iter()
                .any(|node| matches!(node, SceneNode::Arc { .. })),
            "the classic arrow is replaced"
        );
    }

    #[test]
    fn the_release_uses_the_pull_seen_during_the_gesture() {
        use repose_core::runtime::ComposeGuard;
        use repose_core::scope::Scope;
        use repose_ui::scroll::remember_scroll_state;
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        let fired = Rc::new(Cell::new(false));
        let (state, scroll) = scope.run(|| {
            let state = remember(PullToRefreshState::new);
            let scroll = remember_scroll_state("peak-test");
            state.set_scroll_state(scroll.clone());
            // The band is stretched while the finger drags.
            scroll.set_overscroll(-90.0);
            let fired_c = fired.clone();
            let _ = PullToRefresh(
                state.clone(),
                Modifier::new(),
                Rc::new(move || fired_c.set(true)),
                Box(Modifier::new()),
                PullToRefreshConfig::default(),
            );
            (state, scroll)
        });
        // It has snapped back by the time the finger lifts.
        scroll.set_overscroll(0.0);
        state.on_release(|| fired.set(true));
        assert!(fired.get(), "the gesture's peak pull should refresh");
        drop(guard);
        scope.dispose();
    }

    #[test]
    fn the_pull_indicator_reports_progress() {
        let scroll = Rc::new(ScrollState::new());
        let pull = Rc::new(PullToRefreshState::new());
        pull.set_scroll_state(scroll.clone());
        let ui = UiTest::new((300, 400), move || {
            PullToRefresh(
                pull.clone(),
                Modifier::new().fill_max_size(),
                Rc::new(|| {}),
                Column(Modifier::new()).child(Box(Modifier::new().size(Dp(50.0), Dp(50.0)))),
                PullToRefreshConfig::default(),
            )
        });
        scroll.set_overscroll(-120.0);
        ui.advance_frames(3);
        let frame = ui.frame();
        let node = frame
            .semantics_nodes
            .iter()
            .find(|node| node.progress.is_some())
            .expect("the indicator exposes its progress");
        let info = node.progress.expect("progress info");
        assert!(
            info.current > 0.0 && info.current <= 1.0,
            "progress in range: {info:?}"
        );
    }
}
