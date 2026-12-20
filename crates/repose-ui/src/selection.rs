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

use std::cell::RefCell;
use std::rc::Rc;

use repose_core::prelude::*;
use repose_core::{CursorIcon, FontStyle, PointerEvent, TextRange, TextSelection, View};
use web_time::{Duration, Instant};

use crate::textfield::{TextFieldMetrics, index_for_xy_bytes_with_metrics, word_range};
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
        let (text, metrics) = match &self.kind {
            ViewKind::Text {
                inline_content: None,
                text,
                font_size,
                font_family,
                font_weight,
                font_style,
                letter_spacing,
                line_height,
                font_variation_settings,
                ..
            } => {
                let font_px = font_size.to_px().0;
                let metrics = TextFieldMetrics {
                    font_px,
                    font_family: *font_family,
                    font_weight: font_weight.0,
                    font_style: if matches!(font_style, FontStyle::Italic) {
                        1
                    } else {
                        0
                    },
                    letter_spacing_px: letter_spacing.to_px().0,
                    font_variation_settings: font_variation_settings
                        .as_ref()
                        .map(|settings| settings.to_string()),
                    line_height_px: if line_height.0 > 0.0 {
                        line_height.to_px().0
                    } else {
                        font_px
                    },
                };
                (text.clone(), metrics)
            }
            _ => return self,
        };
        make_selectable(self, text, metrics, on_selection_change)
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
    let text: String = text.into();
    let v = Text(text.clone()).size(font_size_sp);
    let font_px = font_size_sp.to_px().0;
    let metrics = TextFieldMetrics {
        font_px,
        line_height_px: font_px,
        ..TextFieldMetrics::default()
    };
    make_selectable(v, text, metrics, on_selection_change)
}

fn make_selectable(
    mut v: View,
    text: String,
    metrics: TextFieldMetrics,
    on_selection_change: impl Fn(Option<(usize, usize)>) + 'static,
) -> View {
    let text_for_handlers = text.clone();

    let selection = TextSelection::clone(&remember(TextSelection::default));
    let anchor: Rc<RefCell<usize>> = remember(|| RefCell::new(0));
    let dragging: Rc<RefCell<bool>> = remember(|| RefCell::new(false));
    // What a continuing drag extends by, decided by the last tap count
    // (Compose `SelectionAdjustment`).
    let adjustment: Rc<RefCell<Adjustment>> = remember(|| RefCell::new(Adjustment::Character));

    // Tap counting for double/triple
    let last_tap_time: Rc<RefCell<Option<Instant>>> = remember(|| RefCell::new(None));
    let last_tap_pos: Rc<RefCell<Option<(f32, f32)>>> = remember(|| RefCell::new(None));
    let tap_count: Rc<RefCell<u8>> = remember(|| RefCell::new(0));

    let callback = Rc::new(on_selection_change);
    let metrics = Rc::new(metrics);

    let set_sel = {
        let selection = selection.clone();
        let callback = callback.clone();
        move |s: Option<(usize, usize)>| {
            selection.set_range(s.map(|(a, b)| TextRange { start: a, end: b }));
            callback(s);
        }
    };

    // Map a pointer position to a byte offset using the geometry the engine
    // published for this node, so wrapping and line height match what is painted.
    let hit_test = {
        let text = text_for_handlers.clone();
        let selection = selection.clone();
        let metrics = metrics.clone();
        move |x: f32, y: f32| -> usize {
            let geo = selection.geometry();
            if geo.wrap_width_px <= 0.0 {
                return 0;
            }
            let layout_metrics = TextFieldMetrics {
                line_height_px: if geo.line_height_px > 0.0 {
                    geo.line_height_px
                } else {
                    metrics.line_height_px
                },
                ..(*metrics).clone()
            };
            index_for_xy_bytes_with_metrics(
                &text,
                geo.wrap_width_px,
                (x - geo.origin.0).max(0.0),
                (y - geo.origin.1).max(0.0),
                &layout_metrics,
            )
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
        move |ev: PointerEvent| {
            let byte = hit_test(ev.position.x, ev.position.y);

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
                *anchor.borrow_mut() = s;
                *adjustment.borrow_mut() = Adjustment::Paragraph;
                set_sel(sel);
                *dragging.borrow_mut() = true;
                if !text.is_empty() {
                    repose_core::clipboard::set_primary_selection(&text);
                }
                let _ = is_multi;
                return;
            }

            if count == 2 {
                // Double-tap: select word
                let (s, e) = word_range(&text, byte);
                let sel = Some((s, e));
                *anchor.borrow_mut() = s;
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
                let a = *anchor.borrow();
                let sel = Some((a.min(byte), a.max(byte)));
                set_sel(sel);
            } else {
                *anchor.borrow_mut() = byte;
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
        move |ev: PointerEvent| {
            if !*dragging.borrow() {
                return;
            }
            let byte = hit_test(ev.position.x, ev.position.y);
            let a = *anchor.borrow();
            // Keep the word (or paragraph) selected while dragging from a
            // multi-tap, like Compose's adjustment.
            let sel = Some(match *adjustment.borrow() {
                Adjustment::Word => {
                    let (ws, we) = word_range(&text, byte);
                    if byte >= a {
                        (a, we.max(a))
                    } else {
                        (ws.min(a), a)
                    }
                }
                Adjustment::Paragraph => {
                    let (ps, pe) = crate::textfield::paragraph_range(&text, byte);
                    if byte >= a {
                        (a, pe.max(a))
                    } else {
                        (ps.min(a), a)
                    }
                }
                Adjustment::Character => (a.min(byte), a.max(byte)),
            });
            set_sel(sel);
            if let Some((s, e)) = sel
                && e > s
            {
                repose_core::clipboard::set_primary_selection(&text[s..e]);
            }
        }
    };

    let on_up = {
        let text = text_for_handlers.clone();
        let selection = selection.clone();
        let dragging = dragging.clone();
        let set_sel = set_sel.clone();
        move |_ev: PointerEvent| {
            *dragging.borrow_mut() = false;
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
        move |_ev: PointerEvent| {
            *dragging.borrow_mut() = false;
            *tap_count.borrow_mut() = 0;
            *last_tap_time.borrow_mut() = None;
            *last_tap_pos.borrow_mut() = None;
        }
    };

    v.modifier = v
        .modifier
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
                            return true;
                        }
                    }
                    false
                }
                repose_core::shortcuts::Action::SelectAll => {
                    let len = text.len();
                    selection.set_range(Some(TextRange { start: 0, end: len }));
                    *anchor.borrow_mut() = 0;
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
