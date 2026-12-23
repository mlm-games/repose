#![allow(non_snake_case)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

static DD_ITEM_COUNTER: AtomicU64 = AtomicU64::new(0);

use repose_core::timer::{TimerHandle, delay};
use repose_core::*;
use repose_ui::anim_ext::{
    AnimatedVisibility, AnimatedVisibilityConfig, EnterTransition, ExitTransition, fadeIn, fadeOut,
};
use repose_ui::{
    Box, Column, Row, Text, TextStyle, ViewExt, ZStack, overlay::OverlayGuard,
    overlay::ambient_overlay,
};
use web_time::Duration;

use super::l10n::{self, MaterialString};
use super::util::apply_tonal_elevation;
use super::*;
use crate::{Icon, Symbol};

mod popup;
mod position;

/// Configuration for [`DropdownMenu`].
#[derive(Clone, Debug)]
pub struct DropdownMenuConfig {
    pub container_color: Color,
    pub item_text_color: Color,
    pub disabled_item_text_color: Color,
    pub leading_icon_color: Color,
    pub trailing_icon_color: Color,
    pub disabled_leading_icon_color: Color,
    pub disabled_trailing_icon_color: Color,
    pub divider_color: Color,
    pub min_width: Dp,
    pub item_height: Dp,
    pub max_width: Dp,
    pub shadow_elevation: Option<Dp>,
    pub tonal_elevation: Dp,
    pub border: Option<(Dp, Color, Dp)>,
    pub shape_radius: Option<Dp>,
    pub offset_x: Dp,
    pub offset_y: Dp,
    pub vertical_margin: Dp,
    /// Size the popup to the anchor's width (Compose `ExposedDropdownMenu`'s
    /// `matchAnchorWidth`).
    pub match_anchor_width: bool,
}

impl Default for DropdownMenuConfig {
    fn default() -> Self {
        Self {
            container_color: DropdownMenuDefaults::container_color(),
            item_text_color: DropdownMenuDefaults::item_text_color(),
            disabled_item_text_color: DropdownMenuDefaults::disabled_item_text_color(),
            leading_icon_color: DropdownMenuDefaults::leading_icon_color(),
            trailing_icon_color: DropdownMenuDefaults::trailing_icon_color(),
            disabled_leading_icon_color: DropdownMenuDefaults::disabled_leading_icon_color(),
            disabled_trailing_icon_color: DropdownMenuDefaults::disabled_trailing_icon_color(),
            divider_color: DropdownMenuDefaults::divider_color(),
            min_width: DropdownMenuDefaults::MIN_WIDTH,
            item_height: DropdownMenuDefaults::ITEM_HEIGHT,
            max_width: DropdownMenuDefaults::MAX_WIDTH,
            shadow_elevation: None,
            tonal_elevation: Dp::ZERO,
            border: None,
            shape_radius: None,
            offset_x: Dp::ZERO,
            offset_y: Dp::ZERO,
            vertical_margin: DropdownMenuDefaults::VERTICAL_MARGIN,
            match_anchor_width: false,
        }
    }
}

/// A single item inside a `DropdownMenu`.
#[derive(Clone)]
pub struct DropdownMenuItem {
    pub text: String,
    pub leading_icon: Option<View>,
    pub selected_leading_icon: Option<View>,
    pub trailing_icon: Option<View>,
    pub on_click: Rc<dyn Fn()>,
    pub enabled: bool,
    pub selected: bool,
    /// Semantics role; `None` means an ordinary button.
    pub role: Option<Role>,
}

impl DropdownMenuItem {
    pub fn new(text: impl Into<String>, on_click: impl Fn() + 'static) -> Self {
        Self {
            text: text.into(),
            leading_icon: None,
            selected_leading_icon: None,
            trailing_icon: None,
            on_click: Rc::new(on_click),
            enabled: true,
            selected: false,
            role: None,
        }
    }

