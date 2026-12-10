#![allow(non_snake_case)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use repose_core::NestedScrollConnection;
use repose_core::*;
use repose_ui::{Box, Column, Row, Text, TextStyle, ViewExt, ZStack};

use super::*;

use super::util::lerp_color;
/// Color slots for [`TopAppBar`].
#[derive(Clone, Copy, Debug)]
pub struct TopAppBarColors {
    pub container_color: Color,
    pub scrolled_container_color: Color,
    pub navigation_icon_content_color: Color,
    pub title_content_color: Color,
    pub subtitle_content_color: Color,
    pub action_icon_content_color: Color,
}

impl TopAppBarColors {
    pub fn container_color(&self, scroll_fraction: f32) -> Color {
        if scroll_fraction > 0.01 {
            self.scrolled_container_color
        } else {
            self.container_color
        }
    }
}

impl Default for TopAppBarColors {
    fn default() -> Self {
        Self {
            container_color: TopAppBarDefaults::container_color(),
            scrolled_container_color: TopAppBarDefaults::scrolled_container_color(),
            navigation_icon_content_color: TopAppBarDefaults::navigation_icon_content_color(),
            title_content_color: TopAppBarDefaults::title_content_color(),
            subtitle_content_color: TopAppBarDefaults::subtitle_content_color(),
            action_icon_content_color: TopAppBarDefaults::action_icon_content_color(),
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
}

fn appbar_settle_spec() -> repose_core::animation::AnimationSpec {
    repose_core::animation::AnimationSpec::spring(repose_core::animation::SpringSpec::new(
        1.0, 1600.0,
    ))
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
        off.set(new_offset);
        repose_core::request_frame();
        let hit_limit = (new_offset - current + delta).abs() > 0.5;
        if !still_animating || hit_limit {
            let fraction = (-new_offset / -state.max_collapse.max(f32::EPSILON)).clamp(0.0, 1.0);
            let target = if fraction < 0.5 {
                0.0
            } else {
                state.max_collapse
            };
            let mut snap =
                repose_core::animation::AnimatedValue::new(new_offset, appbar_settle_spec());
            snap.set_target(target);
            state.snap = Some(snap);
        }
        true
    } else {
        let snap = state.snap.as_mut().unwrap();
        let still_animating = snap.update();
        let value = (*snap.get()).clamp(state.max_collapse, 0.0);
        off.set(value);
        repose_core::request_frame();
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
    let mut decay = repose_core::animation::AnimatedValue::new(0.0, appbar_settle_spec());
    if velocity.abs() > 1.0 {
        decay.set_target_with_velocity(1.0, velocity);
    }
    *settle.borrow_mut() = Some(AppBarSettle {
        decay,
        last_decay: 0.0,
        snap: None,
        max_collapse,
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
    pub fn nested_scroll_connection(&self) -> NestedScrollConnection {
        let off = self.collapsed_offset.clone();
        let ov = self.overlapped.clone();
        let settle = self.settle.clone();
        let settle_id = self.id;
        let max_collapse = -(self.height - self.collapsed_height);
        let settle_on_fling = {
            let off = off.clone();
            let settle = settle.clone();
            move |available: Vec2| {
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
                            ov.set((ov.get() + d.y).max(0.0));
                            repose_core::request_frame();
                        }
                        Vec2::ZERO
                    }
                })
                .on_post_scroll(move |_consumed: Vec2, available: Vec2, _source| -> Vec2 {
                    if available.y < 0.0 {
                        ov.set((ov.get() + available.y).max(0.0));
                        repose_core::request_frame();
                    }
                    Vec2::ZERO
                }),
            TopAppBarScrollMode::EnterAlways => {
                NestedScrollConnection::new()
                    .on_pre_scroll({
                        let settle = settle.clone();
                        move |d: Vec2, _source| -> Vec2 {
                            cancel_appbar_settle(&settle);
                            let mut consumed = Vec2::ZERO;
                            let current = off.get();
                            if d.y > 0.0 {
                                // Scrolling down -> collapse bar
                                if current > max_collapse {
                                    let consume = d.y.min(current - max_collapse);
                                    off.set(current - consume);
                                    consumed.y = consume;
                                }
                            } else if current < 0.0 {
                                // Scrolling up -> expand bar
                                let consume = (-d.y).min(-current);
                                off.set(current + consume);
                                consumed.y = consume;
                            }
                            if consumed.y != 0.0 {
                                repose_core::request_frame();
                            }
                            consumed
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
                        move |consumed: Vec2, available: Vec2, _source| -> Vec2 {
                            let mut changed = false;
                            if consumed.y > 0.0 {
                                ov.set((ov.get() + consumed.y).max(0.0));
                                changed = true;
                            }
                            if available.y < 0.0 {
                                ov.set((ov.get() + available.y).max(0.0));
                                changed = true;
                            }
                            if changed {
                                repose_core::request_frame();
                            }
                            Vec2::ZERO
                        }
                    })
            }
            TopAppBarScrollMode::ExitUntilCollapsed => NestedScrollConnection::new()
                .on_pre_scroll({
                    let off = off.clone();
                    let settle = settle.clone();
                    move |d: Vec2, _source| -> Vec2 {
                        cancel_appbar_settle(&settle);
                        let mut consumed = Vec2::ZERO;
                        if d.y > 0.0 {
                            // Scrolling down -> collapse bar
                            let current = off.get();
                            if current > max_collapse {
                                let consume = d.y.min(current - max_collapse);
                                off.set(current - consume);
                                consumed.y = consume;
                                repose_core::request_frame();
                            }
                        }
                        consumed
                    }
                })
                .on_post_scroll({
                    let ov = ov.clone();
                    move |consumed: Vec2, available: Vec2, _source| -> Vec2 {
                        if consumed.y > 0.0 {
                            ov.set((ov.get() + consumed.y).max(0.0));
                            repose_core::request_frame();
                        }
                        // Upward scroll leftover means the content is at the top,
                        // so the bar may expand.
                        let mut expanded = Vec2::ZERO;
                        if available.y < 0.0 {
                            let current = off.get();
                            if current < 0.0 {
                                let consume = (-available.y).min(-current);
                                off.set(current + consume);
                                expanded.y = consume;
                                repose_core::request_frame();
                            }
                        }
                        if available.y < 0.0 {
                            ov.set((ov.get() + available.y).max(0.0));
                            repose_core::request_frame();
                        }
                        expanded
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
        if self.overlapped.get() > 0.01 * self.height.max(f32::EPSILON) {
            return 1.0;
        }
        let range = (self.height - self.collapsed_height).max(f32::EPSILON);
        ((-self.collapsed_offset.get()) / range).clamp(0.0, 1.0)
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
        (sb.offset(), sb.collapsed_fraction())
    } else {
        (config.scroll_offset, config.scroll_fraction)
    };
    let bg = config.colors.container_color(scroll_fraction);
    let colors = config.colors;

    let root_m = Modifier::new()
        .fill_max_width()
        .min_height(config.height + Px(insets.top).to_dp())
        .background(bg)
        .translate(0.0, scroll_offset)
        .semantics(Semantics::new(Role::Container));

    let nav = navigation_icon
        .map(|icon| with_content_color(colors.navigation_icon_content_color, move || icon))
        .unwrap_or(Box(Modifier::new().width(Dp(8.0))));

    let actions_row = Row(Modifier::new()
        .align_items(AlignItems::CENTER)
        .flex_shrink(0.0))
    .child(
        actions
            .into_iter()
            .map(|a| with_content_color(colors.action_icon_content_color, move || a.clone()))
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
        let mut children = vec![title_slot(with_content_color(
            colors.title_content_color,
            || title,
        ))];
        if let Some(subtitle) = subtitle {
            children.push(title_slot(with_content_color(
                colors.subtitle_content_color,
                || subtitle,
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
        ZStack(root_m.then(config.modifier)).child((
            Row(Modifier::new()
                .fill_max_size()
                .align_items(AlignItems::CENTER)
                .padding_values(content_padding))
            .child((nav, Box(Modifier::new().weight(1.0)), actions_row)),
            Box(Modifier::new()
                .absolute()
                .inset(Some(Dp(0.0)), Some(Dp(0.0)), Some(Dp(0.0)), Some(Dp(0.0)))
                .fill_max_width()
                .justify_content(JustifyContent::CENTER)
                .align_items(AlignItems::CENTER)
                .hit_passthrough())
            .child(title_column),
        ))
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

fn flexible_app_bar(
    title: String,
    navigation_icon: Option<View>,
    actions: Vec<View>,
    config: TopAppBarConfig,
    expanded_height: Dp,
    expanded_title: Sp,
    collapsed_title: Sp,
    expanded_title_bottom_padding: Dp,
) -> View {
    let th = theme();
    let fraction = config
        .scroll_behavior
        .as_ref()
        .map(|sb| sb.collapsed_fraction())
        .unwrap_or(config.scroll_fraction)
        .clamp(0.0, 1.0);
    let height =
        Dp(expanded_height.0 + (TopAppBarDefaults::HEIGHT.0 - expanded_height.0) * fraction);
    let mut config = config;
    config.height = height;
    let title_view = ZStack(
        Modifier::new()
            .fill_max_width()
            .height(height)
            .content_alignment_safe(Alignment::Center),
    )
    .child((
        Box(Modifier::new().alpha(1.0 - fraction)).child(
            Column(
                Modifier::new()
                    .fill_max_size()
                    .justify_content(JustifyContent::FLEX_END)
                    .padding_values(PaddingValues {
                        left: Dp::ZERO,
                        right: Dp::ZERO,
                        top: Dp::ZERO,
                        bottom: expanded_title_bottom_padding,
                    }),
            )
            .child(
                Text(title.clone())
                    .size(expanded_title)
                    .color(config.colors.title_content_color),
            ),
        ),
        Box(Modifier::new().alpha(fraction)).child(
            Text(title)
                .size(collapsed_title)
                .color(config.colors.title_content_color),
        ),
    ));
    top_app_bar_layout(title_view, None, navigation_icon, actions, config, false)
}

pub fn MediumTopAppBar(
    title: String,
    navigation_icon: Option<View>,
    actions: Vec<View>,
    config: TopAppBarConfig,
) -> View {
    flexible_app_bar(
        title,
        navigation_icon,
        actions,
        config,
        Dp(112.0),
        Sp(24.0),
        Sp(22.0),
        Dp(24.0),
    )
}

pub fn LargeTopAppBar(
    title: String,
    navigation_icon: Option<View>,
    actions: Vec<View>,
    config: TopAppBarConfig,
) -> View {
    flexible_app_bar(
        title,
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
}

impl Default for FloatingToolbarConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            container_color: FloatingToolbarDefaults::container_color(),
            content_color: FloatingToolbarDefaults::content_color(),
            shape_radius: FloatingToolbarDefaults::SHAPE_RADIUS,
        }
    }
}

pub fn FloatingToolbar(expanded: bool, content: View, config: FloatingToolbarConfig) -> View {
    let th = theme();
    let id = remember(unique_component_id);
    let reveal = repose_ui::anim::animate_f32(
        format!("floating-toolbar:{id}:reveal"),
        if expanded { 1.0 } else { 0.0 },
        th.motion.fast_spatial,
    );
    if reveal <= 0.01 {
        return Box(Modifier::new());
    }
    Box(Modifier::new()
        .alpha(reveal)
        .translate(0.0, 16.0 * (1.0 - reveal))
        .then(config.modifier))
    .child(
        Row(Modifier::new()
            .background(config.container_color)
            .clip_rounded(config.shape_radius)
            .shadow(Dp::ZERO, Dp::ZERO)
            .padding_values(PaddingValues {
                left: Dp(16.0),
                right: Dp(16.0),
                top: Dp(8.0),
                bottom: Dp(8.0),
            })
            .align_items(AlignItems::CENTER))
        .child(with_content_color(config.content_color, move || content)),
    )
}

#[cfg(test)]
mod title_slot_tests {
    use super::*;
    use repose_core::runtime::ComposeGuard;
    use repose_core::scope::Scope;
    use repose_ui::layout::LayoutEngine;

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
