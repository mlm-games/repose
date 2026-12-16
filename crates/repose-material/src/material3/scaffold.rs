#![allow(non_snake_case)]

use std::rc::Rc;

use repose_core::*;
use repose_ui::{Box, Column, ViewExt};

use super::*;

/// Which sides of the window insets a [`Scaffold`] forwards to its content
/// padding — the analog of Compose's `contentWindowInsets.only(sides)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct WindowInsetsSides {
    pub top: bool,
    pub bottom: bool,
    pub left: bool,
    pub right: bool,
}

impl WindowInsetsSides {
    pub const ALL: Self = Self {
        top: true,
        bottom: true,
        left: true,
        right: true,
    };
    pub const TOP: Self = Self {
        top: true,
        bottom: false,
        left: false,
        right: false,
    };
    pub const NONE: Self = Self {
        top: false,
        bottom: false,
        left: false,
        right: false,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum FabPosition {
    #[default]
    End,
    Center,
    Start,
    EndOverlay,
}

#[derive(Clone)]
pub struct ScaffoldConfig {
    pub modifier: Modifier,
    pub top_bar: Option<View>,
    pub bottom_bar: Option<View>,
    pub floating_action_button: Option<View>,
    pub snackbar_host: Option<View>,
    pub container_color: Color,
    pub content_color: Color,
    pub fab_position: FabPosition,
    pub owns_window_insets: bool,
    /// Sides of the window insets forwarded to the content padding. Default
    /// [`WindowInsetsSides::ALL`] matches Compose's default; the timeline
    /// screens pass [`WindowInsetsSides::TOP`] like Mages' RoomScreen.
    pub content_insets_sides: WindowInsetsSides,
    pub floating_action_button_fallback_height: Dp,
    /// Explicit window insets override (including IME); `None` reads the
    /// current window insets.
    pub window_insets: Option<repose_core::locals::WindowInsets>,
}

impl Default for ScaffoldConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            top_bar: None,
            bottom_bar: None,
            floating_action_button: None,
            snackbar_host: None,
            container_color: ScaffoldDefaults::container_color(),
            content_color: ScaffoldDefaults::content_color(),
            fab_position: FabPosition::End,
            owns_window_insets: true,
            content_insets_sides: WindowInsetsSides::ALL,
            floating_action_button_fallback_height: FABDefaults::SIZE,
            window_insets: None,
        }
    }
}

#[track_caller]
pub fn Scaffold(content: impl Fn(PaddingValues) -> View, config: ScaffoldConfig) -> View {
    let instance_id = remember_auto("scaffold", unique_component_id);
    with_material_indication(|| scaffold_inner(content, config, *instance_id))
}

fn scaffold_identity(modifier: &Modifier, instance_id: u64) -> String {
    match modifier.key {
        Some(key) => format!("scaffold:key:{key}"),
        None => format!("scaffold:instance:{instance_id}"),
    }
}

fn measured_bar(bar: View, measured: Rc<Signal<f32>>, placement: Modifier) -> View {
    let measured_for_callback = measured;
    Box(placement.fill_max_width().on_size_changed(move |size| {
        let height = if size.y.is_finite() {
            Px(size.y).to_dp().0.max(0.0)
        } else {
            0.0
        };
        measured_for_callback.set_neq(height);
    }))
    .child(bar)
}

