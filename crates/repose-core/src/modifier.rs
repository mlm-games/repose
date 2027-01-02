use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use taffy::{
    AlignContent, AlignItems, AlignSelf, Contain, FlexDirection, FlexWrap, JustifyContent,
};

use crate::animation::AnimationSpec;
use crate::color::ColorFilter;
use crate::gesture::DragOrientation;
use crate::indication::IndicationNodeFactory;
use crate::input::{PointerButton, PointerEventKind};
use crate::scroll::ScrollAxis;
use crate::shape::Shape;
use crate::units::{Dp, DpSize};
use crate::view::BlendMode;
use crate::{Brush, Color, CompositingStrategy, PointerEvent, Transform, Vec2};

/// State-driven colors. The most recently started state wins; disabled overrides all states.
#[derive(Clone, Copy, Debug)]
pub struct StateColors {
    pub default: Color,
    pub hovered: Color,
    /// Color while focused.
    pub focused: Color,
    pub pressed: Color,
    pub disabled: Color,
    /// While dragged.
    pub dragged: Color,
}

/// State-driven elevation (levels in [`Dp`]).
/// The most recently started state wins; disabled overrides all states and snaps.
#[derive(Clone, Copy, Debug)]
pub struct StateElevation {
    pub default: Dp,
    pub hovered: Dp,
    pub focused: Dp,
    pub pressed: Dp,
    pub disabled: Dp,
    /// Elevation while the component is being dragged.
    pub dragged: Dp,
}

impl StateColors {
    pub const fn transparent() -> Self {
        Self {
            default: Color::TRANSPARENT,
            hovered: Color::TRANSPARENT,
            focused: Color::TRANSPARENT,
            pressed: Color::TRANSPARENT,
            disabled: Color::TRANSPARENT,
            dragged: Color::TRANSPARENT,
        }
    }
}

impl StateElevation {
    pub const fn zero() -> Self {
        Self {
            default: Dp(0.0),
            hovered: Dp(0.0),
            focused: Dp(0.0),
            pressed: Dp(0.0),
            disabled: Dp(0.0),
            dragged: Dp(0.0),
        }
    }
}

macro_rules! merge_opts {
    ($dst:ident, $src:ident; $($f:ident),+ $(,)?) => {
        $( $dst.$f = $src.$f.or($dst.$f); )+
    };
}
macro_rules! merge_flags {
    ($dst:ident, $src:ident; $($f:ident),+ $(,)?) => {
        $( $dst.$f |= $src.$f; )+
    };
}

macro_rules! impl_option_fields {
    ($ty:ty, $fn:ident) => {
        impl $ty {
            $fn!(replace);
        }
    };
    ($ty:ident) => {
        impl $ty {
            /// Chain another modifier's settings onto this one.
            /// Useful for creating reusable modifier templates.
            pub fn then(mut self, other: Self) -> Self {
                let locked_w = self.size_lock_w;
                let locked_h = self.size_lock_h;
                let fill_locked_w = self.fill_lock_w;
                let fill_locked_h = self.fill_lock_h;
                let saved_width = self.width;
                let saved_height = self.height;
                let saved_fill_max = self.fill_max;
                let saved_fill_max_w = self.fill_max_w;
                let saved_fill_max_h = self.fill_max_h;
                let saved_required_size = self.required_size;
                let saved_padding = self.padding;
                let saved_padding_values = self.padding_values;
                merge_opts!(self, other;
                    key, size, width, height, required_size, wrap_content,
                    padding, padding_values,
                    min_width, min_height, max_width, max_width_fraction, max_height,
                    required_min_width, required_max_width,
                    required_min_height, required_max_height,
                    default_min_width, default_min_height,
                    fill_max, fill_max_w, fill_max_h,
                    background, background_alpha, background_shape, state_colors, state_elevation,
                    border, border_shape,
                    flex_grow, flex_shrink, flex_basis, flex_wrap, flex_dir,
                    flex_line_count,
                    gap, row_gap, column_gap,
                    align_self, justify_content, align_items_container, align_content,
                    baseline_align,
                    clip_rounded, clip_rect, clip_shape, overflow, render_z_index,
                    on_scroll, on_scroll_with_source, touch_scroll_axis, on_scroll_stopped,
                    scrollbar_style,
                    nested_scroll_connection,
                    nested_scroll_chain,
                    scroll,
                    on_pointer_down, on_pointer_move, on_pointer_up,
                    on_pointer_cancel,
                    on_pointer_enter, on_pointer_leave,
                    on_click, on_double_click, on_long_click,
                    on_globally_positioned, on_size_changed, on_text_layout, popup_position,
                    on_key_event, on_preview_key_event, on_ime,
                    semantics, alpha, transform,
                    shared_element,
                    grid, grid_col_span, grid_row_span,
                    position_type,
                    offset_left, offset_right, offset_top, offset_bottom,
                    layout_offset, absolute_layout_offset, size_fraction_offset,
                    margin_left, margin_right, margin_top, margin_bottom,
                    aspect_ratio, intrinsic_width, intrinsic_height,
                    fit_content_width, fit_content_height,
                    contain,
                    painter,
                    paint_callback,
                    layout,
                    blur, graphics_layer, graphics_layer_scope,
                    fill_parent_max_size, padding_from_baseline,
                    shadow, shadow_shape,
                    on_drag_start, on_drag_end, on_drag_enter, on_drag_over, on_drag_leave, on_drop,
                    drag_preview,
                    on_action, cursor, animate_content_size, focus_requester, on_focus_changed,
                    bring_into_view, on_focused_bounds_changed,
                    interaction_source, text_input, text_selection,
                    visible, layout_content, on_set_progress, on_expand, on_collapse,
                    on_dismiss,
                );
                        merge_flags!(self, other;
                    hit_passthrough, inert, input_blocker, modal_overlay, repaint_boundary, click, disabled,
                    propagate_min, focus_group, match_parent_size, size_on_parent_axis, gone,
                );

                // `flex_basis_content` is a plain bool flag: OR like the rest.
                self.flex_basis_content |= other.flex_basis_content;
                if locked_w {
                    self.width = saved_width;
                }
                if locked_h {
                    self.height = saved_height;
                }
                if locked_w || locked_h {
                    self.required_size = saved_required_size;
                }
                if fill_locked_w {
                    self.fill_max_w = saved_fill_max_w;
                }
                if fill_locked_h {
                    self.fill_max_h = saved_fill_max_h;
                }
                if fill_locked_w || fill_locked_h {
                    self.fill_max = saved_fill_max;
                }
                self.padding = match (saved_padding, other.padding) {
                    (Some(a), Some(b)) => Some(Dp(a.0 + b.0)),
                    (Some(a), None) => Some(a),
                    (None, b) => b,
                };
                self.padding_values = match (saved_padding_values, other.padding_values) {
                    (Some(a), Some(b)) => Some(PaddingValues {
                        left: a.left + b.left,
                        top: a.top + b.top,
                        right: a.right + b.right,
                        bottom: a.bottom + b.bottom,
                    }),
                    (Some(a), None) => Some(a),
                    (None, b) => b,
                };
                if !locked_w && other.size_lock_w {
                    let self_pad_w = 2.0 * saved_padding.map(|p| p.0).unwrap_or(0.0)
                        + saved_padding_values
                            .map(|pv| pv.left.0 + pv.right.0)
                            .unwrap_or(0.0);
                    self.outer_pad_w = (self_pad_w.max(0.0) + other.outer_pad_w).max(0.0);
                }
                if !locked_h && other.size_lock_h {
                    let self_pad_h = 2.0 * saved_padding.map(|p| p.0).unwrap_or(0.0)
                        + saved_padding_values
                            .map(|pv| pv.top.0 + pv.bottom.0)
                            .unwrap_or(0.0);
                    self.outer_pad_h = (self_pad_h.max(0.0) + other.outer_pad_h).max(0.0);
                }
                self.size_lock_w |= other.size_lock_w;
                self.size_lock_h |= other.size_lock_h;
                self.fill_lock_w |= other.fill_lock_w;
                self.fill_lock_h |= other.fill_lock_h;
                if self.weight_value.is_none() {
                    self.weight_value = other.weight_value;
                    self.weight_fill = other.weight_fill;
                }
                self.paint_order = other.paint_order;

                if let Some(f) = other.focusable {
                    self.focusable = Some(f);
                }
                if other.indication.is_some() {
                    self.indication = other.indication;
                }
                self.nodes.extend(other.nodes);
                // Always overwrite so `then(z_index(0.0))` resets layering.
                self.z_index = other.z_index;
                self
            }
        }
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ClipOp {
    /// Keep content inside the clip rect (default).
    #[default]
    Intersect,
    /// Remove content inside the clip rect (cutout).
    Difference,
}

/// Controls whether child content is clipped to the parent bounds.
///
/// Analogous to CSS `overflow`:
/// - `Clip` (default): content extending beyond the parent is hidden.
/// - `Visible`: content is allowed to overflow the parent bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Overflow {
    #[default]
    Clip,
    Visible,
}

/// Rectangular clip with a clipping operation.
/// The rect is relative to the element bounds, in [`Dp`].
#[derive(Clone, Copy, Debug)]
pub struct ClipRect {
    pub left: Dp,
    pub top: Dp,
    pub right: Dp,
    pub bottom: Dp,
    pub op: ClipOp,
    /// When true, `left`/`right` are measured inward from the element's end
    /// (right) edge.
    pub from_end: bool,
    /// Optional per-corner radii `[TL, TR, BR, BL]` for the clip region.
    pub radii: Option<[Dp; 4]>,
}

#[derive(Clone, Debug)]
pub struct Border {
    pub width: Dp,
    /// Fill of the border ring. Mirrors Compose `BorderStroke(width, brush)`.
    pub brush: Brush,
    pub radius: [Dp; 4],
    /// Dash on/off lengths. Mirrors Compose `PathEffect.dashPathEffect`.
    pub dash: Option<[Dp; 2]>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PaddingValues {
    pub left: Dp,
    pub right: Dp,
    pub top: Dp,
    pub bottom: Dp,
}

#[derive(Clone, Debug)]
pub struct GridConfig {
    pub columns: usize,
    pub row_gap: Dp,
    pub column_gap: Dp,
}

/// Edge treatment for `Modifier::blur` -> controls how pixels at the edges
/// of the blurred region are handled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BlurredEdgeTreatment {
    /// Clip the blur to the element's bounds and clamp edge pixels
    /// (extend the outermost pixels). This is the Compose default.
    Rectangle,
    /// Allow the blur to extend beyond the element's bounds.
    /// Edge pixels are treated as transparent (decal).
    Unbounded,
}

/// Gaussian blur parameters for `Modifier::blur`.
#[derive(Clone, Copy, Debug)]
pub struct BlurStyle {
    /// Horizontal blur radius in [`Dp`].
    pub radius_x: Dp,
    /// Vertical blur radius in [`Dp`].
    pub radius_y: Dp,
    /// Controls edge pixel behavior.
    pub edge_treatment: BlurredEdgeTreatment,
}

/// Constraints passed to the `Modifier::layout` callback.
/// Mirrors Compose's `Constraints` -> the element's size must fall within
/// `[min_width, max_width]` × `[min_height, max_height]`.
/// A dimension with `INFINITY` max means unbounded in that direction.
/// All values are in [`Dp`].
#[derive(Clone, Copy, Debug)]
pub struct LayoutConstraints {
    pub min_width: Dp,
    pub max_width: Dp,
    pub min_height: Dp,
    pub max_height: Dp,
}

/// Drop-shadow parameters applied to a graphics layer.
///
/// `blur_radius` is the Gaussian blur radius in [`Dp`] (1.0 = subtle, 8.0 = soft,
/// 16.0 = very diffuse). `offset_x`/`offset_y` are the shadow offsets in [`Dp`].
/// `spread` grows (or, when negative, shrinks) the silhouette before blurring.
/// `inset` draws the shadow inside the silhouette (Compose inner shadow).
/// `color` is the shadow color (alpha controls shadow darkness).
#[derive(Clone, Copy, Debug, Default)]
pub struct ShadowSpec {
    pub blur_radius: Dp,
    pub offset_x: Dp,
    pub offset_y: Dp,
    pub color: Color,
    pub spread: Dp,
    pub inset: bool,
}

/// Compose-style graphics layer configuration. Returned by the closure passed
/// to [`Modifier::graphics_layer_with`]; the closure is evaluated every frame,
/// so animating its fields does not require recomposition.
#[derive(Clone, Debug)]
pub struct GraphicsLayerScope {
    pub scale_x: f32,
    pub scale_y: f32,
    pub alpha: f32,
    pub translation_x: Dp,
    pub translation_y: Dp,
    pub rotation_x: f32,
    pub rotation_y: f32,
    pub rotation_z: f32,
    pub camera_distance: f32,
    pub transform_origin_x: f32,
    pub transform_origin_y: f32,
    pub shadow_elevation: Dp,
    pub blend_mode: BlendMode,
    pub color_filter: ColorFilter,
    pub shape: Option<Shape>,
    pub clip: bool,
    pub compositing_strategy: CompositingStrategy,
}

impl Default for GraphicsLayerScope {
    fn default() -> Self {
        Self {
            scale_x: 1.0,
            scale_y: 1.0,
            alpha: 1.0,
            translation_x: Dp::ZERO,
            translation_y: Dp::ZERO,
            rotation_x: 0.0,
            rotation_y: 0.0,
            rotation_z: 0.0,
            camera_distance: 0.0,
            transform_origin_x: 0.5,
            transform_origin_y: 0.5,
            shadow_elevation: Dp::ZERO,
            blend_mode: BlendMode::Alpha,
            color_filter: ColorFilter::None,
            shape: None,
            clip: false,
            compositing_strategy: CompositingStrategy::Auto,
        }
    }
}

#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub enum PositionType {
    Relative,
    Absolute,
}

