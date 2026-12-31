#![allow(non_snake_case)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use repose_core::*;
use repose_ui::{
    BasicTextField, Box, Column, Row, Text, TextFieldConfig as BasicTextFieldConfig,
    TextFieldState, TextStyle, ViewExt, ZStack,
    anim::{animate_color, animate_f32},
    textfield::{TextFieldMetrics, TextMeasureConfig, measure_text},
};

use super::l10n::{self, MaterialString};
use super::*;

static OTF_COUNTER: AtomicU64 = AtomicU64::new(0);
static OTFS_COUNTER: AtomicU64 = AtomicU64::new(0);
static TF_COUNTER: AtomicU64 = AtomicU64::new(0);

fn label_metrics(progress: f32) -> (Sp, Dp, TextMeasureConfig) {
    let typography = theme().typography;
    let size = Sp(typography.body_large.font_size.0
        + (typography.body_small.font_size.0 - typography.body_large.font_size.0) * progress);
    let style = locals::text_style().unwrap_or_default();
    let config = TextMeasureConfig {
        font_family: locals::font_family_default().or(Some("sans-serif")),
        font_weight: style.font_weight.unwrap_or(400),
        font_style: style.font_style.unwrap_or(0),
        letter_spacing: style.letter_spacing.to_px().0,
        font_variation_settings: style.font_variation_settings.clone(),
    };
    let height = TextFieldMetrics::line_height_for_font(
        size.to_px().0,
        Sp(24.0 - 8.0 * progress).to_px().0,
        config.font_family,
        config.font_weight,
    );
    (size, Px(height).to_dp(), config)
}

fn field_affixes(
    key: &str,
    visible: bool,
    prefix: Option<&str>,
    suffix: Option<&str>,
    colors: (Color, Color),
) -> (View, View) {
    let alpha = animate_f32(
        format!("{key}:affix"),
        if visible { 1.0 } else { 0.0 },
        theme().motion.fast_effects,
    )
    .clamp(0.0, 1.0);
    // The gap between an affix and the text is on the text side, which
    // mirrors with the row in RTL.
    let rtl = locals::text_direction() == locals::TextDirection::Rtl;
    let affix = |text: Option<&str>, color: Color, left: Dp, right: Dp| {
        let Some(text) = text.filter(|_| alpha > 0.0) else {
            return Box(Modifier::new());
        };
        Text(text.to_owned())
            .color(color)
            .size(theme().typography.body_large)
            .line_height(Sp(24.0))
            .single_line()
            .modifier(Modifier::new().alpha(alpha).padding_values(PaddingValues {
                left: if rtl { right } else { left },
                right: if rtl { left } else { right },
                ..Default::default()
            }))
    };
    (
        affix(prefix, colors.0, Dp::ZERO, Dp(2.0)),
        affix(suffix, colors.1, Dp(2.0), Dp::ZERO),
    )
}

fn resolved_field_text_color(
    colors: &Option<TextFieldColors>,
    enabled: bool,
    is_error: bool,
    focused: bool,
    value_empty: bool,
) -> Color {
    let th = theme();
    if value_empty {
        colors
            .as_ref()
            .map(|c| c.placeholder_color(enabled, is_error, focused))
            .unwrap_or(if enabled {
                th.on_surface_variant
            } else {
                th.on_surface.with_alpha_f32(0.38)
            })
    } else {
        colors
            .as_ref()
            .map(|c| c.text_color(enabled, is_error, focused))
            .unwrap_or(if enabled {
                th.on_surface
            } else {
                th.on_surface.with_alpha_f32(0.38)
            })
    }
}

fn resolved_cursor_color(colors: &Option<TextFieldColors>, is_error: bool) -> Color {
    colors
        .as_ref()
        .map(|c| c.cursor_color(is_error))
        .unwrap_or(if is_error {
            theme().error
        } else {
            theme().primary
        })
}

#[derive(Clone, Copy, PartialEq)]
enum PlaceholderPhase {
    Focused,
    UnfocusedEmpty,
    UnfocusedNotEmpty,
}

fn placeholder_alpha(anim_key: &str, focused: bool, value_empty: bool, has_label: bool) -> f32 {
    let phase = if focused {
        PlaceholderPhase::Focused
    } else if value_empty {
        PlaceholderPhase::UnfocusedEmpty
    } else {
        PlaceholderPhase::UnfocusedNotEmpty
    };
    // Latch the transition spec until the next phase change: recomputing it
    // every frame would swap the easing in the middle of the animation.
    let remembered = remember_with_key(format!("{anim_key}:placeholder_phase"), || {
        std::cell::RefCell::new((None::<PlaceholderPhase>, theme().motion.fast_effects))
    });
    let spec = {
        let mut rm = remembered.borrow_mut();
        if rm.0 != Some(phase) {
            rm.1 = match (rm.0, phase) {
                (Some(PlaceholderPhase::Focused), PlaceholderPhase::UnfocusedEmpty) => {
                    theme().motion.fast_effects
                }
                (Some(PlaceholderPhase::UnfocusedEmpty), PlaceholderPhase::Focused) => {
                    theme().motion.slow_effects
                }
                (Some(PlaceholderPhase::UnfocusedNotEmpty), PlaceholderPhase::UnfocusedEmpty) => {
                    theme().motion.slow_effects
                }
                _ => theme().motion.fast_effects,
            };
            rm.0 = Some(phase);
        }
        rm.1
    };
    let target = match phase {
        PlaceholderPhase::Focused => 1.0,
        PlaceholderPhase::UnfocusedEmpty => {
            if has_label {
                0.0
            } else {
                1.0
            }
        }
        PlaceholderPhase::UnfocusedNotEmpty => 0.0,
    };
    animate_f32(format!("{anim_key}:placeholder"), target, spec)
}

const TEXT_FIELD_PADDING: Dp = Dp(16.0);
const TEXT_FIELD_ICON_PADDING: Dp = Dp(2.0);
const TEXT_FIELD_ICON_SLOT: Dp = IconButtonDefaults::MIN_INTERACTIVE_SIZE;

fn text_field_icon(color: Color, icon: Option<View>) -> View {
    let Some(icon) = icon else {
        return Box(Modifier::new());
    };
    Box(Modifier::new()
        .min_width(TEXT_FIELD_ICON_SLOT)
        .align_self_center()
        .align_items(AlignItems::CENTER)
        .justify_content(JustifyContent::CENTER))
    .child(repose_ui::tint_content(icon, color))
}

fn text_field_side_padding(has_icon: bool) -> Dp {
    if has_icon {
        TEXT_FIELD_ICON_PADDING
    } else {
        TEXT_FIELD_PADDING
    }
}

fn accessible_value(
    value: &str,
    visual_transformation: Option<&Rc<dyn VisualTransformation>>,
) -> Option<String> {
    Some(match visual_transformation {
        Some(transformation) => {
            transformation
                .filter(&AnnotatedString::new(value.to_string(), vec![]))
                .text
                .text
        }
        None => value.to_string(),
    })
}

/// Color slots for text fields -> matches Compose Material3 `TextFieldColors`.
/// All 42 color fields (focused/unfocused/disabled/error variants of each slot).
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct TextFieldColors {
    pub focused_text_color: Color,
    pub unfocused_text_color: Color,
    pub disabled_text_color: Color,
    pub error_text_color: Color,
    pub focused_container_color: Color,
    pub unfocused_container_color: Color,
    pub disabled_container_color: Color,
    pub error_container_color: Color,
    pub cursor_color: Color,
    pub error_cursor_color: Color,
    pub focused_indicator_color: Color,
    pub unfocused_indicator_color: Color,
    pub disabled_indicator_color: Color,
    pub error_indicator_color: Color,
    pub focused_leading_icon_color: Color,
    pub unfocused_leading_icon_color: Color,
    pub disabled_leading_icon_color: Color,
    pub error_leading_icon_color: Color,
    pub focused_trailing_icon_color: Color,
    pub unfocused_trailing_icon_color: Color,
    pub disabled_trailing_icon_color: Color,
    pub error_trailing_icon_color: Color,
    pub focused_label_color: Color,
    pub unfocused_label_color: Color,
    pub disabled_label_color: Color,
    pub error_label_color: Color,
    pub focused_placeholder_color: Color,
    pub unfocused_placeholder_color: Color,
    pub disabled_placeholder_color: Color,
    pub error_placeholder_color: Color,
    pub focused_supporting_text_color: Color,
    pub unfocused_supporting_text_color: Color,
    pub disabled_supporting_text_color: Color,
    pub error_supporting_text_color: Color,
    pub focused_prefix_color: Color,
    pub unfocused_prefix_color: Color,
    pub disabled_prefix_color: Color,
    pub error_prefix_color: Color,
    pub focused_suffix_color: Color,
    pub unfocused_suffix_color: Color,
    pub disabled_suffix_color: Color,
    pub error_suffix_color: Color,
    /// Text selection highlight/handle colors override.
    pub text_selection_colors: Option<repose_core::locals::TextSelectionColors>,
}

#[allow(dead_code)]
impl TextFieldColors {
    pub fn text_color(&self, enabled: bool, is_error: bool, focused: bool) -> Color {
        if !enabled {
            self.disabled_text_color
        } else if is_error {
            self.error_text_color
        } else if focused {
            self.focused_text_color
        } else {
            self.unfocused_text_color
        }
    }
    pub fn container_color(&self, enabled: bool, is_error: bool, focused: bool) -> Color {
        if !enabled {
            self.disabled_container_color
        } else if is_error {
            self.error_container_color
        } else if focused {
            self.focused_container_color
        } else {
            self.unfocused_container_color
        }
    }
    pub fn cursor_color(&self, is_error: bool) -> Color {
        if is_error {
            self.error_cursor_color
        } else {
            self.cursor_color
        }
    }
    pub fn indicator_color(&self, enabled: bool, is_error: bool, focused: bool) -> Color {
        if !enabled {
            self.disabled_indicator_color
        } else if is_error {
            self.error_indicator_color
        } else if focused {
            self.focused_indicator_color
        } else {
            self.unfocused_indicator_color
        }
    }
    pub fn leading_icon_color(&self, enabled: bool, is_error: bool, focused: bool) -> Color {
        if !enabled {
            self.disabled_leading_icon_color
        } else if is_error {
            self.error_leading_icon_color
        } else if focused {
            self.focused_leading_icon_color
        } else {
            self.unfocused_leading_icon_color
        }
    }
    pub fn trailing_icon_color(&self, enabled: bool, is_error: bool, focused: bool) -> Color {
        if !enabled {
            self.disabled_trailing_icon_color
        } else if is_error {
            self.error_trailing_icon_color
        } else if focused {
            self.focused_trailing_icon_color
        } else {
            self.unfocused_trailing_icon_color
        }
    }
    pub fn label_color(&self, enabled: bool, is_error: bool, focused: bool) -> Color {
        if !enabled {
            self.disabled_label_color
        } else if is_error {
            self.error_label_color
        } else if focused {
            self.focused_label_color
        } else {
            self.unfocused_label_color
        }
    }
    pub fn placeholder_color(&self, enabled: bool, is_error: bool, focused: bool) -> Color {
        if !enabled {
            self.disabled_placeholder_color
        } else if is_error {
            self.error_placeholder_color
        } else if focused {
            self.focused_placeholder_color
        } else {
            self.unfocused_placeholder_color
        }
    }
    pub fn supporting_text_color(&self, enabled: bool, is_error: bool, focused: bool) -> Color {
        if !enabled {
            self.disabled_supporting_text_color
        } else if is_error {
            self.error_supporting_text_color
        } else if focused {
            self.focused_supporting_text_color
        } else {
            self.unfocused_supporting_text_color
        }
    }
    pub fn prefix_color(&self, enabled: bool, is_error: bool, focused: bool) -> Color {
        if !enabled {
            self.disabled_prefix_color
        } else if is_error {
            self.error_prefix_color
        } else if focused {
            self.focused_prefix_color
        } else {
            self.unfocused_prefix_color
        }
    }
    pub fn suffix_color(&self, enabled: bool, is_error: bool, focused: bool) -> Color {
        if !enabled {
            self.disabled_suffix_color
        } else if is_error {
            self.error_suffix_color
        } else if focused {
            self.focused_suffix_color
        } else {
            self.unfocused_suffix_color
        }
    }
}

