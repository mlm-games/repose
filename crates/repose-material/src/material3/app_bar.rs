#![allow(non_snake_case)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use repose_core::NestedScrollConnection;
use repose_core::*;
use repose_ui::{Box, Column, Row, Text, TextStyle, ViewExt, ZStack, tint_content};

use super::*;

use super::util::lerp_color;
/// Color slots for [`TopAppBar`].
#[derive(Clone, Copy, Debug)]
pub struct TopAppBarColors {
    pub container_color: Color,
    pub scrolled_container_color: Color,
    pub navigation_icon_content_color: Color,
    pub scrolled_navigation_icon_content_color: Color,
    pub title_content_color: Color,
    pub scrolled_title_content_color: Color,
    pub subtitle_content_color: Color,
    pub scrolled_subtitle_content_color: Color,
    pub action_icon_content_color: Color,
    pub scrolled_action_icon_content_color: Color,
}

impl TopAppBarColors {
    pub fn container_color(&self, scroll_fraction: f32) -> Color {
        lerp_color(
            self.container_color,
            self.scrolled_container_color,
            Easing::FastOutLinearIn.interpolate(scroll_fraction.clamp(0.0, 1.0)),
        )
    }

    fn content_color(&self, plain: Color, scrolled: Color, scroll_fraction: f32) -> Color {
        lerp_color(
            plain,
            scrolled,
            Easing::FastOutLinearIn.interpolate(scroll_fraction.clamp(0.0, 1.0)),
        )
    }

    pub fn navigation_icon(&self, scroll_fraction: f32) -> Color {
        self.content_color(
            self.navigation_icon_content_color,
            self.scrolled_navigation_icon_content_color,
            scroll_fraction,
        )
    }

    pub fn title(&self, scroll_fraction: f32) -> Color {
        self.content_color(
            self.title_content_color,
            self.scrolled_title_content_color,
            scroll_fraction,
        )
    }

    pub fn subtitle(&self, scroll_fraction: f32) -> Color {
        self.content_color(
            self.subtitle_content_color,
            self.scrolled_subtitle_content_color,
            scroll_fraction,
        )
    }

    pub fn action_icon(&self, scroll_fraction: f32) -> Color {
        self.content_color(
            self.action_icon_content_color,
            self.scrolled_action_icon_content_color,
            scroll_fraction,
        )
    }
}

impl Default for TopAppBarColors {
    fn default() -> Self {
        Self {
            container_color: TopAppBarDefaults::container_color(),
            scrolled_container_color: TopAppBarDefaults::scrolled_container_color(),
            navigation_icon_content_color: TopAppBarDefaults::navigation_icon_content_color(),
            scrolled_navigation_icon_content_color:
                TopAppBarDefaults::navigation_icon_content_color(),
            title_content_color: TopAppBarDefaults::title_content_color(),
            scrolled_title_content_color: TopAppBarDefaults::title_content_color(),
            subtitle_content_color: TopAppBarDefaults::subtitle_content_color(),
            scrolled_subtitle_content_color: TopAppBarDefaults::subtitle_content_color(),
            action_icon_content_color: TopAppBarDefaults::action_icon_content_color(),
            scrolled_action_icon_content_color: TopAppBarDefaults::action_icon_content_color(),
        }
    }
}

/// Scroll response mode for [`TopAppBarScrollBehavior`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TopAppBarScrollMode {
    /// Always visible, no scroll response.
    Pinned,
    /// Collapses upward when scrolling down, expands as soon as scrolling up.
    EnterAlways,
    /// Collapses when scrolling down, but only expands once the nested content
    /// has been scrolled back to the very top. Used by medium/large bars.
    ExitUntilCollapsed,
}

/// Drives scroll-based collapsing/expanding of a TopAppBar.
///
/// Create one, pass its [`nested_scroll_connection`](TopAppBarScrollBehavior::nested_scroll_connection)
/// to a lazy list's [`set_nested_scroll_parent`] method, and either set the
/// resulting [`collapsed_offset`](TopAppBarScrollBehavior::collapsed_offset)
/// on the TopAppBar via [`TopAppBarConfig::scroll_offset`], or attach it via
/// [`TopAppBarConfig::scroll_behavior`] so the bar wires offset + color itself.
#[derive(Clone)]
pub struct TopAppBarScrollBehavior {
    pub collapsed_offset: Signal<f32>,
    pub overlapped: Signal<f32>,
    settle: Rc<RefCell<Option<AppBarSettle>>>,
    id: u64,
    pub height: f32,
    pub collapsed_height: f32,
    pub mode: TopAppBarScrollMode,
    _pending: Rc<Cell<f32>>,
}

struct AppBarSettle {
    decay: repose_core::animation::AnimatedValue<f32>,
    last_decay: f32,
    snap: Option<repose_core::animation::AnimatedValue<f32>>,
    max_collapse: f32,
    settled: Signal<f32>,
}

fn cancel_appbar_settle(settle: &Rc<RefCell<Option<AppBarSettle>>>) {
    *settle.borrow_mut() = None;
}

fn tick_appbar_settle(settle: &Rc<RefCell<Option<AppBarSettle>>>, off: &Signal<f32>) -> bool {
    let mut state = {
        let mut guard = settle.borrow_mut();
        let Some(state) = guard.take() else {
            return false;
        };
        state
    };
    let still = if state.snap.is_none() {
        let still_animating = state.decay.update_decay(0.95, 0.5);
        let value = *state.decay.get();
        let delta = value - state.last_decay;
        state.last_decay = value;
        let current = off.get();
        let new_offset = (current - delta).clamp(state.max_collapse, 0.0);
        off.set_neq(new_offset);
        let hit_limit = (new_offset - current + delta).abs() > 0.5;
        if !still_animating || hit_limit {
            let denom = (-state.max_collapse).max(f32::EPSILON);
            let fraction = (-new_offset / denom).clamp(0.0, 1.0);
            let target = if fraction < 0.5 {
                0.0
            } else {
                state.max_collapse
            };
            let mut snap =
                repose_core::animation::AnimatedValue::new(new_offset, theme().motion.fast_spatial);
            snap.set_target_with_velocity_value(target, -state.decay.current_velocity());
            state.snap = Some(snap);
        }
        true
    } else {
        let snap = state.snap.as_mut().unwrap();
        let still_animating = snap.update();
        let value = (*snap.get()).clamp(state.max_collapse, 0.0);
        off.set_neq(value);
        if !still_animating {
            state.settled.set_neq(value);
        }
        still_animating
    };
    if still {
        let mut guard = settle.borrow_mut();
        if guard.is_none() {
            *guard = Some(state);
        }
    }
    still
}

fn start_appbar_settle(
    off: Signal<f32>,
    settle: Rc<RefCell<Option<AppBarSettle>>>,
    id: u64,
    max_collapse: f32,
    velocity: f32,
) {
    if max_collapse >= 0.0 {
        return;
    }
    let fraction = (-off.get() / -max_collapse).clamp(0.0, 1.0);
    if fraction < 0.01 || fraction >= 1.0 {
        return;
    }
    let mut decay = repose_core::animation::AnimatedValue::new(0.0, theme().motion.default_effects);
    decay.set_target_with_velocity_value(1.0, velocity);
    *settle.borrow_mut() = Some(AppBarSettle {
        decay,
        last_decay: 0.0,
        snap: None,
        max_collapse,
        settled: off.clone(),
    });
    let settle_tick = settle.clone();
    let off_tick = off.clone();
    repose_core::animation_driver::register_tracked(
        format!("appbar_settle_{id}"),
        Rc::new(RefCell::new(move || {
            tick_appbar_settle(&settle_tick, &off_tick)
        })),
    );
    repose_core::request_frame();
}

impl std::fmt::Debug for TopAppBarScrollBehavior {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TopAppBarScrollBehavior")
            .field("offset", &self.offset())
            .field("height", &self.height)
            .field("collapsed_height", &self.collapsed_height)
            .field("mode", &self.mode)
            .finish()
    }
}

