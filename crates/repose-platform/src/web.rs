//! Web runner (wasm32) using winit + repose-render-wgpu (async init).
//!
//! winit's web backend does not provide an editor or an IME input connection;
//! its `set_ime_allowed` and `set_ime_cursor_area` methods are no-ops, and it
//! never emits `WindowEvent::Ime`. Soft-keyboard editing therefore runs through
//! [`crate::web_text_agent`], a hidden `<textarea>` that owns DOM focus while an
//! editable text field is focused and forwards its composition, input and key
//! events to the runtime. Canvas attributes alone do not provide that bridge
//! and are not treated as text-editor support here.
use crate::common as rc;
use crate::web_gamepad::WebGamepads;
use crate::web_text_agent::{AgentEvent, TextAgent};

use crate::render::RenderContext;
use crate::runner_common::{BackendLifecycle, BackendRetry, BackendState};
use crate::*;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::DragEvent;

use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};

use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::platform::web::{EventLoopExtWebSys, WindowAttributesExtWebSys, WindowExtWebSys};
use winit::window::Window;

use repose_app::ReposeRuntime;

struct FontWakeListener;

impl repose_text::unresolved::UnresolvedListener for FontWakeListener {
    fn on_new_font_installed(&self) {
        repose_core::request_frame();
        crate::wake_event_loop();
    }
}

thread_local! {
    static WAKE_LOCK_SENTINEL: RefCell<Option<JsValue>> = const { RefCell::new(None) };
    static WAKE_LOCK_WANTED: Cell<bool> = const { Cell::new(false) };
    /// A wake-lock request is in flight; a second one would leak the first.
    static WAKE_LOCK_REQUESTED: Cell<bool> = const { Cell::new(false) };
    static PREFETCH_QUEUE: RefCell<std::collections::VecDeque<Box<dyn FnOnce()>>> =
        const { RefCell::new(std::collections::VecDeque::new()) };
    static PREFETCH_SCHEDULED: Cell<bool> = const { Cell::new(false) };
}

/// Keep the screen on while `on` is true (web wake lock, secure contexts only).
pub fn set_keep_screen_on(on: bool) {
    WAKE_LOCK_WANTED.with(|w| w.set(on));
    if on {
        request_wake_lock();
    } else {
        release_wake_lock();
    }
}

fn request_wake_lock() {
    if WAKE_LOCK_SENTINEL.with(|sentinel| sentinel.borrow().is_some()) {
        return;
    }
    if WAKE_LOCK_REQUESTED.with(|requested| requested.replace(true)) {
        return;
    }
    if !request_wake_lock_once() {
        WAKE_LOCK_REQUESTED.with(|requested| requested.set(false));
    }
}

/// Start one wake-lock request; false when none was started.
fn request_wake_lock_once() -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    if !window.is_secure_context() {
        return false;
    }
    let Ok(wake_lock) = js_sys::Reflect::get(&window.navigator(), &JsValue::from_str("wakeLock"))
    else {
        return false;
    };
    if wake_lock.is_undefined() || wake_lock.is_null() {
        return false;
    }
    let Ok(request) = js_sys::Reflect::get(&wake_lock, &JsValue::from_str("request")) else {
        return false;
    };
    let Ok(promise) = request
        .dyn_into::<js_sys::Function>()
        .map(|f| f.call1(&wake_lock, &JsValue::from_str("screen")))
    else {
        return false;
    };
    let Ok(promise) = promise else {
        return false;
    };
    let Ok(promise) = promise.dyn_into::<js_sys::Promise<JsValue, JsValue>>() else {
        return false;
    };
    spawn_local(async move {
        if let Ok(sentinel) = JsFuture::from(promise).await {
            WAKE_LOCK_REQUESTED.with(|requested| requested.set(false));
            let visible = web_sys::window()
                .and_then(|window| window.document())
                .is_some_and(|document| !document.hidden());
            if WAKE_LOCK_WANTED.with(|w| w.get()) && visible {
                WAKE_LOCK_SENTINEL.with(|s| *s.borrow_mut() = Some(sentinel));
            } else if let Ok(release) =
                js_sys::Reflect::get(&sentinel, &JsValue::from_str("release"))
                && let Ok(f) = release.dyn_into::<js_sys::Function>()
            {
                let _ = f.call0(&sentinel);
            }
        } else {
            WAKE_LOCK_REQUESTED.with(|requested| requested.set(false));
        }
    });
    true
}

fn release_wake_lock() {
    let sentinel = WAKE_LOCK_SENTINEL.with(|s| s.borrow_mut().take());
    if let Some(sentinel) = sentinel
        && let Ok(release) = js_sys::Reflect::get(&sentinel, &JsValue::from_str("release"))
        && let Ok(f) = release.dyn_into::<js_sys::Function>()
    {
        let _ = f.call0(&sentinel);
    }
}

fn install_wake_lock_observer() {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let cb = Closure::wrap(Box::new(move |_e: web_sys::Event| {
        let visible = web_sys::window()
            .and_then(|w| w.document())
            .is_some_and(|d| !d.hidden());
        if visible {
            if WAKE_LOCK_WANTED.with(|w| w.get()) {
                request_wake_lock();
            }
            // Wake the event loop so timers/animations paused while hidden resume.
            repose_core::request_frame();
            crate::wake_event_loop();
        } else {
            WAKE_LOCK_SENTINEL.with(|s| *s.borrow_mut() = None);
        }
    }) as Box<dyn FnMut(_)>);
    let _ = doc.add_event_listener_with_callback("visibilitychange", cb.as_ref().unchecked_ref());
    std::mem::forget(cb);
}

/// Schedule `task` to run when the browser is idle.
pub fn schedule_prefetch(task: impl FnOnce() + 'static) {
    PREFETCH_QUEUE.with(|q| q.borrow_mut().push_back(Box::new(task)));
    schedule_prefetch_drain();
}

fn schedule_prefetch_drain() {
    if PREFETCH_SCHEDULED.with(|s| s.replace(true)) {
        return;
    }
    let Some(window) = web_sys::window() else {
        PREFETCH_SCHEDULED.with(|s| s.set(false));
        process_prefetch_queue(None);
        return;
    };
    let cb = Closure::wrap(Box::new(move |deadline: web_sys::IdleDeadline| {
        PREFETCH_SCHEDULED.with(|s| s.set(false));
        process_prefetch_queue(Some(deadline));
    }) as Box<dyn FnMut(_)>);
    if window
        .request_idle_callback(cb.as_ref().unchecked_ref())
        .is_err()
    {
        let fallback = Closure::wrap(Box::new(move |_e: web_sys::Event| {
            PREFETCH_SCHEDULED.with(|s| s.set(false));
            process_prefetch_queue(None);
        }) as Box<dyn FnMut(_)>);
        let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
            fallback.as_ref().unchecked_ref(),
            16,
        );
        std::mem::forget(fallback);
    }
    std::mem::forget(cb);
}

fn process_prefetch_queue(deadline: Option<web_sys::IdleDeadline>) {
    loop {
        let task = PREFETCH_QUEUE.with(|q| q.borrow_mut().pop_front());
        let Some(task) = task else {
            break;
        };
        task();
        if let Some(deadline) = &deadline
            && deadline.time_remaining() < 5.0
        {
            break;
        }
    }
    if PREFETCH_QUEUE.with(|q| !q.borrow().is_empty()) {
        schedule_prefetch_drain();
    }
}

thread_local! {
    static SYSTEM_DARK: Cell<bool> = const { Cell::new(false) };
    static SYSTEM_REDUCED_MOTION: Cell<bool> = const { Cell::new(false) };
    static SYSTEM_THEME_HANDLER: RefCell<Option<Box<dyn Fn(bool, bool)>>> =
        const { RefCell::new(None) };
}

/// Whether the browser currently prefers a dark color scheme.
pub fn system_dark_mode() -> bool {
    SYSTEM_DARK.with(|v| v.get())
}

/// Whether the user prefers reduced motion (`prefers-reduced-motion`).
pub fn system_reduced_motion() -> bool {
    SYSTEM_REDUCED_MOTION.with(|v| v.get())
}

/// Register a handler called with `(dark, reduced_motion)` whenever the
/// system theme changes. The current values are available synchronously
/// via [`system_dark_mode`] / [`system_reduced_motion`].
pub fn set_system_theme_handler(handler: Box<dyn Fn(bool, bool) + 'static>) {
    SYSTEM_THEME_HANDLER.with(|slot| *slot.borrow_mut() = Some(handler));
}

fn notify_system_theme_change() {
    let dark = system_dark_mode();
    let reduced = system_reduced_motion();
    SYSTEM_THEME_HANDLER.with(|slot| {
        if let Some(handler) = slot.borrow().as_ref() {
            handler(dark, reduced);
        }
    });
    repose_core::request_frame();
    crate::wake_event_loop();
}

fn install_system_theme_observer() {
    let Some(window) = web_sys::window() else {
        return;
    };
    if let Ok(Some(motion_mql)) = window.match_media("(prefers-reduced-motion: reduce)") {
        SYSTEM_REDUCED_MOTION.with(|v| v.set(motion_mql.matches()));
        let motion_mql_cb = motion_mql.clone();
        let motion_cb = Closure::wrap(Box::new(move |_e: web_sys::Event| {
            SYSTEM_REDUCED_MOTION.with(|v| v.set(motion_mql_cb.matches()));
            notify_system_theme_change();
        }) as Box<dyn FnMut(_)>);
        let _ = motion_mql.add_listener_with_opt_callback(Some(motion_cb.as_ref().unchecked_ref()));
        std::mem::forget(motion_cb);
    }
    let Ok(Some(dark_mql)) = window.match_media("(prefers-color-scheme: dark)") else {
        return;
    };
    SYSTEM_DARK.with(|v| v.set(dark_mql.matches()));
    let dark_mql_cb = dark_mql.clone();
    let dark_cb = Closure::wrap(Box::new(move |_e: web_sys::Event| {
        SYSTEM_DARK.with(|v| v.set(dark_mql_cb.matches()));
        notify_system_theme_change();
    }) as Box<dyn FnMut(_)>);
    let _ = dark_mql.add_listener_with_opt_callback(Some(dark_cb.as_ref().unchecked_ref()));
    std::mem::forget(dark_cb);
}