    /// Compose `CheckableDropdownMenuItem`: a checkbox item that toggles.
    pub fn checkable(
        text: impl Into<String>,
        checked: bool,
        on_checked_change: impl Fn(bool) + 'static,
        checked_leading_icon: Option<View>,
    ) -> Self {
        Self {
            role: Some(Role::Checkbox),
            selected: checked,
            selected_leading_icon: checked_leading_icon,
            on_click: Rc::new(move || on_checked_change(!checked)),
            ..Self::new(text, || {})
        }
    }

    /// Compose `SelectableDropdownMenuItem`: a radio item.
    pub fn selectable(
        text: impl Into<String>,
        selected: bool,
        on_click: impl Fn() + 'static,
        selected_leading_icon: Option<View>,
    ) -> Self {
        Self {
            role: Some(Role::RadioButton),
            selected,
            selected_leading_icon,
            ..Self::new(text, on_click)
        }
    }

    pub fn leading_icon(mut self, icon: View) -> Self {
        self.leading_icon = Some(icon);
        self
    }

    pub fn selected_leading_icon(mut self, icon: View) -> Self {
        self.selected_leading_icon = Some(icon);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn trailing_icon(mut self, icon: View) -> Self {
        self.trailing_icon = Some(icon);
        self
    }

    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }
}

/// A menu divider line.
pub struct MenuDivider;

/// State for controlling `DropdownMenu` visibility.
pub struct MenuState {
    id: u64,
    visible: Signal<bool>,
    anchor: Signal<Option<Vec2>>,
}

impl Default for MenuState {
    fn default() -> Self {
        Self::new()
    }
}

impl MenuState {
    pub fn new() -> Self {
        Self {
            id: unique_component_id(),
            visible: signal(false),
            anchor: signal(None),
        }
    }

    pub fn is_open(&self) -> bool {
        self.visible.get()
    }

    /// Open anchored to the trigger element's measured rect.
    pub fn open(&self) {
        self.anchor.set(None);
        self.visible.set(true);
    }

    /// Open anchored at an explicit window-space position in Dp
    /// (e.g. a cursor position: `px_to_dp` the event's
    /// `position_in_window()` first, since pointer positions are physical
    /// pixels). Takes precedence over the trigger rect while set.
    pub fn open_at(&self, screen_pos: Vec2) {
        self.anchor.set(Some(screen_pos));
        self.visible.set(true);
    }

    pub fn dismiss(&self) {
        self.visible.set(false);
    }
}

const DDM_SCALE_FROM: f32 = 0.8;
const DDM_VERTICAL_PADDING: Dp = Dp(8.0);
const DDM_ITEM_H_PAD: Dp = Dp(12.0);
const DDM_ITEM_MIN_HEIGHT: Dp = Dp(48.0);
const DDM_SUBMENU_ARROW: Symbol = Symbol::new("chevron_right", '\u{E5CC}');

/// Either a menu item, a divider, or a nested submenu.
#[allow(clippy::large_enum_variant)]
#[derive(Clone)]
pub enum DropdownMenuEntry {
    Item(DropdownMenuItem),
    Divider,
    Submenu(DropdownMenuSubmenu),
    /// Arbitrary menu content, e.g. a `ButtonGroup` overflow entry or a
    /// custom `DropdownMenuItem`-shaped row.
    Custom(View),
    /// Items sharing one rounded container with an optional title
    /// (Compose `DropdownMenuGroup`).
    Group(DropdownMenuGroup),
}

/// A labelled group of menu items rendered in one rounded container.
#[derive(Clone)]
pub struct DropdownMenuGroup {
    pub title: Option<View>,
    pub items: Vec<DropdownMenuItem>,
    pub container_color: Color,
    pub shape_radius: Dp,
    pub content_padding: PaddingValues,
}

impl DropdownMenuGroup {
    pub fn new(items: Vec<DropdownMenuItem>) -> Self {
        Self {
            title: None,
            items,
            container_color: DropdownMenuDefaults::container_color(),
            shape_radius: theme().shapes.large,
            content_padding: PaddingValues {
                left: Dp::ZERO,
                right: Dp::ZERO,
                top: Dp(8.0),
                bottom: Dp(8.0),
            },
        }
    }

    pub fn title(mut self, title: View) -> Self {
        self.title = Some(title);
        self
    }