impl TopAppBarScrollBehavior {
    pub fn new(height: f32, collapsed_height: f32, mode: TopAppBarScrollMode) -> Self {
        Self {
            collapsed_offset: signal(0.0),
            overlapped: signal(0.0),
            settle: Rc::new(RefCell::new(None)),
            id: unique_component_id(),
            height,
            collapsed_height,
            mode,
            _pending: Rc::new(Cell::new(0.0)),
        }
    }

    /// Returns a [`NestedScrollConnection`] that collapses the bar on
    /// downward scroll and expands on upward scroll. `ExitUntilCollapsed`
    /// only expands once the nested content is back at the top.
    fn limit_offset(limit: f32, off: &Signal<f32>, value: f32) -> f32 {
        off.set_neq(value.clamp(limit, 0.0));
        off.get()
    }

    pub fn nested_scroll_connection(&self) -> NestedScrollConnection {
        let off = self.collapsed_offset.clone();
        let ov = self.overlapped.clone();
        let settle = self.settle.clone();
        let settle_id = self.id;
        let max_collapse = -(self.height - self.collapsed_height);
        let limit = max_collapse.min(0.0);
        let settle_on_fling = {
            let off = off.clone();
            let settle = settle.clone();
            let ov = ov.clone();
            move |available: Vec2| {
                if available.y < 0.0 {
                    ov.set_neq(0.0);
                }
                start_appbar_settle(
                    off.clone(),
                    settle.clone(),
                    settle_id,
                    max_collapse,
                    available.y,
                );
            }
        };

        match self.mode {
            TopAppBarScrollMode::Pinned => NestedScrollConnection::new()
                .on_post_fling({
                    let settle_on_fling = settle_on_fling.clone();
                    move |_consumed: Vec2, available: Vec2, _source| -> Vec2 {
                        settle_on_fling(available);
                        Vec2::ZERO
                    }
                })
                .on_pre_scroll({
                    let ov = ov.clone();
                    let settle = settle.clone();
                    move |d: Vec2, _source| -> Vec2 {
                        cancel_appbar_settle(&settle);
                        if d.y > 0.0 {
                            ov.set_neq((ov.get() + d.y).max(0.0));
                        }
                        Vec2::ZERO
                    }
                })
                .on_post_scroll({
                    let ov = ov.clone();
                    move |_consumed: Vec2, available: Vec2, _source| -> Vec2 {
                        if available.y < 0.0 {
                            ov.set_neq((ov.get() + available.y).max(0.0));
                        }
                        Vec2::ZERO
                    }
                }),
            TopAppBarScrollMode::EnterAlways => NestedScrollConnection::new()
                .on_pre_scroll({
                    let settle = settle.clone();
                    let off = off.clone();
                    move |d: Vec2, _source| -> Vec2 {
                        cancel_appbar_settle(&settle);
                        let before = off.get();
                        let after = Self::limit_offset(limit, &off, before - d.y);
                        Vec2 {
                            x: 0.0,
                            y: before - after,
                        }
                    }
                })
                .on_post_fling({
                    let settle_on_fling = settle_on_fling.clone();
                    move |_consumed: Vec2, available: Vec2, _source| -> Vec2 {
                        settle_on_fling(available);
                        Vec2::ZERO
                    }
                })
                .on_post_scroll({
                    let ov = ov.clone();
                    let off = off.clone();
                    move |consumed: Vec2, available: Vec2, _source| -> Vec2 {
                        if consumed.y > 0.0 {
                            ov.set_neq((ov.get() + consumed.y).max(0.0));
                        }
                        if available.y < 0.0 {
                            ov.set_neq((ov.get() + available.y).max(0.0));
                        }
                        let before = off.get();
                        let mut returned = 0.0;
                        if available.y < 0.0 || consumed.y < 0.0 {
                            Self::limit_offset(limit, &off, before - consumed.y);
                        } else if available.y > 0.0 {
                            let after = Self::limit_offset(limit, &off, before - available.y);
                            returned = before - after;
                        }
                        Vec2 {
                            x: 0.0,
                            y: returned,
                        }
                    }
                }),
            TopAppBarScrollMode::ExitUntilCollapsed => NestedScrollConnection::new()
                .on_pre_scroll({
                    let off = off.clone();
                    let settle = settle.clone();
                    move |d: Vec2, _source| -> Vec2 {
                        cancel_appbar_settle(&settle);
                        let before = off.get();
                        let after = Self::limit_offset(limit, &off, before - d.y.max(0.0));
                        Vec2 {
                            x: 0.0,
                            y: before - after,
                        }
                    }
                })
                .on_post_scroll({
                    let ov = ov.clone();
                    let off = off.clone();
                    move |consumed: Vec2, available: Vec2, _source| -> Vec2 {
                        if consumed.y > 0.0 {
                            ov.set_neq((ov.get() + consumed.y).max(0.0));
                        }
                        let before = off.get();
                        let mut returned = 0.0;
                        if available.y < 0.0 {
                            let after = Self::limit_offset(limit, &off, before - available.y);
                            returned = before - after;
                        } else if consumed.y < 0.0 {
                            Self::limit_offset(limit, &off, before - consumed.y);
                        }
                        Vec2 {
                            x: 0.0,
                            y: returned,
                        }
                    }
                })
                .on_post_fling({
                    let settle_on_fling = settle_on_fling.clone();
                    move |_consumed: Vec2, available: Vec2, _source| -> Vec2 {
                        settle_on_fling(available);
                        Vec2::ZERO
                    }
                }),
        }
    }
    /// Returns the current collapsed offset (0 = fully expanded, negative = collapsed).
    pub fn offset(&self) -> f32 {
        self.collapsed_offset.get()
    }

    /// Collapse progress in `0.0..=1.0` (`0` = expanded, `1` = fully collapsed).
    /// Drives the container color lerp so the scrolled color tracks the offset.
    pub fn collapsed_fraction(&self) -> f32 {
        let range = (self.height - self.collapsed_height).max(f32::EPSILON);
        ((-self.collapsed_offset.get()) / range).clamp(0.0, 1.0)
    }

    pub fn overlapped_fraction(&self) -> f32 {
        let range = (self.height - self.collapsed_height).max(0.0);
        if range <= f32::EPSILON {
            0.0
        } else {
            (self.overlapped.get() / range).clamp(0.0, 1.0)
        }
    }
}

/// Configuration for [`TopAppBar`].
#[derive(Clone, Debug)]
pub struct TopAppBarConfig {
    pub modifier: Modifier,
    pub colors: TopAppBarColors,
    pub height: Dp,
    /// Collapse progress in `0.0..=1.0` driving the container color lerp.
    /// Ignored when [`scroll_behavior`](TopAppBarConfig::scroll_behavior) is set.
    pub scroll_fraction: f32,
    /// Vertical translate offset (negative = collapsed upward).
    /// Ignored when [`scroll_behavior`](TopAppBarConfig::scroll_behavior) is set.
    pub scroll_offset: f32,
    /// Optional shared scroll behavior. When set, the bar reads
    /// [`TopAppBarScrollBehavior::offset`] and
    /// [`TopAppBarScrollBehavior::collapsed_fraction`] reactively itself,
    /// so translate and container color stay in sync without manual wiring.
    pub scroll_behavior: Option<Rc<TopAppBarScrollBehavior>>,
    /// Window insets to pad by. `None` (the default) reads the current
    /// window insets like Compose's `TopAppBarDefaults.windowInsets`
    /// (`systemBarsForVisualComponents` restricted to Horizontal + Top);
    /// `Some` overrides them.
    pub window_insets: Option<WindowInsets>,
    pub content_padding: PaddingValues,
    /// Expanded height of a Medium/Large bar (Compose `expandedHeight`).
    pub expanded_height: Option<Dp>,
    /// Collapsed height of a Medium/Large bar (Compose `collapsedHeight`).
    pub collapsed_height: Option<Dp>,
    /// Alignment of the expanded title row.
    pub expanded_title_alignment: Alignment,
}

