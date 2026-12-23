#![allow(non_snake_case)]
//! # Views, Modifiers, and Layout
//!
//! Repose UI is built around three core ideas:
//!
//! - `View`: an immutable description of a UI node (cheap to rebuild every frame).
//! - `Modifier`: layout, styling, and interaction hints attached to a `View`.
//! - Incremental layout + paint via a persistent engine:
//!   composition produces a new `View` tree each frame; `LayoutEngine`
//!   reconciles it into a persistent `ViewTree` (`repose-tree`) and runs
//!   incremental Taffy layout + paint (with scopes, dirty sets, and paint caches).
//!
//! ## Views
//!
//! A `View` is a lightweight value that describes *what* to show, not *how* it is
//! rendered. It is cheap to create; you rebuild the description each frame
//! (Compose-style). Identity and layout state live in the persistent tree, not
//! in the `View` values themselves.
//!
//! ```rust,ignore
//! use repose_core::*;
//! use repose_ui::*;
//!
//! fn Counter(count: i32, on_inc: impl Fn() + 'static) -> View {
//!     Column(Modifier::new().padding(16.0.dp())).child((
//!         Text(format!("Count = {count}")),
//!         Button("Increment".into_children(), on_inc),
//!     ))
//! }
//! ```
//!
//! Internally, a `View` has:
//!
//! - `id: ViewId` - assigned during composition / layout.
//! - `kind: ViewKind` - which widget it is (Text, Button, etc.).
//! - `modifier: Modifier` - layout/styling/interaction metadata.
//! - `children: Vec<View>` - owned child views.
//!
//! Views are *pure data*: they do not hold state or platform handles.
//! State lives in signals / `remember_*`; platform integration is in
//! `repose-platform` / `repose-app`.
//!
//! ## Modifiers
//!
//! `Modifier` describes *how* a view participates in layout and hit-testing:
//!
//! - Size: `size`, `width`, `height`, `min_*`, `max_*`, `fill_max_*`
//! - Box model: `padding`, `padding_values`, margins
//! - Visuals: `background`, `border`, `clip_rounded`, `alpha`, `transform`, layers
//! - Flex / grid: `flex_*`, `align_*`, `justify_*`, `grid`, `grid_span`
//! - Positioning: `absolute()`, `offset(..)`
//! - Scroll: `vertical_scroll` / `horizontal_scroll` / `scrollable`, `nested_scroll_connection`
//! - Interaction: `clickable()`, pointer callbacks, `semantics`
//! - Custom paint: `painter` (used by `repose-canvas`)
//! - Incremental helpers: `key`, `repaint_boundary`, `scope!` (core)
//!
//! Modifiers are mapped to Taffy `Style` inside `LayoutEngine`. Values are in
//! density-independent pixels (dp) and converted to physical px via `Density`.
//!
//! ## Layout + paint
//!
//! Public entry:
//!
//! ```rust,ignore
//! pub fn layout_and_paint(
//!     root: &View,
//!     size_px: (u32, u32),
//!     textfield_states: &HashMap<u64, Rc<RefCell<TextFieldState>>>,
//!     interactions: &Interactions,
//!     focused: Option<u64>,
//! ) -> (Scene, Vec<HitRegion>, Vec<SemNode>);
//! ```
//!
//! This is a thin thread-local wrapper around `LayoutEngine::layout_frame`, which:
//!
//! 1. Reconciles `root` into the persistent `ViewTree` (stable `NodeId`s, content +
//!    subtree hashes, dirty set, generation GC).
//! 2. Syncs dual Taffy trees (root + per-`scope!` `ScopeLayoutTree`s).
//! 3. Computes layout (measure callbacks, constraint equality skip for scopes).
//! 4. Walks the tree to emit `SceneNode`s, `HitRegion`s, and `SemNode`s, with
//!    paint-cache hits on `repaint_boundary` / scopes, culling, nested scroll, etc.
//!
//! Prefer `scope!`, stable keys, and `repaint_boundary` on expensive subtrees so
//! the incremental engine can skip work.