async fn read_rich_clipboard_js() -> Option<repose_core::clipboard::RichClipboard> {
    let window = web_sys::window()?;
    if !window.is_secure_context() {
        return None;
    }
    let clipboard = window.navigator().clipboard();
    let items_val = JsFuture::from(clipboard.read()).await.ok()?;
    let items = js_sys::Array::from(&items_val);
    let mut rich = repose_core::clipboard::RichClipboard::default();
    for i in 0..items.length() {
        let Ok(item) = items.get(i).dyn_into::<web_sys::ClipboardItem>() else {
            continue;
        };
        let types = item.types();
        for j in 0..types.length() {
            let Some(mime) = types.get(j).as_string() else {
                continue;
            };
            let Ok(blob_val) = JsFuture::from(item.get_type(&mime)).await else {
                continue;
            };
            let Ok(blob) = blob_val.dyn_into::<web_sys::Blob>() else {
                continue;
            };
            match mime.as_str() {
                "text/plain" if rich.text.is_none() => {
                    if let Ok(v) = JsFuture::from(blob.text()).await {
                        rich.text = v.as_string();
                    }
                }
                "text/html" if rich.html.is_none() => {
                    if let Ok(v) = JsFuture::from(blob.text()).await {
                        rich.html = v.as_string();
                    }
                }
                "image/png" if rich.png.is_none() => {
                    if let Ok(buf) = JsFuture::from(blob.array_buffer()).await {
                        rich.png = Some(Arc::from(js_sys::Uint8Array::new(&buf).to_vec()));
                    }
                }
                _ => {}
            }
        }
    }
    (!rich.is_empty()).then_some(rich)
}

fn clipboard_blob(mime_type: &str, data: &[u8]) -> Option<web_sys::Blob> {
    let bag = web_sys::BlobPropertyBag::new();
    bag.set_type(mime_type);
    let uint8 = js_sys::Uint8Array::from(data);
    web_sys::Blob::new_with_u8_array_sequence_and_options(&js_sys::Array::of1(&uint8), &bag).ok()
}