/// System window insets for top app bar padding.
#[derive(Clone, Copy, Debug)]
pub struct WindowInsets {
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
}

impl Default for WindowInsets {
    fn default() -> Self {
        Self {
            top: 0.0,
            bottom: 0.0,
            left: 0.0,
            right: 0.0,
        }
    }
}

impl Default for TopAppBarConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            colors: TopAppBarColors::default(),
            height: TopAppBarDefaults::HEIGHT,
            scroll_fraction: 0.0,
            scroll_offset: 0.0,
            scroll_behavior: None,
            window_insets: None,
            content_padding: PaddingValues {
                left: Dp(4.0),
                right: Dp(4.0),
                top: Dp(0.0),
                bottom: Dp(0.0),
            },
            expanded_height: None,
            collapsed_height: None,
            expanded_title_alignment: Alignment::BottomStart,
        }
    }
}

fn top_app_bar_layout(
    title: View,
    subtitle: Option<View>,
    navigation_icon: Option<View>,
    actions: Vec<View>,
    config: TopAppBarConfig,
    centered: bool,
) -> View {
    let insets = config.window_insets.unwrap_or_else(|| {
        let current = repose_core::locals::window_insets();
        WindowInsets {
            top: current.top,
            bottom: 0.0,
            left: current.left,
            right: current.right,
        }
    });
    // When a behavior is attached, read its offset/fraction reactively so the
    // bar's translate and container color track collapse automatically.
    let (scroll_offset, scroll_fraction) = if let Some(ref sb) = config.scroll_behavior {
        let fraction = if sb.mode == TopAppBarScrollMode::Pinned {
            if sb.overlapped_fraction() > 0.01 {
                1.0
            } else {
                0.0
            }
        } else {
            sb.collapsed_fraction()
        };
        (sb.offset(), fraction)
    } else {
        (config.scroll_offset, config.scroll_fraction)
    };
    let bg = config.colors.container_color(scroll_fraction);
    let colors = config.colors;

    let mut root_m = Modifier::new()
        .fill_max_width()
        .min_height(config.height + Px(insets.top).to_dp())
        .background(bg)
        .translate(0.0, scroll_offset)
        .semantics(Semantics::new(Role::Container));
    // Dragging the bar itself collapses or expands it, like Compose's
    // draggable modifier on non-pinned top app bars.
    if let Some(behavior) = config.scroll_behavior.clone()
        && behavior.mode != TopAppBarScrollMode::Pinned
    {
        let off = behavior.collapsed_offset.clone();
        let settle = behavior.settle.clone();
        let settle_id = behavior.id;
        let max_collapse = -(behavior.height - behavior.collapsed_height).max(0.0);
        let drag_velocity = Rc::new(Cell::new(0.0f32));
        let drag_time = Rc::new(Cell::new(None::<web_time::Instant>));
        let velocity_track = drag_velocity.clone();
        let time_track = drag_time.clone();
        let drag_off = off.clone();
        let drag_settle = settle.clone();
        root_m = root_m.draggable_with_end(
            move |delta| {
                cancel_appbar_settle(&drag_settle);
                let now = web_time::Instant::now();
                if let Some(previous) = time_track.get() {
                    let dt = (now - previous).as_secs_f32().max(0.001);
                    velocity_track.set(delta.y / dt);
                }
                time_track.set(Some(now));
                let next = (drag_off.get() + delta.y).clamp(max_collapse, 0.0);
                drag_off.set_neq(next);
                request_frame();
            },
            move || {
                // Compose settles the bar to an end on release, using the
                // drag's velocity.
                start_appbar_settle(
                    off.clone(),
                    settle.clone(),
                    settle_id,
                    max_collapse,
                    drag_velocity.get(),
                );
            },
        );
    }

    let nav = navigation_icon
        .map(|icon| tint_content(icon, colors.navigation_icon(scroll_fraction)))
        .unwrap_or(Box(Modifier::new().width(Dp(8.0))));

    let actions_row = Row(Modifier::new()
        .align_items(AlignItems::CENTER)
        .flex_shrink(0.0))
    .child(
        actions
            .into_iter()
            .map(|a| tint_content(a.clone(), colors.action_icon(scroll_fraction)))
            .collect::<Vec<_>>(),
    );

    let title_width = if centered {
        Modifier::new()
    } else {
        Modifier::new().fill_max_width()
    };
    let title_slot = |mut content: View| {
        content.modifier.min_width.get_or_insert(Dp::ZERO);
        Box(title_width.clone()).child(content)
    };
    let title_column = Column(title_width.clone().content_alignment(Alignment::Center)).child({
        let mut children = vec![title_slot(repose_ui::tint_content(
            title,
            colors.title(scroll_fraction),
        ))];
        if let Some(subtitle) = subtitle {
            children.push(title_slot(repose_ui::tint_content(
                subtitle,
                colors.subtitle(scroll_fraction),
            )));
        }
        children
    });

    let content_padding = PaddingValues {
        left: config.content_padding.left + Px(insets.left).to_dp(),
        right: config.content_padding.right + Px(insets.right).to_dp(),
        top: config.content_padding.top + Px(insets.top).to_dp(),
        bottom: config.content_padding.bottom + Px(insets.bottom).to_dp(),
    };

    if centered {
        // True center alignment: nav/actions sit at the edges while the title
        // overlays the bar, centered across the FULL width (not the leftover
        // space between nav and actions), matching Compose's optical centering.
        // The overlay pins all four edges so it fills the bar height: the
        // title column's Center arrangement then centers vertically within
        // the bar, and pointer events pass through the bare Box (it registers
        // no hit region) to the nav/actions row beneath.
        let mut measurer = repose_ui::layout::LayoutEngine::new();
        let nav_w = Px(measurer
            .intrinsic_size(&nav, repose_ui::layout::IntrinsicSizeMode::MaxContent)
            .0)
        .to_dp();
        let actions_w = Px(measurer
            .intrinsic_size(
                &actions_row,
                repose_ui::layout::IntrinsicSizeMode::MaxContent,
            )
            .0)
        .to_dp();
        let start_px = content_padding.left.to_px().0 + nav_w.to_px().0;
        let end_px = content_padding.right.to_px().0 + actions_w.to_px().0;
        let title_natural_px = measurer
            .intrinsic_size(
                &title_column,
                repose_ui::layout::IntrinsicSizeMode::MaxContent,
            )
            .0;

        let rtl = locals::text_direction() == locals::TextDirection::Rtl;
        let nav_row = Row(Modifier::new()
            .fill_max_size()
            .align_items(AlignItems::CENTER)
            .padding_values(content_padding))
        .child((nav, Box(Modifier::new().weight(1.0)), actions_row));
        let title_for_layout = title_column;
        let overlay_pad = (content_padding.top, content_padding.bottom);
        let mut root = root_m.then(config.modifier);
        root.layout_content = Some(std::rc::Rc::new(move |viewport, _measure| {
            let bar_w = viewport.x.max(0.0);
            let title_max = (bar_w - start_px - end_px).max(0.0);
            let title_w = title_natural_px.min(title_max);
            // Physical bounds: the navigation slot is on the right in RTL.
            let (left_px, right_px) = if rtl {
                (end_px, start_px)
            } else {
                (start_px, end_px)
            };
            let title_x =
                ((bar_w - title_w) * 0.5).clamp(left_px, (bar_w - right_px - title_w).max(left_px));
            vec![
                nav_row.clone(),
                Box(Modifier::new()
                    .absolute()
                    .inset(
                        Some(Dp::ZERO),
                        Some(Dp::ZERO),
                        Some(Dp::ZERO),
                        Some(Dp::ZERO),
                    )
                    .fill_max_width()
                    .padding_values(PaddingValues {
                        left: Px(title_x.max(0.0)).to_dp(),
                        right: Dp::ZERO,
                        top: overlay_pad.0,
                        bottom: overlay_pad.1,
                    })
                    .justify_content(JustifyContent::FLEX_START)
                    .align_items(AlignItems::CENTER)
                    .hit_passthrough())
                .child(
                    Box(Modifier::new().max_width(Px(title_max).to_dp()))
                        .child(title_for_layout.clone()),
                ),
            ]
        }));
        ZStack(root)
    } else {
        Row(root_m
            .padding_values(content_padding)
            .align_items(AlignItems::CENTER)
            .then(config.modifier))
        .child((
            nav,
            Box(Modifier::new()
                .padding_values(PaddingValues {
                    left: Dp(4.0),
                    right: Dp(0.0),
                    top: Dp(0.0),
                    bottom: Dp(0.0),
                })
                .min_width(Dp::ZERO)
                .weight(1.0))
            .child(title_column),
            actions_row,
        ))
    }
}

