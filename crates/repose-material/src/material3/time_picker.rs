#![allow(non_snake_case)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use repose_core::*;
use repose_ui::anim_ext::{Crossfade, CrossfadeConfig};
use repose_ui::{Box, Column, Row, Spacer, Text, TextStyle, ViewExt, ZStack};

use super::l10n::{self, MaterialString};
use super::*;
use crate::{Icon, Symbol};

struct TimeParts {
    hour: Signal<u32>,
    hour_normalizer: RefCell<Option<SubGuard<u32>>>,
}

fn install_hour_normalizer(parts: &Rc<TimeParts>) {
    let weak = Rc::downgrade(parts);
    let hour_normalizer = parts.hour.subscribe_guard(move |hour| {
        let Some(parts) = weak.upgrade() else { return };
        let normalized = display_hour(*hour);
        if *hour != normalized {
            parts.hour.set_neq(normalized);
        }
    });
    *parts.hour_normalizer.borrow_mut() = Some(hour_normalizer);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TimePickerField {
    Hour,
    Minute,
}

/// Whether [`TimePicker`] shows the dial or text input fields.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TimePickerDisplayMode {
    Dial,
    Input,
}

/// State for `TimePicker` - manages selected hour and minute.
pub struct TimePickerState {
    pub hour: Signal<u32>,
    pub minute: Signal<u32>,
    pub is_am: Signal<bool>,
    pub selected_field: Signal<TimePickerField>,
    pub display_mode: Signal<TimePickerDisplayMode>,
    id: u64,
    _parts: Rc<TimeParts>,
}

impl TimePickerState {
    pub fn new(hour: u32, minute: u32) -> Self {
        let hour = hour % 24;
        let is_am = hour < 12;
        let hour = signal(display_hour(hour));
        let parts = Rc::new(TimeParts {
            hour: hour.clone(),
            hour_normalizer: RefCell::new(None),
        });
        install_hour_normalizer(&parts);
        Self {
            hour,
            minute: signal(minute.min(59)),
            is_am: signal(is_am),
            selected_field: signal(TimePickerField::Hour),
            display_mode: signal(TimePickerDisplayMode::Dial),
            id: unique_component_id(),
            _parts: parts,
        }
    }

    pub fn set_hour(&self, hour: u32) {
        let hour24 = hour % 24;
        repose_core::reactive::batch(|| {
            self.is_am.set_neq(hour24 < 12);
            self.hour.set_neq(display_hour(hour24));
            self.selected_field.set_neq(TimePickerField::Hour);
        });
    }

    fn set_display_hour(&self, hour: u32) {
        repose_core::reactive::batch(|| {
            self.hour.set_neq(display_hour(hour));
            self.selected_field.set_neq(TimePickerField::Hour);
        });
    }

    pub fn set_minute(&self, minute: u32) {
        repose_core::reactive::batch(|| {
            self.minute.set_neq(minute.min(59));
            self.selected_field.set_neq(TimePickerField::Minute);
        });
    }

    pub fn key(&self, suffix: &str) -> String {
        format!("time-picker:{}_{}", self.id, suffix)
    }

    pub fn set_display_mode(&self, mode: TimePickerDisplayMode) {
        self.display_mode.set_neq(mode);
    }

    pub fn set_period(&self, is_am: bool) {
        self.is_am.set_neq(is_am);
    }

    pub fn display_hour(&self) -> u32 {
        display_hour(self.hour.get())
    }

    pub fn selected_time(&self) -> (u32, u32) {
        let h = self.display_hour();
        let hour = if self.is_am.get() {
            if h == 12 { 0 } else { h }
        } else if h == 12 {
            12
        } else {
            h + 12
        };
        (hour, self.minute.get().min(59))
    }
}

fn display_hour(hour: u32) -> u32 {
    let hour = hour % 12;
    if hour == 0 { 12 } else { hour }
}

/// Layout types for [`TimePicker`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum TimePickerLayoutType {
    Horizontal,
    Vertical,
}

/// Colors for [`TimePicker`].
#[derive(Clone)]
pub struct TimePickerColors {
    pub clock_dial_color: Color,
    pub clock_dial_selected_content_color: Color,
    pub clock_dial_unselected_content_color: Color,
    pub selector_color: Color,
    pub container_color: Color,
    pub period_selector_border_color: Color,
    pub period_selector_selected_container_color: Color,
    pub period_selector_unselected_container_color: Color,
    pub period_selector_selected_content_color: Color,
    pub period_selector_unselected_content_color: Color,
    pub time_selector_selected_container_color: Color,
    pub time_selector_unselected_container_color: Color,
    pub time_selector_selected_content_color: Color,
    pub time_selector_unselected_content_color: Color,
}

impl TimePickerColors {
    /// Vibrant colour set (Compose `TimePickerDefaults.vibrantColors`).
    pub fn vibrant_colors() -> Self {
        let th = theme();
        Self {
            clock_dial_color: th.surface_container_lowest,
            container_color: th.surface_container,
            period_selector_selected_container_color: th.primary_container,
            period_selector_unselected_container_color: th.surface_container_lowest,
            period_selector_selected_content_color: th.on_primary_container,
            time_selector_selected_container_color: th.surface_container_lowest,
            time_selector_unselected_container_color: th.surface_container_lowest,
            time_selector_selected_content_color: th.primary,
            time_selector_unselected_content_color: th.on_surface,
            ..Self::default()
        }
    }
}

impl Default for TimePickerColors {
    fn default() -> Self {
        Self {
            clock_dial_color: TimePickerDefaults::clock_dial_color(),
            clock_dial_selected_content_color:
                TimePickerDefaults::clock_dial_selected_content_color(),
            clock_dial_unselected_content_color:
                TimePickerDefaults::clock_dial_unselected_content_color(),
            selector_color: TimePickerDefaults::selector_color(),
            container_color: TimePickerDefaults::container_color(),
            period_selector_border_color: TimePickerDefaults::period_selector_border_color(),
            period_selector_selected_container_color:
                TimePickerDefaults::period_selector_selected_container_color(),
            period_selector_unselected_container_color:
                TimePickerDefaults::period_selector_unselected_container_color(),
            period_selector_selected_content_color:
                TimePickerDefaults::period_selector_selected_content_color(),
            period_selector_unselected_content_color:
                TimePickerDefaults::period_selector_unselected_content_color(),
            time_selector_selected_container_color:
                TimePickerDefaults::time_selector_selected_container_color(),
            time_selector_unselected_container_color:
                TimePickerDefaults::time_selector_unselected_container_color(),
            time_selector_selected_content_color:
                TimePickerDefaults::time_selector_selected_content_color(),
            time_selector_unselected_content_color:
                TimePickerDefaults::time_selector_unselected_content_color(),
        }
    }
}