    pub fn container_color(mut self, color: Color) -> Self {
        self.container_color = color;
        self
    }

    pub fn shape_radius(mut self, radius: Dp) -> Self {
        self.shape_radius = radius;
        self
    }
}

/// A labelled group of entries rendered in a cascading popup anchored to
/// its header row.
#[derive(Clone)]
pub struct DropdownMenuSubmenu {
    pub text: String,
    pub enabled: bool,
    pub children: Vec<DropdownMenuEntry>,
}

impl DropdownMenuSubmenu {
    pub fn new(text: impl Into<String>, children: Vec<DropdownMenuEntry>) -> Self {
        Self {
            text: text.into(),
            enabled: true,
            children,
        }
    }

    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }
}

/// M3 Dropdown Menu anchored to a trigger element.
///
/// Renders as a single overlay entry with a transparent full-screen scrim and
/// positioned card, matching Compose's Popup behavior. The card is bounded in
/// height so vertical_scroll activates when content overflows.
///
/// Renders into the ambient overlay layer installed by the runtime.
pub fn DropdownMenu(
    state: Rc<MenuState>,
    modifier: Modifier,
    trigger: View,
    items: Vec<DropdownMenuEntry>,
    config: DropdownMenuConfig,
) -> View {
    dropdown_menu(state, modifier, trigger, items, config, None)
}

fn dropdown_menu(
    state: Rc<MenuState>,
    modifier: Modifier,
    mut trigger: View,
    items: Vec<DropdownMenuEntry>,
    config: DropdownMenuConfig,
    on_expanded_change: Option<Rc<dyn Fn(bool)>>,
) -> View {
    let popup = remember_with_key(format!("dropdown:{}", state.id), popup::MenuPopup::default);
    let mut modifier = modifier;
    modifier.key.get_or_insert(state.id);
    let previous = trigger.modifier.on_globally_positioned.take();
    let anchor = popup.trigger.clone();
    trigger.modifier = trigger.modifier.on_globally_positioned(move |rect| {
        if let Some(callback) = &previous {
            callback(rect);
        }
        if anchor.replace(Some(rect)) != Some(rect) {
            request_frame();
        }
    });
    popup.update(popup::MenuContent {
        state,
        items,
        config,
        theme: theme(),
        trigger_key: trigger.modifier.on_key_event.clone(),
        on_expanded_change,
    });
    Box(modifier).child(trigger)
}

fn render_dropdown_group(
    th: &Theme,
    group: &DropdownMenuGroup,
    state: Rc<MenuState>,
    config: &DropdownMenuConfig,
    change: Option<Rc<dyn Fn(bool)>>,
) -> View {
    let mut rows: Vec<View> = Vec::new();
    if let Some(title) = &group.title {
        rows.push(
            Box(Modifier::new()
                .fill_max_width()
                .padding_values(PaddingValues {
                    left: DDM_ITEM_H_PAD,
                    right: DDM_ITEM_H_PAD,
                    top: Dp(4.0),
                    bottom: Dp(4.0),
                }))
            .child(title.clone()),
        );
    }
    for item in &group.items {
        rows.push(render_dropdown_item(
            th,
            item,
            state.clone(),
            config,
            change.clone(),
        ));
    }
    Box(Modifier::new()
        .fill_max_width()
        .padding_values(PaddingValues {
            left: Dp(4.0),
            right: Dp(4.0),
            top: Dp(2.0),
            bottom: Dp(2.0),
        }))
    .child(
        Column(
            Modifier::new()
                .fill_max_width()
                .clip_rounded(group.shape_radius)
                .background(group.container_color)
                .padding_values(group.content_padding),
        )
        .with_children(rows),
    )
}

pub(crate) fn render_dropdown_item(
    th: &Theme,
    item: &DropdownMenuItem,
    state: Rc<MenuState>,
    config: &DropdownMenuConfig,
    change: Option<Rc<dyn Fn(bool)>>,
) -> View {
    let mut row = dropdown_row(th, item, config);
    if item.enabled {
        let click = item.on_click.clone();
        row.modifier = row.modifier.on_click(move || {
            if !state.is_open() {
                return;
            }
            state.dismiss();
            if let Some(change) = &change {
                change(false);
            }
            click();
        });
    }
    row
}