/// M3 Top App Bar (small). Displays a title with optional navigation icon,
/// subtitle, and trailing action buttons.
pub fn TopAppBar(
    title: View,
    subtitle: Option<View>,
    navigation_icon: Option<View>,
    actions: Vec<View>,
    config: TopAppBarConfig,
) -> View {
    top_app_bar_layout(title, subtitle, navigation_icon, actions, config, false)
}

/// M3 Center-Aligned Top App Bar - same as TopAppBar but the title is truly
/// centered across the full bar width (nav/actions sit at the edges).
pub fn CenterAlignedTopAppBar(
    title: View,
    subtitle: Option<View>,
    navigation_icon: Option<View>,
    actions: Vec<View>,
    config: TopAppBarConfig,
) -> View {
    top_app_bar_layout(title, subtitle, navigation_icon, actions, config, true)
}

/// Title of a collapsing app bar: plain text or arbitrary content
/// (Compose's `title: @Composable () -> Unit` slot).
#[derive(Clone)]
pub enum AppBarTitle {
    Text(String),
    View(View),
}

impl From<String> for AppBarTitle {
    fn from(title: String) -> Self {
        Self::Text(title)
    }
}

impl From<&str> for AppBarTitle {
    fn from(title: &str) -> Self {
        Self::Text(title.to_string())
    }
}

impl From<View> for AppBarTitle {
    fn from(view: View) -> Self {
        Self::View(view)
    }
}

fn flexible_app_bar(
    title: AppBarTitle,
    small_title: Option<String>,
    expanded_subtitle: Option<View>,
    navigation_icon: Option<View>,
    actions: Vec<View>,
    config: TopAppBarConfig,
    expanded_height: Dp,
    expanded_title: Sp,
    collapsed_title: Sp,
    expanded_title_bottom_padding: Dp,
) -> View {
    let fraction = config
        .scroll_behavior
        .as_ref()
        .map(|sb| sb.collapsed_fraction())
        .unwrap_or(config.scroll_fraction)
        .clamp(0.0, 1.0);
    // Compose (MediumTopAppBarScrollBehavior): the expanded title row loses
    // `heightOffset` while the pinned row below it stays put, so the bar
    // shrinks by clipping the title away, not by translating a single row.
    let expanded_height = config.expanded_height.unwrap_or(expanded_height);
    let bar_height = config.collapsed_height.unwrap_or(TopAppBarDefaults::HEIGHT);
    let height = Dp(expanded_height.0 + (bar_height.0 - expanded_height.0) * fraction);
    let insets = config.window_insets.unwrap_or_else(|| {
        let current = repose_core::locals::window_insets();
        WindowInsets {
            top: current.top,
            bottom: 0.0,
            left: current.left,
            right: current.right,
        }
    });
    let top_inset = Px(insets.top).to_dp();
    let bg = config.colors.container_color(fraction);
    let colors = config.colors;
    let root_m = Modifier::new()
        .fill_max_width()
        .height(height + top_inset)
        .background(bg)
        .semantics(Semantics::new(Role::Container));

    let nav = navigation_icon
        .map(|icon| tint_content(icon, colors.navigation_icon(fraction)))
        .unwrap_or(Box(Modifier::new().width(Dp(8.0))));
    let actions_row = Row(Modifier::new()
        .align_items(AlignItems::CENTER)
        .flex_shrink(0.0))
    .child(
        actions
            .into_iter()
            .map(|a| tint_content(a, colors.action_icon(fraction)))
            .collect::<Vec<_>>(),
    );
    let content_padding = PaddingValues {
        left: config.content_padding.left + Px(insets.left).to_dp(),
        right: config.content_padding.right + Px(insets.right).to_dp(),
        top: Dp::ZERO,
        bottom: Dp::ZERO,
    };
    // Collapsed title fades in only once the expanded one is nearly gone,
    // matching Compose's accelerated fade.
    let collapsed_alpha = repose_core::animation::Easing::Custom(
        repose_core::animation::CubicBezier::new(0.8, 0.0, 0.8, 0.15),
    )
    .interpolate(fraction);

    let expanded_row_height = Dp((height.0 - bar_height.0).max(0.0));
    let expanded_title_row = Box(Modifier::new()
        .fill_max_width()
        .height(expanded_row_height)
        .padding_values(PaddingValues {
            left: content_padding.left,
            right: content_padding.right,
            top: Dp::ZERO,
            bottom: Dp(expanded_title_bottom_padding.0.min(expanded_row_height.0)),
        })
        .content_alignment(config.expanded_title_alignment))
    .child(
        Box(Modifier::new().alpha(1.0 - fraction)).child(Column(Modifier::new()).child((
            {
                let size = Sp(expanded_title.0 + (collapsed_title.0 - expanded_title.0) * fraction);
                match &title {
                    AppBarTitle::Text(text) => {
                        Text(text.clone()).size(size).color(colors.title(fraction))
                    }
                    AppBarTitle::View(view) => with_content_color(colors.title(fraction), || {
                        with_text_style(
                            repose_core::TextStyle {
                                font_size: size,
                                ..Default::default()
                            },
                            || view.clone(),
                        )
                    }),
                }
            },
            expanded_subtitle.unwrap_or_else(|| Box(Modifier::new())),
        ))),
    );

    let pinned_row = Row(Modifier::new()
        .fill_max_width()
        .height(bar_height)
        .padding_values(content_padding)
        .align_items(AlignItems::CENTER))
    .child((
        nav,
        Box(Modifier::new()
            .weight(1.0)
            .padding_values(PaddingValues {
                left: Dp(4.0),
                right: Dp(0.0),
                top: Dp(0.0),
                bottom: Dp(0.0),
            })
            .content_alignment(Alignment::CenterStart))
        .child(
            Box(Modifier::new().alpha(collapsed_alpha)).child(match &small_title {
                Some(small) => Text(small.clone())
                    .size(collapsed_title)
                    .color(colors.title(fraction)),
                None => match &title {
                    AppBarTitle::Text(text) => Text(text.clone())
                        .size(collapsed_title)
                        .color(colors.title(fraction)),
                    AppBarTitle::View(view) => with_content_color(colors.title(fraction), || {
                        with_text_style(
                            repose_core::TextStyle {
                                font_size: collapsed_title,
                                ..Default::default()
                            },
                            || view.clone(),
                        )
                    }),
                },
            }),
        ),
        actions_row,
    ));

    Column(
        root_m
            .clip_to_bounds()
            .padding_values(PaddingValues {
                left: Dp::ZERO,
                right: Dp::ZERO,
                top: top_inset,
                bottom: Dp::ZERO,
            })
            .justify_content(JustifyContent::FLEX_START)
            .then(config.modifier),
    )
    .child((pinned_row, expanded_title_row))
}

pub fn MediumTopAppBar(
    title: impl Into<AppBarTitle>,
    navigation_icon: Option<View>,
    actions: Vec<View>,
    config: TopAppBarConfig,
) -> View {
    flexible_app_bar(
        title.into(),
        None,
        None,
        navigation_icon,
        actions,
        config,
        Dp(112.0),
        Sp(24.0),
        Sp(22.0),
        Dp(24.0),
    )
}