/// Configuration for a text input field.
#[derive(Clone)]
pub struct TextInputConfig {
    pub state_key: Option<u64>,
    pub hint: String,
    pub multiline: bool,
    /// Reports the edited text and the caret/selection it left behind
    /// (Compose `onValueChange(TextFieldValue)`).
    pub on_change: Option<Rc<dyn Fn(String, std::ops::Range<usize>)>>,
    pub on_submit: Option<Rc<dyn Fn(String)>>,
    pub focus_tracker: Option<Rc<Cell<bool>>>,
    pub value: String,
    pub visual_transformation: Option<Rc<dyn crate::text::VisualTransformation>>,
    /// Transforms text before it is applied to the value
    /// (Compose `InputTransformation`).
    pub input_transformation: Option<Rc<dyn crate::text::InputTransformation>>,
    /// Transforms text for display only (Compose `OutputTransformation`).
    pub output_transformation: Option<Rc<dyn crate::text::OutputTransformation>>,
    /// Controlled selection in byte offsets (Compose `TextFieldValue.selection`).
    pub selection: Option<std::ops::Range<usize>>,
    pub keyboard_type: crate::text::KeyboardType,
    pub capitalization: crate::text::KeyboardCapitalization,
    pub ime_action: crate::text::ImeAction,
    /// Platform keyboard auto-correct hint. `None` = follow platform default
    /// (except password keyboards, which never auto-correct).
    pub auto_correct_enabled: Option<bool>,
    pub spellcheck_enabled: Option<bool>,
    /// When false, the text field is not editable, not focusable, and input is not selectable.
    pub enabled: bool,
    /// When true, the text field can be focused and text can be selected/copied, but not modified.
    pub read_only: bool,
    pub sensitive: bool,
    /// Maximum visible lines. Only effective when `multiline` is true.
    pub max_lines: Option<usize>,
    /// Minimum visible lines. Only effective when `multiline` is true.
    pub min_lines: usize,
    /// Override the cursor color. When None, uses the theme's `on_surface`.
    pub cursor_color: Option<Color>,
    /// Callback invoked after each text layout computation, providing layout details
    /// such as line count and content size.
    pub on_text_layout: Option<Rc<dyn Fn(&crate::text::TextLayoutResult)>>,
    /// Style for the text content (font size, color, weight, etc.).
    /// None = use defaults (16dp, theme color, NORMAL weight).
    pub text_style: Option<crate::text::TextStyle>,
    /// Per-action IME callbacks (onDone, onGo, onNext, etc.).
    /// None = use `on_submit` for all actions.
    pub keyboard_actions: Option<crate::text::KeyboardActions>,
    /// Interaction source for tracking focus/press/hover state.
    pub interaction_source: Option<InteractionSource>,
    /// Line limits (SingleLine or MultiLine). Overrides `multiline`/`max_lines`/`min_lines`.
    pub line_limits: Option<crate::text::TextFieldLineLimits>,
    /// Center the hint in the input area while the field is empty and unfocused.
    pub center_hint_when_empty: bool,
    /// Opacity multiplier for the hint while the field is empty.
    pub hint_alpha: f32,
    /// Vertically center multiline content while every line fits in the viewport.
    pub center_content_vertically: bool,
    /// Selection highlight color override (`LocalTextSelectionColors.background`).
    pub selection_color: Option<Color>,
}

impl Default for TextInputConfig {
    fn default() -> Self {
        Self {
            state_key: None,
            hint: String::new(),
            multiline: false,
            on_change: None,
            on_submit: None,
            focus_tracker: None,
            value: String::new(),
            visual_transformation: None,
            input_transformation: None,
            output_transformation: None,
            selection: None,
            keyboard_type: crate::text::KeyboardType::default(),
            capitalization: crate::text::KeyboardCapitalization::default(),
            ime_action: crate::text::ImeAction::default(),
            auto_correct_enabled: None,
            spellcheck_enabled: None,
            enabled: true,
            read_only: false,
            sensitive: false,
            max_lines: None,
            min_lines: 1,
            cursor_color: None,
            on_text_layout: None,
            text_style: None,
            keyboard_actions: None,
            interaction_source: None,
            line_limits: None,
            center_hint_when_empty: false,
            hint_alpha: 1.0,
            center_content_vertically: false,
            selection_color: None,
        }
    }
}

impl std::fmt::Debug for TextInputConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut s = f.debug_struct("TextInputConfig");
        s.field("hint", &self.hint);
        s.field("multiline", &self.multiline);
        if self.on_change.is_some() {
            s.field("on_change", &"…");
        }
        if self.on_submit.is_some() {
            s.field("on_submit", &"…");
        }
        if self.focus_tracker.is_some() {
            s.field("focus_tracker", &"…");
        }
        s.field("value", &self.value);
        if self.visual_transformation.is_some() {
            s.field("visual_transformation", &"…");
        }
        s.field("keyboard_type", &self.keyboard_type);
        s.field("capitalization", &self.capitalization);
        s.field("ime_action", &self.ime_action);
        s.field("auto_correct_enabled", &self.auto_correct_enabled);
        s.field("enabled", &self.enabled);
        s.field("read_only", &self.read_only);
        s.field("sensitive", &self.sensitive);
        s.field("max_lines", &self.max_lines);
        s.field("min_lines", &self.min_lines);
        s.field("cursor_color", &self.cursor_color);
        if self.on_text_layout.is_some() {
            s.field("on_text_layout", &"…");
        }
        s.finish()
    }
}

/// Intrinsic sizing mode for [`Modifier::intrinsic_width`] and [`Modifier::intrinsic_height`].
/// When set, the node sizes itself to the intrinsic content size in that dimension.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IntrinsicSize {
    Min,
    Max,
}

/// Which text baseline a `Row` child aligns by. Mirrors Compose's
/// `FirstBaseline` / `LastBaseline` alignment lines.
///
/// Set via `RowScope::align_by_baseline` / `align_by_last_baseline`
/// (or `align_by`) inside a `row_scope` block; only meaningful for direct
/// children of a `Row`. Siblings without a baseline request keep their
/// normal alignment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BaselineAlign {
    FirstBaseline,
    LastBaseline,
}

static PRESS_COUNTER: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static INTERACTION_EPOCH: Cell<u64> = const { Cell::new(0) };
}

/// A press identifier for linking Press -> Release/Cancel pairs.
pub type PressId = u64;

/// An interaction event that can be emitted by a [`MutableInteractionSource`].
///
/// Compose-like per-interaction-type hierarchy:
/// - `PressInteraction.Press(position)` / `Release(press)` / `Cancel(press)`
/// - `HoverInteraction.Enter` / `Exit`
/// - `FocusInteraction.Focus` / `Unfocus`
/// - `DragInteraction.Start` / `Stop` / `Cancel`
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Interaction {
    /// A press started at the given position (in local coords).
    /// Carries a unique `PressId` so Release/Cancel can identify which press to end.
    Press(PressId, Vec2),
    /// The press with the given `PressId` was released.
    Release(PressId),
    /// The press with the given `PressId` was cancelled
    /// (e.g. gesture disambiguation, pointer leave during press).
    Cancel(PressId),
    HoverEnter,
    HoverLeave,
    Focus,
    Unfocus,
    DragStart,
    DragStop,
    DragCancel,
}

impl Interaction {
    /// Create a new `Press` with a fresh unique ID and the given position.
    #[inline]
    pub fn new_press(position: Vec2) -> Self {
        Interaction::Press(PRESS_COUNTER.fetch_add(1, Ordering::Relaxed), position)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveInteraction {
    Hover,
    Focus,
    Press,
    Drag,
}

/// Read-only handle to a shared interaction state.
///
/// Use [`MutableInteractionSource::source`] to obtain a read handle, or
/// [`MutableInteractionSource::new`] + `.source()` to create a new source pair.
///
/// Multiple clones share the same underlying state.
#[derive(Clone)]
pub struct InteractionSource {
    pub(crate) state: Rc<RefCell<InteractionState>>,
}

impl InteractionSource {
    pub fn collect_is_pressed(&self) -> bool {
        !self.state.borrow().active_presses.is_empty()
    }
    pub fn collect_is_hovered(&self) -> bool {
        self.state.borrow().hovered
    }
    pub fn collect_is_focused(&self) -> bool {
        self.state.borrow().focused
    }

    /// Focused and keyboard/D-pad input mode (Compose `:focus-visible`).
    pub fn collect_is_focus_visible(&self) -> bool {
        crate::input::is_focus_visible(self.collect_is_focused())
    }

    pub fn collect_is_dragged(&self) -> bool {
        self.state.borrow().dragged > 0
    }
    pub fn collect_latest_interaction(
        &self,
        include_focus: bool,
        include_press: bool,
    ) -> Option<ActiveInteraction> {
        let s = self.state.borrow();
        let mut best: Option<(u64, ActiveInteraction)> = None;
        let mut consider = |seq: u64, kind: ActiveInteraction| {
            if best.is_none_or(|(best_seq, _)| seq >= best_seq) {
                best = Some((seq, kind));
            }
        };
        if s.hovered {
            consider(s.hover_seq, ActiveInteraction::Hover);
        }
        if include_focus && s.focused {
            consider(s.focus_seq, ActiveInteraction::Focus);
        }
        if include_press && !s.active_presses.is_empty() {
            consider(s.press_seq, ActiveInteraction::Press);
        }
        if s.dragged > 0 {
            consider(s.drag_seq, ActiveInteraction::Drag);
        }
        best.map(|(_, kind)| kind)
    }

    pub fn collect_latest_filtered(
        &self,
        allow: impl Fn(ActiveInteraction) -> bool,
    ) -> Option<ActiveInteraction> {
        let s = self.state.borrow();
        let mut best: Option<(u64, ActiveInteraction)> = None;
        let mut consider = |seq: u64, kind: ActiveInteraction| {
            if best.is_none_or(|(best_seq, _)| seq >= best_seq) {
                best = Some((seq, kind));
            }
        };
        if s.hovered && allow(ActiveInteraction::Hover) {
            consider(s.hover_seq, ActiveInteraction::Hover);
        }
        if s.focused && allow(ActiveInteraction::Focus) {
            consider(s.focus_seq, ActiveInteraction::Focus);
        }
        if !s.active_presses.is_empty() && allow(ActiveInteraction::Press) {
            consider(s.press_seq, ActiveInteraction::Press);
        }
        if s.dragged > 0 && allow(ActiveInteraction::Drag) {
            consider(s.drag_seq, ActiveInteraction::Drag);
        }
        best.map(|(_, kind)| kind)
    }
    pub fn collect_last_press_position(&self) -> Option<Vec2> {
        self.state.borrow().last_press_position
    }
    pub fn collect_last_press_id(&self) -> Option<PressId> {
        self.state.borrow().last_press_id
    }
    pub fn collect_active_presses(&self) -> Vec<(PressId, Vec2)> {
        let s = self.state.borrow();
        let mut out: Vec<(PressId, Vec2)> = s
            .active_presses
            .iter()
            .filter_map(|id| s.press_positions.get(id).map(|p| (*id, *p)))
            .collect();
        out.sort_by_key(|(id, _)| *id);
        out
    }
    /// Stable identity: the pointer of the shared state Rc.
    pub fn stable_id(&self) -> *const () {
        Rc::as_ptr(&self.state) as *const ()
    }
    /// Get a mutable handle to the same underlying state.
    /// Both handles share the same `Rc<RefCell<..>>`, so mutations via
    /// the returned `MutableInteractionSource` are reflected here.
    pub fn to_mutable(&self) -> MutableInteractionSource {
        MutableInteractionSource {
            state: self.state.clone(),
        }
    }

    /// Convenience: hard-reset via read handle (same Rc).
    pub fn reset(&self) {
        self.to_mutable().reset();
    }

    /// Convenience: clear hover only via read handle (same Rc).
    pub fn reset_hover(&self) {
        self.to_mutable().reset_hover();
    }
}

pub fn interaction_epoch() -> u64 {
    INTERACTION_EPOCH.with(Cell::get)
}

fn bump_interaction_epoch() {
    INTERACTION_EPOCH.with(|epoch| epoch.set(epoch.get().wrapping_add(1)));
}

/// Mutable handle to a shared interaction state.
///
/// Create one via [`MutableInteractionSource::new`], then pass the read-only
/// [`InteractionSource`] to modifiers via `.interaction_source(&source)`.
///
/// ```ignore
/// let src = remember(MutableInteractionSource::new);
/// m = m.clickable().interaction_source(&src).state_colors(...);
/// ```
#[derive(Clone)]
pub struct MutableInteractionSource {
    pub(crate) state: Rc<RefCell<InteractionState>>,
}

impl std::fmt::Debug for MutableInteractionSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MutableInteractionSource")
            .finish_non_exhaustive()
    }
}

impl MutableInteractionSource {
    pub fn new() -> Self {
        Self {
            state: Rc::new(RefCell::new(InteractionState::default())),
        }
    }

