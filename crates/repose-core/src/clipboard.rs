use std::cell::{Cell, RefCell};
use std::sync::Arc;

thread_local! {
    static CLIPBOARD: RefCell<Option<Box<dyn Fn(&str)>>> = RefCell::new(None);
    static CLIPBOARD_OBSERVER: RefCell<Option<Box<dyn Fn(&str)>>> = RefCell::new(None);
    static PRIMARY: RefCell<Option<Box<dyn Fn(&str)>>> = RefCell::new(None);
    static CLIPBOARD_READ: RefCell<Option<Box<dyn Fn() -> Option<String>>>> = RefCell::new(None);
    static CLIPBOARD_RICH_READ: RefCell<
        Option<std::rc::Rc<dyn Fn(Box<dyn FnOnce(Option<RichClipboard>) + 'static>)>>,
    > = RefCell::new(None);
    static CLIPBOARD_RICH_WRITE: RefCell<Option<Box<dyn Fn(RichClipboard)>>> = RefCell::new(None);
    static CLIPBOARD_RICH_PASTE: RefCell<Option<Box<dyn Fn(&RichClipboard)>>> = RefCell::new(None);
    static CAPTURE_DEPTH: Cell<usize> = const { Cell::new(0) };
    static PENDING_TEXT: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Register a global clipboard write function (Ctrl+C / system clipboard).
pub fn set_clipboard_fn(f: Box<dyn Fn(&str)>) {
    CLIPBOARD.with(|slot| *slot.borrow_mut() = Some(f));
}

pub fn set_clipboard_observer(f: Box<dyn Fn(&str)>) {
    CLIPBOARD_OBSERVER.with(|slot| *slot.borrow_mut() = Some(f));
}

/// Remove the clipboard observer.
pub fn clear_clipboard_observer() {
    CLIPBOARD_OBSERVER.with(|slot| *slot.borrow_mut() = None);
}

/// Copy text to the system clipboard via the registered setter.
pub fn copy_to_clipboard(text: &str) {
    if CAPTURE_DEPTH
        .try_with(|slot| slot.get() > 0)
        .unwrap_or(false)
    {
        let _ = PENDING_TEXT.try_with(|slot| {
            *slot.borrow_mut() = Some(text.to_string());
        });
    }
    let _ = CLIPBOARD.try_with(|slot| {
        if let Some(f) = slot.borrow().as_ref() {
            f(text);
        }
    });
    let _ = CLIPBOARD_OBSERVER.try_with(|slot| {
        if let Some(f) = slot.borrow().as_ref() {
            f(text);
        }
    });
}

pub fn with_captured_clipboard<T>(f: impl FnOnce() -> T) -> (T, Option<String>) {
    struct CaptureReset(usize);

    impl Drop for CaptureReset {
        fn drop(&mut self) {
            CAPTURE_DEPTH.set(self.0);
        }
    }

    let previous = CAPTURE_DEPTH.get();
    if previous == 0 {
        let _ = PENDING_TEXT.try_with(|slot| slot.borrow_mut().take());
    }
    CAPTURE_DEPTH.set(previous + 1);
    let _reset = CaptureReset(previous);
    let output = f();
    CAPTURE_DEPTH.set(previous);
    if previous > 0 {
        return (output, None);
    }
    let text = PENDING_TEXT
        .try_with(|slot| slot.borrow_mut().take())
        .ok()
        .flatten();
    (output, text)
}

/// Register a global clipboard read function (Ctrl+V / system clipboard paste).
pub fn set_clipboard_read_fn(f: Box<dyn Fn() -> Option<String>>) {
    CLIPBOARD_READ.with(|slot| *slot.borrow_mut() = Some(f));
}

/// Read text from the system clipboard via the registered getter.
pub fn paste_text() -> Option<String> {
    CLIPBOARD_READ.with(|slot| slot.borrow().as_ref().and_then(|f| f()))
}

/// Clipboard contents beyond plain text: HTML and PNG payloads alongside
/// the text representation. Any field may be `None` when the clipboard
/// carries no representation of that kind.
#[derive(Clone, Debug, Default)]
pub struct RichClipboard {
    pub text: Option<String>,
    pub html: Option<String>,
    pub png: Option<Arc<[u8]>>,
}

impl RichClipboard {
    pub fn is_empty(&self) -> bool {
        self.text.is_none() && self.html.is_none() && self.png.is_none()
    }
}

/// Register an async rich-clipboard reader (web: `navigator.clipboard.read()`).
/// The reader must invoke the callback exactly once, possibly later.
pub fn set_clipboard_rich_read_fn(
    f: Box<dyn Fn(Box<dyn FnOnce(Option<RichClipboard>) + 'static>)>,
) {
    CLIPBOARD_RICH_READ.with(|slot| *slot.borrow_mut() = Some(std::rc::Rc::from(f)));
}

/// Read rich clipboard contents asynchronously via the registered reader.
/// Calls `on_done(None)` immediately when no reader is registered.
pub fn read_clipboard_rich(on_done: impl FnOnce(Option<RichClipboard>) + 'static) {
    let reader = CLIPBOARD_RICH_READ.with(|slot| slot.borrow().clone());
    match reader {
        Some(f) => f(Box::new(on_done)),
        None => on_done(None),
    }
}

/// Register a rich-clipboard writer.
pub fn set_clipboard_rich_write_fn(f: Box<dyn Fn(RichClipboard)>) {
    CLIPBOARD_RICH_WRITE.with(|slot| *slot.borrow_mut() = Some(f));
}

/// Write rich clipboard contents via the registered writer. Without one,
/// only the text representation is written through the plain-text setter.
pub fn write_clipboard_rich(data: RichClipboard) {
    let handled = CLIPBOARD_RICH_WRITE.with(|slot| {
        slot.borrow()
            .as_ref()
            .inspect(|f| f(data.clone()))
            .is_some()
    });
    if !handled && let Some(text) = &data.text {
        copy_to_clipboard(text);
    }
}

/// Register a handler for rich pastes that target no editable text field
/// (e.g. pasting an image onto a canvas). Invoked by the platform.
pub fn set_clipboard_rich_paste_handler(f: Box<dyn Fn(&RichClipboard)>) {
    CLIPBOARD_RICH_PASTE.with(|slot| *slot.borrow_mut() = Some(f));
}

/// Whether a rich paste handler is registered.
pub fn has_rich_paste_handler() -> bool {
    CLIPBOARD_RICH_PASTE.with(|slot| slot.borrow().is_some())
}

/// Deliver a rich clipboard payload to the registered paste handler.
/// Returns `true` when a handler consumed it.
pub fn dispatch_rich_paste(data: &RichClipboard) -> bool {
    CLIPBOARD_RICH_PASTE.with(|slot| match slot.borrow().as_ref() {
        Some(f) => {
            f(data);
            true
        }
        None => false,
    })
}

/// Register a global primary selection write function (X11 middle-click buffer).
pub fn set_primary_fn(f: Box<dyn Fn(&str)>) {
    PRIMARY.with(|slot| *slot.borrow_mut() = Some(f));
}

/// Write text to the primary selection (middle-click paste on Linux/X11).
pub fn set_primary_selection(text: &str) {
    let _ = PRIMARY.try_with(|slot| {
        if let Some(f) = slot.borrow().as_ref() {
            f(text);
        }
    });
}