/// Two-row top app bar: a large title row that collapses away above a pinned
/// row showing `small_title` (Compose `TwoRowsTopAppBar`).
pub fn TwoRowsTopAppBar(
    title: impl Into<AppBarTitle>,
    small_title: String,
    navigation_icon: Option<View>,
    actions: Vec<View>,
    config: TopAppBarConfig,
) -> View {
    flexible_app_bar(
        title.into(),
        Some(small_title),
        None,
        navigation_icon,
        actions,
        config,
        Dp(112.0),
        Sp(24.0),
        Sp(22.0),
        Dp(24.0),
    )
}

/// Expanded height of the medium flexible bar
/// (Compose `AppBarMediumFlexibleTokens.ContainerHeight` / `LargeContainerHeight`).
pub(crate) fn medium_flexible_height(has_subtitle: bool) -> Dp {
    if has_subtitle { Dp(136.0) } else { Dp(112.0) }
}

/// Expanded height of the large flexible bar
/// (Compose `AppBarLargeFlexibleTokens.ContainerHeight` / `LargeContainerHeight`).
pub(crate) fn large_flexible_height(has_subtitle: bool) -> Dp {
    if has_subtitle { Dp(152.0) } else { Dp(120.0) }
}

/// Medium flexible top app bar: the medium bar with an optional subtitle under
/// the expanded title (Compose `MediumFlexibleTopAppBar`).
pub fn MediumFlexibleTopAppBar(
    title: impl Into<AppBarTitle>,
    subtitle: Option<View>,
    navigation_icon: Option<View>,
    actions: Vec<View>,
    config: TopAppBarConfig,
) -> View {
    let height = medium_flexible_height(subtitle.is_some());
    flexible_app_bar(
        title.into(),
        None,
        subtitle,
        navigation_icon,
        actions,
        config,
        height,
        Sp(24.0),
        Sp(22.0),
        Dp(24.0),
    )
}

/// Large flexible top app bar (Compose `LargeFlexibleTopAppBar`).
pub fn LargeFlexibleTopAppBar(
    title: impl Into<AppBarTitle>,
    subtitle: Option<View>,
    navigation_icon: Option<View>,
    actions: Vec<View>,
    config: TopAppBarConfig,
) -> View {
    let height = large_flexible_height(subtitle.is_some());
    flexible_app_bar(
        title.into(),
        None,
        subtitle,
        navigation_icon,
        actions,
        config,
        height,
        Sp(28.0),
        Sp(22.0),
        Dp(28.0),
    )
}

pub fn LargeTopAppBar(
    title: impl Into<AppBarTitle>,
    navigation_icon: Option<View>,
    actions: Vec<View>,
    config: TopAppBarConfig,
) -> View {
    flexible_app_bar(
        title.into(),
        None,
        None,
        navigation_icon,
        actions,
        config,
        Dp(152.0),
        Sp(28.0),
        Sp(22.0),
        Dp(28.0),
    )
}

#[derive(Clone, Debug)]
pub struct FloatingToolbarConfig {
    pub modifier: Modifier,
    pub container_color: Color,
    pub content_color: Color,
    pub shape_radius: Dp,
    /// Height of the toolbar bar when expanded.
    pub height: Dp,
    /// Inner padding of the bar.
    pub content_padding: PaddingValues,
    /// Content color applied to the FAB slot.
    pub fab_content_color: Color,
}

impl FloatingToolbarConfig {
    /// Vibrant colour variant (Compose `vibrantFloatingToolbarColors`).
    pub fn vibrant() -> Self {
        Self {
            container_color: FloatingToolbarDefaults::vibrant_container_color(),
            content_color: FloatingToolbarDefaults::vibrant_content_color(),
            fab_content_color: FloatingToolbarDefaults::vibrant_fab_content_color(),
            ..Default::default()
        }
    }
}

impl Default for FloatingToolbarConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            container_color: FloatingToolbarDefaults::container_color(),
            content_color: FloatingToolbarDefaults::content_color(),
            shape_radius: FloatingToolbarDefaults::SHAPE_RADIUS,
            height: Dp(64.0),
            content_padding: PaddingValues {
                left: Dp(16.0),
                right: Dp(16.0),
                top: Dp(8.0),
                bottom: Dp(8.0),
            },
            fab_content_color: FloatingToolbarDefaults::content_color(),
        }
    }
}

/// M3 Expressive horizontal floating toolbar (Compose
/// `HorizontalFloatingToolbar`).
///
/// Collapsed, the bar shrinks toward its content and an optional FAB slides
/// in beside it; expanded, leading and trailing slots flank the content.
/// A collapsed toolbar never disappears entirely (Compose keeps the content
/// visible), and only the trailing slot is hidden.
/// Scroll/offset state of a floating toolbar (Compose `FloatingToolbarState`).
#[derive(Clone, Default)]
pub struct FloatingToolbarState {
    offset: Rc<Cell<f32>>,
    content_offset: Rc<Cell<f32>>,
    offset_limit: Rc<Cell<f32>>,
}

impl FloatingToolbarState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn offset(&self) -> f32 {
        self.offset.get()
    }

    pub fn content_offset(&self) -> f32 {
        self.content_offset.get()
    }

    pub fn offset_limit(&self) -> f32 {
        self.offset_limit.get()
    }

    pub fn set_offset(&self, value: f32) {
        self.offset.set(value);
    }

    pub fn set_content_offset(&self, value: f32) {
        self.content_offset.set(value);
    }

    pub fn set_offset_limit(&self, value: f32) {
        self.offset_limit.set(value);
    }

    /// Reveal fraction implied by the current offset.
    pub fn expanded_fraction(&self) -> f32 {
        let limit = self.offset_limit();
        if limit.abs() <= 1e-6 {
            1.0
        } else {
            (1.0 + self.offset() / limit).clamp(0.0, 1.0)
        }
    }
}

pub fn HorizontalFloatingToolbar(
    expanded: bool,
    fab: Option<View>,
    config: FloatingToolbarConfig,
    leading: Option<View>,
    content: View,
    trailing: Option<View>,
) -> View {
    let th = theme();
    let id = remember(unique_component_id);
    let reveal = repose_ui::anim::animate_f32(
        format!("floating-toolbar:{id}:reveal"),
        if expanded { 1.0 } else { 0.0 },
        th.motion.fast_spatial,
    )
    .clamp(0.0, 1.0);
    horizontal_floating_toolbar(reveal, fab, config, leading, content, trailing)
}

/// [`HorizontalFloatingToolbar`] whose reveal follows a hoisted
/// [`FloatingToolbarState`] instead of a boolean.
pub fn HorizontalFloatingToolbarWithState(
    state: Rc<FloatingToolbarState>,
    fab: Option<View>,
    config: FloatingToolbarConfig,
    leading: Option<View>,
    content: View,
    trailing: Option<View>,
) -> View {
    horizontal_floating_toolbar(
        state.expanded_fraction(),
        fab,
        config,
        leading,
        content,
        trailing,
    )
}

