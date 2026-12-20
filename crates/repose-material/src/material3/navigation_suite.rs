#![allow(non_snake_case)]

use std::rc::Rc;

use repose_core::*;
use repose_ui::{Box, Column, Row, Text, TextStyle, ViewExt};

use super::*;

/// Which navigation component a [`NavigationSuiteScaffold`] shows.
/// Mirrors Compose's `NavigationSuiteType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum NavigationSuiteType {
    /// Pick a type from the current window size class.
    #[default]
    Auto,
    ShortNavigationBarCompact,
    ShortNavigationBarMedium,
    NavigationBar,
    NavigationRail,
    WideNavigationRailCollapsed,
    WideNavigationRailExpanded,
    NavigationDrawer,
}

impl NavigationSuiteType {
    /// Resolve `Auto` against the current window size class, following
    /// Compose's `NavigationSuiteScaffoldDefaults.navigationSuiteType`.
    pub fn resolved(self) -> Self {
        match self {
            Self::Auto => NavigationSuiteScaffoldDefaults::navigation_suite_type(),
            other => other,
        }
    }

    fn is_bar(self) -> bool {
        matches!(
            self,
            Self::ShortNavigationBarCompact | Self::ShortNavigationBarMedium | Self::NavigationBar
        )
    }
}

pub struct NavigationSuiteScaffoldDefaults;

impl NavigationSuiteScaffoldDefaults {
    pub fn navigation_suite_type() -> NavigationSuiteType {
        let wsc = locals::window_size_class();
        if wsc.width == WidthClass::Compact {
            NavigationSuiteType::ShortNavigationBarCompact
        } else if wsc.posture == Posture::Tabletop || wsc.height == HeightClass::Compact {
            NavigationSuiteType::ShortNavigationBarMedium
        } else {
            NavigationSuiteType::WideNavigationRailCollapsed
        }
    }

    /// The older two-way mapping: bar on compact windows, rail otherwise.
    pub fn calculate_from_adaptive_info() -> NavigationSuiteType {
        let wsc = locals::window_size_class();
        if wsc.width == WidthClass::Compact
            || wsc.height == HeightClass::Compact
            || wsc.posture == Posture::Tabletop
        {
            NavigationSuiteType::NavigationBar
        } else {
            NavigationSuiteType::NavigationRail
        }
    }

    pub fn container_color() -> Color {
        theme().background
    }

    pub fn content_color() -> Color {
        theme().on_background
    }
}

/// One destination of a [`NavigationSuiteScaffold`], rendered by whichever
/// navigation component the current [`NavigationSuiteType`] selects.
#[derive(Clone)]
pub struct NavigationSuiteItem {
    pub selected: bool,
    pub on_click: Rc<dyn Fn()>,
    pub icon: View,
    pub label: Option<String>,
    pub enabled: bool,
    pub always_show_label: bool,
    pub badge: Option<View>,
    pub interaction_source: Option<MutableInteractionSource>,
}

/// Builder for the items of a [`NavigationSuiteScaffold`]
/// (Compose `NavigationSuiteScope`).
pub struct NavigationSuiteScope {
    items: Vec<NavigationSuiteItem>,
}

impl NavigationSuiteScope {
    pub fn new() -> Self {
        Self { items: Vec::new() }
    }

    pub fn item(
        &mut self,
        selected: bool,
        on_click: impl Fn() + 'static,
        icon: View,
        label: Option<String>,
    ) {
        self.items.push(NavigationSuiteItem {
            selected,
            on_click: Rc::new(on_click),
            icon,
            label,
            enabled: true,
            always_show_label: true,
            badge: None,
            interaction_source: None,
        });
    }

    pub fn push(&mut self, item: NavigationSuiteItem) {
        self.items.push(item);
    }

    pub fn into_items(self) -> Vec<NavigationSuiteItem> {
        self.items
    }
}

impl Default for NavigationSuiteScope {
    fn default() -> Self {
        Self::new()
    }
}

/// Configuration for [`NavigationSuiteScaffold`].
#[derive(Clone, Debug)]
pub struct NavigationSuiteScaffoldConfig {
    pub modifier: Modifier,
    pub layout_type: NavigationSuiteType,
    pub container_color: Color,
    pub content_color: Color,
}

impl Default for NavigationSuiteScaffoldConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            layout_type: NavigationSuiteType::Auto,
            container_color: NavigationSuiteScaffoldDefaults::container_color(),
            content_color: NavigationSuiteScaffoldDefaults::content_color(),
        }
    }
}

fn suite_selected_index(items: &[NavigationSuiteItem]) -> usize {
    // No destination selected must not highlight the first one; both the bar
    // and the rail compare against this index directly.
    items
        .iter()
        .position(|item| item.selected)
        .unwrap_or(usize::MAX)
}

fn suite_bar(
    items: &[NavigationSuiteItem],
    horizontal: bool,
    config: &NavigationSuiteScaffoldConfig,
) -> View {
    let bar_items: Vec<NavItem> = items
        .iter()
        .map(|item| NavItem {
            label_view: None,
            icon: match item.badge.clone() {
                Some(badge) => BadgedBox(badge, item.icon.clone(), BadgedBoxConfig::default()),
                None => item.icon.clone(),
            },
            label: item.label.clone().unwrap_or_default(),
            on_click: item.on_click.clone(),
            enabled: item.enabled,
            interaction_source: item.interaction_source.clone(),
            always_show_label: item.always_show_label,
        })
        .collect();
    ShortNavigationBar(
        suite_selected_index(items),
        bar_items,
        NavigationBarConfig {
            horizontal_items: horizontal,
            container_color: config.container_color,
            content_color: config.content_color,
            ..Default::default()
        },
    )
}