fn scaffold_inner(
    content: impl Fn(PaddingValues) -> View,
    config: ScaffoldConfig,
    instance_id: u64,
) -> View {
    let insets = config
        .window_insets
        .unwrap_or_else(repose_core::locals::window_insets);
    let (itop, ibottom, iime, ileft, iright) = if config.owns_window_insets {
        (
            Px(insets.top).to_dp(),
            Px(insets.bottom).to_dp(),
            Px(insets.ime_bottom).to_dp(),
            Px(insets.left).to_dp(),
            Px(insets.right).to_dp(),
        )
    } else {
        (Dp::ZERO, Dp::ZERO, Dp::ZERO, Dp::ZERO, Dp::ZERO)
    };
    let has_top = config.top_bar.is_some();
    let has_bottom = config.bottom_bar.is_some();
    let has_fab = config.floating_action_button.is_some();
    let identity = scaffold_identity(&config.modifier, instance_id);
    let top_height = remember_with_key(format!("{identity}:top"), || signal(0.0));
    let bottom_height = remember_with_key(format!("{identity}:bottom"), || signal(0.0));
    let fab_height = remember_with_key(format!("{identity}:fab"), || signal(0.0));
    if !has_top {
        top_height.set_neq(0.0);
    }
    if !has_bottom {
        bottom_height.set_neq(0.0);
    }
    if !has_fab {
        fab_height.set_neq(0.0);
    }
    // Measure synchronously so the content's padding is right on the first
    // frame instead of lagging one frame behind the size callbacks.
    let measure_h_dp = |v: &View| {
        let mut engine = repose_ui::layout::LayoutEngine::new();
        let (_, h_px) = engine.intrinsic_size(v, repose_ui::layout::IntrinsicSizeMode::MaxContent);
        Px(h_px).to_dp().0
    };
    let measured_top = config.top_bar.as_ref().map(measure_h_dp).unwrap_or(0.0);
    let measured_bottom = config.bottom_bar.as_ref().map(measure_h_dp).unwrap_or(0.0);
    let measured_fab = config
        .floating_action_button
        .as_ref()
        .map(measure_h_dp)
        .unwrap_or(0.0);
    let top_reserved = if has_top { Dp(measured_top) } else { itop };
    let bottom_reserved = if has_bottom {
        Dp(measured_bottom)
    } else {
        ibottom
    };
    let sides = config.content_insets_sides;
    let content_padding = PaddingValues {
        top: if has_top || sides.top {
            top_reserved
        } else {
            Dp::ZERO
        },
        bottom: if has_bottom || sides.bottom {
            bottom_reserved
        } else {
            Dp::ZERO
        },
        left: if sides.left { ileft } else { Dp::ZERO },
        right: if sides.right { iright } else { Dp::ZERO },
    };

    let top_bar = config.top_bar.map(|bar| {
        let key = remember_with_key(format!("{identity}:top-view"), unique_component_id);
        measured_bar(
            bar,
            top_height,
            Modifier::new().key(*key).z_index(1.0).absolute().inset(
                Some(Dp::ZERO),
                Some(Dp::ZERO),
                Some(Dp::ZERO),
                None,
            ),
        )
    });
    let bottom_bar = config.bottom_bar.map(|bar| {
        let key = remember_with_key(format!("{identity}:bottom-view"), unique_component_id);
        measured_bar(
            bar,
            bottom_height,
            Modifier::new().key(*key).z_index(3.0).absolute().inset(
                Some(Dp::ZERO),
                None,
                Some(Dp::ZERO),
                Some(Dp::ZERO),
            ),
        )
    });

    let content = Box(Modifier::new().fill_max_size())
        .child(with_content_color(config.content_color, move || {
            content(content_padding)
        }));

    let fab_bottom = if config.fab_position == FabPosition::EndOverlay {
        ibottom
    } else {
        bottom_reserved
    } + ScaffoldDefaults::FAB_MARGIN;
    let fab = config.floating_action_button.map(|fab| {
        let key = remember_with_key(format!("{identity}:fab-view"), unique_component_id);
        let rtl = locals::text_direction() == locals::TextDirection::Rtl;
        let modifier = Modifier::new().absolute().z_index(4.0);
        let modifier = if config.fab_position == FabPosition::Center {
            modifier
                .fill_max_width()
                .content_alignment(Alignment::Center)
                .inset(None, None, None, Some(fab_bottom))
        } else {
            let left = (config.fab_position == FabPosition::Start) != rtl;
            modifier.inset(
                left.then_some(ScaffoldDefaults::FAB_MARGIN + ileft),
                None,
                (!left).then_some(ScaffoldDefaults::FAB_MARGIN + iright),
                Some(fab_bottom),
            )
        };
        Box(modifier.key(*key).on_size_changed({
            let measured = fab_height.clone();
            move |size| {
                let height = if size.y.is_finite() {
                    Px(size.y).to_dp().0.max(0.0)
                } else {
                    0.0
                };
                measured.set_neq(height);
            }
        }))
        .child(fab)
    });
    let snackbar_bottom = if has_fab {
        let height = if measured_fab > 0.0 {
            Dp(measured_fab)
        } else {
            config.floating_action_button_fallback_height
        };
        fab_bottom + height
    } else {
        bottom_reserved
    };
    let snackbar = config.snackbar_host.map(|host| {
        Column(
            Modifier::new()
                .absolute()
                .fill_max_size()
                .z_index(2.0)
                .padding_values(PaddingValues {
                    left: ileft,
                    right: iright,
                    top: Dp::ZERO,
                    bottom: snackbar_bottom.max(iime),
                })
                .justify_content(JustifyContent::FLEX_END)
                .align_items(AlignItems::CENTER),
        )
        .child(host)
    });

    Column(
        config
            .modifier
            .fill_max_size()
            .background(config.container_color),
    )
    .child((
        content,
        top_bar.unwrap_or_else(|| Box(Modifier::new())),
        bottom_bar.unwrap_or_else(|| Box(Modifier::new())),
        fab.unwrap_or_else(|| Box(Modifier::new())),
        snackbar.unwrap_or_else(|| Box(Modifier::new())),
    ))
}