/// Configuration for [`TimePicker`].
#[derive(Clone)]
pub struct TimePickerConfig {
    pub modifier: Modifier,
    pub colors: TimePickerColors,
    pub layout_type: TimePickerLayoutType,
    pub confirm_label: String,
    pub dismiss_label: String,
    pub show_mode_toggle: bool,
    /// Whether the picker draws its own confirm/dismiss row. Compose keeps
    /// those in the dialog, so a dialog may take them over.
    pub show_actions: bool,
    /// Shape of the hour/minute selector fields (Compose `TimePickerShapes`).
    pub time_field_shape: Option<Dp>,
    /// Shape of the AM/PM toggle (Compose `TimePickerShapes`).
    pub period_selector_shape: Option<Dp>,
}

impl Default for TimePickerConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            colors: TimePickerColors::default(),
            layout_type: TimePickerLayoutType::Vertical,
            confirm_label: TimePickerDefaults::CONFIRM_LABEL.to_string(),
            dismiss_label: TimePickerDefaults::DISMISS_LABEL.to_string(),
            show_mode_toggle: true,
            show_actions: true,
            time_field_shape: None,
            period_selector_shape: None,
        }
    }
}

fn time_selector_box(
    state: &Rc<TimePickerState>,
    field: TimePickerField,
    value: u32,
    active: bool,
    colors: &TimePickerColors,
    shape_radius: Dp,
) -> View {
    let label = match field {
        TimePickerField::Hour => l10n::get(MaterialString::TimePickerHourSelection),
        TimePickerField::Minute => l10n::get(MaterialString::TimePickerMinuteSelection),
    };
    let (bg, fg) = if active {
        (
            colors.time_selector_selected_container_color,
            colors.time_selector_selected_content_color,
        )
    } else {
        (
            colors.time_selector_unselected_container_color,
            colors.time_selector_unselected_content_color,
        )
    };
    let st = state.clone();
    Box(Modifier::new()
        .size(
            TimePickerDefaults::TIME_SELECTOR_CONTAINER_WIDTH,
            TimePickerDefaults::TIME_SELECTOR_CONTAINER_HEIGHT,
        )
        .content_alignment(Alignment::Center)
        .clip_rounded(shape_radius)
        .background(bg)
        .indication(crate::ripple::ripple(crate::ripple::RippleConfig {
            color: Some(fg),
            bounded: true,
            ..Default::default()
        }))
        .clickable()
        .on_click(move || st.selected_field.set_neq(field))
        .semantics(Semantics {
            role: Role::Button,
            label: Some(label.into()),
            enabled: true,
            selected: Some(active),
            value: Some(format!("{value:02}")),
            ..Default::default()
        }))
    .child(
        Text(format!("{value:02}"))
            .size(theme().typography.display_large)
            .color(fg)
            .single_line(),
    )
}

fn time_separator() -> View {
    Box(Modifier::new()
        .width(Dp(24.0))
        .content_alignment(Alignment::Center))
    .child(
        Text(":")
            .size(theme().typography.display_large)
            .color(TimePickerDefaults::time_selector_separator_color())
            .single_line(),
    )
}