pub mod adaptive;
pub mod anim;
pub mod anim_ext;
pub mod color_picker;
pub(crate) mod hit_testing;
pub use hit_testing::{
    HitRegionSnapshot, dispatch_keyboard_action, hit_region_contains, hit_region_extended_contains,
    hit_region_local_rect, hit_region_pointer_coordinates, hit_region_to_local,
    hit_region_transformed_origin, hit_region_world_rect, hit_test_disabled_clickable_above,
    hit_test_enabled_frame, hit_test_frame, hit_test_frame_path, hit_test_frame_regions,
    hit_test_touch_path,
};
pub mod layout;
pub use layout::IntrinsicSizeMode;
pub mod lazy;
pub mod selection;
pub mod subcompose;
#[allow(deprecated)]
pub use lazy::{
    LazyColumn, LazyHorizontalGrid, LazyRow, LazyVerticalGrid, LazyVerticalStaggeredGrid,
    MeasuredLazyColumn, SimpleList,
};
pub mod lazy_states;
pub use lazy_states::{
    ItemHeight, LazyColumnConfig, LazyColumnState, LazyGridConfig, LazyGridState, LazyRowConfig,
    LazyRowState, LazyVerticalStaggeredGridConfig, LazyVerticalStaggeredGridState,
};
pub use seekable::{SeekableTransitionScope, SeekableTransitionState};
pub use subcompose::{
    BoxWithConstraints, SubcomposeLayout, box_with_constraints_with_key, subcompose_hash_key,
    subcompose_layout_with_slots, subcompose_with_key, subcompose_with_key_slots,
};
pub mod overlay;
pub mod pager;
pub mod scroll;
pub mod scrollbar_fade;
pub mod scrollbar_repeat;
pub mod seekable;
pub mod window_v2;
pub mod windowing;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use repose_core::*;

pub(crate) mod text_selection;
pub mod textfield;
use repose_core::locals;
pub use selection::{SelectableText, SelectableTextExt};
pub use textfield::{
    BasicSecureTextField, BasicTextField, KeyboardOptions, TextFieldConfig, TextFieldState,
};

thread_local! {
    static LAYOUT_ENGINE: RefCell<layout::LayoutEngine> =
        RefCell::new(layout::LayoutEngine::new());
}

#[derive(Default)]
pub struct Interactions {
    pub hover: Option<u64>,
    pub hover_ancestors: std::collections::HashSet<u64>,
    pub pressed: HashSet<u64>,
}

pub fn Box(modifier: Modifier) -> View {
    View::new(0, ViewKind::Box).modifier(modifier)
}

pub fn Row(modifier: Modifier) -> View {
    View::new(0, ViewKind::Row).modifier(modifier)
}

/// Scope receiver for building `Row` children with row-only capabilities,
/// mirroring Compose's `RowScope`.
///
/// Obtain one only inside [`row_scope`], whose closure signature keeps the
/// reference from escaping, then attach the returned children to a `Row`:
/// ```ignore
/// Row(Modifier::new()).children(row_scope(|s| vec![
///     s.align_by_baseline(Text("Ag").size(32.0)),
///     Text("Ag").size(16.0),
/// ]))
/// ```
/// Children built outside a scope (plain `View`s) mix freely with scoped
/// ones; only `align_by_*` children participate in baseline alignment.
pub struct RowScope {
    _private: (),
}

impl RowScope {
    /// Align this child by its first text baseline within the `Row`
    /// (Compose `RowScope.alignByBaseline`). Siblings without a baseline
    /// request keep their normal cross-axis alignment.
    pub fn align_by_baseline(&self, view: View) -> View {
        self.align_by(view, BaselineAlign::FirstBaseline)
    }

    /// Align this child by its last text baseline within the `Row`
    /// (Compose `RowScope.alignBy(LastBaseline)`).
    pub fn align_by_last_baseline(&self, view: View) -> View {
        self.align_by(view, BaselineAlign::LastBaseline)
    }

    /// Align this child by the given baseline (Compose `RowScope.alignBy`).
    pub fn align_by(&self, mut view: View, line: BaselineAlign) -> View {
        view.modifier.baseline_align = Some(line);
        view
    }
}

/// Run `content` with a [`RowScope`] receiver and collect the children.
/// The scope reference cannot escape the closure; use the result as (part
/// of) a `Row`'s children.
pub fn row_scope<R>(content: impl FnOnce(&RowScope) -> R) -> R {
    content(&RowScope { _private: () })
}

pub fn Column(modifier: Modifier) -> View {
    View::new(0, ViewKind::Column).modifier(modifier)
}

/// Configuration for [`FlowRow`]. M3-style config: construct with
/// `..Default::default()` so future options don't break callers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowRowConfig {
    /// Pack lines to balance their lengths instead of filling each line
    /// greedily (taffy 0.14 `FlexWrap::Balance`). Best for chip/tag clouds.
    pub balanced: bool,
    /// Minimum number of lines; balanced items spread into at least this
    /// many lines. `1` (default) leaves the count to layout.
    pub min_lines: u16,
}