async fn write_rich_clipboard_js(data: repose_core::clipboard::RichClipboard) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let clipboard = window.navigator().clipboard();
    let fallback_text = data.text.clone();
    let mut wrote = false;
    // ClipboardItem is undefined in Firefox < 127; writeText is the fallback.
    if window.is_secure_context()
        && let Ok(ctor) = js_sys::Reflect::get(&window, &JsValue::from_str("ClipboardItem"))
        && !ctor.is_undefined()
        && !ctor.is_null()
    {
        let record = js_sys::Object::new();
        let mut any = false;
        if let Some(text) = &data.text
            && let Some(blob) = clipboard_blob("text/plain", text.as_bytes())
        {
            let _ = js_sys::Reflect::set(&record, &JsValue::from_str("text/plain"), &blob);
            any = true;
        }
        if let Some(html) = &data.html
            && let Some(blob) = clipboard_blob("text/html", html.as_bytes())
        {
            let _ = js_sys::Reflect::set(&record, &JsValue::from_str("text/html"), &blob);
            any = true;
        }
        if let Some(png) = &data.png
            && let Some(blob) = clipboard_blob("image/png", png)
        {
            let _ = js_sys::Reflect::set(&record, &JsValue::from_str("image/png"), &blob);
            any = true;
        }
        if any
            && let Ok(item) = js_sys::Reflect::construct(
                ctor.unchecked_ref::<js_sys::Function>(),
                &js_sys::Array::of1(&record),
            )
        {
            wrote = JsFuture::from(clipboard.write(&js_sys::Array::of1(&item)))
                .await
                .is_ok();
        }
    }
    if !wrote && let Some(text) = fallback_text {
        let _ = JsFuture::from(clipboard.write_text(&text)).await;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ClipboardPasteTarget {
    focus_id: u64,
    tf_state_key: u64,
    focus_generation: u64,
    window_focused: bool,
}

struct ClipboardAction {
    text: String,
    target: ClipboardPasteTarget,
}

enum ClipboardPasteState {
    Pending,
    Ready(ClipboardAction),
    Failed,
}

struct ClipboardPasteRequest {
    id: u64,
    target: ClipboardPasteTarget,
    state: ClipboardPasteState,
}

enum ExternalDropAction {
    DroppedFiles {
        files: Vec<repose_core::dnd::DroppedFile>,
        pos_px: (f32, f32),
    },
    DroppedText {
        text: String,
        pos_px: (f32, f32),
    },
}

#[wasm_bindgen]
pub struct WebOptions {
    canvas_id: Option<String>,
    fullscreen: bool,

    /// If true, request redraw continuously (needed for animations).
    continuous_redraw: bool,

    /// If true, winit-web calls `preventDefault()` on the browser events it
    /// processes (mousedown/move/up, wheel, keydown, ...), suppressing text
    /// selection, touch scrolling, and similar default browser actions on the
    /// canvas. Defaults to false.
    prevent_default: bool,

    /// Common options shared with other platforms.
    common: ReposeOptions,
}

#[wasm_bindgen]
impl WebOptions {
    #[wasm_bindgen(constructor)]
    pub fn new(canvas_id: Option<String>) -> Self {
        Self {
            canvas_id,
            fullscreen: true,
            continuous_redraw: false,
            prevent_default: false,
            common: ReposeOptions::default(),
        }
    }

    #[wasm_bindgen(getter)]
    pub fn canvas_id(&self) -> Option<String> {
        self.canvas_id.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn fullscreen(&self) -> bool {
        self.fullscreen
    }

    #[wasm_bindgen(setter)]
    pub fn set_fullscreen(&mut self, v: bool) {
        self.fullscreen = v;
    }

    #[wasm_bindgen(getter)]
    pub fn continuous_redraw(&self) -> bool {
        self.continuous_redraw
    }

    #[wasm_bindgen(setter)]
    pub fn set_continuous_redraw(&mut self, v: bool) {
        self.continuous_redraw = v;
    }

    #[wasm_bindgen(getter)]
    pub fn prevent_default(&self) -> bool {
        self.prevent_default
    }

    #[wasm_bindgen(setter)]
    pub fn set_prevent_default(&mut self, v: bool) {
        self.prevent_default = v;
    }

    #[wasm_bindgen(getter)]
    pub fn msaa_samples(&self) -> u32 {
        self.common.msaa_samples
    }

    #[wasm_bindgen(setter)]
    pub fn set_msaa_samples(&mut self, v: u32) {
        self.common.msaa_samples = v;
    }
}

#[wasm_bindgen]
pub fn run_app(options: WebOptions) -> Result<(), JsValue> {
    run_web_app(
        |_sched, _rc| repose_core::View::new(0, repose_core::ViewKind::Box),
        options,
    )
}

pub fn run_web_app(
    root: impl FnMut(&mut Scheduler, &RenderContext) -> View + 'static,
    options: WebOptions,
) -> Result<(), JsValue> {
    std::panic::set_hook(Box::new(console_error_panic_hook::hook));
    let _ = console_log::init_with_level(log::Level::Info);
    crate::haptics::install();
    repose_text::ensure_web_fallback_initialized();
    install_system_theme_observer();
    install_wake_lock_observer();
    {
        static FONT_WAKE_LISTENER: std::sync::OnceLock<
            Arc<dyn repose_text::unresolved::UnresolvedListener>,
        > = std::sync::OnceLock::new();
        let listener = FONT_WAKE_LISTENER.get_or_init(|| {
            Arc::new(FontWakeListener) as Arc<dyn repose_text::unresolved::UnresolvedListener>
        });
        repose_text::unresolved::web_unresolved_registry().add_listener(listener.clone());
    }
    #[cfg(feature = "local-fonts")]
    wasm_bindgen_futures::spawn_local(async {
        repose_text::init_fonts_wasm().await;
        if !repose_text::web_fonts_loaded() {
            install_local_font_retry();
        }
    });

    repose_core::animation::set_clock(Box::new(repose_core::animation::SystemClock));

    let event_loop = EventLoop::new().map_err(|e| JsValue::from_str(&format!("{e:?}")))?;
    crate::set_event_loop_proxy(event_loop.create_proxy());
    let mut app = App::new(Box::new(root), options);

    if let Some(w) = web_sys::window() {
        if let Ok(hash) = w.location().hash() {
            let hash = hash.trim_start_matches('#');
            if !hash.is_empty() {
                app.rt.push_deeplink(hash.as_bytes().to_vec());
            }
        }
    }

    // Listen for hash changes
    if let Some(w) = web_sys::window() {
        let location = w.location();
        let pending = app.pending_deeplinks.clone();
        let window = app.deeplink_window.clone();
        let cb = Closure::wrap(Box::new(move || {
            if let Ok(hash) = location.hash() {
                let hash = hash.trim_start_matches('#');
                if !hash.is_empty() {
                    pending.borrow_mut().push(hash.as_bytes().to_vec());
                    repose_core::request_frame();
                    if let Some(window) = window.borrow().as_ref() {
                        window.request_redraw();
                    }
                }
            }
        }) as Box<dyn FnMut()>);
        w.set_onhashchange(Some(cb.as_ref().unchecked_ref()));
        app.deeplink_listener = Some(WebDeeplinkListener { _hash_change: cb });
    }

    event_loop.spawn_app(app);
    Ok(())
}

/// `queryLocalFonts()` rejects unless the document has transient activation,
/// which the startup call above never has. Retry it once from the first
/// pointer/key event, while activation is still live.
#[cfg(feature = "local-fonts")]
fn install_local_font_retry() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let attempts_in_callback = Rc::new(Cell::new(false));
    let callback = Closure::wrap(Box::new(move || {
        if repose_text::web_fonts_loaded() || attempts_in_callback.get() {
            return;
        }
        attempts_in_callback.set(true);
        spawn_local(async {
            repose_text::init_fonts_wasm().await;
        });
    }) as Box<dyn FnMut()>);
    let _ =
        window.add_event_listener_with_callback("pointerdown", callback.as_ref().unchecked_ref());
    let _ = window.add_event_listener_with_callback("keydown", callback.as_ref().unchecked_ref());
    std::mem::forget(callback);
}

struct WebDropListeners {
    _insets_vv: Option<Closure<dyn FnMut(web_sys::Event)>>,
    _insets_vk: Option<Closure<dyn FnMut(web_sys::Event)>>,
    _drag_enter: Closure<dyn FnMut(DragEvent)>,
    _drag_leave: Closure<dyn FnMut(DragEvent)>,
    _drag_over: Closure<dyn FnMut(DragEvent)>,
    _drop: Closure<dyn FnMut(DragEvent)>,
    /// Suppresses the browser context menu on the canvas so right-click reaches
    /// app code as `PointerButton::Secondary`.
    _context_menu: Closure<dyn FnMut(web_sys::MouseEvent)>,
    /// Suppresses browser middle-click autoscroll on the canvas.
    _middle_down: Closure<dyn FnMut(web_sys::MouseEvent)>,
    /// Cancels drags originating on the canvas (the frame snapshot ghost).
    _drag_start: Closure<dyn FnMut(DragEvent)>,
}

struct WebDeeplinkListener {
    _hash_change: Closure<dyn FnMut()>,
}

struct App {
    root: Box<dyn FnMut(&mut Scheduler, &RenderContext) -> View>,
    options: WebOptions,

    window: Option<Arc<Window>>,
    backend: Rc<RefCell<Option<repose_render_wgpu::WgpuBackend>>>,
    backend_generation: Rc<Cell<u64>>,
    backend_retry_at: Rc<Cell<Option<web_time::Instant>>>,
    backend_lifecycle: Rc<RefCell<BackendLifecycle>>,
    surface_retry_pending: bool,
    surface_retry_at: Option<web_time::Instant>,
    present_retry_pending: bool,
    present_retry_at: Option<web_time::Instant>,

    rt: ReposeRuntime,
    render: RenderContext,

    inspector: Option<repose_devtools::Inspector>,

    /// Shared touch-scroll / pinch / swipe gesture state
    touch_gestures: rc::TouchGestureState,
    /// The browser's gamepads, sampled once per frame.
    gamepads: WebGamepads,

    paste_requests: Rc<RefCell<Vec<ClipboardPasteRequest>>>,
    paste_apply_index: usize,
    paste_request_generation: u64,
    text_agent: Option<TextAgent>,
    focus_generation: u64,
    focused_id: Option<u64>,
    last_window_focused: bool,
    os_focused: bool,
    occluded: bool,
    /// Last declared pointer confinement, `None` until applied; reset
    /// with the window so a rebuilt canvas re-applies it.
    cursor_grab: Option<repose_core::CursorGrabMode>,

    external_drop_actions: Rc<RefCell<Vec<ExternalDropAction>>>,
    external_hover: Rc<Cell<i32>>,
    insets_dirty: Rc<Cell<bool>>,

    // keep DOM listener closures alive
    drop_listeners: Option<WebDropListeners>,
    deeplink_listener: Option<WebDeeplinkListener>,
    pending_deeplinks: Rc<RefCell<Vec<Vec<u8>>>>,

    frame_pacer: rc::FramePacer,
    redraw_deferred: bool,
    deeplink_window: Rc<RefCell<Option<Arc<Window>>>>,
    /// `(window size, backend present)` the viewport was last synced from, so
    /// the CSS box behind `density` is only measured when one of them changed.
    viewport_key: Option<(u32, u32, bool, u32)>,
}

impl App {
    fn sync_focus_generation(&mut self) {
        let focused = self.rt.sched.focused;
        let window_focused = self.rt.sched.window_focused;
        if focused != self.focused_id || window_focused != self.last_window_focused {
            self.focused_id = focused;
            self.last_window_focused = window_focused;
            self.focus_generation = self.focus_generation.wrapping_add(1);
        }
    }

    fn clear_focus_state(&mut self) {
        self.touch_gestures = rc::TouchGestureState::default();
        self.rt.handle_focus_lost();
        self.rt.hover_id = None;
        self.rt.hover_ancestors.clear();
        self.rt.last_focus = None;
        self.rt.sched.pointer_pos_px = None;
        self.rt.modifiers = Default::default();
        self.rt.sched.held_keys.clear();
        self.rt.release_all_mouse_buttons();
        self.rt.pressed_ids.clear();
        self.rt.key_pressed_active = None;
        self.paste_requests.borrow_mut().clear();
        self.paste_apply_index = 0;
        self.paste_request_generation = self.paste_request_generation.wrapping_add(1);
        self.external_drop_actions.borrow_mut().clear();
        if let Some(agent) = self.text_agent.as_mut() {
            agent.hide();
        }
    }

    fn poll_visibility_lifecycle(&mut self) {
        let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        let hidden = doc.hidden() || self.occluded;
        let want = if hidden {
            repose_app::lifecycle::AppLifecycle::Background
        } else {
            repose_app::lifecycle::AppLifecycle::Foreground
        };
        if self.rt.current_lifecycle() != Some(want) {
            self.rt.push_lifecycle(want);
        }
    }

    fn new(
        root: Box<dyn FnMut(&mut Scheduler, &RenderContext) -> View>,
        options: WebOptions,
    ) -> Self {
        let frame_pacer = rc::FramePacer::new(options.common.max_fps);
        Self {
            root,
            options,
            window: None,
            backend: Rc::new(RefCell::new(None)),
            backend_generation: Rc::new(Cell::new(0)),
            backend_retry_at: Rc::new(Cell::new(None)),
            backend_lifecycle: Rc::new(RefCell::new(BackendLifecycle::new())),
            surface_retry_pending: false,
            surface_retry_at: None,
            present_retry_pending: false,
            present_retry_at: None,
            rt: ReposeRuntime::new(),

            render: RenderContext::new(),

            inspector: None, //  Some(repose_devtools::Inspector::new()),// Incomplete / doesn't work, so better disable it

            touch_gestures: rc::TouchGestureState::default(),
            gamepads: WebGamepads::new(),

            paste_requests: Rc::new(RefCell::new(Vec::new())),
            paste_apply_index: 0,
            paste_request_generation: 0,
            text_agent: None,
            focus_generation: 0,
            focused_id: None,
            last_window_focused: true,
            os_focused: true,
            occluded: false,
            cursor_grab: None,

            external_drop_actions: Rc::new(RefCell::new(Vec::new())),
            external_hover: Rc::new(Cell::new(0)),
            insets_dirty: Rc::new(Cell::new(false)),
            drop_listeners: None,
            deeplink_listener: None,
            pending_deeplinks: Rc::new(RefCell::new(Vec::new())),

            frame_pacer,
            redraw_deferred: false,
            deeplink_window: Rc::new(RefCell::new(None)),
            viewport_key: None,
        }
    }

    fn request_redraw(&self) {
        repose_core::request_frame();
    }

    /// Canvas box in CSS pixels — the space DOM `offsetX`/`clientX` report.
    fn canvas_css_box(&self, window: &Window) -> Option<(f32, f32)> {
        let rect = window.canvas()?.get_bounding_client_rect();
        (rect.width() > 0.0 && rect.height() > 0.0)
            .then_some((rect.width() as f32, rect.height() as f32))
    }

    /// Device pixels per CSS pixel for this canvas.
    ///
    /// `devicePixelRatio` and the device-pixel content box behind
    /// `inner_size()` come from different DOM queries and browsers disagree:
    /// Gecko on Android answers 2 while `devicePixelContentBoxSize` scales by
    /// 2.727. `inner_size()` decides where the framebuffer and therefore the
    /// scene lands, so the density is measured from it and `devicePixelRatio`
    /// is only a fallback for when no canvas box can be read.
    fn density(&self, window: &Window) -> f32 {
        let reported = window.scale_factor() as f32;
        let size = window.inner_size();
        match self.canvas_css_box(window) {
            Some((css_width, _)) if size.width > 0 => size.width as f32 / css_width,
            _ => reported,
        }
    }

    /// Factor converting winit pointer coordinates into layout pixels.
    ///
    /// winit scales DOM offsets by `devicePixelRatio`, which is not the scale
    /// the viewport was laid out at, so the correction the density already
    /// encodes is applied to every incoming position. Exactly 1.0 wherever the
    /// two sources agree, and equal to `canvas.width / canvas CSS width` —
    /// the same ratio measured without the layout density.
    fn input_scale(&self, window: &Window) -> f32 {
        let reported = window.scale_factor() as f32;
        if reported > 0.0 && self.rt.scale > 0.0 && self.rt.sched.size.0 > 0 {
            self.rt.scale / reported
        } else {
            1.0
        }
    }

    /// Apply the app's declared pointer confinement, on change only.
    /// The web only has one mechanism - pointer lock for `Locked`,
    /// which a browser grants while a user gesture is live and
    /// rejects otherwise - so a rejected request is a debug note, not
    /// a warning. `Confined` has no web equivalent and leaves the
    /// pointer free.
    fn apply_frame_cursor_grab(&mut self, window: &Window, mode: repose_core::CursorGrabMode) {
        if self.cursor_grab == Some(mode) {
            return;
        }
        use repose_core::CursorGrabMode as Repose;
        use winit::window::CursorGrabMode as Winit;
        // The web only has pointer lock; `Confined` therefore releases any
        // previous lock instead of being a no-op.
        let result = match mode {
            Repose::None | Repose::Confined => window.set_cursor_grab(Winit::None),
            Repose::Locked => window.set_cursor_grab(Winit::Locked),
        };
        match result {
            Ok(()) => self.cursor_grab = Some(mode),
            Err(e) => log::debug!("cannot grab cursor on web ({mode:?}): {e:?}"),
        }
    }

    /// Mirror the desktop runner's cursor handling onto the web canvas:
    /// `Some` applies the matching CSS keyword (`Hidden` -> `none`), `None`
    /// restores the default arrow. Cached per value so the DOM style is only
    /// touched on change. `Custom` encodes the pixels as a PNG data URL
    /// (browsers cap cursors ~128px, so bigger art scales down to fit);
    /// encode failures fall back to `default`, never a panic.
    fn apply_frame_cursor(&self, window: &Window, cursor: &Option<repose_core::CursorIcon>) {
        use std::cell::RefCell;
        thread_local! {
            static LAST_CURSOR: RefCell<Option<String>> = const { RefCell::new(None) };
        }
        let next: String = match cursor {
            Some(repose_core::CursorIcon::Custom(img)) => match Self::custom_cursor_css(img) {
                Some(url) => url,
                None => "default".to_string(),
            },
            other => other
                .as_ref()
                .map(rc::cursor_css)
                .unwrap_or("default")
                .to_string(),
        };
        let changed = LAST_CURSOR.with(|last| {
            if last.borrow().as_deref() != Some(next.as_str()) {
                *last.borrow_mut() = Some(next.clone());
                true
            } else {
                false
            }
        });
        if !changed {
            return;
        }
        let Some(canvas) = window.canvas() else {
            return;
        };
        let _ = canvas.style().set_property("cursor", &next);
    }

    /// Encode a `Custom` cursor as a CSS `url(data:image/png;base64,…)`
    /// value with the GML hotspot. Browsers cap cursors ~128px, so art
    /// bigger than that scales down (hotspot scales with it). Returns
    /// `None` when the pixels are malformed or PNG/base64 encoding is
    /// unavailable - callers fall back to the default arrow.
    fn custom_cursor_css(img: &repose_core::CustomCursorImage) -> Option<String> {
        const MAX: u32 = 128;
        let (w, h) = (img.size[0] as u32, img.size[1] as u32);
        if w == 0 || h == 0 || w > 2048 || h > 2048 {
            return None;
        }
        if img.rgba.len() != (w * h * 4) as usize {
            return None;
        }
        let scale = (MAX as f32 / w.max(h) as f32).min(1.0);
        let (dw, dh) = (
            (w as f32 * scale).round().max(1.0) as u32,
            (h as f32 * scale).round().max(1.0) as u32,
        );
        let mut px = Vec::with_capacity((dw * dh * 4) as usize);
        for y in 0..dh {
            for x in 0..dw {
                let sx = ((x as f32 / scale).floor() as u32).min(w - 1);
                let sy = ((y as f32 / scale).floor() as u32).min(h - 1);
                let i = ((sy * w + sx) * 4) as usize;
                px.extend_from_slice(&img.rgba[i..i + 4]);
            }
        }
        let (hx, hy) = (
            (img.hotspot[0] as f32 * scale)
                .round()
                .clamp(0.0, dw.saturating_sub(1) as f32) as u32,
            (img.hotspot[1] as f32 * scale)
                .round()
                .clamp(0.0, dh.saturating_sub(1) as f32) as u32,
        );
        let mut png = Vec::new();
        {
            use image::ImageEncoder as _;
            let enc = image::codecs::png::PngEncoder::new(&mut png);
            enc.write_image(&px, dw, dh, image::ExtendedColorType::Rgba8)
                .ok()?;
        }
        let b64 = Self::image_base64_encode(&png);
        Some(format!(
            "url(data:image/png;base64,{b64}) {hx} {hy}, default"
        ))
    }

    /// Minimal base64 (RFC 4648, padded) over bytes. Vendored so the web
    /// runner needs no new dependency for one CSS data URL.
    fn image_base64_encode(bytes: &[u8]) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
        for chunk in bytes.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = *chunk.get(1).unwrap_or(&0) as u32;
            let b2 = *chunk.get(2).unwrap_or(&0) as u32;
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(ALPHABET[((n >> 18) & 63) as usize] as char);
            out.push(ALPHABET[((n >> 12) & 63) as usize] as char);
            out.push(if chunk.len() > 1 {
                ALPHABET[((n >> 6) & 63) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                ALPHABET[(n & 63) as usize] as char
            } else {
                '='
            });
        }
        out
    }

    fn is_editable_textfield(&self, id: u64) -> bool {
        self.rt
            .frame_cache
            .as_ref()
            .is_some_and(|frame| rc::is_editable_textfield_hit(frame, id))
    }

    fn inject_fullscreen_css_if_needed(&self, window: &Window) {
        if !self.options.fullscreen {
            return;
        }
        let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };

        if let Some(el) = doc
            .document_element()
            .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let style = el.style();
            let _ = style.set_property("width", "100%");
            let _ = style.set_property("height", "100%");
            let _ = style.set_property("overflow", "hidden");
        }
        if let Some(body) = doc.body() {
            let style = body.style();
            let _ = style.set_property("margin", "0");
            let _ = style.set_property("padding", "0");
            let _ = style.set_property("width", "100%");
            let _ = style.set_property("height", "100%");
            let _ = style.set_property("overflow", "hidden");
        }

        if let Some(canvas) = window.canvas() {
            let style = canvas.style();
            let _ = style.set_property("display", "block");
            let _ = style.set_property("width", "100%");
            let _ = style.set_property("height", "100%");
        }
    }

    /// The canvas can only be painted through WebGPU (with a WebGL2 fallback),
    /// so when neither is usable the page would otherwise stay blank with the
    /// reason buried in a console log. Show it instead.
    fn show_gpu_unavailable_notice(window: &Window, detail: &str) {
        let Some(canvas) = window.canvas() else {
            return;
        };
        let Some(document) = canvas.owner_document() else {
            return;
        };
        if document
            .get_element_by_id("repose-gpu-unavailable")
            .is_some()
        {
            return;
        }
        let Ok(node) = document.create_element("div") else {
            return;
        };
        let _ = node.set_id("repose-gpu-unavailable");
        let _ = node.set_attribute(
            "style",
            "position:fixed;inset:0;z-index:2147483647;display:flex;align-items:center;\
             justify-content:center;padding:28px;box-sizing:border-box;overflow:auto;\
             background:#141216;color:#e6e1e5;font:15px/1.65 system-ui,-apple-system,sans-serif;\
             text-align:center;",
        );
        let detail = detail
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&#39;");
        let text = format!(
            r#"<div><strong style="font-size:18px">This browser cannot run this app</strong>
<div style="margin-top:10px;color:#cac4d0">The app renders with WebGPU, and falls back to WebGL2.
Neither is available here.</div>
<div style="margin-top:14px;font:11px/1.5 monospace;color:#8f8a96;white-space:pre-wrap;word-break:break-word">{detail}</div>
<div style="margin-top:16px;color:#cac4d0">In Firefox, hardware acceleration may be turned off.
Settings &rsaquo; General &rsaquo; Configuration Editor, then set
<code>webgl.disabled</code> to <code>false</code> and reload.</div></div>"#
        );
        let _ = node.set_inner_html(&text);
        if let Some(body) = document.body() {
            let _ = body.append_child(&node);
        }
    }

    fn desired_physical_size_from_browser(&self) -> Option<PhysicalSize<u32>> {
        if !self.options.fullscreen {
            return None;
        }
        let w = web_sys::window()?;
        let dpr = w.device_pixel_ratio();
        let css_w = w.inner_width().ok()?.as_f64()?;
        let css_h = w.inner_height().ok()?.as_f64()?;
        let px_w = (css_w * dpr).round().max(1.0) as u32;
        let px_h = (css_h * dpr).round().max(1.0) as u32;
        Some(PhysicalSize::new(px_w, px_h))
    }

    fn ensure_fullscreen_size(&mut self, window: &Window) {
        let Some(desired) = self.desired_physical_size_from_browser() else {
            return;
        };
        let Some((canvas_w, canvas_h)) = self.canvas_css_box(window) else {
            return;
        };
        // `desired` is CSS × `devicePixelRatio`, the space winit's
        // `request_inner_size` converts back to CSS. Comparing it against
        // `inner_size()` would compare two different device-pixel boxes and
        // re-request the canvas every frame, so the comparison is made in CSS.
        let dpr = web_sys::window()
            .map(|w| w.device_pixel_ratio())
            .unwrap_or(1.0);
        let matches = dpr > 0.0
            && ((desired.width as f64 / dpr - canvas_w as f64).abs() < 0.5
                && (desired.height as f64 / dpr - canvas_h as f64).abs() < 0.5);
        if !matches {
            let _ = window.request_inner_size(desired);
        }
    }

    fn sync_size_from_window(&mut self, window: &Window) {
        if self.insets_dirty.replace(false) {
            self.ensure_fullscreen_size(window);
            self.viewport_key = None;
        }
        let size = window.inner_size();
        let reported_scale = window.scale_factor() as f32;
        let has_backend = self.backend.borrow().is_some();
        let key = (
            size.width,
            size.height,
            has_backend,
            reported_scale.to_bits(),
        );
        if self.viewport_key == Some(key) {
            return;
        }
        // Measure the canvas CSS box only when size, DPR, backend presence, or
        // visual viewport insets changed — calling getBoundingClientRect every
        // frame forces layout flushes on mobile browsers.
        let scale = self.density(window);
        let mut backend = self.backend.borrow_mut();
        self.viewport_key = Some(key);
        rc::sync_viewport(&mut self.rt, &mut *backend, size, scale);
        drop(backend);
        self.update_web_window_insets(window);
    }

    fn install_window_insets_observer(
        &mut self,
        window: &Window,
    ) -> (
        Option<Closure<dyn FnMut(web_sys::Event)>>,
        Option<Closure<dyn FnMut(web_sys::Event)>>,
    ) {
        // CSS custom properties mirroring env(safe-area-inset-*) on the root
        // element (WebKit returns 0 for env() inside canvas shadow roots).
        if let Some(doc) = web_sys::window().and_then(|w| w.document())
            && let Some(el) = doc.document_element()
            && let Ok(el) = el.dyn_into::<web_sys::HtmlElement>()
        {
            let style = el.style();
            for (side, var) in [
                ("top", "--repose-safe-top"),
                ("right", "--repose-safe-right"),
                ("bottom", "--repose-safe-bottom"),
                ("left", "--repose-safe-left"),
            ] {
                let _ = style.set_property(var, &format!("env(safe-area-inset-{side}, 0px)"));
            }
        }
        self.insets_dirty.set(true);

        let vv_cb = web_sys::window()
            .and_then(|w| w.visual_viewport())
            .map(|vv| {
                let dirty = self.insets_dirty.clone();
                let win = self.window.clone();
                let cb = Closure::wrap(Box::new(move |_e: web_sys::Event| {
                    dirty.set(true);
                    repose_core::request_frame();
                    if let Some(w) = win.as_ref() {
                        w.request_redraw();
                    }
                }) as Box<dyn FnMut(_)>);
                let _ = vv.add_event_listener_with_callback("resize", cb.as_ref().unchecked_ref());
                cb
            });

        let vk_cb = web_sys::window().and_then(|w| {
            let vk =
                js_sys::Reflect::get(&w.navigator(), &JsValue::from_str("virtualKeyboard")).ok()?;
            if vk.is_undefined() || vk.is_null() {
                return None;
            }
            let _ =
                js_sys::Reflect::set(&vk, &JsValue::from_str("overlaysContent"), &JsValue::TRUE);
            let dirty = self.insets_dirty.clone();
            let win = self.window.clone();
            let cb = Closure::wrap(Box::new(move |_e: web_sys::Event| {
                dirty.set(true);
                repose_core::request_frame();
                if let Some(w) = win.as_ref() {
                    w.request_redraw();
                }
            }) as Box<dyn FnMut(_)>);
            let add = js_sys::Reflect::get(&vk, &JsValue::from_str("addEventListener")).ok()?;
            let f = add.dyn_into::<js_sys::Function>().ok()?;
            f.call2(&vk, &JsValue::from_str("geometrychange"), cb.as_ref())
                .ok()?;
            Some(cb)
        });

        let _ = window;
        (vv_cb, vk_cb)
    }

    fn update_web_window_insets(&mut self, window: &Window) {
        let Some(browser_window) = web_sys::window() else {
            return;
        };
        let Some(doc) = browser_window.document() else {
            return;
        };
        let Some(el) = doc.document_element() else {
            return;
        };
        let Ok(Some(style)) = browser_window.get_computed_style(&el) else {
            return;
        };
        let read_var = |name: &str| -> f32 {
            style
                .get_property_value(name)
                .ok()
                .and_then(|v| v.trim().trim_end_matches("px").parse::<f32>().ok())
                .unwrap_or(0.0)
        };
        let Some(canvas) = window.canvas() else {
            return;
        };
        let rect = canvas.get_bounding_client_rect();
        let vw = browser_window
            .inner_width()
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0) as f32;
        let vh = browser_window
            .inner_height()
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0) as f32;
        let raw_top = read_var("--repose-safe-top");
        let raw_right = read_var("--repose-safe-right");
        let raw_bottom = read_var("--repose-safe-bottom");
        let raw_left = read_var("--repose-safe-left");
        let adj_top = (raw_top - rect.top() as f32).max(0.0);
        let adj_left = (raw_left - rect.left() as f32).max(0.0);
        let adj_right = (raw_right - (vw - rect.right() as f32)).max(0.0);
        let adj_bottom = (raw_bottom - (vh - rect.bottom() as f32)).max(0.0);

        let vk_height = js_sys::Reflect::get(
            &browser_window.navigator(),
            &JsValue::from_str("virtualKeyboard"),
        )
        .ok()
        .filter(|vk| !vk.is_undefined() && !vk.is_null())
        .and_then(|vk| {
            let rect_obj = js_sys::Reflect::get(&vk, &JsValue::from_str("boundingRect")).ok()?;
            js_sys::Reflect::get(&rect_obj, &JsValue::from_str("height"))
                .ok()
                .and_then(|h| h.as_f64())
        });
        let raw_ime = match vk_height {
            Some(h) => h as f32,
            None => browser_window.visual_viewport().map_or(0.0, |vv| {
                (vh - vv.height() as f32 - vv.offset_top() as f32).max(0.0)
            }),
        };
        let adj_ime_bottom = (raw_ime - (vh - rect.bottom() as f32)).max(0.0);

        let density = self.density(window);
        repose_core::locals::set_window_insets_default(repose_core::locals::WindowInsets {
            top: adj_top * density,
            bottom: adj_bottom * density,
            left: adj_left * density,
            right: adj_right * density,
            ime_bottom: adj_ime_bottom * density,
            corner_radius: repose_core::locals::window_insets().corner_radius,
        });
    }

    fn handle_size_change(&mut self, window: &Window) {
        self.viewport_key = None;
        self.ensure_fullscreen_size(window);
        self.sync_size_from_window(window);
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            if let Some(backend) = self.backend.borrow_mut().as_mut() {
                backend.take_surface();
            }
            self.defer_surface_retry();
        } else if !self.surface_retry_pending {
            self.request_redraw();
        }
    }

    fn copy_to_clipboard_async(&self, text: String) {
        spawn_local(async move {
            if let Ok(cb) = clipawl::Clipboard::new() {
                let _ = cb.write(&text).await;
            }
        });
    }

    fn focused_paste_target(&mut self) -> Option<ClipboardPasteTarget> {
        self.sync_focus_generation();
        let focus_id = self.rt.sched.focused?;
        let window_focused = self.rt.sched.window_focused;
        if !window_focused || !self.is_editable_textfield(focus_id) {
            return None;
        }
        Some(ClipboardPasteTarget {
            focus_id,
            tf_state_key: self.rt.tf_key_of(focus_id),
            focus_generation: self.focus_generation,
            window_focused,
        })
    }

    fn request_paste_async(&mut self) -> bool {
        let Some(target) = self.focused_paste_target() else {
            return false;
        };
        self.paste_request_generation = self.paste_request_generation.wrapping_add(1);
        let request_id = self.paste_request_generation;
        let requests = self.paste_requests.clone();
        let request_index = {
            let mut requests = requests.borrow_mut();
            requests.push(ClipboardPasteRequest {
                id: request_id,
                target,
                state: ClipboardPasteState::Pending,
            });
            requests.len() - 1
        };
        let win = self.window.clone();

        spawn_local(async move {
            let request_target = target;
            let state = if let Ok(cb) = clipawl::Clipboard::new() {
                match cb.read().await {
                    Ok(text) => ClipboardPasteState::Ready(ClipboardAction {
                        text,
                        target: request_target,
                    }),
                    Err(error) => {
                        log::warn!("web clipboard read failed: {error:?}");
                        ClipboardPasteState::Failed
                    }
                }
            } else {
                log::warn!("web clipboard initialization failed");
                ClipboardPasteState::Failed
            };
            if let Some(request) = requests.borrow_mut().get_mut(request_index)
                && request.id == request_id
                && request.target == request_target
            {
                request.state = state;
            }
            repose_core::request_frame();
            if let Some(w) = win.as_ref() {
                w.request_redraw();
            }
        });
        true
    }

    fn apply_clipboard_actions(&mut self) {
        self.sync_focus_generation();
        let mut apply_index = self.paste_apply_index;
        let actions = {
            let mut requests = self.paste_requests.borrow_mut();
            let mut actions = Vec::new();
            while apply_index < requests.len() {
                if matches!(&requests[apply_index].state, ClipboardPasteState::Pending) {
                    break;
                }
                let target = requests[apply_index].target;
                let state = std::mem::replace(
                    &mut requests[apply_index].state,
                    ClipboardPasteState::Pending,
                );
                if let ClipboardPasteState::Ready(action) = state
                    && action.target == target
                {
                    actions.push(action);
                }
                apply_index += 1;
            }
            if apply_index == requests.len() {
                requests.clear();
                apply_index = 0;
            }
            actions
        };
        self.paste_apply_index = apply_index;

        let mut changed = false;
        for action in actions {
            self.sync_focus_generation();
            let target = action.target;
            if target.window_focused
                && self.rt.sched.window_focused
                && self.rt.sched.focused == Some(target.focus_id)
                && self.focus_generation == target.focus_generation
                && self.rt.tf_key_of(target.focus_id) == target.tf_state_key
                && self.is_editable_textfield(target.focus_id)
            {
                self.rt.paste_into_focused(&action.text);
                changed = true;
            }
        }
        if changed {
            self.request_redraw();
        }
    }

    fn dispatch_action(
        &mut self,
        _window: &Window,
        action: repose_core::shortcuts::Action,
    ) -> bool {
        if self.rt.dispatch_action(action.clone()) {
            return true;
        }

        if matches!(action, repose_core::shortcuts::Action::Paste)
            && self
                .rt
                .sched
                .focused
                .is_some_and(|id| self.is_editable_textfield(id))
        {
            return self.request_paste_async();
        }

        if matches!(action, repose_core::shortcuts::Action::Paste)
            && repose_core::clipboard::has_rich_paste_handler()
        {
            let win = self.window.clone();
            repose_core::clipboard::read_clipboard_rich(move |data| {
                if let Some(data) = data
                    && repose_core::clipboard::dispatch_rich_paste(&data)
                {
                    repose_core::request_frame();
                    if let Some(w) = win.as_ref() {
                        w.request_redraw();
                    }
                }
            });
            return true;
        }

        false
    }

    fn drain_render_commands(&self) {
        let cmds = self.render.drain();
        if cmds.is_empty() {
            return;
        }
        let mut backend_ref = self.backend.borrow_mut();
        let Some(backend) = backend_ref.as_mut() else {
            return;
        };
        repose_render_wgpu::apply_render_commands(backend, cmds).log_failures();
    }
    fn dispatch_dropped_files(
        &mut self,
        _window: &Window,
        files: Vec<repose_core::dnd::DroppedFile>,
        pos_px: (f32, f32),
    ) {
        let Some(f) = &self.rt.frame_cache else {
            return;
        };

        let pos = Vec2 {
            x: pos_px.0,
            y: pos_px.1,
        };

        let payload: repose_core::dnd::DragPayload =
            std::rc::Rc::new(repose_core::dnd::DroppedFiles { files });

        let Some(target_id) = repose_core::dnd::dnd_target_id_at(f, pos) else {
            return;
        };

        if let Some(i) = rc::hit_index_by_id(f, target_id) {
            if let Some(cb) = &f.hit_regions[i].on_drop {
                let _accepted = cb(repose_core::dnd::DropEvent {
                    source_id: 0,
                    target_id,
                    position: pos,
                    modifiers: self.rt.modifiers,
                    payload,
                });
                self.request_redraw();
            }
        }
    }

    fn dispatch_dropped_text(&mut self, _window: &Window, text: String, pos_px: (f32, f32)) {
        let Some(f) = &self.rt.frame_cache else {
            return;
        };

        let pos = Vec2 {
            x: pos_px.0,
            y: pos_px.1,
        };

        let payload: repose_core::dnd::DragPayload =
            std::rc::Rc::new(repose_core::dnd::DroppedText { text });

        let Some(target_id) = repose_core::dnd::dnd_target_id_at(f, pos) else {
            return;
        };

        if let Some(i) = rc::hit_index_by_id(f, target_id) {
            if let Some(cb) = &f.hit_regions[i].on_drop {
                let _accepted = cb(repose_core::dnd::DropEvent {
                    source_id: 0,
                    target_id,
                    position: pos,
                    modifiers: self.rt.modifiers,
                    payload,
                });
                self.request_redraw();
            }
        }
    }

    fn apply_external_drop_actions(&mut self, window: &Window) {
        if self.external_drop_actions.borrow().is_empty() {
            return;
        }
        let actions = std::mem::take(&mut *self.external_drop_actions.borrow_mut());
        for a in actions {
            match a {
                ExternalDropAction::DroppedFiles { files, pos_px } => {
                    self.dispatch_dropped_files(window, files, pos_px);
                }
                ExternalDropAction::DroppedText { text, pos_px } => {
                    self.dispatch_dropped_text(window, text, pos_px);
                }
            }
        }
    }

    fn setup_web_clipboard() {
        repose_core::clipboard::set_clipboard_read_fn(Box::new(|| None));
        repose_core::clipboard::set_clipboard_fn(Box::new(|text| {
            let text = text.to_string();
            spawn_local(async move {
                if let Ok(cb) = clipawl::Clipboard::new() {
                    let _ = cb.write(&text).await;
                }
            });
        }));
        repose_core::clipboard::set_clipboard_rich_read_fn(Box::new(|on_done| {
            spawn_local(async move {
                on_done(read_rich_clipboard_js().await);
            });
        }));
        repose_core::clipboard::set_clipboard_rich_write_fn(Box::new(|data| {
            spawn_local(async move {
                write_rich_clipboard_js(data).await;
            });
        }));
    }

    fn try_recreate_surface(&mut self) -> bool {
        let Some(window) = self.window.clone() else {
            return false;
        };
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return false;
        }
        let result = {
            let mut backend_ref = self.backend.borrow_mut();
            let Some(backend) = backend_ref.as_mut() else {
                return false;
            };
            backend.recreate_surface(&window)
        };
        match result {
            Ok(()) => {
                let scale = self.density(&window);
                let reported_scale = window.scale_factor() as f32;
                let mut backend_ref = self.backend.borrow_mut();
                self.viewport_key = Some((
                    size.width,
                    size.height,
                    backend_ref.is_some(),
                    reported_scale.to_bits(),
                ));
                rc::sync_viewport(&mut self.rt, &mut backend_ref, size, scale);
                true
            }
            Err(error) => {
                log::warn!("web surface recreation failed: {error:?}");
                false
            }
        }
    }

    fn recover_missing_surface(&mut self) -> bool {
        let missing = self
            .backend
            .borrow()
            .as_ref()
            .is_some_and(|backend| backend.surface.is_none());
        if !missing {
            if self.surface_retry_pending {
                self.surface_retry_pending = false;
                self.surface_retry_at = None;
                self.present_retry_pending = false;
                self.present_retry_at = None;
                repose_core::request_frame();
            }
            return true;
        }
        if self.try_recreate_surface() {
            self.surface_retry_pending = false;
            self.surface_retry_at = None;
            self.present_retry_pending = false;
            self.present_retry_at = None;
            repose_core::request_frame();
            true
        } else {
            self.defer_surface_retry();
            false
        }
    }

    fn defer_surface_retry(&mut self) {
        let now = web_time::Instant::now();
        let retry_at = now + web_time::Duration::from_millis(100);
        self.surface_retry_pending = true;
        self.surface_retry_at = self
            .frame_pacer
            .deadline(now)
            .into_iter()
            .chain(Some(retry_at))
            .max();
        self.present_retry_pending = false;
        self.present_retry_at = None;
    }

    fn defer_present_retry(&mut self) {
        let now = web_time::Instant::now();
        let retry_at = now + web_time::Duration::from_millis(100);
        self.present_retry_pending = true;
        self.present_retry_at = self
            .frame_pacer
            .deadline(now)
            .into_iter()
            .chain(Some(retry_at))
            .max();
    }

    fn handle_frame_result(&mut self, presented: bool) {
        if presented {
            self.surface_retry_pending = false;
            self.surface_retry_at = None;
            self.present_retry_pending = false;
            self.present_retry_at = None;
            return;
        }
        let missing = self
            .backend
            .borrow()
            .as_ref()
            .is_some_and(|backend| backend.surface.is_none());
        if missing {
            self.recover_missing_surface();
        } else {
            self.defer_present_retry();
        }
    }

    fn start_backend(&mut self, window: Arc<Window>) {
        self.surface_retry_pending = false;
        self.surface_retry_at = None;
        self.present_retry_pending = false;
        self.present_retry_at = None;
        self.backend_generation
            .set(self.backend_generation.get().wrapping_add(1));
        let request_generation = self.backend_generation.get();
        self.backend_lifecycle.borrow_mut().begin();
        self.backend_retry_at.set(None);
        *self.backend.borrow_mut() = None;
        self.viewport_key = None;
        repose_core::request_frame();
        window.request_redraw();
        let backend_cell = self.backend.clone();
        let backend_generation = self.backend_generation.clone();
        let backend_retry_at = self.backend_retry_at.clone();
        let backend_lifecycle = self.backend_lifecycle.clone();
        let msaa_samples = self.options.common.msaa_samples;
        let present_mode = self.options.common.present_mode;
        spawn_local(async move {
            let result = repose_render_wgpu::WgpuBackend::new_async_with_options(
                window.clone(),
                None,
                msaa_samples,
                present_mode,
            )
            .await;
            if backend_generation.get() != request_generation {
                return;
            }
            match result {
                Ok(b) => {
                    repose_render_wgpu::offscreen::set_shared_device(
                        b.device.clone(),
                        b.queue.clone(),
                    );
                    *backend_cell.borrow_mut() = Some(b);
                    backend_lifecycle.borrow_mut().ready();
                    backend_retry_at.set(None);
                    repose_core::request_frame();
                    window.request_redraw();
                    log::info!("WGPU backend initialized");
                }
                Err(e) => {
                    *backend_cell.borrow_mut() = None;
                    match backend_lifecycle.borrow_mut().failed() {
                        BackendRetry::RetryAfter(delay) => {
                            log::error!("WGPU init failed, retrying in {delay:?}: {e:?}");
                            backend_retry_at.set(Some(web_time::Instant::now() + delay));
                        }
                        BackendRetry::Unavailable => {
                            log::error!("WGPU init failed: {e:?}");
                            backend_retry_at.set(None);
                            Self::show_gpu_unavailable_notice(&window, &format!("{e}"));
                        }
                        BackendRetry::Ready => unreachable!(),
                    }
                    window.request_redraw();
                }
            }
        });
    }

    fn install_dom_listeners(&mut self, window: &Window) {
        let Some(canvas) = window.canvas() else {
            return;
        };
        let drag_over = Closure::wrap(Box::new(move |e: DragEvent| {
            e.prevent_default();
            if let Some(dt) = e.data_transfer() {
                dt.set_drop_effect("copy");
            }
        }) as Box<dyn FnMut(_)>);

        let hover_enter = self.external_hover.clone();
        let win_enter = self.window.clone();
        let drag_enter = Closure::wrap(Box::new(move |e: DragEvent| {
            e.prevent_default();
            hover_enter.set(hover_enter.get().saturating_add(1));
            repose_core::request_frame();
            if let Some(w) = win_enter.as_ref() {
                w.request_redraw();
            }
        }) as Box<dyn FnMut(_)>);
        let hover_leave = self.external_hover.clone();
        let win_leave = self.window.clone();
        let drag_leave = Closure::wrap(Box::new(move |_e: DragEvent| {
            hover_leave.set(hover_leave.get().saturating_sub(1));
            repose_core::request_frame();
            if let Some(w) = win_leave.as_ref() {
                w.request_redraw();
            }
        }) as Box<dyn FnMut(_)>);

        let actions2 = self.external_drop_actions.clone();
        let win2 = self.window.clone();
        let hover_drop = self.external_hover.clone();

        let drop = Closure::wrap(Box::new(move |e: DragEvent| {
            e.prevent_default();
            hover_drop.set(0);
            let Some(dt) = e.data_transfer() else {
                return;
            };

            let mut pos_px = (0.0f32, 0.0f32);
            if let Some(target) = e
                .target()
                .and_then(|t| t.dyn_into::<web_sys::HtmlCanvasElement>().ok())
            {
                let rect = target.get_bounding_client_rect();
                let x_css = e.client_x() as f64 - rect.left();
                let y_css = e.client_y() as f64 - rect.top();
                // `devicePixelRatio` need not match the canvas device-pixel box
                // (see `App::input_scale`), so use the configured framebuffer
                // width over the CSS box instead.
                let k = if rect.width() > 0.0 {
                    target.width() as f64 / rect.width()
                } else {
                    1.0
                };
                pos_px = ((x_css * k) as f32, (y_css * k) as f32);
            }

            let mut file_objs = Vec::new();
            if let Some(list) = dt.files() {
                for i in 0..list.length() {
                    if let Some(f) = list.get(i) {
                        file_objs.push(f);
                    }
                }
            }

            if file_objs.is_empty() {
                if let Ok(text) = dt.get_data("text/plain")
                    && !text.is_empty()
                {
                    actions2
                        .borrow_mut()
                        .push(ExternalDropAction::DroppedText { text, pos_px });
                    repose_core::request_frame();
                    if let Some(w) = win2.as_ref() {
                        w.request_redraw();
                    }
                }
                return;
            }

            let actions3 = actions2.clone();
            let win3 = win2.clone();
            spawn_local(async move {
                let mut files = Vec::new();
                for f in file_objs {
                    let mime_type = f.type_();
                    let bytes = match JsFuture::from(f.array_buffer()).await {
                        Ok(buf) => {
                            Some(std::sync::Arc::from(js_sys::Uint8Array::new(&buf).to_vec()))
                        }
                        Err(_) => None,
                    };
                    files.push(repose_core::dnd::DroppedFile {
                        name: f.name(),
                        path: None,
                        bytes,
                        mime_type: (!mime_type.is_empty()).then_some(mime_type),
                    });
                }
                actions3
                    .borrow_mut()
                    .push(ExternalDropAction::DroppedFiles { files, pos_px });
                repose_core::request_frame();
                if let Some(w) = win3.as_ref() {
                    w.request_redraw();
                }
            });
        }) as Box<dyn FnMut(_)>);

        let _ = canvas
            .add_event_listener_with_callback("dragenter", drag_enter.as_ref().unchecked_ref());
        let _ = canvas
            .add_event_listener_with_callback("dragleave", drag_leave.as_ref().unchecked_ref());
        let _ =
            canvas.add_event_listener_with_callback("dragover", drag_over.as_ref().unchecked_ref());
        let _ = canvas.add_event_listener_with_callback("drop", drop.as_ref().unchecked_ref());

        let context_menu = Closure::wrap(Box::new(move |e: web_sys::MouseEvent| {
            e.prevent_default();
        }) as Box<dyn FnMut(_)>);
        let middle_down = Closure::wrap(Box::new(move |e: web_sys::MouseEvent| {
            if e.button() == 1 {
                e.prevent_default();
            }
        }) as Box<dyn FnMut(_)>);

        let _ = canvas
            .add_event_listener_with_callback("contextmenu", context_menu.as_ref().unchecked_ref());
        let _ = canvas
            .add_event_listener_with_callback("mousedown", middle_down.as_ref().unchecked_ref());

        // `<canvas>` is a default-draggable element: a press-and-move would
        // otherwise start a native drag carrying a snapshot of the frame.
        let _ = canvas.set_attribute("draggable", "false");
        let style = canvas.style();
        let _ = style.set_property("user-select", "none");
        let _ = style.set_property("-webkit-user-drag", "none");
        // The runtime implements pan, scroll and pinch itself, so the browser
        // must not take the gesture: it would claim the pan, cut it short with
        // `pointercancel`, and double-tap-zoom would stall taps.
        let _ = style.set_property("touch-action", "none");

        let drag_start = Closure::wrap(Box::new(move |e: DragEvent| {
            e.prevent_default();
        }) as Box<dyn FnMut(_)>);
        let _ = canvas
            .add_event_listener_with_callback("dragstart", drag_start.as_ref().unchecked_ref());

        let (insets_vv, insets_vk) = self.install_window_insets_observer(window);
        self.drop_listeners = Some(WebDropListeners {
            _insets_vv: insets_vv,
            _insets_vk: insets_vk,
            _drag_enter: drag_enter,
            _drag_leave: drag_leave,
            _drag_over: drag_over,
            _drop: drop,
            _context_menu: context_menu,
            _middle_down: middle_down,
            _drag_start: drag_start,
        });
    }

    fn finish_window_setup(&mut self, window: Arc<Window>) {
        self.inject_fullscreen_css_if_needed(&window);
        if let Some(canvas) = window.canvas() {
            match TextAgent::attach(&window, &canvas) {
                Ok(agent) => self.text_agent = Some(agent),
                Err(error) => {
                    log::warn!("soft-keyboard input agent unavailable: {error:?}");
                }
            }
            let _ = canvas.focus();
        }
        self.ensure_fullscreen_size(&window);
        self.sync_size_from_window(&window);
        self.window = Some(window.clone());
        self.cursor_grab = None;
        *self.deeplink_window.borrow_mut() = Some(window.clone());
        self.install_dom_listeners(&window);
        self.start_backend(window);
        Self::setup_web_clipboard();
        self.request_redraw();
    }

    /// Hand the soft keyboard's editor, and the runtime's focus verdict, over
    /// to the hidden input agent. Runs right after compose so the agent sits on
    /// the field the current frame actually focused.
    fn sync_text_agent(&mut self, window: &Window, platform: &repose_app::PlatformOutput) {
        let Some(canvas) = window.canvas() else {
            return;
        };
        let focused = self
            .rt
            .sched
            .focused
            .filter(|_| self.rt.sched.window_focused && platform.ime_allowed);
        let action = self.rt.focused_ime_action();
        let field = focused.and_then(|id| {
            let key = self.rt.tf_key_of(id);
            self.rt
                .textfield_states
                .get(&key)
                .map(|state| state.borrow())
        });
        let Some(agent) = self.text_agent.as_mut() else {
            return;
        };
        agent.sync(
            &canvas,
            focused,
            field.as_deref(),
            platform.ime_cursor_area,
            platform.ime_purpose,
            platform.ime_auto_correct,
            platform.ime_spellcheck,
            platform.ime_capitalization,
            platform.keyboard_type,
            action,
        );
    }

    /// Dispatch what the DOM queued since the last tick. Keys arrive here
    /// instead of through winit whenever the agent holds focus, since winit
    /// listens on the canvas.
    fn apply_text_agent_events(&mut self) {
        let Some(agent) = self.text_agent.as_ref() else {
            return;
        };
        for event in agent.drain_events() {
            let changed = match event {
                AgentEvent::Ime(ime) => {
                    self.rt.handle_ime(&ime);
                    true
                }
                AgentEvent::Insert(text) => {
                    // Text that arrived through `input` is character input, not
                    // a shortcut's output. An AltGr chord reports its left half
                    // as a plain Control keydown before the AltGraph modifier
                    // exists, so the runtime can still be holding ctrl by the
                    // time the character lands.
                    let shift = self.rt.modifiers.shift;
                    let command = self.rt.modifiers.command;
                    let held = std::mem::replace(
                        &mut self.rt.modifiers,
                        repose_core::input::Modifiers {
                            shift,
                            command,
                            ..Default::default()
                        },
                    );
                    let inserted = self.rt.insert_text_into_focused(&text);
                    self.rt.modifiers = held;
                    if inserted {
                        true
                    } else if self
                        .rt
                        .sched
                        .focused
                        .is_some_and(|id| !self.is_editable_textfield(id))
                    {
                        // Focus target with an `on_ime` handler instead of a
                        // text field: the runtime routes commits to its callback.
                        self.rt
                            .handle_ime(&repose_core::input::ImeEvent::Commit(text));
                        true
                    } else {
                        false
                    }
                }
                AgentEvent::DeleteSurrounding { before, after } => {
                    self.rt.delete_surrounding_into_focused(before, after)
                }
                AgentEvent::Key(key) => {
                    crate::common::update_modifiers(&mut self.rt.modifiers, &key.modifiers);
                    crate::runner_common::on_key_parts(
                        &mut self.rt,
                        key.physical,
                        key.pressed,
                        key.repeat,
                        // Printable characters already went through `input`.
                        None,
                        &mut self.inspector,
                    )
                }
            };
            if changed {
                self.request_redraw();
            }
        }
    }

    fn text_agent_owns_focus(&self) -> bool {
        self.text_agent.as_ref().is_some_and(TextAgent::has_focus)
    }
}