/// Defaults for text field colors.
pub struct TextFieldDefaults;

impl TextFieldDefaults {
    /// Default minimum height for a filled TextField (56dp matches M3 spec).
    pub const MIN_HEIGHT: Dp = Dp(56.0);
    /// Default minimum width for a filled TextField (280dp matches M3 spec).
    pub const MIN_WIDTH: Dp = Dp(280.0);

    pub fn colors() -> TextFieldColors {
        let th = theme();
        TextFieldColors {
            focused_text_color: th.on_surface,
            unfocused_text_color: th.on_surface,
            disabled_text_color: th.on_surface.with_alpha_f32(0.38),
            error_text_color: th.on_surface,
            focused_container_color: th.surface_container_highest,
            unfocused_container_color: th.surface_container_highest,
            disabled_container_color: th.on_surface.with_alpha_f32(0.04),
            error_container_color: th.surface_container_highest,
            cursor_color: th.primary,
            error_cursor_color: th.error,
            focused_indicator_color: th.primary,
            unfocused_indicator_color: th.on_surface_variant,
            disabled_indicator_color: th.on_surface.with_alpha_f32(0.38),
            error_indicator_color: th.error,
            focused_leading_icon_color: th.on_surface_variant,
            unfocused_leading_icon_color: th.on_surface_variant,
            disabled_leading_icon_color: th.on_surface_variant.with_alpha_f32(0.38),
            error_leading_icon_color: th.on_surface_variant,
            focused_trailing_icon_color: th.on_surface_variant,
            unfocused_trailing_icon_color: th.on_surface_variant,
            disabled_trailing_icon_color: th.on_surface.with_alpha_f32(0.38),
            error_trailing_icon_color: th.error,
            focused_label_color: th.primary,
            unfocused_label_color: th.on_surface_variant,
            disabled_label_color: th.on_surface.with_alpha_f32(0.38),
            error_label_color: th.error,
            focused_placeholder_color: th.on_surface_variant,
            unfocused_placeholder_color: th.on_surface_variant,
            disabled_placeholder_color: th.on_surface.with_alpha_f32(0.38),
            error_placeholder_color: th.on_surface_variant,
            focused_supporting_text_color: th.on_surface_variant,
            unfocused_supporting_text_color: th.on_surface_variant,
            disabled_supporting_text_color: th.on_surface.with_alpha_f32(0.38),
            error_supporting_text_color: th.error,
            focused_prefix_color: th.on_surface_variant,
            unfocused_prefix_color: th.on_surface_variant,
            disabled_prefix_color: th.on_surface_variant.with_alpha_f32(0.38),
            error_prefix_color: th.on_surface_variant,
            focused_suffix_color: th.on_surface_variant,
            unfocused_suffix_color: th.on_surface_variant,
            disabled_suffix_color: th.on_surface_variant.with_alpha_f32(0.38),
            error_suffix_color: th.on_surface_variant,
            text_selection_colors: None,
        }
    }
}

fn field_change_handler(
    on_text: impl Fn(String) + 'static,
    on_value: Option<Rc<dyn Fn(String, std::ops::Range<usize>)>>,
) -> Rc<dyn Fn(String, std::ops::Range<usize>)> {
    Rc::new(move |text, selection| {
        if let Some(callback) = &on_value {
            callback(text.clone(), selection);
        }
        on_text(text);
    })
}

fn text_field_line_limits(
    single_line: bool,
    min_lines: usize,
    max_lines: usize,
) -> TextFieldLineLimits {
    if single_line {
        TextFieldLineLimits::SingleLine
    } else {
        let min_lines = min_lines.max(1);
        TextFieldLineLimits::MultiLine {
            min_height_in_lines: min_lines,
            max_height_in_lines: max_lines.max(min_lines),
        }
    }
}

/// Where the floating label sits relative to the field
/// (Compose `InputFieldLabelPosition`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LabelPosition {
    /// On the container edge, animating in and out.
    #[default]
    Attached,
    /// Always floated above the input.
    AlwaysMinimized,
    /// Above the container, in layout, instead of floating in it
    /// (Compose `TextFieldLabelPosition.Above`).
    Above,
}

/// Horizontal alignment of the floating label
/// (Compose `InputFieldLabelPosition` alignment).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LabelAlignment {
    #[default]
    Start,
    Center,
    End,
}

/// Configuration for an `OutlinedTextField`.
#[derive(Clone)]
pub struct OutlinedTextFieldConfig {
    /// Floating label shown above the input when the field has text or is focused.
    /// When set, this acts as the visual placeholder (the TextField's own placeholder
    /// is suppressed). When the label floats, it animates to the top border.
    pub label: Option<String>,
    /// Arbitrary label content, used instead of `label` when set.
    pub label_view: Option<View>,
    /// Placeholder text shown inside the TextField when empty and unfocused.
    /// Only shown when `label` is `None`. When a label is present the label
    /// itself serves as the visual placeholder.
    pub placeholder: Option<String>,
    pub shape_radius: Option<Dp>,
    /// Icon displayed at the start of the input.
    pub leading_icon: Option<View>,
    /// Icon displayed at the end of the input.
    pub trailing_icon: Option<View>,
    /// If true, Enter submits. If false, Enter inserts a newline.
    pub single_line: bool,
    pub min_lines: usize,
    pub max_lines: usize,
    /// If true, border and label color switch to error color.
    pub is_error: bool,
    /// If false, input is visually disabled and `on_value_change` won't fire.
    pub enabled: bool,
    /// If true, the field can be focused and text selected/copied but not modified.
    pub read_only: bool,
    pub sensitive: bool,
    /// Transforms the displayed text without changing the underlying value
    /// (e.g. password masking). Passed through to the lower-level text field.
    pub visual_transformation: Option<Rc<dyn VisualTransformation>>,
    /// Obfuscation mode used by `SecureTextField`/`OutlinedSecureTextField`.
    pub text_obfuscation_mode: TextObfuscationMode,
    /// Supporting text shown below the field.
    pub supporting_text: Option<String>,
    /// Static text prefix inside the field, before the input.
    pub prefix: Option<String>,
    /// Static text suffix inside the field, after the input.
    pub suffix: Option<String>,
    /// Called when the user presses Enter on a single-line field.
    pub on_submit: Option<Rc<dyn Fn(String)>>,
    /// Software keyboard options (Compose `keyboardOptions`): keyboard type,
    /// capitalization, IME action, auto-correct and spellcheck hints.
    pub keyboard_options: KeyboardOptions,
    /// Per-IME-action callbacks (Compose `keyboardActions`).
    pub keyboard_actions: Option<KeyboardActions>,
    /// Transform text before it is applied (Compose `InputTransformation`).
    pub input_transformation: Option<Rc<dyn InputTransformation>>,
    /// Transform text for display only (Compose `OutputTransformation`).
    pub output_transformation: Option<Rc<dyn OutputTransformation>>,
    /// Override the line limits derived from `single_line`/`min_lines`/`max_lines`.
    pub line_limits: Option<TextFieldLineLimits>,
    /// Wraps the input row (Compose `decorationBox`).
    pub decoration_box: Option<Rc<dyn Fn(View) -> View>>,
    /// Controlled selection in byte offsets (Compose `TextFieldValue.selection`).
    pub selection: Option<std::ops::Range<usize>>,
    /// Reports edits with the resulting caret/selection (Compose
    /// `onValueChange(TextFieldValue)`); used by the [`TextFieldValue`]
    /// overloads.
    pub on_value_change: Option<Rc<dyn Fn(String, std::ops::Range<usize>)>>,
    /// Arbitrary supporting-text content, used instead of `supporting_text`
    /// (Compose's `supportingText` slot).
    pub supporting_text_view: Option<View>,
    /// Arbitrary prefix content, used instead of `prefix` (Compose's
    /// `prefix` slot).
    pub prefix_view: Option<View>,
    /// Arbitrary suffix content, used instead of `suffix` (Compose's
    /// `suffix` slot).
    pub suffix_view: Option<View>,
    /// Arbitrary placeholder content, drawn over the input while it is empty
    /// (Compose's `placeholder` slot).
    pub placeholder_view: Option<View>,
    /// Resting position of the label (Compose `labelPosition`).
    pub label_position: LabelPosition,
    /// Hoisted interaction source for the field's hover/press/focus.
    pub interaction_source: Option<MutableInteractionSource>,
    /// Horizontal alignment of the label while it rests inside the field
    /// (Compose `expandedAlignment`).
    pub label_alignment: LabelAlignment,
    /// Horizontal alignment once the label has floated to the border
    /// (Compose `minimizedAlignment`).
    pub minimized_label_alignment: LabelAlignment,
    /// Overrides the input text style (family, weight, line height...).
    pub text_style: Option<repose_core::TextStyle>,
    /// Colors for all text field UI elements.
    pub colors: Option<TextFieldColors>,
    /// Optional external focus tracker. When `None`, an internal focus tracker
    /// is created (keyed by label). Pass a tracker to synchronize focus state
    /// (e.g. to avoid overriding external text while the user is editing).
    pub focus_tracker: Option<Rc<Cell<bool>>>,
    /// Center the placeholder while the field is empty and unfocused, like
    /// Compose Material3's single-line `OutlinedTextField`.
    pub center_placeholder_when_empty: bool,
    /// Vertically center text and placeholder together when the content fits.
    pub center_content_vertically: bool,
}

impl Default for OutlinedTextFieldConfig {
    fn default() -> Self {
        Self {
            label: None,
            label_view: None,
            placeholder: None,
            shape_radius: None,
            leading_icon: None,
            trailing_icon: None,
            single_line: false,
            min_lines: 1,
            max_lines: usize::MAX,
            is_error: false,
            enabled: true,
            read_only: false,
            sensitive: false,
            visual_transformation: None,
            text_obfuscation_mode: TextObfuscationMode::default(),
            supporting_text: None,
            prefix: None,
            suffix: None,
            on_submit: None,
            keyboard_options: KeyboardOptions::DEFAULT,
            keyboard_actions: None,
            input_transformation: None,
            output_transformation: None,
            line_limits: None,
            decoration_box: None,
            selection: None,
            on_value_change: None,
            supporting_text_view: None,
            prefix_view: None,
            suffix_view: None,
            placeholder_view: None,
            label_position: LabelPosition::Attached,
            interaction_source: None,
            label_alignment: LabelAlignment::Start,
            minimized_label_alignment: LabelAlignment::Start,
            text_style: None,
            colors: None,
            focus_tracker: None,
            center_placeholder_when_empty: false,
            center_content_vertically: false,
        }
    }
}

