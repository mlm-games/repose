//! # TextField model
//!
//! Repose TextFields are fully controlled widgets. The visual `View` only
//! describes *where* the field is and what its hint is; the *state* lives in
//! `TextFieldState`, which the platform runner owns.
//!
//! ```rust,ignore
//! pub struct TextFieldState {
//!     pub text: String,
//!     pub selection: Range<usize>,      // byte offsets
//!     pub composition: Option<Range<usize>>, // IME preedit range
//!     pub scroll_offset: f32,           // px, left edge of visible text
//!     pub drag_anchor: Option<usize>,   // selection start for drag
//!     pub blink_start: Instant,         // caret blink timer
//!     pub inner_width: f32,             // px, content box width
//! }
//! ```
//!
//! Key properties:
//!
//! - Grapheme‑safe editing: cursor movement, deletion, and selection operate
//!   on extended grapheme clusters (via `unicode-segmentation`), not raw bytes.
//! - IME support: `set_composition`, `commit_composition`, and
//!   `cancel_composition` integrate with platform IME events.
//! - Horizontal scrolling: `scroll_offset` plus `ensure_caret_visible` keep
//!   the caret within the visible inner rect.
//!
//! Platform runners (`repose-platform`) keep a `HashMap<u64, Rc<RefCell<TextFieldState>>>`
//! indexed by a stable `tf_state_key`. During layout/paint, this map is passed
//! into `layout_and_paint`, which renders:
//!
//! - Selection highlight
//! - Composition underline
//! - Text (value or hint)
//! - Caret (with blink)
//!
//! And exposes `on_text_change` / `on_text_submit` callbacks via `HitRegion`
//! so your app can react to edits.

use repose_core::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use unicode_segmentation::UnicodeSegmentation;
use web_time::Duration;
use web_time::Instant;

use crate::layout::mul_alpha_color;
use crate::text_selection::{
    SELECTION_BACKGROUND_ALPHA, SelectionLine, push_selection, selection_brush, selection_rects,
};

static NEXT_TEXTFIELD_TRANSFORM_ID: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static TEXTFIELD_STATES: RefCell<HashMap<u64, Weak<RefCell<TextFieldState>>>> =
        RefCell::new(HashMap::new());
    static TEXTFIELD_TRANSFORMS: RefCell<HashMap<u64, TextFieldTransformEntry>> =
        RefCell::new(HashMap::new());
    static TEXTFIELD_TRANSFORM_MARKERS: RefCell<HashMap<u64, u64>> =
        RefCell::new(HashMap::new());
}

#[derive(Clone)]
struct TextFieldTransforms {
    visual: Option<Rc<dyn VisualTransformation>>,
    input: Option<Rc<dyn InputTransformation>>,
    output: Option<Rc<dyn OutputTransformation>>,
    codepoint: Option<Rc<CodepointTransformation>>,
}

struct TextFieldTransformEntry {
    transforms: TextFieldTransforms,
    marker: Weak<TextFieldTransformMarker>,
}

#[derive(Debug)]
struct TextFieldTransformMarker(u64);

impl VisualTransformation for TextFieldTransformMarker {
    fn filter(&self, text: &AnnotatedString) -> TransformedText {
        let transforms = TEXTFIELD_TRANSFORMS.with(|all| {
            all.borrow()
                .get(&self.0)
                .map(|entry| entry.transforms.clone())
        });
        let Some(transforms) = transforms else {
            return TransformedText::new(text.clone(), Box::new(IdentityOffsetMapping));
        };
        let mut transformed = transforms.visual.as_ref().map_or_else(
            || TransformedText::new(text.clone(), Box::new(IdentityOffsetMapping)),
            |visual| visual.filter(text),
        );
        if let Some(output) = &transforms.output {
            let before = transformed.text.text.clone();
            let mut buffer = TransformationBuffer::new(before.clone(), 0..before.len());
            output.transform_output(&mut buffer);
            let after = buffer.text;
            let stage = CodepointOffsetMapping::new(&before, &after);
            transformed.offset_mapping = Box::new(ComposedOffsetMapping {
                first: transformed.offset_mapping,
                second: Box::new(stage),
            });
            transformed.text.text = after;
        }
        if let Some(codepoint) = &transforms.codepoint {
            let before = transformed.text.text.clone();
            let after = before
                .chars()
                .enumerate()
                .map(|(index, ch)| codepoint.transform(index, ch))
                .collect::<String>();
            let stage = CodepointOffsetMapping::new(&before, &after);
            transformed.offset_mapping = Box::new(ComposedOffsetMapping {
                first: transformed.offset_mapping,
                second: Box::new(stage),
            });
            transformed.text.text = after;
        }
        transformed
    }
}

pub fn set_textfield_state(key: u64, state: Rc<RefCell<TextFieldState>>) {
    TEXTFIELD_STATES.with(|states| {
        states.borrow_mut().insert(key, Rc::downgrade(&state));
    });
}

pub fn get_textfield_state(key: u64) -> Option<Rc<RefCell<TextFieldState>>> {
    TEXTFIELD_STATES.with(|states| states.borrow().get(&key).and_then(Weak::upgrade))
}

pub(crate) fn prune_textfield_registries() {
    TEXTFIELD_STATES.with(|states| {
        states
            .borrow_mut()
            .retain(|_, state| state.strong_count() != 0);
    });
    let mut live = std::collections::HashSet::new();
    TEXTFIELD_TRANSFORMS.with(|transforms| {
        transforms.borrow_mut().retain(|id, entry| {
            let keep = entry.marker.strong_count() != 0;
            if keep {
                live.insert(*id);
            }
            keep
        });
    });
    TEXTFIELD_TRANSFORM_MARKERS.with(|markers| {
        markers.borrow_mut().retain(|_, id| live.contains(id));
    });
}

/// Pointer travel that cancels a pending tap, in dp. Compose's
/// `detectTapGestures` treats a press that moves past the platform touch
/// slop as a drag, so the tap never fires. This is the value Compose's
/// `ViewConfiguration.touchSlop` resolves to on Android.
pub const TAP_SLOP_DP: f32 = 18.0;

/// Physical-pixel tolerance for counting a second tap as a double tap.
/// Compose's `distanceIsTolerable` uses `viewConfiguration.pointerSlop`,
/// which scales with density; `TAP_SLOP_DP` is repose's matching dp value.
pub fn tap_slop_px(scale: f32) -> f32 {
    TAP_SLOP_DP
        * if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        }
}

pub fn ensure_caret_visible(state: &mut TextFieldState, multiline: bool) {
    let metrics = TextFieldMetrics::default();
    ensure_caret_visible_with_metrics(state, multiline, &metrics);
}

pub fn ensure_caret_visible_with_metrics(
    state: &mut TextFieldState,
    multiline: bool,
    metrics: &TextFieldMetrics,
) {
    let caret = state.caret_index();
    let (display, display_caret) = if let Some(transformation) = &state.visual_transformation {
        let annotated = repose_core::AnnotatedString::new(state.text.clone(), vec![]);
        let transformed = transformation.filter(&annotated);
        let offset = transformed.offset_mapping.original_to_transformed(caret);
        (transformed.text.text, offset)
    } else {
        (state.text.clone(), caret)
    };
    let wrap_width = state.inner_width.max(1.0);
    // A single-line field shapes newlines as spaces, like the paint path.
    let display = if multiline {
        display
    } else {
        single_line_text(&display)
    };
    if multiline {
        let (cx, cy, _) =
            caret_xy_for_byte_with_metrics(&display, wrap_width, display_caret, metrics);
        state.ensure_caret_rect_visible_xy(
            cx,
            cy,
            metrics.line_height_px.max(1.0),
            state.inner_width,
            state.inner_height,
            Dp(2.0).to_px().0,
        );
        // Caret-at-end gives the content extent on both axes.
        let (end_x, end_y, _) =
            caret_xy_for_byte_with_metrics(&display, wrap_width, display.len(), metrics);
        state.clamp_scroll(end_x, end_y + metrics.line_height_px.max(1.0));
    } else {
        let measured = measure_text(&display, metrics.font_px, metrics.measure_config());
        let caret_x = measured
            .positions
            .get(byte_to_char_index(&measured, display_caret))
            .copied()
            .unwrap_or(0.0);
        state.ensure_caret_visible(caret_x, wrap_width, Dp(2.0).to_px().0);
        let content_w = measured.content_width();
        state.clamp_scroll(content_w, state.inner_height);
    }
}

/// Maximum number of undo/redo operations stored in history.
const TEXT_UNDO_CAPACITY: usize = 100;

/// Time window (ms) within which consecutive operations can be merged.
const SNAPSHOTS_INTERVAL_MILLIS: u128 = 5000;

/// Type of text edit operation.
#[derive(Clone, Copy, Debug, PartialEq)]
enum TextEditType {
    Insert,
    Delete,
    Replace,
}

/// Direction of a deletion.
#[derive(Clone, Copy, Debug, PartialEq)]
enum TextDeleteType {
    Start, // backspace: cursor moving towards start
    End,   // delete forward: cursor moving towards end
    Inner, // selection removed
    NotByUser,
}

/// A single atomic text change that can be undone/redone.
#[derive(Clone, Debug)]
pub struct TextUndoOp {
    /// Start point of the change in the text.
    pub index: usize,
    /// Text that was present before the change (being replaced/deleted).
    pub pre_text: String,
    /// Text that was inserted (replacing pre_text).
    pub post_text: String,
    /// Selection before the change.
    pub pre_selection: Range<usize>,
    /// Selection after the change.
    pub post_selection: Range<usize>,
    /// When this change was first committed.
    pub time: Instant,
    /// Whether this change can merge with adjacent operations.
    pub can_merge: bool,
}

impl TextUndoOp {
    fn edit_type(&self) -> TextEditType {
        match (self.pre_text.is_empty(), self.post_text.is_empty()) {
            (true, true) => unreachable!("Both pre and post text cannot be empty"),
            (true, false) => TextEditType::Insert,
            (false, true) => TextEditType::Delete,
            (false, false) => TextEditType::Replace,
        }
    }

    fn is_newline(&self) -> bool {
        self.post_text == "\n" || self.post_text == "\r\n"
    }