    /// Emit an interaction event, updating the shared state.
    pub fn emit(&self, interaction: Interaction) {
        let changed = {
            let mut s = self.state.borrow_mut();
            let changed = match interaction {
                Interaction::Press(id, pos) => {
                    s.press_positions.insert(id, pos);
                    let inserted = s.active_presses.insert(id);
                    s.last_press_id = Some(id);
                    s.last_press_position = Some(pos);
                    if inserted {
                        s.seq = s.seq.wrapping_add(1);
                        s.press_seq = s.seq;
                    }
                    inserted
                }
                Interaction::Release(id) | Interaction::Cancel(id) => {
                    s.press_positions.remove(&id);
                    if s.active_presses.remove(&id) {
                        true
                    } else if id == 0 {
                        if let Some(any) = s.active_presses.iter().next().copied() {
                            s.active_presses.remove(&any);
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                }
                Interaction::HoverEnter => {
                    let changed = !s.hovered;
                    s.hovered = true;
                    if changed {
                        s.seq = s.seq.wrapping_add(1);
                        s.hover_seq = s.seq;
                    }
                    changed
                }
                Interaction::HoverLeave => {
                    // Presses end on Release/Cancel only. Compose's hoverExit
                    // never cancels a press; cancelling here killed the
                    // ripple as soon as a held pointer drifted off bounds.
                    let changed = s.hovered;
                    s.hovered = false;
                    changed
                }
                Interaction::Focus => {
                    let changed = !s.focused;
                    s.focused = true;
                    if changed {
                        s.seq = s.seq.wrapping_add(1);
                        s.focus_seq = s.seq;
                    }
                    changed
                }
                Interaction::Unfocus => {
                    let changed = s.focused;
                    s.focused = false;
                    changed
                }
                Interaction::DragStart => {
                    let changed = s.dragged == 0;
                    s.dragged = s.dragged.saturating_add(1);
                    s.seq = s.seq.wrapping_add(1);
                    s.drag_seq = s.seq;
                    changed
                }
                Interaction::DragStop | Interaction::DragCancel => {
                    let was = s.dragged;
                    s.dragged = s.dragged.saturating_sub(1);
                    was != s.dragged
                }
            };
            if changed {
                bump_interaction_epoch();
            }
            changed
        };
        if changed {
            // So source-driven paint (ripple, state layers) cannot stick stale.
            crate::frame_clock::request_frame();
        }
    }

    /// Get a read-only handle to the shared state.
    pub fn source(&self) -> InteractionSource {
        InteractionSource {
            state: self.state.clone(),
        }
    }

    /// Hard-reset all interaction flags.
    pub fn reset(&self) {
        let mut s = self.state.borrow_mut();
        *s = InteractionState::default();
        drop(s);
        bump_interaction_epoch();
        crate::frame_clock::request_frame();
    }

    /// Clear hover only (keep press/focus/drag).
    pub fn reset_hover(&self) {
        let mut s = self.state.borrow_mut();
        if s.hovered {
            s.hovered = false;
            drop(s);
            bump_interaction_epoch();
            crate::frame_clock::request_frame();
        }
    }
}

impl Default for MutableInteractionSource {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Default)]
pub(crate) struct InteractionState {
    /// Active press IDs (Press → Release/Cancel pairing).
    active_presses: HashSet<PressId>,
    press_positions: HashMap<PressId, Vec2>,
    hovered: bool,
    focused: bool,
    dragged: u32,
    seq: u64,
    hover_seq: u64,
    focus_seq: u64,
    press_seq: u64,
    drag_seq: u64,
    /// Most recent press position (used by ripple for origin).
    pub(crate) last_press_position: Option<Vec2>,
    /// Most recent press ID.
    pub(crate) last_press_id: Option<PressId>,
}

/// A layout-time child builder. Dimensions and measurements are in physical pixels.
#[doc(hidden)]
pub type LayoutContent =
    Rc<dyn Fn(crate::Vec2, &mut dyn FnMut(&crate::View, f32) -> f32) -> Vec<crate::View>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum WrapContentAxis {
    #[default]
    Both,
    Width,
    Height,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PopupPosition {
    pub offset_px: Vec2,
    pub transform_origin: Vec2,
}

#[derive(Clone, Default)]
pub struct Modifier {
    #[doc(hidden)]
    pub layout_content: Option<LayoutContent>,
    /// Optional stable identity key for this view node.
    ///
    /// If set, `layout_and_paint` will prefer this over child index when assigning stable ViewIds.
    /// This is the “escape hatch” for dynamic lists / conditional UI where index-based identity
    /// would otherwise shift.
    pub key: Option<u64>,
    /// Removes the node from layout entirely (Compose: content leaves the
    /// composition), so spaced arrangements add no gap for it.
    pub gone: bool,

    pub size: Option<DpSize>,
    pub size_on_parent_axis: bool,
    pub width: Option<Dp>,
    pub height: Option<Dp>,
    /// Size this node to its content, aligned with `align`. The flag is
    /// `unbounded`: when true the content is measured with infinite constraints.
    /// Consumed by the layout engine; `None` keeps the normal sizing rules.
    pub wrap_content: Option<(Alignment, bool, WrapContentAxis)>,
    pub size_lock_w: bool,
    pub size_lock_h: bool,
    pub fill_lock_w: bool,
    pub fill_lock_h: bool,
    pub outer_pad_w: f32,
    pub outer_pad_h: f32,
    pub weight_value: Option<f32>,
    pub weight_fill: bool,
    pub required_size: Option<DpSize>,
    pub fill_max: Option<f32>,
    pub fill_max_w: Option<f32>,
    pub fill_max_h: Option<f32>,
    pub padding: Option<Dp>,
    pub padding_values: Option<PaddingValues>,
    pub min_width: Option<Dp>,
    pub min_height: Option<Dp>,
    pub max_width: Option<Dp>,
    pub max_width_fraction: Option<f32>,
    pub max_height: Option<Dp>,
    /// Like [`required_size`] but only for min width. Overrides parent min constraints.
    pub required_min_width: Option<Dp>,
    /// Like [`required_size`] but only for max width. Overrides parent max constraints.
    pub required_max_width: Option<Dp>,
    /// Like [`required_size`] but only for min height. Overrides parent min constraints.
    pub required_min_height: Option<Dp>,
    /// Like [`required_size`] but only for max height. Overrides parent max constraints.
    pub required_max_height: Option<Dp>,
    /// Minimum size that only applies when the incoming constraint is 0 (unconstrained).
    /// Use [`min_width`] for an unconditional minimum.
    pub default_min_width: Option<Dp>,
    pub default_min_height: Option<Dp>,
    pub background: Option<Brush>,
    /// Multiplies the alpha of the background brush/color when painting.
    /// Values outside `0.0..=1.0` are clamped by the painter.
    pub background_alpha: Option<f32>,
    /// Shape the background is painted into. `None` means a plain rectangle.
    pub background_shape: Option<Shape>,
    pub state_colors: Option<StateColors>,
    pub state_elevation: Option<StateElevation>,

    pub border: Option<Border>,
    /// Shape the border follows. `None` means the legacy radius-based border.
    pub border_shape: Option<Shape>,
    pub flex_grow: Option<f32>,
    pub flex_shrink: Option<f32>,
    pub flex_basis: Option<Dp>,
    /// `flex-basis: content` - size from content, ignoring [`flex_basis`](Self::flex_basis).
    /// Maps to taffy's `content` keyword (taffy 0.14+).
    pub flex_basis_content: bool,
    pub flex_wrap: Option<FlexWrap>,
    /// Minimum number of flex lines for a multi-line container (taffy 0.14+).
    /// Transport for flow config; prefer building flows via `FlowRowConfig`.
    pub flex_line_count: Option<u16>,
    pub flex_dir: Option<FlexDirection>,
    pub gap: Option<Dp>,
    pub row_gap: Option<Dp>,
    pub column_gap: Option<Dp>,
    pub align_self: Option<AlignSelf>,
    pub justify_content: Option<JustifyContent>,
    pub align_items_container: Option<AlignItems>,
    pub align_content: Option<AlignContent>,
    pub clip_rounded: Option<[Dp; 4]>,
    /// Rectangular clip with a clipping operation (Intersect or Difference).
    /// The rect is relative to the element bounds, in [`Dp`].
    pub clip_rect: Option<ClipRect>,
    /// Generic shape clip. Takes precedence over [`clip_rounded`](Self::clip_rounded)
    /// and [`clip_rect`](Self::clip_rect) when the paint layer resolves it.
    pub clip_shape: Option<Shape>,
    /// Controls whether child content is clipped to the parent bounds.
    ///
    /// Defaults to `Clip`. When set to `Visible`, children can overflow
    /// the parent's rounded rect or clip rect boundary.
    pub overflow: Option<Overflow>,
    /// Z-index for hit-testing order (higher = receives events first).
    pub z_index: f32,
    /// Z-index for render order (higher = painted on top). If None, uses tree order.
    pub render_z_index: Option<f32>,
    /// Called during paint with the text's layout result
    /// (Compose `Text(onTextLayout = ...)`).
    pub on_text_layout: Option<Rc<dyn Fn(&crate::text::TextLayoutResult)>>,
    /// If true, this view does not create hit regions.
    pub hit_passthrough: bool,
    pub inert: bool,
    /// If true, this view blocks pointer/touch input for hits below it.
    pub input_blocker: bool,
    pub modal_overlay: bool,
    pub repaint_boundary: bool,
    pub click: bool,
    /// When true, the component ignores pointer events and appears disabled.
    pub disabled: bool,
    /// When `Some(false)` the node measures to zero and paints nothing.
    /// `None` means visible.
    pub visible: Option<bool>,
    /// When Some(true), the component can receive keyboard focus regardless of interactivity.
    /// When Some(false), the component cannot receive focus even if interactive.
    /// When None, focusability is determined implicitly by interactivity (click/pointer/dnd handlers).
    pub focusable: Option<bool>,
    /// When true, the Box passes its min constraints to children instead of removing them.
    pub propagate_min: bool,
    /// When true, this node and its children form a focus group: focus cycles within
    /// the group before moving outside it.
    pub focus_group: bool,
    pub on_scroll: Option<Rc<dyn Fn(Vec2) -> Vec2>>,
    /// Scroll handler that receives the input source alongside the delta.
    /// Takes precedence over `on_scroll` when both are set.
    pub on_scroll_with_source: Option<Rc<dyn Fn(Vec2, crate::input::ScrollSource) -> Vec2>>,
    pub touch_scroll_axis: Option<crate::scroll::ScrollAxis>,
    pub on_scroll_stopped: Option<Rc<dyn Fn(Vec2)>>,
    /// Scroll modifier binding. When set, the layout engine treats this view as
    /// a scroll container, applying clipping and offset to children.
    ///
    /// Use `Modifier::vertical_scroll()`, `Modifier::horizontal_scroll()`, or
    /// `Modifier::scrollable()` to set this.
    pub scroll: Option<crate::scroll::ScrollBinding>,
    /// Boxed: over 1 KB, and only scroll containers set it.
    pub scrollbar_style: Option<Box<crate::scroll::ScrollbarStyle>>,
    /// Nested scroll connection for coordinated scrolling between this element
    /// and its scrollable descendants.
    ///
    /// When set on an ancestor of a scroll container (e.g. `ScrollArea`,
    /// `LazyColumn`), the scroll container automatically discovers this
    /// connection and dispatches pre/post scroll events to it during layout.
    ///
    /// Mirrors Compose's `Modifier.nestedScroll(NestedScrollConnection)`.
    pub nested_scroll_connection: Option<crate::nested_scroll::NestedScrollConnection>,
    /// Wraps the nested scroll connection discovered beyond this node, so an
    /// intermediate layer can consume deltas and still hand the rest outward.
    pub nested_scroll_chain: Option<
        Rc<
            dyn Fn(
                crate::nested_scroll::NestedScrollConnection,
            ) -> crate::nested_scroll::NestedScrollConnection,
        >,
    >,
    pub on_pointer_down: Option<Rc<dyn Fn(PointerEvent)>>,
    pub on_pointer_move: Option<Rc<dyn Fn(PointerEvent)>>,
    pub on_pointer_up: Option<Rc<dyn Fn(PointerEvent)>>,
    pub on_pointer_cancel: Option<Rc<dyn Fn(PointerEvent)>>,
    pub on_pointer_enter: Option<Rc<dyn Fn(PointerEvent)>>,
    pub on_pointer_leave: Option<Rc<dyn Fn(PointerEvent)>>,
    /// Called when the element is clicked (pointer down then up within bounds).
    pub on_click: Option<Rc<dyn Fn()>>,
    /// Called when the element is double-clicked/tapped.
    pub on_double_click: Option<Rc<dyn Fn()>>,
    /// Called when the element is long-pressed.
    pub on_long_click: Option<Rc<dyn Fn()>>,
    /// Called when the element's global position changes after layout.
    /// Provides the element's rect in window coordinates, in px
    /// (Compose `LayoutCoordinates` are px).
    pub on_globally_positioned: Option<Rc<dyn Fn(crate::Rect)>>,
    /// Called when the element's size changes after layout.
    /// Provides the new size, in px.
    pub on_size_changed: Option<Rc<dyn Fn(crate::Vec2)>>,
    pub popup_position: Option<Rc<dyn Fn(Vec2) -> PopupPosition>>,
    /// Called when a key event is received while this element is focused.
    /// Return `true` to consume the event. This is the normal handler.
    pub on_key_event: Option<Rc<dyn Fn(crate::input::KeyEvent) -> bool>>,
    /// Called before `on_key_event` -> if the preview handler returns `true`,
    /// the event is consumed and `on_key_event` is NOT called.
    pub on_preview_key_event: Option<Rc<dyn Fn(crate::input::KeyEvent) -> bool>>,
    /// Called when an IME event (composition update/commit) is received
    /// while this element is focused. Return `true` to consume the event.
    pub on_ime: Option<Rc<dyn Fn(crate::input::ImeEvent) -> bool>>,
    /// Apply a gaussian blur to this element's rendered content.
    /// When set, `graphics_layer` is auto-enabled if not already set.
    /// Use `Modifier::blur(radius)` for uniform blur, or
    /// `Modifier::blur_with_edge(rx, ry, edge)` for per-axis control.
    pub blur: Option<BlurStyle>,
    /// Custom layout callback. When set, the element's measurement is delegated
    /// to this function instead of the default Taffy-based layout.
    /// The callback receives `LayoutConstraints` (min/max width/height in [`Dp`]).
    /// Returns `(width, height)` for this element, in [`Dp`].
    pub layout: Option<Rc<dyn Fn(LayoutConstraints) -> (Dp, Dp)>>,
    pub semantics: Option<crate::Semantics>,
    pub alpha: Option<f32>,
    pub graphics_layer: Option<f32>,
    /// Compose-style graphics layer configured by a per-frame closure. The
    /// closure is re-evaluated on every paint, so animated values do not
    /// require a recomposition.
    pub graphics_layer_scope: Option<Rc<dyn Fn() -> GraphicsLayerScope>>,
    /// Size to the parent's content without contributing to the parent's
    /// measurement (Compose `Modifier.matchParentSize`).
    pub match_parent_size: bool,
    /// `(axis, enabled)` marker used by lazy-list items to size against the
    /// parent's maximum cross-axis extent instead of their incoming constraints.
    pub fill_parent_max_size: Option<(ScrollAxis, bool)>,
    /// Baseline-relative top padding for text layering.
    pub padding_from_baseline: Option<Dp>,
    /// Painter draw order relative to the node's own content. `-1` paints
    /// behind, `+1` paints on top.
    pub paint_order: i8,
    /// Shared-element identity whose painted bounds follow the owning node.
    pub shared_element: Option<crate::shared::SharedElementState>,
    /// Persistent modifier nodes, reconciled by element type and key.
    pub nodes: Vec<crate::modifier_node::ModifierNodeHandle>,
    pub shadow: Option<ShadowSpec>,
    /// Corner radii the shadow silhouette is shaped to, independent of what the
    /// layer's own alpha contains. Mirrors Compose's `Modifier.shadow(shape)`,
    /// so a square card can still cast a rounded shadow. When `None` the
    /// silhouette follows the layer alpha as-is.
    pub shadow_shape: Option<[Dp; 4]>,
    pub transform: Option<Transform>,
    pub grid: Option<GridConfig>,
    pub grid_col_span: Option<u16>,
    pub grid_row_span: Option<u16>,
    pub position_type: Option<PositionType>,
    pub offset_left: Option<Dp>,
    pub offset_right: Option<Dp>,
    pub offset_top: Option<Dp>,
    pub offset_bottom: Option<Dp>,
    /// RTL-aware translation applied after layout: `(x, y)`. `x` flips with
    /// the layout direction. Set by [`Modifier::offset`].
    pub layout_offset: Option<(Dp, Dp)>,
    /// Translation applied after layout that never flips for RTL: `(x, y)`.
    /// Set by [`Modifier::absolute_offset`].
    pub absolute_layout_offset: Option<(Dp, Dp)>,
    pub size_fraction_offset: Option<Vec2>,

    pub margin_left: Option<Dp>,
    pub margin_right: Option<Dp>,
    pub margin_top: Option<Dp>,
    pub margin_bottom: Option<Dp>,
    pub aspect_ratio: Option<f32>,
    /// Size this node's width to its min or max intrinsic content size.
    /// Wired to taffy's `min-content`/`max-content` sizing keywords.
    pub intrinsic_width: Option<IntrinsicSize>,
    /// Size this node's height to its min or max intrinsic content size.
    /// Wired to taffy's `min-content`/`max-content` sizing keywords.
    pub intrinsic_height: Option<IntrinsicSize>,
    /// `fit-content(limit)` width in [`Dp`]: `max(min-content, min(max-content, limit))`.
    /// Applies when no explicit [`width`](Self::width) is set.
    pub fit_content_width: Option<Dp>,
    /// `fit-content(limit)` height in [`Dp`]. Applies when no explicit
    /// [`height`](Self::height) is set.
    pub fit_content_height: Option<Dp>,
    /// Baseline alignment request for a `Row` child. See [`BaselineAlign`].
    /// Set via `RowScope` methods; inert under non-`Row` parents.
    pub baseline_align: Option<BaselineAlign>,
    /// CSS containment (`contain: layout` / `paint` / `content`, taffy 0.14+).
    /// Establishes an independent formatting context; useful with
    /// `repaint_boundary`-style subtrees and virtualized lists.
    /// Note: `contain: size` is not supported by taffy.
    pub contain: Option<Contain>,
    pub painter: Option<Rc<dyn Fn(&mut crate::Scene, crate::Rect, f32)>>,
    pub paint_callback: Option<crate::PaintCallbackPayload>,

    // Drag-drop (internal)
    pub on_drag_start: Option<Rc<dyn Fn(crate::dnd::DragStart) -> Option<crate::dnd::DragPayload>>>,
    pub on_drag_end: Option<Rc<dyn Fn(crate::dnd::DragEnd)>>,
    pub on_drag_enter: Option<Rc<dyn Fn(crate::dnd::DragOver)>>,
    pub on_drag_over: Option<Rc<dyn Fn(crate::dnd::DragOver)>>,
    pub on_drag_leave: Option<Rc<dyn Fn(crate::dnd::DragOver)>>,
    pub on_drop: Option<Rc<dyn Fn(crate::dnd::DropEvent) -> bool>>,
    /// Compose-like `drawDragDecoration`: paints the floating preview while dragging.
    pub drag_preview: Option<crate::dnd::DragPreview>,

    pub on_action: Option<Rc<dyn Fn(crate::shortcuts::Action) -> bool>>,
    pub on_set_progress: Option<Rc<dyn Fn(f32)>>,
    pub on_expand: Option<Rc<dyn Fn()>>,
    pub on_collapse: Option<Rc<dyn Fn()>>,
    pub on_dismiss: Option<Rc<dyn Fn()>>,

    /// Cursor icon hint for desktop/web runners.
    pub cursor: Option<crate::CursorIcon>,

    /// If set, the size of this node will smoothly animate to its target size
    /// whenever content size changes. Uses the provided animation spec.
    pub animate_content_size: Option<AnimationSpec>,

    /// A `FocusRequester` handle that will be associated with this view.
    /// When the requester's `request_focus()` is called, keyboard focus will
    /// move to this view.
    pub focus_requester: Option<crate::runtime::FocusRequester>,

    /// A handle that, when requested, scrolls ancestor containers so this view
    /// is visible. Compose `Modifier.bringIntoViewRequester`.
    pub bring_into_view: Option<crate::runtime::BringIntoViewRequester>,

    /// Reports this view's bounds in px whenever they change.
    pub on_focused_bounds_changed: Option<Rc<dyn Fn(crate::Rect)>>,

    /// Called when this view gains or loses focus. The boolean parameter is
    /// `true` when focused, `false` when unfocused.
    pub on_focus_changed: Option<Rc<dyn Fn(bool)>>,

    /// If set, this view reads its interaction state (hover/press) from this source
    /// in addition to the implicit view-ID-based matching. The source state is OR'd
    /// with the implicit state, enabling programmatic override of hover/press visuals.
    ///
    /// When set, the layout engine also auto-wires the source to emit PointerDown/Up
    /// and HoverEnter/Leave events into the source via the hit region's callbacks.
    pub interaction_source: Option<InteractionSource>,

    /// Text input configuration. When set, this box acts as a text input field.
    /// Boxed: about 600 bytes, and only text fields set it.
    pub text_input: Option<Box<TextInputConfig>>,

    /// Selected range for a `Text` node. The layout engine paints the highlight
    /// behind the glyphs from the node's real text layout.
    pub text_selection: Option<crate::text::TextSelection>,

    /// Indication (ripple/overlay) factory for visual feedback on interaction.
    pub indication: Option<Rc<dyn IndicationNodeFactory>>,
}

impl std::fmt::Debug for Modifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut s = f.debug_struct("Modifier");

        macro_rules! opt_val {
            ($($name:ident),+ $(,)?) => {
                $( if self.$name.is_some() { s.field(stringify!($name), &self.$name); } )+
            };
        }
        if self.indication.is_some() {
            s.field("indication", &"…");
        }
        if self.on_text_layout.is_some() {
            s.field("on_text_layout", &"…");
        }
        s.field("scrollbar_style", &self.scrollbar_style);

        opt_val!(
            key,
            size,
            width,
            height,
            required_size,
            wrap_content,
            visible,
            padding,
            padding_values,
            min_width,
            min_height,
            max_width,
            max_width_fraction,
            max_height,
            required_min_width,
            required_max_width,
            required_min_height,
            required_max_height,
            default_min_width,
            default_min_height,
            fill_max,
            fill_max_w,
            fill_max_h,
            background,
            background_alpha,
            background_shape,
            state_colors,
            state_elevation,
            border,
            border_shape,
            flex_grow,
            flex_shrink,
            flex_basis,
            flex_wrap,
            flex_dir,
            gap,
            row_gap,
            column_gap,
            align_self,
            justify_content,
            align_items_container,
            align_content,
            clip_rounded,
            clip_rect,
            clip_shape,
            render_z_index,
            semantics,
            alpha,
            transform,
            grid,
            grid_col_span,
            grid_row_span,
            position_type,
            offset_left,
            offset_right,
            offset_top,
            offset_bottom,
            layout_offset,
            absolute_layout_offset,
            size_fraction_offset,
            margin_left,
            margin_right,
            margin_top,
            margin_bottom,
            aspect_ratio,
            intrinsic_width,
            intrinsic_height,
            cursor,
            animate_content_size,
            blur,
            fill_parent_max_size,
            padding_from_baseline,
        );

        macro_rules! opt_cb {
            ($($name:ident),+ $(,)?) => {
                $( if self.$name.is_some() { s.field(stringify!($name), &"…"); } )+
            };
        }
        opt_cb!(
            on_scroll,
            on_scroll_with_source,
            on_scroll_stopped,
            scroll,
            nested_scroll_connection,
            nested_scroll_chain,
            on_pointer_down,
            on_pointer_move,
            on_pointer_up,
            on_pointer_cancel,
            on_pointer_enter,
            on_pointer_leave,
            on_click,
            on_double_click,
            on_long_click,
            on_globally_positioned,
            on_size_changed,
            popup_position,
            on_key_event,
            on_preview_key_event,
            on_ime,
            painter,
            paint_callback,
            on_drag_start,
            on_drag_end,
            on_drag_enter,
            on_drag_over,
            on_drag_leave,
            on_drop,
            drag_preview,
            on_action,
            on_focus_changed,
            interaction_source,
            text_input,
            text_selection,
            layout,
            graphics_layer_scope,
        );

        macro_rules! flag {
            ($($name:ident),+ $(,)?) => {
                $( if self.$name { s.field(stringify!($name), &true); } )+
            };
        }
        flag!(
            hit_passthrough,
            inert,
            input_blocker,
            modal_overlay,
            repaint_boundary,
            click,
            disabled,
            propagate_min,
            focus_group,
            match_parent_size,
        );

        if let Some(f) = self.focusable {
            s.field("focusable", &f);
        }
        if self.z_index != 0.0 {
            s.field("z_index", &self.z_index);
        }
        if self.paint_order != 0 {
            s.field("paint_order", &self.paint_order);
        }

        s.finish()
    }
}