/// M3 Outlined Text Field with floating label, leading/trailing icons, and error state.
///
/// The label floats up when `value` is non-empty or when the field is focused.
/// Focus state comes from the persistent `focus_tracker`, which paint updates
/// on the frame the field gains/loses focus (one-frame delay on tap-to-float).
///
/// # Example
/// ```ignore
/// let text = remember(|| signal(String::new()));
/// OutlinedTextField(
///     Modifier::new().fill_max_width().padding(Dp(16.0)),
///     text.get(),
///     { let t = text.clone(); move |v| t.set(v) },
///     OutlinedTextFieldConfig {
///         label: Some("Email".into()),
///         placeholder: Some("user@example.com".into()),
///         ..Default::default()
///     },
/// );
/// ```
pub fn OutlinedTextField(
    mut modifier: Modifier,
    value: String,
    on_value_change: impl Fn(String) + 'static,
    config: OutlinedTextFieldConfig,
) -> View {
    let label_str: Option<Rc<str>> = config.label.clone().map(Rc::from);
    let label_view = config.label_view.clone();
    let has_label = label_str.is_some() || label_view.is_some();

    // Unique stable animation key (label text collides when two fields share a label)
    let id = *remember_auto("otf-id", || OTF_COUNTER.fetch_add(1, Ordering::Relaxed));
    let anim_key = format!("otf_{id}");

    // Persistent focus tracker - set by layout/paint when this field is focused,
    // read here on the next frame. This gives a one-frame delay on tap-to-float,
    // which is negligible at 60fps. An external tracker takes precedence.
    let focus_tracker: Rc<Cell<bool>> = match config.focus_tracker.clone() {
        Some(ft) => ft,
        None => remember_with_key(format!("otf_focus_{}", anim_key), || Cell::new(false)),
    };
    let is_focused = focus_tracker.get();
    let should_float = !value.is_empty() || is_focused;
    let float_t = if config.label_position == LabelPosition::AlwaysMinimized {
        1.0
    } else {
        animate_f32(
            anim_key.clone(),
            if should_float { 1.0 } else { 0.0 },
            theme().motion.fast_spatial,
        )
    };

    let tf_placeholder = config.placeholder.clone().unwrap_or_default();

    let mut input_modifier = Modifier::new().flex_grow(1.0).min_width(Dp::ZERO);
    input_modifier.focus_requester = modifier.focus_requester.take();
    let limits = text_field_line_limits(config.single_line, config.min_lines, config.max_lines);
    let (limits_min, limits_max) = match limits {
        TextFieldLineLimits::SingleLine => (1, 1),
        TextFieldLineLimits::MultiLine {
            min_height_in_lines,
            max_height_in_lines,
        } => (min_height_in_lines, max_height_in_lines),
    };
    let mut ti_config = TextInputConfig {
        hint: tf_placeholder,
        multiline: !config.single_line,
        line_limits: config.line_limits.or(Some(limits)),
        selection: config.selection.clone(),
        min_lines: limits_min,
        max_lines: Some(limits_max),
        on_change: Some(field_change_handler(
            on_value_change,
            config.on_value_change.clone(),
        )),
        on_submit: config.on_submit.clone().map(|f| {
            let f = f.clone();
            Rc::new(move |s| f(s)) as Rc<dyn Fn(String)>
        }),
        keyboard_type: config.keyboard_options.keyboard_type,
        capitalization: config.keyboard_options.capitalization,
        ime_action: config.keyboard_options.ime_action,
        auto_correct_enabled: config.keyboard_options.auto_correct_enabled,
        spellcheck_enabled: config.keyboard_options.spellcheck_enabled,
        keyboard_actions: config.keyboard_actions.clone(),
        focus_tracker: Some(focus_tracker),
        value: value.clone(),
        center_hint_when_empty: config.center_placeholder_when_empty,
        hint_alpha: placeholder_alpha(&anim_key, is_focused, value.is_empty(), has_label),
        center_content_vertically: config.center_content_vertically,
        visual_transformation: config.visual_transformation.clone(),
        enabled: config.enabled,
        read_only: config.read_only,
        sensitive: config.sensitive,
        cursor_color: Some(resolved_cursor_color(&config.colors, config.is_error)),
        selection_color: Some(
            config
                .colors
                .as_ref()
                .and_then(|c| c.text_selection_colors)
                .unwrap_or_else(repose_core::locals::text_selection_colors)
                .background,
        ),
        text_style: Some(repose_core::TextStyle {
            color: Some(resolved_field_text_color(
                &config.colors,
                config.enabled,
                config.is_error,
                is_focused,
                value.is_empty(),
            )),
            ..config.text_style.clone().unwrap_or_default()
        }),
        interaction_source: config.interaction_source.as_ref().map(|s| s.source()),
        ..Default::default()
    };
    ti_config.input_transformation = config.input_transformation.clone();
    ti_config.output_transformation = config.output_transformation.clone();
    repose_ui::textfield::prepare_text_input_transforms(&mut ti_config);
    let text_input = View::new(0, ViewKind::Box)
        .modifier(input_modifier.text_input(ti_config))
        .semantics(Semantics {
            role: Role::TextField,
            label: config
                .label
                .clone()
                .or_else(|| config.supporting_text.clone()),
            enabled: config.enabled,
            value: accessible_value(&value, config.visual_transformation.as_ref()),
            error: config
                .is_error
                .then(|| l10n::get(MaterialString::DefaultErrorMessage)),
            ..Default::default()
        });

    outlined_field_decoration(
        modifier,
        anim_key,
        label_str,
        &config,
        is_focused,
        !value.is_empty(),
        float_t,
        text_input,
    )
}

/// State-based M3 Outlined Text Field.
/// Text plus selection and IME composition (Compose `TextFieldValue`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextFieldValue {
    pub text: String,
    /// Selected byte range; a collapsed range is the caret.
    pub selection: std::ops::Range<usize>,
    /// IME preedit range, when composing.
    pub composition: Option<std::ops::Range<usize>>,
}

impl TextFieldValue {
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let end = text.len();
        Self {
            text,
            selection: end..end,
            composition: None,
        }
    }

    pub fn with_selection(mut self, selection: std::ops::Range<usize>) -> Self {
        self.selection = selection;
        self
    }

    pub fn with_composition(mut self, composition: Option<std::ops::Range<usize>>) -> Self {
        self.composition = composition;
        self
    }

    pub fn is_collapsed(&self) -> bool {
        self.selection.is_empty()
    }

    pub fn selected_text(&self) -> &str {
        self.text.get(self.selection.clone()).unwrap_or("")
    }

    fn clamp(&self) -> Self {
        let len = self.text.len();
        let clamp = |i: usize| i.min(len);
        Self {
            text: self.text.clone(),
            selection: clamp(self.selection.start)..clamp(self.selection.end),
            composition: self
                .composition
                .as_ref()
                .map(|c| clamp(c.start)..clamp(c.end)),
        }
    }
}

/// [`OutlinedTextField`] driven by a [`TextFieldValue`]: the value's text is
/// the field content, its selection is applied as the controlled selection,
/// and the change callback reports the next value, selection included
/// (Compose `OutlinedTextField(value: TextFieldValue, onValueChange)`).
pub fn OutlinedTextFieldValue(
    modifier: Modifier,
    value: TextFieldValue,
    on_value_change: impl Fn(TextFieldValue) + 'static,
    config: OutlinedTextFieldConfig,
) -> View {
    let selection = value.selection.clone();
    OutlinedTextField(
        modifier,
        value.text,
        |_| {},
        OutlinedTextFieldConfig {
            selection: Some(selection),
            on_value_change: Some(Rc::new(move |text, selection| {
                on_value_change(TextFieldValue {
                    text,
                    selection,
                    composition: None,
                })
            })),
            ..config
        },
    )
}

/// [`TextField`] driven by a [`TextFieldValue`] (the filled variant of
/// [`OutlinedTextFieldValue`]).
pub fn FilledTextFieldValue(
    modifier: Modifier,
    value: TextFieldValue,
    on_value_change: impl Fn(TextFieldValue) + 'static,
    config: TextFieldConfig,
) -> View {
    let selection = value.selection.clone();
    TextField(
        modifier,
        value.text,
        |_| {},
        TextFieldConfig {
            selection: Some(selection),
            on_value_change: Some(Rc::new(move |text, selection| {
                on_value_change(TextFieldValue {
                    text,
                    selection,
                    composition: None,
                })
            })),
            ..config
        },
    )
}

/// [`OutlinedTextFieldState`] with a [`TextFieldValue`]: the caller-owned
/// state receives the text, selection and composition before layout.
pub fn OutlinedTextFieldValueState(
    modifier: Modifier,
    state: Rc<RefCell<TextFieldState>>,
    value: TextFieldValue,
    on_value_change: impl Fn(String) + 'static,
    config: OutlinedTextFieldConfig,
) -> View {
    let value = value.clamp();
    {
        let mut st = state.borrow_mut();
        st.apply_controlled_value_and_selection(&value.text, Some(value.selection.clone()));
        st.composition = value.composition.clone();
    }
    OutlinedTextFieldState(modifier, state, on_value_change, config)
}

pub fn OutlinedTextFieldState(
    mut modifier: Modifier,
    state: Rc<RefCell<TextFieldState>>,
    on_value_change: impl Fn(String) + 'static,
    config: OutlinedTextFieldConfig,
) -> View {
    let label_str: Option<Rc<str>> = config.label.clone().map(Rc::from);
    let label_view = config.label_view.clone();
    let has_label = label_str.is_some() || label_view.is_some();

    // Unique stable animation key (label text collides when two fields share a label)
    let id = *remember_auto("otfs-id", || OTFS_COUNTER.fetch_add(1, Ordering::Relaxed));
    let anim_key = format!("otfs_{id}");

    let focus_tracker: Rc<Cell<bool>> = match config.focus_tracker.clone() {
        Some(ft) => ft,
        None => remember_with_key(format!("otf_focus_{}", anim_key), || Cell::new(false)),
    };
    let is_focused = focus_tracker.get();
    let has_content = !state.borrow().text.is_empty();
    let should_float = has_content || is_focused;
    let float_t = if config.label_position == LabelPosition::AlwaysMinimized {
        1.0
    } else {
        animate_f32(
            anim_key.clone(),
            if should_float { 1.0 } else { 0.0 },
            theme().motion.fast_spatial,
        )
    };

    let tf_placeholder = config.placeholder.clone().unwrap_or_default();

    let text_value = state.borrow().text.clone();
    let semantic_value = accessible_value(&text_value, config.visual_transformation.as_ref());
    let mut input_modifier = Modifier::new().flex_grow(1.0).min_width(Dp::ZERO);
    input_modifier.focus_requester = modifier.focus_requester.take();
    let mut text_input = BasicTextField(
        state,
        input_modifier,
        tf_placeholder,
        BasicTextFieldConfig {
            secure: config.sensitive,
            center_hint_when_empty: config.center_placeholder_when_empty,
            text_style: repose_core::TextStyle {
                color: Some(resolved_field_text_color(
                    &config.colors,
                    config.enabled,
                    config.is_error,
                    is_focused,
                    text_value.is_empty(),
                )),
                ..config.text_style.clone().unwrap_or_default()
            },
            cursor_brush: Some(repose_core::Brush::Solid(resolved_cursor_color(
                &config.colors,
                config.is_error,
            ))),
            hint_alpha: placeholder_alpha(&anim_key, is_focused, text_value.is_empty(), has_label),
            line_limits: config.line_limits.unwrap_or_else(|| {
                text_field_line_limits(config.single_line, config.min_lines, config.max_lines)
            }),
            on_change: Some(Rc::new(on_value_change)),
            on_submit: config.on_submit.clone(),
            keyboard_options: config.keyboard_options.clone(),
            input_transformation: config.input_transformation.clone(),
            output_transformation: config.output_transformation.clone(),
            interaction_source: config.interaction_source.clone(),
            focus_tracker: Some(focus_tracker),
            enabled: config.enabled,
            read_only: config.read_only,
            visual_transformation: config.visual_transformation.clone(),
            ..Default::default()
        },
    )
    .semantics(Semantics {
        role: Role::TextField,
        label: config
            .label
            .clone()
            .or_else(|| config.supporting_text.clone()),
        enabled: config.enabled,
        value: semantic_value,
        error: config
            .is_error
            .then(|| l10n::get(MaterialString::DefaultErrorMessage)),
        ..Default::default()
    });

    if let Some(input) = &mut text_input.modifier.text_input {
        input.center_content_vertically = config.center_content_vertically;
        input.keyboard_actions = config.keyboard_actions.clone();
        input.selection_color = config
            .colors
            .as_ref()
            .and_then(|c| c.text_selection_colors)
            .map(|colors| colors.background);
    }

    outlined_field_decoration(
        modifier,
        anim_key,
        label_str,
        &config,
        is_focused,
        has_content,
        float_t,
        text_input,
    )
}