impl ApplicationHandler<()> for App {
    fn user_event(&mut self, _: &ActiveEventLoop, _: ()) {
        repose_core::request_frame();
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        let _event_scope = repose_app::lifecycle::enter_dispatchers(self.rt.event_dispatchers());
        if self.window.is_some() {
            return;
        }

        let mut attrs = Window::default_attributes()
            .with_title("Repose (Web)")
            .with_inner_size(PhysicalSize::new(1280u32, 800u32))
            .with_prevent_default(self.options.prevent_default)
            .with_focusable(true);

        if let Some(id) = self.options.canvas_id.clone() {
            let canvas = web_sys::window()
                .and_then(|window| window.document())
                .and_then(|document| document.get_element_by_id(&id))
                .and_then(|element| element.dyn_into::<web_sys::HtmlCanvasElement>().ok());
            match canvas {
                Some(canvas) => attrs = attrs.with_canvas(Some(canvas)).with_append(false),
                None => {
                    log::error!(
                        "Canvas id '{id}' is unavailable or not a canvas; using a new canvas"
                    );
                    attrs = attrs.with_canvas(None).with_append(true);
                }
            }
        } else {
            attrs = attrs.with_canvas(None).with_append(true);
        }

        let window = match el.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                log::error!("create_window failed: {e:?}");
                return;
            }
        };
        self.finish_window_setup(window);
    }

    fn window_event(
        &mut self,
        el: &ActiveEventLoop,
        _id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        let _event_scope = repose_app::lifecycle::enter_dispatchers(self.rt.event_dispatchers());
        let _dnd_guard = self.rt.dnd_context.enter();
        let Some(window) = self.window.clone() else {
            return;
        };

        self.sync_focus_generation();
        if !matches!(
            &event,
            WindowEvent::Focused(false) | WindowEvent::Occluded(true)
        ) {
            self.apply_clipboard_actions();
        }
        self.apply_text_agent_events();
        self.apply_external_drop_actions(&window);

        match event {
            WindowEvent::CloseRequested => el.exit(),

            WindowEvent::Resized(_) => {
                self.handle_size_change(&window);
            }

            WindowEvent::ScaleFactorChanged { .. } => {
                self.viewport_key = None;
                self.ensure_fullscreen_size(&window);
                self.sync_size_from_window(&window);
                let size = window.inner_size();
                if size.width == 0 || size.height == 0 {
                    if let Some(backend) = self.backend.borrow_mut().as_mut() {
                        backend.take_surface();
                    }
                    self.defer_surface_retry();
                } else if !self.surface_retry_pending {
                    self.request_redraw();
                }
            }

            WindowEvent::Focused(focused) => {
                // winit tracks canvas focus, so handing DOM focus to the soft
                // keyboard's input agent reads as a window blur. The window is
                // still the focused one; only the editor moved.
                if !focused && self.text_agent_owns_focus() {
                    return;
                }
                self.os_focused = focused;
                let focused = focused && !self.occluded;
                self.rt.sched.window_focused = focused;
                if !focused {
                    self.clear_focus_state();
                }
                self.sync_focus_generation();
                self.request_redraw();
            }

            WindowEvent::Occluded(occluded) => {
                self.occluded = occluded;
                if occluded {
                    self.rt.sched.window_focused = false;
                    self.clear_focus_state();
                } else {
                    self.rt.sched.window_focused = self.os_focused;
                }
                self.poll_visibility_lifecycle();
                self.sync_focus_generation();
                self.request_redraw();
            }

            WindowEvent::ModifiersChanged(new_mods) => {
                crate::runner_common::on_modifiers_changed(&mut self.rt, &new_mods.state());
            }

            WindowEvent::CursorMoved { position, .. } => {
                self.rt.pointer_inside = true;
                let k = self.input_scale(&window);
                let pos = Vec2 {
                    x: position.x as f32 * k,
                    y: position.y as f32 * k,
                };
                crate::runner_common::on_cursor_moved(&mut self.rt, pos, &mut self.inspector);
                self.request_redraw();
            }

            WindowEvent::CursorLeft { .. } => {
                self.rt.pointer_inside = false;
                self.rt.handle_pointer_cancel();
                self.request_redraw();
            }

            WindowEvent::MouseWheel { delta, .. } => {
                let k = self.input_scale(&window);
                let delta = match delta {
                    MouseScrollDelta::PixelDelta(p) => MouseScrollDelta::PixelDelta(
                        winit::dpi::PhysicalPosition::new(p.x * k as f64, p.y * k as f64),
                    ),
                    other => other,
                };
                if crate::runner_common::on_mouse_wheel(&mut self.rt, delta) {
                    self.request_redraw();
                }
            }

            WindowEvent::MouseInput { state, button, .. } => {
                let mapped = match button {
                    MouseButton::Left => PointerButton::Primary,
                    MouseButton::Right => PointerButton::Secondary,
                    MouseButton::Middle => PointerButton::Tertiary,
                    // Forward/Back/other buttons are not dispatched by the runtime.
                    _ => return,
                };
                let pos = self.rt.mouse_position();

                match state {
                    ElementState::Pressed => {
                        self.rt.handle_pointer_press(pos, mapped);

                        if matches!(mapped, PointerButton::Tertiary)
                            && let Some(f) = &self.rt.frame_cache
                            && let Some(cid) = self.rt.capture_id
                            && let Some(hit) = f.hit_regions.iter().find(|h| h.id == cid)
                            && self.rt.sched.focused == Some(hit.id)
                            && self.is_editable_textfield(hit.id)
                        {
                            self.request_paste_async();
                        }

                        self.request_redraw();
                    }

                    ElementState::Released => {
                        self.rt.handle_pointer_release(pos, mapped);
                        self.request_redraw();
                    }
                }
            }

            WindowEvent::Touch(mut t) => {
                let scale = self.rt.scale;
                let k = self.input_scale(&window) as f64;
                t.location.x *= k;
                t.location.y *= k;
                if t.phase == TouchPhase::Started {
                    let pos_px = (t.location.x as f32, t.location.y as f32);
                    self.touch_gestures
                        .touch_started(&mut self.rt, t.id, pos_px);
                    crate::runner_common::sync_touch_points(&mut self.rt, &self.touch_gestures);
                    self.request_redraw();
                } else {
                    let r = crate::runner_common::handle_touch_raw(
                        &mut self.rt,
                        &mut self.touch_gestures,
                        &t,
                        scale,
                    );
                    let mut dirty = r.dirty;
                    if let Some((delta_scale, center)) = r.pinch {
                        if self.dispatch_action(
                            &window,
                            repose_core::shortcuts::Action::Gesture(
                                repose_core::shortcuts::Gesture::PinchWithCenter {
                                    delta_scale,
                                    center,
                                },
                            ),
                        ) {
                            dirty = true;
                        }
                    }
                    if let Some((delta, center)) = r.pan {
                        if self.dispatch_action(
                            &window,
                            repose_core::shortcuts::Action::Gesture(
                                repose_core::shortcuts::Gesture::Pan { delta, center },
                            ),
                        ) {
                            dirty = true;
                        }
                    }
                    if let Some((delta_rotation, center)) = r.rotation {
                        if self.dispatch_action(
                            &window,
                            repose_core::shortcuts::Action::Gesture(
                                repose_core::shortcuts::Gesture::Rotate {
                                    delta_rotation,
                                    center,
                                },
                            ),
                        ) {
                            dirty = true;
                        }
                    }
                    if let Some(right) = r.swipe_right {
                        let g = if right {
                            repose_core::shortcuts::Gesture::SwipeRight
                        } else {
                            repose_core::shortcuts::Gesture::SwipeLeft
                        };
                        if self.dispatch_action(&window, repose_core::shortcuts::Action::Gesture(g))
                        {
                            dirty = true;
                        }
                    }
                    if dirty {
                        self.request_redraw();
                    }
                }
            }

            WindowEvent::KeyboardInput {
                event: key_event, ..
            } => {
                if crate::runner_common::on_keyboard_input(
                    &mut self.rt,
                    &key_event,
                    &mut self.inspector,
                ) {
                    self.request_redraw();
                    return;
                }

                if key_event.state == ElementState::Pressed
                    && !key_event.repeat
                    && self
                        .rt
                        .shortcuts
                        .resolve_action(&repose_core::shortcuts::KeyChord::new(
                            rc::map_key(key_event.physical_key, &self.rt.modifiers),
                            self.rt.modifiers,
                        ))
                        == Some(repose_core::shortcuts::Action::Paste)
                    && self
                        .rt
                        .sched
                        .focused
                        .is_some_and(|id| self.is_editable_textfield(id))
                    && self.request_paste_async()
                {
                    self.request_redraw();
                    return;
                }

                if key_event.state == ElementState::Pressed
                    && !key_event.repeat
                    && (rc::is_back_key(&key_event) || rc::is_escape_key(&key_event))
                {
                    if self.rt.overlay.handle_back() {
                        self.request_redraw();
                        return;
                    }
                    use repose_navigation::back;
                    if back::handle() {
                        self.request_redraw();
                        return;
                    }
                    if rc::is_back_key(&key_event) {
                        el.exit();
                        return;
                    }
                }
            }

            WindowEvent::Ime(ime) => {
                crate::runner_common::on_ime(&mut self.rt, &ime);
            }

            WindowEvent::RedrawRequested => {
                crate::run_pre_redraw(&self.render);

                if self.backend_lifecycle.borrow().state() != BackendState::Ready {
                    return;
                }

                let surface_missing = self
                    .backend
                    .borrow()
                    .as_ref()
                    .is_some_and(|backend| backend.surface.is_none());
                if surface_missing {
                    self.recover_missing_surface();
                    return;
                }

                let device_lost = self
                    .backend
                    .borrow()
                    .as_ref()
                    .and_then(|b| b.take_device_lost());
                if let Some(reason) = device_lost {
                    log::error!("GPU device lost, rebuilding backend: {reason}");
                    let window = self.window.clone();
                    *self.backend.borrow_mut() = None;
                    self.viewport_key = None;
                    self.rt.frame_cache = None;
                    if let Some(window) = window {
                        self.start_backend(window);
                    }
                    return;
                }

                let now = web_time::Instant::now();
                let compose_requested = repose_core::frame_clock::peek_frame_request();
                let should_compose = compose_requested || self.options.continuous_redraw;
                let has_frame = self.rt.frame_cache.is_some();
                if (should_compose || has_frame || repose_core::frame_clock::peek_present_request())
                    && !self.frame_pacer.due(now)
                {
                    self.redraw_deferred = true;
                    if let Some(deadline) = self.frame_pacer.deadline(now) {
                        el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(deadline));
                    }
                    return;
                }
                self.redraw_deferred = false;
                let compose_needed = take_frame_request();
                log::info!("web redraw diag: compose_needed={compose_needed}");

                if !self.options.continuous_redraw && !compose_needed {
                    self.drain_render_commands();
                    let presented = if let (Some(backend), Some(frame)) = (
                        self.backend.borrow_mut().as_mut(),
                        self.rt.frame_cache.as_ref(),
                    ) {
                        let scale = self.rt.scale;
                        let inspector_active = self
                            .inspector
                            .as_ref()
                            .is_some_and(|inspector| inspector.hud.inspector_enabled);
                        let _dnd_guard = self.rt.dnd_context.enter();
                        let drag_active = repose_core::dnd::is_dragging();
                        let external_hover = self.external_hover.get() > 0;
                        let mut overlay = (inspector_active || drag_active || external_hover)
                            .then(|| frame.scene.clone());
                        if let Some(scene) = &mut overlay {
                            if let Some(inspector) = &mut self.inspector {
                                inspector.frame(scene, &frame.hit_regions);
                            }
                            repose_core::dnd::overlay_drag_indicator(
                                scene,
                                self.rt.mouse_pos_px,
                                external_hover,
                            );
                        }
                        let _ = take_present_request();
                        let generation = repose_ui::last_layout_stats().scene_generation;
                        let generation = if overlay.is_some() {
                            generation.wrapping_add(backend.frame_index())
                        } else {
                            generation
                        };
                        backend.set_scene_generation(generation);
                        Some(backend.frame(
                            overlay.as_ref().unwrap_or(&frame.scene),
                            GlyphRasterConfig {
                                px: Px(18.0 * scale),
                            },
                        ))
                    } else {
                        None
                    };
                    if let Some(presented) = presented {
                        if presented {
                            self.frame_pacer.rendered(web_time::Instant::now());
                        }
                        self.handle_frame_result(presented);
                    }
                    return;
                }

                self.rt.tick_overlays();
                repose_core::animation_driver::tick();
                self.sync_size_from_window(&window);
                self.drain_render_commands();

                if self.backend.borrow().is_none() {
                    return;
                }

                let scale = self.rt.scale;
                let output = self.rt.frame(&mut self.root, &self.render);
                self.drain_render_commands();
                self.apply_frame_cursor(&window, &output.platform.cursor);
                self.apply_frame_cursor_grab(&window, output.platform.cursor_grab);
                self.sync_text_agent(&window, &output.platform);

                let frame = output.into_shared_frame();
                let snackbar_rects: Vec<_> = frame
                    .scene
                    .nodes
                    .iter()
                    .filter_map(|n| match n {
                        repose_core::SceneNode::Text { text, rect, .. }
                            if text.as_ref() == "Shortcut saved" =>
                        {
                            Some(*rect)
                        }
                        _ => None,
                    })
                    .collect();
                if !snackbar_rects.is_empty() {
                    let nearby: Vec<_> = frame
                        .scene
                        .nodes
                        .iter()
                        .filter(|n| match n {
                            repose_core::SceneNode::BeginLayer { rect, .. }
                            | repose_core::SceneNode::Rect { rect, .. } => rect.y > 800.0,
                            _ => false,
                        })
                        .take(12)
                        .collect();
                    log::info!("snackbar in scene diag: {snackbar_rects:?} nearby={nearby:?}");
                }
                self.rt.after_compose_shared(frame.clone(), scale);
                let inspector_active = self
                    .inspector
                    .as_ref()
                    .is_some_and(|inspector| inspector.hud.inspector_enabled);
                let _dnd_guard = self.rt.dnd_context.enter();
                let drag_active = repose_core::dnd::is_dragging();
                let external_hover = self.external_hover.get() > 0;
                let mut overlay = (inspector_active || drag_active || external_hover)
                    .then(|| frame.scene.clone());
                if let Some(scene) = &mut overlay {
                    if let Some(inspector) = &mut self.inspector {
                        inspector.frame(scene, &frame.hit_regions);
                    }
                    repose_core::dnd::overlay_drag_indicator(
                        scene,
                        self.rt.mouse_pos_px,
                        external_hover,
                    );
                }
                let _ = take_present_request();
                if let Some(backend) = self.backend.borrow_mut().as_mut() {
                    let generation = repose_ui::last_layout_stats().scene_generation;
                    let generation = if overlay.is_some() {
                        generation.wrapping_add(backend.frame_index())
                    } else {
                        generation
                    };
                    backend.set_scene_generation(generation);
                }
                let presented = if let Some(backend) = self.backend.borrow_mut().as_mut() {
                    backend.frame(
                        overlay.as_ref().unwrap_or(&frame.scene),
                        GlyphRasterConfig {
                            px: Px(18.0 * scale),
                        },
                    )
                } else {
                    false
                };

                self.rt.cache_frame(frame);
                if presented {
                    self.frame_pacer.rendered(web_time::Instant::now());
                }
                self.handle_frame_result(presented);
                self.sync_focus_generation();
            }

            _ => {}
        }
        self.sync_focus_generation();
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let _event_scope = repose_app::lifecycle::enter_dispatchers(self.rt.event_dispatchers());
        let pending = std::mem::take(&mut *self.pending_deeplinks.borrow_mut());
        for data in pending {
            self.rt.push_deeplink(data);
        }
        self.rt.process_deeplinks();
        self.rt.process_lifecycle();
        self.poll_visibility_lifecycle();
        let hidden = web_sys::window()
            .and_then(|w| w.document())
            .is_some_and(|d| d.hidden())
            || self.occluded;
        if hidden {
            el.set_control_flow(winit::event_loop::ControlFlow::Wait);
            return;
        }
        let gamepad_events = self.gamepads.poll();
        if !gamepad_events.is_empty() {
            for event in &gamepad_events {
                self.rt.handle_gamepad(event);
            }
            self.request_redraw();
        }
        if !self.rt.take_rumble_requests().is_empty() {
            log::warn!("gamepad: rumble not supported on web");
        }
        if repose_text::take_fallback_dirty() {
            self.request_redraw();
        }
        let redraw_deferred = self.redraw_deferred;

        let backend_state = self.backend_lifecycle.borrow().state();
        match backend_state {
            BackendState::Pending | BackendState::Unavailable => {
                el.set_control_flow(winit::event_loop::ControlFlow::Wait);
                return;
            }
            BackendState::Failed => {
                let now = web_time::Instant::now();
                if let Some(retry_at) = self.backend_retry_at.get()
                    && now >= retry_at
                    && let Some(window) = self.window.clone()
                {
                    self.start_backend(window);
                } else if let Some(retry_at) = self.backend_retry_at.get() {
                    el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(retry_at));
                }
                if self.window.is_none() {
                    self.backend_retry_at.set(None);
                }
                return;
            }
            BackendState::Ready => {}
        }

        if self.surface_retry_pending {
            let now = web_time::Instant::now();
            if let Some(retry_at) = self.surface_retry_at
                && now < retry_at
            {
                el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(retry_at));
                return;
            }
            if self.backend.borrow().is_none() {
                self.surface_retry_pending = false;
                self.surface_retry_at = None;
                return;
            }
            if !self.recover_missing_surface() {
                if let Some(retry_at) = self.surface_retry_at {
                    el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(retry_at));
                }
                return;
            }
        }

        if self.present_retry_pending {
            let now = web_time::Instant::now();
            if let Some(retry_at) = self.present_retry_at
                && now < retry_at
            {
                el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(retry_at));
                return;
            }
            self.present_retry_pending = false;
            self.present_retry_at = None;
            request_frame();
            if self.frame_pacer.due(now) {
                rc::request_redraw(&self.window);
            } else if let Some(deadline) = self.frame_pacer.deadline(now) {
                el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(deadline));
                return;
            }
        }
        if redraw_deferred {
            let now = web_time::Instant::now();
            if self.frame_pacer.due(now) {
                self.redraw_deferred = false;
                rc::request_redraw(&self.window);
            } else if let Some(deadline) = self.frame_pacer.deadline(now) {
                el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(deadline));
            } else {
                self.redraw_deferred = false;
                rc::request_redraw(&self.window);
            }
            return;
        }

        let now = web_time::Instant::now();
        let wakeup_due = self.rt.is_wakeup_due(now);
        if wakeup_due {
            request_frame();
            rc::request_redraw(&self.window);
            return;
        }
        let compose_requested = repose_core::frame_clock::peek_frame_request();
        let animating = repose_core::animation_driver::is_active();
        let should_compose = compose_requested || self.options.continuous_redraw || animating;
        let wakeup_deadline = self
            .rt
            .next_wakeup_deadline()
            .filter(|deadline| *deadline > now);
        if should_compose {
            log::info!(
                "web about_to_wait diag: compose_requested={compose_requested} animating={animating} due={}",
                self.frame_pacer.due(now)
            );
            if self.frame_pacer.due(now) {
                if animating && !compose_requested {
                    // RedrawRequested only composes on a frame request; without
                    // this, an active animation would spin on the present path.
                    request_frame();
                }
                rc::request_redraw(&self.window);
            } else if let Some(deadline) = self
                .frame_pacer
                .deadline(now)
                .into_iter()
                .chain(wakeup_deadline)
                .min()
            {
                el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(deadline));
            }
            return;
        }

        if repose_core::frame_clock::peek_present_request() && self.rt.frame_cache.is_some() {
            if self.frame_pacer.due(now) {
                rc::request_redraw(&self.window);
            } else if let Some(deadline) = self
                .frame_pacer
                .deadline(now)
                .into_iter()
                .chain(wakeup_deadline)
                .min()
            {
                el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(deadline));
            }
            return;
        }

        match wakeup_deadline {
            Some(deadline) => {
                el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(deadline));
            }
            None => el.set_control_flow(winit::event_loop::ControlFlow::Wait),
        }
    }
}