fn horizontal_floating_toolbar(
    reveal: f32,
    fab: Option<View>,
    config: FloatingToolbarConfig,
    leading: Option<View>,
    content: View,
    trailing: Option<View>,
) -> View {
    let reveal = reveal.clamp(0.0, 1.0);
    let gap = Dp(4.0 * (1.0 - reveal));
    let lead_alpha = reveal.clamp(0.0, 1.0);
    let trailing_alpha = reveal.clamp(0.0, 1.0);
    let fab_w = fab
        .as_ref()
        .map(|f| {
            let mut m = repose_ui::layout::LayoutEngine::new();
            Px(
                m.intrinsic_size(f, repose_ui::layout::IntrinsicSizeMode::MaxContent)
                    .0,
            )
            .to_dp()
        })
        .unwrap_or(Dp::ZERO);
    let fab_alpha = 1.0 - reveal;
    let shadow = Dp(FloatingToolbarDefaults::CONTAINER_COLLAPSED_ELEVATION.0
        + (FloatingToolbarDefaults::CONTAINER_EXPANDED_ELEVATION.0
            - FloatingToolbarDefaults::CONTAINER_COLLAPSED_ELEVATION.0)
            * reveal);

    let mut bar_children: Vec<View> = Vec::new();
    if let Some(lead) = leading.filter(|_| reveal > 0.01) {
        bar_children.push(Box(Modifier::new().alpha(lead_alpha)).child(lead));
        bar_children.push(Box(Modifier::new().width(Dp(4.0) * reveal)));
    }
    bar_children.push(
        Box(Modifier::new().padding_values(PaddingValues {
            left: Dp(8.0),
            right: Dp(8.0),
            top: Dp(0.0),
            bottom: Dp(0.0),
        }))
        .child(content),
    );
    if let Some(trail) = trailing.filter(|_| reveal > 0.01) {
        bar_children.push(Box(Modifier::new().width(Dp(4.0) * reveal)));
        bar_children.push(Box(Modifier::new().alpha(trailing_alpha)).child(trail));
    }

    let bar = Row(Modifier::new()
        .height(config.height)
        .background(config.container_color)
        .clip_rounded(config.shape_radius)
        .shadow(shadow, shadow * 0.5)
        .shadow_rounded(config.shape_radius)
        .padding_values(config.content_padding)
        .align_items(AlignItems::CENTER))
    .with_children(bar_children);

    let mut row_children: Vec<View> = vec![repose_ui::tint_content(bar, config.content_color)];
    if let Some(fab) = fab.filter(|_| reveal < 0.99) {
        let fab_scale = 0.6 + 0.4 * (1.0 - reveal);
        row_children.push(
            Box(Modifier::new()
                .width(fab_w + gap)
                .alpha(fab_alpha)
                .scale(fab_scale)
                .align_items(AlignItems::CENTER)
                .justify_content(JustifyContent::CENTER))
            .child(repose_ui::tint_content(fab, config.fab_content_color)),
        );
    }
    Box(config.modifier).child(
        Row(Modifier::new()
            .align_items(AlignItems::CENTER)
            .justify_content(JustifyContent::CENTER))
        .with_children(row_children),
    )
}

/// FAB for a vibrant floating toolbar (Compose
/// `FloatingToolbarDefaults.VibrantFloatingActionButton`).
pub fn VibrantFloatingActionButton(
    icon: View,
    on_click: impl Fn() + 'static,
    modifier: Modifier,
) -> View {
    FAB(
        icon,
        on_click,
        FABConfig {
            modifier,
            container_color: FloatingToolbarDefaults::vibrant_fab_container_color(),
            content_color: FloatingToolbarDefaults::vibrant_fab_content_color(),
            ..FABConfig::default()
        },
    )
}

/// Older two-slot floating toolbar entry point, kept for source compatibility.
pub fn FloatingToolbar(expanded: bool, content: View, config: FloatingToolbarConfig) -> View {
    HorizontalFloatingToolbar(expanded, None, config, None, content, None)
}

/// M3 Expressive vertical floating toolbar (Compose
/// `VerticalFloatingToolbar`): a pill-wide column that keeps the main content
/// visible and reveals leading/trailing items above and below it.
pub fn VerticalFloatingToolbar(
    expanded: bool,
    fab: Option<View>,
    config: FloatingToolbarConfig,
    leading: Option<View>,
    content: View,
    trailing: Option<View>,
) -> View {
    let th = theme();
    let id = remember(unique_component_id);
    let reveal = repose_ui::anim::animate_f32(
        format!("floating-toolbar-v:{id}:reveal"),
        if expanded { 1.0 } else { 0.0 },
        th.motion.fast_spatial,
    )
    .clamp(0.0, 1.0);
    let shadow = Dp(FloatingToolbarDefaults::CONTAINER_COLLAPSED_ELEVATION.0
        + (FloatingToolbarDefaults::CONTAINER_EXPANDED_ELEVATION.0
            - FloatingToolbarDefaults::CONTAINER_COLLAPSED_ELEVATION.0)
            * reveal);
    let mut col_children: Vec<View> = Vec::new();
    if let Some(lead) = leading.filter(|_| reveal > 0.01) {
        col_children.push(Box(Modifier::new().alpha(reveal)).child(lead));
        col_children.push(Box(Modifier::new().height(Dp(4.0) * reveal)));
    }
    col_children.push(content);
    if let Some(trail) = trailing.filter(|_| reveal > 0.01) {
        col_children.push(Box(Modifier::new().height(Dp(4.0) * reveal)));
        col_children.push(Box(Modifier::new().alpha(reveal)).child(trail));
    }
    let bar = Column(
        Modifier::new()
            .width(Dp(64.0))
            .background(config.container_color)
            .clip_rounded(config.shape_radius)
            .shadow(shadow, shadow * 0.5)
            .shadow_rounded(config.shape_radius)
            .padding_values(PaddingValues {
                left: Dp(8.0),
                right: Dp(8.0),
                top: Dp(16.0),
                bottom: Dp(16.0),
            })
            .align_items(AlignItems::CENTER),
    )
    .with_children(col_children);

    let mut col: Vec<View> = Vec::new();
    let mut fab_view = fab.filter(|_| reveal < 0.99);
    if fab_view.is_some() {
        col.push(Box(Modifier::new().height(Dp(8.0) * (1.0 - reveal))));
    }
    col.push(repose_ui::tint_content(bar, config.content_color));
    if let Some(f) = fab_view.take() {
        col.push(Box(Modifier::new().height(Dp(8.0) * (1.0 - reveal))));
        col.push(Box(Modifier::new().alpha(1.0 - reveal)).child(f));
    }
    Box(config.modifier).child(
        Column(
            Modifier::new()
                .align_items(AlignItems::CENTER)
                .justify_content(JustifyContent::CENTER),
        )
        .with_children(col),
    )
}

/// Configuration for [`BottomAppBar`].
#[derive(Clone)]
/// Scroll-driven collapse state of a bottom app bar
/// (Compose `BottomAppBarState`).
pub struct BottomAppBarState {
    /// Offset in `height_offset_limit..=0`; `0` is expanded.
    pub height_offset: Signal<f32>,
    /// Limit of [`height_offset`](Self::height_offset), the negative bar height.
    pub height_offset_limit: Signal<f32>,
    /// Offset applied to the bar content.
    pub content_offset: Signal<f32>,
}

impl BottomAppBarState {
    pub fn new() -> Rc<Self> {
        Rc::new(Self {
            height_offset: signal(0.0),
            height_offset_limit: signal(0.0),
            content_offset: signal(0.0),
        })
    }

    /// `0` expanded, `1` fully collapsed.
    pub fn collapsed_fraction(&self) -> f32 {
        let limit = self.height_offset_limit.get();
        if limit.abs() < 1e-3 {
            0.0
        } else {
            (self.height_offset.get() / limit).clamp(0.0, 1.0)
        }
    }
}

/// Scroll behavior attached to a bottom app bar
/// (Compose `BottomAppBarScrollBehavior`).
impl std::fmt::Debug for BottomAppBarState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BottomAppBarState(..)")
    }
}

impl std::fmt::Debug for BottomAppBarScrollBehavior {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BottomAppBarScrollBehavior(..)")
    }
}

#[derive(Clone)]
pub struct BottomAppBarScrollBehavior {
    pub state: Rc<BottomAppBarState>,
    /// A pinned bar only settles; it never hides.
    pub is_pinned: bool,
}

impl BottomAppBarScrollBehavior {
    pub fn new(state: Rc<BottomAppBarState>) -> Rc<Self> {
        Rc::new(Self {
            state,
            is_pinned: false,
        })
    }