fn dropdown_row(th: &Theme, item: &DropdownMenuItem, config: &DropdownMenuConfig) -> View {
    let text_color = if item.enabled {
        config.item_text_color
    } else {
        config.disabled_item_text_color
    };
    let (leading_icon_color, trailing_icon_color) = if item.enabled {
        (config.leading_icon_color, config.trailing_icon_color)
    } else {
        (
            config.disabled_leading_icon_color,
            config.disabled_trailing_icon_color,
        )
    };
    let item_source = remember_auto("menu-interaction", MutableInteractionSource::new);

    let mut modifier = Modifier::new()
        .fill_max_width()
        .min_height(config.item_height.max(DDM_ITEM_MIN_HEIGHT))
        .padding_values(PaddingValues {
            left: DDM_ITEM_H_PAD,
            right: DDM_ITEM_H_PAD,
            top: Dp::ZERO,
            bottom: Dp::ZERO,
        })
        .align_items(AlignItems::CENTER);

    if item.enabled {
        modifier = modifier
            .state_colors(StateColors {
                default: Color::TRANSPARENT,
                hovered: Color::TRANSPARENT,
                focused: Color::TRANSPARENT,
                pressed: Color::TRANSPARENT,
                dragged: Color::TRANSPARENT,
                disabled: Color::TRANSPARENT,
            })
            .interaction_source(&item_source)
            .indication(crate::ripple::ripple(crate::ripple::RippleConfig {
                color: Some(th.on_surface),
                bounded: true,
                ..Default::default()
            }))
            .clickable();
    }

    let mut row_children: Vec<View> = Vec::new();
    let item_id = remember_auto("menu-item", || {
        DD_ITEM_COUNTER.fetch_add(1, Ordering::Relaxed)
    });
    match (
        item.leading_icon.clone(),
        item.selected_leading_icon.clone(),
    ) {
        (None, Some(selected_icon)) => {
            let slot = Box(Modifier::new().min_width(Dp(24.0))).child(
                super::util::icon_content_with_color(leading_icon_color, selected_icon),
            );
            row_children.push(AnimatedVisibility(
                item.selected,
                slot,
                AnimatedVisibilityConfig {
                    key: format!("ddsel:{item_id}"),
                    spec: th.motion.fast_spatial,
                    enter: EnterTransition::ExpandHorizontally {
                        clip: true,
                        expand_from: 0.0,
                        spec: Some(th.motion.fast_spatial),
                    } + fadeIn(th.motion.fast_effects),
                    exit: ExitTransition::ShrinkHorizontally {
                        clip: true,
                        shrink_towards: 0.0,
                        spec: Some(th.motion.fast_spatial),
                    } + fadeOut(th.motion.fast_effects),
                },
            ));
            row_children.push(Box(Modifier::new().width(DDM_ITEM_H_PAD)));
        }
        (leading, Some(selected_icon)) => {
            let icon = if item.selected {
                selected_icon
            } else {
                leading.unwrap_or_else(|| Box(Modifier::new()))
            };
            row_children.push(Box(Modifier::new().min_width(Dp(24.0))).child(
                super::util::icon_content_with_color(leading_icon_color, icon),
            ));
            row_children.push(Box(Modifier::new().width(DDM_ITEM_H_PAD)));
        }
        (Some(icon), None) => {
            row_children.push(Box(Modifier::new().min_width(Dp(24.0))).child(
                super::util::icon_content_with_color(leading_icon_color, icon),
            ));
            row_children.push(Box(Modifier::new().width(DDM_ITEM_H_PAD)));
        }
        (None, None) => {}
    }
    row_children.push(
        Box(Modifier::new().flex_grow(1.0)).child(
            Text(item.text.clone())
                .color(text_color)
                .size(th.typography.label_large)
                .single_line()
                .overflow_ellipsize(),
        ),
    );
    if let Some(icon) = item.trailing_icon.clone() {
        row_children.push(Box(Modifier::new().width(DDM_ITEM_H_PAD)));
        row_children.push(Box(Modifier::new().min_width(Dp(24.0))).child(
            super::util::icon_content_with_color(trailing_icon_color, icon),
        ));
    }
    Row(modifier.semantics(Semantics {
        role: item.role.unwrap_or(Role::Button),
        enabled: item.enabled,
        checked: (item.role == Some(Role::Checkbox)).then_some(item.selected),
        selected: (item.role != Some(Role::Checkbox)).then_some(item.selected),
        label: Some(item.text.clone()),
        ..Default::default()
    }))
    .child(row_children)
}