fn suite_rail_items(items: &[NavigationSuiteItem]) -> Vec<NavRailItem> {
    items
        .iter()
        .map(|item| NavRailItem {
            label_view: None,
            icon: item.icon.clone(),
            label: item.label.clone(),
            always_show_label: item.always_show_label,
            disabled_icon_color: None,
            disabled_label_color: None,
            on_click: item.on_click.clone(),
            badge: item.badge.clone(),
            enabled: item.enabled,
            interaction_source: item.interaction_source.clone(),
        })
        .collect()
}

fn suite_rail(items: &[NavigationSuiteItem], config: &NavigationSuiteScaffoldConfig) -> View {
    NavigationRail(
        suite_selected_index(items),
        suite_rail_items(items),
        None,
        None,
        NavigationRailConfig {
            container_color: config.container_color,
            content_color: config.content_color,
            ..Default::default()
        },
    )
}

fn suite_wide_rail(
    items: &[NavigationSuiteItem],
    expanded: bool,
    config: &NavigationSuiteScaffoldConfig,
) -> View {
    let mut rail_config = NavigationRailConfig {
        container_color: config.container_color,
        content_color: config.content_color,
        ..Default::default()
    };
    if expanded {
        rail_config.width = NavigationRailDefaults::EXPANDED_MIN_WIDTH;
        WideNavigationRail(
            suite_selected_index(items),
            suite_rail_items(items),
            None,
            None,
            rail_config,
        )
    } else {
        rail_config.width = NavigationRailDefaults::COLLAPSED_WIDTH;
        NavigationRail(
            suite_selected_index(items),
            suite_rail_items(items),
            None,
            None,
            rail_config,
        )
    }
}

fn suite_drawer(items: &[NavigationSuiteItem], config: &NavigationSuiteScaffoldConfig) -> View {
    let rows: Vec<View> = items
        .iter()
        .map(|item| {
            let label =
                Text(item.label.clone().unwrap_or_default()).size(theme().typography.label_large);
            NavigationDrawerItem(
                label,
                item.selected,
                {
                    let cb = item.on_click.clone();
                    move || cb()
                },
                NavigationDrawerItemConfig {
                    icon: Some(item.icon.clone()),
                    badge: item.badge.clone(),
                    enabled: item.enabled,
                    interaction_source: item.interaction_source.clone(),
                    ..Default::default()
                },
            )
        })
        .collect();
    Box(Modifier::new()
        .width(NavigationDrawerDefaults::WIDTH)
        .fill_max_height()
        .background(config.container_color)
        .padding_values(PaddingValues {
            left: Dp(12.0),
            right: Dp(12.0),
            top: Dp(12.0),
            bottom: Dp(12.0),
        }))
    .child(Column(Modifier::new().fill_max_width().gap(Dp(4.0))).with_children(rows))
}

/// Adaptive navigation scaffold: shows a navigation bar on compact windows and
/// a navigation rail (or drawer) on wider ones, around the screen content.
/// Mirrors Compose's `NavigationSuiteScaffold`.
pub fn NavigationSuiteScaffold(
    items: Vec<NavigationSuiteItem>,
    content: View,
    config: NavigationSuiteScaffoldConfig,
) -> View {
    let layout_type = config.layout_type.resolved();
    let root = Modifier::new()
        .fill_max_size()
        .background(config.container_color)
        .then(config.modifier.clone());
    if layout_type.is_bar() {
        Column(root).child((
            Box(Modifier::new().weight(1.0).fill_max_width()).child(content),
            suite_bar(
                &items,
                layout_type == NavigationSuiteType::ShortNavigationBarMedium,
                &config,
            ),
        ))
    } else if layout_type == NavigationSuiteType::NavigationDrawer {
        Row(root).child((
            suite_drawer(&items, &config),
            Box(Modifier::new().weight(1.0).fill_max_height()).child(content),
        ))
    } else {
        let rail = match layout_type {
            NavigationSuiteType::WideNavigationRailExpanded => {
                suite_wide_rail(&items, true, &config)
            }
            NavigationSuiteType::WideNavigationRailCollapsed => {
                suite_wide_rail(&items, false, &config)
            }
            _ => suite_rail(&items, &config),
        };
        Row(root).child((
            rail,
            Box(Modifier::new().weight(1.0).fill_max_height()).child(content),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use repose_core::runtime::ComposeGuard;
    use repose_core::scope::Scope;

    #[test]
    fn auto_type_follows_window_width() {
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        scope.run(|| {
            locals::set_window_size_class_default(locals::WindowSizeClass {
                width: WidthClass::Compact,
                height: HeightClass::Medium,
                ..Default::default()
            });
            assert_eq!(
                NavigationSuiteScaffoldDefaults::navigation_suite_type(),
                NavigationSuiteType::ShortNavigationBarCompact
            );
            locals::set_window_size_class_default(locals::WindowSizeClass {
                width: WidthClass::Expanded,
                height: HeightClass::Medium,
                ..Default::default()
            });
            assert_eq!(
                NavigationSuiteScaffoldDefaults::navigation_suite_type(),
                NavigationSuiteType::WideNavigationRailCollapsed
            );
        });
        drop(guard);
        scope.dispose();
    }
}