impl Default for FlowRowConfig {
    fn default() -> Self {
        Self {
            balanced: false,
            min_lines: 1,
        }
    }
}

/// Configuration for [`FlowColumn`]. See [`FlowRowConfig`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowColumnConfig {
    /// Pack lines to balance their lengths (taffy 0.14 `FlexWrap::Balance`).
    pub balanced: bool,
    /// Minimum number of lines. `1` (default) leaves the count to layout.
    pub min_lines: u16,
}

impl Default for FlowColumnConfig {
    fn default() -> Self {
        Self {
            balanced: false,
            min_lines: 1,
        }
    }
}

/// A horizontally-oriented flow layout that wraps children to new rows when
/// they exceed the available width. Equivalent to `Row` with `flex_wrap(Wrap)`.
/// Tune via [`FlowRowConfig`] (e.g. balanced packing).
pub fn FlowRow(modifier: Modifier, config: FlowRowConfig) -> View {
    let mut modifier = modifier.flex_wrap(if config.balanced {
        FlexWrap::Balance
    } else {
        FlexWrap::Wrap
    });
    modifier.flex_line_count = Some(config.min_lines.max(1));
    Row(modifier)
}

/// Flipped container (identical to `Column`).
/// Deprecated: use `Column` directly.
#[deprecated = "Use Column instead (identical behavior)"]
pub fn Stack(modifier: Modifier) -> View {
    Column(modifier)
}

/// A vertically-oriented flow layout that wraps children to new columns when
/// they exceed the available height. Equivalent to `Column` with `flex_wrap(Wrap)`.
/// Tune via [`FlowColumnConfig`] (e.g. balanced packing).
pub fn FlowColumn(modifier: Modifier, config: FlowColumnConfig) -> View {
    let mut modifier = modifier.flex_wrap(if config.balanced {
        FlexWrap::Balance
    } else {
        FlexWrap::Wrap
    });
    modifier.flex_line_count = Some(config.min_lines.max(1));
    Column(modifier)
}

/// Centers children both axes inside this Box.
/// (Compose `Box(contentAlignment = Alignment.Center)`.)
/// Uses *safe* centering so overflowing content stays reachable inside
/// scroll containers instead of spilling past both edges.
pub fn Center(modifier: Modifier) -> View {
    Box(modifier.content_alignment_safe(Alignment::Center))
}

pub fn ZStack(modifier: Modifier) -> View {
    View::new(0, ViewKind::ZStack).modifier(modifier)
}

pub fn OverlayHost(modifier: Modifier) -> View {
    View::new(0, ViewKind::OverlayHost).modifier(modifier)
}

#[deprecated = "Use Modifier::vertical_scroll instead"]
pub fn Scroll(modifier: Modifier) -> View {
    View::new(0, ViewKind::Box).modifier(modifier.vertical_scroll(ScrollAxisBinding {
        show_scrollbar: true,
        ..Default::default()
    }))
}

fn ambient_text_fields() -> (
    Sp,
    Option<&'static str>,
    FontWeight,
    FontStyle,
    Sp,
    Sp,
    Option<std::sync::Arc<str>>,
) {
    let style = locals::text_style();
    let size = locals::text_size().unwrap_or_else(|| match &style {
        Some(s) if s.font_size != Sp::ZERO => s.font_size,
        _ => Sp(16.0),
    });
    let weight = style
        .as_ref()
        .and_then(|s| s.font_weight)
        .map(FontWeight)
        .unwrap_or(FontWeight::NORMAL);
    let font_style = match style.as_ref().and_then(|s| s.font_style) {
        Some(1) => FontStyle::Italic,
        _ => FontStyle::Normal,
    };
    let letter_spacing = style.as_ref().map(|s| s.letter_spacing).unwrap_or(Sp::ZERO);
    let line_height = style.as_ref().map(|s| s.line_height).unwrap_or(Sp::ZERO);
    let font_variation = style
        .as_ref()
        .and_then(|s| s.font_variation_settings.as_deref())
        .map(std::sync::Arc::<str>::from);
    (
        size,
        locals::font_family_default().or(Some("sans-serif")),
        weight,
        font_style,
        letter_spacing,
        line_height,
        font_variation,
    )
}