fn outlined_field_decoration(
    modifier: Modifier,
    anim_key: String,
    label_str: Option<Rc<str>>,
    config: &OutlinedTextFieldConfig,
    is_focused: bool,
    has_content: bool,
    float_t: f32,
    text_input: View,
) -> View {
    let th = theme();
    let label_view = config.label_view.clone();
    let has_label = label_str.is_some() || label_view.is_some();
    let radius = config.shape_radius.unwrap_or(th.shapes.extra_small);

    let target_border_w = if config.enabled && is_focused {
        OutlinedTextFieldDefaults::FOCUSED_BORDER_THICKNESS.0
    } else {
        OutlinedTextFieldDefaults::UNFOCUSED_BORDER_THICKNESS.0
    };
    let border_w = if config.enabled {
        animate_f32(
            format!("otf_bw_{}", anim_key),
            target_border_w,
            th.motion.fast_spatial,
        )
    } else {
        target_border_w
    };

    let (border_color_target, label_color_target, container_bg) =
        if let Some(ref tc) = config.colors {
            (
                tc.indicator_color(config.enabled, config.is_error, is_focused),
                tc.label_color(config.enabled, config.is_error, is_focused),
                tc.container_color(config.enabled, config.is_error, is_focused),
            )
        } else {
            (
                if !config.enabled {
                    th.on_surface.with_alpha_f32(0.12)
                } else if config.is_error {
                    th.error
                } else if is_focused {
                    th.primary
                } else {
                    th.outline
                },
                if !config.enabled {
                    th.on_surface.with_alpha_f32(0.38)
                } else if config.is_error {
                    th.error
                } else if is_focused {
                    th.primary
                } else {
                    th.on_surface_variant
                },
                Color::TRANSPARENT,
            )
        };

    let border_color = if config.enabled {
        animate_color(
            format!("otf_bc_{}", anim_key),
            border_color_target,
            th.motion.fast_effects,
        )
    } else {
        border_color_target
    };
    let label_color = if config.enabled {
        animate_color(
            format!("otf_lc_{}", anim_key),
            label_color_target,
            th.motion.fast_effects,
        )
    } else {
        label_color_target
    };

    let container_bg = if config.enabled {
        animate_color(
            format!("{anim_key}:bg"),
            container_bg,
            th.motion.fast_effects,
        )
    } else {
        container_bg
    };
    let (label_size, label_height, measure_config) = label_metrics(float_t);
    let label_start_y = if config.single_line {
        (OutlinedTextFieldDefaults::MIN_HEIGHT - label_height) * 0.5
    } else {
        TEXT_FIELD_PADDING
    };
    let label_y = label_start_y - (label_start_y + label_height * 0.5) * float_t;

    // The expanded label shares the input inset; the cutout sits at the border padding.
    let has_leading_icon = config.leading_icon.is_some();
    let has_trailing_icon = config.trailing_icon.is_some();
    let label_start_x = text_field_side_padding(has_leading_icon)
        + if has_leading_icon {
            TEXT_FIELD_ICON_SLOT
        } else {
            Dp::ZERO
        };
    let is_rtl = locals::text_direction() == locals::TextDirection::Rtl;
    let label_end_x = TEXT_FIELD_PADDING;
    let label_x = label_start_x - (label_start_x - label_end_x) * float_t;
    // The far side of the label only needs to clear a trailing icon: in RTL
    // that icon sits on the left, so the label's left margin grows with it.
    let label_far_x = if has_trailing_icon {
        TEXT_FIELD_ICON_PADDING + TEXT_FIELD_ICON_SLOT
    } else {
        Dp(20.0)
    };

    // Container padding matches reference: 8dp top/bottom with label, 16dp without
    let (top_pad, bottom_pad) = if has_label {
        (Dp(8.0), Dp(8.0))
    } else {
        (Dp(16.0), Dp(16.0))
    };

    let (prefix_color, suffix_color) = if let Some(ref tc) = config.colors {
        (
            tc.prefix_color(config.enabled, config.is_error, is_focused),
            tc.suffix_color(config.enabled, config.is_error, is_focused),
        )
    } else {
        let c = if config.enabled {
            th.on_surface_variant
        } else {
            th.on_surface_variant.with_alpha_f32(0.38)
        };
        (c, c)
    };

    let (lead_c, trail_c) = if let Some(ref tc) = config.colors {
        (
            tc.leading_icon_color(config.enabled, config.is_error, is_focused),
            tc.trailing_icon_color(config.enabled, config.is_error, is_focused),
        )
    } else {
        let disabled = th.on_surface.with_alpha_f32(0.38);
        let lead = if config.enabled {
            th.on_surface_variant
        } else {
            disabled
        };
        let trail = if !config.enabled {
            disabled
        } else if config.is_error {
            th.error
        } else {
            th.on_surface_variant
        };
        (lead, trail)
    };

    let text_c = config
        .colors
        .as_ref()
        .map(|c| c.text_color(config.enabled, config.is_error, is_focused))
        .unwrap_or(if config.enabled {
            th.on_surface
        } else {
            th.on_surface.with_alpha_f32(0.38)
        });

    let supporting = config.supporting_text.as_ref().map(|st| {
        let c = if let Some(ref tc) = config.colors {
            tc.supporting_text_color(config.enabled, config.is_error, is_focused)
        } else if !config.enabled {
            th.on_surface.with_alpha_f32(0.38)
        } else if config.is_error {
            th.error
        } else {
            th.on_surface_variant
        };
        Text(st.clone())
            .color(c)
            .size(th.typography.body_small)
            .modifier(Modifier::new().padding_values(PaddingValues {
                left: Dp(16.0),
                right: Dp(16.0),
                top: Dp(4.0),
                bottom: Dp(0.0),
            }))
    });
    let supporting = config
        .supporting_text_view
        .clone()
        .map(|v| {
            Box(Modifier::new().padding_values(PaddingValues {
                left: Dp(16.0),
                right: Dp(16.0),
                top: Dp(4.0),
                bottom: Dp(0.0),
            }))
            .child(v)
        })
        .or(supporting);

    // Outer Stack holds both the clipped content and the unclipped label.
    // The label sits outside the clipped Box so it can extend above the border.
    let label_cutout = has_label.then_some(()).filter(|_| float_t > 0.0).map(|_| {
        let text_width_dp = if let Some(view) = &label_view {
            let mut engine = repose_ui::layout::LayoutEngine::new();
            let (w, _) =
                engine.intrinsic_size(view, repose_ui::layout::IntrinsicSizeMode::MaxContent);
            Px(w).to_dp() * float_t
        } else {
            let lbl = label_str.as_ref().expect("label present");
            let m = measure_text(lbl, label_size.to_px().0, measure_config);
            Px(m.content_width()).to_dp() * float_t
        };
        let pad = Dp(4.0);
        let half_height = label_height * (float_t * 0.5);
        let text_w = text_width_dp + pad * 2.0;
        let start = label_end_x - pad;
        (
            start.max(Dp::ZERO),
            Dp::ZERO - half_height,
            text_w,
            half_height,
        )
    });
    let (prefix, suffix) = field_affixes(
        &anim_key,
        !has_label || has_content || is_focused,
        config.prefix.as_deref(),
        config.suffix.as_deref(),
        (prefix_color, suffix_color),
    );
    let prefix = config.prefix_view.clone().unwrap_or(prefix);
    let suffix = config.suffix_view.clone().unwrap_or(suffix);
    // An above label lives in layout, not on the container edge.
    let label_above = has_label && config.label_position == LabelPosition::Above;
    let label_padding = if has_label && !label_above {
        label_metrics(1.0).1 * 0.5
    } else {
        Dp::ZERO
    };

    let inner_max_height = modifier
        .max_height
        .map(|h| (h - label_padding).max(Dp::ZERO));
    let mut zstack_mod = Modifier::new()
        .fill_max_width()
        .default_min_height(OutlinedTextFieldDefaults::MIN_HEIGHT);
    if let Some(max_height) = inner_max_height {
        zstack_mod = zstack_mod.max_height(max_height);
    }
    let label_row = |alignment: LabelAlignment| -> View {
        let lbl = label_str.clone().unwrap_or_else(|| Rc::from(""));
        Row(Modifier::new()
            .fill_max_width()
            .justify_content(match alignment {
                LabelAlignment::Start => JustifyContent::FLEX_START,
                LabelAlignment::Center => JustifyContent::CENTER,
                LabelAlignment::End => JustifyContent::FLEX_END,
            }))
        .child(match label_view.clone() {
            Some(view) => view,
            None => Text(lbl.as_ref().to_string())
                .color(label_color)
                .size(label_size)
                .line_height(label_height.to_sp())
                .single_line()
                .overflow_ellipsize(),
        })
    };
    let above_label = if label_above {
        Box(Modifier::new()
            .fill_max_width()
            .padding_values(PaddingValues {
                left: Dp(16.0),
                right: Dp(16.0),
                ..Default::default()
            }))
        .child(label_row(config.label_alignment))
    } else {
        Box(Modifier::new())
    };
    Column(
        modifier
            .default_min_width(OutlinedTextFieldDefaults::MIN_WIDTH)
            .padding_values(PaddingValues {
                top: label_padding,
                ..Default::default()
            }),
    )
    .child((
        above_label,
        ZStack(zstack_mod).child((
            Box(Modifier::new()
                .fill_max_size()
                .clip_rounded(radius)
                .background(container_bg)),
            if has_label {
                // The cutout follows the label, which needs the field's real
                // width, so the border is built inside layout.
                let label_w = label_cutout.map(|(_, _, w, _)| w).unwrap_or(Dp::ZERO);
                let cutout = label_cutout.is_some();
                let half_height = label_height * (float_t * 0.5);
                let alignment = if float_t > 0.5 {
                    config.minimized_label_alignment
                } else {
                    config.label_alignment
                };
                let start_x = label_end_x;
                let end_x = label_far_x;
                let rtl = is_rtl;
                let mut outer = Modifier::new().fill_max_size();
                outer.layout_content = Some(std::rc::Rc::new(move |viewport, _| {
                    let field_w = Px(viewport.x).to_dp();
                    let mut bm = Modifier::new().fill_max_size().clip_rounded(radius).border(
                        Dp(border_w),
                        border_color,
                        radius,
                    );
                    if cutout {
                        let pad = Dp(4.0);
                        let (left, right) = match alignment {
                            LabelAlignment::Start => {
                                if rtl {
                                    (field_w - start_x + pad - label_w, field_w - start_x + pad)
                                } else {
                                    (start_x - pad, start_x - pad + label_w)
                                }
                            }
                            LabelAlignment::Center => {
                                let center = start_x + (field_w - start_x - end_x) * 0.5;
                                (center - label_w * 0.5, center + label_w * 0.5)
                            }
                            LabelAlignment::End => {
                                if rtl {
                                    (end_x - pad, end_x - pad + label_w)
                                } else {
                                    (field_w - end_x + pad - label_w, field_w - end_x + pad)
                                }
                            }
                        };
                        let left = left.max(Dp::ZERO);
                        let right = right.min(field_w).max(left);
                        bm = bm.clip_rect(
                            left,
                            Dp::ZERO - half_height,
                            right,
                            half_height,
                            ClipOp::Difference,
                        );
                    }
                    vec![Box(bm)]
                }));
                Box(outer)
            } else {
                Box(Modifier::new().fill_max_size().clip_rounded(radius).border(
                    Dp(border_w),
                    border_color,
                    radius,
                ))
            },
            {
                let input_row =
                    Row(Modifier::new()
                        .fill_max_size()
                        .align_items(if config.single_line {
                            AlignItems::CENTER
                        } else {
                            AlignItems::START
                        }))
                    .child((
                        text_field_icon(lead_c, config.leading_icon.clone()),
                        Box(Modifier::new().width(text_field_side_padding(has_leading_icon))),
                        Box(Modifier::new().padding_values(PaddingValues {
                            left: Dp::ZERO,
                            right: Dp::ZERO,
                            top: top_pad,
                            bottom: bottom_pad,
                        }))
                        .child(prefix),
                        Box(Modifier::new()
                            .weight(1.0)
                            .min_width(Dp::ZERO)
                            .padding_values(PaddingValues {
                                left: Dp::ZERO,
                                right: Dp::ZERO,
                                top: top_pad,
                                bottom: bottom_pad,
                            }))
                        .child(with_content_color(text_c, move || text_input)),
                        Box(Modifier::new().padding_values(PaddingValues {
                            left: Dp::ZERO,
                            right: Dp::ZERO,
                            top: top_pad,
                            bottom: bottom_pad,
                        }))
                        .child(suffix),
                        Box(Modifier::new().width(text_field_side_padding(has_trailing_icon))),
                        text_field_icon(trail_c, config.trailing_icon.clone()),
                    ));
                match config.decoration_box.clone() {
                    Some(decorate) => decorate(input_row),
                    None => input_row,
                }
            },
            if let Some(placeholder) = config.placeholder_view.clone().filter(|_| !has_content) {
                Box(Modifier::new()
                    .absolute()
                    .inset(
                        Some(
                            text_field_side_padding(has_leading_icon)
                                + if has_leading_icon {
                                    TEXT_FIELD_ICON_SLOT
                                } else {
                                    Dp::ZERO
                                },
                        ),
                        Some(Dp::ZERO),
                        Some(Dp::ZERO),
                        Some(Dp::ZERO),
                    )
                    .align_items(if config.single_line {
                        AlignItems::CENTER
                    } else {
                        AlignItems::START
                    })
                    .padding_values(PaddingValues {
                        left: Dp::ZERO,
                        right: Dp::ZERO,
                        top: if config.single_line {
                            Dp::ZERO
                        } else {
                            top_pad
                        },
                        bottom: Dp::ZERO,
                    })
                    .hit_passthrough()
                    .alpha(placeholder_alpha(&anim_key, is_focused, true, has_label)))
                .child(placeholder)
            } else {
                Box(Modifier::new())
            },
            if has_label && !label_above {
                Box(Modifier::new()
                    .fill_max_width()
                    .padding_values(PaddingValues {
                        left: if is_rtl { label_far_x } else { label_x },
                        right: if is_rtl { label_x } else { label_far_x },
                        top: Dp(0.0),
                        bottom: Dp(0.0),
                    })
                    .absolute()
                    .inset(None, Some(label_y), None, None))
                .child(label_row(if float_t > 0.5 {
                    config.minimized_label_alignment
                } else {
                    config.label_alignment
                }))
            } else {
                Box(Modifier::new())
            },
        )),
        supporting.unwrap_or(Box(Modifier::new())),
    ))
}

