#![allow(non_snake_case)]

use std::rc::Rc;
use std::sync::atomic::Ordering;

use repose_core::*;
use repose_ui::{
    Box, Row, TextStyle, ViewExt, ZStack,
    anim::{animate_color, animate_f32},
};

use super::l10n::{self, MaterialString};
use super::util::FILTERCHIP_COUNTER;
use super::*;

/// Configuration for [`NavigationDrawer`].
#[derive(Clone, Debug)]
pub struct NavigationDrawerConfig {
    pub modifier: Modifier,
    pub container_color: Color,
    pub content_color: Color,
    pub scrim_color: Color,
    pub tonal_elevation: Dp,
    pub width: Dp,
    pub shape_radius: Dp,
}

impl Default for NavigationDrawerConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            container_color: NavigationDrawerDefaults::container_color(),
            content_color: NavigationDrawerDefaults::content_color(),
            scrim_color: NavigationDrawerDefaults::scrim_color(),
            tonal_elevation: NavigationDrawerDefaults::TONAL_ELEVATION,
            width: NavigationDrawerDefaults::WIDTH,
            shape_radius: NavigationDrawerDefaults::SHAPE_RADIUS,
        }
    }
}

/// State controlling drawer open/close.
pub struct DrawerState {
    visible: Signal<bool>,
    id: u64,
}

impl DrawerState {
    pub fn new() -> Rc<Self> {
        Rc::new(Self {
            visible: signal(false),
            id: unique_component_id(),
        })
    }

    pub fn key(&self, suffix: &str) -> String {
        format!("drawer:{}_{}", self.id, suffix)
    }

    pub fn is_open(&self) -> bool {
        self.visible.get()
    }

    pub fn open(&self) {
        self.visible.set_neq(true);
    }

    pub fn dismiss(&self) {
        self.visible.set_neq(false);
    }
}

/// A modal navigation drawer that slides in from the left with a scrim overlay.
pub fn ModalNavigationDrawer(
    drawer_state: Rc<DrawerState>,
    drawer_content: View,
    content: View,
    config: NavigationDrawerConfig,
) -> View {
    let _th = theme();

    let is_open = drawer_state.is_open();
    let drawer_offset = animate_f32(
        drawer_state.key("modal-offset"),
        if is_open { 0.0 } else { -config.width.0 },
        if is_open {
            theme().motion.default_spatial
        } else {
            theme().motion.fast_effects
        },
    );

    let mut drawer_m = Modifier::new()
        .absolute()
        .inset(
            Some(Dp(drawer_offset)),
            Some(Dp::ZERO),
            None,
            Some(Dp::ZERO),
        )
        .fill_max_height()
        .width(config.width)
        .min_width(NavigationDrawerDefaults::MIN_WIDTH)
        .max_width(NavigationDrawerDefaults::MAX_WIDTH)
        .background(config.container_color)
        .clip_rounded_radii([Dp::ZERO, config.shape_radius, config.shape_radius, Dp::ZERO]);

    if config.tonal_elevation.0 > 0.0 {
        drawer_m = drawer_m.state_elevation(StateElevation {
            default: config.tonal_elevation,
            hovered: config.tonal_elevation,
            focused: config.tonal_elevation,
            pressed: config.tonal_elevation,
            dragged: config.tonal_elevation,
            disabled: Dp::ZERO,
        });
    }

    ZStack(Modifier::new().fill_max_size()).child((
        Box(Modifier::new()
            .fill_max_size()
            .background(config.content_color))
        .child(content),
        Box(Modifier::new()
            .fill_max_size()
            .alpha((1.0 + drawer_offset / config.width.0.max(1.0)).clamp(0.0, 1.0))
            .background(config.scrim_color)
            .semantics(
                Semantics::new(Role::Button).with_label(l10n::get(MaterialString::CloseDrawer)),
            )
            .then({
                let ds = drawer_state.clone();
                let open = drawer_state.is_open();
                let mut m = Modifier::new();
                if open {
                    m = m.clickable().on_pointer_down(move |_| ds.dismiss());
                }
                m
            }))
        .child(Box(Modifier::new())),
        Box(drawer_m).child(drawer_content),
    ))
}