pub fn Text(text: impl Into<String>) -> View {
    let (
        font_size,
        font_family,
        font_weight,
        font_style,
        letter_spacing,
        line_height,
        font_variation,
    ) = ambient_text_fields();
    View::new(
        0,
        ViewKind::Text {
            text: text.into(),
            color: locals::content_color(),
            // Sp (converted to px in layout/paint, including TextScale).
            font_size,
            soft_wrap: true,
            max_lines: None,
            min_lines: 1,
            overflow: TextOverflow::Clip,
            font_family,
            annotations: None,
            text_align: TextAlign::Start,
            font_weight,
            font_style,
            text_decoration: TextDecoration::default(),
            letter_spacing,
            line_height,
            url: None,
            font_variation_settings: font_variation.clone(),
            draw_style: DrawStyle::Fill,
            inline_content: None,
        },
    )
}

/// Create a text view with rich text spans (AnnotatedString).
///
/// Each span can override color and font_size for a range of text.
pub fn AnnotatedText(annotated: AnnotatedString) -> View {
    let annotations: Option<std::sync::Arc<[TextSpan]>> = if annotated.spans.is_empty() {
        None
    } else {
        Some(annotated.layout_spans())
    };
    let inline_content: Option<std::sync::Arc<[repose_core::text::InlineTextSpan]>> =
        if annotated.inline_content.is_empty() {
            None
        } else {
            Some(annotated.inline_content.clone())
        };
    let inline_views: Vec<View> = annotated
        .inline_content
        .iter()
        .map(|span| {
            Box(Modifier::new()
                .absolute()
                .width(span.placeholder.width.to_dp())
                .height(span.placeholder.height.to_dp()))
            .child(span.content.clone())
        })
        .collect();
    let (
        font_size,
        font_family,
        font_weight,
        font_style,
        letter_spacing,
        line_height,
        font_variation,
    ) = ambient_text_fields();
    View::new(
        0,
        ViewKind::Text {
            text: annotated.text,
            color: locals::content_color(),
            font_size,
            soft_wrap: true,
            max_lines: None,
            min_lines: 1,
            overflow: TextOverflow::Clip,
            font_family,
            annotations,
            text_align: TextAlign::Start,
            font_weight,
            font_style,
            text_decoration: TextDecoration::default(),
            letter_spacing,
            line_height,
            url: None,
            font_variation_settings: font_variation.clone(),
            draw_style: DrawStyle::Fill,
            inline_content,
        },
    )
    .with_children(inline_views)
}

pub fn Spacer() -> View {
    Box(Modifier::new())
}

pub fn Space(modifier: Modifier) -> View {
    Box(modifier)
}

pub fn Grid(
    columns: usize,
    modifier: Modifier,
    children: Vec<View>,
    row_gap: Dp,
    column_gap: Dp,
) -> View {
    Column(modifier.grid(columns, row_gap, column_gap)).with_children(children)
}

