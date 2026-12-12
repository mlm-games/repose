#![allow(non_snake_case)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use repose_core::*;
use repose_ui::{
    BasicTextField, Box, Column, Row, Text, TextFieldConfig as BasicTextFieldConfig,
    TextFieldState, TextStyle, ViewExt, ZStack,
    anim::{animate_color, animate_f32},
    layout::TEXT_LINE_LEADING_PX,
    textfield::{TextMeasureConfig, measure_text},
};

use super::l10n::{self, MaterialString};
use super::*;

static OTF_COUNTER: AtomicU64 = AtomicU64::new(0);
static OTFS_COUNTER: AtomicU64 = AtomicU64::new(0);
static TF_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Y offset for a floating label `Text` whose glyphs should be centered on
/// `ink_center_px`: a `Text` line box is the font size plus
/// [`TEXT_LINE_LEADING_PX`] and the glyphs sit centered inside it.
fn label_box_top(ink_center_px: f32, font_px: f32) -> Dp {
    Px(ink_center_px - (font_px + TEXT_LINE_LEADING_PX) / 2.0).to_dp()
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
    let prev = remember_with_key(format!("{anim_key}:placeholder_phase"), || {
        Cell::new(None::<PlaceholderPhase>)
    });
    let prev_phase = prev.get();
    let spec = match (prev_phase, phase) {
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
    if prev_phase != Some(phase) {
        prev.set(Some(phase));
    }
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
        .align_items(AlignItems::CENTER)
        .justify_content(JustifyContent::CENTER))
    .child(with_content_color(color, move || icon))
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
    visual_transformation.map(|transformation| {
        transformation
            .filter(&AnnotatedString::new(value.to_string(), vec![]))
            .text
            .text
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
        }
    }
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

/// Configuration for an `OutlinedTextField`.
#[derive(Clone)]
pub struct OutlinedTextFieldConfig {
    /// Floating label shown above the input when the field has text or is focused.
    /// When set, this acts as the visual placeholder (the TextField's own placeholder
    /// is suppressed). When the label floats, it animates to the top border.
    pub label: Option<String>,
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
    /// Supporting text shown below the field.
    pub supporting_text: Option<String>,
    /// Static text prefix inside the field, before the input.
    pub prefix: Option<String>,
    /// Static text suffix inside the field, after the input.
    pub suffix: Option<String>,
    /// Called when the user presses Enter on a single-line field.
    pub on_submit: Option<Rc<dyn Fn(String)>>,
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
            placeholder: None,
            shape_radius: None,
            leading_icon: None,
            trailing_icon: None,
            single_line: true,
            min_lines: 1,
            max_lines: usize::MAX,
            is_error: false,
            enabled: true,
            read_only: false,
            sensitive: false,
            visual_transformation: None,
            supporting_text: None,
            prefix: None,
            suffix: None,
            on_submit: None,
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
    let has_label = label_str.is_some();

    // Unique stable animation key (label text collides when two fields share a label)
    let id = *remember(|| OTF_COUNTER.fetch_add(1, Ordering::Relaxed));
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
    let float_t = animate_f32(
        anim_key.clone(),
        if should_float { 1.0 } else { 0.0 },
        theme().motion.fast_spatial,
    );

    let tf_placeholder = config.placeholder.clone().unwrap_or_default();

    let mut input_modifier = Modifier::new().flex_grow(1.0);
    input_modifier.focus_requester = modifier.focus_requester.take();
    let limits = text_field_line_limits(config.single_line, config.min_lines, config.max_lines);
    let (limits_min, limits_max) = match limits {
        TextFieldLineLimits::SingleLine => (1, 1),
        TextFieldLineLimits::MultiLine {
            min_height_in_lines,
            max_height_in_lines,
        } => (min_height_in_lines, max_height_in_lines),
    };
    let text_input = View::new(0, ViewKind::Box)
        .modifier(input_modifier.text_input(TextInputConfig {
            hint: tf_placeholder,
            multiline: !config.single_line,
            line_limits: Some(limits),
            min_lines: limits_min,
            max_lines: Some(limits_max),
            on_change: Some(Rc::new(on_value_change) as _),
            on_submit: config.on_submit.clone().map(|f| {
                let f = f.clone();
                Rc::new(move |s| f(s)) as Rc<dyn Fn(String)>
            }),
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
            text_style: Some(repose_core::TextStyle {
                color: Some(resolved_field_text_color(
                    &config.colors,
                    config.enabled,
                    config.is_error,
                    is_focused,
                    value.is_empty(),
                )),
                ..Default::default()
            }),
            ..Default::default()
        }))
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
pub fn OutlinedTextFieldState(
    mut modifier: Modifier,
    state: Rc<RefCell<TextFieldState>>,
    on_value_change: impl Fn(String) + 'static,
    config: OutlinedTextFieldConfig,
) -> View {
    let label_str: Option<Rc<str>> = config.label.clone().map(Rc::from);
    let has_label = label_str.is_some();

    // Unique stable animation key (label text collides when two fields share a label)
    let id = *remember(|| OTFS_COUNTER.fetch_add(1, Ordering::Relaxed));
    let anim_key = format!("otfs_{id}");

    let focus_tracker: Rc<Cell<bool>> = match config.focus_tracker.clone() {
        Some(ft) => ft,
        None => remember_with_key(format!("otf_focus_{}", anim_key), || Cell::new(false)),
    };
    let is_focused = focus_tracker.get();
    let has_content = !state.borrow().text.is_empty();
    let should_float = has_content || is_focused;
    let float_t = animate_f32(
        anim_key.clone(),
        if should_float { 1.0 } else { 0.0 },
        theme().motion.fast_spatial,
    );

    let tf_placeholder = config.placeholder.clone().unwrap_or_default();

    let text_value = state.borrow().text.clone();
    let semantic_value = accessible_value(&text_value, config.visual_transformation.as_ref());
    let mut input_modifier = Modifier::new().flex_grow(1.0);
    input_modifier.focus_requester = modifier.focus_requester.take();
    let mut text_input = BasicTextField(
        state,
        input_modifier,
        tf_placeholder,
        BasicTextFieldConfig {
            center_hint_when_empty: config.center_placeholder_when_empty,
            text_style: repose_core::TextStyle {
                color: Some(resolved_field_text_color(
                    &config.colors,
                    config.enabled,
                    config.is_error,
                    is_focused,
                    text_value.is_empty(),
                )),
                ..Default::default()
            },
            cursor_brush: Some(repose_core::Brush::Solid(resolved_cursor_color(
                &config.colors,
                config.is_error,
            ))),
            hint_alpha: placeholder_alpha(&anim_key, is_focused, text_value.is_empty(), has_label),
            line_limits: text_field_line_limits(
                config.single_line,
                config.min_lines,
                config.max_lines,
            ),
            on_change: Some(Rc::new(on_value_change)),
            on_submit: config.on_submit.clone(),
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
    let has_label = label_str.is_some();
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

    // Label font size: 16sp (expanded, inside) -> 12sp (minimized, at border)
    let label_size = Sp(16.0 - 4.0 * float_t);

    // Label Y: expanded centered within the field -> minimized centered on the
    // top border. Both are glyph centers, so the box top is half a line box
    // above them.
    let label_start_y = label_box_top(
        OutlinedTextFieldDefaults::MIN_HEIGHT.to_px().0 / 2.0,
        label_size.to_px().0,
    );
    let label_end_y = if has_label {
        label_box_top(0.0, label_size.to_px().0)
    } else {
        Dp::ZERO
    };
    let label_y = Dp(label_start_y.0 + (label_end_y.0 - label_start_y.0) * float_t);

    // The expanded label shares the input inset; the cutout sits at the border padding.
    let has_leading_icon = config.leading_icon.is_some();
    let has_trailing_icon = config.trailing_icon.is_some();
    let label_start_x = text_field_side_padding(has_leading_icon)
        + if has_leading_icon {
            TEXT_FIELD_ICON_SLOT
        } else {
            Dp::ZERO
        };
    let label_end_x = TEXT_FIELD_PADDING;
    let label_x = label_start_x - (label_start_x - label_end_x) * float_t;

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

    // Outer Stack holds both the clipped content and the unclipped label.
    // The label sits outside the clipped Box so it can extend above the border.
    let label_cutout = label_str.as_ref().map(|lbl| {
        let font_px = label_size.to_px().0;
        let m = measure_text(lbl, font_px, TextMeasureConfig::default());
        let text_width_px = m.content_width();
        let text_width_dp = Px(text_width_px).to_dp();
        let pad = Dp(4.0);
        // The notch follows the glyphs, not the line box, so a label resting
        // inside the field does not nick the top border.
        let ink_top = label_y + Px(TEXT_LINE_LEADING_PX / 2.0).to_dp();
        let ink_h = Px(font_px).to_dp();
        (
            label_x - pad,
            ink_top - pad,
            label_x + text_width_dp + pad,
            ink_top + ink_h + pad,
        )
    });

    let inner_max_height = modifier
        .max_height
        .map(|h| (h - if has_label { Dp(8.0) } else { Dp::ZERO }).max(Dp::ZERO));
    let mut zstack_mod = Modifier::new()
        .fill_max_width()
        .min_width(TextFieldDefaults::MIN_WIDTH)
        .min_height(OutlinedTextFieldDefaults::MIN_HEIGHT);
    if let Some(max_height) = inner_max_height {
        zstack_mod = zstack_mod.max_height(max_height);
    }
    Column(
        modifier
            .min_width(OutlinedTextFieldDefaults::MIN_WIDTH)
            .padding_values(PaddingValues {
                top: if has_label { Dp(8.0) } else { Dp::ZERO },
                ..Default::default()
            }),
    )
    .child((
        ZStack(zstack_mod)
        .child((
            Box(Modifier::new()
                .fill_max_size()
                .clip_rounded(radius)
                .background(container_bg)),
            if has_label {
                let mut bm = Modifier::new().fill_max_size().clip_rounded(radius).border(
                    Dp(border_w),
                    border_color,
                    radius,
                );
                if let Some((l, t, r, b)) = label_cutout {
                    bm = bm.clip_rect(l, t, r, b, ClipOp::Difference);
                }
                Box(bm)
            } else {
                Box(Modifier::new().fill_max_size().clip_rounded(radius).border(
                    Dp(border_w),
                    border_color,
                    radius,
                ))
            },
            Row(Modifier::new()
                .fill_max_size()
                .padding_values(PaddingValues {
                    left: Dp::ZERO,
                    right: Dp::ZERO,
                    top: top_pad,
                    bottom: bottom_pad,
                })
                .align_items(if config.single_line {
                    AlignItems::CENTER
                } else {
                    AlignItems::START
                }))
            .with_children({
                let mut children = vec![
                    text_field_icon(lead_c, config.leading_icon.clone()),
                    Box(Modifier::new().width(text_field_side_padding(has_leading_icon))),
                ];
                if let Some(prefix) = config.prefix.as_ref() {
                    children.push(
                        Text(prefix.clone())
                            .color(prefix_color)
                            .size(th.typography.body_large)
                            .single_line(),
                    );
                    children.push(Box(Modifier::new().width(Dp(2.0))));
                }
                children.push(with_content_color(text_c, move || text_input));
                if let Some(suffix) = config.suffix.as_ref() {
                    children.push(Box(Modifier::new().width(Dp(2.0))));
                    children.push(
                        Text(suffix.clone())
                            .color(suffix_color)
                            .size(th.typography.body_large)
                            .single_line(),
                    );
                }
                children.push(Box(
                    Modifier::new().width(text_field_side_padding(has_trailing_icon))
                ));
                children.push(text_field_icon(trail_c, config.trailing_icon.clone()));
                children
            }),
            if let Some(lbl) = label_str {
                Box(Modifier::new()
                    .fill_max_width()
                    .padding_values(PaddingValues {
                        left: label_x,
                        right: Dp(20.0),
                        top: Dp(0.0),
                        bottom: Dp(0.0),
                    })
                    .absolute()
                    .inset(None, Some(label_y), None, None))
                .child(
                    Text(lbl.as_ref().to_string())
                        .color(label_color)
                        .size(label_size)
                        .single_line()
                        .overflow_ellipsize(),
                )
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
    /// Supporting text shown below the field.
    pub supporting_text: Option<String>,
    /// Static text prefix inside the field, before the input.
    pub prefix: Option<String>,
    /// Static text suffix inside the field, after the input.
    pub suffix: Option<String>,
    pub on_submit: Option<Rc<dyn Fn(String)>>,
    pub colors: Option<TextFieldColors>,
    pub center_placeholder_when_empty: bool,
}

impl Default for TextFieldConfig {
    fn default() -> Self {
        Self {
            label: None,
            placeholder: None,
            leading_icon: None,
            trailing_icon: None,
            single_line: true,
            min_lines: 1,
            max_lines: usize::MAX,
            is_error: false,
            enabled: true,
            read_only: false,
            sensitive: false,
            visual_transformation: None,
            supporting_text: None,
            prefix: None,
            suffix: None,
            on_submit: None,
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
    let has_label = label_str.is_some();

    let id = *remember(|| TF_COUNTER.fetch_add(1, Ordering::Relaxed));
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
            let enf = config.enabled && is_focused;
            let ind = tc.indicator_color(config.enabled, config.is_error, enf);
            let lb = tc.label_color(config.enabled, config.is_error, enf);
            let bg = tc.container_color(config.enabled, config.is_error, enf);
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
            let bg = th.surface_container_highest;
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

    let label_size = Sp(16.0 - 4.0 * float_t);

    // Container padding matches reference: 8dp top/bottom with label, 16dp without
    let (top_pad, bottom_pad) = if has_label {
        (Dp(8.0), Dp(8.0))
    } else {
        (Dp(16.0), Dp(16.0))
    };

    // Expanded: glyphs centered in the field. Minimized: glyphs starting at the
    // container's top padding, where the filled variant parks the label.
    let label_font_px = label_size.to_px().0;
    let label_start_y = label_box_top(TextFieldDefaults::MIN_HEIGHT.to_px().0 / 2.0, label_font_px);
    let label_end_y = if has_label {
        label_box_top(top_pad.to_px().0 + label_font_px / 2.0, label_font_px)
    } else {
        Dp::ZERO
    };
    let label_y = Dp(label_start_y.0 + (label_end_y.0 - label_start_y.0) * float_t);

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

    let limits = text_field_line_limits(config.single_line, config.min_lines, config.max_lines);
    let (limits_min, limits_max) = match limits {
        TextFieldLineLimits::SingleLine => (1, 1),
        TextFieldLineLimits::MultiLine {
            min_height_in_lines,
            max_height_in_lines,
        } => (min_height_in_lines, max_height_in_lines),
    };
    let text_input = View::new(0, ViewKind::Box)
        .modifier(Modifier::new().flex_grow(1.0).text_input(TextInputConfig {
            hint: tf_placeholder,
            multiline: !config.single_line,
            line_limits: Some(limits),
            min_lines: limits_min,
            max_lines: Some(limits_max),
            on_change: Some(Rc::new(on_value_change) as _),
            on_submit: config.on_submit.clone().map(|f| {
                let f = f.clone();
                Rc::new(move |s| f(s)) as Rc<dyn Fn(String)>
            }),
            focus_tracker: Some(focus_tracker),
            value: value.clone(),
            center_hint_when_empty: config.center_placeholder_when_empty,
            hint_alpha: placeholder_alpha(&anim_key, is_focused, value.is_empty(), has_label),
            visual_transformation: config.visual_transformation.clone(),
            enabled: config.enabled,
            read_only: config.read_only,
            sensitive: config.sensitive,
            cursor_color: Some(resolved_cursor_color(&config.colors, config.is_error)),
            text_style: Some(repose_core::TextStyle {
                color: Some(resolved_field_text_color(
                    &config.colors,
                    config.enabled,
                    config.is_error,
                    is_focused,
                    value.is_empty(),
                )),
                ..Default::default()
            }),
            ..Default::default()
        }))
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

    let mut zstack_mod = Modifier::new()
        .fill_max_width()
        .min_width(TextFieldDefaults::MIN_WIDTH)
        .min_height(TextFieldDefaults::MIN_HEIGHT);
    if let Some(max_height) = modifier.max_height {
        zstack_mod = zstack_mod.max_height(max_height);
    }
    Column(modifier.min_width(TextFieldDefaults::MIN_WIDTH)).child((
        ZStack(zstack_mod)
        .child((
            // Container: top-rounded only (M3 filled shape)
            Box(Modifier::new()
                .fill_max_size()
                .clip_rounded_radii([
                    Dp::ZERO,              // BL
                    Dp::ZERO,              // BR
                    th.shapes.extra_small, // TR
                    th.shapes.extra_small, // TL
                ])
                .background(container_bg)),
            // Input row. Compose places the input at `top padding + label height`,
            // i.e. directly beneath the floated label with a visible gap. The
            // extra top padding (half the label's line height) shifts the
            // vertically-centered input down by that amount so it doesn't touch
            // the label ink.
            Row(Modifier::new()
                .fill_max_size()
                .padding_values(PaddingValues {
                    left: Dp::ZERO,
                    right: Dp::ZERO,
                    top: if has_label {
                        top_pad + Dp(8.0)
                    } else {
                        top_pad
                    },
                    bottom: bottom_pad,
                })
                .align_items(if config.single_line {
                    AlignItems::CENTER
                } else {
                    AlignItems::START
                }))
            .child((
                text_field_icon(lead_c, config.leading_icon.clone()),
                Box(Modifier::new().width(text_field_side_padding(has_leading_icon))),
                config
                    .prefix
                    .as_ref()
                    .map(|p| {
                        Text(p.clone())
                            .color(prefix_color)
                            .size(th.typography.body_large)
                            .single_line()
                            .modifier(Modifier::new().padding_values(PaddingValues {
                                right: Dp(2.0),
                                ..Default::default()
                            }))
                    })
                    .unwrap_or(Box(Modifier::new())),
                with_content_color(text_c, move || text_input),
                config
                    .suffix
                    .as_ref()
                    .map(|s| {
                        Text(s.clone())
                            .color(suffix_color)
                            .size(th.typography.body_large)
                            .single_line()
                            .modifier(Modifier::new().padding_values(PaddingValues {
                                left: Dp(2.0),
                                ..Default::default()
                            }))
                    })
                    .unwrap_or(Box(Modifier::new())),
                Box(Modifier::new().width(text_field_side_padding(has_trailing_icon))),
                text_field_icon(trail_c, config.trailing_icon.clone()),
            )),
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
            if let Some(lbl) = label_str {
                Box(Modifier::new()
                    .fill_max_width()
                    .padding_values(PaddingValues {
                        left: label_x,
                        right: Dp(16.0),
                        top: Dp(0.0),
                        bottom: Dp(0.0),
                    })
                    .absolute()
                    .inset(None, Some(label_y), None, None))
                .child(
                    Text(lbl.as_ref().to_string())
                        .color(label_color)
                        .size(label_size)
                        .single_line()
                        .overflow_ellipsize(),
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

pub fn SecureTextField(
    modifier: Modifier,
    value: String,
    on_value_change: impl Fn(String) + 'static,
    config: TextFieldConfig,
) -> View {
    let mut config = config;
    config.single_line = true;
    config.sensitive = true;
    if config.visual_transformation.is_none() {
        config.visual_transformation = Some(Rc::new(PasswordVisualTransformation::default()));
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
    config.single_line = true;
    config.sensitive = true;
    if config.visual_transformation.is_none() {
        config.visual_transformation = Some(Rc::new(PasswordVisualTransformation::default()));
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
    config.single_line = true;
    config.sensitive = true;
    if config.visual_transformation.is_none() {
        config.visual_transformation = Some(Rc::new(PasswordVisualTransformation::default()));
    }
    OutlinedTextFieldState(modifier, state, on_value_change, config)
}
