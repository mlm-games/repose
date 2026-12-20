#![allow(non_snake_case)]

use std::cell::RefCell;
use std::rc::Rc;

use repose_core::*;
use repose_ui::anim_ext::{
    AnimatedVisibility, AnimatedVisibilityConfig, expandVertically, fadeInFrom, fadeOut,
    shrinkVertically,
};
use repose_ui::{
    Box, BoxWithConstraints, Column, Row, Spacer, Text, TextStyle, ViewExt, ZStack,
    anim::{animate_color, animate_f32_from},
};

use super::l10n::{self, MaterialString};
use super::*;
use crate::{Icon, Symbol};

fn calendar_slot(avail_w: f32) -> Dp {
    if !avail_w.is_finite() || avail_w <= 0.0 {
        return Dp(48.0);
    }
    Dp((avail_w / 7.0).clamp(28.0, 48.0))
}

fn calendar_cell(slot: Dp) -> Dp {
    slot.min(DatePickerDefaults::DATE_CELL_SIZE)
}

struct DateParts {
    year: Signal<i32>,
    month: Signal<u32>,
    day: Signal<u32>,
    year_normalizer: RefCell<Option<SubGuard<i32>>>,
    month_normalizer: RefCell<Option<SubGuard<u32>>>,
}

fn install_date_normalizers(parts: &Rc<DateParts>) {
    let weak = Rc::downgrade(parts);
    let year_normalizer = parts.year.subscribe_guard(move |year| {
        let Some(parts) = weak.upgrade() else { return };
        let current_month = parts.month.get();
        let month = current_month.clamp(1, 12);
        let current_day = parts.day.get();
        let day = current_day.clamp(1, days_in_month(*year, month));
        if current_month != month {
            parts.month.set_neq(month);
        }
        if current_day != day {
            parts.day.set_neq(day);
        }
    });
    *parts.year_normalizer.borrow_mut() = Some(year_normalizer);

    let weak = Rc::downgrade(parts);
    let month_normalizer = parts.month.subscribe_guard(move |_| {
        let Some(parts) = weak.upgrade() else { return };
        let year = parts.year.get();
        let current_month = parts.month.get();
        let month = current_month.clamp(1, 12);
        let current_day = parts.day.get();
        let day = current_day.clamp(1, days_in_month(year, month));
        if current_month != month {
            parts.month.set_neq(month);
        }
        if current_day != day {
            parts.day.set_neq(day);
        }
    });
    *parts.month_normalizer.borrow_mut() = Some(month_normalizer);
}

/// State for `DatePicker` - manages selected date.
pub struct DatePickerState {
    pub year: Signal<i32>,
    pub month: Signal<u32>,
    pub day: Signal<u32>,
    pub displayed_year: Signal<i32>,
    pub displayed_month: Signal<u32>,
    id: u64,
    _parts: Rc<DateParts>,
}

impl DatePickerState {
    pub fn new(year: i32, month: u32, day: u32) -> Self {
        let month = month.clamp(1, 12);
        let day = day.clamp(1, days_in_month(year, month));
        Self::from_signals(signal(year), signal(month), signal(day))
    }

    fn from_signals(year: Signal<i32>, month: Signal<u32>, day: Signal<u32>) -> Self {
        let parts = Rc::new(DateParts {
            year: year.clone(),
            month: month.clone(),
            day: day.clone(),
            year_normalizer: RefCell::new(None),
            month_normalizer: RefCell::new(None),
        });
        install_date_normalizers(&parts);
        let displayed_year = signal(year.get());
        let displayed_month = signal(month.get().clamp(1, 12));
        Self {
            year,
            month,
            day,
            displayed_year,
            displayed_month,
            id: unique_component_id(),
            _parts: parts,
        }
    }

    pub fn key(&self, suffix: &str) -> String {
        format!("date-picker:{}_{}", self.id, suffix)
    }

    pub fn try_new(year: i32, month: u32, day: u32) -> Option<Self> {
        is_valid_date(year, month, day)
            .then(|| Self::from_signals(signal(year), signal(month), signal(day)))
    }

    pub fn is_valid(year: i32, month: u32, day: u32) -> bool {
        is_valid_date(year, month, day)
    }

    pub fn is_valid_date(year: i32, month: u32, day: u32) -> bool {
        is_valid_date(year, month, day)
    }

    pub fn set_year(&self, year: i32) {
        let month = self.month.get().clamp(1, 12);
        let day = self.day.get().clamp(1, days_in_month(year, month));
        repose_core::reactive::batch(|| {
            self.year.set_neq(year);
            self.month.set_neq(month);
            self.day.set_neq(day);
            self.displayed_year.set_neq(year);
            self.displayed_month.set_neq(month);
        });
    }

    pub fn set_month(&self, month: u32) {
        let month = month.clamp(1, 12);
        let year = self.year.get();
        let day = self.day.get().clamp(1, days_in_month(year, month));
        repose_core::reactive::batch(|| {
            self.year.set_neq(year);
            self.month.set_neq(month);
            self.day.set_neq(day);
            self.displayed_year.set_neq(year);
            self.displayed_month.set_neq(month);
        });
    }

    pub fn set_day(&self, day: u32) {
        let year = self.year.get();
        let month = self.month.get().clamp(1, 12);
        let day = day.clamp(1, days_in_month(year, month));
        repose_core::reactive::batch(|| {
            self.year.set_neq(year);
            self.month.set_neq(month);
            self.day.set_neq(day);
            self.displayed_year.set_neq(year);
            self.displayed_month.set_neq(month);
        });
    }

    pub fn set_date(&self, year: i32, month: u32, day: u32) -> bool {
        if !is_valid_date(year, month, day) {
            return false;
        }
        repose_core::reactive::batch(|| {
            self.year.set_neq(year);
            self.month.set_neq(month);
            self.day.set_neq(day);
            self.displayed_year.set_neq(year);
            self.displayed_month.set_neq(month);
        });
        true
    }

    pub fn displayed_month_date(&self) -> (i32, u32) {
        (
            self.displayed_year.get(),
            self.displayed_month.get().clamp(1, 12),
        )
    }

    pub fn set_displayed_month(&self, year: i32, month: u32) {
        let year = year.clamp(YEAR_RANGE_FIRST, YEAR_RANGE_LAST);
        let month = month.clamp(1, 12);
        repose_core::reactive::batch(|| {
            self.displayed_year.set_neq(year);
            self.displayed_month.set_neq(month);
        });
    }

    pub fn navigate_displayed_month(&self, delta: i32) -> bool {
        let (year, month) = self.displayed_month_date();
        let total = year
            .saturating_mul(12)
            .saturating_add(month as i32 - 1)
            .saturating_add(delta);
        let min_total = YEAR_RANGE_FIRST * 12;
        let max_total = YEAR_RANGE_LAST * 12 + 11;
        if !(min_total..=max_total).contains(&total) {
            return false;
        }
        self.set_displayed_month(total.div_euclid(12), (total.rem_euclid(12) + 1) as u32);
        true
    }

    pub fn selected_date(&self) -> (i32, u32, u32) {
        let year = self.year.get();
        let month = self.month.get().clamp(1, 12);
        let day = self.day.get().clamp(1, days_in_month(year, month));
        (year, month, day)
    }

    pub fn current_date(&self) -> (i32, u32, u32) {
        self.selected_date()
    }
}