    pub fn pinned(state: Rc<BottomAppBarState>) -> Rc<Self> {
        Rc::new(Self {
            state,
            is_pinned: true,
        })
    }

    pub fn nested_scroll_connection(&self) -> NestedScrollConnection {
        let st = self.state.clone();
        let fling_state = self.state.clone();
        let pinned = self.is_pinned;
        NestedScrollConnection::new()
            .on_pre_scroll(move |available: Vec2, source: NestedScrollSource| -> Vec2 {
                if source != NestedScrollSource::UserInput || available.y == 0.0 {
                    return Vec2::ZERO;
                }
                let limit = st.height_offset_limit.get();
                if limit >= 0.0 {
                    return Vec2::ZERO;
                }
                let current = st.height_offset.get();
                let next = (current + available.y).clamp(limit, 0.0);
                let consumed = next - current;
                if consumed.abs() > 0.0 {
                    st.height_offset.set_neq(next);
                    st.content_offset.set_neq(next);
                    repose_core::request_frame();
                }
                Vec2 {
                    x: 0.0,
                    y: consumed,
                }
            })
            .on_pre_fling(
                move |available: Vec2, _source: NestedScrollSource| -> Vec2 {
                    if pinned {
                        return Vec2::ZERO;
                    }
                    let limit = fling_state.height_offset_limit.get();
                    let current = fling_state.height_offset.get();
                    let target = if available.y < 0.0 { limit } else { 0.0 };
                    if (current - target).abs() > 0.5 {
                        fling_state.height_offset.set_neq(target);
                        fling_state.content_offset.set_neq(target);
                        repose_core::request_frame();
                    }
                    Vec2::ZERO
                },
            )
    }
}

pub struct BottomAppBarConfig {
    pub modifier: Modifier,
    pub container_color: Color,
    pub content_color: Color,
    pub tonal_elevation: Dp,
    pub height: Dp,
    pub content_padding: PaddingValues,
    /// Align the actions to the end instead of the start.
    pub actions_at_end: bool,
    /// Optional FAB embedded at the end of the bar (Compose
    /// `floatingActionButton`).
    pub floating_action_button: Option<View>,
    /// Drives the bar's collapse as the content scrolls
    /// (Compose `scrollBehavior`).
    pub scroll_behavior: Option<Rc<BottomAppBarScrollBehavior>>,
    pub window_insets: Option<WindowInsets>,
}

impl Default for BottomAppBarConfig {
    fn default() -> Self {
        let th = theme();
        Self {
            modifier: Modifier::new(),
            container_color: th.surface_container,
            content_color: th.on_surface_variant,
            tonal_elevation: Dp(3.0),
            height: Dp(80.0),
            content_padding: PaddingValues {
                left: Dp(16.0),
                right: Dp(16.0),
                top: Dp(0.0),
                bottom: Dp(0.0),
            },
            actions_at_end: false,
            floating_action_button: None,
            scroll_behavior: None,
            window_insets: None,
        }
    }
}

/// M3 `BottomAppBar`: a bottom bar with a FAB cut-out and action row.
pub fn BottomAppBar(actions: Vec<View>, config: BottomAppBarConfig) -> View {
    let th = theme();
    let insets = config.window_insets.unwrap_or_else(|| {
        let current = repose_core::locals::window_insets();
        WindowInsets {
            top: 0.0,
            bottom: current.bottom,
            left: current.left,
            right: current.right,
        }
    });
    let actions_row = Row(Modifier::new()
        .weight(1.0)
        .height(config.height)
        .padding_values(config.content_padding)
        .align_items(AlignItems::CENTER)
        .justify_content(if config.actions_at_end {
            JustifyContent::FLEX_END
        } else {
            JustifyContent::FLEX_START
        }))
    .child(
        actions
            .into_iter()
            .map(|a| repose_ui::tint_content(a, config.content_color))
            .collect::<Vec<_>>(),
    );
    let fab_slot = config.floating_action_button.clone().map(|fab| {
        Box(Modifier::new()
            .fill_max_height()
            .padding_values(PaddingValues {
                left: Dp::ZERO,
                right: Dp(16.0),
                top: Dp(16.0),
                bottom: Dp::ZERO,
            })
            .align_items(AlignItems::START))
        .child(fab)
    });
    let bar_row = Row(Modifier::new()
        .fill_max_width()
        .height(config.height)
        .align_items(AlignItems::CENTER))
    .child((actions_row, fab_slot.unwrap_or(Box(Modifier::new()))));
    let mut m = Modifier::new()
        .fill_max_width()
        .height(config.height + Px(insets.bottom).to_dp())
        .background(config.container_color)
        .padding_values(PaddingValues {
            left: Px(insets.left).to_dp(),
            right: Px(insets.right).to_dp(),
            top: Dp::ZERO,
            bottom: Dp::ZERO,
        })
        .then(config.modifier);
    m = super::util::apply_tonal_elevation(m, config.tonal_elevation, config.container_color);
    if let Some(behavior) = config.scroll_behavior.clone() {
        let st = behavior.state.clone();
        m = m.on_size_changed(move |size| {
            let limit = -size.y.max(0.0);
            if (st.height_offset_limit.get() - limit).abs() > 0.5 {
                st.height_offset_limit.set_neq(limit);
                repose_core::request_frame();
            }
        });
        let off = behavior.state.height_offset.get();
        m = m
            .translate(0.0, -off)
            .nested_scroll(behavior.nested_scroll_connection());
    }
    let _ = th;
    Column(m.justify_content(JustifyContent::FLEX_END))
        .child(bar_row)
        .child(Box(Modifier::new().height(Px(insets.bottom).to_dp())))
}

/// M3 Expressive `FlexibleBottomAppBar`: a bottom app bar that collapses with
/// the content scroll via its [`BottomAppBarScrollBehavior`].
pub fn FlexibleBottomAppBar(
    actions: Vec<View>,
    config: BottomAppBarConfig,
    behavior: Rc<BottomAppBarScrollBehavior>,
) -> View {
    let mut config = config;
    config.scroll_behavior = Some(behavior);
    BottomAppBar(actions, config)
}

/// M3 Expressive `AppBarRow`: a horizontal row of app-bar actions that
/// collapses items past `max_item_count` into an overflow menu.
pub fn AppBarRow(modifier: Modifier, items: Vec<View>, max_item_count: usize) -> View {
    if items.len() <= max_item_count || max_item_count == 0 {
        return Row(modifier.align_items(AlignItems::CENTER).gap(Dp(4.0))).with_children(items);
    }
    let visible_count = max_item_count.saturating_sub(1);
    let mut visible: Vec<View> = items[..visible_count].to_vec();
    let hidden: Vec<DropdownMenuEntry> = items[visible_count..]
        .iter()
        .map(|v| DropdownMenuEntry::Custom(v.clone()))
        .collect();
    let menu_state: Rc<MenuState> = remember(MenuState::new);
    let trigger = super::IconButton(
        crate::Icon(crate::Symbol::new("more_horiz", '\u{E5D3}')),
        {
            let menu = menu_state.clone();
            move || menu.open()
        },
        super::IconButtonConfig::default(),
    );
    visible.push(DropdownMenu(
        menu_state,
        Modifier::new(),
        trigger,
        hidden,
        DropdownMenuConfig::default(),
    ));
    Row(modifier.align_items(AlignItems::CENTER).gap(Dp(4.0))).with_children(visible)
}