    /// Try to merge `self` (earlier) with `next` (later). Returns merged op if merge is possible.
    fn try_merge(&self, next: &TextUndoOp) -> Option<TextUndoOp> {
        if !self.can_merge || !next.can_merge {
            return None;
        }

        let elapsed = next.time.saturating_duration_since(self.time);
        if elapsed.as_millis() >= SNAPSHOTS_INTERVAL_MILLIS {
            return None;
        }

        if self.is_newline() || next.is_newline() {
            return None;
        }

        let self_type = self.edit_type();
        if self_type != next.edit_type() {
            return None;
        }

        match self_type {
            TextEditType::Insert => {
                // Only merge if next insertion continues from the end of this one
                if self.index + self.post_text.len() == next.index {
                    Some(TextUndoOp {
                        index: self.index,
                        pre_text: String::new(),
                        post_text: format!("{}{}", self.post_text, next.post_text),
                        pre_selection: self.pre_selection.clone(),
                        post_selection: next.post_selection.clone(),
                        time: self.time,
                        can_merge: true,
                    })
                } else {
                    None
                }
            }
            TextEditType::Delete => {
                let self_del = self.deletion_type();
                let next_del = next.deletion_type();
                // Only merge consecutive deletions with same directionality
                if self_del == next_del
                    && (self_del == TextDeleteType::Start || self_del == TextDeleteType::End)
                {
                    if self.index == next.index + next.pre_text.len() {
                        // This op is after next (backspace: deleting right-to-left)
                        Some(TextUndoOp {
                            index: next.index,
                            pre_text: format!("{}{}", next.pre_text, self.pre_text),
                            post_text: String::new(),
                            pre_selection: self.pre_selection.clone(),
                            post_selection: next.post_selection.clone(),
                            time: self.time,
                            can_merge: true,
                        })
                    } else if self.index == next.index {
                        // Same position (delete forward: deleting left-to-right)
                        Some(TextUndoOp {
                            index: self.index,
                            pre_text: format!("{}{}", self.pre_text, next.pre_text),
                            post_text: String::new(),
                            pre_selection: self.pre_selection.clone(),
                            post_selection: next.post_selection.clone(),
                            time: self.time,
                            can_merge: true,
                        })
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
            TextEditType::Replace => None,
        }
    }

    /// Determine the deletion direction. Only meaningful when edit_type is Delete.
    fn deletion_type(&self) -> TextDeleteType {
        if self.edit_type() != TextEditType::Delete {
            return TextDeleteType::NotByUser;
        }
        if self.post_selection.start != self.post_selection.end {
            return TextDeleteType::NotByUser;
        }
        if self.pre_selection.start == self.pre_selection.end {
            // Collapsed selection before delete: cursor moved
            if self.pre_selection.start > self.post_selection.start {
                TextDeleteType::Start // backspace
            } else {
                TextDeleteType::End // delete forward
            }
        } else if self.pre_selection.start == self.post_selection.start
            && self.pre_selection.start == self.index
        {
            TextDeleteType::Inner
        } else {
            TextDeleteType::NotByUser
        }
    }
}

/// Spring physics constants for smooth scroll animation.
const SCROLL_STIFFNESS: f32 = 300.0;
const SCROLL_DAMPING: f32 = 30.0;

/// Logical font size for TextField in [`Sp`] (converted to px at
/// measure/paint time, including `TextScale`).
pub const TF_FONT_SP: Sp = Sp(16.0);

/// Configures the keyboard for a text field.
#[derive(Clone, Copy, Debug)]
pub struct KeyboardOptions {
    pub keyboard_type: repose_core::KeyboardType,
    pub autocorrect: bool,
    pub capitalization: repose_core::KeyboardCapitalization,
}

impl Default for KeyboardOptions {
    fn default() -> Self {
        Self {
            keyboard_type: repose_core::KeyboardType::default(),
            autocorrect: true,
            capitalization: repose_core::KeyboardCapitalization::default(),
        }
    }
}
/// Horizontal padding inside the TextField in [`Dp`].
pub const TF_PADDING_X: Dp = Dp(8.0);

pub struct TextMetrics {
    /// positions[i] = advance up to the i-th grapheme (len == graphemes + 1)
    pub positions: Vec<f32>, // px
    /// byte_offsets[i] = byte index of the i-th grapheme (last == text.len())
    pub byte_offsets: Vec<usize>,
}

impl TextMetrics {
    pub fn content_width(&self) -> f32 {
        let min = self.positions.iter().copied().fold(f32::INFINITY, f32::min);
        let max = self
            .positions
            .iter()
            .copied()
            .fold(f32::NEG_INFINITY, f32::max);
        if min.is_finite() && max.is_finite() {
            (max - min).max(0.0)
        } else {
            0.0
        }
    }
}

#[derive(Clone)]
pub struct TextMeasureConfig {
    pub font_family: Option<&'static str>,
    pub font_weight: u16,
    pub font_style: u8,
    pub letter_spacing: f32,
    pub font_variation_settings: Option<String>,
}

impl Default for TextMeasureConfig {
    fn default() -> Self {
        Self {
            font_family: None,
            font_weight: 400,
            font_style: 0,
            letter_spacing: 0.0,
            font_variation_settings: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct TextFieldMetrics {
    pub font_px: f32,
    pub font_family: Option<&'static str>,
    pub font_weight: u16,
    pub font_style: u8,
    pub letter_spacing_px: f32,
    pub font_variation_settings: Option<String>,
    pub line_height_px: f32,
}

impl Default for TextFieldMetrics {
    fn default() -> Self {
        let font_px = TF_FONT_SP.to_px().0;
        Self {
            font_px,
            font_family: None,
            font_weight: 400,
            font_style: 0,
            letter_spacing_px: 0.0,
            font_variation_settings: None,
            line_height_px: Sp(24.0).to_px().0,
        }
    }
}

impl TextFieldMetrics {
    pub fn line_height_for_font(
        font_px: f32,
        requested: f32,
        family: Option<&str>,
        weight: u16,
    ) -> f32 {
        let (ascent, descent) = repose_text::primary_font_vertical_metrics(family, weight, font_px);
        requested
            .max(ascent.ceil() + descent.ceil())
            .max(font_px)
            .ceil()
    }

    pub(crate) fn line_dimensions(
        size: Sp,
        height: Sp,
        family: Option<&str>,
        weight: u16,
        to_px: &dyn Fn(Sp) -> f32,
    ) -> (f32, f32) {
        let font_px = to_px(if size.0 > 0.0 { size } else { TF_FONT_SP });
        let requested = if height.0 > 0.0 {
            to_px(height)
        } else if size.0 > 0.0 {
            font_px
        } else {
            to_px(Sp(24.0))
        };
        (
            font_px,
            Self::line_height_for_font(font_px, requested, family, weight),
        )
    }

    pub(crate) fn from_config(config: &TextInputConfig) -> Self {
        let style = config.text_style.clone().unwrap_or_default();
        let font_weight = style.font_weight.unwrap_or(400);
        let (font_px, line_height_px) = Self::line_dimensions(
            style.font_size,
            style.line_height,
            style.font_family,
            font_weight,
            &|sp| sp.to_px().0,
        );
        Self {
            font_px,
            font_family: style.font_family,
            font_weight,
            font_style: style.font_style.unwrap_or(0),
            letter_spacing_px: style.letter_spacing.to_px().0,
            font_variation_settings: style.font_variation_settings.clone(),
            line_height_px,
        }
    }

    pub fn measure_config(&self) -> TextMeasureConfig {
        TextMeasureConfig {
            font_family: self.font_family,
            font_weight: self.font_weight,
            font_style: self.font_style,
            letter_spacing: self.letter_spacing_px,
            font_variation_settings: self.font_variation_settings.clone(),
        }
    }
}

struct TransformationBuffer {
    text: String,
    selection: Range<usize>,
    original_text: String,
    original_selection: Range<usize>,
}

impl TransformationBuffer {
    fn new(text: String, selection: Range<usize>) -> Self {
        let selection = clamp_range(&text, selection);
        Self {
            original_text: text.clone(),
            original_selection: selection.clone(),
            text,
            selection,
        }
    }

    fn normalized(&mut self) {
        self.selection = clamp_range(&self.text, self.selection.clone());
    }
}

impl TextFieldBuffer for TransformationBuffer {
    fn text(&self) -> &str {
        &self.text
    }

    fn set_text(&mut self, text: &str) {
        self.text = text.to_string();
        self.normalized();
    }

    fn selection(&self) -> TextRange {
        // The interface speaks character indices; the field speaks bytes.
        TextRange::new(
            char_for_byte(&self.text, self.selection.start),
            char_for_byte(&self.text, self.selection.end),
        )
    }

    fn set_selection(&mut self, selection: TextRange) {
        let (start, end) = if selection.start <= selection.end {
            (selection.start, selection.end)
        } else {
            (selection.end, selection.start)
        };
        self.selection = clamp_range(
            &self.text,
            byte_for_char(&self.text, start)..byte_for_char(&self.text, end),
        );
    }

    fn length(&self) -> usize {
        self.text.chars().count()
    }

    fn replace(&mut self, start: usize, end: usize, text: &str) {
        let start = byte_for_char(&self.text, start);
        let end = byte_for_char(&self.text, end);
        self.text.replace_range(start..end.max(start), text);
        self.selection = clamp_range(&self.text, start..start + text.len());
    }

    fn insert(&mut self, index: usize, text: &str) {
        let start = byte_for_char(&self.text, index);
        self.text.insert_str(start, text);
        self.selection = clamp_range(&self.text, start..start + text.len());
    }

    fn delete(&mut self, start: usize, end: usize) {
        let start = byte_for_char(&self.text, start);
        let end = byte_for_char(&self.text, end);
        self.text.replace_range(start..end.max(start), "");
        self.selection = clamp_range(&self.text, start..start);
    }

    fn place_cursor_before_char_at(&mut self, index: usize) {
        let start = byte_for_char(&self.text, index);
        self.selection = clamp_range(&self.text, start..start);
    }

    fn place_cursor_at_end(&mut self) {
        let end = self.text.len();
        self.selection = end..end;
    }

    fn select_all(&mut self) {
        self.selection = 0..self.text.len();
    }

    fn revert_all_changes(&mut self) {
        self.text = self.original_text.clone();
        self.selection = self.original_selection.clone();
    }

    fn original_text(&self) -> &str {
        &self.original_text
    }

    fn original_selection(&self) -> TextRange {
        TextRange::new(self.original_selection.start, self.original_selection.end)
    }

    fn has_selection(&self) -> bool {
        self.selection.start != self.selection.end
    }
}

fn byte_for_char(text: &str, index: usize) -> usize {
    text.char_indices().nth(index).map_or(text.len(), |v| v.0)
}

fn char_for_byte(text: &str, byte: usize) -> usize {
    let byte = clamp_to_char_boundary(text, byte.min(text.len()));
    text[..byte].chars().count()
}

fn clamp_range(text: &str, range: Range<usize>) -> Range<usize> {
    let mut start = range.start.min(text.len());
    let mut end = range.end.min(text.len());
    while start > 0 && !text.is_char_boundary(start) {
        start -= 1;
    }
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    start..end
}

#[derive(Debug)]
struct CodepointOffsetMapping {
    original: Vec<usize>,
    transformed: Vec<usize>,
}

impl CodepointOffsetMapping {
    fn new(original: &str, transformed: &str) -> Self {
        let original_offsets: Vec<usize> = original
            .char_indices()
            .map(|(index, _)| index)
            .chain(std::iter::once(original.len()))
            .collect();
        let transformed_offsets: Vec<usize> = transformed
            .char_indices()
            .map(|(index, _)| index)
            .chain(std::iter::once(transformed.len()))
            .collect();
        Self {
            original: original_offsets,
            transformed: transformed_offsets,
        }
    }

    /// The offset in `to` for the character boundary at or before `value` in
    /// `from`. Past the shared characters the tail collapses to the end.
    fn map(from: &[usize], to: &[usize], value: usize) -> usize {
        let index = match from.binary_search(&value) {
            Ok(index) => index,
            Err(index) => index.saturating_sub(1),
        };
        to.get(index)
            .copied()
            .or_else(|| to.last().copied())
            .unwrap_or(0)
    }
}

impl OffsetMapping for CodepointOffsetMapping {
    fn original_to_transformed(&self, offset: usize) -> usize {
        Self::map(&self.original, &self.transformed, offset)
    }

    fn transformed_to_original(&self, offset: usize) -> usize {
        Self::map(&self.transformed, &self.original, offset)
    }

    fn clone_box(&self) -> Box<dyn OffsetMapping> {
        Box::new(Self {
            original: self.original.clone(),
            transformed: self.transformed.clone(),
        })
    }
}

#[derive(Debug)]
struct ComposedOffsetMapping {
    first: Box<dyn OffsetMapping>,
    second: Box<dyn OffsetMapping>,
}

impl OffsetMapping for ComposedOffsetMapping {
    fn original_to_transformed(&self, offset: usize) -> usize {
        self.second
            .original_to_transformed(self.first.original_to_transformed(offset))
    }

    fn transformed_to_original(&self, offset: usize) -> usize {
        self.first
            .transformed_to_original(self.second.transformed_to_original(offset))
    }

    fn clone_box(&self) -> Box<dyn OffsetMapping> {
        Box::new(Self {
            first: self.first.clone_box(),
            second: self.second.clone_box(),
        })
    }
}

fn install_textfield_transforms(
    visual: Option<Rc<dyn VisualTransformation>>,
    input: Option<Rc<dyn InputTransformation>>,
    output: Option<Rc<dyn OutputTransformation>>,
    codepoint: Option<CodepointTransformation>,
) -> Option<Rc<dyn VisualTransformation>> {
    if visual.is_none() && input.is_none() && output.is_none() && codepoint.is_none() {
        return None;
    }
    let id = NEXT_TEXTFIELD_TRANSFORM_ID.fetch_add(1, Ordering::Relaxed);
    let marker = Rc::new(TextFieldTransformMarker(id));
    let pointer = Rc::as_ptr(&marker) as u64;
    let visual_marker: Rc<dyn VisualTransformation> = marker.clone();
    TEXTFIELD_TRANSFORMS.with(|all| {
        all.borrow_mut().insert(
            id,
            TextFieldTransformEntry {
                transforms: TextFieldTransforms {
                    visual,
                    input,
                    output,
                    codepoint: codepoint.map(Rc::new),
                },
                marker: Rc::downgrade(&marker),
            },
        );
    });
    TEXTFIELD_TRANSFORM_MARKERS.with(|markers| {
        markers.borrow_mut().insert(pointer, id);
    });
    Some(visual_marker)
}

/// Resolve a [`TextInputConfig`]'s visual/input/output transformations into
/// one installed marker, so the modifier-based text field gets the same
/// transformation pipeline as the BasicTextField path. The marker's id is
/// what editing applies the input transformation through.
pub fn prepare_text_input_transforms(config: &mut TextInputConfig) {
    let key = format!(
        "text-input-transforms:{}:{}:{}",
        config
            .visual_transformation
            .as_ref()
            .map(|value| Rc::as_ptr(value) as *const () as usize)
            .unwrap_or(0),
        config
            .input_transformation
            .as_ref()
            .map(|value| Rc::as_ptr(value) as *const () as usize)
            .unwrap_or(0),
        config
            .output_transformation
            .as_ref()
            .map(|value| Rc::as_ptr(value) as *const () as usize)
            .unwrap_or(0),
    );
    let installed = remember_with_key(key, || {
        install_textfield_transforms(
            config.visual_transformation.clone(),
            config.input_transformation.clone(),
            config.output_transformation.clone(),
            None,
        )
    });
    config.visual_transformation = installed.as_ref().clone();
}

pub(crate) fn textfield_transform_id(transformation: &Rc<dyn VisualTransformation>) -> Option<u64> {
    let pointer = Rc::as_ptr(transformation) as *const () as u64;
    TEXTFIELD_TRANSFORM_MARKERS.with(|markers| markers.borrow().get(&pointer).copied())
}

fn apply_textfield_input_transformation_id(id: Option<u64>, state: &mut TextFieldState) {
    let Some(id) = id else {
        return;
    };
    let input = TEXTFIELD_TRANSFORMS.with(|all| {
        all.borrow()
            .get(&id)
            .and_then(|entry| entry.transforms.input.clone())
    });
    let Some(input) = input else {
        return;
    };
    let before = state.text.clone();
    let composition = state.composition.clone();
    let mut buffer = TransformationBuffer::new(state.text.clone(), state.selection.clone());
    input.transform_input(&mut buffer);
    state.text = buffer.text;
    let selection = buffer.selection.clone();
    state.selection =
        byte_for_char(&state.text, selection.start)..byte_for_char(&state.text, selection.end);
    if let Some(composition) = composition {
        state.composition = Some(remap_text_range(&before, &state.text, composition));
    }
}

fn remap_text_range(before: &str, after: &str, range: Range<usize>) -> Range<usize> {
    if before == after {
        return range;
    }
    let mut prefix = before
        .as_bytes()
        .iter()
        .zip(after.as_bytes())
        .take_while(|(left, right)| left == right)
        .count();
    while prefix > 0 && (!before.is_char_boundary(prefix) || !after.is_char_boundary(prefix)) {
        prefix -= 1;
    }
    let max_suffix = (before.len() - prefix).min(after.len() - prefix);
    let mut suffix = before[before.len() - max_suffix..]
        .bytes()
        .rev()
        .zip(after[after.len() - max_suffix..].bytes().rev())
        .take_while(|(left, right)| left == right)
        .count();
    while suffix > 0
        && (!before.is_char_boundary(before.len() - suffix)
            || !after.is_char_boundary(after.len() - suffix))
    {
        suffix -= 1;
    }
    let new_end = after.len() - suffix;
    let old_start = prefix.min(range.start.min(before.len()));
    let old_range_end = range.end.min(before.len()).max(old_start);
    let map = |offset: usize| {
        let offset = offset.clamp(old_start, old_range_end);
        if offset == old_start {
            prefix
        } else if offset == old_range_end {
            new_end
        } else {
            let relative = offset - old_start;
            let changed_len = new_end.saturating_sub(prefix);
            prefix + relative.min(changed_len)
        }
    };
    let start = map(old_start);
    let end = map(old_range_end);
    clamp_range(after, start.min(end)..start.max(end))
}

pub fn apply_textfield_input_transformation(hit: &HitRegion, state: &mut TextFieldState) {
    apply_textfield_input_transformation_id(crate::hit_testing::textfield_transform_id(hit), state);
}

pub fn apply_ime_edit(
    hit: &HitRegion,
    state: &mut TextFieldState,
    text: String,
    selection: Range<usize>,
    composition: Option<Range<usize>>,
) -> bool {
    let before = std::mem::replace(&mut state.text, text);
    let before_selection =
        std::mem::replace(&mut state.selection, clamp_range(&state.text, selection));
    state.composition = composition
        .map(|range| clamp_range(&state.text, range))
        .filter(|range| range.start < range.end);
    state.drag_anchor = None;
    state.preferred_x_px = None;
    state.reset_caret_blink();
    if before != state.text {
        state.pending_controlled_value = None;
        apply_textfield_input_transformation(hit, state);
        if let Some(edit) = canonical_edit(&before, before_selection, state, Instant::now(), true) {
            state.record_edit(edit);
        }
    } else if state.composition.is_none() {
        state.finish_composition();
    }
    before != state.text
}

pub fn dispatch_textfield_keyboard_action(
    hit: &HitRegion,
    action: repose_core::ImeAction,
    default: &dyn Fn(),
) -> bool {
    crate::hit_testing::dispatch_keyboard_action(hit, action, default)
}

pub fn textfield_metrics(hit: &HitRegion) -> TextFieldMetrics {
    crate::hit_testing::textfield_metrics(hit)
}

pub fn insert_text_with_input_transformation(
    hit: &HitRegion,
    state: &mut TextFieldState,
    text: &str,
    atomic: bool,
) -> bool {
    perform_input_edit(
        crate::hit_testing::textfield_transform_id(hit),
        state,
        |state| {
            if atomic {
                state.insert_text_atomic(text);
            } else {
                state.insert_text(text);
            }
        },
    )
    .1
}

pub fn delete_backward_with_input_transformation(
    hit: &HitRegion,
    state: &mut TextFieldState,
) -> bool {
    perform_input_edit(
        crate::hit_testing::textfield_transform_id(hit),
        state,
        TextFieldState::delete_backward,
    )
    .1
}

pub fn delete_forward_with_input_transformation(
    hit: &HitRegion,
    state: &mut TextFieldState,
) -> bool {
    perform_input_edit(
        crate::hit_testing::textfield_transform_id(hit),
        state,
        TextFieldState::delete_forward,
    )
    .1
}

/// Delete surrounding text by byte count, as a soft keyboard reports it. Unlike
/// repeated [`TextFieldState::delete_backward`] this deletes a selection in one
/// step, matching the single `deleteContentBackward` the browser fires for one.
pub fn delete_surrounding_with_input_transformation(
    hit: &HitRegion,
    state: &mut TextFieldState,
    before_bytes: usize,
    after_bytes: usize,
) -> bool {
    perform_input_edit(
        crate::hit_testing::textfield_transform_id(hit),
        state,
        |state| {
            state.delete_surrounding(before_bytes, after_bytes);
        },
    )
    .1
}

pub fn cut_with_input_transformation(
    hit: &HitRegion,
    state: &mut TextFieldState,
) -> Option<String> {
    let selected = state.selected_text();
    if selected.is_empty() {
        return None;
    }
    let changed = perform_input_edit(
        crate::hit_testing::textfield_transform_id(hit),
        state,
        |state| state.insert_text_atomic(""),
    )
    .1;
    changed.then_some(selected)
}

pub fn commit_composition_with_input_transformation(
    hit: &HitRegion,
    state: &mut TextFieldState,
    text: String,
) {
    perform_input_edit(
        crate::hit_testing::textfield_transform_id(hit),
        state,
        |state| state.commit_composition(text),
    );
}

pub fn undo_with_input_transformation(_hit: &HitRegion, state: &mut TextFieldState) -> bool {
    state.undo()
}

pub fn redo_with_input_transformation(_hit: &HitRegion, state: &mut TextFieldState) -> bool {
    state.redo()
}

pub(crate) fn insert_text_with_input_transformation_config(
    config: &TextInputConfig,
    state: &mut TextFieldState,
    text: &str,
    atomic: bool,
) -> bool {
    let transform_id = config
        .visual_transformation
        .as_ref()
        .and_then(textfield_transform_id);
    perform_input_edit(transform_id, state, |state| {
        if atomic {
            state.insert_text_atomic(text);
        } else {
            state.insert_text(text);
        }
    })
    .1
}

pub(crate) fn cut_with_input_transformation_config(
    config: &TextInputConfig,
    state: &mut TextFieldState,
) -> Option<String> {
    let selected = state.selected_text();
    if selected.is_empty() {
        return None;
    }
    let transform_id = config
        .visual_transformation
        .as_ref()
        .and_then(textfield_transform_id);
    perform_input_edit(transform_id, state, |state| state.insert_text_atomic(""))
        .1
        .then_some(selected)
}

pub(crate) fn undo_with_input_transformation_config(
    _config: &TextInputConfig,
    state: &mut TextFieldState,
) -> bool {
    state.undo()
}

pub(crate) fn redo_with_input_transformation_config(
    _config: &TextInputConfig,
    state: &mut TextFieldState,
) -> bool {
    state.redo()
}

fn perform_input_edit<T>(
    transform_id: Option<u64>,
    state: &mut TextFieldState,
    edit: impl FnOnce(&mut TextFieldState) -> T,
) -> (T, bool) {
    let before = state.text.clone();
    let before_selection = state.selection.clone();
    let previous = state.staging_undo.take();
    let redo = std::mem::take(&mut state.redo_stack);
    let output = edit(state);
    let Some(latest) = state.staging_undo.take() else {
        state.staging_undo = previous;
        state.redo_stack = redo;
        return (output, false);
    };
    apply_textfield_input_transformation_id(transform_id, state);
    let canonical = canonical_edit(
        &before,
        before_selection,
        state,
        latest.time,
        latest.can_merge,
    );
    state.staging_undo = previous;
    let Some(canonical) = canonical else {
        state.redo_stack = redo;
        return (output, false);
    };
    state.record_edit(canonical);
    (output, true)
}

fn canonical_edit(
    before: &str,
    before_selection: Range<usize>,
    state: &TextFieldState,
    time: Instant,
    can_merge: bool,
) -> Option<TextUndoOp> {
    canonical_edit_between(
        before,
        before_selection,
        &state.text,
        state.selection.clone(),
        time,
        can_merge,
    )
}

fn canonical_edit_between(
    before: &str,
    before_selection: Range<usize>,
    after: &str,
    after_selection: Range<usize>,
    time: Instant,
    can_merge: bool,
) -> Option<TextUndoOp> {
    if before == after {
        return None;
    }
    let mut prefix = before
        .as_bytes()
        .iter()
        .zip(after.as_bytes())
        .take_while(|(left, right)| left == right)
        .count();
    while prefix > 0 && (!before.is_char_boundary(prefix) || !after.is_char_boundary(prefix)) {
        prefix -= 1;
    }
    let max_suffix = (before.len() - prefix).min(after.len() - prefix);
    let mut suffix = before[before.len() - max_suffix..]
        .bytes()
        .rev()
        .zip(after[after.len() - max_suffix..].bytes().rev())
        .take_while(|(left, right)| left == right)
        .count();
    while suffix > 0
        && (!before.is_char_boundary(before.len() - suffix)
            || !after.is_char_boundary(after.len() - suffix))
    {
        suffix -= 1;
    }
    let pre_end = before.len() - suffix;
    let post_end = after.len() - suffix;
    Some(TextUndoOp {
        index: prefix,
        pre_text: before[prefix..pre_end].to_string(),
        post_text: after[prefix..post_end].to_string(),
        pre_selection: before_selection,
        post_selection: after_selection,
        time,
        can_merge,
    })
}

/// Measure caret positions for a single-line textfield using shaping.
/// `font_px` must match the px size used for rendering the text.
/// `font_family` optionally overrides the default font (e.g. for icons).
pub fn measure_text(text: &str, font_px: f32, config: TextMeasureConfig) -> TextMetrics {
    let m = repose_text::metrics_for_textfield(
        text,
        font_px,
        config.font_family,
        config.font_weight,
        config.font_style,
        config.letter_spacing,
        config.font_variation_settings.as_deref(),
    );
    TextMetrics {
        positions: m.positions,
        byte_offsets: m.byte_offsets,
    }
}

pub fn byte_to_char_index(m: &TextMetrics, byte: usize) -> usize {
    match m.byte_offsets.binary_search(&byte) {
        Ok(i) | Err(i) => i,
    }
}

/// Given an x position (px), return the nearest grapheme boundary byte index.
pub fn index_for_x_bytes(
    text: &str,
    font_px: f32,
    x_px: f32,
    font_weight: u16,
    font_style: u8,
) -> usize {
    let m = measure_text(
        text,
        font_px,
        TextMeasureConfig {
            font_weight,
            font_style,
            ..Default::default()
        },
    );

    if m.positions.is_empty() {
        return 0;
    }
    let mut best_i = 0usize;
    let mut best_d = f32::INFINITY;
    for (index, position) in m.positions.iter().enumerate() {
        let distance = (position - x_px).abs();
        if distance < best_d {
            best_d = distance;
            best_i = index;
        }
    }
    m.byte_offsets[best_i]
}

/// find prev/next grapheme boundaries around a byte index
pub(crate) fn prev_grapheme_boundary(text: &str, byte: usize) -> usize {
    let mut last = 0usize;
    for (i, _) in text.grapheme_indices(true) {
        if i >= byte {
            break;
        }
        last = i;
    }
    last
}

pub(crate) fn next_grapheme_boundary(text: &str, byte: usize) -> usize {
    for (i, _) in text.grapheme_indices(true) {
        if i > byte {
            return i;
        }
    }
    text.len()
}

pub(crate) fn paragraph_range(text: &str, byte: usize) -> (usize, usize) {
    let byte = byte.min(text.len());
    let bytes = text.as_bytes();
    let start = bytes[..byte]
        .iter()
        .rposition(|&b| b == b'\n')
        .map_or(0, |i| i + 1);
    let end = bytes[byte..]
        .iter()
        .position(|&b| b == b'\n')
        .map_or(text.len(), |i| byte + i);
    (start, end)
}

/// Find the word boundaries around the given byte index.
/// Selects alphanumeric+underscore runs. Falls back to the grapheme cluster.
pub(crate) fn word_range(text: &str, byte: usize) -> (usize, usize) {
    let byte = clamp_to_char_boundary(text, byte.min(text.len()));

    let mut start = byte;
    while start > 0 {
        let p = prev_grapheme_boundary(text, start);
        if is_word_grapheme(&text[p..start]) {
            start = p;
        } else {
            break;
        }
    }
    let mut end = byte;
    while end < text.len() {
        let n = next_grapheme_boundary(text, end);
        if is_word_grapheme(&text[end..n]) {
            end = n;
        } else {
            break;
        }
    }
    if start == end {
        let s = if byte == 0 {
            0
        } else {
            prev_grapheme_boundary(text, byte)
        };
        let e = next_grapheme_boundary(text, byte);
        (s, e.max(s))
    } else {
        (start, end)
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_word_grapheme(grapheme: &str) -> bool {
    grapheme.chars().any(is_word_char)
}

fn step_over(pos: &mut usize, text: &str, want_word: bool) {
    *pos = clamp_to_char_boundary(text, (*pos).min(text.len()));
    while *pos < text.len() {
        let next = next_grapheme_boundary(text, *pos);
        if is_word_grapheme(&text[*pos..next]) != want_word {
            return;
        }
        *pos = next;
    }
}

fn step_back(pos: &mut usize, text: &str, want_word: bool) {
    while *pos > 0 {
        let prev = prev_grapheme_boundary(text, *pos);
        if is_word_grapheme(&text[prev..*pos]) != want_word {
            return;
        }
        *pos = prev;
    }
}

/// Where the caret lands for Ctrl+ArrowLeft: the start of the word it is in, or
/// the start of the word before the one it just finished.
pub fn prev_word_boundary(text: &str, byte: usize) -> usize {
    let origin = clamp_to_char_boundary(text, byte.min(text.len()));
    let mut pos = origin;
    step_back(&mut pos, text, true);
    if pos == origin {
        step_back(&mut pos, text, false);
        step_back(&mut pos, text, true);
    }
    pos
}

/// Where the caret lands for Ctrl+ArrowRight: the end of the word it is in, or
/// the end of the word after the one it just finished.
pub fn next_word_boundary(text: &str, byte: usize) -> usize {
    let origin = clamp_to_char_boundary(text, byte.min(text.len()));
    let mut pos = origin;
    step_over(&mut pos, text, true);
    if pos == origin {
        step_over(&mut pos, text, false);
        step_over(&mut pos, text, true);
    }
    pos
}

pub struct TextFieldState {
    pub text: String,
    pub selection: Range<usize>,
    pub composition: Option<Range<usize>>, // IME composition range (byte offsets)
    pub scroll_offset: f32,                // px (x) - current animated display value
    pub scroll_offset_y: f32,              // px (y) for multiline - current animated display value
    pub drag_anchor: Option<usize>,        // byte index where drag began
    /// Set for password fields: selections never reach the system clipboard.
    pub secure: bool,

    // Double/triple-tap tracking
    pub(crate) last_tap_time: Option<Instant>,
    pub(crate) last_tap_pos: Option<(f32, f32)>,
    pub tap_count: u8,

    pub blink_start: Instant,        // caret blink timer
    pub inner_width: f32,            // px
    pub inner_height: f32,           // px
    pub preferred_x_px: Option<f32>, // for Up/Down caret movement in multiline
    /// When a visual transformation is active, this maps offsets in the
    /// display text back to offsets in the original text.
    pub offset_map: Option<Box<dyn OffsetMapping>>,
    /// The active visual transformation, set during layout.
    pub visual_transformation: Option<Rc<dyn VisualTransformation>>,
    /// Target horizontal scroll offset (where we're animating toward).
    pub(crate) scroll_target: f32,
    /// Target vertical scroll offset.
    pub(crate) scroll_target_y: f32,
    /// Spring velocity for horizontal scroll animation.
    scroll_vel: f32,
    /// Spring velocity for vertical scroll animation.
    scroll_vel_y: f32,
    /// Last time tick_scroll_animation was called (for dt computation).
    last_scroll_tick: Option<Instant>,

    // Undo/Redo
    /// Stack of undo operations (most recent at end).
    undo_stack: Vec<TextUndoOp>,
    /// Stack of redo operations (most recent at end).
    redo_stack: Vec<TextUndoOp>,
    /// Staging area for the latest operation that may still merge.
    staging_undo: Option<TextUndoOp>,
    /// A host value that arrived during IME composition, applied when it ends.
    pending_controlled_value: Option<String>,
}

impl std::fmt::Debug for TextFieldState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextFieldState")
            .field("text", &self.text)
            .field("selection", &self.selection)
            .field("composition", &self.composition)
            .field("scroll_offset", &self.scroll_offset)
            .field("scroll_offset_y", &self.scroll_offset_y)
            .field("drag_anchor", &self.drag_anchor)
            .field("blink_start", &self.blink_start)
            .field("inner_width", &self.inner_width)
            .field("inner_height", &self.inner_height)
            .field("preferred_x_px", &self.preferred_x_px)
            .field(
                "offset_map",
                &self.offset_map.as_ref().map(|_| "<offset_mapping>"),
            )
            .field(
                "visual_transformation",
                &self.visual_transformation.as_ref().map(|_| "<vt>"),
            )
            .field("scroll_target", &self.scroll_target)
            .field("scroll_target_y", &self.scroll_target_y)
            .field("can_undo", &self.can_undo())
            .field("can_redo", &self.can_redo())
            .field("undo_count", &self.undo_stack.len())
            .field("redo_count", &self.redo_stack.len())
            .finish()
    }
}

impl Default for TextFieldState {
    fn default() -> Self {
        Self::new()
    }
}

impl Clone for TextFieldState {
    fn clone(&self) -> Self {
        Self {
            text: self.text.clone(),
            selection: self.selection.clone(),
            composition: self.composition.clone(),
            scroll_offset: self.scroll_offset,
            scroll_offset_y: self.scroll_offset_y,
            drag_anchor: self.drag_anchor,
            secure: self.secure,
            last_tap_time: self.last_tap_time,
            last_tap_pos: self.last_tap_pos,
            tap_count: self.tap_count,
            blink_start: self.blink_start,
            inner_width: self.inner_width,
            inner_height: self.inner_height,
            preferred_x_px: self.preferred_x_px,
            offset_map: self.offset_map.as_ref().map(|m| m.clone_box()),
            visual_transformation: self.visual_transformation.clone(),
            scroll_target: self.scroll_target,
            scroll_target_y: self.scroll_target_y,
            scroll_vel: self.scroll_vel,
            scroll_vel_y: self.scroll_vel_y,
            last_scroll_tick: self.last_scroll_tick,
            undo_stack: self.undo_stack.clone(),
            redo_stack: self.redo_stack.clone(),
            staging_undo: self.staging_undo.clone(),
            pending_controlled_value: self.pending_controlled_value.clone(),
        }
    }
}

impl TextFieldState {
    pub fn new() -> Self {
        Self {
            text: String::new(),
            selection: 0..0,
            composition: None,
            scroll_offset: 0.0,
            scroll_offset_y: 0.0,
            drag_anchor: None,
            secure: false,
            last_tap_time: None,
            last_tap_pos: None,
            tap_count: 0,
            blink_start: Instant::now(),
            inner_width: 0.0,
            inner_height: 0.0,
            preferred_x_px: None,
            offset_map: None,
            visual_transformation: None,
            scroll_target: 0.0,
            scroll_target_y: 0.0,
            scroll_vel: 0.0,
            scroll_vel_y: 0.0,
            last_scroll_tick: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            staging_undo: None,
            pending_controlled_value: None,
        }
    }

    // Undo/Redo

    /// Whether there is an action to undo.
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty() || self.staging_undo.is_some()
    }

    /// Whether there is an action to redo.
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Revert the latest edit. Returns true if an undo was performed.
    pub fn undo(&mut self) -> bool {
        self.flush_undo();
        if let Some(op) = self.undo_stack.pop() {
            let idx = clamp_to_char_boundary(&self.text, op.index.min(self.text.len()));
            let end = clamp_to_char_boundary(
                &self.text,
                (op.index + op.post_text.len()).min(self.text.len()),
            );
            let end = end.max(idx);
            self.text.replace_range(idx..end, &op.pre_text);
            let len = self.text.len();
            let start = clamp_to_char_boundary(&self.text, op.pre_selection.start.min(len));
            let end = clamp_to_char_boundary(&self.text, op.pre_selection.end.min(len));
            self.selection = start..end;
            self.redo_stack.push(op);
            self.preferred_x_px = None;
            self.reset_caret_blink();
            true
        } else {
            false
        }
    }

    /// Re-apply a previously undone edit. Returns true if a redo was performed.
    pub fn redo(&mut self) -> bool {
        if let Some(op) = self.redo_stack.pop() {
            let idx = clamp_to_char_boundary(&self.text, op.index.min(self.text.len()));
            let end = clamp_to_char_boundary(
                &self.text,
                (op.index + op.pre_text.len()).min(self.text.len()),
            );
            let end = end.max(idx);
            self.text.replace_range(idx..end, &op.post_text);
            let len = self.text.len();
            let start = clamp_to_char_boundary(&self.text, op.post_selection.start.min(len));
            let end = clamp_to_char_boundary(&self.text, op.post_selection.end.min(len));
            self.selection = start..end;
            self.undo_stack.push(op);
            self.preferred_x_px = None;
            self.reset_caret_blink();
            true
        } else {
            false
        }
    }

    /// Clear all undo/redo history.
    pub fn clear_undo_history(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.staging_undo = None;
    }

    /// Push a [TextUndoOp] to the staging area, possibly merging with the
    /// previous staging operation. Flushes staging to the undo stack when
    /// merge is not possible.
    fn record_edit(&mut self, op: TextUndoOp) {
        self.redo_stack.clear();
        if let Some(staging) = self.staging_undo.take() {
            if let Some(merged) = staging.try_merge(&op) {
                self.staging_undo = Some(merged);
                return;
            }
            // Can't merge: flush staging to undo stack
            self.undo_stack.push(staging);
            // Enforce capacity: drop oldest entries
            while self.undo_stack.len() + 1 > TEXT_UNDO_CAPACITY {
                self.undo_stack.remove(0);
            }
        }
        self.staging_undo = Some(op);
    }

    /// Flush the staging operation into the undo stack.
    fn flush_undo(&mut self) {
        if let Some(op) = self.staging_undo.take() {
            self.undo_stack.push(op);
            self.redo_stack.clear();
            while self.undo_stack.len() > TEXT_UNDO_CAPACITY {
                self.undo_stack.remove(0);
            }
        }
    }

    fn insert_text_impl(&mut self, text: &str, can_merge: bool) {
        let a = self.selection.start.min(self.text.len());
        let b = self.selection.end.min(self.text.len());
        let start = clamp_to_char_boundary(&self.text, a.min(b));
        let end = clamp_to_char_boundary(&self.text, a.max(b));
        let pre_text = self.text[start..end].to_string();
        let pre_selection = self.selection.clone();

        self.text.replace_range(start..end, text);
        let new_pos = start + text.len();
        self.selection = new_pos..new_pos;
        self.preferred_x_px = None;
        self.reset_caret_blink();

        if !pre_text.is_empty() || !text.is_empty() {
            self.record_edit(TextUndoOp {
                index: start,
                pre_text,
                post_text: text.to_string(),
                pre_selection,
                post_selection: self.selection.clone(),
                time: Instant::now(),
                can_merge,
            });
        }
    }

    pub fn insert_text(&mut self, text: &str) {
        self.insert_text_impl(text, true);
    }

    /// Like `insert_text` but marks the operation as unmergeable (for cut/paste).
    pub fn insert_text_atomic(&mut self, text: &str) {
        self.insert_text_impl(text, false);
    }

    pub fn delete_backward(&mut self) {
        if self.selection.start == self.selection.end {
            let pos = self.selection.start.min(self.text.len());
            if pos > 0 {
                let prev = prev_grapheme_boundary(&self.text, pos);
                let pre_text = self.text[prev..pos].to_string();
                let pre_selection = self.selection.clone();
                self.text.replace_range(prev..pos, "");
                self.selection = prev..prev;
                self.preferred_x_px = None;
                self.reset_caret_blink();
                self.record_edit(TextUndoOp {
                    index: prev,
                    pre_text,
                    post_text: String::new(),
                    pre_selection,
                    post_selection: self.selection.clone(),
                    time: Instant::now(),
                    can_merge: true,
                });
            }
        } else {
            self.insert_text_impl("", true);
        }
        self.preferred_x_px = None;
        self.reset_caret_blink();
    }

    pub fn delete_forward(&mut self) {
        if self.selection.start == self.selection.end {
            let pos = self.selection.start.min(self.text.len());
            if pos < self.text.len() {
                let next = next_grapheme_boundary(&self.text, pos);
                let pre_text = self.text[pos..next].to_string();
                let pre_selection = self.selection.clone();
                self.text.replace_range(pos..next, "");
                self.preferred_x_px = None;
                self.reset_caret_blink();
                self.record_edit(TextUndoOp {
                    index: pos,
                    pre_text,
                    post_text: String::new(),
                    pre_selection,
                    post_selection: self.selection.clone(),
                    time: Instant::now(),
                    can_merge: true,
                });
            }
        } else {
            self.insert_text_impl("", true);
        }
        self.preferred_x_px = None;
        self.reset_caret_blink();
    }

    /// Move the caret `delta` graphemes, or by word when `by_word` is set, which
    /// is what the platform's Ctrl+Arrow does (Cmd+Arrow on macOS). With
    /// `extend_selection` the caret moves and the anchor stays, so
    /// Ctrl+Shift+Arrow selects a word at a time.
    pub fn move_cursor(&mut self, delta: isize, extend_selection: bool, by_word: bool) {
        if !extend_selection && self.selection.start != self.selection.end {
            let lo = self.selection.start.min(self.selection.end);
            let hi = self.selection.start.max(self.selection.end);
            let pos = if delta < 0 { lo } else { hi };
            self.selection = pos..pos;
            self.preferred_x_px = None;
            self.reset_caret_blink();
            return;
        }
        let origin = self.selection.end.min(self.text.len());
        let pos = if !by_word {
            let mut pos = origin;
            if delta < 0 {
                for _ in 0..delta.unsigned_abs() {
                    pos = prev_grapheme_boundary(&self.text, pos);
                }
            } else if delta > 0 {
                for _ in 0..(delta as usize) {
                    pos = next_grapheme_boundary(&self.text, pos);
                }
            }
            pos
        } else if delta < 0 {
            prev_word_boundary(&self.text, origin)
        } else if delta > 0 {
            next_word_boundary(&self.text, origin)
        } else {
            origin
        };
        if extend_selection {
            self.selection.end = pos;
        } else {
            self.selection = pos..pos;
        }
        self.preferred_x_px = None;
        self.reset_caret_blink();
    }

    pub fn selected_text(&self) -> String {
        let a = self.selection.start.min(self.text.len());
        let b = self.selection.end.min(self.text.len());
        let (lo, hi) = (a.min(b), a.max(b));
        if lo == hi {
            String::new()
        } else {
            let lo = clamp_to_char_boundary(&self.text, lo);
            let hi = clamp_to_char_boundary(&self.text, hi);
            self.text[lo..hi].to_string()
        }
    }

    /// Normalized (ordered, clamped) selection range.
    pub fn selection_range(&self) -> std::ops::Range<usize> {
        let a = self.selection.start.min(self.text.len());
        let b = self.selection.end.min(self.text.len());
        let (mut lo, mut hi) = (a.min(b), a.max(b));
        lo = clamp_to_char_boundary(&self.text, lo);
        hi = clamp_to_char_boundary(&self.text, hi);
        lo..hi
    }

    pub fn set_composition(&mut self, text: String, cursor: Option<(usize, usize)>) {
        if text.is_empty() {
            if let Some(range) = self.composition.take() {
                let s = clamp_to_char_boundary(&self.text, range.start.min(self.text.len()));
                let e = clamp_to_char_boundary(&self.text, range.end.min(self.text.len()));
                if s <= e {
                    self.text.replace_range(s..e, "");
                    self.selection = s..s;
                }
            }
            self.preferred_x_px = None;
            self.reset_caret_blink();
            return;
        }

        let anchor_start;
        if let Some(r) = self.composition.take() {
            let mut s = clamp_to_char_boundary(&self.text, r.start.min(self.text.len()));
            let mut e = clamp_to_char_boundary(&self.text, r.end.min(self.text.len()));
            if e < s {
                std::mem::swap(&mut s, &mut e);
            }
            self.text.replace_range(s..e, &text);
            anchor_start = s;
        } else {
            let start =
                clamp_to_char_boundary(&self.text, self.selection.start.min(self.text.len()));
            let end = clamp_to_char_boundary(&self.text, self.selection.end.min(self.text.len()));
            let (s, e) = if start <= end {
                (start, end)
            } else {
                (end, start)
            };
            self.text.replace_range(s..e, &text);
            anchor_start = s;
        }

        self.composition = Some(anchor_start..(anchor_start + text.len()));

        if let Some((c0, c1)) = cursor {
            let b0 = clamp_cursor_in_str(&text, c0);
            let b1 = clamp_cursor_in_str(&text, c1);
            self.selection = (anchor_start + b0)..(anchor_start + b1);
        } else {
            let end = anchor_start + text.len();
            self.selection = end..end;
        }

        self.preferred_x_px = None;
        self.reset_caret_blink();
    }

    pub fn commit_composition(&mut self, text: String) {
        let pre_selection = self.selection.clone();
        if let Some(r) = self.composition.take() {
            let s = clamp_to_char_boundary(&self.text, r.start.min(self.text.len()));
            let e = clamp_to_char_boundary(&self.text, r.end.min(self.text.len()));
            let pre_text = self.text[s..e].to_string();
            self.text.replace_range(s..e, &text);
            let new_pos = s + text.len();
            self.selection = new_pos..new_pos;
            self.preferred_x_px = None;
            self.reset_caret_blink();
            if !pre_text.is_empty() || !text.is_empty() {
                if pre_text != text {
                    self.record_edit(TextUndoOp {
                        index: s,
                        pre_text,
                        post_text: text,
                        pre_selection,
                        post_selection: self.selection.clone(),
                        time: Instant::now(),
                        can_merge: true,
                    });
                }
            }
        } else {
            let start =
                clamp_to_char_boundary(&self.text, self.selection.start.min(self.text.len()));
            let end = clamp_to_char_boundary(&self.text, self.selection.end.min(self.text.len()));
            let (s, e) = if start <= end {
                (start, end)
            } else {
                (end, start)
            };
            let pre_text = self.text[s..e].to_string();
            self.text.replace_range(s..e, &text);
            let new_pos = s + text.len();
            self.selection = new_pos..new_pos;
            self.preferred_x_px = None;
            self.reset_caret_blink();
            if pre_text != text {
                self.record_edit(TextUndoOp {
                    index: s,
                    pre_text,
                    post_text: text,
                    pre_selection,
                    post_selection: self.selection.clone(),
                    time: Instant::now(),
                    can_merge: true,
                });
            }
        }
    }

    pub fn finish_composition(&mut self) {
        self.composition = None;
        self.preferred_x_px = None;
        self.reset_caret_blink();
        if let Some(value) = self.pending_controlled_value.take() {
            self.apply_controlled_value(&value);
        }
    }

    pub fn cancel_composition(&mut self) {
        if let Some(r) = self.composition.take() {
            let s = clamp_to_char_boundary(&self.text, r.start.min(self.text.len()));
            let e = clamp_to_char_boundary(&self.text, r.end.min(self.text.len()));
            if s <= e {
                self.text.replace_range(s..e, "");
                self.selection = s..s;
            }
        }
        self.preferred_x_px = None;
        self.reset_caret_blink();
        if let Some(value) = self.pending_controlled_value.take() {
            self.apply_controlled_value(&value);
        }
    }
}

fn clamp_cursor_in_str(s: &str, i: usize) -> usize {
    let mut j = i.min(s.len());
    while j > 0 && !s.is_char_boundary(j) {
        j -= 1;
    }
    j
}

fn is_grapheme_boundary(text: &str, byte: usize) -> bool {
    if byte == 0 || byte == text.len() {
        return true;
    }
    if !text.is_char_boundary(byte) {
        return false;
    }
    for (i, _) in text.grapheme_indices(true) {
        if i == byte {
            return true;
        }
        if i > byte {
            return false;
        }
    }
    false
}

/// Smallest grapheme boundary at or after `pos` (inward for a delete start).
fn snap_inward_start(text: &str, pos: usize) -> usize {
    let pos = pos.min(text.len());
    if is_grapheme_boundary(text, pos) {
        return pos;
    }
    next_grapheme_boundary(text, pos)
}

/// Largest grapheme boundary at or before `pos` (inward for a delete end).
fn snap_inward_end(text: &str, pos: usize) -> usize {
    let pos = pos.min(text.len());
    if is_grapheme_boundary(text, pos) {
        return pos;
    }
    let mut b = pos;
    while b > 0 && !text.is_char_boundary(b) {
        b -= 1;
    }
    if is_grapheme_boundary(text, b) {
        return b;
    }
    prev_grapheme_boundary(text, pos)
}

impl TextFieldState {
    /// Delete `before_bytes` before the caret and `after_bytes` after it, as a
    /// soft keyboard reports a surrounding-text deletion. A non-empty selection
    /// is deleted instead, as one edit however long it is.
    pub fn delete_surrounding(&mut self, before_bytes: usize, after_bytes: usize) {
        let range = if self.selection.start != self.selection.end {
            self.selection_range()
        } else {
            let caret = clamp_to_char_boundary(&self.text, self.selection.end.min(self.text.len()));
            let start =
                snap_inward_start(&self.text, caret.saturating_sub(before_bytes)).min(caret);
            let end =
                snap_inward_end(&self.text, (caret + after_bytes).min(self.text.len())).max(caret);
            if start >= end {
                self.preferred_x_px = None;
                self.reset_caret_blink();
                return;
            }
            start..end
        };

        let pre_text = self.text[range.clone()].to_string();
        let pre_selection = self.selection.clone();
        self.text.replace_range(range.clone(), "");
        self.selection = range.start..range.start;
        self.preferred_x_px = None;
        self.reset_caret_blink();
        self.record_edit(TextUndoOp {
            index: range.start,
            pre_text,
            post_text: String::new(),
            pre_selection,
            post_selection: self.selection.clone(),
            time: Instant::now(),
            can_merge: true,
        });
    }

    pub fn begin_drag(&mut self, idx_byte: usize, extend: bool) {
        let idx = idx_byte.min(self.text.len());
        if extend {
            let anchor = self.selection.start;
            self.selection = anchor.min(idx)..anchor.max(idx);
            self.drag_anchor = Some(anchor);
        } else {
            self.selection = idx..idx;
            self.drag_anchor = Some(idx);
        }
        self.preferred_x_px = None;
        self.reset_caret_blink();
    }

    pub fn drag_to(&mut self, idx_byte: usize) {
        if let Some(anchor) = self.drag_anchor {
            let i = idx_byte.min(self.text.len());
            self.selection = anchor.min(i)..anchor.max(i);
        }
        self.preferred_x_px = None;
        self.reset_caret_blink();
        let (start, end) = (
            self.selection.start.min(self.selection.end),
            self.selection.start.max(self.selection.end),
        );
        if !self.secure && start < end {
            repose_core::clipboard::set_primary_selection(&self.text[start..end]);
        }
    }
    pub fn end_drag(&mut self) {
        self.drag_anchor = None;
        let (start, end) = (
            self.selection.start.min(self.selection.end),
            self.selection.start.max(self.selection.end),
        );
        if !self.secure && start < end {
            repose_core::clipboard::set_primary_selection(&self.text[start..end]);
        }
    }

    pub fn handle_pointer_down(
        &mut self,
        idx_byte: usize,
        pos_px: (f32, f32),
        shift: bool,
        tap_slop_px: f32,
    ) {
        const DOUBLE_TAP_MS: u64 = 300;
        let tap_slop_px = tap_slop_px.max(0.0);

        let now = Instant::now();
        let mut count = self.tap_count;
        if let (Some(t), Some(p)) = (self.last_tap_time, self.last_tap_pos) {
            let dt = now.saturating_duration_since(t);
            let dist = ((pos_px.0 - p.0).powi(2) + (pos_px.1 - p.1).powi(2)).sqrt();
            if dt < Duration::from_millis(DOUBLE_TAP_MS) && dist < tap_slop_px {
                count = count.saturating_add(1);
            } else {
                count = 1;
            }
        } else {
            count = 1;
        }
        self.tap_count = count;
        self.last_tap_time = Some(now);
        self.last_tap_pos = Some(pos_px);

        let idx = idx_byte.min(self.text.len());

        if count > 3 {
            count = (count - 1) % 3 + 1;
            self.tap_count = count;
        }
        if count >= 3 {
            let (s, e) = if self.text.as_bytes().contains(&b'\n') {
                paragraph_range(&self.text, idx)
            } else {
                (0, self.text.len())
            };
            self.selection = s..e;
            self.drag_anchor = None;
            self.preferred_x_px = None;
            self.reset_caret_blink();
            if !self.secure && e > s {
                repose_core::clipboard::set_primary_selection(&self.text[s..e]);
            }
            return;
        }

        if count == 2 {
            // Double-tap: select word
            let (s, e) = word_range(&self.text, idx);
            self.selection = s..e;
            self.drag_anchor = Some(s);
            self.preferred_x_px = None;
            self.reset_caret_blink();
            if !self.secure && e > s {
                repose_core::clipboard::set_primary_selection(&self.text[s..e]);
            }
            return;
        }

        // Single tap
        self.begin_drag(idx, shift);
    }

    /// Select the word at the given byte index.
    pub fn select_word_at(&mut self, byte: usize) {
        let (s, e) = word_range(&self.text, byte);
        self.selection = s..e;
        self.drag_anchor = Some(s);
        self.preferred_x_px = None;
        self.reset_caret_blink();
    }

    /// Select all text.
    pub fn select_all(&mut self) {
        self.selection = 0..self.text.len();
        self.drag_anchor = None;
        self.preferred_x_px = None;
        self.reset_caret_blink();
    }

    pub fn caret_index(&self) -> usize {
        self.selection.end
    }

    /// Keep caret visible inside inner content width (px).
    /// `inset_px` is a small padding (px) to avoid hugging edges.
    /// Sets the scroll target for smooth animated scrolling.
    pub fn ensure_caret_visible(&mut self, caret_x_px: f32, inner_width_px: f32, inset_px: f32) {
        self.ensure_caret_visible_xy(caret_x_px, 0.0, inner_width_px, 1.0, inset_px);
    }

    /// Keep caret visible inside an inner rect (for multiline).
    /// Sets the scroll target for smooth animated scrolling.
    pub fn ensure_caret_visible_xy(
        &mut self,
        caret_x_px: f32,
        caret_y_px: f32,
        inner_w_px: f32,
        inner_h_px: f32,
        inset_px: f32,
    ) {
        let inset_px = inset_px.max(0.0);

        // Compute target X scroll based on current display offset. The offset
        // is applied at once, like Compose's `TextFieldScroll` (`-offset`),
        // instead of easing while the caret sits outside the field.
        let left_px = self.scroll_offset + inset_px;
        let right_px = self.scroll_offset + inner_w_px - inset_px;
        if caret_x_px < left_px {
            self.scroll_target = (caret_x_px - inset_px).max(0.0);
            self.scroll_offset = self.scroll_target;
        } else if caret_x_px > right_px {
            self.scroll_target = (caret_x_px - inner_w_px + inset_px).max(0.0);
            self.scroll_offset = self.scroll_target;
        }

        // Compute target Y scroll based on current display offset
        let top_px = self.scroll_offset_y + inset_px;
        let bot_px = self.scroll_offset_y + inner_h_px - inset_px;
        if caret_y_px < top_px {
            self.scroll_target_y = (caret_y_px - inset_px).max(0.0);
            self.scroll_offset_y = self.scroll_target_y;
        } else if caret_y_px > bot_px {
            self.scroll_target_y = (caret_y_px - inner_h_px + inset_px).max(0.0);
            self.scroll_offset_y = self.scroll_target_y;
        }
    }

    pub fn ensure_caret_rect_visible_xy(
        &mut self,
        caret_x_px: f32,
        caret_y_px: f32,
        caret_h_px: f32,
        inner_w_px: f32,
        inner_h_px: f32,
        inset_px: f32,
    ) {
        self.ensure_caret_visible_xy(caret_x_px, caret_y_px, inner_w_px, inner_h_px, inset_px);
        let inset_px = inset_px.max(0.0);
        let bot_px = self.scroll_offset_y + inner_h_px - inset_px;
        if caret_y_px + caret_h_px > bot_px {
            self.scroll_target_y = (caret_y_px + caret_h_px - inner_h_px + inset_px).max(0.0);
        }
    }

    /// Bound both scroll axes to the content extent, mirroring Compose's
    /// `TextFieldScrollerPosition.update`, which coerces the live offset into
    /// `0..maximum` where `maximum = textFieldSize - containerSize`. Without
    /// this the field scrolls past the last glyph and shows blank gutter.
    pub fn clamp_scroll(&mut self, content_w_px: f32, content_h_px: f32) {
        for (target, offset, maximum) in [
            (
                &mut self.scroll_target,
                &mut self.scroll_offset,
                (content_w_px - self.inner_width).max(0.0),
            ),
            (
                &mut self.scroll_target_y,
                &mut self.scroll_offset_y,
                (content_h_px - self.inner_height).max(0.0),
            ),
        ] {
            if target.is_nan() {
                *target = 0.0;
            }
            if offset.is_nan() {
                *offset = 0.0;
            }
            *target = target.clamp(0.0, maximum);
            *offset = offset.clamp(0.0, maximum);
        }
    }

    pub fn reset_caret_blink(&mut self) {
        self.blink_start = Instant::now();
    }
    pub fn caret_visible(&self) -> bool {
        const PERIOD: Duration = Duration::from_millis(500);
        ((Instant::now() - self.blink_start).as_millis() / PERIOD.as_millis()).is_multiple_of(2)
    }

    /// If the selection is collapsed (caret is visible), return the [`Instant`]
    /// of the next 500 ms blink boundary.
    pub fn next_blink_deadline(&self) -> Option<Instant> {
        if self.selection.start != self.selection.end {
            return None;
        }
        const PERIOD_MS: u128 = 500;
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(self.blink_start).as_millis();
        let next_tick = (elapsed / PERIOD_MS) + 1;
        Some(self.blink_start + Duration::from_millis((next_tick * PERIOD_MS) as u64))
    }

    /// Seed state from a controlled value (first paint / first focus).
    pub fn with_text(text: impl Into<String>) -> Self {
        let mut s = Self::new();
        s.text = text.into();
        s.selection = 0..0;
        s
    }

    /// Place caret at end of current text (keyboard focus / explicit API).
    pub fn place_cursor_at_end(&mut self) {
        let len = self.text.len();
        self.selection = len..len;
        self.drag_anchor = None;
        self.preferred_x_px = None;
        self.reset_caret_blink();
    }

    /// Apply host-controlled value without clobbering IME composition or a
    /// user-placed caret more than necessary.
    /// Call *before* paint and *before* pointer→index mapping.
    /// Apply a controlled text value and, when the text actually changed,
    /// the caller's selection too (so a stale selection never pins the caret).
    pub fn apply_controlled_value_and_selection(
        &mut self,
        value: &str,
        selection: Option<std::ops::Range<usize>>,
    ) {
        let changed = self.text.as_str() != value;
        self.apply_controlled_value(value);
        if !changed {
            return;
        }
        let Some(selection) = selection else {
            return;
        };
        let len = self.text.len();
        let selection = selection.start.min(len)..selection.end.min(len);
        if self.selection != selection {
            self.selection = selection;
            self.drag_anchor = None;
        }
    }

    pub fn apply_controlled_value(&mut self, value: &str) {
        if self.text.as_str() == value {
            return;
        }
        if self.composition.is_some() {
            // Applying now would fight the IME; keep it for when it ends.
            self.pending_controlled_value = Some(value.to_string());
            return;
        }
        self.text = value.to_string();
        // The history describes the old text; replaying it would corrupt this one.
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.staging_undo = None;
        let len = self.text.len();
        let ns = clamp_to_char_boundary(&self.text, self.selection.start.min(len));
        let ne = clamp_to_char_boundary(&self.text, self.selection.end.min(len));
        self.selection = ns..ne;
        self.drag_anchor = None;
    }

    pub fn set_inner_width(&mut self, w_px: f32) {
        self.inner_width = w_px.max(0.0);
        if self.scroll_offset.is_nan() {
            self.scroll_offset = 0.0;
        }
        if self.scroll_target.is_nan() {
            self.scroll_target = 0.0;
        }
    }
    pub fn set_inner_height(&mut self, h_px: f32) {
        self.inner_height = h_px.max(0.0);
        if self.scroll_offset_y.is_nan() {
            self.scroll_offset_y = 0.0;
        }
        if self.scroll_target_y.is_nan() {
            self.scroll_target_y = 0.0;
        }
    }

    /// Advance scroll animation by actual wall-clock dt using spring physics.
    /// Call this once per frame before reading [scroll_offset] / [scroll_offset_y].
    /// On the first call after a target change, snaps immediately to avoid 1-frame delay.
    pub fn tick_scroll_animation(&mut self) {
        let now = Instant::now();
        let dt = match self.last_scroll_tick {
            Some(prev) => {
                let d = now.saturating_duration_since(prev).as_secs_f32();
                d.min(0.05) // cap to 50ms to avoid jumps after pause
            }
            None => {
                // First tick: snap to target immediately, but record the time
                // so subsequent ticks produce a smooth spring.
                self.last_scroll_tick = Some(now);
                self.scroll_offset = self.scroll_target;
                self.scroll_vel = 0.0;
                self.scroll_offset_y = self.scroll_target_y;
                self.scroll_vel_y = 0.0;
                return;
            }
        };
        self.last_scroll_tick = Some(now);

        // X axis
        if dt > 0.0 {
            let dx = self.scroll_target - self.scroll_offset;
            let near_x = dx.abs() < 0.5 && self.scroll_vel.abs() < 0.5;
            if near_x {
                self.scroll_offset = self.scroll_target;
                self.scroll_vel = 0.0;
            } else {
                let force_x = SCROLL_STIFFNESS * dx - SCROLL_DAMPING * self.scroll_vel;
                self.scroll_vel += force_x * dt;
                self.scroll_offset += self.scroll_vel * dt;
                // Overshoot protection: clamp to target if we'd pass it this frame
                if (self.scroll_target - self.scroll_offset).signum() != dx.signum() && dx != 0.0 {
                    self.scroll_offset = self.scroll_target;
                    self.scroll_vel = 0.0;
                }
            }
        }

        // Y axis
        if dt > 0.0 {
            let dy = self.scroll_target_y - self.scroll_offset_y;
            let near_y = dy.abs() < 0.5 && self.scroll_vel_y.abs() < 0.5;
            if near_y {
                self.scroll_offset_y = self.scroll_target_y;
                self.scroll_vel_y = 0.0;
            } else {
                let force_y = SCROLL_STIFFNESS * dy - SCROLL_DAMPING * self.scroll_vel_y;
                self.scroll_vel_y += force_y * dt;
                self.scroll_offset_y += self.scroll_vel_y * dt;
                if (self.scroll_target_y - self.scroll_offset_y).signum() != dy.signum()
                    && dy != 0.0
                {
                    self.scroll_offset_y = self.scroll_target_y;
                    self.scroll_vel_y = 0.0;
                }
            }
        }
    }
}

/// Configuration for `BasicTextField` / `BasicSecureTextField`.
///
/// Use `..Default::default()` for unset fields:
/// ```ignore
/// BasicTextField(state, modifier, "Hint", TextFieldConfig {
///     enabled: false,
///     ..Default::default()
/// })
/// ```
#[derive(Clone)]
pub struct TextFieldConfig {
    /// Password field: suppress clipboard side effects (-> `TextFieldSecurity`).
    pub secure: bool,
    /// When false, the text field is not editable, not focusable, and input is not selectable (-> `enabled`).
    pub enabled: bool,
    /// When true, the text field can be focused and text can be selected/copied, but not modified (-> `readOnly`).
    pub read_only: bool,
    /// Input transformation (-> `inputTransformation`). Transforms text before it is applied.
    pub input_transformation: Option<Rc<dyn repose_core::InputTransformation>>,
    /// Style for the text content (-> `textStyle`).
    pub text_style: repose_core::TextStyle,
    /// Platform keyboard configuration hints (-> `keyboardOptions`).
    pub keyboard_options: repose_core::KeyboardOptions,
    /// Per-action IME callback (-> `onKeyboardAction`).
    pub on_keyboard_action: Option<Rc<dyn repose_core::KeyboardActionHandler>>,
    /// Line limits (-> `TextFieldLineLimits`).
    pub line_limits: repose_core::TextFieldLineLimits,
    /// Callback invoked after each text layout computation (-> `onTextLayout`).
    pub on_text_layout: Option<Rc<dyn Fn(&repose_core::TextLayoutResult)>>,
    /// Interaction source for tracking focus/press/hover state.
    pub interaction_source: Option<repose_core::MutableInteractionSource>,
    /// Tracks focus state during layout. The cell is set to `true` while this
    /// field is the focused text input, `false` otherwise.
    pub focus_tracker: Option<Rc<Cell<bool>>>,
    /// Cursor brush (-> `cursorBrush`). `None` -> theme default (`on_surface`).
    pub cursor_brush: Option<repose_core::Brush>,
    /// Output transformation (-> `outputTransformation`). Transforms text for display only.
    pub output_transformation: Option<Rc<dyn repose_core::OutputTransformation>>,
    /// Decorator (-> `decorator`). Wraps the inner text field with custom decorations.
    pub decorator: Option<Rc<dyn repose_core::TextFieldDecorator>>,
    /// Internal codepoint transformation for password obfuscation (-> `codepointTransformation`).
    pub codepoint_transformation: Option<repose_core::CodepointTransformation>,
    /// Text obfuscation mode (-> `textObfuscationMode`). Used by `BasicSecureTextField`.
    pub text_obfuscation_mode: repose_core::TextObfuscationMode,
    /// Character used for text obfuscation (-> `textObfuscationCharacter`). Used by `BasicSecureTextField`.
    pub text_obfuscation_character: char,

    pub center_hint_when_empty: bool,
    pub hint_alpha: f32,

    // Legacy / reposé-specific (for migration convenience, kept in config)
    pub on_change: Option<Rc<dyn Fn(String)>>,
    pub on_submit: Option<Rc<dyn Fn(String)>>,
    pub visual_transformation: Option<Rc<dyn repose_core::VisualTransformation>>,
    pub decoration_box: Option<Rc<dyn Fn(repose_core::View) -> repose_core::View>>,
}

impl Default for TextFieldConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            secure: false,
            read_only: false,
            input_transformation: None,
            text_style: Default::default(),
            keyboard_options: repose_core::KeyboardOptions::DEFAULT,
            on_keyboard_action: None,
            line_limits: repose_core::TextFieldLineLimits::MultiLine {
                min_height_in_lines: 1,
                max_height_in_lines: usize::MAX,
            },
            on_text_layout: None,
            interaction_source: None,
            focus_tracker: None,
            cursor_brush: None,
            output_transformation: None,
            decorator: None,
            codepoint_transformation: None,
            text_obfuscation_mode: repose_core::TextObfuscationMode::System,
            text_obfuscation_character: '\u{2022}',
            center_hint_when_empty: false,
            hint_alpha: 1.0,
            on_change: None,
            on_submit: None,
            visual_transformation: None,
            decoration_box: None,
        }
    }
}

/// State-based text field. Corresponds to Compose's `BasicTextField(state: TextFieldState, ...)`.
///
/// The state is managed externally and all editing is reflected in the `TextFieldState`
/// object passed to the platform runner via `set_textfield_state`.
///
/// # Example
/// ```ignore
/// let state = Rc::new(RefCell::new(TextFieldState::new("")));
/// BasicTextField(state.clone(), Modifier::new(), "Hint", TextFieldConfig {
///     enabled: false,
///     ..Default::default()
/// })
/// ```
pub fn BasicTextField(
    state: Rc<RefCell<TextFieldState>>,
    modifier: repose_core::Modifier,
    hint: impl Into<String>,
    config: TextFieldConfig,
) -> repose_core::View {
    state.borrow_mut().secure = config.secure;
    let (single_line, max_lines, min_lines) = match config.line_limits {
        repose_core::TextFieldLineLimits::SingleLine => (true, 1, 1),
        repose_core::TextFieldLineLimits::MultiLine {
            min_height_in_lines,
            max_height_in_lines,
        } => (false, max_height_in_lines, min_height_in_lines),
    };

    let ka = if let Some(ref handler) = config.on_keyboard_action {
        let default_submit = config.on_submit.clone();
        let default_state = state.clone();
        let make_action = move |handler: Rc<dyn repose_core::KeyboardActionHandler>,
                                action: repose_core::ImeAction| {
            let default_submit = default_submit.clone();
            let default_state = default_state.clone();
            Rc::new(move |scope: &dyn repose_core::KeyboardActionScope| {
                handler.on_keyboard_action(&|| match action {
                    repose_core::ImeAction::Next | repose_core::ImeAction::Previous => {
                        scope.default_keyboard_action(action);
                    }
                    _ => {
                        if let Some(callback) = &default_submit {
                            let text = default_state.borrow().text.clone();
                            callback(text);
                        }
                    }
                });
            }) as Rc<dyn Fn(&dyn repose_core::KeyboardActionScope)>
        };
        repose_core::KeyboardActions {
            on_done: Some(make_action(handler.clone(), repose_core::ImeAction::Done)),
            on_go: Some(make_action(handler.clone(), repose_core::ImeAction::Go)),
            on_next: Some(make_action(handler.clone(), repose_core::ImeAction::Next)),
            on_previous: Some(make_action(
                handler.clone(),
                repose_core::ImeAction::Previous,
            )),
            on_search: Some(make_action(handler.clone(), repose_core::ImeAction::Search)),
            on_send: Some(make_action(handler.clone(), repose_core::ImeAction::Send)),
        }
    } else {
        repose_core::KeyboardActions::default()
    };

    let transform_cache_key = format!(
        "textfield-transforms:{:x}:{:?}:{:x}:{:x}:{:x}:{}",
        Rc::as_ptr(&state) as usize,
        modifier.key,
        config
            .visual_transformation
            .as_ref()
            .map(|value| Rc::as_ptr(value) as *const () as usize)
            .unwrap_or(0),
        config
            .input_transformation
            .as_ref()
            .map(|value| Rc::as_ptr(value) as *const () as usize)
            .unwrap_or(0),
        config
            .output_transformation
            .as_ref()
            .map(|value| Rc::as_ptr(value) as *const () as usize)
            .unwrap_or(0),
        config.codepoint_transformation.is_some(),
    );
    let visual_transformation = remember_with_key(transform_cache_key, || {
        install_textfield_transforms(
            config.visual_transformation,
            config.input_transformation,
            config.output_transformation,
            config.codepoint_transformation,
        )
    });
    let visual_transformation = visual_transformation.as_ref().clone();

    let decoration_box = config
        .decorator
        .map(|d| Rc::new(move |inner: repose_core::View| d.decorate(inner)) as Rc<dyn Fn(_) -> _>);

    let cursor_color = config.cursor_brush.and_then(|b| match b {
        repose_core::Brush::Solid(c) => Some(c),
        _ => None,
    });

    let value = state.borrow().text.clone();
    let key = state.as_ptr() as u64;
    set_textfield_state(key, state.clone());

    let state_on_change = {
        let s = state.clone();
        move |new_value: String| {
            s.borrow_mut().text = new_value;
        }
    };

    let merged_on_change: Option<Rc<dyn Fn(String)>> =
        if let Some(ref cfg_on_change) = config.on_change {
            let a = Rc::new(state_on_change) as Rc<dyn Fn(String)>;
            let b = cfg_on_change.clone();
            Some(Rc::new(move |v: String| {
                a(v.clone());
                b(v);
            }) as Rc<dyn Fn(String)>)
        } else {
            Some(Rc::new(state_on_change) as Rc<dyn Fn(String)>)
        };

    text_field_view(
        modifier,
        hint.into(),
        value,
        !single_line,
        merged_on_change,
        config.on_submit,
        visual_transformation,
        config.keyboard_options.keyboard_type,
        config.keyboard_options.capitalization,
        config.keyboard_options.ime_action,
        config.keyboard_options.auto_correct_enabled,
        config.keyboard_options.spellcheck_enabled,
        config.enabled,
        config.read_only,
        Some(max_lines),
        min_lines,
        cursor_color,
        config.on_text_layout,
        config.text_style,
        ka,
        config.interaction_source,
        config.focus_tracker,
        Some(config.line_limits),
        decoration_box,
        config.center_hint_when_empty,
        config.hint_alpha,
    )
}

/// Secure text field for password entry. Corresponds to Compose's `BasicSecureTextField`.
///
/// Wraps `BasicTextField` with secure defaults: single-line, password keyboard,
/// text obfuscation, and disabled cut/copy.
///
/// Like `BasicTextField` this draws no chrome of its own, so without a `hint` or
/// a `decorator` an empty field is invisible. Pass a hint, a decorator, or both.
pub fn BasicSecureTextField(
    state: Rc<RefCell<TextFieldState>>,
    modifier: repose_core::Modifier,
    hint: impl Into<String>,
    config: TextFieldConfig,
) -> repose_core::View {
    let mask = config.text_obfuscation_character;
    let secure_config = TextFieldConfig {
        secure: true,
        line_limits: repose_core::TextFieldLineLimits::SingleLine,
        keyboard_options: repose_core::KeyboardOptions::SECURE_TEXT_FIELD,
        visual_transformation: match config.text_obfuscation_mode {
            repose_core::TextObfuscationMode::Visible => None,
            repose_core::TextObfuscationMode::RevealLastTyped => Some(Rc::new(
                repose_core::RevealLastTypedVisualTransformation { mask },
            )
                as Rc<dyn repose_core::VisualTransformation>),
            // System has no platform hint to follow here, so it hides like Hidden.
            repose_core::TextObfuscationMode::Hidden | repose_core::TextObfuscationMode::System => {
                Some(Rc::new(repose_core::PasswordVisualTransformation { mask })
                    as Rc<dyn repose_core::VisualTransformation>)
            }
        },
        ..config
    };
    BasicTextField(state, modifier, hint, secure_config)
}

#[derive(Clone, Debug)]
pub struct TextAreaLayout {
    pub ranges: Vec<(usize, usize)>,
    pub line_h_px: f32,
}

pub fn layout_text_area(
    text: &str,
    font_px: f32,
    wrap_w_px: f32,
    font_weight: u16,
    font_style: u8,
    letter_spacing: f32,
    font_variation_settings: Option<&str>,
) -> TextAreaLayout {
    layout_text_area_with_metrics(
        text,
        wrap_w_px,
        &TextFieldMetrics {
            font_px,
            font_weight,
            font_style,
            letter_spacing_px: letter_spacing,
            font_variation_settings: font_variation_settings.map(str::to_string),
            line_height_px: TextFieldMetrics::line_height_for_font(
                font_px,
                font_px,
                None,
                font_weight,
            ),
            ..TextFieldMetrics::default()
        },
    )
}

pub fn layout_text_area_with_metrics(
    text: &str,
    wrap_w_px: f32,
    metrics: &TextFieldMetrics,
) -> TextAreaLayout {
    let (ranges, _) = repose_text::wrap_line_ranges(
        text,
        metrics.font_px,
        wrap_w_px.max(1.0),
        None,
        true,
        metrics.font_weight,
        metrics.font_style,
        metrics.letter_spacing_px,
        metrics.font_variation_settings.as_deref(),
    );
    TextAreaLayout {
        ranges,
        line_h_px: metrics.line_height_px,
    }
}

fn locate_byte_in_ranges(ranges: &[(usize, usize)], b: usize) -> (usize, usize, usize) {
    if ranges.is_empty() {
        return (0, 0, b);
    }
    let next = ranges.partition_point(|(start, _)| *start <= b);
    if next == 0 {
        return (0, 0, b);
    }
    let index = next - 1;
    let (start, end) = ranges[index];
    let local = b.saturating_sub(start).min(end.saturating_sub(start));
    (index, local, start + local)
}

pub fn caret_xy_for_byte(
    text: &str,
    font_px: f32,
    wrap_w_px: f32,
    byte: usize,
) -> (f32, f32, usize) {
    caret_xy_for_byte_with_metrics(
        text,
        wrap_w_px,
        byte,
        &TextFieldMetrics {
            font_px,
            line_height_px: TextFieldMetrics::line_height_for_font(font_px, font_px, None, 400),
            ..TextFieldMetrics::default()
        },
    )
}

pub fn caret_xy_for_byte_with_metrics(
    text: &str,
    wrap_w_px: f32,
    byte: usize,
    metrics: &TextFieldMetrics,
) -> (f32, f32, usize) {
    let layout = layout_text_area_with_metrics(text, wrap_w_px, metrics);
    let (ranges, line_h) = (&layout.ranges, layout.line_h_px);
    let (li, local, _) = locate_byte_in_ranges(ranges, byte);
    let (s, e) = ranges.get(li).copied().unwrap_or((0, 0));
    let line = &text[s..e];
    let measured = measure_text(line, metrics.font_px, metrics.measure_config());
    let ci = byte_to_char_index(&measured, local);
    let x = measured.positions.get(ci).copied().unwrap_or(0.0);
    (x, li as f32 * line_h, li)
}

pub fn index_for_x_bytes_with_config(
    text: &str,
    font_px: f32,
    x_px: f32,
    config: TextMeasureConfig,
) -> usize {
    let measured = measure_text(text, font_px, config);
    if measured.positions.is_empty() {
        return 0;
    }
    let mut best_i = 0usize;
    let mut best_d = f32::INFINITY;
    for (index, position) in measured.positions.iter().enumerate() {
        let distance = (position - x_px).abs();
        if distance < best_d {
            best_d = distance;
            best_i = index;
        }
    }
    measured.byte_offsets[best_i]
}

pub fn index_for_xy_bytes(text: &str, font_px: f32, wrap_w_px: f32, x_px: f32, y_px: f32) -> usize {
    index_for_xy_bytes_with_metrics(
        text,
        wrap_w_px,
        x_px,
        y_px,
        &TextFieldMetrics {
            font_px,
            line_height_px: TextFieldMetrics::line_height_for_font(font_px, font_px, None, 400),
            ..TextFieldMetrics::default()
        },
    )
}

pub fn index_for_xy_bytes_with_metrics(
    text: &str,
    wrap_w_px: f32,
    x_px: f32,
    y_px: f32,
    metrics: &TextFieldMetrics,
) -> usize {
    let layout = layout_text_area_with_metrics(text, wrap_w_px, metrics);
    let line = ((y_px / layout.line_h_px).floor() as isize).max(0) as usize;
    let line = line.min(layout.ranges.len().saturating_sub(1));
    let (start, end) = layout.ranges.get(line).copied().unwrap_or((0, 0));
    let local = index_for_x_bytes_with_config(
        &text[start..end],
        metrics.font_px,
        x_px.max(0.0),
        metrics.measure_config(),
    );
    (start + local).min(text.len())
}

pub fn move_caret_vertical(
    text: &str,
    font_px: f32,
    wrap_w_px: f32,
    cur_byte: usize,
    dir: i32,
    preferred_x: Option<f32>,
) -> (usize, f32) {
    move_caret_vertical_with_metrics(
        text,
        wrap_w_px,
        cur_byte,
        dir,
        preferred_x,
        &TextFieldMetrics {
            font_px,
            line_height_px: TextFieldMetrics::line_height_for_font(font_px, font_px, None, 400),
            ..TextFieldMetrics::default()
        },
    )
}

pub fn move_caret_vertical_with_metrics(
    text: &str,
    wrap_w_px: f32,
    cur_byte: usize,
    dir: i32,
    preferred_x: Option<f32>,
    metrics: &TextFieldMetrics,
) -> (usize, f32) {
    let layout = layout_text_area_with_metrics(text, wrap_w_px, metrics);
    if layout.ranges.is_empty() {
        return (cur_byte, preferred_x.unwrap_or(0.0));
    }
    let (x, _, line) = caret_xy_for_byte_with_metrics(text, wrap_w_px, cur_byte, metrics);
    let x = preferred_x.unwrap_or(x);
    let line = (line as i32 + dir).clamp(0, layout.ranges.len().saturating_sub(1) as i32) as usize;
    let (start, end) = layout.ranges[line];
    let local = index_for_x_bytes_with_config(
        &text[start..end],
        metrics.font_px,
        x.max(0.0),
        metrics.measure_config(),
    );
    ((start + local).min(text.len()), x)
}

pub fn line_home_end(
    text: &str,
    font_px: f32,
    wrap_w_px: f32,
    cur_byte: usize,
    to_end: bool,
) -> usize {
    line_home_end_with_metrics(
        text,
        wrap_w_px,
        cur_byte,
        to_end,
        &TextFieldMetrics {
            font_px,
            line_height_px: TextFieldMetrics::line_height_for_font(font_px, font_px, None, 400),
            ..TextFieldMetrics::default()
        },
    )
}

pub fn line_home_end_with_metrics(
    text: &str,
    wrap_w_px: f32,
    cur_byte: usize,
    to_end: bool,
    metrics: &TextFieldMetrics,
) -> usize {
    let layout = layout_text_area_with_metrics(text, wrap_w_px, metrics);
    let (line, _, _) = locate_byte_in_ranges(&layout.ranges, cur_byte);
    let (start, end) = layout.ranges.get(line).copied().unwrap_or((0, 0));
    // Wrapping trims line-edge whitespace, so a byte can sit in no range at all
    // (the space before a newline, or leading indentation). It has no line to go
    // to, so leave the caret alone rather than pulling it across the byte.
    if cur_byte < start || cur_byte > end {
        return cur_byte;
    }
    if to_end { end } else { start }
}

/// Clamp to a valid cursor position: a grapheme-cluster boundary (which
/// implies a char boundary). The old version kept char boundaries, splitting
/// multi-char graphemes like 👍🏽 (U+1F44D U+1F3FD) or ZWJ sequences.
fn clamp_to_char_boundary(s: &str, i: usize) -> usize {
    if i >= s.len() {
        return s.len();
    }
    let mut j = i;
    while j > 0 && !s.is_char_boundary(j) {
        j -= 1;
    }
    if j == 0 || j == s.len() || is_grapheme_boundary(s, j) {
        return j;
    }
    prev_grapheme_boundary(s, j)
}

/// The hint never scrolls, so a placeholder wider than the field is ellipsized
/// rather than left to the field clip, which would slice the last glyph.
fn hint_line(
    text_input: &TextInputConfig,
    metrics: &TextFieldMetrics,
    font_px: f32,
    max_width: f32,
) -> String {
    repose_text::ellipsize_line_with_family(
        &text_input.hint,
        font_px,
        max_width,
        metrics.font_family,
        metrics.font_weight,
        metrics.font_style,
        metrics.letter_spacing_px,
        metrics.font_variation_settings.as_deref(),
    )
}

/// Paint a text field into the scene. Called by layout.rs when
/// `modifier.text_input.is_some()`. This is the Compose-equivalent of
/// `TextFieldCoreModifierNode.draw()` - the engine handles painting natively
/// when the text_input modifier is present (no caller-side painter needed).
///
/// Behavior per Compose BasicTextField:
/// - `text_input.enabled=false`: no cursor, no selection highlight, text rendered normally
/// - `text_input.read_only=true`: no cursor, selection highlight rendered
/// - `cursor_color`: overrides cursor brush
/// - `max_lines`: caps rendered lines (clip applied by container)
/// - `on_text_layout`: called after layout computation
pub(crate) fn aligned_text_content_rect(
    mut rect: repose_core::Rect,
    config: &TextInputConfig,
    value: &str,
) -> repose_core::Rect {
    if config.multiline && config.center_content_vertically {
        let metrics = TextFieldMetrics::from_config(config);
        let height = if value.is_empty() {
            metrics.line_height_px
        } else {
            let transformed = config.visual_transformation.as_ref().map(|transform| {
                let text = repose_core::AnnotatedString::new(value.to_owned(), vec![]);
                transform.filter(&text).text.text
            });
            let display = transformed.as_deref().unwrap_or(value);
            let layout = layout_text_area_with_metrics(display, rect.w.max(1.0), &metrics);
            layout.ranges.len().max(1) as f32 * layout.line_h_px
        };
        if height < rect.h {
            rect.y += (rect.h - height) * 0.5;
            rect.h = height;
        }
    }
    rect
}

/// Replace line breaks with spaces, keeping byte offsets stable. Compose
/// installs a single-line codepoint transformation that does the same.
fn single_line_text(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}

pub(crate) fn paint_text_field(
    scene: &mut Scene,
    rect: repose_core::Rect,
    text_input: &TextInputConfig,
    state: Option<&Rc<RefCell<TextFieldState>>>,
    is_focused: bool,
    alpha_accum: f32,
) {
    let ts = text_input.text_style.clone().unwrap_or_default();
    let metrics = TextFieldMetrics::from_config(text_input);
    let font_val = metrics.font_px;
    let line_h = metrics.line_height_px;
    // Compose centers single-line text in the field and top-aligns multiline
    // text at the content padding (TextFieldImpl `calculateVerticalPosition`).
    let text_off_y = if text_input.multiline {
        0.0
    } else {
        (rect.h - line_h) / 2.0
    };
    let rtl = locals::text_direction() == locals::TextDirection::Rtl;
    let hint_align_factor = if text_input.value.is_empty() && !is_focused {
        match ts.text_align {
            repose_core::TextAlign::Center => 0.5,
            repose_core::TextAlign::Right => 1.0,
            repose_core::TextAlign::End => {
                if rtl {
                    0.0
                } else {
                    1.0
                }
            }
            repose_core::TextAlign::Start | repose_core::TextAlign::Unspecified if rtl => 1.0,
            _ if text_input.center_hint_when_empty => 0.5,
            _ => 0.0,
        }
    } else {
        0.0
    };
    let hint_x_offset = if hint_align_factor > 0.0 {
        let hint = hint_line(text_input, &metrics, font_val, rect.w);
        let width = measure_text(&hint, font_val, metrics.measure_config())
            .positions
            .last()
            .copied()
            .unwrap_or(0.0);
        ((rect.w - width) * hint_align_factor).max(0.0)
    } else {
        0.0
    };
    let align_offset_for = |text_w: f32, avail_w: f32| -> f32 {
        let leftover = (avail_w - text_w).max(0.0);
        match ts.text_align {
            repose_core::TextAlign::Center => leftover * 0.5,
            repose_core::TextAlign::Right => leftover,
            repose_core::TextAlign::Left | repose_core::TextAlign::Justify => 0.0,
            repose_core::TextAlign::End => {
                if rtl {
                    0.0
                } else {
                    leftover
                }
            }
            repose_core::TextAlign::Start | repose_core::TextAlign::Unspecified => {
                if rtl {
                    leftover
                } else {
                    0.0
                }
            }
        }
    };

    // Square: the box's own clip_rounded clip already rounds the border box, and
    // re-applying that radius here rounds the content box again, clipping the
    // first line and caret in the corners.
    scene.nodes.push(SceneNode::PushClip {
        rect,
        radius: [Px::ZERO; 4],
        op: repose_core::ClipOp::Intersect,
    });

    let th = locals::theme();
    let show_selection = text_input.enabled;
    let show_cursor = text_input.enabled && !text_input.read_only;
    let cursor_color = text_input.cursor_color.unwrap_or(th.on_surface);
    let rendered_by_vt = |original: &str| -> String {
        if let Some(ref vt) = text_input.visual_transformation {
            let annotated = repose_core::AnnotatedString::new(original.to_string(), vec![]);
            vt.filter(&annotated).text.text
        } else {
            original.to_string()
        }
    };

    if let Some(state_rc) = state {
        let st = state_rc.borrow();

        if !text_input.multiline {
            // Single-line
            let measure_for = if text_input.visual_transformation.is_some() && !st.text.is_empty() {
                rendered_by_vt(&st.text)
            } else {
                st.text.clone()
            };
            let measure_for = single_line_text(&measure_for);
            let has_vt = text_input.visual_transformation.is_some();
            let m = measure_text(&measure_for, font_val, metrics.measure_config());
            let align_x = align_offset_for(m.content_width(), rect.w);

            // Selection highlight
            if show_selection && st.selection.start != st.selection.end {
                // A shift-extended selection can run backwards.
                let (sel_start, sel_end) = (
                    st.selection.start.min(st.selection.end),
                    st.selection.start.max(st.selection.end),
                );
                let start_off = if has_vt {
                    original_offset_to_display_with_mapping(
                        &st.text,
                        &measure_for,
                        sel_start,
                        st.offset_map.as_deref(),
                    )
                } else {
                    sel_start
                };
                let end_off = if has_vt {
                    original_offset_to_display_with_mapping(
                        &st.text,
                        &measure_for,
                        sel_end,
                        st.offset_map.as_deref(),
                    )
                } else {
                    sel_end
                };
                let sx = m
                    .positions
                    .get(byte_to_char_index(&m, start_off))
                    .copied()
                    .unwrap_or(0.0)
                    - st.scroll_offset;
                let ex = m
                    .positions
                    .get(byte_to_char_index(&m, end_off))
                    .copied()
                    .unwrap_or(sx)
                    - st.scroll_offset;
                let selection = th.primary.with_alpha(SELECTION_BACKGROUND_ALPHA);
                let vis_x = (sx + align_x).max(0.0);
                let vis_ex = (ex + align_x).max(0.0);
                scene.nodes.push(SceneNode::Rect {
                    rect: repose_core::Rect {
                        x: rect.x + vis_x,
                        y: rect.y + text_off_y,
                        w: (vis_ex - vis_x).max(0.0),
                        h: line_h,
                    },
                    brush: Brush::Solid(selection),
                    radius: [Px::ZERO; 4],
                });
            }

            // IME composition underline (visual feedback for an active preedit).
            if let Some(comp) = st.composition.clone() {
                let cs = if has_vt {
                    original_offset_to_display_with_mapping(
                        &st.text,
                        &measure_for,
                        comp.start,
                        st.offset_map.as_deref(),
                    )
                } else {
                    comp.start
                };
                let ce = if has_vt {
                    original_offset_to_display_with_mapping(
                        &st.text,
                        &measure_for,
                        comp.end,
                        st.offset_map.as_deref(),
                    )
                } else {
                    comp.end
                };
                let sx = m
                    .positions
                    .get(byte_to_char_index(&m, cs))
                    .copied()
                    .unwrap_or(0.0)
                    - st.scroll_offset;
                let ex = m
                    .positions
                    .get(byte_to_char_index(&m, ce))
                    .copied()
                    .unwrap_or(sx)
                    - st.scroll_offset;
                let y = rect.y + text_off_y + line_h - Dp(2.0).to_px().0;
                scene.nodes.push(SceneNode::Rect {
                    rect: repose_core::Rect {
                        x: rect.x + (sx + align_x).max(0.0),
                        y,
                        w: (ex - sx).max(Dp(2.0).to_px().0),
                        h: Dp(2.0).to_px().0,
                    },
                    brush: Brush::Solid(th.focus),
                    radius: [Px::ZERO; 4],
                });
            }

            // Text
            let display_src = if st.text.is_empty() && !text_input.value.is_empty() {
                text_input.value.as_str()
            } else {
                st.text.as_str()
            };
            let txt_col = if display_src.is_empty() {
                ts.color.unwrap_or(th.on_surface_variant)
            } else {
                ts.color.unwrap_or(th.on_surface)
            };
            let render_txt = if display_src.is_empty() {
                hint_line(text_input, &metrics, font_val, rect.w)
            } else {
                let rendered = rendered_by_vt(display_src);
                if text_input.multiline {
                    rendered
                } else {
                    single_line_text(&rendered)
                }
            };
            scene.nodes.push(SceneNode::Text {
                rect: repose_core::Rect {
                    x: rect.x - st.scroll_offset
                        + if display_src.is_empty() {
                            hint_x_offset
                        } else {
                            align_x
                        },
                    y: rect.y + text_off_y,
                    w: rect.w,
                    h: line_h,
                },
                text: Arc::from(render_txt),
                color: mul_alpha_color(
                    txt_col,
                    alpha_accum
                        * if display_src.is_empty() {
                            text_input.hint_alpha
                        } else {
                            1.0
                        },
                ),
                size: Px(font_val),
                style: TextPaintStyle {
                    font_family: metrics.font_family,
                    text_align: ts.text_align,
                    font_weight: FontWeight(metrics.font_weight),
                    font_style: match metrics.font_style {
                        1 => FontStyle::Italic,
                        _ => FontStyle::Normal,
                    },
                    text_decoration: ts.text_decoration.unwrap_or_default(),
                    letter_spacing: Px(metrics.letter_spacing_px),
                    line_height: Px(metrics.line_height_px),
                    font_variation_settings: metrics.font_variation_settings.clone().map(Arc::from),
                    ..Default::default()
                },
            });

            // Caret (only when enabled && !readOnly)
            if show_cursor
                && is_focused
                && st.selection.start == st.selection.end
                && st.caret_visible()
            {
                let caret_off = if has_vt {
                    original_offset_to_display_with_mapping(
                        &st.text,
                        &measure_for,
                        st.selection.end,
                        st.offset_map.as_deref(),
                    )
                } else {
                    st.selection.end
                };
                let cx = m
                    .positions
                    .get(byte_to_char_index(&m, caret_off))
                    .copied()
                    .unwrap_or(0.0)
                    - st.scroll_offset;
                scene.nodes.push(SceneNode::Rect {
                    rect: repose_core::Rect {
                        // Compose clamps the drawn cursor into the field so a
                        // caret at the end of overflowing text stays visible.
                        x: rect.x
                            + (cx + align_x).clamp(0.0, (rect.w - Dp(1.0).to_px().0).max(0.0)),
                        y: rect.y + text_off_y,
                        w: Dp(1.0).to_px().0,
                        h: line_h,
                    },
                    brush: Brush::Solid(cursor_color),
                    radius: [Px::ZERO; 4],
                });
            }
        } else {
            // Multi-line
            let render_text = if st.text.is_empty() {
                st.text.clone()
            } else if let Some(ref vt) = text_input.visual_transformation {
                let annotated = repose_core::AnnotatedString::new(st.text.clone(), vec![]);
                vt.filter(&annotated).text.text
            } else {
                st.text.clone()
            };
            let layout = layout_text_area_with_metrics(&render_text, rect.w.max(1.0), &metrics);
            let lh = layout.line_h_px;
            let visible_line_count = layout.ranges.len();
            let line_step = if lh.is_finite() && lh > 0.0 { lh } else { 1.0 };
            let first_visible_line = ((((st.scroll_offset_y - 1.0) / line_step).floor().max(0.0)
                as usize)
                .saturating_sub(1))
            .min(visible_line_count);
            let last_visible_line = (((st.scroll_offset_y + rect.h + 1.0) / line_step)
                .ceil()
                .max(0.0) as usize)
                .min(visible_line_count)
                .max(first_visible_line);

            // Hint text (empty field)
            if st.text.is_empty() {
                scene.nodes.push(SceneNode::Text {
                    rect: repose_core::Rect {
                        x: rect.x + hint_x_offset,
                        y: rect.y,
                        w: rect.w,
                        h: line_h,
                    },
                    text: Arc::from(hint_line(text_input, &metrics, font_val, rect.w)),
                    color: mul_alpha_color(
                        ts.color.unwrap_or(th.on_surface_variant),
                        alpha_accum * text_input.hint_alpha,
                    ),
                    size: Px(font_val),
                    style: TextPaintStyle {
                        font_family: metrics.font_family,
                        text_align: ts.text_align,
                        font_weight: FontWeight(metrics.font_weight),
                        font_style: match metrics.font_style {
                            1 => FontStyle::Italic,
                            _ => FontStyle::Normal,
                        },
                        text_decoration: ts.text_decoration.unwrap_or_default(),
                        letter_spacing: Px(metrics.letter_spacing_px),
                        line_height: Px(metrics.line_height_px),
                        font_variation_settings: metrics
                            .font_variation_settings
                            .clone()
                            .map(Arc::from),
                        ..Default::default()
                    },
                });
            } else {
                for i in first_visible_line..last_visible_line {
                    let (s, e) = layout.ranges[i];
                    let ln = render_text[s..e].to_string();
                    let line_w =
                        measure_text(&ln, font_val, metrics.measure_config()).content_width();
                    let draw_y = rect.y + (i as f32) * lh - st.scroll_offset_y;
                    if draw_y + lh < rect.y - 1.0 || draw_y > rect.y + rect.h + 1.0 {
                        continue;
                    }
                    scene.nodes.push(SceneNode::Text {
                        rect: repose_core::Rect {
                            x: rect.x + align_offset_for(line_w, rect.w),
                            y: draw_y,
                            w: rect.w,
                            h: lh,
                        },
                        text: Arc::<str>::from(ln),
                        color: mul_alpha_color(ts.color.unwrap_or(th.on_surface), alpha_accum),
                        size: Px(font_val),
                        style: TextPaintStyle {
                            font_family: metrics.font_family,
                            text_align: ts.text_align,
                            font_weight: FontWeight(metrics.font_weight),
                            font_style: match metrics.font_style {
                                1 => FontStyle::Italic,
                                _ => FontStyle::Normal,
                            },
                            text_decoration: ts.text_decoration.unwrap_or_default(),
                            letter_spacing: Px(metrics.letter_spacing_px),
                            line_height: Px(metrics.line_height_px),
                            font_variation_settings: metrics
                                .font_variation_settings
                                .clone()
                                .map(Arc::from),
                            ..Default::default()
                        },
                    });
                }
            }

            // Selection (multi-line)
            if show_selection && st.selection.start != st.selection.end {
                let sel_a_orig: usize = st.selection.start.min(st.selection.end);
                let sel_b_orig: usize = st.selection.start.max(st.selection.end);
                let has_vt = text_input.visual_transformation.is_some();
                let sel_a = if has_vt {
                    original_offset_to_display_with_mapping(
                        &st.text,
                        &render_text,
                        sel_a_orig,
                        st.offset_map.as_deref(),
                    )
                } else {
                    sel_a_orig
                };
                let sel_b = if has_vt {
                    original_offset_to_display_with_mapping(
                        &st.text,
                        &render_text,
                        sel_b_orig,
                        st.offset_map.as_deref(),
                    )
                } else {
                    sel_b_orig
                };
                let measure_cfg = metrics.measure_config();
                let x_for = |line: &SelectionLine, byte: usize| -> f32 {
                    let m = measure_text(
                        &render_text[line.start..line.end],
                        font_val,
                        measure_cfg.clone(),
                    );
                    m.positions
                        .get(byte_to_char_index(&m, byte.saturating_sub(line.start)))
                        .copied()
                        .unwrap_or(0.0)
                };
                let sel_lines: Vec<SelectionLine> = (first_visible_line..last_visible_line)
                    .filter_map(|i| {
                        let &(start, end) = layout.ranges.get(i)?;
                        let line_w =
                            measure_text(&render_text[start..end], font_val, measure_cfg.clone())
                                .positions
                                .last()
                                .copied()
                                .unwrap_or(0.0);
                        Some(SelectionLine {
                            start,
                            end,
                            left: 0.0,
                            right: line_w,
                            top: (i as f32) * lh - st.scroll_offset_y,
                            height: lh,
                        })
                    })
                    .collect();
                let rects = selection_rects(&sel_lines, &(sel_a..sel_b), &x_for, (rect.x, rect.y));
                push_selection(scene, rects, selection_brush(th.primary));
            }

            // IME composition underline (multi-line): intersect the preedit
            // range with each visible line and underline the overlapping span.
            if let Some(comp) = st.composition.clone() {
                let has_vt = text_input.visual_transformation.is_some();
                let comp_a = if has_vt {
                    original_offset_to_display_with_mapping(
                        &st.text,
                        &render_text,
                        comp.start,
                        st.offset_map.as_deref(),
                    )
                } else {
                    comp.start
                };
                let comp_b = if has_vt {
                    original_offset_to_display_with_mapping(
                        &st.text,
                        &render_text,
                        comp.end,
                        st.offset_map.as_deref(),
                    )
                } else {
                    comp.end
                };
                for i in first_visible_line..last_visible_line {
                    let (s, e) = layout.ranges[i];
                    let os = comp_a.max(s);
                    let oe = comp_b.min(e);
                    if os >= oe {
                        continue;
                    }
                    let ln = &render_text[s..e];
                    let m = measure_text(ln, font_val, metrics.measure_config());
                    let ls = os - s;
                    let le = oe - s;
                    let sx = m
                        .positions
                        .get(byte_to_char_index(&m, ls))
                        .copied()
                        .unwrap_or(0.0);
                    let ex = m
                        .positions
                        .get(byte_to_char_index(&m, le))
                        .copied()
                        .unwrap_or(sx);
                    let draw_y = rect.y + (i as f32) * lh - st.scroll_offset_y;
                    scene.nodes.push(SceneNode::Rect {
                        rect: repose_core::Rect {
                            x: rect.x + sx,
                            y: draw_y + lh - Dp(2.0).to_px().0,
                            w: (ex - sx).max(Dp(2.0).to_px().0),
                            h: Dp(2.0).to_px().0,
                        },
                        brush: Brush::Solid(th.focus),
                        radius: [Px::ZERO; 4],
                    });
                }
            }

            // Caret (multi-line) - only when enabled && !readOnly
            if show_cursor
                && is_focused
                && st.selection.start == st.selection.end
                && st.caret_visible()
            {
                let caret_orig = st.selection.end.min(st.text.len());
                let has_vt = text_input.visual_transformation.is_some();
                let caret = if has_vt {
                    original_offset_to_display_with_mapping(
                        &st.text,
                        &render_text,
                        caret_orig,
                        st.offset_map.as_deref(),
                    )
                } else {
                    caret_orig
                };
                let (cx, cy, _li) =
                    caret_xy_for_byte_with_metrics(&render_text, rect.w.max(1.0), caret, &metrics);
                let draw_x = rect.x + cx;
                let draw_y = rect.y + cy - st.scroll_offset_y;
                scene.nodes.push(SceneNode::Rect {
                    rect: repose_core::Rect {
                        x: rect.x
                            + (draw_x - rect.x).clamp(0.0, (rect.w - Dp(1.0).to_px().0).max(0.0)),
                        y: draw_y,
                        w: Dp(1.0).to_px().0,
                        h: lh,
                    },
                    brush: Brush::Solid(cursor_color),
                    radius: [Px::ZERO; 4],
                });
            }
        }
    } else {
        // No state yet (unfocused) - render hint or raw value
        if text_input.value.is_empty() {
            let hint_y = if text_input.multiline {
                rect.y
            } else {
                rect.y + text_off_y
            };
            scene.nodes.push(SceneNode::Text {
                rect: repose_core::Rect {
                    x: rect.x + hint_x_offset,
                    y: hint_y,
                    w: rect.w,
                    h: line_h,
                },
                text: Arc::from(hint_line(text_input, &metrics, font_val, rect.w)),
                color: mul_alpha_color(th.on_surface_variant, alpha_accum),
                size: Px(font_val),
                style: TextPaintStyle {
                    font_family: metrics.font_family,
                    text_align: ts.text_align,
                    font_weight: FontWeight(metrics.font_weight),
                    font_style: if metrics.font_style == 1 {
                        FontStyle::Italic
                    } else {
                        FontStyle::Normal
                    },
                    text_decoration: ts.text_decoration.unwrap_or_default(),
                    letter_spacing: Px(metrics.letter_spacing_px),
                    line_height: Px(metrics.line_height_px),
                    font_variation_settings: metrics.font_variation_settings.clone().map(Arc::from),
                    ..Default::default()
                },
            });
        } else if text_input.multiline {
            let render_text = if text_input.value.is_empty() {
                text_input.value.clone()
            } else if let Some(ref vt) = text_input.visual_transformation {
                let annotated = repose_core::AnnotatedString::new(text_input.value.clone(), vec![]);
                vt.filter(&annotated).text.text
            } else {
                text_input.value.clone()
            };
            let layout = layout_text_area_with_metrics(&render_text, rect.w.max(1.0), &metrics);
            let lh = layout.line_h_px;
            let line_step = if lh.is_finite() && lh > 0.0 { lh } else { 1.0 };
            let first_visible_line =
                ((-1.0 / line_step).floor().max(0.0) as usize).min(layout.ranges.len());
            let last_visible_line =
                ((rect.h + 1.0) / line_step).ceil().max(0.0) as usize + first_visible_line;
            for i in first_visible_line..last_visible_line.min(layout.ranges.len()) {
                let (s, e) = layout.ranges[i];
                let ln = render_text[s..e].to_string();
                let draw_y = rect.y + (i as f32) * lh;
                if draw_y + lh < rect.y - 1.0 || draw_y > rect.y + rect.h + 1.0 {
                    continue;
                }
                let line_w = measure_text(&ln, font_val, metrics.measure_config()).content_width();
                scene.nodes.push(SceneNode::Text {
                    rect: repose_core::Rect {
                        x: rect.x + align_offset_for(line_w, rect.w),
                        y: draw_y,
                        w: rect.w,
                        h: lh,
                    },
                    text: Arc::<str>::from(ln),
                    color: mul_alpha_color(th.on_surface, alpha_accum),
                    size: Px(font_val),
                    style: TextPaintStyle {
                        font_family: metrics.font_family,
                        font_weight: FontWeight(metrics.font_weight),
                        font_style: if metrics.font_style == 1 {
                            FontStyle::Italic
                        } else {
                            FontStyle::Normal
                        },
                        text_decoration: ts.text_decoration.unwrap_or_default(),
                        letter_spacing: Px(metrics.letter_spacing_px),
                        line_height: Px(metrics.line_height_px),
                        font_variation_settings: metrics
                            .font_variation_settings
                            .clone()
                            .map(Arc::from),
                        ..Default::default()
                    },
                });
            }
        } else {
            let rendered_value = rendered_by_vt(&text_input.value);
            let value_w =
                measure_text(&rendered_value, font_val, metrics.measure_config()).content_width();
            scene.nodes.push(SceneNode::Text {
                rect: repose_core::Rect {
                    x: rect.x + align_offset_for(value_w, rect.w),
                    y: rect.y + text_off_y,
                    w: rect.w,
                    h: line_h,
                },
                text: Arc::from(rendered_value),
                color: mul_alpha_color(th.on_surface, alpha_accum),
                size: Px(font_val),
                style: TextPaintStyle {
                    font_family: metrics.font_family,
                    font_weight: FontWeight(metrics.font_weight),
                    font_style: if metrics.font_style == 1 {
                        FontStyle::Italic
                    } else {
                        FontStyle::Normal
                    },
                    text_decoration: ts.text_decoration.unwrap_or_default(),
                    letter_spacing: Px(metrics.letter_spacing_px),
                    line_height: Px(metrics.line_height_px),
                    font_variation_settings: metrics.font_variation_settings.clone().map(Arc::from),
                    ..Default::default()
                },
            });
        }
    }

    // Fire on_text_layout callback with computed layout info
    if let Some(ref cb) = text_input.on_text_layout {
        let (ascent, descent) = repose_text::primary_font_vertical_metrics(
            metrics.font_family,
            metrics.font_weight,
            font_val,
        );
        let baseline = ascent.round() + ((line_h - ascent.round() - descent.round()) * 0.5).floor();
        let (
            line_count,
            content_w,
            content_h,
            first_baseline,
            last_baseline,
            did_overflow_w,
            did_overflow_h,
            lines,
        ) = {
            let st = state.map(|s| s.borrow());
            let value = st.as_ref().map_or(&text_input.value, |st| &st.text);
            let display = if value.is_empty() {
                hint_line(text_input, &metrics, font_val, rect.w)
            } else {
                rendered_by_vt(value)
            };
            if text_input.multiline {
                let l = layout_text_area_with_metrics(&display, rect.w.max(1.0), &metrics);
                let lc = l.ranges.len();
                let ch = (lc as f32 * l.line_h_px).max(0.0);
                let line_infos: Vec<_> = l
                    .ranges
                    .iter()
                    .enumerate()
                    .map(|(i, &(s, e))| {
                        let top = i as f32 * l.line_h_px;
                        let bottom = top + l.line_h_px;
                        let line_text = &display[s..e];
                        let m = measure_text(line_text, font_val, metrics.measure_config());
                        let line_w = m.content_width();
                        TextLineInfo {
                            start: s,
                            end: e,
                            top,
                            baseline: top + baseline,
                            bottom,
                            left: 0.0,
                            right: line_w,
                            width: line_w,
                        }
                    })
                    .collect();
                let cw = line_infos
                    .iter()
                    .map(|line| line.width)
                    .fold(0.0f32, f32::max);
                let fb = line_infos.first().map(|l| l.baseline).unwrap_or(0.0);
                let lb = line_infos.last().map(|l| l.baseline).unwrap_or(0.0);
                (lc, cw, ch, fb, lb, cw > rect.w, ch > rect.h, line_infos)
            } else {
                let m = measure_text(&display, font_val, metrics.measure_config());
                let w = m.content_width();
                let top = 0.0;
                let bottom = line_h;
                let line_info = TextLineInfo {
                    start: 0,
                    end: display.len(),
                    top,
                    baseline,
                    bottom,
                    left: 0.0,
                    right: w,
                    width: w,
                };
                (
                    1,
                    w.max(0.0),
                    bottom,
                    baseline,
                    baseline,
                    w > rect.w,
                    bottom > rect.h,
                    vec![line_info],
                )
            }
        };
        cb(&repose_core::TextLayoutResult {
            line_count,
            width_px: content_w,
            height_px: content_h,
            first_baseline,
            last_baseline,
            did_overflow_width: did_overflow_w,
            did_overflow_height: did_overflow_h,
            lines,
        });
    }

    scene.nodes.push(SceneNode::PopClip);
}

/// Shared view-builder for `BasicTextField`.
/// View with text_input modifier. Painting is handled natively
/// by layout.rs when it encounters `modifier.text_input` (Compose-aligned).
fn text_field_view(
    modifier: Modifier,
    hint: String,
    value: String,
    multiline: bool,
    on_change: Option<Rc<dyn Fn(String)>>,
    on_submit: Option<Rc<dyn Fn(String)>>,
    visual_transformation: Option<Rc<dyn repose_core::VisualTransformation>>,
    keyboard_type: repose_core::KeyboardType,
    capitalization: repose_core::KeyboardCapitalization,
    ime_action: repose_core::ImeAction,
    auto_correct_enabled: Option<bool>,
    spellcheck_enabled: Option<bool>,
    enabled: bool,
    read_only: bool,
    max_lines: Option<usize>,
    min_lines: usize,
    cursor_color: Option<Color>,
    on_text_layout: Option<Rc<dyn Fn(&repose_core::TextLayoutResult)>>,
    text_style: repose_core::TextStyle,
    keyboard_actions: repose_core::KeyboardActions,
    interaction_source: Option<repose_core::MutableInteractionSource>,
    focus_tracker: Option<Rc<Cell<bool>>>,
    line_limits: Option<repose_core::TextFieldLineLimits>,
    decoration_box: Option<Rc<dyn Fn(repose_core::View) -> repose_core::View>>,
    center_hint_when_empty: bool,
    hint_alpha: f32,
) -> View {
    let on_change = on_change.map(|cb| {
        Rc::new(move |text: String, _selection: std::ops::Range<usize>| cb(text))
            as Rc<dyn Fn(String, std::ops::Range<usize>)>
    });
    let mut modif = modifier.text_input(TextInputConfig {
        hint,
        multiline,
        on_change,
        on_submit,
        focus_tracker,
        value,
        visual_transformation,
        input_transformation: None,
        output_transformation: None,
        selection: None,
        keyboard_type,
        capitalization,
        ime_action,
        auto_correct_enabled,
        spellcheck_enabled,
        enabled,
        read_only,
        sensitive: matches!(
            keyboard_type,
            repose_core::KeyboardType::Password
                | repose_core::KeyboardType::NumberPassword
                | repose_core::KeyboardType::DecimalPassword
                | repose_core::KeyboardType::NumberPasswordSigned
                | repose_core::KeyboardType::DecimalPasswordSigned
        ),
        max_lines,
        min_lines,
        cursor_color,
        on_text_layout,
        text_style: Some(text_style),
        center_hint_when_empty,
        hint_alpha,
        center_content_vertically: false,
        keyboard_actions: Some(keyboard_actions),
        interaction_source: interaction_source.as_ref().map(|s| s.source()),
        line_limits,
        selection_color: None,
    });

    // `enabled=false` => not focusable and inert;
    // `read_only` keeps focus for selection/copy but blocks mutation.
    if !enabled {
        modif = modif.focusable(false).enabled(false);
    } else if read_only {
        modif = modif.focusable(true);
    }

    let inner = View::new(0, ViewKind::Box)
        .modifier(modif)
        .semantics(Semantics {
            role: Role::TextField,
            enabled,
            ..Default::default()
        });

    // Compose `decorationBox`: wrap the field node when provided.
    if let Some(decorate) = decoration_box {
        decorate(inner)
    } else {
        inner
    }
}

/// Ensure caret visibility for a TextFieldState inside a given rect (px).
/// Extracted from `repose-platform::tf_ensure_visible_in_rect` for better layering.
pub fn tf_ensure_visible_in_rect(state: &mut TextFieldState, inner_rect: repose_core::Rect) {
    use crate::textfield::{TF_PADDING_X, TextFieldMetrics};
    let metrics = TextFieldMetrics::default();
    let caret = state.caret_index();
    let (display, display_caret) = if let Some(transformation) = &state.visual_transformation {
        let annotated = repose_core::AnnotatedString::new(state.text.clone(), vec![]);
        let transformed = transformation.filter(&annotated);
        (
            transformed.text.text,
            transformed.offset_mapping.original_to_transformed(caret),
        )
    } else {
        (state.text.clone(), caret)
    };
    let measured = measure_text(&display, metrics.font_px, metrics.measure_config());
    let caret_x_px = measured
        .positions
        .get(byte_to_char_index(&measured, display_caret))
        .copied()
        .unwrap_or(0.0);
    state.ensure_caret_visible(
        caret_x_px,
        inner_rect.w - 2.0 * TF_PADDING_X.to_px().0,
        Dp(2.0).to_px().0,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_index_for_x_bytes_grapheme() {
        let t = "A👍🏽B";
        let font_px = 16.0; // in tests, exact px isn't important-boundaries are.
        let m = measure_text(t, font_px, TextMeasureConfig::default());
        for i in 0..m.byte_offsets.len() - 1 {
            let b = m.byte_offsets[i];
            let _ = &t[..b];
        }
    }

    #[test]
    fn content_width_uses_visual_extent() {
        let rtl = TextMetrics {
            positions: vec![30.0, 20.0, 0.0],
            byte_offsets: vec![0, 1, 2],
        };
        assert_eq!(rtl.content_width(), 30.0);
        let empty = TextMetrics {
            positions: Vec::new(),
            byte_offsets: Vec::new(),
        };
        assert_eq!(empty.content_width(), 0.0);
    }

    fn delete_op(
        index: usize,
        pre_text: &str,
        pre_selection: Range<usize>,
        post_selection: Range<usize>,
    ) -> TextUndoOp {
        TextUndoOp {
            index,
            pre_text: pre_text.to_string(),
            post_text: String::new(),
            pre_selection,
            post_selection,
            time: Instant::now(),
            can_merge: true,
        }
    }

    #[test]
    fn deletion_type_collapsed_post_selection_is_backspace() {
        // Backspace on "abc" with cursor at 3 deletes 'c', cursor moves to 2.
        let op = delete_op(2, "c", 3..3, 2..2);
        assert_eq!(op.deletion_type(), TextDeleteType::Start);
    }

    #[test]
    fn deletion_type_collapsed_post_selection_is_delete_forward() {
        // Delete-forward at cursor 3 removes 'c' but the cursor stays put.
        let op = delete_op(3, "c", 3..3, 3..3);
        assert_eq!(op.deletion_type(), TextDeleteType::End);
    }

    #[test]
    fn deletion_type_range_post_selection_is_not_by_user() {
        // A deletion that leaves an expanded post-selection is not a plain
        // backspace/delete-forward and must never merge (regression for the
        // old `!start == end` precedence bug which compared bitwise-not of start).
        let op = delete_op(2, "de", 2..4, 3..5);
        assert_eq!(op.deletion_type(), TextDeleteType::NotByUser);
    }

    #[test]
    fn backspace_ops_merge() {
        // "abc": cursor 3 -> 2 -> 1 via two backspaces merges into one "bc" delete.
        let a = delete_op(2, "c", 3..3, 2..2);
        let b = delete_op(1, "b", 2..2, 1..1);
        let merged = a
            .try_merge(&b)
            .expect("consecutive backspaces should merge");
        assert_eq!(merged.index, 1);
        assert_eq!(merged.pre_text, "bc");
    }

    #[test]
    fn selection_delete_does_not_merge_with_backspace() {
        // Selection-delete classifies as Inner, so it never merges with a
        // Start/End backspace-merge even back-to-back.
        let backspace = delete_op(2, "c", 3..3, 2..2);
        let selection = delete_op(2, "de", 2..4, 2..2);
        assert_eq!(selection.deletion_type(), TextDeleteType::Inner);
        assert!(backspace.try_merge(&selection).is_none());
    }

    /// Tapping a line must land on the byte under the finger, and putting the
    /// caret on a byte must report that byte's own line. Both directions share
    /// `locate_byte_in_ranges`, so a mistake there shows the caret snapping to
    /// a line's first or last letter.
    ///
    /// Asserts the raw line index from `caret_xy_for_byte_with_metrics` rather
    /// than re-deriving it from the y coordinate, so an off-by-one line or a
    /// caret drawn on the neighbouring line cannot pass.
    #[test]
    fn multiline_tap_and_caret_round_trip() {
        let m = TextFieldMetrics::default();
        let lh = m.line_height_px;
        for (text, wrap) in [
            ("hello world\nsecond line here\nthird", 1000.0),
            ("hello world\nsecond line here\nthird", 60.0),
            ("a\n\nb", 1000.0),
            ("one\n", 1000.0),
            ("日本語テスト二行目", 30.0),
            ("héllo wörld\nünicode", 1000.0),
        ] {
            let layout = layout_text_area_with_metrics(text, wrap, &m);
            for b in 0..=text.len() {
                if !text.is_char_boundary(b) {
                    continue;
                }
                let (x, y, line) = caret_xy_for_byte_with_metrics(text, wrap, b, &m);
                let Some(&(line_start, line_end)) = layout.ranges.get(line) else {
                    panic!("byte {b} of {text:?} reported absent line {line}");
                };
                assert!(
                    line_start <= b && b <= line_end,
                    "byte {b} of {text:?} reported line {line} [{line_start}..{line_end}]"
                );
                let got = index_for_xy_bytes_with_metrics(text, wrap, x + 0.5, y + lh * 0.5, &m);
                assert_eq!(got, b, "byte {b} of {text:?} at ({x}, {y}) tapped to {got}");
            }
        }
    }

    /// Wrapping drops line-edge whitespace, so those bytes belong to no line.
    /// Home and End must not drag the caret across them.
    #[test]
    fn home_end_never_move_caret_against_the_user() {
        let m = TextFieldMetrics::default();
        for text in ["ab \ncd", "ab  \ncd", "   indented line\nnext", "one\n"] {
            for wrap in [1000.0f32, 30.0] {
                let ranges = layout_text_area_with_metrics(text, wrap, &m).ranges;
                for b in 0..=text.len() {
                    let (line, _, _) = locate_byte_in_ranges(&ranges, b);
                    let (start, end) = ranges.get(line).copied().unwrap_or((b, b));
                    let to_end = line_home_end_with_metrics(text, wrap, b, true, &m);
                    let to_home = line_home_end_with_metrics(text, wrap, b, false, &m);
                    if start <= b && b <= end {
                        assert_eq!(to_end, end, "End from {b} in {text:?} wrap {wrap}");
                        assert_eq!(to_home, start, "Home from {b} in {text:?} wrap {wrap}");
                    } else {
                        assert_eq!(to_end, b, "End from gap byte {b} in {text:?} wrap {wrap}");
                        assert_eq!(to_home, b, "Home from gap byte {b} in {text:?} wrap {wrap}");
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod scroll_parity_tests {
    use super::*;

    /// Compose's `TextFieldScrollerPosition.update` coerces the offset into
    /// `0..maximum` where `maximum = textFieldSize - containerSize`. Repose must
    /// not scroll further past the end of the text than the text actually
    /// extends, or the field shows blank gutter after the last glyph.
    #[test]
    fn caret_scroll_target_is_clamped_to_content_extent() {
        let mut state = TextFieldState::default();
        state.text = "abc".into();
        state.selection = 3..3;

        // Drive it through the same public entry the runtime uses, so the
        // content-extent clamp is exercised, not just the raw setter.
        let mut metrics = super::TextFieldMetrics::default();
        metrics.font_px = 16.0;
        metrics.line_height_px = 20.0;
        state.set_inner_width(20.0);
        ensure_caret_visible_with_metrics(&mut state, false, &metrics);

        let content_w = measure_text("abc", metrics.font_px, metrics.measure_config())
            .positions
            .last()
            .copied()
            .unwrap_or(0.0);
        let maximum = (content_w - state.inner_width).max(0.0);
        assert!(
            state.scroll_target <= maximum + 0.01,
            "target {} overshoots maximum {} (content {})",
            state.scroll_target,
            maximum,
            content_w
        );
        assert!(
            state.scroll_offset <= maximum + 0.01,
            "live offset overshoots"
        );
        assert!(state.scroll_target >= -0.01, "target is negative");
    }

    /// Multiline vertical scrolling must also stay inside the content extent.
    #[test]
    fn vertical_scroll_target_is_clamped_to_content_extent() {
        let mut state = TextFieldState::default();
        state.text = "a\nb\nc\nd\ne".into();
        state.selection = 9..9;
        let mut metrics = super::TextFieldMetrics::default();
        metrics.font_px = 16.0;
        metrics.line_height_px = 20.0;
        state.set_inner_width(100.0);
        state.set_inner_height(30.0);

        ensure_caret_visible_with_metrics(&mut state, true, &metrics);

        let maximum = (100.0 - state.inner_height).max(0.0);
        assert!(
            state.scroll_target_y <= maximum + 0.01,
            "vertical target {} exceeds maximum {}",
            state.scroll_target_y,
            maximum
        );
        assert!(
            state.scroll_offset_y <= maximum + 0.01,
            "live y offset overshoots"
        );
        assert!(
            state.scroll_target_y >= -0.01,
            "vertical target is negative"
        );
    }
}

#[cfg(test)]
mod tap_parity_tests {
    use super::*;

    /// Compose's `distanceIsTolerable` uses `viewConfiguration.pointerSlop`,
    /// which scales with density. A fixed physical-pixel slop makes
    /// double-tap-to-select-word tighter than Compose on HiDPI displays, where
    /// the same logical finger travel covers more physical pixels.
    #[test]
    fn double_tap_slop_scales_with_density() {
        let mut state = TextFieldState::default();
        state.text = "hello world".into();
        state.selection = 0..0;

        // Two taps 14 physical px apart. On a 1x display that is inside the
        // 18dp slop, so it is a double tap either way.
        let one_x = 18.0 * 1.0;
        state.handle_pointer_down(0, (10.0, 10.0), false, one_x);
        state.handle_pointer_down(3, (24.0, 10.0), false, one_x);
        assert_eq!(state.tap_count, 2, "1x: 14px apart is within slop");

        // The same 14 physical px on a 2x display: Compose's slop is now 36px,
        // so it must still count. A hardcoded 12px slop would reject it.
        let mut hidpi = TextFieldState::default();
        hidpi.text = "hello world".into();
        hidpi.selection = 0..0;
        let two_x = 18.0 * 2.0;
        hidpi.handle_pointer_down(0, (10.0, 10.0), false, two_x);
        hidpi.handle_pointer_down(3, (24.0, 10.0), false, two_x);
        assert_eq!(
            hidpi.tap_count, 2,
            "2x: 14px apart is well inside the scaled slop of {two_x}px"
        );
        assert!(
            hidpi.selection.start < hidpi.selection.end,
            "a double tap must select the word, not just count"
        );
    }

    #[test]
    fn tap_slop_scales_with_density() {
        assert_eq!(tap_slop_px(1.0), TAP_SLOP_DP);
        assert_eq!(tap_slop_px(2.0), TAP_SLOP_DP * 2.0);
        assert_eq!(tap_slop_px(2.5), TAP_SLOP_DP * 2.5);
        // Degenerate scales fall back to 1x rather than collapsing the slop.
        assert_eq!(tap_slop_px(0.0), TAP_SLOP_DP);
        assert_eq!(tap_slop_px(f32::NAN), TAP_SLOP_DP);
    }
}