pub fn is_valid_date(year: i32, month: u32, day: u32) -> bool {
    (1..=12).contains(&month) && day >= 1 && day <= days_in_month(year, month)
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Day of week for the first day of the given month/year.
/// Returns 0=Mon ... 6=Sun using Zeller-like formula for Gregorian calendar.
fn first_day_of_month(year: i32, month: u32) -> u32 {
    let m = month as i32;
    let (y, adj_m) = if m <= 2 {
        (year - 1, m + 12)
    } else {
        (year, m)
    };
    let k = y % 100;
    let j = y / 100;
    let h = (1 + (13 * (adj_m + 1)) / 5 + k + k / 4 + j / 4 + 5 * j) % 7;
    // Convert Zeller's Saturday=0 to Monday=0, Sunday=6
    ((h + 5) % 7) as u32
}

/// Simple calendar date for today-highlighting in DatePicker.
struct ReposeDate {
    year: i32,
    month: u32,
    day: u32,
}

impl ReposeDate {
    fn now() -> Self {
        let duration = web_time::SystemTime::now()
            .duration_since(web_time::UNIX_EPOCH)
            .unwrap_or_default();
        let days = (duration.as_secs() / 86_400) as i64;
        // Howard Hinnant's civil_from_days
        let z = days + 719468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = (z - era * 146_097) as u64;
        let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
        let y = (yoe as i64) + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = if m <= 2 { y + 1 } else { y };
        Self {
            year: y as i32,
            month: m as u32,
            day: d as u32,
        }
    }
}

pub fn today_date() -> (i32, u32, u32) {
    let today = ReposeDate::now();
    (today.year, today.month, today.day)
}

const YEAR_RANGE_FIRST: i32 = 1900;
const YEAR_RANGE_LAST: i32 = 2100;

/// Colors for [`DatePicker`].
#[derive(Clone)]
pub struct DatePickerColors {
    pub container_color: Color,
    pub header_color: Color,
    pub weekday_color: Color,
    pub day_color: Color,
    pub selected_day_color: Color,
    pub selected_day_container_color: Color,
    pub today_content_color: Color,
    pub today_border_color: Color,
    pub navigation_color: Color,
    pub year_selected_container_color: Color,
    pub year_selected_content_color: Color,
    pub year_unselected_content_color: Color,
}

impl Default for DatePickerColors {
    fn default() -> Self {
        Self {
            container_color: DatePickerDefaults::container_color(),
            header_color: DatePickerDefaults::header_color(),
            weekday_color: DatePickerDefaults::weekday_color(),
            day_color: DatePickerDefaults::day_color(),
            selected_day_color: DatePickerDefaults::selected_day_color(),
            selected_day_container_color: DatePickerDefaults::selected_day_container_color(),
            today_content_color: DatePickerDefaults::today_content_color(),
            today_border_color: DatePickerDefaults::today_border_color(),
            navigation_color: DatePickerDefaults::header_color(),
            year_selected_container_color: DatePickerDefaults::year_selected_container_color(),
            year_selected_content_color: DatePickerDefaults::year_selected_content_color(),
            year_unselected_content_color: DatePickerDefaults::year_unselected_content_color(),
        }
    }
}

/// Compose `SelectableDates`: decides which days can be picked.
pub trait SelectableDates {
    fn is_selectable_date(&self, year: i32, month: u32, day: u32) -> bool {
        let _ = (year, month, day);
        true
    }
    fn is_selectable_year(&self, year: i32) -> bool {
        let _ = year;
        true
    }
}

/// Compose `DatePickerFormatter`: overrides how dates are displayed.
pub trait DatePickerFormatter {
    fn format_date(&self, year: i32, month: u32, day: u32) -> String {
        l10n::format_headline(year, month, day)
    }
    fn format_date_verbose(&self, year: i32, month: u32, day: u32) -> String {
        l10n::format_headline_verbose(year, month, day)
    }
    fn format_month_year(&self, month: u32, year: i32) -> String {
        format!(
            "{} {}",
            l10n::date_data().months_long[(month.clamp(1, 12) - 1) as usize],
            year
        )
    }
}

/// Formatter backed by the locale's date tables.
pub struct DefaultDatePickerFormatter;

impl DatePickerFormatter for DefaultDatePickerFormatter {}

/// Function-backed [`SelectableDates`] for simple closures.
pub struct SelectableDateFn<F>(pub F);

impl<F: Fn(i32, u32, u32) -> bool> SelectableDates for SelectableDateFn<F> {
    fn is_selectable_date(&self, year: i32, month: u32, day: u32) -> bool {
        (self.0)(year, month, day)
    }
}

/// Configuration for [`DatePicker`].
#[derive(Clone)]
pub struct DatePickerConfig {
    pub modifier: Modifier,
    pub colors: DatePickerColors,
    pub show_mode_toggle: bool,
    pub confirm_label: String,
    pub dismiss_label: String,
    /// Optional date selectability rules (Compose `selectableDates`).
    pub selectable_dates: Option<Rc<dyn SelectableDates>>,
    /// Optional selectable year window (Compose `yearRange`).
    pub year_range: Option<(i32, i32)>,
    /// Optional display formatter (Compose `dateFormatter`).
    pub formatter: Option<Rc<dyn DatePickerFormatter>>,
}

impl Default for DatePickerConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            colors: DatePickerColors::default(),
            show_mode_toggle: true,
            confirm_label: DatePickerDefaults::CONFIRM_LABEL.to_string(),
            dismiss_label: DatePickerDefaults::DISMISS_LABEL.to_string(),
            selectable_dates: None,
            year_range: None,
            formatter: None,
        }
    }
}

fn navigation_button(
    instance_key: &str,
    label: String,
    symbol: Symbol,
    color: Color,
    enabled: bool,
    on_click: impl Fn() + 'static,
) -> View {
    let source = remember_with_key(
        format!("{instance_key}:navigation:{label}"),
        MutableInteractionSource::new,
    );
    let content_color = if enabled {
        color
    } else {
        color.with_alpha_f32(0.38)
    };
    let modifier = Modifier::new()
        .size(
            DatePickerDefaults::DATE_CELL_SIZE,
            DatePickerDefaults::DATE_CELL_SIZE,
        )
        .semantics(Semantics {
            role: Role::Button,
            label: Some(label.into()),
            enabled,
            ..Default::default()
        });
    let modifier = super::util::apply_m3_clickable(modifier, &source, color, enabled, on_click);
    Box(modifier
        .align_items(AlignItems::CENTER)
        .justify_content(JustifyContent::CENTER))
    .child(Icon(symbol).color(content_color).size(Sp(24.0)))
}

/// Move a calendar date by whole days, clamped into the picker's year window.
fn shift_date(date: CalendarDate, delta: i32) -> CalendarDate {
    let (mut year, mut month, mut day) = date;
    let mut remaining = delta;
    while remaining != 0 {
        if remaining > 0 {
            day += 1;
            if day > days_in_month(year, month) {
                day = 1;
                month += 1;
                if month > 12 {
                    month = 1;
                    year += 1;
                }
            }
            remaining -= 1;
        } else {
            if day > 1 {
                day -= 1;
            } else {
                if month > 1 {
                    month -= 1;
                } else {
                    month = 12;
                    year -= 1;
                }
                day = days_in_month(year, month);
            }
            remaining += 1;
        }
    }
    (year.clamp(YEAR_RANGE_FIRST, YEAR_RANGE_LAST), month, day)
}

