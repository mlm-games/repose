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
/// Drive the pull with [`nested_scroll_connection`](PullToRefreshState::nested_scroll_connection).
pub struct PullToRefreshState {
    refreshing: Signal<bool>,
    /// Raw pull distance in px (Compose `distancePulled`).
    distance: Signal<f32>,
    threshold: Cell<f32>,
    on_refresh: Rc<RefCell<Option<Rc<dyn Fn()>>>>,
    id: u64,
}

impl Default for PullToRefreshState {
    fn default() -> Self {
        Self::new()
    }
}

/// Compose `consumeAvailableOffset`: grow or retract the pull by the offered
/// delta and report what was consumed in the caller's direction.
fn consume_pull(distance: &Signal<f32>, refreshing: &Signal<bool>, available_y: f32) -> f32 {
    if refreshing.get() {
        return 0.0;
    }
    let old = distance.get();
    let new = (old - available_y).max(0.0);
    if new != old {
        distance.set(new);
        repose_core::request_frame();
    }
    -(new - old)
}

/// Compose `onRelease`: fire the refresh once the adjusted pull passed the
/// threshold, then rest the pull.
fn release_pull(
    distance: &Signal<f32>,
    refreshing: &Signal<bool>,
    threshold: f32,
    on_refresh: &RefCell<Option<Rc<dyn Fn()>>>,
) {
    if refreshing.get() || distance.get() <= 0.0 {
        return;
    }
    if distance.get() * 0.5 > threshold {
        let callback = on_refresh.borrow().clone();
        if let Some(callback) = callback {
            callback();
        }
    }
    distance.set(0.0);
    repose_core::request_frame();
}

impl PullToRefreshState {
    pub fn new() -> Self {
        Self {
            refreshing: signal(false),
            distance: signal(0.0),
            threshold: Cell::new(PullToRefreshDefaults::THRESHOLD.to_px().0),
            on_refresh: Rc::new(RefCell::new(None)),
            id: unique_component_id(),
        }
    }

    pub fn key(&self, suffix: &str) -> String {
        format!("pull:{}_{}", self.id, suffix)
    }

    pub fn is_refreshing(&self) -> bool {
        self.refreshing.get()
    }

    pub fn set_refreshing(&self, v: bool) {
        self.refreshing.set_neq(v);
    }

    /// Pull distance in px after Compose's `DragMultiplier` of 0.5.
    pub fn pull_distance(&self) -> f32 {
        self.distance.get() * 0.5
    }

    /// Distance fraction toward the refresh threshold (Compose
    /// `distanceFraction`).
    pub fn distance_fraction(&self) -> f32 {
        self.pull_distance() / self.threshold.get().max(1e-6)
    }

    /// Finish the current pull: triggers the refresh when it passed the
    /// threshold and resets the pulled distance.
    pub fn on_release(&self) {
        release_pull(
            &self.distance,
            &self.refreshing,
            self.threshold.get(),
            &self.on_refresh,
        );
    }