fn render_dropdown_divider(config: &DropdownMenuConfig) -> View {
    Box(Modifier::new()
        .fill_max_width()
        .height(Dp(1.0))
        .margin_vertical(Dp(2.0))
        .background(config.divider_color))
}
fn render_dropdown_card_modifier(th: &Theme, config: &DropdownMenuConfig) -> Modifier {
    let shadow_elevation = config.shadow_elevation.unwrap_or(th.elevation.level2);

    let mut card_modifier = Modifier::new()
        .graphics_layer(1.0)
        .intrinsic_width(IntrinsicSize::Max)
        .focus_group()
        .input_blocker()
        .on_scroll(|_| Vec2::ZERO)
        .shadow(shadow_elevation, shadow_elevation * 0.5)
        .shadow_rounded(config.shape_radius.unwrap_or(th.shapes.extra_small))
        .min_width(config.min_width)
        .max_width(config.max_width)
        .padding_values(PaddingValues {
            left: Dp::ZERO,
            right: Dp::ZERO,
            top: DDM_VERTICAL_PADDING,
            bottom: DDM_VERTICAL_PADDING,
        })
        .background(config.container_color)
        .clip_rounded(config.shape_radius.unwrap_or(th.shapes.extra_small));

    card_modifier = apply_tonal_elevation(
        card_modifier,
        config.tonal_elevation,
        config.container_color,
    );

    if let Some((border_width, border_color, border_radius)) = config.border {
        card_modifier = card_modifier.border(border_width, border_color, border_radius);
    }

    card_modifier
}

#[cfg(test)]
mod keyed_lifetime_tests {
    use super::*;
    use repose_core::runtime::ComposeGuard;
    use repose_core::scope::Scope;
    use repose_ui::overlay::OverlayHandle;

    fn entry_count(overlay: &OverlayHandle) -> usize {
        overlay.entry_count()
    }

    fn compose_menu(scope: &Scope, overlay: &OverlayHandle, state: &Rc<MenuState>) {
        let guard = ComposeGuard::begin();
        repose_ui::overlay::with_ambient_overlay(overlay.clone(), || {
            scope.run(|| {
                let view = DropdownMenu(
                    state.clone(),
                    Modifier::new(),
                    Box(Modifier::new()),
                    vec![DropdownMenuEntry::Item(DropdownMenuItem::new("A", || {}))],
                    DropdownMenuConfig {
                        min_width: Dp(100.0),
                        ..Default::default()
                    },
                );
                overlay.host(Modifier::new().fill_max_size(), view)
            });
        });
        drop(guard);
    }

    /// A host that stops composing a `DropdownMenu` (a context menu closing, say)
    /// must not strand the overlay entry. The guard lives in a keyed slot, so
    /// this only works if a slot abandoned inside a still-composed scope is
    /// collected rather than pinned to the scope's lifetime.
    #[test]
    fn dropdown_entry_released_when_host_stops_composing_it() {
        let scope = Scope::new();
        let overlay = OverlayHandle::new();
        let state = Rc::new(MenuState::new());
        state.open();
        compose_menu(&scope, &overlay, &state);
        assert_eq!(entry_count(&overlay), 1, "menu should be showing");

        state.dismiss();
        for _ in 0..4 {
            let guard = ComposeGuard::begin();
            scope.run(|| {
                let _ = View::new(0, ViewKind::Box);
            });
            drop(guard);
        }
        assert_eq!(
            entry_count(&overlay),
            0,
            "overlay entry outlived the host that owned it"
        );
    }