/// M3 Date Picker with month/year navigation, proper calendar grid,
/// today indicator, and confirm/cancel actions.
pub fn DatePicker(
    state: Rc<DatePickerState>,
    on_confirm: Rc<dyn Fn(i32, u32, u32)>,
    on_dismiss: Rc<dyn Fn()>,
    config: DatePickerConfig,
) -> View {
    let th = theme();
    let instance_key = state.key("navigation");
    let (range_start, range_end) = config
        .year_range
        .unwrap_or((YEAR_RANGE_FIRST, YEAR_RANGE_LAST));
    let (sel_year, sel_month, day) = state.selected_date();
    let (year, month) = state.displayed_month_date();
    let dim = days_in_month(year, month);
    let start_dow = first_day_of_month(year, month);

    let input_mode = remember_with_key(state.key("display-mode"), || signal(false));
    let year_picker_open = remember_with_key(state.key("year-picker"), || signal(false));
    let year_scroll = remember_with_key(state.key("year-scroll"), || {
        repose_core::scroll::ScrollState::new()
    });
    // Offset to apply once the year list has been laid out (a closed menu has
    // no content height to clamp against). NaN means nothing pending.
    let year_pending = remember_mutable_with_key(state.key("year-pending"), || f32::NAN);
    // Keyboard focus follows the displayed year in the year grid.
    let year_focus = remember_with_key(state.key("year-focus"), FocusRequester::new);
    let year_focus_pending = remember_mutable_with_key(state.key("year-focus-pending"), || false);
    let is_input_mode = input_mode.get();
    let year_open = year_picker_open.get();
    let slide_counter = remember_mutable_with_key(state.key("slide-count"), || 0i32);
    let prev_month_key =
        remember_mutable_with_key(state.key("prev-month"), || year * 12 + month as i32);
    let month_key = year * 12 + month as i32;
    let prev_month_val = *prev_month_key.get();
    let slide_direction = if month_key > prev_month_val {
        1.0
    } else if month_key < prev_month_val {
        -1.0
    } else {
        0.0
    };
    if slide_direction != 0.0 {
        prev_month_key.set(month_key);
        let next_slide = *slide_counter.get() + 1;
        slide_counter.set(next_slide);
    }
    let drag_x = remember_mutable_with_key(state.key("drag-x"), || 0.0f32);
    let drag_start = remember_mutable_with_key(state.key("drag-start"), || 0.0f32);
    let drag_last = remember_mutable_with_key(state.key("drag-last"), || {
        (0.0f32, web_time::Instant::now())
    });
    let drag_first = remember_mutable_with_key(state.key("drag-first"), || {
        (0.0f32, web_time::Instant::now())
    });
    let snap_from = remember_mutable_with_key(state.key("snap-from"), || 0.0f32);
    let snap_counter = remember_mutable_with_key(state.key("snap-count"), || 0i32);
    let release_x = remember_mutable_with_key(state.key("release-x"), || 0.0f32);
    let dragging = remember_mutable_with_key(state.key("dragging"), || false);
    let was_touch = remember_mutable_with_key(state.key("drag-was-touch"), || false);
    let finish_drag: Rc<dyn Fn(bool)> = {
        let drag_x = drag_x.clone();
        let drag_first = drag_first.clone();
        let drag_last = drag_last.clone();
        let snap_from = snap_from.clone();
        let snap_counter = snap_counter.clone();
        let release_x = release_x.clone();
        let dragging = dragging.clone();
        let st = state.clone();
        Rc::new(move |allow_advance: bool| {
            if !*dragging.get() {
                return;
            }
            dragging.set(false);
            let delta_dp = Px(*drag_x.get()).to_dp().0;
            let (first_x, first_t) = drag_first.get().clone();
            let (last_x, last_t) = drag_last.get().clone();
            let elapsed = last_t.saturating_duration_since(first_t).as_secs_f32();
            let vel_dp = if elapsed > 0.001 {
                Px((last_x - first_x) / elapsed).to_dp().0
            } else {
                0.0
            };
            let threshold = calendar_slot(get_window_container_width()).0 * 7.0 * 0.5;
            let vel_threshold = 125.0f32;
            let (y, m) = st.displayed_month_date();
            let next_available = y <= range_end && !(y == range_end && m == 12);
            let prev_available = y >= range_start && !(y == range_start && m == 1);
            let advance_next = allow_advance
                && next_available
                && (delta_dp <= -threshold || (vel_dp <= -vel_threshold && delta_dp < 0.0));
            let advance_prev = allow_advance
                && prev_available
                && (delta_dp >= threshold || (vel_dp >= vel_threshold && delta_dp > 0.0));
            if advance_next || advance_prev {
                release_x.set(*drag_x.get());
                drag_x.set(0.0);
                let (next_y, next_m) = if advance_next {
                    if m == 12 { (y + 1, 1) } else { (y, m + 1) }
                } else if m == 1 {
                    (y - 1, 12)
                } else {
                    (y, m - 1)
                };
                st.set_displayed_month(next_y, next_m);
            } else {
                snap_from.set(*drag_x.get());
                let next_snap = *snap_counter.get() + 1;
                snap_counter.set(next_snap);
                drag_x.set(0.0);
            }
        })
    };
    let drag_watch_key = state.key("drag-watch");
    let start_drag_watch: Rc<dyn Fn()> = {
        let finish_drag = finish_drag.clone();
        let dragging = dragging.clone();
        let drag_last = drag_last.clone();
        let was_touch = was_touch.clone();
        Rc::new(move || {
            let finish_drag = finish_drag.clone();
            let dragging = dragging.clone();
            let drag_last = drag_last.clone();
            let was_touch = was_touch.clone();
            let key = drag_watch_key.clone();
            repose_core::animation_driver::register_tracked(
                key,
                Rc::new(RefCell::new(move || {
                    if !*dragging.get() {
                        return false;
                    }
                    if repose_core::scroll::touch_gesture_active() {
                        return true;
                    }
                    let (_, last_t) = drag_last.get().clone();
                    let silent_ms = web_time::Instant::now()
                        .saturating_duration_since(last_t)
                        .as_millis();
                    if *was_touch.get() || silent_ms >= 250 {
                        finish_drag(true);
                        return false;
                    }
                    true
                })),
            );
        })
    };
    let release_start = *release_x.get();
    let slide_initial = if slide_direction != 0.0 && release_start != 0.0 {
        release_start
    } else {
        slide_direction * 40.0
    };
    if slide_direction != 0.0 && release_start != 0.0 {
        release_x.set(0.0);
    }
    let month_slide = animate_f32_from(
        state.key(&format!("slide-{}", *slide_counter.get())),
        slide_initial,
        0.0,
        th.motion.default_spatial,
    );
    let snap_offset = animate_f32_from(
        state.key(&format!("snapback-{}", *snap_counter.get())),
        *snap_from.get(),
        0.0,
        th.motion.default_spatial,
    );
    let total_offset = month_slide + *drag_x.get() + snap_offset;

    let prev_month = {
        let s = state.clone();
        move || {
            s.navigate_displayed_month(-1);
        }
    };
    let next_month = {
        let s = state.clone();
        move || {
            s.navigate_displayed_month(1);
        }
    };
    let prev_enabled = year >= range_start && !(year == range_start && month == 1);
    let next_enabled = year <= range_end && !(year == range_end && month == 12);

    let today = today_date();
    let selected_value = format!("{sel_year:04}-{sel_month:02}-{day:02}");
    let dismiss_label = config.dismiss_label.clone();
    let confirm_label = config.confirm_label.clone();
    let dismiss_semantics_label = dismiss_label.clone();
    let confirm_semantics_label = confirm_label.clone();

    let formatter = config
        .formatter
        .clone()
        .unwrap_or_else(|| Rc::new(DefaultDatePickerFormatter));
    let headline_text = formatter.format_date(sel_year, sel_month, day);
    let headline_description = l10n::get_with_arg(
        if is_input_mode {
            MaterialString::DateInputHeadlineDescription
        } else {
            MaterialString::DatePickerHeadlineDescription
        },
        &formatter.format_date_verbose(sel_year, sel_month, day),
    );
    let title_text = if is_input_mode {
        l10n::get(MaterialString::DateInputTitle)
    } else {
        l10n::get(MaterialString::DatePickerTitle)
    };
    let mode_toggle: View = if config.show_mode_toggle {
        let (symbol, label) = if is_input_mode {
            (
                Symbol::new("date_range", '\u{E916}'),
                l10n::get(MaterialString::DatePickerSwitchToCalendarMode),
            )
        } else {
            (
                Symbol::new("edit", '\u{E3C9}'),
                l10n::get(MaterialString::DatePickerSwitchToInputMode),
            )
        };
        let toggle = input_mode.clone();
        Box(Modifier::new()
            .size(Dp(40.0), Dp(40.0))
            .align_items(AlignItems::CENTER)
            .justify_content(JustifyContent::CENTER)
            .clip_rounded(Dp(20.0))
            .indication(crate::ripple::ripple(crate::ripple::RippleConfig {
                color: Some(theme().on_surface),
                bounded: true,
                ..Default::default()
            }))
            .clickable()
            .on_click(move || toggle.set_neq(!toggle.get()))
            .semantics(Semantics {
                role: Role::Button,
                label: Some(label.into()),
                enabled: true,
                ..Default::default()
            }))
        .child(
            Icon(symbol)
                .size(Sp(24.0))
                .color(config.colors.header_color),
        )
    } else {
        Box(Modifier::new())
    };

    let header = Column(
        Modifier::new()
            .fill_max_width()
            .min_height(DatePickerDefaults::HEADER_CONTAINER_HEIGHT),
    )
    .child((
        Row(Modifier::new()
            .fill_max_width()
            .align_items(AlignItems::CENTER)
            .justify_content(JustifyContent::SPACE_BETWEEN))
        .child((Box(Modifier::new().padding_values(PaddingValues {
            left: Dp(12.0),
            right: Dp(12.0),
            top: Dp(16.0),
            bottom: Dp::ZERO,
        }))
        .child(
            Text(title_text.to_string())
                .size(th.typography.label_large)
                .color(config.colors.header_color),
        ),)),
        Row(Modifier::new()
            .fill_max_width()
            .align_items(AlignItems::END))
        .child((
            Box(Modifier::new().padding_values(PaddingValues {
                left: Dp(12.0),
                right: Dp::ZERO,
                top: Dp::ZERO,
                bottom: Dp(12.0),
            }))
            .child(
                Text(headline_text)
                    .size(th.typography.headline_large)
                    .color(config.colors.header_color)
                    .single_line()
                    .semantics(
                        Semantics::new(Role::Text)
                            .with_label(headline_description)
                            .with_live_region(LiveRegion::Polite),
                    ),
            ),
            Spacer().modifier(Modifier::new().weight(1.0)),
            Box(Modifier::new().padding_values(PaddingValues {
                left: Dp::ZERO,
                right: Dp(12.0),
                top: Dp::ZERO,
                bottom: Dp(12.0),
            }))
            .child(mode_toggle),
        )),
    ));

    let month_year_label = formatter.format_month_year(month, year);
    let menu_label = month_year_label.clone();
    let month_button = Box(Modifier::new()
        .padding_values(PaddingValues {
            left: Dp(12.0),
            right: Dp(12.0),
            top: Dp(8.0),
            bottom: Dp(8.0),
        })
        .clip_rounded(Dp(20.0))
        .indication(crate::ripple::ripple(crate::ripple::RippleConfig {
            color: Some(theme().on_surface),
            bounded: true,
            ..Default::default()
        }))
        .clickable()
        .on_click({
            let y = year_picker_open.clone();
            let yp = year_pending.clone();
            let ys = year_scroll.clone();
            move || {
                // Open on the displayed year instead of the first one.
                let offset = ((year - range_start) as f32 / 3.0)
                    * (DatePickerDefaults::YEAR_CELL_HEIGHT.0 + 16.0);
                yp.set(offset);
                ys.set_offset(offset);
                y.set_neq(!y.get());
            }
        })
        .semantics(Semantics {
            role: Role::Button,
            label: Some(menu_label),
            enabled: true,
            ..Default::default()
        }))
    .child(
        Row(Modifier::new().align_items(AlignItems::CENTER)).child((
            Text(month_year_label)
                .size(th.typography.body_large)
                .color(config.colors.navigation_color),
            Box(Modifier::new().width(Dp(8.0))),
            Icon(if year_open {
                Symbol::new("arrow_drop_up", '\u{E5C7}')
            } else {
                Symbol::new("arrow_drop_down", '\u{E5C5}')
            })
            .size(Sp(24.0))
            .color(config.colors.navigation_color),
        )),
    );

    let month_row: View = if is_input_mode {
        // Compose shows no month navigation in input mode.
        Box(Modifier::new())
    } else {
        let arrows: View = if year_open {
            Box(Modifier::new())
        } else {
            Row(Modifier::new().align_items(AlignItems::CENTER)).child((
                navigation_button(
                    &instance_key,
                    l10n::get(MaterialString::DatePickerSwitchToPreviousMonth),
                    Symbol::new("keyboard_arrow_left", '\u{E314}'),
                    config.colors.navigation_color,
                    prev_enabled,
                    prev_month,
                ),
                navigation_button(
                    &instance_key,
                    l10n::get(MaterialString::DatePickerSwitchToNextMonth),
                    Symbol::new("keyboard_arrow_right", '\u{E315}'),
                    config.colors.navigation_color,
                    next_enabled,
                    next_month,
                ),
            ))
        };
        Row(Modifier::new()
            .fill_max_width()
            .height(Dp(56.0))
            .align_items(AlignItems::CENTER)
            .justify_content(JustifyContent::SPACE_BETWEEN))
        .child((month_button, arrows))
    };

    let start_dow = (start_dow + 7 - l10n::date_data().first_day_of_week as u32) % 7;

    let content: View = if is_input_mode {
        // The input field keeps the picker's width but not its height:
        // Compose lets the dialog collapse around it (InputTextFieldPadding).
        Box(Modifier::new()
            .fill_max_width()
            .padding_values(PaddingValues {
                left: Dp(12.0),
                right: Dp(12.0),
                top: Dp(10.0),
                bottom: Dp::ZERO,
            }))
        .child(DateInputWithRules(
            state.clone(),
            Modifier::new().fill_max_width(),
            None,
            config.selectable_dates.clone(),
            config.year_range,
        ))
    } else {
        let year_picker: View = {
            let sel_bg = config.colors.year_selected_container_color;
            let sel_fg = config.colors.year_selected_content_color;
            let unsel_fg = config.colors.year_unselected_content_color;
            let border_color = config.colors.today_border_color;
            let current_year = today.0;
            let years: Vec<i32> = (range_start..=range_end).collect();
            let rows: Vec<View> = years
                .chunks(3)
                .map(|chunk| {
                    let cells: Vec<View> = chunk
                        .iter()
                        .map(|&y| {
                            let selected = y == year;
                            let s = state.clone();
                            let yp = year_picker_open.clone();
                            let is_selectable = config
                                .selectable_dates
                                .as_ref()
                                .is_none_or(|rules| rules.is_selectable_year(y));
                            let year_fg = if !is_selectable {
                                unsel_fg.with_alpha_f32(0.38)
                            } else if selected {
                                sel_fg
                            } else {
                                unsel_fg
                            };
                            let mut m = Modifier::new()
                                .size(
                                    DatePickerDefaults::YEAR_CELL_WIDTH,
                                    DatePickerDefaults::YEAR_CELL_HEIGHT,
                                )
                                .background(if selected { sel_bg } else { Color::TRANSPARENT })
                                .clip_rounded(DatePickerDefaults::YEAR_CELL_HEIGHT * 0.5)
                                .align_items(AlignItems::CENTER)
                                .justify_content(JustifyContent::CENTER)
                                .indication(crate::ripple::ripple(crate::ripple::RippleConfig {
                                    color: Some(theme().on_surface),
                                    bounded: true,
                                    ..Default::default()
                                }));
                            let click_state = s.clone();
                            m = super::util::apply_enabled_click(m, is_selectable, move || {
                                let (_, m) = click_state.displayed_month_date();
                                click_state.set_displayed_month(y, m);
                                yp.set_neq(false);
                            });
                            let nav_state = s.clone();
                            let nav_pending = year_focus_pending.clone();
                            let nav_focus = year_focus.clone();
                            m = m.focusable(is_selectable).on_key_event(move |ev| {
                                if ev.event_type != KeyEventType::Down {
                                    return false;
                                }
                                let delta: i32 = match ev.key {
                                    Key::ArrowLeft => -1,
                                    Key::ArrowRight => 1,
                                    Key::ArrowUp => -3,
                                    Key::ArrowDown => 3,
                                    _ => return false,
                                };
                                let next = (y + delta).clamp(range_start, range_end);
                                if next == y {
                                    return false;
                                }
                                let (_, month) = nav_state.displayed_month_date();
                                nav_state.set_displayed_month(next, month);
                                // The requester still targets the old cell.
                                *nav_focus.target.borrow_mut() = None;
                                nav_pending.set(true);
                                true
                            });
                            if selected {
                                m = m.focus_requester((*year_focus).clone());
                                if year_focus_pending.with(|pending| *pending)
                                    && year_focus.try_request_focus()
                                {
                                    year_focus_pending.set(false);
                                }
                            }
                            m = m.semantics(Semantics {
                                role: Role::Button,
                                label: Some(l10n::get_with_arg(
                                    MaterialString::DatePickerNavigateToYearDescription,
                                    &y.to_string(),
                                )),
                                enabled: is_selectable,
                                selected: Some(selected),
                                ..Default::default()
                            });
                            if y == current_year && !selected {
                                m = m.border(
                                    DatePickerDefaults::TODAY_BORDER_WIDTH,
                                    border_color,
                                    DatePickerDefaults::YEAR_CELL_HEIGHT * 0.5,
                                );
                            }
                            Box(m).child(
                                Text(y.to_string())
                                    .size(th.typography.body_large)
                                    .color(year_fg),
                            )
                        })
                        .collect();
                    Row(Modifier::new()
                        .fill_max_width()
                        .justify_content(JustifyContent::SPACE_EVENLY))
                    .with_children(cells)
                })
                .collect();
            repose_ui::scroll::ScrollArea(
                Modifier::new().fill_max_width().height(Dp(336.0)),
                year_scroll.clone(),
                Column(
                    Modifier::new()
                        .fill_max_width()
                        .on_size_changed({
                            let ys = year_scroll.clone();
                            let yp = year_pending.clone();
                            move |size| {
                                // Copy out of the borrow before setting it
                                // again, or the RefCell panics.
                                let pending = *yp.get();
                                if pending.is_finite() && size.y > 0.0 {
                                    ys.set_offset(pending);
                                    yp.set(f32::NAN);
                                }
                            }
                        })
                        .semantics(Semantics::new(Role::Container).with_pane_title(l10n::get(
                            MaterialString::DatePickerYearPickerPaneTitle,
                        )))
                        .gap(Dp(16.0))
                        .padding_values(PaddingValues {
                            top: Dp(4.0),
                            bottom: Dp(4.0),
                            ..PaddingValues::default()
                        }),
                )
                .child(rows),
            )
        };
        let grid_state = state.clone();
        let calendar: View = {
            Column(
                Modifier::new()
                    .fill_max_width()
                    .offset(Dp(total_offset), Dp(0.0))
                    .on_pointer_down({
                        let drag_start = drag_start.clone();
                        let drag_last = drag_last.clone();
                        let drag_first = drag_first.clone();
                        let drag_x = drag_x.clone();
                        let dragging = dragging.clone();
                        let was_touch = was_touch.clone();
                        let start_drag_watch = start_drag_watch.clone();
                        move |e: PointerEvent| {
                            drag_start.set(e.position.x);
                            drag_first.set((e.position.x, web_time::Instant::now()));
                            drag_last.set((e.position.x, web_time::Instant::now()));
                            drag_x.set(0.0);
                            was_touch.set(repose_core::scroll::touch_gesture_active());
                            dragging.set(true);
                            start_drag_watch();
                        }
                    })
                    .on_pointer_move({
                        let drag_start = drag_start.clone();
                        let drag_last = drag_last.clone();
                        let drag_first = drag_first.clone();
                        let drag_x = drag_x.clone();
                        let dragging = dragging.clone();
                        let was_touch = was_touch.clone();
                        let start_drag_watch = start_drag_watch.clone();
                        move |e: PointerEvent| {
                            if !*dragging.get() {
                                if repose_core::scroll::touch_gesture_active() {
                                    was_touch.set(true);
                                    dragging.set(true);
                                    drag_start.set(e.position.x);
                                    drag_first.set((e.position.x, web_time::Instant::now()));
                                    drag_last.set((e.position.x, web_time::Instant::now()));
                                    drag_x.set(0.0);
                                    start_drag_watch();
                                }
                                return;
                            }
                            let start = *drag_start.get();
                            let page_w_px = Dp(calendar_slot(get_window_container_width()).0 * 7.0)
                                .to_px()
                                .0;
                            drag_x.set((e.position.x - start).clamp(-page_w_px, page_w_px));
                            drag_last.set((e.position.x, web_time::Instant::now()));
                        }
                    })
                    .on_pointer_up({
                        let drag_last = drag_last.clone();
                        let finish_drag = finish_drag.clone();
                        move |e: PointerEvent| {
                            drag_last.set((e.position.x, web_time::Instant::now()));
                            finish_drag(true);
                        }
                    })
                    .on_pointer_cancel({
                        let finish_drag = finish_drag.clone();
                        move |_e: PointerEvent| {
                            finish_drag(false);
                        }
                    }),
            )
            .child(BoxWithConstraints(
                Modifier::new().fill_max_width(),
                move |bounds| {
                    let state = grid_state.clone();
                    let slot = calendar_slot(bounds.max_width.0);
                    let cell = calendar_cell(slot);
                    let mut rows: Vec<View> = Vec::new();
                    // Arrows move the selection; keyboard focus follows it to
                    // the newly selected cell (Compose routes focus with a
                    // FocusRequester per calendar element).
                    let day_focus = remember_with_key(state.key("day-focus"), FocusRequester::new);
                    let day_focus_pending =
                        remember_mutable_with_key(state.key("day-focus-pending"), || false);
                    let dow_headers: Vec<View> = l10n::weekday_headers(true)
                        .into_iter()
                        .map(|d| {
                            Box(Modifier::new()
                                .size(slot, slot)
                                .align_items(AlignItems::CENTER)
                                .justify_content(JustifyContent::CENTER))
                            .child(
                                Text(d.to_string())
                                    .size(th.typography.body_large)
                                    .color(config.colors.weekday_color),
                            )
                        })
                        .collect();
                    rows.push(
                        Row(Modifier::new()
                            .fill_max_width()
                            .height(slot)
                            .justify_content(JustifyContent::SPACE_EVENLY))
                        .with_children(dow_headers),
                    );

                    for w in 0..6u32 {
                        let mut week: Vec<View> = Vec::new();
                        for d in 0..7u32 {
                            let cell_idx = w * 7 + d;
                            if cell_idx < start_dow {
                                week.push(Box(Modifier::new().size(slot, slot)));
                            } else {
                                let day_num = (cell_idx - start_dow + 1) as i32;
                                if day_num <= dim as i32 {
                                    let is_selected = year == sel_year
                                        && month == sel_month
                                        && day_num == day as i32;
                                    let is_today = today.0 == year
                                        && today.1 == month
                                        && today.2 == day_num as u32;
                                    let s = state.clone();
                                    let day_value = format!("{year:04}-{month:02}-{day_num:02}");
                                    let day_label = if is_today {
                                        format!(
                                            "{day_num}, {}",
                                            l10n::get(MaterialString::DatePickerTodayDescription)
                                        )
                                    } else {
                                        format!("{day_num}")
                                    };
                                    let day_color = if is_selected {
                                        config.colors.selected_day_color
                                    } else if is_today {
                                        config.colors.today_content_color
                                    } else {
                                        config.colors.day_color
                                    };
                                    let cell_bg = animate_color(
                                        s.key(&format!("bg-{}-{}-{}", year, month, day_num)),
                                        if is_selected {
                                            config.colors.selected_day_container_color
                                        } else {
                                            Color::TRANSPARENT
                                        },
                                        th.motion.color,
                                    );
                                    let is_selectable =
                                        config.selectable_dates.as_ref().is_none_or(|rules| {
                                            rules.is_selectable_date(year, month, day_num as u32)
                                        }) && year >= range_start
                                            && year <= range_end;
                                    let day_color = if is_selectable {
                                        day_color
                                    } else {
                                        config.colors.day_color.with_alpha_f32(0.38)
                                    };
                                    let cell_fg = animate_color(
                                        s.key(&format!("fg-{}-{}-{}", year, month, day_num)),
                                        day_color,
                                        th.motion.color,
                                    );
                                    let mut cell_mod = Modifier::new()
                                        .size(cell, cell)
                                        .background(cell_bg)
                                        .clip_rounded(cell * 0.5)
                                        .indication(crate::ripple::ripple(
                                            crate::ripple::RippleConfig {
                                                color: Some(theme().on_surface),
                                                bounded: true,
                                                ..Default::default()
                                            },
                                        ))
                                        .align_items(AlignItems::CENTER)
                                        .justify_content(JustifyContent::CENTER);
                                    cell_mod = super::util::apply_enabled_click(
                                        cell_mod,
                                        is_selectable,
                                        {
                                            let s = s.clone();
                                            move || {
                                                let (y, m) = s.displayed_month_date();
                                                s.set_date(y, m, day_num as u32);
                                            }
                                        },
                                    );
                                    cell_mod = cell_mod.focusable(is_selectable).on_key_event({
                                        let s = s.clone();
                                        let pending = day_focus_pending.clone();
                                        let focus = day_focus.clone();
                                        move |ev| {
                                            if ev.event_type != KeyEventType::Down {
                                                return false;
                                            }
                                            let delta: i32 = match ev.key {
                                                Key::ArrowLeft => -1,
                                                Key::ArrowRight => 1,
                                                Key::ArrowUp => -7,
                                                Key::ArrowDown => 7,
                                                _ => return false,
                                            };
                                            let (y, m) = s.displayed_month_date();
                                            let date = shift_date((y, m, day_num as u32), delta);
                                            let moved = s.set_date(date.0, date.1, date.2);
                                            // The requester still points at the old
                                            // cell: drop it so the retry waits for the
                                            // new cell to be laid out.
                                            *focus.target.borrow_mut() = None;
                                            pending.set(true);
                                            moved
                                        }
                                    });
                                    if is_selected {
                                        cell_mod = cell_mod.focus_requester((*day_focus).clone());
                                        if day_focus_pending.with(|pending| *pending)
                                            && day_focus.try_request_focus()
                                        {
                                            day_focus_pending.set(false);
                                        }
                                    }
                                    cell_mod = cell_mod.semantics(Semantics {
                                        role: Role::Button,
                                        label: Some(day_label),
                                        enabled: is_selectable,
                                        selected: Some(is_selected),
                                        value: Some(day_value),
                                        ..Default::default()
                                    });
                                    if is_today && !is_selected {
                                        cell_mod = cell_mod.border(
                                            DatePickerDefaults::TODAY_BORDER_WIDTH,
                                            config.colors.today_border_color,
                                            cell * 0.5,
                                        );
                                    }
                                    week.push(
                                        Box(Modifier::new()
                                            .size(slot, slot)
                                            .align_items(AlignItems::CENTER)
                                            .justify_content(JustifyContent::CENTER))
                                        .child(
                                            Box(cell_mod).child(
                                                Text(day_num.to_string())
                                                    .size(th.typography.body_large)
                                                    .color(cell_fg),
                                            ),
                                        ),
                                    );
                                } else {
                                    week.push(Box(Modifier::new().size(slot, slot)));
                                }
                            }
                        }
                        rows.push(
                            Row(Modifier::new()
                                .fill_max_width()
                                .height(slot)
                                .justify_content(JustifyContent::SPACE_EVENLY))
                            .with_children(week),
                        );
                    }
                    Column(Modifier::new().fill_max_width()).with_children(rows)
                },
            ))
        };
        ZStack(Modifier::new().fill_max_width()).child((
            calendar,
            AnimatedVisibility(
                year_open,
                year_picker,
                AnimatedVisibilityConfig {
                    key: state.key("year-picker-anim"),
                    spec: th.motion.default_effects,
                    enter: expandVertically(th.motion.default_effects)
                        + fadeInFrom(th.motion.default_effects, 0.6),
                    exit: shrinkVertically(th.motion.default_effects)
                        + fadeOut(th.motion.fast_effects),
                },
            ),
        ))
    };

    let mode_key = if is_input_mode { "input" } else { "calendar" };
    let fade_counter = remember_mutable_with_key(state.key("fade-count"), || 0i32);
    let prev_mode = remember_mutable_with_key(state.key("prev-mode"), || String::new());
    let current_mode = prev_mode.get().clone();
    if current_mode != mode_key {
        prev_mode.set(mode_key.to_string());
        let next_fade = *fade_counter.get() + 1;
        fade_counter.set(next_fade);
    }
    let content_fade = animate_f32_from(
        state.key(&format!("fade-{}", *fade_counter.get())),
        0.0,
        1.0,
        th.motion.fast_effects,
    );
    let mut content = content;
    content.modifier = content.modifier.alpha(content_fade);

    Column(
        config
            .modifier
            .background(config.colors.container_color)
            .fill_max_width()
            .max_width(DatePickerDefaults::CONTAINER_WIDTH)
            .padding_values(PaddingValues {
                left: DatePickerDefaults::HORIZONTAL_PADDING,
                right: DatePickerDefaults::HORIZONTAL_PADDING,
                top: Dp::ZERO,
                bottom: Dp::ZERO,
            })
            .semantics(Semantics {
                role: Role::Container,
                value: Some(selected_value),
                ..Default::default()
            }),
    )
    .child((
        header,
        month_row,
        content,
        Row(Modifier::new()
            .fill_max_width()
            .justify_content(JustifyContent::END)
            .gap(Dp(8.0))
            .padding_values(PaddingValues {
                bottom: Dp(8.0),
                ..PaddingValues::default()
            }))
        .child((
            TextButton(
                Modifier::new(),
                {
                    let on_dismiss = on_dismiss.clone();
                    move || (on_dismiss)()
                },
                ButtonConfig::default(),
                move || Text(dismiss_label.clone()).size(Sp(14.0)),
            )
            .semantics(Semantics {
                role: Role::Button,
                label: Some(dismiss_semantics_label),
                enabled: true,
                ..Default::default()
            }),
            TextButton(
                Modifier::new(),
                {
                    let on_confirm = on_confirm.clone();
                    let s = state.clone();
                    move || {
                        let (y, m, d) = s.selected_date();
                        on_confirm(y, m, d);
                    }
                },
                ButtonConfig::default(),
                move || Text(confirm_label.clone()).size(Sp(14.0)),
            )
            .semantics(Semantics {
                role: Role::Button,
                label: Some(confirm_semantics_label),
                enabled: true,
                ..Default::default()
            }),
        )),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_dates_are_not_exposed() {
        assert!(DatePickerState::try_new(2024, 2, 30).is_none());
        assert_eq!(
            DatePickerState::new(2024, 2, 30).selected_date(),
            (2024, 2, 29)
        );
        let state = DatePickerState::new(2024, 1, 31);
        assert!(!state.set_date(2023, 2, 29));
        assert_eq!(state.selected_date(), (2024, 1, 31));
        state.month.set(2);
        assert_eq!(state.day.get(), 29);
        state.year.set(2023);
        assert_eq!(state.day.get(), 28);
    }

    #[test]
    fn browsing_months_does_not_change_selection() {
        let state = DatePickerState::new(2024, 1, 31);
        assert_eq!(state.displayed_month_date(), (2024, 1));
        assert!(state.navigate_displayed_month(1));
        assert_eq!(state.displayed_month_date(), (2024, 2));
        assert_eq!(state.selected_date(), (2024, 1, 31));
        assert!(state.navigate_displayed_month(-1));
        assert_eq!(state.displayed_month_date(), (2024, 1));
        assert_eq!(state.selected_date(), (2024, 1, 31));
        assert!(state.set_date(2024, 2, 29));
        assert_eq!(state.displayed_month_date(), (2024, 2));
        let edge = DatePickerState::new(YEAR_RANGE_FIRST, 1, 15);
        assert!(!edge.navigate_displayed_month(-1));
        assert_eq!(edge.displayed_month_date(), (YEAR_RANGE_FIRST, 1));
    }

    #[test]
    fn arrow_keys_move_focus_with_the_selected_day() {
        use repose_ui_test::UiTest;

        let state = Rc::new(DatePickerState::new(2024, 5, 15));
        let ui = UiTest::new((400, 1200), move || {
            DatePicker(
                state.clone(),
                Rc::new(|_, _, _| {}),
                Rc::new(|| {}),
                DatePickerConfig::default(),
            )
        });
        ui.advance_frames(30);
        let frame = ui.frame();
        let label_of = |id: u64| {
            frame
                .semantics_nodes
                .iter()
                .find(|node| node.id == id)
                .and_then(|node| node.label.clone())
        };
        let dispatch = frame
            .hit_regions
            .iter()
            .filter(|hit| hit.on_key_event.is_some())
            .find_map(|hit| {
                (label_of(hit.id).as_deref() == Some("15"))
                    .then(|| hit.on_key_event.clone().unwrap())
            })
            .expect("the selected day handles keys");
        dispatch(KeyEvent {
            key: Key::ArrowRight,
            modifiers: Modifiers::default(),
            is_repeat: false,
            event_type: KeyEventType::Down,
            utf16_code_point: 0,
            physical: None,
        });
        ui.advance_frames(5);
        let focused = ui
            .frame()
            .semantics_nodes
            .iter()
            .find(|node| node.focused)
            .and_then(|node| node.label.clone());
        assert_eq!(
            focused.as_deref(),
            Some("16"),
            "focus follows the arrow to the next day"
        );
    }

    #[test]
    fn arrow_keys_navigate_the_year_grid() {
        use repose_ui_test::UiTest;

        let state = Rc::new(DatePickerState::new(2024, 5, 15));
        let read = state.clone();
        let ui = UiTest::new((400, 1200), move || {
            DatePicker(
                state.clone(),
                Rc::new(|_, _, _| {}),
                Rc::new(|| {}),
                DatePickerConfig::default(),
            )
        });
        ui.advance_frames(30);
        let frame = ui.frame();
        let label_of = |id: u64| {
            frame
                .semantics_nodes
                .iter()
                .find(|node| node.id == id)
                .and_then(|node| node.label.clone())
        };
        let open_year = frame
            .hit_regions
            .iter()
            .find(|hit| {
                hit.on_click.is_some()
                    && label_of(hit.id).is_some_and(|label| label.contains("2024"))
            })
            .expect("the year button")
            .on_click
            .clone()
            .unwrap();
        open_year();
        ui.advance_frames(10);
        let frame = ui.frame();
        let label_of = |id: u64| {
            frame
                .semantics_nodes
                .iter()
                .find(|node| node.id == id)
                .and_then(|node| node.label.clone())
        };
        let dispatch = frame
            .hit_regions
            .iter()
            .filter(|hit| hit.on_key_event.is_some())
            .find_map(|hit| {
                label_of(hit.id)
                    .filter(|label| label.contains("2024"))
                    .map(|_| hit.on_key_event.clone().unwrap())
            })
            .expect("a year cell handles keys");
        dispatch(KeyEvent {
            key: Key::ArrowRight,
            modifiers: Modifiers::default(),
            is_repeat: false,
            event_type: KeyEventType::Down,
            utf16_code_point: 0,
            physical: None,
        });
        ui.advance_frames(5);
        assert_eq!(read.displayed_month_date().0, 2025, "the year advances");
        let focused = ui
            .frame()
            .semantics_nodes
            .iter()
            .find(|node| node.focused)
            .and_then(|node| node.label.clone());
        assert!(
            focused
                .as_deref()
                .is_some_and(|label| label.contains("2025")),
            "focus follows the year: {focused:?}"
        );
    }

    #[test]
    fn date_range_selection_orders_and_restarts() {
        let state = DateRangePickerState::new();
        assert_eq!(state.range(), None);
        state.select((2024, 5, 10));
        assert_eq!(state.range(), None);
        state.select((2024, 5, 3));
        assert_eq!(state.range(), None);
        assert_eq!(state.start.get(), Some((2024, 5, 3)));
        state.select((2024, 5, 15));
        assert_eq!(state.range(), Some(((2024, 5, 3), (2024, 5, 15))));
        state.select((2024, 6, 1));
        assert_eq!(state.range(), None);
        assert_eq!(state.start.get(), Some((2024, 6, 1)));
    }
}

pub type CalendarDate = (i32, u32, u32);

pub struct DateRangePickerState {
    pub start: Signal<Option<CalendarDate>>,
    pub end: Signal<Option<CalendarDate>>,
    pub selecting_end: Signal<bool>,
    pub year: Signal<i32>,
    pub month: Signal<u32>,
    id: u64,
}

impl DateRangePickerState {
    pub fn new() -> Self {
        let (y, m, _) = today_date();
        Self {
            start: signal(None),
            end: signal(None),
            selecting_end: signal(false),
            year: signal(y),
            month: signal(m),
            id: unique_component_id(),
        }
    }

    pub fn key(&self, suffix: &str) -> String {
        format!("date-range-picker:{}_{}", self.id, suffix)
    }

    pub fn range(&self) -> Option<(CalendarDate, CalendarDate)> {
        match (self.start.get(), self.end.get()) {
            (Some(s), Some(e)) if s <= e => Some((s, e)),
            (Some(s), Some(e)) => Some((e, s)),
            _ => None,
        }
    }

    pub fn select(&self, date: CalendarDate) {
        if !self.selecting_end.get() || self.start.get().is_none() {
            self.start.set(Some(date));
            self.end.set(None);
            self.selecting_end.set(true);
        } else if self.start.get().is_some_and(|s| date < s) {
            self.start.set(Some(date));
            self.end.set(None);
        } else {
            self.end.set(Some(date));
            self.selecting_end.set(false);
        }
    }

    pub fn clear(&self) {
        self.start.set(None);
        self.end.set(None);
        self.selecting_end.set(false);
    }
}

impl Default for DateRangePickerState {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone)]
pub struct DateRangePickerConfig {
    pub modifier: Modifier,
    pub colors: DatePickerColors,
    pub confirm_label: String,
    pub dismiss_label: String,
    /// Optional date selectability rules (Compose `selectableDates`).
    pub selectable_dates: Option<Rc<dyn SelectableDates>>,
    /// Optional selectable year window (Compose `yearRange`).
    pub year_range: Option<(i32, i32)>,
    /// Optional display formatter (Compose `dateFormatter`).
    pub formatter: Option<Rc<dyn DatePickerFormatter>>,
}

impl Default for DateRangePickerConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            colors: DatePickerColors::default(),
            confirm_label: DatePickerDefaults::CONFIRM_LABEL.to_string(),
            dismiss_label: DatePickerDefaults::DISMISS_LABEL.to_string(),
            selectable_dates: None,
            year_range: None,
            formatter: None,
        }
    }
}