/// M3 Dismissible Navigation Drawer - slides alongside content without scrim.
/// Uses [`DrawerState`] to control open/close.
pub fn DismissibleNavigationDrawer(
    drawer_state: Rc<DrawerState>,
    drawer_content: View,
    content: View,
    mut config: NavigationDrawerConfig,
) -> View {
    let th = theme();
    config.shape_radius = Dp::ZERO;
    if config.container_color == NavigationDrawerDefaults::container_color() {
        config.container_color = th.surface;
    }
    let is_open = drawer_state.is_open();
    let drawer_offset = animate_f32(
        drawer_state.key("dismissible-offset"),
        if is_open { 0.0 } else { -config.width.0 },
        if is_open {
            theme().motion.default_spatial
        } else {
            theme().motion.fast_effects
        },
    );

    let mut drawer_m = Modifier::new()
        .absolute()
        .inset(
            Some(Dp(drawer_offset)),
            Some(Dp::ZERO),
            None,
            Some(Dp::ZERO),
        )
        .fill_max_height()
        .width(config.width)
        .min_width(NavigationDrawerDefaults::MIN_WIDTH)
        .max_width(NavigationDrawerDefaults::MAX_WIDTH)
        .background(config.container_color)
        .clip_rounded_radii([Dp::ZERO, config.shape_radius, config.shape_radius, Dp::ZERO]);

    if config.tonal_elevation.0 > 0.0 {
        drawer_m = drawer_m.state_elevation(StateElevation {
            default: config.tonal_elevation,
            hovered: config.tonal_elevation,
            focused: config.tonal_elevation,
            pressed: config.tonal_elevation,
            dragged: config.tonal_elevation,
            disabled: Dp::ZERO,
        });
    }

    ZStack(Modifier::new().fill_max_size()).child((
        Box(Modifier::new()
            .fill_max_size()
            .background(config.content_color))
        .child(content),
        Box(drawer_m).child(drawer_content),
    ))
}

/// M3 Permanent Navigation Drawer - always visible alongside content.
pub fn PermanentNavigationDrawer(
    drawer_content: View,
    content: View,
    mut config: NavigationDrawerConfig,
) -> View {
    if config.container_color == NavigationDrawerDefaults::container_color() {
        config.container_color = theme().surface;
    }
    Row(Modifier::new().fill_max_size()).child((
        Box(Modifier::new()
            .width(config.width)
            .min_width(NavigationDrawerDefaults::MIN_WIDTH)
            .max_width(NavigationDrawerDefaults::MAX_WIDTH)
            .fill_max_height()
            .background(config.container_color))
        .child(
            Box(Modifier::new())
                .color(config.content_color)
                .child(drawer_content),
        ),
        Box(Modifier::new().weight(1.0).fill_max_height()).child(content),
    ))
}

/// A destination entry inside a NavigationDrawer.
#[derive(Clone)]
pub struct NavigationDrawerItemConfig {
    pub modifier: Modifier,
    pub icon: Option<View>,
    pub badge: Option<View>,
    pub enabled: bool,
    pub shape_radius: Dp,
    pub interaction_source: Option<MutableInteractionSource>,
}

impl Default for NavigationDrawerItemConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            icon: None,
            badge: None,
            enabled: true,
            shape_radius: repose_core::locals::theme().shapes.extra_large,
            interaction_source: None,
        }
    }
}