    /// Nested-scroll layer for the pull (Compose `PullToRefreshModifierNode`):
    /// claims the drag while pulled, retracts it on the way back, releases it
    /// on fling, and chains everything else to `parent`.
    ///
    /// Install it with [`Modifier::nested_scroll_chain`] on (or above) the
    /// scroll container the pull wraps.
    pub fn nested_scroll_connection(
        &self,
        parent: NestedScrollConnection,
    ) -> NestedScrollConnection {
        let pre_distance = self.distance.clone();
        let pre_refreshing = self.refreshing.clone();
        let post_distance = self.distance.clone();
        let post_refreshing = self.refreshing.clone();
        let release_distance = self.distance.clone();
        let release_refreshing = self.refreshing.clone();
        let threshold = self.threshold.clone();
        let on_refresh = self.on_refresh.clone();
        let pre_parent = parent.clone();
        let post_parent = parent.clone();
        let fling_parent = parent.clone();
        NestedScrollConnection::new()
            .on_pre_scroll(move |available: Vec2, source| {
                let parent_consumed = pre_parent.dispatch_pre_scroll(available, source);
                let rest = available - parent_consumed;
                if source == NestedScrollSource::UserInput && rest.y > 0.0 {
                    let consumed = consume_pull(&pre_distance, &pre_refreshing, rest.y);
                    Vec2 {
                        x: parent_consumed.x,
                        y: parent_consumed.y + consumed,
                    }
                } else {
                    parent_consumed
                }
            })
            .on_post_scroll(move |consumed: Vec2, available: Vec2, source| {
                let own = if source == NestedScrollSource::UserInput {
                    Vec2 {
                        x: 0.0,
                        y: consume_pull(&post_distance, &post_refreshing, available.y),
                    }
                } else {
                    Vec2::ZERO
                };
                let rest = available - own;
                own + post_parent.dispatch_post_scroll(consumed + own, rest, source)
            })
            .on_pre_fling(move |available: Vec2, source| {
                let parent_consumed = fling_parent.dispatch_pre_fling(available, source);
                let rest = available - parent_consumed;
                if release_distance.get() > 0.0 {
                    release_pull(
                        &release_distance,
                        &release_refreshing,
                        threshold.get(),
                        &on_refresh,
                    );
                    // An upward fling keeps going; only a downward one is held.
                    if rest.y <= 0.0 {
                        return Vec2 {
                            x: parent_consumed.x,
                            y: parent_consumed.y + rest.y,
                        };
                    }
                }
                parent_consumed
            })
            .on_post_fling(move |consumed: Vec2, available: Vec2, source| {
                parent.dispatch_post_fling(consumed, available, source)
            })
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
/// Wire the pull with [`nested_scroll_connection`](PullToRefreshState::nested_scroll_connection)
/// through [`Modifier::nested_scroll_chain`].
pub fn PullToRefresh(
    state: Rc<PullToRefreshState>,
    modifier: Modifier,
    on_refresh: Rc<dyn Fn()>,
    content: View,
    config: PullToRefreshConfig,
) -> View {
    let refreshing = state.is_refreshing();
    let threshold = config.threshold.to_px().0;
    if (state.threshold.get() - threshold).abs() > 1e-3 {
        state.threshold.set(threshold);
    }
    *state.on_refresh.borrow_mut() = Some(on_refresh);
    let adjusted = state.pull_distance();
    let raw_frac = if refreshing {
        1.0
    } else if threshold > 0.0 {
        adjusted / threshold
    } else {
        0.0
    };
    let animated_fraction =
        animate_f32_from(state.key("fraction"), 0.0, raw_frac, theme().motion.color);
    let distance_fraction = if adjusted > 0.0 {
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
    let on_up = move |_e: PointerEvent| up_state.on_release();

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
    fn a_dragged_pull_reaches_the_refresh_threshold() {
        let pull = Rc::new(PullToRefreshState::new());
        pull.threshold.set(100.0);
        let refreshed = Rc::new(Cell::new(false));
        let flag = refreshed.clone();
        *pull.on_refresh.borrow_mut() = Some(Rc::new(move || flag.set(true)));
        consume_pull(&pull.distance, &pull.refreshing, -220.0);
        assert!(
            pull.distance_fraction() > 1.0,
            "the adjusted pull passes the threshold: {}",
            pull.distance_fraction()
        );
        pull.on_release();
        assert!(refreshed.get(), "releasing past the threshold refreshes");
        assert_eq!(pull.distance_fraction(), 0.0);
    }

    #[test]
    fn the_indicator_can_be_the_morphing_loading_indicator() {
        use repose_ui::scroll::ScrollState;
        use repose_ui_test::UiTest;

        let pull = Rc::new(PullToRefreshState::new());
        consume_pull(&pull.distance, &pull.refreshing, -240.0);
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
    fn release_past_the_threshold_refreshes_once() {
        let pull = Rc::new(PullToRefreshState::new());
        pull.threshold.set(100.0);
        let fired = Rc::new(Cell::new(0));
        let f = fired.clone();
        *pull.on_refresh.borrow_mut() = Some(Rc::new(move || f.set(f.get() + 1)));
        consume_pull(&pull.distance, &pull.refreshing, -220.0);
        pull.on_release();
        pull.on_release();
        assert_eq!(fired.get(), 1);
        assert_eq!(pull.distance_fraction(), 0.0);
    }

    #[test]
    fn the_pull_indicator_reports_progress() {
        let pull = Rc::new(PullToRefreshState::new());
        consume_pull(&pull.distance, &pull.refreshing, -240.0);
        let ui = UiTest::new((300, 400), move || {
            PullToRefresh(
                pull.clone(),
                Modifier::new().fill_max_size(),
                Rc::new(|| {}),
                Column(Modifier::new()).child(Box(Modifier::new().size(Dp(50.0), Dp(50.0)))),
                PullToRefreshConfig::default(),
            )
        });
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