pub fn DateRangePicker(
    state: Rc<DateRangePickerState>,
    on_confirm: Rc<dyn Fn(CalendarDate, CalendarDate)>,
    on_dismiss: Rc<dyn Fn()>,
    config: DateRangePickerConfig,
) -> View {
    let th = theme();
    let instance_key = state.key("navigation");
    let year = state.year.get();
    let month = state.month.get().clamp(1, 12);
    let dim = days_in_month(year, month);
    let start_dow =
        (first_day_of_month(year, month) + 7 - l10n::date_data().first_day_of_week as u32) % 7;
    let today = today_date();
    let (start, end) = (state.start.get(), state.end.get());
    let (lo, hi) = match (start, end) {
        (Some(s), Some(e)) if s <= e => (Some(s), Some(e)),
        (Some(s), Some(e)) => (Some(e), Some(s)),
        (s, None) => (s, s),
        (None, _) => (None, None),
    };

    let prev_month = {
        let s = state.clone();
        move || {
            let (y, m) = (s.year.get(), s.month.get().clamp(1, 12));
            let (next_y, next_m) = if m == 1 {
                (y.saturating_sub(1), 12)
            } else {
                (y, m - 1)
            };
            s.year.set_neq(next_y);
            s.month.set_neq(next_m);
        }
    };
    let next_month = {
        let s = state.clone();
        move || {
            let (y, m) = (s.year.get(), s.month.get().clamp(1, 12));
            let (next_y, next_m) = if m == 12 {
                (y.saturating_add(1), 1)
            } else {
                (y, m + 1)
            };
            s.year.set_neq(next_y);
            s.month.set_neq(next_m);
        }
    };
    let (range_start, range_end) = config
        .year_range
        .unwrap_or((YEAR_RANGE_FIRST, YEAR_RANGE_LAST));
    let prev_enabled = !(year <= range_start && month == 1);
    let next_enabled = !(year >= range_end && month == 12);

    let fmt = |d: CalendarDate| format!("{:04}-{:02}-{:02}", d.0, d.1, d.2);
    let value = match (lo, hi) {
        (Some(l), Some(h)) => format!("{} \u{2013} {}", fmt(l), fmt(h)),
        _ => "No range selected".into(),
    };
    let dismiss_label = config.dismiss_label.clone();
    let confirm_label = config.confirm_label.clone();
    let range_bg = theme().secondary_container;
    let range_fg = theme().on_secondary_container;
    let grid_state = state.clone();
    // Grid position of a date inside the displayed month, and whether the
    // selected range reaches past the grid, for the continuous range band.
    let cell_pos = move |date: CalendarDate| -> (u32, u32) {
        let idx = start_dow + date.2 - 1;
        (idx / 7, idx % 7)
    };
    let displayed_first = (year, month, 1u32);
    let displayed_last = (year, month, dim);
    // The band is drawn from the start to the end of the selection, clamped
    // into the displayed month, and only for months the range intersects.
    let range = match (lo, hi) {
        (Some(l), Some(h)) if l != h => Some((l, h)),
        _ => None,
    };
    let overlaps = range.is_some_and(|(l, h)| l <= displayed_last && h >= displayed_first);
    let lo_pos = cell_pos(
        range
            .map(|(l, _)| l.max(displayed_first))
            .unwrap_or(displayed_first),
    );
    let hi_pos = cell_pos(
        range
            .map(|(_, h)| h.min(displayed_last))
            .unwrap_or(displayed_last),
    );
    let rtl = locals::text_direction() == locals::TextDirection::Rtl;

    Column(
        config
            .modifier
            .background(config.colors.container_color)
            .fill_max_width()
            .max_width(DatePickerDefaults::CONTAINER_WIDTH)
            .padding_values(PaddingValues {
                left: DatePickerDefaults::HORIZONTAL_PADDING,
                right: DatePickerDefaults::HORIZONTAL_PADDING,
                top: Dp::ZERO,
                bottom: Dp::ZERO,
            })
            .semantics(Semantics {
                role: Role::Container,
                value: Some(value),
                ..Default::default()
            }),
    )
    .child((
        Row(Modifier::new()
            .fill_max_width()
            .align_items(AlignItems::CENTER)
            .justify_content(JustifyContent::SPACE_BETWEEN))
        .child((
            navigation_button(
                &instance_key,
                l10n::get(MaterialString::DatePickerSwitchToPreviousMonth),
                Symbol::new("keyboard_arrow_left", '\u{E314}'),
                config.colors.navigation_color,
                prev_enabled,
                prev_month,
            ),
            Text(
                config
                    .formatter
                    .clone()
                    .unwrap_or_else(|| Rc::new(DefaultDatePickerFormatter))
                    .format_month_year(month, year),
            )
            .size(th.typography.title_small)
            .color(config.colors.header_color),
            navigation_button(
                &instance_key,
                l10n::get(MaterialString::DatePickerSwitchToNextMonth),
                Symbol::new("keyboard_arrow_right", '\u{E315}'),
                config.colors.navigation_color,
                next_enabled,
                next_month,
            ),
        )),
        BoxWithConstraints(Modifier::new().fill_max_width(), move |bounds| {
            let state = grid_state.clone();
            let slot = calendar_slot(bounds.max_width.0);
            let cell = calendar_cell(slot);
            let row_w = bounds.max_width.0;
            let h_gap = ((row_w - 7.0 * slot.0) / 8.0).max(0.0);
            let cell_center = |col: u32| (col as f32 + 1.0) * h_gap + (col as f32 + 0.5) * slot.0;
            let band_h = Dp(DatePickerDefaults::STATE_LAYER_HEIGHT.0.min(slot.0));
            let band_top_px = (slot - band_h).to_px().0 * 0.5;
            let mut rows: Vec<View> = Vec::new();
            rows.push(
                Row(Modifier::new()
                    .fill_max_width()
                    .height(slot)
                    .justify_content(JustifyContent::SPACE_EVENLY))
                .with_children(
                    l10n::weekday_headers(true)
                        .into_iter()
                        .map(|d| {
                            Box(Modifier::new()
                                .size(slot, slot)
                                .align_items(AlignItems::CENTER)
                                .justify_content(JustifyContent::CENTER))
                            .child(
                                Text(d.to_string())
                                    .size(th.typography.body_large)
                                    .color(config.colors.weekday_color),
                            )
                        })
                        .collect(),
                ),
            );
            for w in 0..6u32 {
                let mut week: Vec<View> = Vec::new();
                for d in 0..7u32 {
                    let cell_idx = w * 7 + d;
                    if cell_idx < start_dow {
                        week.push(Box(Modifier::new().size(slot, slot)));
                    } else {
                        let day_num = (cell_idx - start_dow + 1) as i32;
                        if day_num <= dim as i32 {
                            let date = (year, month, day_num as u32);
                            let is_endpoint = lo == Some(date) || (hi == Some(date) && lo != hi);
                            let in_range = match (lo, hi) {
                                (Some(l), Some(h)) => date > l && date < h,
                                _ => false,
                            };
                            let is_today = today == date;
                            let s = state.clone();
                            let is_selectable =
                                config.selectable_dates.as_ref().is_none_or(|rules| {
                                    rules.is_selectable_date(year, month, day_num as u32)
                                }) && year >= range_start
                                    && year <= range_end;
                            let day_color = if !is_selectable {
                                config.colors.day_color.with_alpha_f32(0.38)
                            } else if is_endpoint {
                                config.colors.selected_day_color
                            } else if in_range {
                                range_fg
                            } else if is_today {
                                config.colors.today_content_color
                            } else {
                                config.colors.day_color
                            };
                            let cell_bg = animate_color(
                                s.key(&format!("bg-{}-{}-{}", year, month, day_num)),
                                if is_endpoint {
                                    config.colors.selected_day_container_color
                                } else {
                                    Color::TRANSPARENT
                                },
                                th.motion.color,
                            );
                            let cell_fg = animate_color(
                                s.key(&format!("fg-{}-{}-{}", year, month, day_num)),
                                day_color,
                                th.motion.color,
                            );
                            let mut inner_mod = Modifier::new()
                                .size(cell, cell)
                                .background(cell_bg)
                                .clip_rounded(cell * 0.5)
                                .indication(crate::ripple::ripple(crate::ripple::RippleConfig {
                                    color: Some(theme().on_surface),
                                    radius: Some(cell * 0.5),
                                    bounded: true,
                                    ..Default::default()
                                }))
                                .align_items(AlignItems::CENTER)
                                .justify_content(JustifyContent::CENTER);
                            inner_mod = super::util::apply_enabled_click(
                                inner_mod,
                                is_selectable,
                                move || s.select(date),
                            );
                            inner_mod = inner_mod.semantics(Semantics {
                                role: Role::Button,
                                label: Some(day_num.to_string()),
                                enabled: is_selectable,
                                selected: Some(is_endpoint || in_range),
                                value: Some(fmt(date)),
                                ..Default::default()
                            });
                            if is_today && !is_endpoint {
                                inner_mod = inner_mod.border(
                                    DatePickerDefaults::TODAY_BORDER_WIDTH,
                                    config.colors.today_border_color,
                                    cell * 0.5,
                                );
                            }
                            week.push(
                                Box(Modifier::new()
                                    .size(slot, slot)
                                    .align_items(AlignItems::CENTER)
                                    .justify_content(JustifyContent::CENTER))
                                .child(
                                    Box(inner_mod).child(
                                        Text(day_num.to_string())
                                            .size(th.typography.body_large)
                                            .color(cell_fg),
                                    ),
                                ),
                            );
                        } else {
                            week.push(Box(Modifier::new().size(slot, slot)));
                        }
                    }
                }
                let band = if overlaps && w >= lo_pos.0 && w <= hi_pos.0 {
                    let x0 = if w == lo_pos.0 {
                        cell_center(lo_pos.1)
                    } else {
                        0.0
                    };
                    let x1 = if w == hi_pos.0 {
                        cell_center(hi_pos.1)
                    } else {
                        row_w
                    };
                    // Band coordinates are Dp; mirror them in RTL because the
                    // grid lays its columns out right to left.
                    let row_w_px = Dp(row_w).to_px().0;
                    let (x0_px, x1_px) = if rtl {
                        (row_w_px - Dp(x1).to_px().0, row_w_px - Dp(x0).to_px().0)
                    } else {
                        (Dp(x0).to_px().0, Dp(x1).to_px().0)
                    };
                    (x1_px - x0_px > 0.5).then_some((x0_px, x1_px))
                } else {
                    None
                };
                let mut row_m = Modifier::new()
                    .fill_max_width()
                    .height(slot)
                    .justify_content(JustifyContent::SPACE_EVENLY);
                if let Some((x0, x1)) = band {
                    row_m = row_m.painter(move |scene: &mut Scene, rect: Rect, alpha: f32| {
                        scene.nodes.push(SceneNode::Rect {
                            rect: Rect {
                                x: rect.x + x0,
                                y: rect.y + band_top_px,
                                w: x1 - x0,
                                h: band_h.to_px().0,
                            },
                            brush: Brush::Solid(Color(
                                range_bg.0,
                                range_bg.1,
                                range_bg.2,
                                ((range_bg.3 as f32) * alpha).clamp(0.0, 255.0) as u8,
                            )),
                            radius: [Px::ZERO; 4],
                        });
                    });
                }
                rows.push(Row(row_m).with_children(week));
            }
            Column(Modifier::new().fill_max_width()).with_children(rows)
        }),
        Row(Modifier::new()
            .fill_max_width()
            .justify_content(JustifyContent::END)
            .gap(Dp(8.0))
            .padding_values(PaddingValues {
                bottom: Dp(8.0),
                ..PaddingValues::default()
            }))
        .child((
            TextButton(
                Modifier::new(),
                {
                    let on_dismiss = on_dismiss.clone();
                    move || (on_dismiss)()
                },
                ButtonConfig::default(),
                move || Text(dismiss_label.clone()).size(Sp(14.0)),
            ),
            TextButton(
                Modifier::new(),
                {
                    let on_confirm = on_confirm.clone();
                    let state = state.clone();
                    move || {
                        if let Some((s, e)) = state.range() {
                            on_confirm(s, e);
                        }
                    }
                },
                ButtonConfig::default(),
                move || Text(confirm_label.clone()).size(Sp(14.0)),
            ),
        )),
    ))
}