    /// The counterpart that must keep working: a menu whose host stays composed
    /// releases the entry once the exit animation finishes.
    #[test]
    fn dropdown_entry_released_after_exit_animation() {
        let scope = Scope::new();
        let overlay = OverlayHandle::new();
        let state = Rc::new(MenuState::new());
        let clock = repose_core::animation::ManualClock::new(web_time::Instant::now());
        repose_core::animation::set_clock(Box::new(clock.clone()));
        state.open_at(Vec2 { x: 64.0, y: 96.0 });
        for frame in 0..120u32 {
            compose_menu(&scope, &overlay, &state);
            if frame == 40 {
                state.dismiss();
            }
            if frame == 41 {
                assert_eq!(entry_count(&overlay), 1);
            }
            clock.advance(Duration::from_millis(16));
        }
        let left = entry_count(&overlay);
        repose_core::animation::set_clock(Box::new(repose_core::animation::SystemClock));
        assert_eq!(left, 0, "entry survived the exit animation");
    }
}

#[cfg(test)]
mod cached_scope_overlay_tests {
    use super::*;
    use repose_core::runtime::{ComposeGuard, Scheduler};
    use repose_core::scope::Scope;
    use repose_ui::overlay::OverlayHandle;

    thread_local! {
        static RUNS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }

    fn entry_count(overlay: &OverlayHandle) -> usize {
        overlay.entry_count()
    }

    /// A menu hosted inside a `scope!` that serves from cache does not re-run, so
    /// it never re-registers its overlay entry. The entry survives only because
    /// the remembered guard is preserved for cached scopes.
    ///
    /// Guards against a tempting refactor: pruning overlay entries that were not
    /// re-registered during a compose. `OverlayHandle::host` builds every
    /// registered entry unconditionally, so a compose-anchored sweep cannot
    /// distinguish an owner that re-composed from one being served from cache -
    /// it makes an open menu vanish the moment its scope goes clean.
    #[test]
    fn open_menu_inside_a_cached_scope_keeps_its_entry() {
        let scope = Scope::new();
        let mut scheduler = Scheduler::new();
        let overlay = OverlayHandle::new();
        let state = Rc::new(MenuState::new());
        state.open();

        for _ in 0..3 {
            let guard = ComposeGuard::begin();
            // Mirrors the runtime: compose under the ambient overlay, then host
            // the entries. `host` is what prunes unrefreshed entries.
            repose_ui::overlay::with_ambient_overlay(overlay.clone(), || {
                let content = scope.run(|| {
                    repose_core::scope!("cached_menu_scope", &mut scheduler, [0u32], {
                        RUNS.with(|c| c.set(c.get() + 1));
                        DropdownMenu(
                            state.clone(),
                            Modifier::new(),
                            Box(Modifier::new()),
                            vec![DropdownMenuEntry::Item(DropdownMenuItem::new("A", || {}))],
                            DropdownMenuConfig {
                                min_width: Dp(100.0),
                                ..Default::default()
                            },
                        )
                    })
                });
                let _ = overlay.host(Modifier::new(), content);
            });
            drop(guard);
            assert_eq!(
                RUNS.with(|c| c.get()),
                1,
                "the scope must actually be served from cache for this test to mean anything"
            );
        }
        assert_eq!(
            entry_count(&overlay),
            1,
            "an open menu must survive its scope being served from cache"
        );
    }
}

fn read_only_anchor(view: &mut View) -> Option<&mut Modifier> {
    if view
        .modifier
        .text_input
        .as_ref()
        .is_some_and(|input| input.read_only && input.enabled)
    {
        return Some(&mut view.modifier);
    }
    view.children.iter_mut().find_map(read_only_anchor)
}

