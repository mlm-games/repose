#![allow(non_snake_case)]

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use repose_core::*;
use repose_ui::pager::{PagerConfig, PagerPageSize, PagerState, VerticalPager};
use repose_ui::{Box, ViewExt};

use super::*;

/// Page count of the wrapping wheel (Compose `InfinitePageCount`).
const INFINITE_PAGE_COUNT: usize = 100_000;

static SCROLL_FIELD_IDS: AtomicU64 = AtomicU64::new(0);

/// State of a [`ScrollField`] wheel (Compose `ScrollFieldState`).
pub struct ScrollFieldState {
    id: u64,
    item_count: usize,
    pager: Rc<PagerState>,
}

impl ScrollFieldState {
    pub fn new(item_count: usize, index: usize) -> Rc<Self> {
        let count = item_count.max(1);
        let index = index.min(count - 1);
        let middle = INFINITE_PAGE_COUNT / 2;
        let pager = Rc::new(PagerState::new(INFINITE_PAGE_COUNT));
        pager.scroll_to_page(middle - middle % count + index);
        Rc::new(Self {
            id: SCROLL_FIELD_IDS.fetch_add(1, Ordering::Relaxed),
            item_count: count,
            pager,
        })
    }

    pub fn item_count(&self) -> usize {
        self.item_count
    }

    /// The index of the option closest to the snap position.
    pub fn selected_option(&self) -> usize {
        self.pager.current_page() % self.item_count
    }

    /// Option the wheel will settle on once any scroll finishes
    /// (Compose `targetOption`).
    pub fn target_option(&self) -> usize {
        self.pager.target_page() % self.item_count
    }

    pub fn is_scroll_in_progress(&self) -> bool {
        self.pager.is_animating() || self.pager.current_page_offset_fraction() != 0.0
    }

    /// Jump to an option (Compose `scrollToOption`).
    pub fn scroll_to_option(&self, option: usize) {
        self.pager.scroll_to_page(self.target_page_for(option));
    }

    /// Animate to an option (Compose `animateScrollToOption`).
    pub fn animate_scroll_to_option(&self, option: usize) {
        self.pager
            .animate_scroll_to_page(self.target_page_for(option), theme().motion.fast_spatial);
    }

    /// Nearest page showing `option`, so a short move never wraps the long way.
    fn target_page_for(&self, option: usize) -> usize {
        let option = option.min(self.item_count - 1) as isize;
        let current = self.pager.current_page();
        let delta = option - (current % self.item_count) as isize;
        (current as isize + delta).max(0) as usize
    }
}

/// Configuration for [`ScrollField`].
#[derive(Clone)]
pub struct ScrollFieldConfig {
    pub modifier: Modifier,
    pub enabled: bool,
    /// Height of one item slot, also the distance between item centers
    /// (Compose `ScrollFieldDefaults.ItemHeight`).
    pub item_height: Dp,
    /// Height of the wheel (Compose `ScrollFieldDefaults.ScrollFieldHeight`).
    pub height: Dp,
    pub container_color: Color,
    pub selected_color: Color,
    pub unselected_color: Color,
    /// Text spoken for the centered option (Compose
    /// `fieldAccessibilityDescription`).
    pub accessibility_description: Option<Rc<dyn Fn(usize) -> String>>,
    pub content_description: Option<String>,
    pub interaction_source: Option<MutableInteractionSource>,
    pub on_option_change: Option<Rc<dyn Fn(usize)>>,
}

impl std::fmt::Debug for ScrollFieldConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScrollFieldConfig")
            .field("modifier", &self.modifier)
            .field("enabled", &self.enabled)
            .field("item_height", &self.item_height)
            .field("height", &self.height)
            .field("container_color", &self.container_color)
            .field("selected_color", &self.selected_color)
            .field("unselected_color", &self.unselected_color)
            .field(
                "accessibility_description",
                &self.accessibility_description.is_some(),
            )
            .field("content_description", &self.content_description)
            .field("interaction_source", &self.interaction_source.is_some())
            .field("on_option_change", &self.on_option_change.is_some())
            .finish()
    }
}

impl Default for ScrollFieldConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            enabled: true,
            item_height: Dp(52.0),
            height: Dp(120.0),
            container_color: theme().surface_container_lowest,
            selected_color: theme().on_surface,
            unselected_color: theme().outline,
            accessibility_description: None,
            content_description: None,
            interaction_source: None,
            on_option_change: None,
        }
    }
}