fn parse_calendar_date(text: &str) -> Option<CalendarDate> {
    let mut parts = text.trim().split('-');
    let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let (y, m, d) = (
        y.parse::<i32>().ok()?,
        m.parse::<u32>().ok()?,
        d.parse::<u32>().ok()?,
    );
    is_valid_date(y, m, d).then_some((y, m, d))
}

pub fn DateInput(state: Rc<DatePickerState>, modifier: Modifier, label: Option<String>) -> View {
    DateInputWithRules(state, modifier, label, None, None)
}

/// [`DateInput`] that also rejects dates refused by `selectable_dates` or
/// outside `year_range` (Compose validates the typed date against the state's
/// selectable dates and year range).
pub fn DateInputWithRules(
    state: Rc<DatePickerState>,
    modifier: Modifier,
    label: Option<String>,
    selectable_dates: Option<Rc<dyn SelectableDates>>,
    year_range: Option<(i32, i32)>,
) -> View {
    let (y, m, d) = state.selected_date();
    let formatted = format!("{y:04}-{m:02}-{d:02}");
    let draft = remember_mutable_with_key(state.key("input-draft"), || formatted.clone());
    let last_synced = remember_mutable_with_key(state.key("input-synced"), || formatted.clone());
    if *last_synced.get() != formatted {
        last_synced.set(formatted.clone());
        draft.set(formatted);
    }
    let error = remember_mutable_with_key(state.key("input-error-msg"), || Option::<String>::None);
    let mut config = OutlinedTextFieldConfig {
        label,
        single_line: true,
        is_error: error.get().is_some(),
        supporting_text: (*error.get()).clone(),
        ..Default::default()
    };
    config.placeholder = Some("YYYY-MM-DD".into());
    let draft_text = (*draft.get()).clone();
    OutlinedTextField(
        modifier,
        draft_text,
        move |v| {
            draft.set(v.clone());
            if v.trim().is_empty() {
                error.set(None);
                return;
            }
            match parse_calendar_date(&v) {
                Some((y, m, d)) => {
                    // The calendar itself never leaves this window, so input
                    // is validated against it even without an explicit range.
                    let (lo, hi) = year_range.unwrap_or((YEAR_RANGE_FIRST, YEAR_RANGE_LAST));
                    let allowed = y >= lo
                        && y <= hi
                        && selectable_dates
                            .as_ref()
                            .is_none_or(|rules| rules.is_selectable_date(y, m, d));
                    error.set(None);
                    if allowed && state.set_date(y, m, d) {
                        last_synced.set(format!("{y:04}-{m:02}-{d:02}"));
                    } else {
                        error.set(Some("Date is not selectable".into()));
                    }
                }
                None => error.set(Some("Invalid date".into())),
            }
        },
        config,
    )
}