fn period_toggle(
    state: &Rc<TimePickerState>,
    colors: &TimePickerColors,
    horizontal: bool,
    height: f32,
    radius: Dp,
) -> View {
    let is_am = state.is_am.get();
    let outline = colors.period_selector_border_color;
    let mut halves: Vec<View> = Vec::new();
    for seg_am in [true, false] {
        let selected = seg_am == is_am;
        let fg = if selected {
            colors.period_selector_selected_content_color
        } else {
            colors.period_selector_unselected_content_color
        };
        let st = state.clone();
        let label = l10n::get(if seg_am {
            MaterialString::TimePickerAM
        } else {
            MaterialString::TimePickerPM
        });
        // Each half fills the pill across the short axis, exactly like the
        // TextButtons Compose measures into the toggle.
        halves.push(
            Box(Modifier::new()
                .flex_grow(1.0)
                .then(if horizontal {
                    Modifier::new().fill_max_height()
                } else {
                    Modifier::new().fill_max_width()
                })
                .background(if selected {
                    colors.period_selector_selected_container_color
                } else {
                    colors.period_selector_unselected_container_color
                })
                .align_items(AlignItems::CENTER)
                .justify_content(JustifyContent::CENTER)
                .indication(crate::ripple::ripple(crate::ripple::RippleConfig {
                    color: Some(fg),
                    bounded: true,
                    ..Default::default()
                }))
                .clickable()
                .on_click(move || st.set_period(seg_am))
                .semantics(Semantics {
                    role: Role::RadioButton,
                    label: Some(label.clone()),
                    enabled: true,
                    selected: Some(selected),
                    checked: Some(selected),
                    ..Default::default()
                }))
            .child(
                Text(label)
                    .size(theme().typography.title_medium)
                    .color(fg)
                    .single_line(),
            ),
        );
    }
    // The separator sits centered on the shared edge of the two halves,
    // on top of them (Compose places its spacer at half - width / 2).
    if horizontal {
        let width = TimePickerDefaults::PERIOD_SELECTOR_HORIZONTAL_WIDTH;
        Box(Modifier::new()
            .size(width, Dp(height))
            .clip_rounded(radius)
            .border(Dp(1.0), outline, radius))
        .child((
            Row(Modifier::new()
                .size(width, Dp(height)))
            .child(halves),
            Box(Modifier::new()
                .absolute()
                .inset(Some(width * 0.5 - Dp(0.5)), Some(Dp::ZERO), None, None)
                .size(Dp(1.0), Dp(height))
                .background(outline)),
        ))
    } else {
        let width = TimePickerDefaults::PERIOD_SELECTOR_VERTICAL_WIDTH;
        Box(Modifier::new()
            .size(width, Dp(height))
            .clip_rounded(radius)
            .border(Dp(1.0), outline, radius))
        .child((
            Column(Modifier::new().size(width, Dp(height))).child(halves),
            Box(Modifier::new()
                .absolute()
                .inset(Some(Dp::ZERO), Some(Dp(height * 0.5) - Dp(0.5)), None, None)
                .size(width, Dp(1.0))
                .background(outline)),
        ))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum DialMode {
    Hour12,
    Hour24,
    Minute,
}

struct DialHand {
    angle: AnimatedValue<f32>,
    target: Option<f32>,
    tapped_hour: Option<u32>,
    advance: Option<timer::TimerHandle>,
}

impl DialHand {
    fn new(turns: f32, spec: AnimationSpec) -> Self {
        Self {
            angle: AnimatedValue::new(turns, spec),
            target: Some(turns),
            tapped_hour: None,
            advance: None,
        }
    }

    fn interrupt(&mut self) {
        self.tapped_hour = None;
        self.advance = None;
    }

    fn drag(&mut self, turns: f32) {
        self.angle.snap_to(turns);
        self.target = None;
        request_frame();
    }

    fn tap(&mut self, turns: f32) {
        let turns = turns.rem_euclid(1.0);
        let current = *self.angle.get();
        let delta = (turns - current + 0.5).rem_euclid(1.0) - 0.5;
        self.angle.set_spec(theme().motion.default_spatial);
        self.angle
            .set_target_with_velocity_value(current + delta, self.angle.current_velocity());
        self.target = Some(turns);
        request_frame();
    }

    fn frame(&mut self, turns: f32, dragging: bool, state: &Rc<TimePickerState>) -> f32 {
        if dragging {
            return *self.angle.get();
        }
        if self.target != Some(turns) {
            let current = *self.angle.get();
            let delta = (turns - current + 0.5).rem_euclid(1.0) - 0.5;
            self.angle.set_spec(theme().motion.default_spatial);
            self.angle
                .set_target_with_velocity_value(current + delta, self.angle.current_velocity());
            self.target = Some(turns);
        }
        if self.angle.update() {
            request_frame();
        } else if let Some(hour) = self.tapped_hour.take() {
            let weak = Rc::downgrade(state);
            self.advance = Some(timer::delay(
                std::time::Duration::from_millis(100),
                move || {
                    if let Some(state) = weak.upgrade()
                        && state.selected_field.get() == TimePickerField::Hour
                        && state.selected_time().0 == hour
                        && state.display_mode.get() == TimePickerDisplayMode::Dial
                    {
                        state.selected_field.set_neq(TimePickerField::Minute);
                        request_frame();
                    }
                },
            ));
        }
        *self.angle.get()
    }
}

fn clock_face(
    state: Rc<TimePickerState>,
    mode: DialMode,
    dial_size: f32,
    colors: &TimePickerColors,
) -> View {
    let (hour24, minute) = state.selected_time();
    let display_hour_val = state.display_hour();
    let selecting_hour = mode != DialMode::Minute;
    let divisions: u32 = if selecting_hour { 12 } else { 60 };
    let scale = dial_size / 256.0;
    let outer = 101.0 * scale;
    let inner = 69.0 * scale;
    let (sel_value, sel_radius) = match mode {
        DialMode::Hour12 => (display_hour_val % 12, outer),
        DialMode::Hour24 => (hour24 % 12, if hour24 >= 12 { inner } else { outer }),
        DialMode::Minute => (minute, outer),
    };
    let target_turns = sel_value as f32 / divisions as f32;
    let active_pointer = remember_with_key(state.key("dial-pointer"), || {
        Cell::new(None::<(PointerId, Vec2, bool)>)
    });
    let hand = remember_state_with_key(state.key("dial-hand"), || {
        DialHand::new(target_turns, theme().motion.default_spatial)
    });
    let dragging = active_pointer
        .get()
        .is_some_and(|(_, _, dragging)| dragging);
    let animated_turns = hand.borrow_mut().frame(target_turns, dragging, &state);
    let hand_angle = animated_turns * std::f32::consts::TAU;
    let (x, y) = (
        hand_angle.sin() * sel_radius,
        -hand_angle.cos() * sel_radius,
    );
    let circle = |diameter: f32, cx: f32, cy: f32, color: Color| {
        let c = dial_size / 2.0;
        Modifier::new()
            .size(Dp(diameter), Dp(diameter))
            .absolute()
            .inset(
                Some(Dp(c - diameter / 2.0 + cx)),
                Some(Dp(c - diameter / 2.0 + cy)),
                None,
                None,
            )
            .clip_rounded(Dp(diameter / 2.0))
            .background(color)
    };
    let center = dial_size / 2.0;
    let (normal_x, normal_y) = (-y / sel_radius, x / sel_radius);
    let track_fraction = 1.0 - 24.0 * scale / sel_radius;
    let track = ShapePath::new()
        .move_to(Dp(center + normal_x), Dp(center + normal_y))
        .line_to(
            Dp(center + x * track_fraction + normal_x),
            Dp(center + y * track_fraction + normal_y),
        )
        .line_to(
            Dp(center + x * track_fraction - normal_x),
            Dp(center + y * track_fraction - normal_y),
        )
        .line_to(Dp(center - normal_x), Dp(center - normal_y))
        .close();
    let mut face = vec![
        Box(Modifier::new()
            .size(Dp(dial_size), Dp(dial_size))
            .background_shape_color(colors.selector_color, Shape::path(track))),
        Box(circle(48.0 * scale, x, y, colors.selector_color)),
        Box(circle(8.0, 0.0, 0.0, colors.selector_color)),
    ];

    struct DialLabel {
        pos: u32,
        text: String,
        radius: f32,
        tick_selected: bool,
        logic: u32,
    }
    let cf_state = state.clone();
    let cf_colors = colors.clone();
    let cf_hand = hand.clone();
    let labels_layer = move |m: DialMode| -> View {
        let st = cf_state.clone();
        let colors = cf_colors.clone();
        let divisions: u32 = if m == DialMode::Minute { 60 } else { 12 };
        let angle =
            |value: u32| (value % divisions) as f32 * std::f32::consts::TAU / divisions as f32;
        let point = |value: u32, radius: f32| {
            let (x, y) = angle(value).sin_cos();
            (x * radius, -y * radius)
        };
        let labels: Vec<DialLabel> = match m {
            DialMode::Hour12 => (0..12)
                .map(|v| DialLabel {
                    pos: v,
                    text: if v == 0 { "12".into() } else { v.to_string() },
                    radius: outer,
                    tick_selected: v == display_hour_val % 12,
                    logic: v,
                })
                .collect(),
            DialMode::Hour24 => (0..24)
                .map(|v| DialLabel {
                    pos: v % 12,
                    text: v.to_string(),
                    radius: if v >= 12 { inner } else { outer },
                    tick_selected: v == hour24,
                    logic: v,
                })
                .collect(),
            DialMode::Minute => (0..60)
                .step_by(5)
                .map(|v| DialLabel {
                    pos: v,
                    text: v.to_string(),
                    radius: outer,
                    tick_selected: minute == v,
                    logic: v,
                })
                .collect(),
        };
        let mut layer: Vec<View> = Vec::new();
        for label in labels {
            let (lx, ly) = point(label.pos, label.radius);
            let st = st.clone();
            let hand = cf_hand.clone();
            let logic = label.logic;
            layer.push(
                Box(Modifier::new()
                    .size(Dp(48.0), Dp(48.0))
                    .absolute()
                    .inset(
                        Some(Dp(center - 24.0 + lx)),
                        Some(Dp(center - 24.0 + ly)),
                        None,
                        None,
                    )
                    .content_alignment(Alignment::Center)
                    .indication(crate::ripple::ripple(crate::ripple::RippleConfig {
                        color: Some(colors.clock_dial_unselected_content_color),
                        radius: Some(Dp(24.0)),
                        bounded: true,
                        ..Default::default()
                    }))
                    .clickable()
                    .on_click(move || {
                        {
                            let mut hand = hand.borrow_mut();
                            hand.interrupt();
                            hand.tap(logic as f32 / divisions as f32);
                        }
                        if m == DialMode::Minute {
                            st.set_minute(logic);
                        } else if m == DialMode::Hour24 {
                            st.set_hour(logic);
                            hand.borrow_mut().tapped_hour = Some(st.selected_time().0);
                        } else {
                            st.set_display_hour(logic);
                            hand.borrow_mut().tapped_hour = Some(st.selected_time().0);
                        }
                    })
                    .semantics(Semantics {
                        role: Role::Button,
                        label: Some(label.text.clone()),
                        selected: Some(label.tick_selected),
                        enabled: true,
                        ..Default::default()
                    }))
                .child(
                    Text(label.text).size(theme().typography.body_large).color(
                        if (lx - x).hypot(ly - y) <= 24.0 * scale {
                            colors.clock_dial_selected_content_color
                        } else {
                            colors.clock_dial_unselected_content_color
                        },
                    ),
                ),
            );
        }
        ZStack(Modifier::new().size(Dp(dial_size), Dp(dial_size))).with_children(layer)
    };
    face.push(Crossfade(
        mode,
        CrossfadeConfig {
            key: state.key("dial-crossfade"),
            spec: theme().motion.default_effects,
        },
        labels_layer,
    ));

    let center_px = Dp(dial_size / 2.0).to_px().0;
    let drag_slop = Dp(4.0).to_px().0;
    let inner_threshold = Dp(74.0 * scale).to_px().0;
    let select = {
        let st = state.clone();
        let hand = hand.clone();
        move |position: Vec2, dragged: bool, finished: bool| {
            let dx = position.x - center_px;
            let dy = position.y - center_px;
            let turns = dx.atan2(-dy) / std::f32::consts::TAU;
            if dragged {
                hand.borrow_mut().drag(turns);
            }
            match mode {
                DialMode::Hour12 | DialMode::Hour24 => {
                    let hour = ((turns * 12.0).round() as i32).rem_euclid(12) as u32;
                    batch(|| {
                        if mode == DialMode::Hour24 {
                            let inner = dx.hypot(dy) < inner_threshold;
                            st.set_hour(if inner { hour + 12 } else { hour });
                        } else {
                            st.set_display_hour(hour);
                        }
                        if !dragged {
                            hand.borrow_mut().tapped_hour = Some(st.selected_time().0);
                            request_frame();
                        } else if finished {
                            st.selected_field.set_neq(TimePickerField::Minute);
                        }
                    });
                }
                DialMode::Minute => {
                    let step = if dragged { 1 } else { 5 };
                    let tick = (turns * (60 / step) as f32).round() as i32;
                    st.set_minute((tick * step).rem_euclid(60) as u32);
                }
            }
        }
    };
    ZStack(
        Modifier::new()
            .size(Dp(dial_size), Dp(dial_size))
            .clip_rounded(Dp(dial_size / 2.0))
            .background(colors.clock_dial_color)
            .focusable(true)
            .on_key_event({
                let st = state.clone();
                move |ev| {
                    if ev.event_type != KeyEventType::Down {
                        return false;
                    }
                    let delta: i32 = match ev.key {
                        Key::ArrowUp | Key::ArrowRight => 1,
                        Key::ArrowDown | Key::ArrowLeft => -1,
                        _ => return false,
                    };
                    match mode {
                        DialMode::Minute => {
                            let m = st.minute.get() as i32;
                            st.set_minute((m + delta).rem_euclid(60) as u32);
                        }
                        DialMode::Hour12 => {
                            let h = st.display_hour() as i32;
                            st.set_display_hour((((h - 1 + delta).rem_euclid(12)) + 1) as u32);
                        }
                        DialMode::Hour24 => {
                            let (h, _) = st.selected_time();
                            st.set_hour(((h as i32 + delta).rem_euclid(24)) as u32);
                        }
                    }
                    true
                }
            })
            .on_pointer_down({
                let active_pointer = active_pointer.clone();
                move |event| {
                    if active_pointer.get().is_none()
                        && matches!(event.event, PointerEventKind::Down(PointerButton::Primary))
                    {
                        hand.borrow_mut().interrupt();
                        active_pointer.set(Some((event.id, event.position, false)));
                    }
                }
            })
            .on_pointer_move({
                let active_pointer = active_pointer.clone();
                let select = select.clone();
                move |event| {
                    if let Some((id, origin, dragged)) = active_pointer.get()
                        && id == event.id
                        && (dragged
                            || (event.position.x - origin.x).hypot(event.position.y - origin.y)
                                > drag_slop)
                    {
                        active_pointer.set(Some((id, origin, true)));
                        select(event.position, true, false);
                        event.consume();
                    }
                }
            })
            .on_pointer_up({
                let active_pointer = active_pointer.clone();
                move |event| {
                    if let Some((id, _, dragged)) = active_pointer.get()
                        && id == event.id
                        && matches!(event.event, PointerEventKind::Up(PointerButton::Primary))
                    {
                        active_pointer.set(None);
                        select(event.position, dragged, true);
                        event.consume();
                    }
                }
            })
            .on_pointer_cancel(move |event| {
                if active_pointer
                    .get()
                    .is_some_and(|(id, _, _)| id == event.id)
                {
                    active_pointer.set(None);
                    request_frame();
                }
            }),
    )
    .with_children(face)
}

fn dial_size_for_height() -> f32 {
    let h = get_window_container_height();
    if h >= 384.0 {
        256.0
    } else if h >= 330.0 {
        238.0
    } else {
        200.0
    }
}

/// M3 Time Picker - clock dial with hour/minute selectors and AM/PM period toggle.
pub fn TimePicker(
    state: Rc<TimePickerState>,
    on_confirm: Rc<dyn Fn(u32, u32)>,
    on_dismiss: Rc<dyn Fn()>,
    config: TimePickerConfig,
) -> View {
    let hour = state.display_hour();
    let minute = state.minute.get().min(59);
    let is_am = state.is_am.get();
    let selected_field = state.selected_field.get();
    let dismiss_label = config.dismiss_label.clone();
    let confirm_label = config.confirm_label.clone();
    let hour_str = format!("{hour:02}");
    let min_str = format!("{minute:02}");
    let colors = config.colors.clone();
    let field_shape = config.time_field_shape.unwrap_or(theme().shapes.small);
    let period_shape = config.period_selector_shape.unwrap_or(theme().shapes.small);

    let numbers = Row(Modifier::new()
        .align_items(AlignItems::CENTER)
        .flex_dir(FlexDirection::Row))
    .child((
        time_selector_box(
            &state,
            TimePickerField::Hour,
            hour,
            selected_field == TimePickerField::Hour,
            &colors,
            field_shape,
        ),
        time_separator(),
        time_selector_box(
            &state,
            TimePickerField::Minute,
            minute,
            selected_field == TimePickerField::Minute,
            &colors,
            field_shape,
        ),
    ));
    let dial_mode = if selected_field == TimePickerField::Hour {
        DialMode::Hour12
    } else {
        DialMode::Minute
    };
    let content: View = if state.display_mode.get() == TimePickerDisplayMode::Input {
        time_input(state.clone(), TimeInputConfig::default(), &colors)
    } else {
        match config.layout_type {
            TimePickerLayoutType::Vertical => Column(
                Modifier::new()
                    .align_items(AlignItems::CENTER)
                    .gap(Dp(36.0)),
            )
            .child((
                Row(Modifier::new().align_items(AlignItems::CENTER)).child((
                    numbers,
                    Box(Modifier::new().width(Dp(12.0))),
                    period_toggle(&state, &colors, false, 80.0, period_shape),
                )),
                clock_face(state.clone(), dial_mode, dial_size_for_height(), &colors),
            )),
            TimePickerLayoutType::Horizontal => {
                let dial_size = dial_size_for_height();
                let left = Column(Modifier::new().align_items(AlignItems::START)).child((
                    numbers,
                    Box(Modifier::new().padding_values(PaddingValues {
                        top: Dp(16.0),
                        ..PaddingValues::default()
                    }))
                    .child(period_toggle(
                        &state,
                        &colors,
                        true,
                        38.0,
                        period_shape,
                    )),
                ));
                Row(Modifier::new()
                    .align_items(AlignItems::CENTER)
                    .gap(Dp(36.0)))
                .child((
                    left,
                    clock_face(state.clone(), dial_mode, dial_size, &colors),
                ))
            }
        }
    };

    Column(
        config
            .modifier
            .align_items(AlignItems::CENTER)
            .semantics(Semantics {
                role: Role::Container,
                value: Some(format!(
                    "{hour_str}:{min_str} {}",
                    if is_am {
                        l10n::get(MaterialString::TimePickerAM)
                    } else {
                        l10n::get(MaterialString::TimePickerPM)
                    }
                )),
                ..Default::default()
            }),
    )
    .child((
        content,
        Box(Modifier::new().fill_max_width().height(Dp(16.0))),
        if !config.show_actions {
            Box(Modifier::new())
        } else {
            Row(Modifier::new()
                .fill_max_width()
                .align_items(AlignItems::CENTER))
            .child((
                if config.show_mode_toggle {
                    TimePickerModeToggle(state.clone(), config.colors.clone())
                } else {
                    Box(Modifier::new())
                },
                Spacer().modifier(Modifier::new().weight(1.0)),
                TextButton(
                    Modifier::new(),
                    {
                        let on_dismiss = on_dismiss.clone();
                        move || on_dismiss()
                    },
                    ButtonConfig::default(),
                    move || Text(dismiss_label.clone()).single_line(),
                ),
                Box(Modifier::new().width(Dp(8.0)).height(Dp(1.0))),
                TextButton(
                    Modifier::new(),
                    {
                        let on_confirm = on_confirm.clone();
                        let state = state.clone();
                        move || {
                            let (h, m) = state.selected_time();
                            on_confirm(h, m);
                        }
                    },
                    ButtonConfig::default(),
                    move || Text(confirm_label.clone()).single_line(),
                ),
            ))
        },
    ))
}

/// Button that switches between the clock dial and the text input
/// (Compose's time picker mode toggle).
pub fn TimePickerModeToggle(state: Rc<TimePickerState>, colors: TimePickerColors) -> View {
    let mode = state.display_mode.get();
    let (symbol, label) = match mode {
        TimePickerDisplayMode::Dial => (
            Symbol::new("keyboard", '\u{E312}'),
            l10n::get(MaterialString::TimePickerToggleKeyboard),
        ),
        TimePickerDisplayMode::Input => (
            Symbol::new("schedule", '\u{E8B5}'),
            l10n::get(MaterialString::TimePickerToggleTouch),
        ),
    };
    Box(Modifier::new()
        .padding(Dp(8.0))
        .indication(crate::ripple::ripple(crate::ripple::RippleConfig {
            color: Some(theme().on_surface),
            bounded: true,
            ..Default::default()
        }))
        .clickable()
        .on_click({
            let s = state.clone();
            move || {
                s.set_display_mode(match s.display_mode.get() {
                    TimePickerDisplayMode::Dial => TimePickerDisplayMode::Input,
                    TimePickerDisplayMode::Input => TimePickerDisplayMode::Dial,
                });
            }
        })
        .semantics(Semantics {
            role: Role::Button,
            label: Some(label.into()),
            enabled: true,
            ..Default::default()
        }))
    .child(
        Icon(symbol)
            .size(Sp(24.0))
            .color(colors.period_selector_unselected_content_color),
    )
}

/// Material 3 clock face for a 24-hour selection.
pub fn TimePicker24Hour(state: Rc<TimePickerState>, layout: TimePickerLayoutType) -> View {
    let dial_size = dial_size_for_height();
    let colors = TimePickerColors::default();
    let (hour, minute) = state.selected_time();
    let field = state.selected_field.get();
    let selecting_hour = field == TimePickerField::Hour;

    let field_shape = theme().shapes.small;
    let display = Row(Modifier::new()
        .align_items(AlignItems::CENTER)
        .flex_dir(FlexDirection::Row))
    .child((
        time_selector_box(
            &state,
            TimePickerField::Hour,
            hour,
            selecting_hour,
            &colors,
            field_shape,
        ),
        time_separator(),
        time_selector_box(
            &state,
            TimePickerField::Minute,
            minute,
            !selecting_hour,
            &colors,
            field_shape,
        ),
    ));

    let dial = clock_face(
        state.clone(),
        if selecting_hour {
            DialMode::Hour24
        } else {
            DialMode::Minute
        },
        dial_size,
        &colors,
    );

    match layout {
        TimePickerLayoutType::Horizontal => Row(Modifier::new()
            .align_items(AlignItems::CENTER)
            .gap(Dp(36.0)))
        .child((display, dial)),
        TimePickerLayoutType::Vertical => Column(
            Modifier::new()
                .width(Dp(dial_size))
                .align_items(AlignItems::CENTER)
                .gap(Dp(36.0)),
        )
        .child((display, dial)),
    }
}

/// A Material 3 time picker dialog with a 24-hour clock face.
pub fn TimePicker24HourDialog(
    dialog: Rc<DialogState>,
    time: Rc<TimePickerState>,
    title: View,
    dismiss_button: View,
    confirm_button: View,
) -> View {
    let width = get_window_container_width();
    let height = get_window_container_height();
    let landscape = width > height && width >= 556.0;
    let layout = if landscape {
        TimePickerLayoutType::Horizontal
    } else {
        TimePickerLayoutType::Vertical
    };
    let panel_width = Dp(if landscape { 556.0 } else { 304.0 });
    let picker = TimePicker24Hour(time, layout);
    let actions = Row(Modifier::new()
        .fill_max_width()
        .justify_content(JustifyContent::END)
        .gap(Dp(8.0)))
    .child((dismiss_button, confirm_button));
    let content = if landscape {
        let bottom = if height >= 384.0 { 24.0 } else { 8.0 };
        let dial_size = dial_size_for_height();
        let picker_top = (height - dial_size) / 2.0 - 22.0;
        Column(
            Modifier::new()
                .fill_max_width()
                .height(Dp(height))
                .padding_values(PaddingValues {
                    left: Dp(24.0),
                    right: Dp(24.0),
                    top: Dp(24.0),
                    bottom: Dp(bottom),
                }),
        )
        .child((
            Box(Modifier::new().height(Dp(24.0))).child(title),
            Box(Modifier::new().height(Dp((picker_top - 48.0).max(0.0)))),
            picker,
            Box(Modifier::new().height(Dp(
                (height - bottom - 48.0 - picker_top - dial_size).max(0.0)
            ))),
            actions,
        ))
    } else {
        Column(Modifier::new().fill_max_width().padding(Dp(24.0))).child((
            title,
            Box(Modifier::new().height(Dp(20.0))),
            picker,
            Box(Modifier::new().height(Dp(24.0))),
            actions,
        ))
    };
    let content = Box(Modifier::new()
        .background(theme().surface_container_high)
        .clip_rounded(theme().shapes.extra_large))
    .child(content);
    Dialog(
        dialog,
        Modifier::new().max_width(panel_width),
        DialogProperties {
            use_platform_default_width: false,
            use_platform_insets: false,
            ..Default::default()
        },
        content,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn period_toggle_keeps_display_hour_in_range() {
        let state = TimePickerState::new(11, 7);
        state.set_period(false);
        assert_eq!(state.display_hour(), 11);
        assert_eq!(state.selected_time(), (23, 7));
        state.set_period(true);
        assert_eq!(state.selected_time(), (11, 7));
    }

    #[test]
    fn the_picker_can_hand_its_actions_to_the_dialog() {
        use repose_ui_test::UiTest;

        let texts = |show_actions: bool| {
            let state = Rc::new(TimePickerState::new(9, 30));
            let ui = UiTest::new((400, 400), move || {
                TimePicker(
                    state.clone(),
                    Rc::new(|_, _| {}),
                    Rc::new(|| {}),
                    TimePickerConfig {
                        show_actions,
                        ..Default::default()
                    },
                )
            });
            ui.advance_frames(2);
            ui.frame()
                .scene
                .nodes
                .iter()
                .filter_map(|node| match node {
                    SceneNode::Text { text, .. } => Some(text.to_string()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let confirm = TimePickerDefaults::CONFIRM_LABEL;
        let with_actions = texts(true);
        assert!(
            with_actions.iter().any(|text| text == confirm),
            "{with_actions:?}"
        );
        let without_actions = texts(false);
        assert!(
            !without_actions.iter().any(|text| text == confirm),
            "the dialog can own the actions: {without_actions:?}"
        );
    }

    #[test]
    fn a_typed_hour_hands_focus_to_the_minute() {
        use repose_ui_test::UiTest;

        let state = Rc::new(TimePickerState::new(9, 30));
        let ui = UiTest::new((400, 200), move || {
            time_input(
                state.clone(),
                TimeInputConfig::default(),
                &TimePickerColors::default(),
            )
        });
        ui.advance_frames(3);
        let frame = ui.frame();
        let hour = frame
            .hit_regions
            .iter()
            .filter(|hit| hit.tf_state_key.is_some())
            .min_by(|a, b| {
                a.rect
                    .x
                    .partial_cmp(&b.rect.x)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .expect("hour field");
        let change = hour.on_text_change.clone().expect("hour change callback");
        change("09".into(), 2..2);
        ui.advance_frames(3);
        let focused = ui
            .frame()
            .semantics_nodes
            .iter()
            .find(|node| node.focused)
            .and_then(|node| node.label.clone());
        assert_eq!(
            focused.as_deref(),
            Some(l10n::get(MaterialString::TimePickerMinuteSelection).as_str()),
            "a complete hour hands focus to the minute"
        );
    }

    #[test]
    fn the_time_input_row_stays_left_to_right_in_rtl() {
        use std::collections::HashMap;

        use repose_core::locals::{Density, with_density, with_text_direction};
        use repose_core::runtime::ComposeGuard;
        use repose_core::scope::Scope;
        use repose_ui::Interactions;
        use repose_ui::layout::LayoutEngine;

        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        let xs = scope.run(|| {
            with_density(Density { scale: 1.0 }, || {
                with_text_direction(TextDirection::Rtl, || {
                    let state = Rc::new(TimePickerState::new(9, 30));
                    let view = time_input(
                        state,
                        TimeInputConfig {
                            modifier: Modifier::new(),
                            hour_label: "Hour".into(),
                            minute_label: "Minute".into(),
                            hour_input: None,
                            minute_input: None,
                        },
                        &TimePickerColors::default(),
                    );
                    let mut engine = LayoutEngine::new();
                    let (_, _, sems) = engine.layout_frame(
                        &view,
                        (400, 120),
                        &HashMap::new(),
                        &Interactions::default(),
                        None,
                    );
                    let hour = l10n::get(MaterialString::TimePickerHourSelection);
                    let minute = l10n::get(MaterialString::TimePickerMinuteSelection);
                    sems.iter()
                        .filter(|node| node.role == Role::TextField)
                        .filter_map(|node| {
                            let label = node.label.clone()?;
                            (label == hour || label == minute).then_some((label, node.rect.x))
                        })
                        .collect::<Vec<_>>()
                })
            })
        });
        drop(guard);
        scope.dispose();
        let x = |label: &str| {
            xs.iter()
                .find(|(l, _)| l == label)
                .map(|(_, x)| *x)
                .unwrap_or_else(|| panic!("{label} field missing: {xs:?}"))
        };
        let hour = l10n::get(MaterialString::TimePickerHourSelection);
        let minute = l10n::get(MaterialString::TimePickerMinuteSelection);
        assert!(
            x(&hour) < x(&minute),
            "the hour field stays left of the minute field in RTL: {xs:?}"
        );
    }

    #[test]
    fn public_hour_updates_keep_twelve_hour_values() {
        let state = TimePickerState::new(0, 0);
        state.hour.set(0);
        assert_eq!(state.hour.get(), 12);
        state.set_hour(24);
        assert_eq!(state.display_hour(), 12);
        state.set_minute(75);
        assert_eq!(state.selected_time(), (0, 59));
        assert_eq!(state.selected_field.get(), TimePickerField::Minute);
    }
}

#[derive(Clone)]
pub struct TimeInputConfig {
    pub modifier: Modifier,
    pub hour_label: String,
    pub minute_label: String,
    /// Custom hour input (Compose `hourInput`), replacing the built-in field.
    pub hour_input: Option<Rc<dyn Fn(&TimePickerState) -> View>>,
    /// Custom minute input (Compose `minuteInput`), replacing the built-in field.
    pub minute_input: Option<Rc<dyn Fn(&TimePickerState) -> View>>,
}

impl std::fmt::Debug for TimeInputConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TimeInputConfig")
            .field("modifier", &self.modifier)
            .field("hour_label", &self.hour_label)
            .field("minute_label", &self.minute_label)
            .field("hour_input", &self.hour_input.is_some())
            .field("minute_input", &self.minute_input.is_some())
            .finish()
    }
}

impl Default for TimeInputConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            hour_label: l10n::get(MaterialString::TimePickerHour),
            minute_label: l10n::get(MaterialString::TimePickerMinute),
            hour_input: None,
            minute_input: None,
        }
    }
}

fn parse_hour_input(text: &str) -> Option<u32> {
    let value = text.parse::<u32>().ok()?;
    (0..=12)
        .contains(&value)
        .then_some(if value == 0 { 12 } else { value })
}

fn parse_minute_input(text: &str) -> Option<u32> {
    let value = text.parse::<u32>().ok()?;
    (value <= 59).then_some(value)
}

fn time_input_field(
    state: &Rc<TimePickerState>,
    field: TimePickerField,
    text: String,
    raw: Mutable<String>,
    supporting_label: &str,
    error_label: &str,
    valid: bool,
    focus_tracker: Rc<Cell<bool>>,
    selected: bool,
    colors: &TimePickerColors,
    focus_requester: Option<FocusRequester>,
    advance_to: Option<FocusRequester>,
) -> View {
    let th = theme();
    let (bg, fg, border_width, border_color) = if !valid {
        (
            th.error_container,
            th.on_error_container,
            if selected { Dp(2.0) } else { Dp(1.0) },
            th.error,
        )
    } else if selected {
        (
            colors.time_selector_selected_container_color,
            colors.time_selector_selected_content_color,
            Dp(2.0),
            th.primary,
        )
    } else {
        (
            colors.time_selector_unselected_container_color,
            colors.time_selector_unselected_content_color,
            Dp(1.0),
            th.outline,
        )
    };
    let on_change: Rc<dyn Fn(String)> = {
        let st = state.clone();
        let raw = raw.clone();
        let advance_to = advance_to.clone();
        Rc::new(move |v: String| {
            let filtered: String = v.chars().filter(|c| c.is_ascii_digit()).take(2).collect();
            raw.set(filtered.clone());
            // A complete valid hour hands the keyboard to the minute field
            // (Compose `shouldSwitchFocusToMinute`).
            if field == TimePickerField::Hour
                && filtered.len() == 2
                && parse_hour_input(&filtered).is_some()
                && let Some(next) = &advance_to
            {
                next.request_focus();
            }
            match field {
                TimePickerField::Hour => {
                    // The field shows a 12-hour value: an empty field or "0"
                    // means 12, and the typed hour never flips AM/PM.
                    if filtered.is_empty() {
                        st.set_display_hour(12);
                    } else if let Some(h) = parse_hour_input(&filtered) {
                        st.set_display_hour(h);
                    }
                }
                TimePickerField::Minute => {
                    if filtered.is_empty() {
                        st.set_minute(0);
                    } else if let Some(m) = parse_minute_input(&filtered) {
                        st.set_minute(m);
                    }
                }
            }
        })
    };
    let label = match field {
        TimePickerField::Hour => l10n::get(MaterialString::TimePickerHourSelection),
        TimePickerField::Minute => l10n::get(MaterialString::TimePickerMinuteSelection),
    };
    let mut input_modifier = Modifier::new().size(Dp(96.0), Dp(72.0));
    if let Some(requester) = focus_requester {
        input_modifier = input_modifier.focus_requester(requester);
    }
    let input_view = View::new(0, ViewKind::Box)
        .modifier(input_modifier.text_input(TextInputConfig {
            hint: String::new(),
            multiline: false,
            on_change: Some(Rc::new(
                move |text: String, _selection: std::ops::Range<usize>| on_change(text),
            )),
            on_submit: None,
            focus_tracker: Some(focus_tracker),
            value: text.clone(),
            visual_transformation: None,
            input_transformation: None,
            output_transformation: None,
            selection: None,
            keyboard_type: KeyboardType::Number,
            capitalization: KeyboardCapitalization::None,
            ime_action: match field {
                TimePickerField::Hour => ImeAction::Next,
                TimePickerField::Minute => ImeAction::Done,
            },
            auto_correct_enabled: Some(false),
            spellcheck_enabled: Some(false),
            enabled: true,
            read_only: false,
            sensitive: false,
            max_lines: Some(1),
            min_lines: 1,
            cursor_color: Some(th.primary),
            on_text_layout: None,
            text_style: Some(repose_core::TextStyle {
                font_size: th.typography.display_medium.font_size,
                color: Some(fg),
                text_align: TextAlign::Center,
                ..Default::default()
            }),
            keyboard_actions: None,
            interaction_source: None,
            line_limits: Some(TextFieldLineLimits::SingleLine),
            center_hint_when_empty: false,
            hint_alpha: 1.0,
            center_content_vertically: true,
            selection_color: None,
        }))
        .semantics(Semantics {
            role: Role::TextField,
            label: Some(label.into()),
            enabled: true,
            value: Some(text),
            ..Default::default()
        });
    Column(Modifier::new().width(Dp(96.0)).gap(Dp(7.0))).child((
        Box(Modifier::new()
            .size(Dp(96.0), Dp(72.0))
            .clip_rounded(th.shapes.small)
            .background(bg)
            .border(border_width, border_color, th.shapes.small)
            .content_alignment(Alignment::Center))
        .child(input_view),
        Box(Modifier::new().fill_max_width().height(Dp(32.0))).child(
            Text(if valid {
                supporting_label.to_string()
            } else {
                error_label.to_string()
            })
            .size(th.typography.body_small)
            .color(if valid {
                th.on_surface_variant
            } else {
                th.error
            }),
        ),
    ))
}

pub fn TimeInput(state: Rc<TimePickerState>, config: TimeInputConfig) -> View {
    time_input(state, config, &TimePickerColors::default())
}

fn time_input(
    state: Rc<TimePickerState>,
    config: TimeInputConfig,
    colors: &TimePickerColors,
) -> View {
    let cur_hour = state.display_hour();
    let cur_minute = state.minute.get().min(59);
    let formatted_hour = format!("{cur_hour:02}");
    let formatted_minute = format!("{cur_minute:02}");
    let raw_hour = remember_mutable_with_key(state.key("input-hour-raw"), || {
        format!("{:02}", state.display_hour())
    });
    let raw_minute = remember_mutable_with_key(state.key("input-minute-raw"), || {
        format!("{:02}", state.minute.get().min(59))
    });
    let last_synced =
        remember_mutable_with_key(state.key("input-synced"), || (cur_hour, cur_minute));
    let last = *last_synced.get();
    if last != (cur_hour, cur_minute) {
        let mut next_hour = raw_hour.get().clone();
        let mut next_minute = raw_minute.get().clone();
        if parse_hour_input(&next_hour) != Some(cur_hour) {
            next_hour = formatted_hour.clone();
        }
        if parse_minute_input(&next_minute) != Some(cur_minute) {
            next_minute = formatted_minute.clone();
        }
        raw_hour.set(next_hour);
        raw_minute.set(next_minute);
        last_synced.set((cur_hour, cur_minute));
    }
    let hour_raw_text = raw_hour.get().clone();
    let minute_raw_text = raw_minute.get().clone();
    let hour_valid = parse_hour_input(&hour_raw_text).is_some();
    let minute_valid = parse_minute_input(&minute_raw_text).is_some();
    let minute_requester =
        remember_with_key(state.key("input-minute-requester"), FocusRequester::new);
    let hour_focus = remember_with_key(state.key("input-hour-focus"), || Cell::new(false));
    let minute_focus = remember_with_key(state.key("input-minute-focus"), || Cell::new(false));
    let any_focused = hour_focus.get() || minute_focus.get();
    let selected_field = state.selected_field.get();
    let hour_selected = if any_focused {
        hour_focus.get()
    } else {
        selected_field == TimePickerField::Hour
    };
    let minute_selected = if any_focused {
        minute_focus.get()
    } else {
        selected_field == TimePickerField::Minute
    };
    let hour_field = match &config.hour_input {
        Some(slot) => slot(&state),
        None => time_input_field(
            &state,
            TimePickerField::Hour,
            hour_raw_text,
            raw_hour.clone(),
            &config.hour_label,
            &l10n::get(MaterialString::TimePickerHourError),
            hour_valid,
            hour_focus.clone(),
            hour_selected,
            &colors,
            None,
            Some((*minute_requester).clone()),
        ),
    };
    let minute_field = match &config.minute_input {
        Some(slot) => slot(&state),
        None => time_input_field(
            &state,
            TimePickerField::Minute,
            minute_raw_text,
            raw_minute.clone(),
            &config.minute_label,
            &l10n::get(MaterialString::TimePickerMinuteError),
            minute_valid,
            minute_focus.clone(),
            minute_selected,
            &colors,
            Some((*minute_requester).clone()),
            None,
        ),
    };
    // Compose pins the time input row to LTR so the hour always leads,
    // even in RTL layouts (`LocalLayoutDirection provides Ltr`).
    Row(config
        .modifier
        .align_items(AlignItems::START)
        .flex_dir(FlexDirection::Row))
    .child((
        hour_field,
        Box(Modifier::new()
            .width(Dp(24.0))
            .height(Dp(72.0))
            .content_alignment(Alignment::Center))
        .child(
            Text(":")
                .size(theme().typography.display_large)
                .color(theme().on_surface)
                .modifier(Modifier::new().offset(Dp::ZERO, Dp(-4.0))),
        ),
        minute_field,
        Box(Modifier::new().width(Dp(12.0))),
        period_toggle(&state, &colors, false, 72.0, theme().shapes.small),
    ))
}