static DRAGVALUE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A drag-to-change numeric value field (like egui's `DragValue`).
///
/// Click and drag left/right to change the value. Displays the current value
/// as centered text in a bordered box.
pub fn DragValue(
    value: f32,
    range: (f32, f32),
    speed: f32,
    on_change: impl Fn(f32) + 'static,
) -> View {
    let id = DRAGVALUE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let drag_start_x = remember_mutable_with_key(format!("dv_dsx_{}", id), || 0.0f32);
    let drag_start_val = remember_mutable_with_key(format!("dv_dsv_{}", id), || 0.0f32);
    let is_dragging = remember_mutable_with_key(format!("dv_drg_{}", id), || false);

    let oc = Rc::new(on_change);
    let min = range.0;
    let max = range.1;
    let cur = value;

    let th = locals::theme();

    Box(Modifier::new()
        .min_width(Dp(48.0))
        .height(Dp(28.0))
        .background(th.surface_container)
        .border(Dp(1.0), th.outline, Dp(4.0))
        .clip_rounded(Dp(4.0))
        .padding_values(PaddingValues {
            left: Dp(4.0),
            right: Dp(4.0),
            top: Dp::ZERO,
            bottom: Dp::ZERO,
        })
        .on_pointer_down({
            let dsx = drag_start_x.clone();
            let dsv = drag_start_val.clone();
            let drg = is_dragging.clone();
            move |pe: PointerEvent| {
                drg.set(true);
                dsx.set(pe.position_in_window().x);
                dsv.set(cur);
            }
        })
        .on_pointer_move({
            let dsx = drag_start_x.clone();
            let dsv = drag_start_val.clone();
            let drg = is_dragging.clone();
            let oc = oc.clone();
            move |pe: PointerEvent| {
                if !drg.with(|v| *v) {
                    return;
                }
                let start_x = dsx.with(|v| *v);
                let start_val = dsv.with(|v| *v);
                let new_val =
                    (start_val + (pe.position_in_window().x - start_x) * speed).clamp(min, max);
                (oc)(new_val);
            }
        })
        .on_pointer_up({
            let drg = is_dragging.clone();
            move |_pe: PointerEvent| {
                drg.set(false);
            }
        })
        .on_pointer_cancel({
            let drg = is_dragging.clone();
            move |_pe: PointerEvent| {
                drg.set(false);
            }
        })
        .cursor(CursorIcon::EwResize))
    .child(
        Text(format_value(value))
            .size(Sp(13.0))
            .color(th.on_surface)
            .single_line()
            .overflow_ellipsize(),
    )
}

fn format_value(v: f32) -> String {
    if (v - v.round()).abs() < 1e-6 {
        format!("{}", v.round() as i64)
    } else if (v * 10.0 - (v * 10.0).round()).abs() < 1e-6 {
        format!("{:.1}", v)
    } else {
        format!("{:.2}", v)
    }
}

pub fn Image(modifier: Modifier, handle: ImageHandle) -> View {
    View::new(
        0,
        ViewKind::Image {
            handle,
            tint: Color::WHITE,
            fit: ImageFit::Contain,
            filter: ImageFilter::Linear,
            source_rect: None,
            alignment: ImageAlignment::Center,
        },
    )
    .modifier(modifier)
}

/// Embedded GPU callback (like `egui::PaintCallback`).
pub fn Embedded(modifier: Modifier, payload: PaintCallbackPayload) -> View {
    let mut m = modifier.paint_callback(payload);
    let has_size = m.size.is_some()
        || m.width.is_some()
        || m.height.is_some()
        || m.fill_max.is_some()
        || m.fill_max_w.is_some()
        || m.fill_max_h.is_some();
    if !has_size {
        m = m.size(Dp(100.0), Dp(100.0));
    }
    Box(m)
}

pub trait ImageExt {
    fn image_tint(self, c: Color) -> View;
    fn image_fit(self, fit: ImageFit) -> View;
    fn image_filter(self, filter: ImageFilter) -> View;
    fn image_source_rect(self, source_rect: ImageSourceRect) -> View;
    fn image_alignment(self, alignment: ImageAlignment) -> View;
}
impl ImageExt for View {
    fn image_tint(mut self, c: Color) -> View {
        if let ViewKind::Image { tint, .. } = &mut self.kind {
            *tint = c;
            self.image_tint_explicit = true;
        }
        self
    }
    fn image_fit(mut self, fit: ImageFit) -> View {
        if let ViewKind::Image { fit: f, .. } = &mut self.kind {
            *f = fit;
        }
        self
    }
    fn image_filter(mut self, filter: ImageFilter) -> View {
        if let ViewKind::Image { filter: f, .. } = &mut self.kind {
            *f = filter;
        }
        self
    }
    fn image_source_rect(mut self, source: ImageSourceRect) -> View {
        if let ViewKind::Image { source_rect, .. } = &mut self.kind {
            *source_rect = Some(source);
        }
        self
    }
    fn image_alignment(mut self, alignment: ImageAlignment) -> View {
        if let ViewKind::Image {
            alignment: current, ..
        } = &mut self.kind
        {
            *current = alignment;
        }
        self
    }
}

/// Extension trait for child building
pub trait ViewExt: Sized {
    fn child(self, children: impl IntoChildren) -> Self;
}

impl ViewExt for View {
    fn child(mut self, children: impl IntoChildren) -> Self {
        self.children.extend(children.into_children());
        self
    }
}

pub trait IntoChildren {
    fn into_children(self) -> Vec<View>;
}

impl IntoChildren for View {
    fn into_children(self) -> Vec<View> {
        vec![self]
    }
}

impl IntoChildren for Vec<View> {
    fn into_children(self) -> Vec<View> {
        self
    }
}

impl<const N: usize> IntoChildren for [View; N] {
    fn into_children(self) -> Vec<View> {
        self.into()
    }
}

// Tuple implementations
macro_rules! impl_into_children_tuple {
    ($($idx:tt $t:ident),+) => {
        impl<$($t: IntoChildren),+> IntoChildren for ($($t,)+) {
            fn into_children(self) -> Vec<View> {
                let mut v = Vec::new();
                $(v.extend(self.$idx.into_children());)+
                v
            }
        }
    };
}

impl_into_children_tuple!(0 A);
impl_into_children_tuple!(0 A, 1 B);
impl_into_children_tuple!(0 A, 1 B, 2 C);
impl_into_children_tuple!(0 A, 1 B, 2 C, 3 D);
impl_into_children_tuple!(0 A, 1 B, 2 C, 3 D, 4 E);
impl_into_children_tuple!(0 A, 1 B, 2 C, 3 D, 4 E, 5 F);
impl_into_children_tuple!(0 A, 1 B, 2 C, 3 D, 4 E, 5 F, 6 G);
impl_into_children_tuple!(0 A, 1 B, 2 C, 3 D, 4 E, 5 F, 6 G, 7 H);

/// Reconcile `root` into the thread-local `LayoutEngine` and run incremental
/// layout + paint for this frame.
pub fn layout_and_paint(
    root: &View,
    size_px_u32: (u32, u32),
    textfield_states: &HashMap<u64, Rc<RefCell<TextFieldState>>>,
    interactions: &Interactions,
    focused: Option<u64>,
) -> (Scene, Vec<HitRegion>, Vec<SemNode>) {
    let result = LAYOUT_ENGINE.with(|engine| {
        engine
            .borrow_mut()
            .layout_frame(root, size_px_u32, textfield_states, interactions, focused)
    });
    textfield::prune_textfield_registries();
    result
}

/// Return the [`LayoutStats`] from the most recent `layout_and_paint` call on
/// this thread. Used by the inspector / HUD to report real layout+paint timing
/// and cache counters instead of a hardcoded estimate.
pub fn last_layout_stats() -> layout::LayoutStats {
    LAYOUT_ENGINE.with(|engine| engine.borrow().stats.clone())
}

/// Drop the retained layout/paint tree on this thread.
///
/// Tests and hot reload use this to start a composition from an empty engine;
/// the next `layout_and_paint` rebuilds it from the passed root.
pub fn reset_layout_engine() {
    LAYOUT_ENGINE.with(|engine| *engine.borrow_mut() = layout::LayoutEngine::new());
}

pub use layout::LayoutStats;

/// Recolor every text glyph and image in a pre-built subtree. This is the
/// `LocalContentColor` mechanism for views constructed outside a
/// `with_content_color` scope (their text color was already baked in).
pub fn tint_content(mut view: View, color: Color) -> View {
    fn walk(view: &mut View, color: Color) {
        let text_explicit = view.text_color_explicit;
        let tint_explicit = view.image_tint_explicit;
        match &mut view.kind {
            ViewKind::Text {
                inline_content: None,
                color: c,
                ..
            } if !text_explicit => *c = color,
            ViewKind::Image { tint, .. } if !tint_explicit => *tint = color,
            _ => {}
        }
        for child in &mut view.children {
            walk(child, color);
        }
    }
    walk(&mut view, color);
    view
}

/// Apply an ambient text style to text nodes that did not set style
/// properties explicitly. This is the paint-time equivalent of wrapping an
/// already-built `View` in `with_text_style`, which cannot reach text that
/// was constructed before the call.
pub fn apply_text_style(mut view: View, style: &repose_core::TextStyle) -> View {
    fn walk(view: &mut View, style: &repose_core::TextStyle) {
        let style_explicit = view.text_style_explicit;
        let color_explicit = view.text_color_explicit;
        if let ViewKind::Text {
            inline_content: None,
            color,
            font_size,
            font_family,
            font_weight,
            font_style,
            text_decoration,
            letter_spacing,
            line_height,
            text_align,
            ..
        } = &mut view.kind
        {
            if let Some(c) = style.color
                && !color_explicit
            {
                *color = c;
            }
            if !style_explicit {
                if style.font_size != Sp::ZERO {
                    *font_size = style.font_size;
                }
                if let Some(f) = style.font_family {
                    *font_family = Some(f);
                }
                if let Some(w) = style.font_weight {
                    *font_weight = FontWeight(w);
                }
                if let Some(s) = style.font_style {
                    *font_style = if s == 1 {
                        FontStyle::Italic
                    } else {
                        FontStyle::Normal
                    };
                }
                if let Some(d) = style.text_decoration {
                    *text_decoration = d;
                }
                if style.letter_spacing != Sp::ZERO {
                    *letter_spacing = style.letter_spacing;
                }
                if style.line_height != Sp::ZERO {
                    *line_height = style.line_height;
                }
                if style.text_align != TextAlign::Unspecified {
                    *text_align = style.text_align;
                }
            }
        }
        for child in &mut view.children {
            walk(child, style);
        }
    }
    walk(&mut view, style);
    view
}

/// Method styling (text sizes are [`Sp`]).
pub trait TextStyle {
    fn color(self, c: Color) -> View;
    fn size(self, size: impl Into<Sp>) -> View;
    fn type_style(self, style: repose_core::TypeStyle) -> View
    where
        Self: Sized,
    {
        let text = self
            .size(style.font_size)
            .font_weight(FontWeight(style.font_weight))
            .line_height(style.line_height)
            .letter_spacing(style.letter_spacing);
        match style.font_family {
            Some(family) => text.font_family(family),
            None => text,
        }
    }
    fn max_lines(self, n: usize) -> View;
    /// Minimum number of lines the text box reserves.
    fn min_lines(self, n: usize) -> View;
    /// Called once per paint with the text's layout result
    /// (Compose `Text(onTextLayout = ...)`).
    fn on_text_layout(self, f: impl Fn(&repose_core::TextLayoutResult) + 'static) -> View;
    /// Per-instance soft-wrap toggle (Compose `Text(softWrap = ...)`).
    fn soft_wrap(self, wrap: bool) -> View;
    fn single_line(self) -> View;
    fn overflow_ellipsize(self) -> View;
    fn overflow_clip(self) -> View;
    fn overflow_visible(self) -> View;
    fn font_family(self, family: &'static str) -> View;
    fn text_align(self, align: TextAlign) -> View;
    fn font_weight(self, weight: FontWeight) -> View;
    fn font_style(self, style: FontStyle) -> View;
    fn text_decoration(self, decoration: TextDecoration) -> View;
    fn letter_spacing(self, spacing: Sp) -> View;
    fn line_height(self, height: Sp) -> View;
    fn url(self, url: impl Into<std::sync::Arc<str>>) -> View;
    fn font_variation_settings(self, settings: &str) -> View;
    fn draw_style(self, style: DrawStyle) -> View;
    /// Faux-bold: fill plus a same-color outline (`width` in em-units,
    /// 0.04 is a good start). For fonts without a bold face.
    fn fill_and_stroke(self, width: f32) -> View;
    /// Godot `font_outline_size` / `font_outline_color`: the fill with a
    /// contrasting outline drawn underneath, in one layout pass. `width` is
    /// em-units and the stroke is centred on the glyph outline, so pass
    /// `2 * outline_px / font_px` to grow `outline_px` outward.
    fn outlined(self, width: f32, color: Color) -> View;
}
impl TextStyle for View {
    fn color(mut self, c: Color) -> View {
        if let ViewKind::Text {
            inline_content: None,
            color: text_color,
            ..
        } = &mut self.kind
        {
            *text_color = c;
            self.text_color_explicit = true;
        }
        self
    }
    fn size(mut self, size: impl Into<Sp>) -> View {
        let size = size.into();
        if let ViewKind::Text {
            inline_content: None,
            font_size: text_size_sp,
            ..
        } = &mut self.kind
        {
            *text_size_sp = size;
        }
        self.text_style_explicit = true;
        self
    }
    fn soft_wrap(mut self, wrap: bool) -> View {
        if let ViewKind::Text {
            inline_content: None,
            soft_wrap,
            ..
        } = &mut self.kind
        {
            *soft_wrap = wrap;
        }
        self
    }
    fn min_lines(mut self, n: usize) -> View {
        if let ViewKind::Text {
            inline_content: None,
            min_lines,
            ..
        } = &mut self.kind
        {
            *min_lines = n;
        }
        self
    }
    fn on_text_layout(mut self, f: impl Fn(&repose_core::TextLayoutResult) + 'static) -> View {
        self.modifier.on_text_layout = Some(std::rc::Rc::new(f));
        self
    }
    fn max_lines(mut self, n: usize) -> View {
        if let ViewKind::Text {
            inline_content: None,
            max_lines,
            soft_wrap,
            ..
        } = &mut self.kind
        {
            *max_lines = Some(n);
            *soft_wrap = true;
        }
        self
    }
    fn single_line(mut self) -> View {
        if let ViewKind::Text {
            inline_content: None,
            soft_wrap,
            max_lines,
            ..
        } = &mut self.kind
        {
            *soft_wrap = false;
            *max_lines = Some(1);
        }
        self
    }
    fn overflow_ellipsize(mut self) -> View {
        if let ViewKind::Text {
            inline_content: None,
            overflow,
            ..
        } = &mut self.kind
        {
            *overflow = TextOverflow::Ellipsis;
        }
        self
    }
    fn overflow_clip(mut self) -> View {
        if let ViewKind::Text {
            inline_content: None,
            overflow,
            ..
        } = &mut self.kind
        {
            *overflow = TextOverflow::Clip;
        }
        self
    }
    fn overflow_visible(mut self) -> View {
        if let ViewKind::Text {
            inline_content: None,
            overflow,
            ..
        } = &mut self.kind
        {
            *overflow = TextOverflow::Visible;
        }
        self
    }
    fn font_family(mut self, family: &'static str) -> View {
        if let ViewKind::Text {
            inline_content: None,
            font_family: ff,
            ..
        } = &mut self.kind
        {
            *ff = Some(family);
        }
        self.text_style_explicit = true;
        self
    }
    fn text_align(mut self, align: TextAlign) -> View {
        if let ViewKind::Text {
            inline_content: None,
            text_align,
            ..
        } = &mut self.kind
        {
            *text_align = align;
        }
        self.text_style_explicit = true;
        self
    }
    fn font_weight(mut self, weight: FontWeight) -> View {
        if let ViewKind::Text {
            inline_content: None,
            font_weight,
            ..
        } = &mut self.kind
        {
            *font_weight = weight;
        }
        self.text_style_explicit = true;
        self
    }
    fn font_style(mut self, style: FontStyle) -> View {
        if let ViewKind::Text {
            inline_content: None,
            font_style,
            ..
        } = &mut self.kind
        {
            *font_style = style;
        }
        self.text_style_explicit = true;
        self
    }
    fn text_decoration(mut self, decoration: TextDecoration) -> View {
        if let ViewKind::Text {
            inline_content: None,
            text_decoration,
            ..
        } = &mut self.kind
        {
            *text_decoration = decoration;
        }
        self.text_style_explicit = true;
        self
    }
    fn letter_spacing(mut self, spacing: Sp) -> View {
        if let ViewKind::Text {
            inline_content: None,
            letter_spacing,
            ..
        } = &mut self.kind
        {
            *letter_spacing = spacing;
        }
        self.text_style_explicit = true;
        self
    }
    fn line_height(mut self, height: Sp) -> View {
        if let ViewKind::Text {
            inline_content: None,
            line_height,
            ..
        } = &mut self.kind
        {
            *line_height = height;
        }
        self.text_style_explicit = true;
        self
    }
    fn url(mut self, url: impl Into<std::sync::Arc<str>>) -> View {
        if let ViewKind::Text {
            inline_content: None,
            url: u,
            text_decoration,
            ..
        } = &mut self.kind
        {
            *u = Some(url.into());
            if !text_decoration.underline && !text_decoration.strikethrough {
                *text_decoration = TextDecoration::UNDERLINE;
            }
        }
        self.text_style_explicit = true;
        self
    }
    fn font_variation_settings(mut self, settings: &str) -> View {
        if let ViewKind::Text {
            inline_content: None,
            font_variation_settings,
            ..
        } = &mut self.kind
        {
            *font_variation_settings = Some(settings.into());
        }
        self.text_style_explicit = true;
        self
    }
    fn draw_style(mut self, style: DrawStyle) -> View {
        if let ViewKind::Text {
            inline_content: None,
            draw_style,
            ..
        } = &mut self.kind
        {
            *draw_style = style;
        }
        self.text_style_explicit = true;
        self
    }
    fn fill_and_stroke(mut self, width: f32) -> View {
        if let ViewKind::Text {
            inline_content: None,
            draw_style,
            ..
        } = &mut self.kind
        {
            *draw_style = DrawStyle::fill_and_stroke(width);
        }
        self.text_style_explicit = true;
        self
    }
    fn outlined(mut self, width: f32, color: Color) -> View {
        if let ViewKind::Text {
            inline_content: None,
            draw_style,
            ..
        } = &mut self.kind
        {
            *draw_style = DrawStyle::fill_and_stroke_with_outline(width, color);
        }
        self.text_style_explicit = true;
        self
    }
}
