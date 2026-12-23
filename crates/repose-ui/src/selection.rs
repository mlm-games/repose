//! Selectable text as a fluent modifier on `Text` views.
//!
//! Mirrors Compose-style selection for a single `Text`:
//! - Drag to select (byte range, multi-line highlight)
//! - Double-tap -> select word under pointer
//! - Triple-tap -> select all
//! - Shift+click / shift+drag -> extend from previous anchor
//! - Primary selection (middle-click paste) + Ctrl/Cmd+C via `Action::Copy`
//!
//! The highlight itself is painted by the layout engine from the node's real
//! text layout (Compose's `SelectionController` drawing
//! `getPathForRange`), so it tracks wrapping, line height and text alignment.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use repose_core::prelude::*;
use repose_core::{CursorIcon, PointerEvent, PointerKind, TextRange, TextSelection, View};
use web_time::{Duration, Instant};

use crate::textfield::word_range;
use crate::{Text, TextStyle};

// Shared tap-timing with TextFieldState (textfield.rs): 300ms double-tap
// window, 12px slop, cycling single -> double -> triple.
const DOUBLE_TAP_MS: u64 = 300;
const TRIPLE_TAP_MS: u64 = 500;
const TAP_SLOP_PX: f32 = 12.0;

/// Fluent selectable modifier for `Text` views.
///
/// Call after styling: `Text(...).size(16.0).selectable(|sel| ...)`.
pub trait SelectableTextExt {
    fn selectable(self, on_selection_change: impl Fn(Option<(usize, usize)>) + 'static) -> View;
}

impl SelectableTextExt for View {
    fn selectable(self, on_selection_change: impl Fn(Option<(usize, usize)>) + 'static) -> View {
        let text = match &self.kind {
            ViewKind::Text { text, .. } => text.clone(),
            _ => return self,
        };
        make_selectable(self, text, on_selection_change)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Adjustment {
    Character,
    Word,
    Paragraph,
}

/// Backward-compatible free function.
pub fn SelectableText(
    text: impl Into<String>,
    font_size_sp: Sp,
    on_selection_change: impl Fn(Option<(usize, usize)>) + 'static,
) -> View {
    Text(text)
        .size(font_size_sp)
        .selectable(on_selection_change)
}

fn make_selectable(
    mut v: View,
    text: String,
    on_selection_change: impl Fn(Option<(usize, usize)>) + 'static,
) -> View {
    let text_for_handlers: Rc<str> = text.into();
    let selection = TextSelection::clone(&repose_core::remember_auto(
        "selection",
        TextSelection::default,
    ));
    let anchor = repose_core::remember_auto("selection-anchor", || Cell::new((0usize, 0usize)));
    let touch =
        repose_core::remember_auto("selection-touch", || Cell::new(None::<(PointerId, usize)>));
    let focus = repose_core::remember_auto("selection-focus", FocusRequester::new);
    let focus = v
        .modifier
        .focus_requester
        .clone()
        .unwrap_or_else(|| (*focus).clone());
    let dragging = repose_core::remember_auto("selection-drag", || RefCell::new(false));
    let adjustment =
        repose_core::remember_auto("selection-adjust", || RefCell::new(Adjustment::Character));
    let last_tap_time =
        repose_core::remember_auto("selection-time", || RefCell::new(None::<Instant>));
    let last_tap_pos =
        repose_core::remember_auto("selection-position", || RefCell::new(None::<(f32, f32)>));
    let tap_count = repose_core::remember_auto("selection-taps", || RefCell::new(0u8));
    let previous =
        repose_core::remember_auto("selection-text", || RefCell::new(text_for_handlers.clone()));
    if *previous.borrow() != text_for_handlers {
        *previous.borrow_mut() = text_for_handlers.clone();
        selection.set_range(None);
        anchor.set((0, 0));
        touch.set(None);
        *dragging.borrow_mut() = false;
        *tap_count.borrow_mut() = 0;
    }

    let callback = Rc::new(on_selection_change);

    let set_sel = {
        let selection = selection.clone();
        let callback = callback.clone();
        move |s: Option<(usize, usize)>| {
            selection.set_range(s.map(|(a, b)| TextRange { start: a, end: b }));
            callback(s);
        }
    };

    let hit_test = {
        let selection = selection.clone();
        let text = text_for_handlers.clone();
        move |x, y| {
            let offset = selection.offset_for_position(x, y);
            text.floor_char_boundary(offset.min(text.len()))
        }
    };

    let word = {
        let text = text_for_handlers.clone();
        let objects = match &v.kind {
            ViewKind::Text { inline_content, .. } => inline_content.clone(),
            _ => None,
        };
        move |byte| {
            if let Some(span) = objects
                .as_deref()
                .unwrap_or_default()
                .iter()
                .find(|s| s.start <= byte && byte <= s.end)
            {
                (span.start, span.end)
            } else {
                word_range(&text, byte)
            }
        }
    };
    let on_long_click = {
        let touch = touch.clone();
        let focus = focus.clone();
        let anchor = anchor.clone();
        let dragging = dragging.clone();
        let adjustment = adjustment.clone();
        let set_sel = set_sel.clone();
        let word = word.clone();
        let previous = v.modifier.on_long_click.clone();
        move || {
            let Some((_, byte)) = touch.get() else {
                if let Some(callback) = &previous {
                    callback();
                }
                return;
            };
            focus.request_focus();
            let span = word(byte);
            anchor.set(span);
            *adjustment.borrow_mut() = Adjustment::Word;
            *dragging.borrow_mut() = true;
            set_sel(Some(span));
            repose_core::haptics::perform(repose_core::haptics::HapticFeedbackType::TextHandleMove);
        }
    };

    let on_down = {
        let text = text_for_handlers.clone();
        let anchor = anchor.clone();
        let dragging = dragging.clone();
        let adjustment = adjustment.clone();
        let last_tap_time = last_tap_time.clone();
        let last_tap_pos = last_tap_pos.clone();
        let tap_count = tap_count.clone();
        let set_sel = set_sel.clone();
        let hit_test = hit_test.clone();
        let focus = focus.clone();
        let touch = touch.clone();
        let word = word.clone();
        let selection = selection.clone();
        move |ev: PointerEvent| {
            if !matches!(ev.event, PointerEventKind::Down(PointerButton::Primary))
                || touch.get().is_some()
            {
                return;
            }
            let byte = hit_test(ev.position.x, ev.position.y);
            selection.set_toolbar(None);
            if ev.kind != PointerKind::Mouse {
                touch.set(Some((ev.id, byte)));
                *dragging.borrow_mut() = false;
                *tap_count.borrow_mut() = 0;
                return;
            }
            focus.request_focus();

            // Tap counting
            let now = Instant::now();
            let pos = (ev.position.x, ev.position.y);
            let mut count = *tap_count.borrow();
            let mut is_multi = false;
            if let (Some(t), Some(p)) = (*last_tap_time.borrow(), *last_tap_pos.borrow()) {
                let dt = now.saturating_duration_since(t);
                let dist = ((pos.0 - p.0).powi(2) + (pos.1 - p.1).powi(2)).sqrt();
                if count == 0 {
                    count = 1;
                } else if count == 1
                    && dt < Duration::from_millis(DOUBLE_TAP_MS)
                    && dist < TAP_SLOP_PX
                {
                    count = 2;
                    is_multi = true;
                } else if count >= 2
                    && dt < Duration::from_millis(TRIPLE_TAP_MS)
                    && dist < TAP_SLOP_PX
                {
                    count = if count >= 3 {
                        1
                    } else {
                        count.saturating_add(1)
                    };
                    is_multi = true;
                } else {
                    count = 1;
                }
            } else {
                count = 1;
            }
            *tap_count.borrow_mut() = count;
            *last_tap_time.borrow_mut() = Some(now);
            *last_tap_pos.borrow_mut() = Some(pos);

            let shift = ev.modifiers.shift;

            if count >= 3 {
                // Triple-tap: select the paragraph (Compose
                // `SelectionAdjustment.Paragraph`).
                let (s, e) = crate::textfield::paragraph_range(&text, byte);
                let sel = Some((s, e));
                anchor.set((s, e));
                *adjustment.borrow_mut() = Adjustment::Paragraph;
                set_sel(sel);
                *dragging.borrow_mut() = true;
                if e > s {
                    repose_core::clipboard::set_primary_selection(&text[s..e]);
                }
                let _ = is_multi;
                return;
            }

            if count == 2 {
                // Double-tap: select word
                let (s, e) = word(byte);
                let sel = Some((s, e));
                anchor.set((s, e));
                *adjustment.borrow_mut() = Adjustment::Word;
                set_sel(sel);
                *dragging.borrow_mut() = true;
                if e > s {
                    repose_core::clipboard::set_primary_selection(&text[s..e]);
                }
                let _ = is_multi;
                return;
            }

            // Single tap / start drag
            if shift {
                let a = anchor.get().0;
                *adjustment.borrow_mut() = Adjustment::Character;
                let sel = Some((a.min(byte), a.max(byte)));
                set_sel(sel);
            } else {
                anchor.set((byte, byte));
                *adjustment.borrow_mut() = Adjustment::Character;
                set_sel(Some((byte, byte)));
            }
            *dragging.borrow_mut() = true;
            let _ = is_multi;
        }
    };

    let on_move = {
        let text = text_for_handlers.clone();
        let anchor = anchor.clone();
        let dragging = dragging.clone();
        let adjustment = adjustment.clone();
        let set_sel = set_sel.clone();
        let hit_test = hit_test.clone();
        let touch = touch.clone();
        let selection = selection.clone();
        move |ev: PointerEvent| {
            if !*dragging.borrow() || touch.get().is_some_and(|(id, _)| id != ev.id) {
                return;
            }
            let byte = hit_test(ev.position.x, ev.position.y);
            let (a, b) = anchor.get();
            // Keep the word (or paragraph) selected while dragging from a
            // multi-tap, like Compose's adjustment.
            let (start, end) = match *adjustment.borrow() {
                Adjustment::Word => word(byte),
                Adjustment::Paragraph => crate::textfield::paragraph_range(&text, byte),
                Adjustment::Character => (byte, byte),
            };
            let (s, e) = (start.min(a), end.max(b));
            if touch.get().is_some() || s != e {
                ev.consume();
            }
            if selection.range() == Some(TextRange::new(s, e)) {
                return;
            }
            set_sel(Some((s, e)));
            if touch.get().is_some() {
                repose_core::haptics::perform(
                    repose_core::haptics::HapticFeedbackType::TextHandleMove,
                );
            } else if e > s {
                repose_core::clipboard::set_primary_selection(&text[s..e]);
            }
        }
    };

    let on_up = {
        let text = text_for_handlers.clone();
        let selection = selection.clone();
        let dragging = dragging.clone();
        let set_sel = set_sel.clone();
        let touch = touch.clone();
        move |ev: PointerEvent| {
            if touch.get().is_some_and(|(id, _)| id != ev.id) {
                return;
            }
            let selected = dragging.replace(false);
            if touch.take().is_some() {
                if selected {
                    selection.set_toolbar(Some(text.len()));
                } else {
                    set_sel(None);
                }
                return;
            }
            let sel = selection.range().map(|r| (r.start, r.end));
            if let Some((a, b)) = sel {
                let s = a.min(b);
                let e = a.max(b);
                if e > s {
                    repose_core::clipboard::set_primary_selection(&text[s..e]);
                }
            }
            set_sel(sel);
        }
    };

    let on_cancel = {
        let dragging = dragging.clone();
        let tap_count = tap_count.clone();
        let last_tap_time = last_tap_time.clone();
        let last_tap_pos = last_tap_pos.clone();
        let touch = touch.clone();
        move |ev: PointerEvent| {
            if touch.get().is_some_and(|(id, _)| id != ev.id) {
                return;
            }
            touch.set(None);
            *dragging.borrow_mut() = false;
            *tap_count.borrow_mut() = 0;
            *last_tap_time.borrow_mut() = None;
            *last_tap_pos.borrow_mut() = None;
        }
    };

    let previous_focus = v.modifier.on_focus_changed.clone();
    let cleared = set_sel.clone();
    v.modifier = v
        .modifier
        .focus_requester(focus)
        .on_focus_changed(move |focused| {
            if !focused {
                cleared(None);
            }
            if let Some(previous) = &previous_focus {
                previous(focused);
            }
        })
        .on_long_click(on_long_click)
        .on_pointer_down(on_down)
        .on_pointer_move(on_move)
        .on_pointer_up(on_up)
        .on_pointer_cancel(on_cancel)
        .text_selection(selection.clone())
        .cursor(CursorIcon::Text)
        .on_action({
            let selection = selection.clone();
            let text = text_for_handlers.clone();
            move |action| match action {
                repose_core::shortcuts::Action::Copy => {
                    if let Some(range) = selection.range() {
                        let s = range.min();
                        let e = range.max();
                        if e > s {
                            repose_core::clipboard::copy_to_clipboard(&text[s..e]);
                            if selection.toolbar_anchor().is_some() {
                                set_sel(None);
                            }
                            return true;
                        }
                    }
                    false
                }
                repose_core::shortcuts::Action::SelectAll => {
                    let len = text.len();
                    set_sel(Some((0, len)));
                    anchor.set((0, 0));
                    if len > 0 {
                        repose_core::clipboard::set_primary_selection(&text);
                    }
                    true
                }
                _ => false,
            }
        });

    v
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::rc::Rc;

    use repose_core::{
        Modifiers, PointerButton, PointerEvent, PointerEventKind, PointerId, PointerKind, Sp, Vec2,
    };

    use super::*;
    use crate::Interactions;
    use crate::layout::LayoutEngine;

    #[test]
    fn a_double_tap_drag_stays_on_the_word() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let sink = seen.clone();
        let view = SelectableText("hello world", Sp(16.0), move |selection| {
            sink.borrow_mut().push(selection);
        });
        let mut engine = LayoutEngine::new();
        let (_, hits, _) = engine.layout_frame(
            &view,
            (300, 200),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        let hit = hits
            .iter()
            .find(|hit| hit.on_pointer_down.is_some())
            .expect("the text is interactive");
        let down = hit.on_pointer_down.clone().unwrap();
        let moved = hit.on_pointer_move.clone().unwrap();
        let event = |kind: PointerEventKind, x: f32| {
            PointerEvent::new(
                PointerId(0),
                PointerKind::Mouse,
                kind,
                Vec2 { x, y: 2.0 },
                1.0,
                Modifiers::default(),
            )
        };
        let press = event(PointerEventKind::Down(PointerButton::Primary), 1.0);
        down(press.clone());
        down(press);
        moved(event(PointerEventKind::Move, 10.0));
        let last = seen.borrow().last().cloned().expect("a selection");
        let (start, end) = last.expect("a range");
        assert_eq!(
            &"hello world"[start..end],
            "hello",
            "the drag keeps the word, got {start}..{end}"
        );
    }

    #[test]
    fn a_triple_tap_selects_the_paragraph() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let sink = seen.clone();
        let view = SelectableText("aaa\nbbb\nccc", Sp(16.0), move |selection| {
            sink.borrow_mut().push(selection);
        });
        let mut engine = LayoutEngine::new();
        let (_, hits, _) = engine.layout_frame(
            &view,
            (300, 200),
            &HashMap::new(),
            &Interactions::default(),
            None,
        );
        let hit = hits
            .iter()
            .find(|hit| hit.on_pointer_down.is_some())
            .expect("the text is interactive");
        let down = hit.on_pointer_down.clone().unwrap();
        let press = PointerEvent::new(
            PointerId(0),
            PointerKind::Mouse,
            PointerEventKind::Down(PointerButton::Primary),
            Vec2 { x: 2.0, y: 30.0 },
            1.0,
            Modifiers::default(),
        );
        down(press.clone());
        down(press.clone());
        down(press);
        let last = seen.borrow().last().cloned().expect("a selection");
        let (start, end) = last.expect("a range");
        assert_eq!(
            &"aaa\nbbb\nccc"[start..end],
            "bbb",
            "triple tap selects the paragraph, got {start}..{end}"
        );
    }
}