/// M3 Expressive `AppBarColumn`: a vertical stack of app-bar items that
/// collapses the ones past `max_item_count` into an overflow menu.
pub fn AppBarColumn(modifier: Modifier, items: Vec<View>, max_item_count: usize) -> View {
    if items.len() <= max_item_count || max_item_count == 0 {
        return Column(modifier.align_items(AlignItems::CENTER).gap(Dp(4.0))).with_children(items);
    }
    let visible_count = max_item_count.saturating_sub(1);
    let mut visible: Vec<View> = items[..visible_count].to_vec();
    let hidden: Vec<DropdownMenuEntry> = items[visible_count..]
        .iter()
        .map(|v| DropdownMenuEntry::Custom(v.clone()))
        .collect();
    let menu_state: Rc<MenuState> = remember(MenuState::new);
    let trigger = super::IconButton(
        crate::Icon(crate::Symbol::new("more_vert", '\u{E5D4}')),
        {
            let menu = menu_state.clone();
            move || menu.open()
        },
        super::IconButtonConfig::default(),
    );
    visible.push(DropdownMenu(
        menu_state,
        Modifier::new(),
        trigger,
        hidden,
        DropdownMenuConfig::default(),
    ));
    Column(modifier.align_items(AlignItems::CENTER).gap(Dp(4.0))).with_children(visible)
}

#[cfg(test)]
mod title_slot_tests {
    use super::*;
    use repose_core::runtime::ComposeGuard;
    use repose_core::scope::Scope;
    use repose_ui::layout::LayoutEngine;

    #[test]
    fn animated_title_stays_centered_while_both_states_are_present() {
        use repose_ui::anim_ext::AnimatedContent;
        use repose_ui_test::UiTest;

        let open = Rc::new(Cell::new(false));
        let read = open.clone();
        let ui = UiTest::new((412, 200), move || {
            let title = AnimatedContent(
                read.get(),
                |searching| {
                    Box(Modifier::new()
                        .fill_max_width()
                        .height(Dp(48.0))
                        .align_items(AlignItems::CENTER))
                    .child(Text(if searching { "Search" } else { "Settings" }).size(Sp(20.0)))
                },
                Default::default(),
            );
            Column(Modifier::new().fill_max_size()).child(TopAppBar(
                title,
                None,
                None,
                vec![],
                Default::default(),
            ))
        });
        ui.advance_until_idle();
        let mut frame_no = 0;
        for value in [true, false] {
            open.set(value);
            ui.pump();
            for frame in ui.advance_frames(24) {
                frame_no += 1;
                for node in &frame.scene.nodes {
                    if let SceneNode::Text { rect, text, .. } = node {
                        let center = rect.y + rect.h / 2.0;
                        assert!(
                            (center - 32.0).abs() <= 1.0,
                            "value={value} frame={frame_no} {text} at {center} rect={rect:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn title_ellipsizes_before_the_actions_in_a_narrow_bar() {
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        scope.run(|| {
            let title = Text("Rooms")
                .size(Sp(22.0))
                .max_lines(1)
                .overflow_ellipsize();
            let actions = (0..5)
                .map(|_| Box(Modifier::new().size(Dp(48.0), Dp(48.0))))
                .collect();
            let view = TopAppBar(title, None, None, actions, Default::default());
            let mut layout = LayoutEngine::new();
            let (scene, _, _) = layout.layout_frame(
                &view,
                (300, 64),
                &std::collections::HashMap::new(),
                &repose_ui::Interactions::default(),
                None,
            );
            let title = scene.nodes.iter().find_map(|node| match node {
                SceneNode::Text { text, .. } => Some(text.as_ref()),
                _ => None,
            });
            assert!(title.is_some_and(|text| text.ends_with('…')), "{title:?}");

            let (scene, _, _) = layout.layout_frame(
                &view,
                (255, 64),
                &std::collections::HashMap::new(),
                &repose_ui::Interactions::default(),
                None,
            );
            assert!(!scene.nodes.iter().any(|node| matches!(
                node,
                SceneNode::Text { text, .. } if !text.is_empty()
            )));
        });
        drop(guard);
        scope.dispose();
    }

    #[test]
    fn a_collapsing_bar_can_host_a_title_view() {
        let marker = Color::from_rgb(0, 255, 0);
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        let painted = scope.run(|| {
            let view = MediumTopAppBar(
                Box(Modifier::new().size(Dp(30.0), Dp(10.0)).background(marker)),
                None,
                vec![],
                TopAppBarConfig::default(),
            );
            let mut engine = LayoutEngine::new();
            let (scene, _, _) = engine.layout_frame(
                &view,
                (400, 300),
                &std::collections::HashMap::new(),
                &repose_ui::Interactions::default(),
                None,
            );
            scene.nodes.iter().any(|node| {
                matches!(node, SceneNode::Rect { brush: Brush::Solid(color), .. } if *color == marker)
            })
        });
        drop(guard);
        scope.dispose();
        assert!(painted, "the title slot content is painted");
    }

    #[test]
    fn vibrant_toolbar_uses_the_vibrant_roles() {
        let config = FloatingToolbarConfig::vibrant();
        assert_eq!(config.container_color, theme().primary_container);
        assert_eq!(config.content_color, theme().on_primary_container);
        assert_eq!(config.fab_content_color, theme().on_tertiary_container);
    }

    #[test]
    fn releasing_a_drag_settles_the_bar() {
        use repose_ui_test::UiTest;

        let behavior = Rc::new(TopAppBarScrollBehavior::new(
            112.0,
            64.0,
            TopAppBarScrollMode::ExitUntilCollapsed,
        ));
        let read = behavior.clone();
        let ui = UiTest::new((400, 400), move || {
            Column(Modifier::new().fill_max_size()).child((
                TopAppBar(
                    Text("Title"),
                    None,
                    None,
                    vec![],
                    TopAppBarConfig {
                        scroll_behavior: Some(behavior.clone()),
                        ..Default::default()
                    },
                ),
                Box(Modifier::new().fill_max_size()),
            ))
        });
        ui.advance_frames(2);
        let frame = ui.frame();
        let bar = frame
            .hit_regions
            .iter()
            .find(|hit| hit.on_pointer_down.is_some() && hit.on_pointer_up.is_some())
            .expect("the bar is draggable");
        let down = bar.on_pointer_down.clone().unwrap();
        let moved = bar.on_pointer_move.clone().unwrap();
        let up = bar.on_pointer_up.clone().unwrap();
        let event = |kind: PointerEventKind, y: f32| {
            PointerEvent::new(
                PointerId(0),
                PointerKind::Mouse,
                kind,
                Vec2 { x: 380.0, y },
                1.0,
                Modifiers::default(),
            )
        };
        down(event(PointerEventKind::Down(PointerButton::Primary), 90.0));
        // 30px into the 48px collapse: past halfway, so it settles collapsed.
        moved(event(PointerEventKind::Move, 60.0));
        up(event(PointerEventKind::Up(PointerButton::Primary), 60.0));
        ui.advance_until_idle();
        assert_eq!(read.offset(), -48.0, "the bar settles fully collapsed");
    }

    #[test]
    fn flexible_bar_heights_match_the_tokens() {
        assert_eq!(medium_flexible_height(false), Dp(112.0));
        assert_eq!(medium_flexible_height(true), Dp(136.0));
        assert_eq!(large_flexible_height(false), Dp(120.0));
        assert_eq!(large_flexible_height(true), Dp(152.0));
    }

    #[test]
    fn custom_title_can_fill_the_remaining_width() {
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        scope.run(|| {
            let marker = Color::from_rgb(255, 0, 127);
            let title = Row(Modifier::new().fill_max_width()).child((
                Box(Modifier::new().weight(1.0)),
                Box(Modifier::new().size(Dp(40.0), Dp(20.0)).background(marker)),
            ));
            let view = TopAppBar(title, None, None, vec![], Default::default());
            let (scene, _, _) = LayoutEngine::new().layout_frame(
                &view,
                (800, 64),
                &std::collections::HashMap::new(),
                &repose_ui::Interactions::default(),
                None,
            );
            let trailing = scene.nodes.iter().find_map(|node| match node {
                SceneNode::Rect {
                    rect,
                    brush: Brush::Solid(color),
                    ..
                } if *color == marker => Some(rect.x + rect.w),
                _ => None,
            });
            assert_eq!(trailing, Some(796.0));
        });
        drop(guard);
        scope.dispose();
    }
}
