#![allow(non_snake_case)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use web_time::Duration;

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
}

impl Default for PullToRefreshConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            indicator_color: PullToRefreshDefaults::indicator_color(),
            threshold: PullToRefreshDefaults::THRESHOLD,
            content_alignment: AlignItems::FLEX_START,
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

    /// Set the adjusted trigger threshold in px (default 80dp). The raw
    /// overscroll required is twice this (Compose DragMultiplier 0.5).
    pub fn set_threshold(&self, px: f32) {
        self.threshold.set(px);
    }

    pub fn is_refreshing(&self) -> bool {
        self.refreshing.get()
    }

    pub fn set_refreshing(&self, v: bool) {
        self.refreshing.set_neq(v);
        if !v && let Some(sc) = self.scroll_state.borrow().as_ref() {
            sc.set_overscroll(0.0);
        }
    }

    /// Read the current pull offset from the connected scroll state's overscroll.
    pub fn pull_offset(&self) -> f32 {
        if let Some(sc) = self.scroll_state.borrow().as_ref() {
            let os = sc.overscroll_offset();
            if os < 0.0 { -os } else { 0.0 }
        } else {
            0.0
        }
    }

    /// Trigger a refresh if the gesture ended past the threshold.
    pub fn on_release(&self, on_refresh: impl Fn()) {
        if !self.refreshing.get() && self.pull_offset() * 0.5 >= self.threshold.get() {
            self.triggered.set(true);
            self.refreshing.set_neq(true);
            on_refresh();
        }
    }
}

impl Drop for PullToRefreshState {
    fn drop(&mut self) {
        repose_core::animation_driver::unregister(&format!("anim:f32:{}", self.key("fraction")));
        repose_core::animation_driver::unregister(&format!("anim:f32:{}", self.key("spin")));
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
    let threshold = config.threshold.to_px().0;
    if (state.threshold.get() - threshold).abs() > 1e-3 {
        state.threshold.set(threshold);
    }
    if state.triggered.get() && !refreshing && pull * 0.5 < threshold {
        state.triggered.set(false);
    }
    let adjusted = pull * 0.5;
    let raw_frac = if refreshing {
        1.0
    } else if threshold > 0.0 {
        adjusted / threshold
    } else {
        0.0
    };
    let distance_fraction = if pull > 0.0 {
        raw_frac
    } else {
        animate_f32_from(state.key("fraction"), 0.0, raw_frac, theme().motion.color)
    };
    let adjusted_percent = (distance_fraction.min(1.0) - 0.4).max(0.0) * 5.0 / 3.0;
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
    let disp_dp = Px(disp_px).to_dp().0;
    let rotation_turns = (-0.25 + 0.4 * adjusted_percent + tension_percent) * 0.5;
    let spinner_rotation_rad = rotation_turns * std::f32::consts::TAU;
    let comp_scale = adjusted_percent.min(1.0);
    let rotation = if refreshing {
        0.0
    } else {
        spinner_rotation_rad
    };
    let alpha_target = if refreshing || distance_fraction >= 1.0 {
        1.0
    } else {
        0.3
    };
    let alpha = if refreshing || distance_fraction >= 1.0 {
        1.0
    } else {
        animate_f32_from(state.key("alpha"), 0.3, alpha_target, theme().motion.color)
    };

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
        let sweep_frac = (0.75 * comp_scale).clamp(0.0, 0.75);
        Box(Modifier::new()
            .size(Dp(24.0), Dp(24.0))
            .rotate(rotation)
            .painter(move |scene: &mut Scene, rect: Rect, _alpha: f32| {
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
                let sweep = std::f32::consts::TAU * sweep_frac;
                let start_angle = -std::f32::consts::FRAC_PI_2 - sweep * 0.5;
                scene.nodes.push(SceneNode::Arc {
                    rect: circle_rect,
                    start_angle,
                    sweep_angle: sweep,
                    stroke_width: Px(stroke_px),
                    brush: Brush::Solid(arrow_color),
                    cap: StrokeCap::Round,
                });
                let end = start_angle + sweep;
                let (dx, dy) = (end.cos(), end.sin());
                let (tx, ty) = (-dy, dx);
                let arrow_scale = 0.7 + 0.45 * comp_scale;
                let along = Dp(5.0).to_px().0 * arrow_scale;
                let half_w = Dp(5.0).to_px().0 * arrow_scale;
                let tip = (cx + dx * r + tx * along, cy + dy * r + ty * along);
                let back = (cx + dx * r - tx * along, cy + dy * r - ty * along);
                let b1 = (back.0 + dx * half_w, back.1 + dy * half_w);
                let b2 = (back.0 - dx * half_w, back.1 - dy * half_w);
                let lp = |p: (f32, f32)| (Px(p.0 - rect.x).to_dp(), Px(p.1 - rect.y).to_dp());
                let (t1, t2) = lp(tip);
                let (a1, a2) = lp(b1);
                let (a3, a4) = lp(b2);
                let path = ShapePath::new()
                    .move_to(t1, t2)
                    .line_to(a1, a2)
                    .line_to(a3, a4)
                    .close();
                scene.nodes.push(SceneNode::ShapeRect {
                    rect,
                    resolved: Shape::path(path).resolve(rect),
                    brush: Brush::Solid(arrow_color),
                });
            }))
    };

    let indicator: View = if refreshing || distance_fraction > 0.01 {
        let lift = theme().elevation.level2;
        Box(Modifier::new()
            .absolute()
            .inset(None, Some(Dp(disp_dp - 40.0)), None, None)
            .fill_max_width()
            .height(Dp(40.0))
            .align_items(AlignItems::CENTER)
            .justify_content(JustifyContent::CENTER)
            .hit_passthrough())
        .child(
            Box(Modifier::new()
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
                .content_alignment(Alignment::Center))
            .child(Box(Modifier::new().alpha(alpha)).child(glyph)),
        )
    } else {
        Box(Modifier::new())
    };

    let velocity_sample = remember_with_key(state.key("vel"), || {
        Cell::new(None::<(web_time::Instant, f32)>)
    });
    let move_sample = velocity_sample.clone();
    let on_move = move |e: PointerEvent| {
        move_sample.set(Some((web_time::Instant::now(), e.position.y)));
    };
    let up_state = state.clone();
    let up_sample = velocity_sample.clone();
    let release_cb = on_refresh.clone();
    let on_up = move |e: PointerEvent| {
        if e.kind != PointerKind::Mouse {
            let upward_flick = match up_sample.get() {
                Some((t0, y0)) => {
                    let dt = web_time::Instant::now()
                        .saturating_duration_since(t0)
                        .as_secs_f32();
                    dt > 0.001 && (e.position.y - y0) / dt < -30.0
                }
                None => false,
            };
            up_sample.set(None);
            if !upward_flick {
                let cb = release_cb.clone();
                up_state.on_release(move || cb());
            }
        }
    };

    Box(modifier
        .align_items(config.content_alignment)
        .clip_rect(
            Dp(-100_000.0),
            Dp(0.0),
            Dp(100_000.0),
            Dp(100_000.0),
            ClipOp::Intersect,
        )
        .on_pointer_move(on_move)
        .on_pointer_up(on_up))
    .child((content, indicator))
}