impl_option_fields!(Modifier);

/// Content alignment for a container, applied as the flexbox cross-axis
/// (`align_items`) and main-axis (`justify_content`) pair. Mirrors Compose's
/// `Alignment` for `Box(contentAlignment = ...)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Alignment {
    TopStart,
    TopCenter,
    TopEnd,
    CenterStart,
    #[default]
    Center,
    CenterEnd,
    BottomStart,
    BottomCenter,
    BottomEnd,
}

impl Alignment {
    /// The corresponding (`align_items`, `justify_content`) pair for flexbox layout.
    pub fn to_flex(self) -> (AlignItems, JustifyContent) {
        use AlignItems as AI;
        use JustifyContent as JC;
        let (ai, jc) = match self {
            Self::TopStart => (AI::START, JC::START),
            Self::TopCenter => (AI::START, JC::CENTER),
            Self::TopEnd => (AI::START, JC::END),
            Self::CenterStart => (AI::CENTER, JC::START),
            Self::Center => (AI::CENTER, JC::CENTER),
            Self::CenterEnd => (AI::CENTER, JC::END),
            Self::BottomStart => (AI::END, JC::START),
            Self::BottomCenter => (AI::END, JC::CENTER),
            Self::BottomEnd => (AI::END, JC::END),
        };
        if crate::locals::text_direction() == crate::locals::TextDirection::Rtl {
            let jc = match jc {
                JC::START => JC::END,
                JC::END => JC::START,
                other => other,
            };
            return (ai, jc);
        }
        (ai, jc)
    }

    /// Like [`to_flex`](Self::to_flex) but with CSS *safe* alignment:
    /// overflowing content is aligned from the start edge instead of
    /// overflowing both edges, so it stays reachable inside scroll
    /// containers (taffy 0.11+).
    pub fn to_flex_safe(self) -> (AlignItems, JustifyContent) {
        use AlignItems as AI;
        use JustifyContent as JC;
        let (ai, jc) = match self {
            Self::TopStart => (AI::SAFE_START, JC::SAFE_START),
            Self::TopCenter => (AI::SAFE_START, JC::SAFE_CENTER),
            Self::TopEnd => (AI::SAFE_START, JC::SAFE_END),
            Self::CenterStart => (AI::SAFE_CENTER, JC::SAFE_START),
            Self::Center => (AI::SAFE_CENTER, JC::SAFE_CENTER),
            Self::CenterEnd => (AI::SAFE_CENTER, JC::SAFE_END),
            Self::BottomStart => (AI::SAFE_END, JC::SAFE_START),
            Self::BottomCenter => (AI::SAFE_END, JC::SAFE_CENTER),
            Self::BottomEnd => (AI::SAFE_END, JC::SAFE_END),
        };
        if crate::locals::text_direction() == crate::locals::TextDirection::Rtl {
            let jc = match jc {
                JC::SAFE_START => JC::SAFE_END,
                JC::SAFE_END => JC::SAFE_START,
                other => other,
            };
            return (ai, jc);
        }
        (ai, jc)
    }
}

/// Cross-axis alignment for a vertical lazy list, mirroring Compose's
/// `LazyColumn(horizontalAlignment = ...)` parameter type.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HorizontalAlignment {
    #[default]
    Start,
    Center,
    End,
}

impl HorizontalAlignment {
    fn rtl(self) -> bool {
        crate::locals::text_direction() == crate::locals::TextDirection::Rtl
    }

    pub fn to_align_items(self) -> AlignItems {
        match (self, self.rtl()) {
            (Self::Start, false) | (Self::End, true) => AlignItems::SAFE_START,
            (Self::End, false) | (Self::Start, true) => AlignItems::SAFE_END,
            _ => AlignItems::SAFE_CENTER,
        }
    }

    pub fn to_justify_content(self) -> JustifyContent {
        match (self, self.rtl()) {
            (Self::Start, false) | (Self::End, true) => JustifyContent::SAFE_START,
            (Self::End, false) | (Self::Start, true) => JustifyContent::SAFE_END,
            _ => JustifyContent::SAFE_CENTER,
        }
    }
}

impl Modifier {
    pub fn new() -> Self {
        Self::default()
    }

    /// Attaches a stable identity key to this view node.
    /// Use for dynamic lists / conditional UI where index-based identity can shift.
    pub fn key(mut self, key: u64) -> Self {
        self.key = Some(key);
        self
    }

    fn total_padding_w(&self) -> f32 {
        let p = self.padding.map(|v| v.0).unwrap_or(0.0);
        let pv = self.padding_values.unwrap_or_default();
        (2.0 * p + pv.left.0 + pv.right.0).max(0.0)
    }
    fn total_padding_h(&self) -> f32 {
        let p = self.padding.map(|v| v.0).unwrap_or(0.0);
        let pv = self.padding_values.unwrap_or_default();
        (2.0 * p + pv.top.0 + pv.bottom.0).max(0.0)
    }
    fn lock_axis_w(&mut self) {
        if !self.size_lock_w {
            self.outer_pad_w = self.total_padding_w();
            self.size_lock_w = true;
        }
    }
    fn lock_axis_h(&mut self) {
        if !self.size_lock_h {
            self.outer_pad_h = self.total_padding_h();
            self.size_lock_h = true;
        }
    }