/// Configuration for a filled M3 [`TextField`].
#[derive(Clone)]
pub struct TextFieldConfig {
    pub label: Option<String>,
    /// Arbitrary label content, used instead of `label` when set.
    pub label_view: Option<View>,
    pub placeholder: Option<String>,
    pub leading_icon: Option<View>,
    pub trailing_icon: Option<View>,
    pub single_line: bool,
    pub min_lines: usize,
    pub max_lines: usize,
    pub is_error: bool,
    pub enabled: bool,
    /// If true, the field can be focused and text selected/copied but not modified.
    pub read_only: bool,
    pub sensitive: bool,
    /// Transforms the displayed text without changing the underlying value
    /// (e.g. password masking). Passed through to the lower-level text field.
    pub visual_transformation: Option<Rc<dyn VisualTransformation>>,
    /// Obfuscation mode used by `SecureTextField`/`OutlinedSecureTextField`.
    pub text_obfuscation_mode: TextObfuscationMode,
    /// Supporting text shown below the field.
    pub supporting_text: Option<String>,
    /// Static text prefix inside the field, before the input.
    pub prefix: Option<String>,
    /// Static text suffix inside the field, after the input.
    pub suffix: Option<String>,
    pub on_submit: Option<Rc<dyn Fn(String)>>,
    /// Software keyboard options (Compose `keyboardOptions`).
    pub keyboard_options: KeyboardOptions,
    /// Per-IME-action callbacks (Compose `keyboardActions`).
    pub keyboard_actions: Option<KeyboardActions>,
    /// Transform text before it is applied (Compose `InputTransformation`).
    pub input_transformation: Option<Rc<dyn InputTransformation>>,
    /// Transform text for display only (Compose `OutputTransformation`).
    pub output_transformation: Option<Rc<dyn OutputTransformation>>,
    /// Override the line limits derived from `single_line`/`min_lines`/`max_lines`.
    pub line_limits: Option<TextFieldLineLimits>,
    /// Wraps the input row (Compose `decorationBox`).
    pub decoration_box: Option<Rc<dyn Fn(View) -> View>>,
    /// Controlled selection in byte offsets (Compose `TextFieldValue.selection`).
    pub selection: Option<std::ops::Range<usize>>,
    /// Reports edits with the resulting caret/selection (Compose
    /// `onValueChange(TextFieldValue)`); used by the [`TextFieldValue`]
    /// overloads.
    pub on_value_change: Option<Rc<dyn Fn(String, std::ops::Range<usize>)>>,
    /// Arbitrary supporting-text content, used instead of `supporting_text`
    /// (Compose's `supportingText` slot).
    pub supporting_text_view: Option<View>,
    /// Arbitrary prefix content, used instead of `prefix` (Compose's
    /// `prefix` slot).
    pub prefix_view: Option<View>,
    /// Arbitrary suffix content, used instead of `suffix` (Compose's
    /// `suffix` slot).
    pub suffix_view: Option<View>,
    /// Arbitrary placeholder content, drawn over the input while it is empty
    /// (Compose's `placeholder` slot).
    pub placeholder_view: Option<View>,
    /// Resting position of the label (Compose `labelPosition`).
    pub label_position: LabelPosition,
    /// Hoisted interaction source for the field's hover/press/focus.
    pub interaction_source: Option<MutableInteractionSource>,
    /// Horizontal alignment of the label while it rests inside the field
    /// (Compose `expandedAlignment`).
    pub label_alignment: LabelAlignment,
    /// Horizontal alignment once the label has floated to the border
    /// (Compose `minimizedAlignment`).
    pub minimized_label_alignment: LabelAlignment,
    /// Overrides the input text style (family, weight, line height...).
    pub text_style: Option<repose_core::TextStyle>,
    /// Per-corner radii of the filled container; defaults to the M3
    /// top-rounded shape.
    pub shape_radii: Option<[Dp; 4]>,
    pub colors: Option<TextFieldColors>,
    pub center_placeholder_when_empty: bool,
}

impl Default for TextFieldConfig {
    fn default() -> Self {
        Self {
            label: None,
            label_view: None,
            placeholder: None,
            leading_icon: None,
            trailing_icon: None,
            single_line: false,
            min_lines: 1,
            max_lines: usize::MAX,
            is_error: false,
            enabled: true,
            read_only: false,
            sensitive: false,
            visual_transformation: None,
            text_obfuscation_mode: TextObfuscationMode::default(),
            supporting_text: None,
            prefix: None,
            suffix: None,
            on_submit: None,
            keyboard_options: KeyboardOptions::DEFAULT,
            keyboard_actions: None,
            input_transformation: None,
            output_transformation: None,
            line_limits: None,
            decoration_box: None,
            selection: None,
            on_value_change: None,
            supporting_text_view: None,
            prefix_view: None,
            suffix_view: None,
            placeholder_view: None,
            label_position: LabelPosition::Attached,
            interaction_source: None,
            label_alignment: LabelAlignment::Start,
            minimized_label_alignment: LabelAlignment::Start,
            text_style: None,
            shape_radii: None,
            colors: None,
            center_placeholder_when_empty: false,
        }
    }
}