pub fn ExposedDropdownMenuBox(
    expanded: bool,
    on_expanded_change: impl Fn(bool) + 'static,
    mut text_field: View,
    menu_state: Rc<MenuState>,
    modifier: Modifier,
    menu_modifier: Modifier,
    items: Vec<DropdownMenuEntry>,
    config: DropdownMenuConfig,
) -> View {
    // Only follow changes of the hoisted flag: a menu the user dismissed
    // (outside click, back) must not be reopened by the next compose.
    let previous_expanded =
        remember_mutable_with_key(format!("edm_prev_{}", menu_state.id), || !expanded);
    if expanded != *previous_expanded.get() {
        previous_expanded.set(expanded);
        if expanded {
            menu_state.open();
        } else {
            menu_state.dismiss();
        }
    }
    let on_expanded_change = Rc::new(on_expanded_change);
    let toggle = {
        let on_expanded_change = on_expanded_change.clone();
        move || on_expanded_change(!expanded)
    };
    let anchor = read_only_anchor(&mut text_field);
    let focus_wrapper = anchor.is_none();
    if let Some(input) = anchor {
        let previous = input.on_click.take();
        let toggle = toggle.clone();
        input.click = true;
        input.on_click = Some(Rc::new(move || {
            if let Some(previous) = &previous {
                previous();
            }
            toggle();
        }));
    }
    let field = Box(Modifier::new()
        .fill_max_width()
        .focusable(focus_wrapper)
        .on_key_event({
            let on_expanded_change = on_expanded_change.clone();
            let toggle = toggle.clone();
            move |ev| match (ev.event_type, ev.key) {
                (KeyEventType::Down, Key::Enter | Key::NumpadEnter | Key::Space) => true,
                (KeyEventType::Down, Key::ArrowDown) => {
                    on_expanded_change(true);
                    true
                }
                (KeyEventType::Down, Key::Escape) => {
                    on_expanded_change(false);
                    true
                }
                // Compose toggles on key-up for Enter and Spacebar
                // (`KeyEvent.isClick` in ExposedDropdownMenuBox).
                (KeyEventType::Up, Key::Enter | Key::NumpadEnter | Key::Space) => {
                    toggle();
                    true
                }
                _ => false,
            }
        })
        .semantics(
            Semantics::new(Role::Button)
                .with_label(l10n::get(MaterialString::ToggleDropdownMenu))
                .with_expanded(expanded),
        )
        .on_click(toggle))
    .child(text_field);
    let mut config = config;
    config.match_anchor_width = true;
    Box(modifier.semantics(
        Semantics::new(Role::DropdownList)
            .with_expanded(expanded)
            .with_state_description(l10n::get(if expanded {
                MaterialString::MenuExpanded
            } else {
                MaterialString::MenuCollapsed
            })),
    ))
    .child(dropdown_menu(
        menu_state,
        menu_modifier,
        field,
        items,
        config,
        Some(on_expanded_change),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use repose_core::SceneNode;
    use repose_core::runtime::ComposeGuard;
    use repose_core::scope::Scope;
    use repose_ui::layout::LayoutEngine;
    use repose_ui::overlay::{OverlayHandle, with_ambient_overlay};
    use std::collections::HashMap;

    #[test]
    fn exposed_dropdown_trigger_fills_the_width() {
        let overlay = OverlayHandle::new();
        let state = Rc::new(MenuState::new());
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        scope.run(|| {
            let mut engine = LayoutEngine::new();
            let view = with_ambient_overlay(overlay.clone(), || {
                ExposedDropdownMenuBox(
                    false,
                    |_| {},
                    Box(Modifier::new()
                        .fill_max_width()
                        .height(Dp(40.0))
                        .background(Color::WHITE)),
                    state.clone(),
                    Modifier::new().fill_max_width(),
                    Modifier::new(),
                    Vec::new(),
                    DropdownMenuConfig::default(),
                )
            });
            let root = overlay.host(Modifier::new().fill_max_size(), view);
            let (scene, _, _) = engine.layout_frame(
                &root,
                (800, 600),
                &HashMap::new(),
                &repose_ui::Interactions::default(),
                None,
            );
            let height = Dp(40.0).to_px().0;
            let width = scene.nodes.iter().find_map(|node| match node {
                SceneNode::Rect { rect, .. } if (rect.h - height).abs() < 0.5 => Some(rect.w),
                _ => None,
            });
            assert_eq!(width, Some(800.0), "the anchor row must span the box");
        });
        drop(guard);
        scope.dispose();
    }

    #[test]
    fn exposed_dropdown_menu_opens_below_field() {
        let overlay = OverlayHandle::new();
        let state = Rc::new(MenuState::new());
        let field = Box(Modifier::new().size(Dp(200.0), Dp(56.0))).child(Text("Field"));
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        let mut card_rects = Vec::new();
        let compose_and_layout = |engine: &mut LayoutEngine, collect: &mut Vec<Rect>| {
            let view = with_ambient_overlay(overlay.clone(), || {
                Column(Modifier::new()).child((
                    Box(Modifier::new().height(Dp(100.0))),
                    ExposedDropdownMenuBox(
                        true,
                        |_| {},
                        field.clone(),
                        state.clone(),
                        Modifier::new().fill_max_width(),
                        Modifier::new(),
                        vec![DropdownMenuEntry::Item(DropdownMenuItem::new("One", || {}))],
                        DropdownMenuConfig::default(),
                    ),
                ))
            });
            let root = overlay.host(Modifier::new().fill_max_size(), view);
            let (scene, _, _) = engine.layout_frame(
                &root,
                (800, 600),
                &HashMap::new(),
                &repose_ui::Interactions::default(),
                None,
            );
            for node in &scene.nodes {
                match node {
                    SceneNode::Rect { rect, .. } | SceneNode::ShapeRect { rect, .. } => {
                        collect.push(*rect);
                    }
                    SceneNode::Text { rect, text, .. } if text.as_ref() == "One" => {
                        collect.push(*rect);
                    }
                    _ => {}
                }
            }
        };
        scope.run(|| {
            let mut engine = LayoutEngine::new();
            let mut sink = Vec::new();
            compose_and_layout(&mut engine, &mut sink);
            compose_and_layout(&mut engine, &mut card_rects);
        });
        drop(guard);
        scope.dispose();
        let below = card_rects.iter().any(|r| r.y >= 155.0 && r.h > 20.0);
        assert!(below, "menu card below field; rects={card_rects:?}");
    }

    #[test]
    fn enter_space_and_arrows_toggle_the_exposed_dropdown() {
        let press = |initial: bool, key: Key, event_type: KeyEventType| -> bool {
            let overlay = OverlayHandle::new();
            let state = Rc::new(MenuState::new());
            let open = signal(initial);
            let setter = open.clone();
            let reader = open.clone();
            let scope = Scope::new();
            let guard = ComposeGuard::begin();
            scope.run(|| {
                let view = with_ambient_overlay(overlay.clone(), || {
                    Column(Modifier::new()).child(ExposedDropdownMenuBox(
                        reader.get(),
                        move |value| setter.set(value),
                        Box(Modifier::new().size(Dp(200.0), Dp(56.0))).child(Text("Field")),
                        state.clone(),
                        Modifier::new().fill_max_width(),
                        Modifier::new(),
                        vec![],
                        DropdownMenuConfig::default(),
                    ))
                });
                let root = overlay.host(Modifier::new().fill_max_size(), view);
                let mut engine = LayoutEngine::new();
                let (_, hits, _) = engine.layout_frame(
                    &root,
                    (800, 600),
                    &HashMap::new(),
                    &repose_ui::Interactions::default(),
                    None,
                );
                let dispatch = hits
                    .iter()
                    .find_map(|hit| hit.on_key_event.clone())
                    .expect("field handles keys");
                dispatch(KeyEvent {
                    key,
                    modifiers: Modifiers::default(),
                    is_repeat: false,
                    event_type,
                    utf16_code_point: 0,
                    physical: None,
                });
            });
            drop(guard);
            scope.dispose();
            open.get()
        };
        assert!(press(false, Key::Enter, KeyEventType::Up), "enter opens");
        assert!(press(false, Key::Space, KeyEventType::Up), "space opens");
        assert!(
            press(false, Key::ArrowDown, KeyEventType::Down),
            "down opens"
        );
        assert!(!press(true, Key::Space, KeyEventType::Up), "space closes");
        assert!(!press(true, Key::Enter, KeyEventType::Up), "enter closes");
        assert!(
            !press(true, Key::Escape, KeyEventType::Down),
            "escape closes"
        );
    }
}