/// A vertical wheel of options that snaps the centered one into place
/// (Compose `ScrollField`).
///
/// Drags with inertia, steps on Up and Down, and reports its progress to
/// accessibility services.
pub fn ScrollField(
    state: Rc<ScrollFieldState>,
    config: ScrollFieldConfig,
    item: impl Fn(usize, bool, bool) -> View + 'static,
) -> View {
    let count = state.item_count();
    let enabled = config.enabled;
    let item_height = config.item_height;
    let height = config.height;
    let half_gap = ((height - item_height) * 0.5).max(Dp::ZERO);
    let spec = theme().motion.fast_spatial;
    let selected_color = config.selected_color;
    let unselected_color = config.unselected_color;

    let settled = state.selected_option();
    let last_settled =
        remember_state_with_key(format!("sf_settled_{}", state.id), || Cell::new(settled));
    if last_settled.borrow().get() != settled {
        last_settled.borrow_mut().set(settled);
        if let Some(change) = &config.on_option_change {
            change(settled);
        }
    }

    let page_state = state.pager.clone();
    let item_state = state.pager.clone();
    let item_spec = spec.clone();
    let wheel = VerticalPager(
        format!("scroll_field_{}", state.id),
        state.pager.clone(),
        move |page| {
            let index = page % count;
            let is_selected = page == item_state.current_page();
            let color = if is_selected {
                selected_color
            } else {
                unselected_color
            };
            let click_pager = item_state.clone();
            let click_spec = item_spec.clone();
            let mut row = Modifier::new()
                .fill_max_size()
                .align_items(AlignItems::CENTER)
                .justify_content(JustifyContent::CENTER);
            row = super::util::apply_enabled_click(row, enabled, move || {
                click_pager.animate_scroll_to_page(page, click_spec.clone());
            });
            Box(row).child(with_content_color(color, || {
                item(index, is_selected, enabled)
            }))
        },
        PagerConfig {
            modifier: Modifier::new().fill_max_width().height(height),
            page_size: PagerPageSize::Fixed(item_height),
            content_padding: PaddingValues {
                top: half_gap,
                bottom: half_gap,
                ..Default::default()
            },
            user_scroll_enabled: enabled,
            snap_spec: spec.clone(),
            ..Default::default()
        },
    );

    let key_pager = state.pager.clone();
    let key_spec = spec.clone();
    let progress_pager = state.pager.clone();
    let progress_spec = spec.clone();
    let description = config.accessibility_description.clone();
    let state_description = description
        .as_ref()
        .map(|describe| describe(state.target_option()))
        .unwrap_or_else(|| state.target_option().to_string());

    let mut modifier = config
        .modifier
        .focusable(enabled)
        .on_key_event(move |event: KeyEvent| {
            if event.event_type != KeyEventType::Down {
                return false;
            }
            let direction = match event.key {
                Key::ArrowDown => 1isize,
                Key::ArrowUp => -1,
                _ => return false,
            };
            let target = key_pager.target_page().saturating_add_signed(direction);
            key_pager.animate_scroll_to_page(target, key_spec.clone());
            true
        })
        .on_set_progress(move |value: f32| {
            if value.is_finite() && value >= 0.0 {
                progress_pager
                    .animate_scroll_to_page(value.round() as usize, progress_spec.clone());
            }
        })
        .semantics(Semantics {
            role: Role::Slider,
            label: config.content_description.clone(),
            state_description: Some(state_description),
            progress: Some(ProgressRangeInfo {
                current: state.pager.target_page() as f32,
                min: 0.0,
                max: (INFINITE_PAGE_COUNT - 1) as f32,
                step: Some(1.0),
            }),
            enabled,
            ..Default::default()
        });
    if let Some(source) = &config.interaction_source {
        modifier = modifier.interaction_source(source);
    }

    let shape = theme().shapes.large;
    Box(modifier
        .clip_rounded(shape)
        .background(config.container_color))
    .child(wheel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use repose_ui::layout::LayoutEngine;
    use repose_ui::{Interactions, Text, TextStyle, ViewExt};
    use std::collections::HashMap;

    fn wheel_view(state: Rc<ScrollFieldState>) -> View {
        ScrollField(
            state,
            ScrollFieldConfig {
                modifier: Modifier::new().width(Dp(96.0)),
                ..Default::default()
            },
            |index, _selected, _enabled| Text(index.to_string()).size(Sp(32.0)),
        )
    }

    #[test]
    fn the_wheel_centers_the_selected_option() {
        let state = ScrollFieldState::new(10, 3);
        let mut engine = LayoutEngine::new();
        // Pin the ambient text metrics: another test on this thread may have
        // left a different density or text scale behind.
        let (scene, _, _) =
            repose_core::locals::with_density(repose_core::locals::Density { scale: 1.0 }, || {
                repose_core::locals::with_text_scale(repose_core::TextScale(1.0), || {
                    engine.layout_frame(
                        &wheel_view(state.clone()),
                        (96, 120),
                        &HashMap::new(),
                        &Interactions::default(),
                        None,
                    )
                })
            });
        let center = scene.nodes.iter().find_map(|node| match node {
            SceneNode::Text { text, rect, .. } if text.as_ref() == "3" => {
                Some(rect.y + rect.h * 0.5)
            }
            _ => None,
        });
        let center = center.expect("selected item painted");
        assert!(
            (center - 60.0).abs() < 2.0,
            "selected option centered in the 120dp wheel, got {center}"
        );
    }

    #[test]
    fn arrow_keys_step_the_wheel() {
        use repose_ui_test::UiTest;

        let state = ScrollFieldState::new(10, 0);
        let view_state = state.clone();
        let ui = UiTest::new((96, 120), move || wheel_view(view_state.clone()));
        ui.press_key(Key::Tab);
        ui.press_key(Key::ArrowDown);
        ui.advance_until_idle();
        assert_eq!(state.selected_option(), 1, "arrow down steps one option");
        ui.press_key(Key::ArrowUp);
        ui.advance_until_idle();
        assert_eq!(state.selected_option(), 0, "arrow up steps back");

        let frame = ui.frame();
        let node = frame
            .semantics_nodes
            .iter()
            .find(|node| node.progress.is_some())
            .expect("wheel exposes its progress");
        assert_eq!(node.state_description.as_deref(), Some("0"));
    }

    #[test]
    fn state_scrolls_and_wraps_between_options() {
        let state = ScrollFieldState::new(10, 0);
        state.animate_scroll_to_option(9);
        assert_eq!(state.target_option(), 9);
        assert_eq!(state.selected_option(), 0);
        state.scroll_to_option(9);
        assert_eq!(state.selected_option(), 9);
        state.scroll_to_option(0);
        assert_eq!(state.selected_option(), 0);
    }
}