    pub fn size(mut self, w: Dp, h: Dp) -> Self {
        self.size = Some(DpSize::new(w, h));
        self.lock_axis_w();
        self.lock_axis_h();
        self
    }
    /// Measure this node from its content, aligning the result with `align`.
    /// When `unbounded` is true the content is measured with infinite
    /// constraints in the wrapped dimension. Consumed by the layout engine.
    pub fn wrap_content_size(mut self, align: Alignment, unbounded: bool) -> Self {
        self.wrap_content = Some((align, unbounded, WrapContentAxis::Both));
        self
    }
    /// Content-driven width, aligned horizontally.
    pub fn wrap_content_width(mut self, align: Alignment, unbounded: bool) -> Self {
        self.wrap_content = Some((align, unbounded, WrapContentAxis::Width));
        self
    }
    /// Content-driven height, aligned vertically.
    pub fn wrap_content_height(mut self, align: Alignment, unbounded: bool) -> Self {
        self.wrap_content = Some((align, unbounded, WrapContentAxis::Height));
        self
    }
    pub fn width(mut self, w: Dp) -> Self {
        if self.size_lock_w {
            return self;
        }
        self.width = Some(w);
        self.lock_axis_w();
        self
    }
    pub fn height(mut self, h: Dp) -> Self {
        if self.size_lock_h {
            return self;
        }
        self.height = Some(h);
        self.lock_axis_h();
        self
    }
    /// Set a fixed size that overrides parent constraints.
    /// Unlike `size()` which is bounded by the parent's max constraints,
    /// `required_size()` forces the node to this size regardless of the parent,
    /// acting as both min and max.
    pub fn required_size(mut self, w: Dp, h: Dp) -> Self {
        self.required_size = Some(DpSize::new(w, h));
        self.lock_axis_w();
        self.lock_axis_h();
        self
    }
    pub fn required_width_in(mut self, min: Dp, max: Dp) -> Self {
        self.required_min_width = Some(Dp(min.0.max(0.0)));
        self.required_max_width = Some(Dp(max.0.max(0.0)));
        self
    }
    pub fn required_height_in(mut self, min: Dp, max: Dp) -> Self {
        self.required_min_height = Some(Dp(min.0.max(0.0)));
        self.required_max_height = Some(Dp(max.0.max(0.0)));
        self
    }
    pub fn required_min_width(mut self, w: Dp) -> Self {
        self.required_min_width = Some(Dp(w.0.max(0.0)));
        self
    }
    pub fn required_max_width(mut self, w: Dp) -> Self {
        self.required_max_width = Some(Dp(w.0.max(0.0)));
        self
    }
    pub fn required_min_height(mut self, h: Dp) -> Self {
        self.required_min_height = Some(Dp(h.0.max(0.0)));
        self
    }
    pub fn required_max_height(mut self, h: Dp) -> Self {
        self.required_max_height = Some(Dp(h.0.max(0.0)));
        self
    }
    /// Minimum size that only takes effect when the incoming constraint is 0 (unconstrained).
    pub fn default_min_size(mut self, w: Dp, h: Dp) -> Self {
        self.default_min_width = Some(Dp(w.0.max(0.0)));
        self.default_min_height = Some(Dp(h.0.max(0.0)));
        self
    }
    pub fn default_min_width(mut self, w: Dp) -> Self {
        self.default_min_width = Some(Dp(w.0.max(0.0)));
        self
    }
    pub fn default_min_height(mut self, h: Dp) -> Self {
        self.default_min_height = Some(Dp(h.0.max(0.0)));
        self
    }
    /// Size to the parent's content without influencing the parent's own
    /// measurement (Compose `Modifier.matchParentSize`).
    pub fn match_parent_size(mut self) -> Self {
        self.match_parent_size = true;
        self
    }
    /// Fill the available space in both dimensions.
    /// Unlike Compose, an explicit size takes precedence over fill in either order.
    /// `fill_max_size().height(Dp(200.0))` fills the width and requests 200 dp of height.
    pub fn fill_max_size(mut self) -> Self {
        if self.fill_lock_w && self.fill_lock_h {
            return self;
        }
        self.fill_max = Some(1.0);
        self.fill_lock_w = true;
        self.fill_lock_h = true;
        self
    }
    pub fn fill_max_size_frac(mut self, fraction: f32) -> Self {
        if self.fill_lock_w && self.fill_lock_h {
            return self;
        }
        self.fill_max = Some(fraction.clamp(0.0, 1.0));
        self.fill_lock_w = true;
        self.fill_lock_h = true;
        self
    }
    /// Fill the available width unless an explicit width is set, in either order.
    pub fn fill_max_width(mut self) -> Self {
        if self.fill_lock_w {
            return self;
        }
        self.fill_max_w = Some(1.0);
        self.fill_lock_w = true;
        self
    }
    pub fn fill_max_width_frac(mut self, fraction: f32) -> Self {
        if self.fill_lock_w {
            return self;
        }
        self.fill_max_w = Some(fraction.clamp(0.0, 1.0));
        self.fill_lock_w = true;
        self
    }
    /// Fill the parent's maximum width. Marker for lazy-list items whose
    /// incoming width constraint is unbounded.
    pub fn fill_parent_max_width(mut self) -> Self {
        self.fill_parent_max_size = Some((ScrollAxis::Horizontal, true));
        self
    }
    /// Fill the available height unless an explicit height is set, in either order.
    pub fn fill_max_height(mut self) -> Self {
        if self.fill_lock_h {
            return self;
        }
        self.fill_max_h = Some(1.0);
        self.fill_lock_h = true;
        self
    }
    pub fn fill_max_height_frac(mut self, fraction: f32) -> Self {
        if self.fill_lock_h {
            return self;
        }
        self.fill_max_h = Some(fraction.clamp(0.0, 1.0));
        self.fill_lock_h = true;
        self
    }
    /// Fill the parent's maximum height. Marker for lazy-list items whose
    /// incoming height constraint is unbounded.
    pub fn fill_parent_max_height(mut self) -> Self {
        self.fill_parent_max_size = Some((ScrollAxis::Vertical, true));
        self
    }
    pub fn padding(mut self, v: Dp) -> Self {
        self.padding = Some(Dp(self.padding.map(|p| p.0).unwrap_or(0.0) + v.0));
        self
    }
    /// Add top padding measured from the first text baseline.
    pub fn padding_from_baseline(mut self, v: Dp) -> Self {
        self.padding_from_baseline = Some(v);
        self
    }
    pub fn padding_values(mut self, padding: PaddingValues) -> Self {
        let cur = self.padding_values.unwrap_or_default();
        self.padding_values = Some(PaddingValues {
            left: cur.left + padding.left,
            top: cur.top + padding.top,
            right: cur.right + padding.right,
            bottom: cur.bottom + padding.bottom,
        });
        self
    }
    /// Add padding equal to the current IME (soft keyboard) bottom inset.
    /// Combine with `system_bars_padding()` to handle both system bars and keyboard.
    /// Window insets are stored in px and converted to [`Dp`] here.
    pub fn ime_padding(mut self) -> Self {
        use crate::units::Px;
        let insets = crate::locals::window_insets();
        let mut p = self.padding_values.unwrap_or_default();
        p.bottom = p.bottom + Px(insets.ime_bottom).to_dp();
        self.padding_values = Some(p);
        self
    }
    /// Add padding equal to the current system bar insets (status bar top, nav bar bottom).
    pub fn system_bars_padding(mut self) -> Self {
        use crate::units::Px;
        let insets = crate::locals::window_insets();
        let mut p = self.padding_values.unwrap_or_default();
        p.top = p.top + Px(insets.top).to_dp();
        p.bottom = p.bottom + Px(insets.bottom).to_dp();
        self.padding_values = Some(p);
        self
    }
    /// Add status bar inset as top padding.
    pub fn status_bars_padding(mut self) -> Self {
        use crate::units::Px;
        let insets = crate::locals::window_insets();
        let mut p = self.padding_values.unwrap_or_default();
        p.top = p.top + Px(insets.top).to_dp();
        self.padding_values = Some(p);
        self
    }
    /// Add navigation bar inset as bottom padding.
    pub fn navigation_bars_padding(mut self) -> Self {
        let insets = crate::locals::window_insets();
        use crate::units::Px;
        let mut p = self.padding_values.unwrap_or_default();
        p.bottom = p.bottom + Px(insets.bottom).to_dp();
        self.padding_values = Some(p);
        self
    }
    pub fn min_size(mut self, w: Dp, h: Dp) -> Self {
        self.min_width = Some(w);
        self.min_height = Some(h);
        self
    }
    pub fn max_size(mut self, w: Dp, h: Dp) -> Self {
        self.max_width = Some(w);
        self.max_height = Some(h);
        self
    }
    pub fn min_width(mut self, w: Dp) -> Self {
        self.min_width = Some(w);
        self
    }
    pub fn min_height(mut self, h: Dp) -> Self {
        self.min_height = Some(h);
        self
    }
    pub fn max_width(mut self, w: Dp) -> Self {
        self.max_width = Some(w);
        self
    }
    /// Cap the width at a fraction of the parent without forcing smaller content to fill it.
    pub fn max_width_frac(mut self, fraction: f32) -> Self {
        self.max_width_fraction = Some(fraction.clamp(0.0, 1.0));
        self
    }
    pub fn max_height(mut self, h: Dp) -> Self {
        self.max_height = Some(h);
        self
    }
    /// Set a solid color background.
    pub fn background(mut self, color: Color) -> Self {
        self.background = Some(Brush::Solid(color));
        self
    }
    /// Set a brush (solid, gradient, etc.) background.
    pub fn background_brush(mut self, brush: Brush) -> Self {
        self.background = Some(brush);
        self
    }
    /// Paint a brush into an arbitrary [`Shape`].
    pub fn background_with_shape(mut self, brush: Brush, shape: Shape, alpha: f32) -> Self {
        self.background = Some(brush);
        self.background_shape = Some(shape);
        self.background_alpha = Some(alpha);
        self
    }
    /// Solid-color convenience for [`background_with_shape`](Self::background_with_shape).
    pub fn background_shape_color(self, color: Color, shape: Shape) -> Self {
        self.background_with_shape(Brush::Solid(color), shape, 1.0)
    }
    /// Multiply the background brush/color alpha when painting.
    pub fn background_alpha(mut self, alpha: f32) -> Self {
        self.background_alpha = Some(alpha);
        self
    }
    pub fn border(mut self, width: Dp, color: Color, radius: Dp) -> Self {
        self.border = Some(Border {
            width,
            brush: Brush::Solid(color),
            radius: [radius; 4],
            dash: None,
        });
        self
    }
    pub fn border_dashed(
        mut self,
        width: Dp,
        color: Color,
        radius: Dp,
        dash_on: Dp,
        dash_off: Dp,
    ) -> Self {
        self.border = Some(Border {
            width,
            brush: Brush::Solid(color),
            radius: [radius; 4],
            dash: Some([dash_on, dash_off]),
        });
        self
    }
    /// Brush border (gradient, etc.). Mirrors Compose
    /// `Modifier.border(width: Dp, brush: Brush, shape: Shape)`.
    pub fn border_brush(mut self, width: Dp, brush: Brush, radius: Dp) -> Self {
        self.border = Some(Border {
            width,
            brush,
            radius: [radius; 4],
            dash: None,
        });
        self
    }
    pub fn border_radii(mut self, width: Dp, color: Color, radii: [Dp; 4]) -> Self {
        self.border = Some(Border {
            width,
            brush: Brush::Solid(color),
            radius: radii,
            dash: None,
        });
        self
    }
    /// Brush border with per-corner radii.
    pub fn border_brush_radii(mut self, width: Dp, brush: Brush, radii: [Dp; 4]) -> Self {
        self.border = Some(Border {
            width,
            brush,
            radius: radii,
            dash: None,
        });
        self
    }
    /// Stroke an arbitrary [`Shape`] with a brush.
    pub fn border_with_shape(mut self, width: Dp, brush: Brush, shape: Shape) -> Self {
        self.border = Some(Border {
            width,
            brush,
            radius: [Dp::ZERO; 4],
            dash: None,
        });
        self.border_shape = Some(shape);
        self
    }
    pub fn flex_grow(mut self, v: f32) -> Self {
        self.flex_grow = Some(v);
        self
    }
    pub fn flex_shrink(mut self, v: f32) -> Self {
        self.flex_shrink = Some(v);
        self
    }
    pub fn flex_basis(mut self, v: Dp) -> Self {
        self.flex_basis = Some(v);
        self
    }
    pub fn flex_wrap(mut self, w: FlexWrap) -> Self {
        self.flex_wrap = Some(w);
        self
    }
    /// `flex-basis: content` - size from content, ignoring any
    /// [`flex_basis`](Self::flex_basis) value.
    pub fn flex_basis_content(mut self) -> Self {
        self.flex_basis_content = true;
        self
    }
    pub fn flex_dir(mut self, d: FlexDirection) -> Self {
        self.flex_dir = Some(d);
        self
    }
    pub fn gap(mut self, v: Dp) -> Self {
        let v = Dp(v.0.max(0.0));
        self.gap = Some(v);
        self.row_gap = Some(v);
        self.column_gap = Some(v);
        self
    }
    pub fn row_gap(mut self, v: Dp) -> Self {
        self.row_gap = Some(Dp(v.0.max(0.0)));
        self
    }
    pub fn column_gap(mut self, v: Dp) -> Self {
        self.column_gap = Some(Dp(v.0.max(0.0)));
        self
    }
    pub fn align_self(mut self, a: AlignSelf) -> Self {
        self.align_self = Some(a);
        self
    }
    pub fn align_self_center(mut self) -> Self {
        self.align_self = Some(AlignSelf::CENTER);
        self
    }
    pub fn justify_content(mut self, j: JustifyContent) -> Self {
        self.justify_content = Some(j);
        self
    }
    pub fn align_items(mut self, a: AlignItems) -> Self {
        self.align_items_container = Some(a);
        self
    }
    /// Compose-like content alignment (sets both `align_items` and
    /// `justify_content` in one call).
    pub fn content_alignment(self, alignment: Alignment) -> Self {
        let (ai, jc) = alignment.to_flex();
        self.align_items(ai).justify_content(jc)
    }
    /// Like [`content_alignment`](Self::content_alignment) but with CSS
    /// *safe* alignment, so overflowing content stays reachable inside
    /// scroll containers. Prefer this for centered dialogs and scroll
    /// content that may exceed the viewport.
    pub fn content_alignment_safe(self, alignment: Alignment) -> Self {
        let (ai, jc) = alignment.to_flex_safe();
        self.align_items(ai).justify_content(jc)
    }
    pub fn align_content(mut self, a: AlignContent) -> Self {
        self.align_content = Some(a);
        self
    }
    pub fn clip_rounded(mut self, radius: Dp) -> Self {
        self.clip_rounded = Some([radius; 4]);
        self
    }
    pub fn clip_rounded_radii(mut self, radii: [Dp; 4]) -> Self {
        self.clip_rounded = Some(radii);
        self
    }
    /// Clip a rectangular region from this element using the given operation.
    /// `left`, `top`, `right`, `bottom` are relative to the element bounds, in [`Dp`].
    pub fn clip_rect(mut self, left: Dp, top: Dp, right: Dp, bottom: Dp, op: ClipOp) -> Self {
        self.clip_rect = Some(ClipRect {
            left,
            top,
            right,
            bottom,
            op,
            from_end: false,
            radii: None,
        });
        self
    }
    /// Like [`clip_rect`](Self::clip_rect) with rounded corners
    /// `[TL, TR, BR, BL]` on the clip region.
    pub fn clip_rect_radii(
        mut self,
        left: Dp,
        top: Dp,
        right: Dp,
        bottom: Dp,
        radii: [Dp; 4],
        op: ClipOp,
    ) -> Self {
        self.clip_rect = Some(ClipRect {
            left,
            top,
            right,
            bottom,
            op,
            from_end: false,
            radii: Some(radii),
        });
        self
    }
    /// Clip a rectangle measured from the element's end (right) edge:
    /// `edge` is the gap from the right edge to the rect, `width` its width.
    pub fn clip_rect_from_end(
        mut self,
        edge: Dp,
        top: Dp,
        width: Dp,
        bottom: Dp,
        op: ClipOp,
    ) -> Self {
        self.clip_rect = Some(ClipRect {
            left: edge,
            top,
            right: edge + width,
            bottom,
            op,
            from_end: true,
            radii: None,
        });
        self
    }
    /// Clip this element's content to an arbitrary [`Shape`].
    pub fn clip(mut self, shape: Shape) -> Self {
        self.clip_shape = Some(shape);
        self.clip_rounded = None;
        self.clip_rect = None;
        self
    }
    /// Clip this element's content to its bounds (sharp rectangle).
    pub fn clip_to_bounds(self) -> Self {
        self.clip(Shape::Rectangle)
    }
    pub fn overflow(mut self, overflow: Overflow) -> Self {
        self.overflow = Some(overflow);
        self
    }
    pub fn z_index(mut self, z: f32) -> Self {
        self.z_index = z;
        self
    }

    /// Sets the render z-index for this view. Higher values are painted on top.
    /// Unlike `z_index` (which only affects hit-testing), this affects visual layering.
    pub fn render_z_index(mut self, z: f32) -> Self {
        self.render_z_index = Some(z);
        self
    }

    /// Prevent pointer/touch from reaching lower layers.
    pub fn input_blocker(mut self) -> Self {
        self.input_blocker = true;
        self
    }