/// M3 Filled Text Field with floating label, leading/trailing icons, error state,
/// and a bottom indicator line. (Equivalent to Compose Material3's `TextField`.)
///
/// The label floats up when `value` is non-empty or when the field is focused.
/// Container: `SurfaceContainerHighest` bg, top-rounded corners (4dp), flat bottom.
/// Indicator: always visible, 1dp (unfocused) / 2dp (focused/error), animated color+thickness.
pub fn TextField(
    modifier: Modifier,
    value: String,
    on_value_change: impl Fn(String) + 'static,
    config: TextFieldConfig,
) -> View {
    let th = theme();
    let label_str: Option<Rc<str>> = config.label.clone().map(Rc::from);
    let label_view = config.label_view.clone();
    let has_label = label_str.is_some() || label_view.is_some();

    let id = *remember_auto("tf-id", || TF_COUNTER.fetch_add(1, Ordering::Relaxed));
    let anim_key = format!("tf_{id}");

    let focus_tracker: Rc<Cell<bool>> =
        remember_with_key(format!("tf_focus_{}", anim_key), || Cell::new(false));
    let is_focused = focus_tracker.get();
    let should_float = !value.is_empty() || is_focused;

    let float_t = animate_f32(
        anim_key.clone(),
        if should_float { 1.0 } else { 0.0 },
        th.motion.fast_spatial,
    );

    let (indicator_color_target, label_color_target, container_bg) =
        if let Some(ref tc) = config.colors {
            let ind = tc.indicator_color(config.enabled, config.is_error, is_focused);
            let lb = tc.label_color(config.enabled, config.is_error, is_focused);
            let bg = tc.container_color(config.enabled, config.is_error, is_focused);
            (ind, lb, bg)
        } else {
            let ind = if !config.enabled {
                th.on_surface.with_alpha_f32(0.38)
            } else if config.is_error {
                th.error
            } else if is_focused {
                th.primary
            } else {
                th.on_surface_variant
            };
            let lb = if !config.enabled {
                th.on_surface.with_alpha_f32(0.38)
            } else if config.is_error {
                th.error
            } else if is_focused {
                th.primary
            } else {
                th.on_surface_variant
            };
            let bg = if config.enabled {
                th.surface_container_highest
            } else {
                th.on_surface.with_alpha_f32(0.04)
            };
            (ind, lb, bg)
        };

    let indicator_color = if config.enabled {
        animate_color(
            format!("tf_ind_c_{}", anim_key),
            indicator_color_target,
            th.motion.fast_effects,
        )
    } else {
        indicator_color_target
    };
    let label_color = if config.enabled {
        animate_color(
            format!("tf_lc_{}", anim_key),
            label_color_target,
            th.motion.fast_effects,
        )
    } else {
        label_color_target
    };

    let container_bg = if config.enabled {
        animate_color(
            format!("tf_bg_{}", anim_key),
            container_bg,
            th.motion.fast_effects,
        )
    } else {
        container_bg
    };

    let (label_size, label_height, _) = label_metrics(float_t);

    // Container padding matches reference: 8dp top/bottom with label, 16dp without
    let (top_pad, bottom_pad) = if has_label {
        (Dp(8.0), Dp(8.0))
    } else {
        (Dp(16.0), Dp(16.0))
    };

    // The field can be taller than the minimum, so the resting label centers
    // in the real height, not the 56dp default.
    let label_allowance = if has_label {
        label_metrics(1.0).1
    } else {
        Dp::ZERO
    };
    let field_height = TextFieldDefaults::MIN_HEIGHT
        .max(top_pad + label_allowance + Sp(24.0).to_dp() + bottom_pad);
    let label_start_y = if config.single_line {
        (field_height - label_height) * 0.5
    } else {
        top_pad
    };
    let label_y = label_start_y + (top_pad - label_start_y) * float_t;

    let has_leading_icon = config.leading_icon.is_some();
    let has_trailing_icon = config.trailing_icon.is_some();
    let label_start_x = text_field_side_padding(has_leading_icon)
        + if has_leading_icon {
            TEXT_FIELD_ICON_SLOT
        } else {
            Dp::ZERO
        };
    let label_x = label_start_x;

    let tf_placeholder = config.placeholder.unwrap_or_default();

    let indicator_active = config.enabled && is_focused;
    let indicator_target_w = if indicator_active { 2.0 } else { 1.0 };
    let indicator_w = if config.enabled {
        animate_f32(
            format!("tf_ind_w_{}", anim_key),
            indicator_target_w,
            th.motion.fast_spatial,
        )
    } else {
        indicator_target_w
    };

    let (prefix_color, suffix_color) = if let Some(ref tc) = config.colors {
        (
            tc.prefix_color(config.enabled, config.is_error, is_focused),
            tc.suffix_color(config.enabled, config.is_error, is_focused),
        )
    } else {
        let c = if config.enabled {
            th.on_surface_variant
        } else {
            th.on_surface_variant.with_alpha_f32(0.38)
        };
        (c, c)
    };

    let (lead_c, trail_c) = if let Some(ref tc) = config.colors {
        (
            tc.leading_icon_color(config.enabled, config.is_error, is_focused),
            tc.trailing_icon_color(config.enabled, config.is_error, is_focused),
        )
    } else {
        let disabled = th.on_surface.with_alpha_f32(0.38);
        let lead = if config.enabled {
            th.on_surface_variant
        } else {
            disabled
        };
        let trail = if !config.enabled {
            disabled
        } else if config.is_error {
            th.error
        } else {
            th.on_surface_variant
        };
        (lead, trail)
    };

    let text_c = config
        .colors
        .as_ref()
        .map(|c| c.text_color(config.enabled, config.is_error, is_focused))
        .unwrap_or(if config.enabled {
            th.on_surface
        } else {
            th.on_surface.with_alpha_f32(0.38)
        });

    let supporting = config.supporting_text.as_ref().map(|st| {
        let c = if let Some(ref tc) = config.colors {
            tc.supporting_text_color(config.enabled, config.is_error, is_focused)
        } else if !config.enabled {
            th.on_surface.with_alpha_f32(0.38)
        } else if config.is_error {
            th.error
        } else {
            th.on_surface_variant
        };
        Text(st.clone())
            .color(c)
            .size(th.typography.body_small)
            .modifier(Modifier::new().padding_values(PaddingValues {
                left: Dp(16.0),
                right: Dp(16.0),
                top: Dp(4.0),
                bottom: Dp(0.0),
            }))
    });
    let supporting = config
        .supporting_text_view
        .clone()
        .map(|v| {
            Box(Modifier::new().padding_values(PaddingValues {
                left: Dp(16.0),
                right: Dp(16.0),
                top: Dp(4.0),
                bottom: Dp(0.0),
            }))
            .child(v)
        })
        .or(supporting);

    let limits = text_field_line_limits(config.single_line, config.min_lines, config.max_lines);
    let (limits_min, limits_max) = match limits {
        TextFieldLineLimits::SingleLine => (1, 1),
        TextFieldLineLimits::MultiLine {
            min_height_in_lines,
            max_height_in_lines,
        } => (min_height_in_lines, max_height_in_lines),
    };
    let mut ti_config = TextInputConfig {
        hint: tf_placeholder,
        multiline: !config.single_line,
        line_limits: config.line_limits.or(Some(limits)),
        selection: config.selection.clone(),
        min_lines: limits_min,
        max_lines: Some(limits_max),
        on_change: Some(field_change_handler(
            on_value_change,
            config.on_value_change.clone(),
        )),
        on_submit: config.on_submit.clone().map(|f| {
            let f = f.clone();
            Rc::new(move |s| f(s)) as Rc<dyn Fn(String)>
        }),
        keyboard_type: config.keyboard_options.keyboard_type,
        capitalization: config.keyboard_options.capitalization,
        ime_action: config.keyboard_options.ime_action,
        auto_correct_enabled: config.keyboard_options.auto_correct_enabled,
        spellcheck_enabled: config.keyboard_options.spellcheck_enabled,
        keyboard_actions: config.keyboard_actions.clone(),
        focus_tracker: Some(focus_tracker),
        value: value.clone(),
        center_hint_when_empty: config.center_placeholder_when_empty,
        hint_alpha: placeholder_alpha(&anim_key, is_focused, value.is_empty(), has_label),
        visual_transformation: config.visual_transformation.clone(),
        enabled: config.enabled,
        read_only: config.read_only,
        sensitive: config.sensitive,
        cursor_color: Some(resolved_cursor_color(&config.colors, config.is_error)),
        selection_color: Some(
            config
                .colors
                .as_ref()
                .and_then(|c| c.text_selection_colors)
                .unwrap_or_else(repose_core::locals::text_selection_colors)
                .background,
        ),
        text_style: Some(repose_core::TextStyle {
            color: Some(resolved_field_text_color(
                &config.colors,
                config.enabled,
                config.is_error,
                is_focused,
                value.is_empty(),
            )),
            ..config.text_style.clone().unwrap_or_default()
        }),
        interaction_source: config.interaction_source.as_ref().map(|s| s.source()),
        ..Default::default()
    };
    ti_config.input_transformation = config.input_transformation.clone();
    ti_config.output_transformation = config.output_transformation.clone();
    repose_ui::textfield::prepare_text_input_transforms(&mut ti_config);
    let text_input = View::new(0, ViewKind::Box)
        .modifier(Modifier::new().flex_grow(1.0).text_input(ti_config))
        .semantics(Semantics {
            role: Role::TextField,
            label: config
                .label
                .clone()
                .or_else(|| config.supporting_text.clone()),
            enabled: config.enabled,
            value: accessible_value(&value, config.visual_transformation.as_ref()),
            error: config
                .is_error
                .then(|| l10n::get(MaterialString::DefaultErrorMessage)),
            ..Default::default()
        });

    let (prefix, suffix) = field_affixes(
        &anim_key,
        !has_label || should_float,
        config.prefix.as_deref(),
        config.suffix.as_deref(),
        (prefix_color, suffix_color),
    );
    let prefix = config.prefix_view.clone().unwrap_or(prefix);
    let suffix = config.suffix_view.clone().unwrap_or(suffix);
    let mut zstack_mod = Modifier::new()
        .fill_max_width()
        .default_min_height(field_height);
    if let Some(max_height) = modifier.max_height {
        zstack_mod = zstack_mod.max_height(max_height);
    }
    Column(modifier.default_min_width(TextFieldDefaults::MIN_WIDTH)).child((
        ZStack(zstack_mod).child((
            // Container: top-rounded only (M3 filled shape)
            Box(Modifier::new()
                .fill_max_size()
                .clip_rounded_radii(config.shape_radii.unwrap_or([
                    th.shapes.extra_small,
                    th.shapes.extra_small,
                    Dp::ZERO,
                    Dp::ZERO,
                ]))
                .background(container_bg)),
            // Input row. Compose places the input at `top padding + label height`,
            // i.e. directly beneath the floated label with a visible gap. The
            // extra top padding (the label's line-height allowance) shifts the
            // vertically-centered input down so it doesn't touch the label ink;
            // centering absorbs half of it, hence the full allowance here.
            {
                let input_row =
                    Row(Modifier::new()
                        .fill_max_size()
                        .align_items(if config.single_line {
                            AlignItems::CENTER
                        } else {
                            AlignItems::START
                        }))
                    .child((
                        text_field_icon(lead_c, config.leading_icon.clone()),
                        Box(Modifier::new().width(text_field_side_padding(has_leading_icon))),
                        Box(Modifier::new().padding_values(PaddingValues {
                            left: Dp::ZERO,
                            right: Dp::ZERO,
                            top: top_pad + label_allowance,
                            bottom: bottom_pad,
                        }))
                        .child(prefix),
                        Box(Modifier::new()
                            .weight(1.0)
                            .min_width(Dp::ZERO)
                            .padding_values(PaddingValues {
                                left: Dp::ZERO,
                                right: Dp::ZERO,
                                top: top_pad + label_allowance,
                                bottom: bottom_pad,
                            }))
                        .child(with_content_color(text_c, move || text_input)),
                        Box(Modifier::new().padding_values(PaddingValues {
                            left: Dp::ZERO,
                            right: Dp::ZERO,
                            top: top_pad + label_allowance,
                            bottom: bottom_pad,
                        }))
                        .child(suffix),
                        Box(Modifier::new().width(text_field_side_padding(has_trailing_icon))),
                        text_field_icon(trail_c, config.trailing_icon.clone()),
                    ));
                match config.decoration_box.clone() {
                    Some(decorate) => decorate(input_row),
                    None => input_row,
                }
            },
            if let Some(placeholder) = config.placeholder_view.clone().filter(|_| value.is_empty())
            {
                Box(Modifier::new()
                    .absolute()
                    .inset(
                        Some(
                            text_field_side_padding(has_leading_icon)
                                + if has_leading_icon {
                                    TEXT_FIELD_ICON_SLOT
                                } else {
                                    Dp::ZERO
                                },
                        ),
                        Some(Dp::ZERO),
                        Some(Dp::ZERO),
                        Some(Dp::ZERO),
                    )
                    .align_items(if config.single_line {
                        AlignItems::CENTER
                    } else {
                        AlignItems::START
                    })
                    .padding_values(PaddingValues {
                        left: Dp::ZERO,
                        right: Dp::ZERO,
                        top: if config.single_line {
                            Dp::ZERO
                        } else {
                            top_pad + label_allowance
                        },
                        bottom: Dp::ZERO,
                    })
                    .hit_passthrough()
                    .alpha(placeholder_alpha(&anim_key, is_focused, true, has_label)))
                .child(placeholder)
            } else {
                Box(Modifier::new())
            },
            // Bottom indicator line
            Box(Modifier::new()
                .fill_max_width()
                .height(Dp(indicator_w))
                .absolute()
                .inset(None, None, None, Some(Dp(0.0)))
                .background(indicator_color)),
            // Floating label inside the stack. Absolute positioning takes it out
            // of the flow, so nothing else constrains it: without an explicit
            // width and an ellipsis, a label longer than the field runs past its
            // right edge into whatever is next and is cut mid-glyph.
            if has_label {
                let lbl = label_str.clone().unwrap_or_else(|| Rc::from(""));
                Box(Modifier::new()
                    .fill_max_width()
                    .padding_values(if locals::text_direction() == locals::TextDirection::Rtl {
                        PaddingValues {
                            left: Dp(16.0),
                            right: label_x,
                            top: Dp(0.0),
                            bottom: Dp(0.0),
                        }
                    } else {
                        PaddingValues {
                            left: label_x,
                            right: Dp(16.0),
                            top: Dp(0.0),
                            bottom: Dp(0.0),
                        }
                    })
                    .absolute()
                    .inset(None, Some(label_y), None, None))
                .child(
                    Row(Modifier::new().fill_max_width().justify_content(
                        match if float_t > 0.5 {
                            config.minimized_label_alignment
                        } else {
                            config.label_alignment
                        } {
                            LabelAlignment::Start => {
                                if locals::text_direction() == locals::TextDirection::Rtl {
                                    JustifyContent::FLEX_END
                                } else {
                                    JustifyContent::FLEX_START
                                }
                            }
                            LabelAlignment::Center => JustifyContent::CENTER,
                            LabelAlignment::End => {
                                if locals::text_direction() == locals::TextDirection::Rtl {
                                    JustifyContent::FLEX_START
                                } else {
                                    JustifyContent::FLEX_END
                                }
                            }
                        },
                    ))
                    .child(
                        Text(lbl.as_ref().to_string())
                            .color(label_color)
                            .size(label_size)
                            .line_height(label_height.to_sp())
                            .single_line()
                            .overflow_ellipsize(),
                    ),
                )
            } else {
                Box(Modifier::new())
            },
        )),
        supporting.unwrap_or(Box(Modifier::new())),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    use repose_core::locals::{Density, with_density};
    use repose_core::runtime::ComposeGuard;
    use repose_core::scope::Scope;
    use repose_ui::Interactions;
    use repose_ui::layout::LayoutEngine;

    /// Lay a field out at 1x and hand back its container rect and its label's.
    fn measure(build: impl FnOnce() -> View) -> (Rect, Rect, String) {
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        let (container, label, text) = scope.run(|| {
            with_density(Density { scale: 1.0 }, || {
                let view = build();
                let mut engine = LayoutEngine::new();
                // The frame is what narrows the field: a layout root is
                // stretched to the space it is given.
                let (scene, _, _) = engine.layout_frame(
                    &view,
                    (320, 200),
                    &HashMap::new(),
                    &Interactions::default(),
                    None,
                );

                let container = scene
                    .nodes
                    .iter()
                    .find_map(|node| match node {
                        SceneNode::Rect { rect, .. } => Some(*rect),
                        _ => None,
                    })
                    .expect("the field paints a container");
                // The input is a Text node too, and it is empty here, so the
                // label is the last node with anything in it.
                let (rect, text) = scene
                    .nodes
                    .iter()
                    .rev()
                    .find_map(|node| match node {
                        SceneNode::Text { rect, text, .. } if !text.is_empty() => {
                            Some((*rect, text.to_string()))
                        }
                        _ => None,
                    })
                    .expect("the field paints its label");

                (container, rect, text)
            })
        });
        drop(guard);
        scope.dispose();
        (container, label, text)
    }

    #[test]
    fn focused_outlined_field_is_revealed_when_keyboard_opens() {
        use repose_ui::scroll::{ScrollArea, ScrollState};

        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        let offset = scope.run(|| {
            with_density(Density { scale: 1.0 }, || {
                let state = ScrollState::new();
                let build = |ime_pad: f32| {
                    Box(Modifier::new()
                        .fill_max_size()
                        .padding_values(PaddingValues {
                            bottom: Dp(ime_pad),
                            ..Default::default()
                        }))
                    .child(ScrollArea(
                        Modifier::new().fill_max_size(),
                        Rc::new(state.clone()),
                        Column(
                            Modifier::new()
                                .fill_max_size()
                                .padding(Dp(24.0))
                                .justify_content(JustifyContent::CENTER),
                        )
                        .child((
                            Box(Modifier::new().height(Dp(300.0))),
                            OutlinedTextField(
                                Modifier::new().fill_max_width(),
                                String::new(),
                                |_| {},
                                OutlinedTextFieldConfig {
                                    label: Some("Username".into()),
                                    single_line: true,
                                    ..Default::default()
                                },
                            ),
                            Box(Modifier::new().height(Dp(300.0))),
                        )),
                    ))
                };
                let mut engine = LayoutEngine::new();
                let root0 = build(0.0);
                let (_, _, sems) = engine.layout_frame(
                    &root0,
                    (360, 640),
                    &HashMap::new(),
                    &Interactions::default(),
                    None,
                );
                let fid = sems
                    .iter()
                    .find(|s| s.role == repose_core::semantics::Role::TextField)
                    .map(|s| s.id)
                    .expect("text field semantics");
                let root1 = build(300.0);
                engine.layout_frame(
                    &root1,
                    (360, 640),
                    &HashMap::new(),
                    &Interactions::default(),
                    Some(fid),
                );
                state.get()
            })
        });
        drop(guard);
        scope.dispose();
        assert!(
            offset > 0.0,
            "focused field should scroll into view when the IME shrinks the viewport, offset={offset}"
        );
    }

    const LONG: &str = "instruments (comma separated, empty = all)";

    #[test]
    fn a_field_keeps_its_requested_width() {
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        let input = scope.run(|| {
            with_density(Density { scale: 1.0 }, || {
                let view = Box(Modifier::new().padding(Dp(20.0))).child(OutlinedTextField(
                    Modifier::new().width(Dp(200.0)),
                    String::new(),
                    |_| {},
                    OutlinedTextFieldConfig {
                        label: Some("Type here".into()),
                        single_line: true,
                        ..Default::default()
                    },
                ));
                let mut engine = LayoutEngine::new();
                let (_, hits, _) = engine.layout_frame(
                    &view,
                    (360, 200),
                    &HashMap::new(),
                    &Interactions::default(),
                    None,
                );
                hits.iter()
                    .find(|hit| hit.tf_state_key.is_some())
                    .map(|hit| hit.rect)
            })
        });
        drop(guard);
        scope.dispose();
        let input = input.expect("text input hit region");
        assert_eq!(
            (input.x, input.w),
            (36.0, 168.0),
            "a 200dp field keeps its width instead of growing to the 280dp default minimum"
        );
    }

    #[test]
    fn the_value_overload_reports_the_selection() {
        use repose_ui_test::UiTest;

        let value = signal(TextFieldValue::new(""));
        let seen = Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = seen.clone();
        let editor = value.clone();
        let ui = UiTest::new((360, 120), move || {
            let setter = editor.clone();
            let sink = sink.clone();
            Box(Modifier::new().padding(Dp(20.0))).child(OutlinedTextFieldValue(
                Modifier::new().width(Dp(200.0)),
                editor.get(),
                move |v: TextFieldValue| {
                    sink.borrow_mut().push(v.clone());
                    setter.set(v);
                },
                OutlinedTextFieldConfig::default(),
            ))
        });
        ui.on_node_with_role(repose_core::semantics::Role::TextField)
            .perform_click();
        ui.type_text("abcd");
        let last = seen.borrow().last().cloned().expect("change callback ran");
        assert_eq!(last.text, "abcd");
        assert_eq!(last.selection, 4..4, "selection reported with the text");
    }

    #[test]
    fn an_above_label_sits_over_the_field() {
        let (container, label, _) = measure(|| {
            OutlinedTextField(
                Modifier::new(),
                String::new(),
                |_| {},
                OutlinedTextFieldConfig {
                    label: Some("L".into()),
                    label_position: LabelPosition::Above,
                    ..Default::default()
                },
            )
        });
        assert!(
            label.y + label.h <= container.y + 0.5,
            "label {label:?} above container {container:?}"
        );
    }

    #[test]
    fn the_floated_label_uses_the_minimized_alignment() {
        let (container, label, _) = measure(|| {
            OutlinedTextField(
                Modifier::new(),
                "text".to_string(),
                |_| {},
                OutlinedTextFieldConfig {
                    label: Some("L".into()),
                    label_alignment: LabelAlignment::End,
                    minimized_label_alignment: LabelAlignment::Start,
                    ..Default::default()
                },
            )
        });
        assert!(
            label.x - container.x < 20.0,
            "the floated label follows minimizedAlignment: {label:?} in {container:?}"
        );
    }

    #[test]
    fn the_resting_label_uses_the_expanded_alignment() {
        let (container, label, _) = measure(|| {
            OutlinedTextField(
                Modifier::new(),
                String::new(),
                |_| {},
                OutlinedTextFieldConfig {
                    label: Some("L".into()),
                    label_alignment: LabelAlignment::End,
                    minimized_label_alignment: LabelAlignment::Start,
                    ..Default::default()
                },
            )
        });
        let right = container.x + container.w - (label.x + label.w);
        // The label keeps a 20dp end margin (label_far_x).
        assert!(
            right < 25.0,
            "the resting label follows expandedAlignment: {label:?} in {container:?}"
        );
    }

    #[test]
    fn the_filled_resting_label_uses_the_expanded_alignment() {
        let (container, label, _) = measure(|| {
            TextField(
                Modifier::new(),
                String::new(),
                |_| {},
                TextFieldConfig {
                    label: Some("L".into()),
                    label_alignment: LabelAlignment::End,
                    minimized_label_alignment: LabelAlignment::Start,
                    ..Default::default()
                },
            )
        });
        let right = container.x + container.w - (label.x + label.w);
        assert!(
            right < 25.0,
            "the resting filled label follows expandedAlignment: {label:?} in {container:?}"
        );
    }

    #[test]
    fn the_filled_floated_label_uses_the_minimized_alignment() {
        let (container, label, _) = measure(|| {
            TextField(
                Modifier::new(),
                "text".to_string(),
                |_| {},
                TextFieldConfig {
                    label: Some("L".into()),
                    label_alignment: LabelAlignment::End,
                    minimized_label_alignment: LabelAlignment::Start,
                    ..Default::default()
                },
            )
        });
        assert!(
            label.x - container.x < 20.0,
            "the floated filled label follows minimizedAlignment: {label:?} in {container:?}"
        );
    }

    #[test]
    fn a_field_shrinks_inside_a_narrower_parent() {
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        let input_width = scope.run(|| {
            with_density(Density { scale: 1.0 }, || {
                let view = Column(Modifier::new().fill_max_size()).child(
                    Column(Modifier::new().width(Dp(100.0))).child(OutlinedTextField(
                        Modifier::new(),
                        String::new(),
                        |_| {},
                        OutlinedTextFieldConfig {
                            label: Some("L".into()),
                            ..Default::default()
                        },
                    )),
                );
                let mut engine = LayoutEngine::new();
                let (_, hits, _) = engine.layout_frame(
                    &view,
                    (320, 200),
                    &HashMap::new(),
                    &Interactions::default(),
                    None,
                );
                hits.iter()
                    .find(|hit| hit.tf_state_key.is_some())
                    .map(|hit| hit.rect.w)
                    .expect("text input hit")
            })
        });
        drop(guard);
        scope.dispose();
        assert!(
            input_width <= 68.5,
            "the field input {input_width} exceeds its 100dp parent"
        );
    }

    #[test]
    fn a_field_shrinks_after_a_fixed_sibling() {
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        let input_width = scope.run(|| {
            with_density(Density { scale: 1.0 }, || {
                let view = Column(Modifier::new().fill_max_size()).child(
                    Row(Modifier::new().width(Dp(300.0))).child((
                        Box(Modifier::new().width(Dp(200.0))),
                        OutlinedTextField(
                            Modifier::new(),
                            String::new(),
                            |_| {},
                            OutlinedTextFieldConfig {
                                label: Some("L".into()),
                                ..Default::default()
                            },
                        ),
                    )),
                );
                let mut engine = LayoutEngine::new();
                let (_, hits, _) = engine.layout_frame(
                    &view,
                    (320, 200),
                    &HashMap::new(),
                    &Interactions::default(),
                    None,
                );
                hits.iter()
                    .find(|hit| hit.tf_state_key.is_some())
                    .map(|hit| hit.rect.w)
                    .expect("text input hit")
            })
        });
        drop(guard);
        scope.dispose();
        assert!(
            input_width <= 68.5,
            "the field input {input_width} exceeds the 100dp left after its sibling"
        );
    }

    #[test]
    fn a_field_fits_an_explicit_max_height() {
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        let height = scope.run(|| {
            with_density(Density { scale: 1.0 }, || {
                let view = OutlinedTextField(
                    Modifier::new().max_height(Dp(40.0)),
                    String::new(),
                    |_| {},
                    OutlinedTextFieldConfig::default(),
                );
                let mut engine = LayoutEngine::new();
                let (scene, _, _) = engine.layout_frame(
                    &view,
                    (320, 200),
                    &HashMap::new(),
                    &Interactions::default(),
                    None,
                );
                scene
                    .nodes
                    .iter()
                    .filter_map(|node| match node {
                        SceneNode::Rect { rect, .. } => Some(rect.h),
                        _ => None,
                    })
                    .fold(0.0f32, f32::max)
            })
        });
        drop(guard);
        scope.dispose();
        assert_eq!(
            height, 40.0,
            "the default minimum is coerced into the incoming maximum"
        );
    }

    #[test]
    fn a_constrained_single_line_field_scrolls_to_the_caret() {
        use repose_ui_test::UiTest;

        let value = signal(String::new());
        let editor = value.clone();
        let ui = UiTest::new((360, 120), move || {
            let setter = editor.clone();
            Box(Modifier::new().padding(Dp(20.0))).child(OutlinedTextField(
                Modifier::new().width(Dp(200.0)),
                editor.get(),
                move |text| setter.set(text),
                OutlinedTextFieldConfig {
                    single_line: true,
                    ..Default::default()
                },
            ))
        });
        ui.on_node_with_role(repose_core::semantics::Role::TextField)
            .perform_click();
        let typed = "this is a very long text that overflows the field";
        ui.type_text(typed);
        ui.advance_frames(2);
        let frame = ui.frame();
        let input = frame
            .hit_regions
            .iter()
            .find(|hit| hit.tf_state_key.is_some())
            .expect("text input hit")
            .rect;
        let text = frame
            .scene
            .nodes
            .iter()
            .find_map(|node| match node {
                SceneNode::Text { text, rect, .. } if typed.starts_with(text.as_ref()) => {
                    Some((*rect, text.to_string()))
                }
                _ => None,
            })
            .expect("typed text painted");
        assert_eq!(input.w, 168.0, "the field keeps its 200dp width");
        assert!(
            text.0.x < input.x,
            "the text must scroll left inside the field: text {:?} input {input:?}",
            text
        );
        let caret = frame
            .scene
            .nodes
            .iter()
            .find_map(|node| match node {
                SceneNode::Rect { rect, .. } if rect.w <= 2.5 && rect.h > 1.0 => Some(*rect),
                _ => None,
            })
            .expect("caret painted");
        assert!(
            caret.x >= input.x - 1.0 && caret.x + caret.w <= input.x + input.w + 0.01,
            "the caret stays inside the field: caret {caret:?} input {input:?}"
        );
    }

    #[test]
    fn outlined_placeholder_uses_the_same_inset_with_any_small_icon() {
        for (icon_width, expected_inset) in [(0.0, 16.0), (20.0, 50.0), (24.0, 50.0)] {
            let (container, placeholder, text) = measure(|| {
                OutlinedTextField(
                    Modifier::new(),
                    String::new(),
                    |_| {},
                    OutlinedTextFieldConfig {
                        placeholder: Some("Search rooms".into()),
                        leading_icon: (icon_width > 0.0)
                            .then(|| Box(Modifier::new().size(Dp(icon_width), Dp(icon_width)))),
                        single_line: true,
                        ..Default::default()
                    },
                )
            });
            assert_eq!(text, "Search rooms");
            assert_eq!(placeholder.x - container.x, expected_inset);
        }
    }

    #[test]
    fn a_filled_field_truncates_a_label_longer_than_itself() {
        let (container, label, text) = measure(|| {
            TextField(
                Modifier::new(),
                String::new(),
                |_| {},
                TextFieldConfig {
                    label: Some(LONG.into()),
                    ..Default::default()
                },
            )
        });

        assert!(
            label.x + label.w <= container.x + container.w,
            "label runs past the field: {label:?} vs {container:?}"
        );
        assert!(
            text.len() < LONG.len(),
            "the label should be truncated, got {text:?}"
        );
    }

    #[test]
    fn an_outlined_field_truncates_a_label_longer_than_itself() {
        let (container, label, text) = measure(|| {
            OutlinedTextField(
                Modifier::new(),
                String::new(),
                |_| {},
                OutlinedTextFieldConfig {
                    label: Some(LONG.into()),
                    ..Default::default()
                },
            )
        });

        assert!(
            label.x + label.w <= container.x + container.w,
            "label runs past the field: {label:?} vs {container:?}"
        );
        assert!(
            text.len() < LONG.len(),
            "the label should be truncated, got {text:?}"
        );
    }

    #[test]
    fn a_short_label_is_left_alone() {
        let (container, label, text) = measure(|| {
            TextField(
                Modifier::new(),
                String::new(),
                |_| {},
                TextFieldConfig {
                    label: Some("Email".into()),
                    ..Default::default()
                },
            )
        });

        assert_eq!(text, "Email");
        assert!(
            label.w < container.w,
            "a short label does not fill the field"
        );
    }

    #[test]
    fn floated_label_does_not_touch_input_text() {
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        let r = scope.run(|| {
            with_density(Density { scale: 1.0 }, || {
                let view = TextField(
                    Modifier::new(),
                    "ff".into(),
                    |_| {},
                    TextFieldConfig {
                        label: Some("Search".into()),
                        ..Default::default()
                    },
                );
                let mut engine = LayoutEngine::new();
                let (scene, _, _) = engine.layout_frame(
                    &view,
                    (320, 200),
                    &HashMap::new(),
                    &Interactions::default(),
                    None,
                );
                let mut input_y = 0.0f32;
                let mut label_bottom = 0.0f32;
                for n in &scene.nodes {
                    if let SceneNode::Text { rect, text, .. } = n {
                        if text.as_ref() == "ff" {
                            input_y = rect.y;
                        }
                        if text.as_ref() == "Search" {
                            label_bottom = rect.y + rect.h;
                        }
                    }
                }
                (input_y, label_bottom)
            })
        });
        drop(guard);
        scope.dispose();
        let (input_y, label_bottom) = r;
        assert!(
            input_y >= label_bottom,
            "input text ({input_y}) must start at or below the floated label box end ({label_bottom})"
        );
    }

    #[test]
    fn password_accessibility_value_is_transformed() {
        let transformation: Rc<dyn VisualTransformation> =
            Rc::new(PasswordVisualTransformation::default());
        assert_eq!(
            accessible_value("secret", Some(&transformation)),
            Some("••••••".into())
        );
    }
}

fn secure_keyboard_options(mut options: KeyboardOptions) -> KeyboardOptions {
    if matches!(
        options.keyboard_type,
        KeyboardType::Unspecified | KeyboardType::Text
    ) {
        options.keyboard_type = KeyboardType::Password;
    }
    options.fill_unspecified_values_with(Some(&KeyboardOptions::SECURE_TEXT_FIELD))
}

pub fn SecureTextField(
    modifier: Modifier,
    value: String,
    on_value_change: impl Fn(String) + 'static,
    config: TextFieldConfig,
) -> View {
    let mut config = config;
    config.keyboard_options = secure_keyboard_options(config.keyboard_options);
    config.single_line = true;
    config.sensitive = true;
    if config.visual_transformation.is_none() {
        config.visual_transformation = match config.text_obfuscation_mode {
            TextObfuscationMode::Visible => None,
            TextObfuscationMode::RevealLastTyped => {
                Some(Rc::new(RevealLastTypedVisualTransformation::default()))
            }
            TextObfuscationMode::Hidden | TextObfuscationMode::System => {
                Some(Rc::new(PasswordVisualTransformation::default()))
            }
        };
    }
    TextField(modifier, value, on_value_change, config)
}

pub fn OutlinedSecureTextField(
    modifier: Modifier,
    value: String,
    on_value_change: impl Fn(String) + 'static,
    config: OutlinedTextFieldConfig,
) -> View {
    let mut config = config;
    config.keyboard_options = secure_keyboard_options(config.keyboard_options);
    config.single_line = true;
    config.sensitive = true;
    if config.visual_transformation.is_none() {
        config.visual_transformation = match config.text_obfuscation_mode {
            TextObfuscationMode::Visible => None,
            TextObfuscationMode::RevealLastTyped => {
                Some(Rc::new(RevealLastTypedVisualTransformation::default()))
            }
            TextObfuscationMode::Hidden | TextObfuscationMode::System => {
                Some(Rc::new(PasswordVisualTransformation::default()))
            }
        };
    }
    OutlinedTextField(modifier, value, on_value_change, config)
}

pub fn OutlinedSecureTextFieldState(
    modifier: Modifier,
    state: Rc<RefCell<TextFieldState>>,
    on_value_change: impl Fn(String) + 'static,
    config: OutlinedTextFieldConfig,
) -> View {
    let mut config = config;
    config.keyboard_options = secure_keyboard_options(config.keyboard_options);
    config.single_line = true;
    config.sensitive = true;
    if config.visual_transformation.is_none() {
        config.visual_transformation = match config.text_obfuscation_mode {
            TextObfuscationMode::Visible => None,
            TextObfuscationMode::RevealLastTyped => {
                Some(Rc::new(RevealLastTypedVisualTransformation::default()))
            }
            TextObfuscationMode::Hidden | TextObfuscationMode::System => {
                Some(Rc::new(PasswordVisualTransformation::default()))
            }
        };
    }
    OutlinedTextFieldState(modifier, state, on_value_change, config)
}