pub fn NavigationDrawerItem(
    label: View,
    selected: bool,
    on_click: impl Fn() + 'static,
    config: NavigationDrawerItemConfig,
) -> View {
    let th = theme();
    let id = remember(|| FILTERCHIP_COUNTER.fetch_add(1, Ordering::Relaxed));
    let spec = th.motion.color;
    let bg = animate_color(
        format!("ndi_bg_{}", id),
        if selected {
            th.secondary_container
        } else {
            Color::TRANSPARENT
        },
        spec,
    );
    let fg = animate_color(
        format!("ndi_fg_{}", id),
        if selected {
            th.on_secondary_container
        } else {
            th.on_surface_variant
        },
        spec,
    );

    let nd_source: Rc<MutableInteractionSource> = config
        .interaction_source
        .clone()
        .map(Rc::new)
        .unwrap_or_else(|| remember(MutableInteractionSource::new));

    let mut m = Modifier::new()
        .fill_max_width()
        .padding_values(PaddingValues {
            left: Dp(12.0),
            right: Dp(12.0),
            top: Dp(0.0),
            bottom: Dp(0.0),
        })
        .min_height(Dp(56.0))
        .background(bg)
        .state_colors(StateColors {
            default: Color::TRANSPARENT,
            hovered: Color::TRANSPARENT,
            focused: Color::TRANSPARENT,
            pressed: Color::TRANSPARENT,
            dragged: th.on_surface.with_alpha_f32(0.12),
            disabled: Color::TRANSPARENT,
        })
        .clip_rounded(config.shape_radius)
        .interaction_source(&nd_source)
        .indication(crate::ripple::ripple(crate::ripple::RippleConfig {
            color: Some(th.on_surface),
            bounded: true,
            ..Default::default()
        }))
        .then(config.modifier);

    if config.enabled {
        m = m.clickable().on_click(on_click);
    }

    let mut children: Vec<View> = Vec::new();
    if let Some(icon) = config.icon {
        children.push(icon);
        children.push(Box(Modifier::new().width(Dp(12.0)).height(Dp(1.0))));
    }
    children.push(Box(Modifier::new().weight(1.0)).child(label));
    if let Some(badge) = config.badge {
        children.push(Box(Modifier::new().width(Dp(12.0)).height(Dp(1.0))));
        children.push(badge);
    }
    Box(m).child(with_content_color(fg, move || {
        Row(Modifier::new()
            .align_items(AlignItems::CENTER)
            .padding_values(PaddingValues {
                left: Dp(16.0),
                right: Dp(24.0),
                top: Dp(0.0),
                bottom: Dp(0.0),
            }))
        .with_children(children)
    }))
}

pub fn ModalDrawerSheet(modifier: Modifier, content: View) -> View {
    let th = theme();
    Box(Modifier::new()
        .fill_max_height()
        .width(NavigationDrawerDefaults::WIDTH)
        .min_width(NavigationDrawerDefaults::MIN_WIDTH)
        .max_width(NavigationDrawerDefaults::MAX_WIDTH)
        .background(NavigationDrawerDefaults::container_color())
        .clip_rounded_radii([
            Dp::ZERO,
            NavigationDrawerDefaults::SHAPE_RADIUS,
            NavigationDrawerDefaults::SHAPE_RADIUS,
            Dp::ZERO,
        ])
        .then(modifier)
        .semantics(
            Semantics::new(Role::Dialog).with_pane_title(l10n::get(MaterialString::NavigationMenu)),
        ))
    .child(with_content_color(th.on_surface_variant, move || content))
}

pub fn DismissibleDrawerSheet(modifier: Modifier, content: View) -> View {
    let th = theme();
    Box(Modifier::new()
        .fill_max_height()
        .width(NavigationDrawerDefaults::WIDTH)
        .min_width(NavigationDrawerDefaults::MIN_WIDTH)
        .max_width(NavigationDrawerDefaults::MAX_WIDTH)
        .background(th.surface)
        .then(modifier)
        .semantics(
            Semantics::new(Role::Dialog).with_pane_title(l10n::get(MaterialString::NavigationMenu)),
        ))
    .child(with_content_color(th.on_surface_variant, move || content))
}

pub fn PermanentDrawerSheet(modifier: Modifier, content: View) -> View {
    DismissibleDrawerSheet(modifier, content)
}