    pub fn hit_passthrough(mut self) -> Self {
        self.hit_passthrough = true;
        self
    }
    pub fn gone(mut self) -> Self {
        self.gone = true;
        self
    }
    pub fn clickable(mut self) -> Self {
        self.click = true;
        if self.indication.is_none() {
            self.indication = crate::locals::local_indication()
                .map(|indication| indication.resolve_in_composition().unwrap_or(indication));
        }
        self
    }
    /// Make this element clickable and attach an [`InteractionSource`] for state tracking.
    /// Combines `.clickable()` and `.interaction_source(&source)` in one call.
    pub fn clickable_with_source(mut self, source: &MutableInteractionSource) -> Self {
        self.click = true;
        self.interaction_source = Some(source.source());
        if self.indication.is_none() {
            self.indication = crate::locals::local_indication();
        }
        self
    }
    /// Set state-driven background colors for hover, press, disabled states.
    /// The layout engine automatically selects and animates between these based on interaction.
    pub fn state_colors(mut self, colors: StateColors) -> Self {
        self.state_colors = Some(colors);
        self
    }
    /// Set state-driven elevation values for hover, press, disabled states.
    pub fn state_elevation(mut self, elev: StateElevation) -> Self {
        self.state_elevation = Some(elev);
        self
    }
    /// Mark this component as disabled - it won't respond to pointer events.
    pub fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }
    /// Mark this component as enabled or disabled.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.disabled = !enabled;
        self
    }
    /// Control visibility. An invisible node measures to zero and paints
    /// nothing. Nodes are visible by default.
    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = Some(visible);
        self
    }
    /// Resolved visibility: `true` unless explicitly set to `false`.
    pub fn is_visible(&self) -> bool {
        self.visible.unwrap_or(true)
    }
    /// Set explicit focusability for this component.
    /// When `true`, the component can receive keyboard focus even without
    /// explicit click/pointer/dnd handlers. When `false`, focus is suppressed
    /// even for interactive components.
    pub fn focusable(mut self, focusable: bool) -> Self {
        self.focusable = Some(focusable);
        self
    }
    /// Mark this node as a focus group: focus cycles within this group before
    /// moving to siblings outside it.
    pub fn focus_group(mut self) -> Self {
        self.focus_group = true;
        self
    }
    /// Attach an [`InteractionSource`] to this view. The source provides shared
    /// interaction state (hover/press/focus/drag) that supplements the implicit
    /// view-ID-based state. The layout engine auto-wires pointer events
    /// (press/hover), keyboard activation (Space/Enter press parity), focus
    /// transitions (Focus/Unfocus) and DnD drag start/end into the source so it
    /// stays in sync with user interaction.
    ///
    /// Use this when you need programmatic control of interaction state (e.g.,
    /// showing pressed state during an async operation) or to share interaction
    /// state between components.
    pub fn interaction_source(mut self, source: &MutableInteractionSource) -> Self {
        self.interaction_source = Some(source.source());
        self
    }
    /// Convenience: register hover enter/leave callbacks.
    /// Shorthand for setting `on_pointer_enter` and `on_pointer_leave`.
    pub fn hoverable(
        mut self,
        on_enter: impl Fn() + 'static,
        on_leave: impl Fn() + 'static,
    ) -> Self {
        self.on_pointer_enter = Some(Rc::new(move |_| on_enter()));
        self.on_pointer_leave = Some(Rc::new(move |_| on_leave()));
        self
    }
    pub fn hoverable_enabled(
        self,
        enabled: bool,
        on_enter: impl Fn() + 'static,
        on_leave: impl Fn() + 'static,
    ) -> Self {
        if enabled {
            self.hoverable(on_enter, on_leave)
        } else {
            self
        }
    }
    /// Attach an [`InteractionSource`] to track hover state without explicit callbacks.
    /// The source automatically receives HoverEnter/Leave events from the layout engine's
    /// auto-wiring, so you can use it with `collect_is_hovered()` for custom visuals.
    pub fn hoverable_with_source(mut self, source: &MutableInteractionSource) -> Self {
        self.interaction_source = Some(source.source());
        self
    }
    /// When true, Box passes min-width/min-height constraints to its children
    /// instead of allowing them to shrink below the parent's min constraints.
    pub fn propagate_min_constraints(mut self, propagate: bool) -> Self {
        self.propagate_min = propagate;
        self
    }
    pub fn on_scroll(mut self, f: impl Fn(Vec2) -> Vec2 + 'static) -> Self {
        self.on_scroll = Some(Rc::new(f));
        self
    }
    /// Scroll handler that also learns what produced the delta.
    ///
    /// A wheel and a one-finger drag both arrive as a bare `Vec2`, so a surface
    /// that zooms on one and pans on the other cannot tell them apart. Prefer
    /// this over [`Modifier::on_scroll`] where the difference matters; a node
    /// may set either, never both.
    pub fn on_scroll_with_source(
        mut self,
        f: impl Fn(Vec2, crate::input::ScrollSource) -> Vec2 + 'static,
    ) -> Self {
        self.on_scroll_with_source = Some(Rc::new(f));
        self
    }

    pub fn on_scroll_stopped(
        mut self,
        axis: crate::scroll::ScrollAxis,
        f: impl Fn(Vec2) + 'static,
    ) -> Self {
        self.touch_scroll_axis = Some(axis);
        self.on_scroll_stopped = Some(Rc::new(f));
        self
    }

    /// Attach a vertical scroll binding to this modifier.
    /// The binding provides callbacks for scroll handling, viewport tracking, etc.
    /// Use `ScrollState::to_binding()` to create one from a scroll state.
    pub fn vertical_scroll(mut self, binding: crate::scroll::ScrollAxisBinding) -> Self {
        self.scroll = Some(crate::scroll::ScrollBinding::Vertical(binding));
        self
    }
    /// Attach a horizontal scroll binding to this modifier.
    pub fn horizontal_scroll(mut self, binding: crate::scroll::ScrollAxisBinding) -> Self {
        self.scroll = Some(crate::scroll::ScrollBinding::Horizontal(binding));
        self
    }
    /// Attach a 2D scroll binding to this modifier.
    pub fn scrollable(mut self, binding: crate::scroll::ScrollBothBinding) -> Self {
        self.scroll = Some(crate::scroll::ScrollBinding::Both(binding));
        self
    }
    pub fn scrollbar_style(mut self, style: crate::scroll::ScrollbarStyle) -> Self {
        self.scrollbar_style = Some(Box::new(style));
        self
    }
    pub fn scrollbar_style_or_default(&self) -> crate::scroll::ScrollbarStyle {
        self.scrollbar_style.as_deref().cloned().unwrap_or_default()
    }
    /// Attach a nested scroll connection that descendant scrollable containers
    /// will discover during layout. Mirrors Compose's `Modifier.nestedScroll`.
    ///
    /// The connection receives pre/post scroll and pre/post fling callbacks
    /// when a scrollable child dispatches events, enabling coordinated scrolling
    /// patterns like collapsing toolbars and pull-to-refresh.
    pub fn nested_scroll(mut self, conn: crate::nested_scroll::NestedScrollConnection) -> Self {
        self.nested_scroll_connection = Some(conn);
        self
    }
    /// Wrap the nested scroll connection that lies beyond this node: the chain
    /// receives the ancestor connection and returns the one descendants
    /// dispatch to. Lets an intermediate layer consume some deltas while still
    /// forwarding the rest outward, which a plain connection cannot do because
    /// it has no handle on its parent.
    pub fn nested_scroll_chain(
        mut self,
        chain: impl Fn(
            crate::nested_scroll::NestedScrollConnection,
        ) -> crate::nested_scroll::NestedScrollConnection
        + 'static,
    ) -> Self {
        self.nested_scroll_chain = Some(Rc::new(chain));
        self
    }
    pub fn on_pointer_down(mut self, f: impl Fn(PointerEvent) + 'static) -> Self {
        self.on_pointer_down = Some(Rc::new(f));
        self
    }
    pub fn on_pointer_move(mut self, f: impl Fn(PointerEvent) + 'static) -> Self {
        self.on_pointer_move = Some(Rc::new(f));
        self
    }
    pub fn on_pointer_up(mut self, f: impl Fn(PointerEvent) + 'static) -> Self {
        self.on_pointer_up = Some(Rc::new(f));
        self
    }
    pub fn on_pointer_cancel(mut self, f: impl Fn(PointerEvent) + 'static) -> Self {
        self.on_pointer_cancel = Some(Rc::new(f));
        self
    }

    pub fn draggable(self, on_drag: impl Fn(Vec2) + 'static) -> Self {
        self.draggable_with_end(on_drag, || {})
    }

    /// Like [`draggable`](Self::draggable), but also reports when the gesture
    /// ends (pointer up or cancel) so the consumer can settle to a rest state.
    pub fn draggable_with_end(
        self,
        on_drag: impl Fn(Vec2) + 'static,
        on_drag_end: impl Fn() + 'static,
    ) -> Self {
        let drag_pos = crate::state::remember_mutable(Vec2::default);
        let is_dragging = crate::state::remember_mutable(|| false);
        let on_drag = Rc::new(on_drag);
        let on_drag_end = Rc::new(on_drag_end);
        self.on_pointer_down({
            let drag_pos = drag_pos.clone();
            let is_dragging = is_dragging.clone();
            move |ev| {
                is_dragging.set(true);
                drag_pos.set(ev.position);
            }
        })
        .on_pointer_up({
            let is_dragging = is_dragging.clone();
            let on_drag_end = on_drag_end.clone();
            move |_| {
                if *is_dragging.get() {
                    is_dragging.set(false);
                    on_drag_end();
                }
            }
        })
        .on_pointer_cancel({
            let is_dragging = is_dragging.clone();
            let on_drag_end = on_drag_end.clone();
            move |_| {
                if *is_dragging.get() {
                    is_dragging.set(false);
                    on_drag_end();
                }
            }
        })
        .on_pointer_move({
            let drag_pos = drag_pos.clone();
            let is_dragging = is_dragging.clone();
            let on_drag = on_drag.clone();
            move |ev| {
                if !*is_dragging.get() {
                    return;
                }
                let prev = *drag_pos.get();
                let cur = ev.position;
                let delta = Vec2 {
                    x: cur.x - prev.x,
                    y: cur.y - prev.y,
                };
                drag_pos.set(cur);
                on_drag(delta);
                crate::frame_clock::request_frame();
            }
        })
    }
    pub fn transformable(
        self,
        state: &crate::gesture::TransformableState,
        lock_rotation_on_zoom_pan: bool,
        enabled: bool,
    ) -> Self {
        state.set_lock_rotation_on_zoom_pan(lock_rotation_on_zoom_pan);
        state.set_enabled(enabled);
        let state = state.clone();
        self.on_action(move |action| match &action {
            crate::shortcuts::Action::Gesture(g) => state.handle_gesture(g),
            _ => false,
        })
    }

    pub fn draggable_with_config(
        self,
        config: crate::gesture::DraggableConfig,
        on_drag_started: impl Fn() + 'static,
        on_drag: impl Fn(Vec2) + 'static,
        on_drag_stopped: impl Fn(f32) + 'static,
    ) -> Self {
        if !config.enabled {
            return self;
        }
        let pointer = crate::remember(|| Cell::new(None));
        let drag_pos = crate::state::remember_mutable(Vec2::default);
        let press_pos = crate::state::remember_mutable(Vec2::default);
        let dragging = crate::state::remember_mutable(|| false);
        let rejected = crate::state::remember_mutable(|| false);
        let last_time = crate::state::remember_mutable(|| None::<web_time::Instant>);
        let last_pos = crate::state::remember_mutable(|| None::<Vec2>);
        let velocity = crate::state::remember_mutable(|| 0.0f32);
        let on_drag = Rc::new(on_drag);
        let on_drag_started = Rc::new(on_drag_started);
        let axis = config.orientation;
        let reverse = config.reverse_direction;
        let slop = config.slop_px;
        let immediate = config.start_drag_immediately;
        let filter = Rc::new(move |d: Vec2| -> Vec2 {
            let mut d = match axis {
                Some(DragOrientation::Horizontal) => Vec2 { x: d.x, y: 0.0 },
                Some(DragOrientation::Vertical) => Vec2 { x: 0.0, y: d.y },
                None => d,
            };
            if reverse {
                d = Vec2 { x: -d.x, y: -d.y };
            }
            d
        });
        let finish_drag = {
            let pointer = pointer.clone();
            let dragging = dragging.clone();
            let rejected = rejected.clone();
            let velocity = velocity.clone();
            Rc::new(move |event: PointerEvent| {
                if pointer.get() != Some((event.kind, event.id)) {
                    return;
                }
                pointer.set(None);
                rejected.set(false);
                if *dragging.get() {
                    dragging.set(false);
                    on_drag_stopped(*velocity.get());
                }
            })
        };
        self.on_pointer_down({
            let pointer = pointer.clone();
            let drag_pos = drag_pos.clone();
            let press_pos = press_pos.clone();
            let dragging = dragging.clone();
            let rejected = rejected.clone();
            let last_time = last_time.clone();
            let last_pos = last_pos.clone();
            let velocity = velocity.clone();
            move |ev| {
                if !matches!(ev.event, PointerEventKind::Down(PointerButton::Primary))
                    || pointer.get().is_some()
                {
                    return;
                }
                pointer.set(Some((ev.kind, ev.id)));
                rejected.set(false);
                press_pos.set(ev.position);
                drag_pos.set(ev.position);
                last_pos.set(Some(ev.position));
                last_time.set(Some(web_time::Instant::now()));
                velocity.set(0.0);
                if immediate {
                    dragging.set(true);
                }
            }
        })
        .on_pointer_move({
            let drag_pos = drag_pos.clone();
            let press_pos = press_pos.clone();
            let dragging = dragging.clone();
            let rejected = rejected.clone();
            let last_time = last_time.clone();
            let last_pos = last_pos.clone();
            let velocity = velocity.clone();
            let on_drag = on_drag.clone();
            let on_drag_started = on_drag_started.clone();
            let filter = filter.clone();
            move |ev| {
                if pointer.get() != Some((ev.kind, ev.id)) {
                    return;
                }
                if !*dragging.get() {
                    if *rejected.get() {
                        return;
                    }
                    let dx = ev.position.x - press_pos.get().x;
                    let dy = ev.position.y - press_pos.get().y;
                    let dist = match axis {
                        Some(DragOrientation::Horizontal) => dx.abs(),
                        Some(DragOrientation::Vertical) => dy.abs(),
                        None => dx.hypot(dy),
                    };
                    if dist < slop {
                        return;
                    }
                    // Orientation lock (Compose awaitTouchSlopOrCancellation):
                    // past slop in the wrong dominant axis loses this gesture
                    // to the ancestor scroller for the rest of the pointer's
                    // life; it must not claim later moves either.
                    let dominant = match axis {
                        Some(DragOrientation::Horizontal) => dx.abs() > dy.abs(),
                        Some(DragOrientation::Vertical) => dy.abs() > dx.abs(),
                        None => true,
                    };
                    if !dominant {
                        rejected.set(true);
                        pointer.set(None);
                        return;
                    }
                    dragging.set(true);
                    on_drag_started();
                    drag_pos.set(ev.position);
                    last_pos.set(Some(ev.position));
                    last_time.set(Some(web_time::Instant::now()));
                    ev.consume();
                    return;
                }
                let prev = *drag_pos.get();
                let delta = filter(Vec2 {
                    x: ev.position.x - prev.x,
                    y: ev.position.y - prev.y,
                });
                drag_pos.set(ev.position);
                let previous_pos = *last_pos.get();
                let previous_time = *last_time.get();
                if let (Some(lp), Some(lt)) = (previous_pos, previous_time) {
                    let now = web_time::Instant::now();
                    let dt = (now - lt).as_secs_f32().max(1.0 / 240.0);
                    let axis_delta = match axis {
                        Some(DragOrientation::Horizontal) => ev.position.x - lp.x,
                        Some(DragOrientation::Vertical) => ev.position.y - lp.y,
                        None => (ev.position.x - lp.x).hypot(ev.position.y - lp.y),
                    };
                    velocity.set(axis_delta / dt);
                    last_pos.set(Some(ev.position));
                    last_time.set(Some(now));
                }
                on_drag(delta);
                ev.consume();
                crate::frame_clock::request_frame();
            }
        })
        .on_pointer_up({
            let finish_drag = finish_drag.clone();
            move |ev| {
                if matches!(ev.event, PointerEventKind::Up(PointerButton::Primary)) {
                    finish_drag(ev);
                }
            }
        })
        .on_pointer_cancel(move |ev| finish_drag(ev))
    }

    pub fn draggable_2d(
        self,
        on_drag_started: impl Fn() + 'static,
        on_drag: impl Fn(Vec2) + 'static,
        on_drag_stopped: impl Fn(f32) + 'static,
    ) -> Self {
        self.draggable_with_config(
            crate::gesture::DraggableConfig::default(),
            on_drag_started,
            on_drag,
            on_drag_stopped,
        )
    }

    pub fn on_pointer_enter(mut self, f: impl Fn(PointerEvent) + 'static) -> Self {
        self.on_pointer_enter = Some(Rc::new(f));
        self
    }
    pub fn on_pointer_leave(mut self, f: impl Fn(PointerEvent) + 'static) -> Self {
        self.on_pointer_leave = Some(Rc::new(f));
        self
    }
    pub fn on_click(mut self, f: impl Fn() + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self.click = true;
        if self.semantics.is_none() {
            self.semantics = Some(crate::Semantics::new(crate::Role::Button));
        }
        self
    }
    pub fn on_double_click(mut self, f: impl Fn() + 'static) -> Self {
        self.on_double_click = Some(Rc::new(f));
        self.click = true;
        self
    }
    pub fn on_long_click(mut self, f: impl Fn() + 'static) -> Self {
        self.on_long_click = Some(Rc::new(f));
        self.click = true;
        self
    }
    pub fn clickable_ext(
        mut self,
        enabled: bool,
        on_click_label: Option<String>,
        role: Option<crate::semantics::Role>,
        on_click: impl Fn() + 'static,
    ) -> Self {
        if !enabled {
            let mut s = self.semantics.clone().unwrap_or_else(|| {
                crate::semantics::Semantics::new(role.unwrap_or(crate::semantics::Role::Button))
            });
            s.enabled = false;
            if let Some(r) = role {
                s.role = r;
            }
            if let Some(l) = on_click_label {
                s.label = Some(l);
            }
            return self.clickable().enabled(false).semantics(s);
        }
        self = self.clickable().on_click(on_click);
        if role.is_some() || on_click_label.is_some() {
            let mut s = self.semantics.clone().unwrap_or_else(|| {
                crate::semantics::Semantics::new(role.unwrap_or(crate::semantics::Role::Button))
            });
            s.enabled = true;
            if let Some(r) = role {
                s.role = r;
            }
            if let Some(l) = on_click_label {
                s.label = Some(l);
            }
            self = self.semantics(s);
        }
        self
    }
    pub fn combined_clickable(
        mut self,
        enabled: bool,
        on_click_label: Option<String>,
        role: Option<crate::semantics::Role>,
        on_long_click_label: Option<String>,
        on_click: impl Fn() + 'static,
        on_long_click: Option<impl Fn() + 'static>,
        on_double_click: Option<impl Fn() + 'static>,
    ) -> Self {
        if !enabled {
            return self.clickable_ext(false, on_click_label, role, || {});
        }
        self = self.clickable_ext(true, on_click_label, role, on_click);
        if let Some(f) = on_long_click {
            self = self.on_long_click(f);
            self.semantics
                .get_or_insert_with(Default::default)
                .long_click_label = on_long_click_label;
        }
        if let Some(f) = on_double_click {
            self = self.on_double_click(f);
        }
        self
    }
    pub fn semantics(mut self, s: crate::Semantics) -> Self {
        self.semantics = Some(s);
        self
    }
    /// Set a stable, test-only identifier (Compose `Modifier.testTag`).
    pub fn test_tag(mut self, tag: impl Into<String>) -> Self {
        let mut s = self.semantics.take().unwrap_or_default();
        s.test_tag = Some(tag.into());
        self.semantics = Some(s);
        self
    }
    pub fn alpha(mut self, a: f32) -> Self {
        self.alpha = Some(a);
        self
    }
    /// Share one element's painted bounds across locations.
    pub fn shared_element(mut self, state: crate::shared::SharedElementState) -> Self {
        self.shared_element = Some(state);
        self
    }
    /// Attach a persistent [`ModifierNode`](crate::modifier_node::ModifierNode).
    ///
    /// The node survives recomposition while the element type and key stay the
    /// same; `update` runs instead of rebuilding it.
    pub fn node(
        mut self,
        element: impl crate::modifier_node::ModifierNodeElement + 'static,
    ) -> Self {
        self.nodes
            .push(crate::modifier_node::ModifierNodeHandle::new(
                std::rc::Rc::new(element),
            ));
        self
    }
    /// [`node`](Self::node) for an element that is already shared.
    pub fn node_shared(
        mut self,
        element: std::rc::Rc<dyn crate::modifier_node::ModifierNodeElement>,
    ) -> Self {
        self.nodes
            .push(crate::modifier_node::ModifierNodeHandle::new(element));
        self
    }
    /// Attach a pointer gesture handler such as
    /// [`TapGestures`](crate::pointer::TapGestures). Gesture state lives in the
    /// modifier node, so it survives recomposition.
    pub fn pointer_input(
        self,
        handler: impl crate::pointer::PointerInputHandler + 'static,
    ) -> Self {
        self.node_shared(crate::pointer::element(Box::new(handler)))
    }
    /// The gesture dispatcher carried by this modifier, if any.
    pub fn pointer_dispatch(&self) -> Option<crate::pointer::PointerInputDispatch> {
        crate::pointer::dispatch_from(&self.nodes)
    }
    /// Reuse nodes from a previous modifier where identity matches.
    ///
    /// Matching is by element identity, not position, so inserting a node at
    /// the front of a chain does not reset the state of every node behind it.
    #[doc(hidden)]
    pub fn adopt_nodes_from(&mut self, previous: &Modifier) {
        let mut taken = vec![false; previous.nodes.len()];
        for handle in &mut self.nodes {
            let matched = previous
                .nodes
                .iter()
                .enumerate()
                .position(|(index, candidate)| !taken[index] && handle.same_identity(candidate));
            if let Some(index) = matched {
                taken[index] = true;
                handle.adopt(&previous.nodes[index]);
            }
        }
    }
    /// Whether `other` has the same node identities in the same order.
    #[doc(hidden)]
    pub fn nodes_identity_matches(&self, other: &Modifier) -> bool {
        self.nodes.len() == other.nodes.len()
            && self
                .nodes
                .iter()
                .zip(&other.nodes)
                .all(|(a, b)| a.same_identity(b))
    }
    /// Mark every attached node as live. Called when a tree node paints.
    #[doc(hidden)]
    pub fn attach_nodes(&self) {
        for handle in &self.nodes {
            handle.ensure_attached();
        }
    }
    /// Render this subtree into an offscreen texture, then composite it
    /// back into the parent with the given group `alpha` (0.0..=1.0).
    /// Allows correct blending when children overlap inside the layer, and
    /// sets up the architecture for future layer effects (shadow, blur, clip).
    pub fn graphics_layer(mut self, alpha: f32) -> Self {
        self.graphics_layer = Some(alpha.clamp(0.0, 1.0));
        self
    }
    /// Configure a graphics layer with a closure that is evaluated on every
    /// paint. Mutating animation state read by the closure updates the layer
    /// without recomposing the view.
    pub fn graphics_layer_with(mut self, block: impl Fn() -> GraphicsLayerScope + 'static) -> Self {
        self.graphics_layer_scope = Some(Rc::new(block));
        self
    }
    /// Configure a graphics layer with a fixed [`GraphicsLayerScope`].
    pub fn graphics_layer_scope(mut self, scope: GraphicsLayerScope) -> Self {
        self.graphics_layer_scope = Some(Rc::new(move || scope.clone()));
        self
    }
    /// Drop shadow with the given `blur_radius` ([`Dp`]) and vertical `offset_y` ([`Dp`]).
    /// The shadow color defaults to black with alpha 64 (~25%). Combines with
    /// [`Modifier::graphics_layer`] to draw a shadow underneath the layer.
    pub fn shadow(mut self, blur_radius: Dp, offset_y: Dp) -> Self {
        self.shadow = Some(ShadowSpec {
            blur_radius: Dp(blur_radius.0.max(0.0)),
            offset_x: Dp::ZERO,
            offset_y,
            color: Color(0, 0, 0, 64),
            spread: Dp::ZERO,
            inset: false,
        });
        self
    }
    /// Drop shadow with a custom color. Alpha 0..=255.
    pub fn shadow_with_color(mut self, blur_radius: Dp, offset_y: Dp, color: Color) -> Self {
        self.shadow = Some(ShadowSpec {
            blur_radius: Dp(blur_radius.0.max(0.0)),
            offset_x: Dp::ZERO,
            offset_y,
            color,
            spread: Dp::ZERO,
            inset: false,
        });
        self
    }
    /// Full Compose-style shadow: `(offset_x, offset_y)` translate the
    /// silhouette, `blur` is the Gaussian radius, `spread` grows it, and
    /// `inset` draws the shadow inside the shape.
    pub fn drop_shadow(
        mut self,
        offset_x: Dp,
        offset_y: Dp,
        blur: Dp,
        spread: Dp,
        color: Color,
        inset: bool,
    ) -> Self {
        self.shadow = Some(ShadowSpec {
            blur_radius: Dp(blur.0.max(0.0)),
            offset_x,
            offset_y,
            color,
            spread,
            inset,
        });
        self
    }
    /// Shadow drawn inside the silhouette. See [`drop_shadow`](Self::drop_shadow).
    pub fn inner_shadow(
        self,
        offset_x: Dp,
        offset_y: Dp,
        blur: Dp,
        spread: Dp,
        color: Color,
    ) -> Self {
        self.drop_shadow(offset_x, offset_y, blur, spread, color, true)
    }
    /// Material-style elevation. Auto-scales blur and offset by `level` ([`Dp`])
    /// and uses a default shadow color. Level 0 = no shadow. 4 = subtle;
    /// 16 = strong. Requires [`Modifier::graphics_layer`] to take effect.
    pub fn elevation(mut self, level: Dp) -> Self {
        if level.0 <= 0.0 {
            self.shadow = None;
            return self;
        }
        self.shadow = Some(ShadowSpec {
            blur_radius: Dp(level.0 * 2.0),
            offset_x: Dp::ZERO,
            offset_y: Dp(level.0 * 0.5),
            color: Color(0, 0, 0, (level.0 * 8.0).clamp(8.0, 80.0) as u8),
            spread: Dp::ZERO,
            inset: false,
        });
        self
    }
    /// [`Modifier::elevation`] with an explicit shadow color, mirroring Compose's
    /// `Modifier.shadow(elevation, ambientColor, spotColor)`. Alpha 0..=255.
    pub fn elevation_with_color(mut self, level: Dp, color: Color) -> Self {
        if level.0 <= 0.0 {
            self.shadow = None;
            return self;
        }
        self.shadow = Some(ShadowSpec {
            blur_radius: Dp(level.0 * 2.0),
            offset_x: Dp::ZERO,
            offset_y: Dp(level.0 * 0.5),
            color,
            spread: Dp::ZERO,
            inset: false,
        });
        self
    }
    /// Shape the shadow to a uniform corner radius, independent of the layer's
    /// own alpha. Mirrors Compose's `Modifier.shadow(shape = RoundedCornerShape)`,
    /// so unclipped square content still casts a rounded shadow. Requires a
    /// [`Modifier::shadow`] or [`Modifier::elevation`] to take effect.
    pub fn shadow_rounded(mut self, radius: Dp) -> Self {
        self.shadow_shape = Some([radius; 4]);
        self
    }
    /// Per-corner radii for the shadow silhouette, like
    /// [`Modifier::clip_rounded_radii`].
    pub fn shadow_rounded_radii(mut self, radii: [Dp; 4]) -> Self {
        self.shadow_shape = Some(radii);
        self
    }
    pub fn transform(mut self, t: Transform) -> Self {
        self.transform = Some(t);
        self
    }
    pub fn grid(mut self, columns: usize, row_gap: Dp, column_gap: Dp) -> Self {
        self.grid = Some(GridConfig {
            columns,
            row_gap,
            column_gap,
        });
        self
    }
    pub fn grid_span(mut self, col_span: u16, row_span: u16) -> Self {
        self.grid_col_span = Some(col_span);
        self.grid_row_span = Some(row_span);
        self
    }
    /// Take this node out of flow: siblings lay out as if it were absent
    /// and this node is positioned by [`offset`](Self::offset) instead.
    ///
    /// Load-bearing for hand-placed overlays: without it taffy ignores the
    /// offsets and every absolutely-placed sibling stacks at the same
    /// in-flow spot. Pair with `.size(...)` + `.inset(Some(x), Some(y),
    /// None, None)` to pin a box at an exact point (e.g. world-anchored
    /// actor surfaces over a viewport).
    pub fn absolute(mut self) -> Self {
        self.position_type = Some(PositionType::Absolute);
        self
    }
    /// In-flow edge offsets are ignored unless paired with
    /// [`absolute`](Self::absolute): taffy only applies these to
    /// out-of-flow nodes. Each side is independent; `None` leaves that
    /// edge to default flow placement. This is the CSS-style edge inset API.
    pub fn inset(
        mut self,
        left: Option<Dp>,
        top: Option<Dp>,
        right: Option<Dp>,
        bottom: Option<Dp>,
    ) -> Self {
        self.offset_left = left;
        self.offset_top = top;
        self.offset_right = right;
        self.offset_bottom = bottom;
        self
    }
    /// Translate the node by `(x, y)` after layout. Setting this field
    /// does not take the node out of flow; use [`absolute`](Self::absolute)
    /// for that. The horizontal offset is mirrored under RTL layouts.
    pub fn offset(mut self, x: Dp, y: Dp) -> Self {
        self.layout_offset = Some((x, y));
        self
    }
    /// Translate the node by `(x, y)` after layout without RTL mirroring.
    pub fn absolute_offset(mut self, x: Dp, y: Dp) -> Self {
        self.absolute_layout_offset = Some((x, y));
        self
    }
    pub fn offset_by_size(mut self, fraction: Vec2) -> Self {
        self.size_fraction_offset = Some(fraction);
        self
    }
    pub fn offset_left(mut self, v: Dp) -> Self {
        self.offset_left = Some(v);
        self
    }
    pub fn offset_right(mut self, v: Dp) -> Self {
        self.offset_right = Some(v);
        self
    }
    pub fn offset_top(mut self, v: Dp) -> Self {
        self.offset_top = Some(v);
        self
    }
    pub fn offset_bottom(mut self, v: Dp) -> Self {
        self.offset_bottom = Some(v);
        self
    }
    pub fn margin(mut self, v: Dp) -> Self {
        self.margin_left = Some(v);
        self.margin_right = Some(v);
        self.margin_top = Some(v);
        self.margin_bottom = Some(v);
        self
    }

    pub fn margin_horizontal(mut self, v: Dp) -> Self {
        self.margin_left = Some(v);
        self.margin_right = Some(v);
        self
    }

    pub fn margin_vertical(mut self, v: Dp) -> Self {
        self.margin_top = Some(v);
        self.margin_bottom = Some(v);
        self
    }
    pub fn aspect_ratio(mut self, ratio: f32) -> Self {
        self.aspect_ratio = Some(ratio);
        self
    }
    /// `fit-content(limit)` width: shrink-wrap content, clamped to `limit` [`Dp`].
    pub fn fit_content_width(mut self, limit: Dp) -> Self {
        self.fit_content_width = Some(Dp(limit.0.max(0.0)));
        self
    }
    /// `fit-content(limit)` height: shrink-wrap content, clamped to `limit` [`Dp`].
    pub fn fit_content_height(mut self, limit: Dp) -> Self {
        self.fit_content_height = Some(Dp(limit.0.max(0.0)));
        self
    }
    /// CSS containment. See [`contain`](Self::contain).
    pub fn contain(mut self, c: Contain) -> Self {
        self.contain = Some(c);
        self
    }
    /// `contain: layout` - independent formatting context, no baseline.
    pub fn contain_layout(mut self) -> Self {
        self.contain = Some(Contain::LAYOUT);
        self
    }
    /// `contain: paint` - independent formatting context.
    pub fn contain_paint(mut self) -> Self {
        self.contain = Some(Contain::PAINT);
        self
    }
    /// `contain: content` (`layout` + `paint`).
    pub fn contain_content(mut self) -> Self {
        self.contain = Some(Contain::CONTENT);
        self
    }
    /// Size this node's width to its min or max intrinsic content size.
    pub fn intrinsic_width(mut self, mode: IntrinsicSize) -> Self {
        self.intrinsic_width = Some(mode);
        self
    }
    /// Size this node's height to its min or max intrinsic content size.
    pub fn intrinsic_height(mut self, mode: IntrinsicSize) -> Self {
        self.intrinsic_height = Some(mode);
        self
    }
    pub fn painter(mut self, f: impl Fn(&mut crate::Scene, crate::Rect, f32) + 'static) -> Self {
        self.painter = Some(Rc::new(f));
        self
    }
    /// Paint the given callback behind the node's own content.
    pub fn draw_behind(
        mut self,
        painter: impl Fn(&mut crate::Scene, crate::Rect, f32) + 'static,
    ) -> Self {
        self.painter = Some(Rc::new(painter));
        self.paint_order = -1;
        self
    }
    /// Paint the given callback on top of the node's own content.
    pub fn draw_with_content(
        mut self,
        painter: impl Fn(&mut crate::Scene, crate::Rect, f32) + 'static,
    ) -> Self {
        self.painter = Some(Rc::new(painter));
        self.paint_order = 1;
        self
    }
    /// Attach a custom GPU callback (like `egui::PaintCallback`). The payload
    /// is type-erased (`Arc<dyn Any>`) so the core crate stays backend-agnostic.
    /// Prefer `repose_render_wgpu::Callback::new` + `repose_ui::Embedded` or
    /// `repose_render_wgpu::Callback::embedded_view` over calling this directly.
    /// `rect` for the callback comes from layout (`SceneNode::Callback.rect`).
    pub fn paint_callback(mut self, payload: crate::PaintCallbackPayload) -> Self {
        self.paint_callback = Some(payload);
        self
    }
    pub fn scale(self, s: f32) -> Self {
        self.scale2(s, s)
    }
    pub fn scale2(mut self, sx: f32, sy: f32) -> Self {
        let mut t = self.transform.unwrap_or_else(Transform::identity);
        t.scale_x *= sx;
        t.scale_y *= sy;
        self.transform = Some(t);
        self
    }
    pub fn translate(mut self, x: f32, y: f32) -> Self {
        let t = self.transform.unwrap_or_else(Transform::identity);
        self.transform = Some(t.combine(&Transform::translate(x, y)));
        self
    }
    pub fn translate_vec2(self, v: Vec2) -> Self {
        self.translate(v.x, v.y)
    }
    pub fn rotate(mut self, radians: f32) -> Self {
        let mut t = self.transform.unwrap_or_else(Transform::identity);
        t.rotate += radians;
        self.transform = Some(t);
        self
    }
    pub fn transform_origin(mut self, x: f32, y: f32) -> Self {
        let mut t = self.transform.unwrap_or_else(Transform::identity);
        t.origin_x = x;
        t.origin_y = y;
        self.transform = Some(t);
        self
    }
    pub fn weight(self, w: f32) -> Self {
        self.weight_with_fill(w, true)
    }
    /// Compose `RowScope.weight(weight, fill)`: with `fill`, the child is
    /// forced into exactly its weighted share (zero basis); without, it keeps
    /// its intrinsic size capped at its share and does not grow into it, so
    /// following siblings stay adjacent to the content.
    pub fn weight_with_fill(mut self, w: f32, fill: bool) -> Self {
        let w = w.max(0.0);
        self.weight_value = Some(w);
        self.weight_fill = fill;
        self.flex_grow = Some(if fill { w } else { 0.0 });
        self.flex_shrink = Some(1.0);
        // Zero the automatic min size so the item may shrink below its content
        // width (the flexbox `min-width: auto` trap). Callers that need a floor
        // must set it *after* `weight`.
        self.min_width = Some(Dp::ZERO);
        self.min_height = Some(Dp::ZERO);
        if fill {
            self.flex_basis = Some(Dp::ZERO);
            self.flex_basis_content = false;
        } else {
            self.flex_basis = None;
            self.flex_basis_content = false;
        }
        self
    }
    /// Marks this view as a repaint boundary candidate.
    ///
    /// The engine may cache its painted output.
    pub fn repaint_boundary(mut self) -> Self {
        self.repaint_boundary = true;
        self
    }
    pub fn on_action(mut self, f: impl Fn(crate::shortcuts::Action) -> bool + 'static) -> Self {
        self.on_action = Some(Rc::new(f));
        self
    }
    pub fn on_set_progress(mut self, f: impl Fn(f32) + 'static) -> Self {
        self.on_set_progress = Some(Rc::new(f));
        self
    }
    pub fn on_expand(mut self, f: impl Fn() + 'static) -> Self {
        self.on_expand = Some(Rc::new(f));
        self
    }
    pub fn on_collapse(mut self, f: impl Fn() + 'static) -> Self {
        self.on_collapse = Some(Rc::new(f));
        self
    }
    pub fn on_dismiss(mut self, f: impl Fn() + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(f));
        self
    }
    fn with_semantics_mut(mut self, f: impl FnOnce(&mut crate::Semantics)) -> Self {
        let mut s = self.semantics.take().unwrap_or_default();
        f(&mut s);
        self.semantics = Some(s);
        self
    }
    pub fn heading(self) -> Self {
        self.with_semantics_mut(|s| s.heading = true)
    }
    pub fn live_region(self, region: crate::LiveRegion) -> Self {
        self.with_semantics_mut(|s| s.live_region = Some(region))
    }
    pub fn state_description(self, description: impl Into<String>) -> Self {
        self.with_semantics_mut(|s| s.state_description = Some(description.into()))
    }
    pub fn traversal_index(self, index: f32) -> Self {
        self.with_semantics_mut(|s| s.traversal_index = Some(index))
    }
    pub fn traversal_group(self) -> Self {
        self.with_semantics_mut(|s| s.is_traversal_group = true)
    }
    pub fn hidden_from_accessibility(self) -> Self {
        self.with_semantics_mut(|s| s.hidden = true)
    }
    pub fn collection_info(self, rows: usize, columns: usize) -> Self {
        self.with_semantics_mut(|s| {
            s.collection_rows = Some(rows);
            s.collection_columns = Some(columns);
        })
    }
    pub fn collection_item(self, row: usize, column: usize) -> Self {
        self.with_semantics_mut(|s| {
            s.row_index = Some(row);
            s.column_index = Some(column);
        })
    }
    pub fn progress_range(self, info: crate::ProgressRangeInfo) -> Self {
        self.with_semantics_mut(|s| s.progress = Some(info))
    }
    pub fn semantics_error(self, message: impl Into<String>) -> Self {
        self.with_semantics_mut(|s| s.error = Some(message.into()))
    }
    pub fn expandable(self, expanded: bool) -> Self {
        self.with_semantics_mut(|s| s.expanded = Some(expanded))
    }

    /// Mark this node as a drag source. Return `Some(payload)` to start dragging.
    pub fn on_drag_start(
        mut self,
        f: impl Fn(crate::dnd::DragStart) -> Option<crate::dnd::DragPayload> + 'static,
    ) -> Self {
        self.on_drag_start = Some(Rc::new(f));
        self
    }

    /// Called when a drag ends (drop accepted or canceled/ignored).
    pub fn on_drag_end(mut self, f: impl Fn(crate::dnd::DragEnd) + 'static) -> Self {
        self.on_drag_end = Some(Rc::new(f));
        self
    }

    /// Called when a drag first enters this target.
    pub fn on_drag_enter(mut self, f: impl Fn(crate::dnd::DragOver) + 'static) -> Self {
        self.on_drag_enter = Some(Rc::new(f));
        self
    }

    /// Called on every pointer move while a drag is over this target.
    pub fn on_drag_over(mut self, f: impl Fn(crate::dnd::DragOver) + 'static) -> Self {
        self.on_drag_over = Some(Rc::new(f));
        self
    }

    /// Called when a drag leaves this target.
    pub fn on_drag_leave(mut self, f: impl Fn(crate::dnd::DragOver) + 'static) -> Self {
        self.on_drag_leave = Some(Rc::new(f));
        self
    }

    /// Called on pointer release while a drag is over this target.
    /// Return `true` to accept the drop.
    pub fn on_drop(mut self, f: impl Fn(crate::dnd::DropEvent) -> bool + 'static) -> Self {
        self.on_drop = Some(Rc::new(f));
        self
    }

    /// Custom drag preview decoration (Compose `drawDragDecoration`).
    ///
    /// Called every frame while this node is the active drag source.
    /// Coordinates are screen px; see [`crate::dnd::DragPreviewCtx`].
    pub fn draw_drag_decoration(
        mut self,
        f: impl Fn(&mut crate::Scene, &crate::dnd::DragPreviewCtx) + 'static,
    ) -> Self {
        self.drag_preview = Some(Rc::new(f));
        self
    }

    /// Same as [`Self::draw_drag_decoration`] but takes an existing [`crate::dnd::DragPreview`] Rc.
    pub fn draw_drag_decoration_rc(mut self, preview: crate::dnd::DragPreview) -> Self {
        self.drag_preview = Some(preview);
        self
    }

    /// Convenience: floating label chip as the drag preview.
    pub fn drag_preview_label(self, label: impl Into<String>, accent: crate::Color) -> Self {
        self.draw_drag_decoration_rc(crate::dnd::drag_preview_label(label, accent))
    }

    /// Convenience: elevated chip preview.
    pub fn drag_preview_chip(self, label: impl Into<String>, accent: crate::Color) -> Self {
        self.draw_drag_decoration_rc(crate::dnd::drag_preview_chip(label, accent))
    }

    /// Set the cursor icon hint for desktop/web runners.
    pub fn cursor(mut self, c: crate::CursorIcon) -> Self {
        self.cursor = Some(c);
        self
    }

    /// Animate size changes smoothly when the content's natural size changes.
    /// Uses the provided `AnimationSpec` for the transition.
    /// The content will be clipped to the animated size during transitions.
    pub fn animate_content_size(mut self, spec: AnimationSpec) -> Self {
        self.animate_content_size = Some(spec);
        self
    }

    /// Attach a `FocusRequester` to this view. The requester will be associated
    /// with the view's focusable element, allowing programmatic focus requests.
    pub fn focus_requester(mut self, fr: crate::runtime::FocusRequester) -> Self {
        self.focus_requester = Some(fr);
        self
    }

    /// Scroll ancestor containers to reveal this view when requested.
    pub fn bring_into_view(mut self, r: crate::runtime::BringIntoViewRequester) -> Self {
        self.bring_into_view = Some(r);
        self
    }

    /// Called when this view's bounds change (Compose `onFocusedBoundsChanged`).
    pub fn on_focused_bounds_changed(mut self, f: impl Fn(crate::Rect) + 'static) -> Self {
        self.on_focused_bounds_changed = Some(Rc::new(f));
        self
    }

    /// Make this composable a focus target (`.focusable(true)`).
    /// Corresponds to Compose's `Modifier.focusTarget()`.
    pub fn focus_target(mut self) -> Self {
        self.focusable = Some(true);
        self
    }

    /// Register a callback that fires when this view gains or loses keyboard focus.
    /// The argument is `true` when the view receives focus, `false` when it loses it.
    pub fn on_focus_changed(mut self, f: impl Fn(bool) + 'static) -> Self {
        self.on_focus_changed = Some(Rc::new(f));
        self
    }

    /// Called after layout when this element's position changes.
    /// The callback receives the element's window rect in physical pixels.
    /// Fires whenever the rect changes, including on the initial layout.
    pub fn on_globally_positioned(mut self, f: impl Fn(crate::Rect) + 'static) -> Self {
        self.on_globally_positioned = Some(Rc::new(f));
        self
    }

    /// Called after layout when this element's size changes.
    /// Provides the new (width, height) in physical pixels.
    pub fn on_size_changed(mut self, f: impl Fn(crate::Vec2) + 'static) -> Self {
        self.on_size_changed = Some(Rc::new(f));
        self
    }

    pub fn popup_position(mut self, position: impl Fn(Vec2) -> PopupPosition + 'static) -> Self {
        self.popup_position = Some(Rc::new(position));
        self.absolute()
    }

    /// Called when a key event is received while this element is focused.
    /// Return `true` to indicate the event was consumed and should not
    /// propagate further (e.g. to text input handling or shortcut dispatch).
    pub fn on_key_event(mut self, f: impl Fn(crate::input::KeyEvent) -> bool + 'static) -> Self {
        self.on_key_event = Some(Rc::new(f));
        self
    }

    /// Called when an IME event is received while this element is focused.
    /// Return `true` to indicate the event was consumed.
    pub fn on_ime(mut self, f: impl Fn(crate::input::ImeEvent) -> bool + 'static) -> Self {
        self.on_ime = Some(Rc::new(f));
        self
    }

    /// Preview variant of `on_key_event`. Called before `on_key_event`;
    /// if the preview handler returns `true`, the event is consumed
    /// and `on_key_event` is NOT called.
    pub fn on_preview_key_event(
        mut self,
        f: impl Fn(crate::input::KeyEvent) -> bool + 'static,
    ) -> Self {
        self.on_preview_key_event = Some(Rc::new(f));
        self
    }

    /// Apply a gaussian blur to this element's rendered content.
    /// `radius` is the uniform blur radius in [`Dp`].
    /// Larger values produce a stronger blur.
    /// Uses `Rectangle` edge treatment (clip to bounds).
    ///
    /// Requires `graphics_layer` to be enabled (set automatically if not).
    pub fn blur(mut self, radius: Dp) -> Self {
        self.blur = Some(BlurStyle {
            radius_x: Dp(radius.0.max(0.0)),
            radius_y: Dp(radius.0.max(0.0)),
            edge_treatment: BlurredEdgeTreatment::Rectangle,
        });
        self
    }

    /// Apply a gaussian blur with separate horizontal/vertical radii ([`Dp`]).
    /// `edge_treatment` controls how edge pixels are handled.
    ///
    /// Requires `graphics_layer` to be enabled (set automatically if not).
    pub fn blur_with_edge(
        mut self,
        radius_x: Dp,
        radius_y: Dp,
        edge_treatment: BlurredEdgeTreatment,
    ) -> Self {
        self.blur = Some(BlurStyle {
            radius_x: Dp(radius_x.0.max(0.0)),
            radius_y: Dp(radius_y.0.max(0.0)),
            edge_treatment,
        });
        self
    }

    /// Override this element's measured size with a custom callback.
    /// The callback receives `LayoutConstraints` (min/max width/height in [`Dp`]),
    /// where `max_width`/`max_height` may be `Dp::INFINITY` if unbounded.
    /// Returns `(width, height)` for this element, in [`Dp`].
    ///
    /// Child placement is handled by the parent layout (same as Compose's
    /// `Modifier.size` family).
    pub fn layout(mut self, f: impl Fn(LayoutConstraints) -> (Dp, Dp) + 'static) -> Self {
        self.layout = Some(Rc::new(f));
        self
    }

    /// Mark this Box as a text input field with the given configuration.
    pub fn text_input(mut self, config: TextInputConfig) -> Self {
        self.text_input = Some(Box::new(config));
        self
    }

    /// Attach a text selection to this `Text` node. The layout engine paints the
    /// highlight behind the glyphs, using this node's real text layout.
    pub fn text_selection(mut self, selection: crate::text::TextSelection) -> Self {
        self.text_selection = Some(selection);
        self
    }

    /// Attach an indication (ripple/highlight) factory for visual feedback.
    /// The factory is paired with an `InteractionSource` (via `.interaction_source(...)`)
    /// to draw press/hover/focus visual feedback.
    pub fn indication(mut self, factory: Rc<dyn IndicationNodeFactory>) -> Self {
        self.indication = Some(factory);
        self
    }
}