pub fn DateRangeInput(
    state: Rc<DateRangePickerState>,
    modifier: Modifier,
    start_label: Option<String>,
    end_label: Option<String>,
) -> View {
    let fmt = |d: CalendarDate| format!("{:04}-{:02}-{:02}", d.0, d.1, d.2);
    let start_fmt = state.start.get().map(&fmt).unwrap_or_default();
    let end_fmt = state.end.get().map(&fmt).unwrap_or_default();
    let start_draft =
        remember_mutable_with_key(state.key("range-start-draft"), || start_fmt.clone());
    let end_draft = remember_mutable_with_key(state.key("range-end-draft"), || end_fmt.clone());
    let start_synced =
        remember_mutable_with_key(state.key("range-start-synced"), || start_fmt.clone());
    let end_synced = remember_mutable_with_key(state.key("range-end-synced"), || end_fmt.clone());
    if *start_synced.get() != start_fmt {
        start_synced.set(start_fmt.clone());
        start_draft.set(start_fmt);
    }
    if *end_synced.get() != end_fmt {
        end_synced.set(end_fmt.clone());
        end_draft.set(end_fmt);
    }
    let start_err =
        remember_mutable_with_key(state.key("range-start-err"), || Option::<String>::None);
    let end_err = remember_mutable_with_key(state.key("range-end-err"), || Option::<String>::None);
    let st_start = state.clone();
    let st_end = state.clone();
    let start_draft_text = (*start_draft.get()).clone();
    let end_draft_text = (*end_draft.get()).clone();
    let start_err_msg = (*start_err.get()).clone();
    let end_err_msg = (*end_err.get()).clone();
    Row(modifier.align_items(AlignItems::CENTER).gap(Dp(8.0))).child((
        OutlinedTextField(
            Modifier::new().flex_grow(1.0),
            start_draft_text,
            {
                let start_draft = start_draft.clone();
                let start_err = start_err.clone();
                move |v| {
                    start_draft.set(v.clone());
                    if v.trim().is_empty() {
                        start_err.set(None);
                        return;
                    }
                    match parse_calendar_date(&v) {
                        Some(date) => {
                            start_err.set(None);
                            st_start.start.set(Some(date));
                            st_start.selecting_end.set(true);
                        }
                        None => start_err.set(Some("Invalid date".into())),
                    }
                }
            },
            OutlinedTextFieldConfig {
                label: start_label,
                single_line: true,
                is_error: start_err_msg.is_some(),
                supporting_text: start_err_msg.clone(),
                placeholder: Some("YYYY-MM-DD".into()),
                ..Default::default()
            },
        ),
        Text("–").size(theme().typography.title_medium),
        OutlinedTextField(
            Modifier::new().flex_grow(1.0),
            end_draft_text,
            {
                let end_draft = end_draft.clone();
                let end_err = end_err.clone();
                move |v| {
                    end_draft.set(v.clone());
                    if v.trim().is_empty() {
                        end_err.set(None);
                        return;
                    }
                    match parse_calendar_date(&v) {
                        Some(date) => {
                            end_err.set(None);
                            st_end.end.set(Some(date));
                            st_end.selecting_end.set(false);
                        }
                        None => end_err.set(Some("Invalid date".into())),
                    }
                }
            },
            OutlinedTextFieldConfig {
                label: end_label,
                single_line: true,
                is_error: end_err_msg.is_some(),
                supporting_text: end_err_msg.clone(),
                placeholder: Some("YYYY-MM-DD".into()),
                ..Default::default()
            },
        ),
    ))
}
