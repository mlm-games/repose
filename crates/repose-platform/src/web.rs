//! Web runner (wasm32) using winit + repose-render-wgpu (async init).
use crate::common as rc;

use crate::render::RenderContext;
use crate::*;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::DragEvent;

use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;

use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::platform::web::{EventLoopExtWebSys, WindowAttributesExtWebSys, WindowExtWebSys};
use winit::window::{ImePurpose, Window};

use repose_app::ReposeRuntime;

enum ClipboardAction {
    PasteText(String),
}

enum ExternalDropAction {
    DroppedFiles {
        names: Vec<String>,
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
            continuous_redraw: true,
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
    repose_text::ensure_web_fallback_initialized();

    repose_core::animation::set_clock(Box::new(repose_core::animation::SystemClock));

    // Deeplink from page URL on startup.
    if let Some(w) = web_sys::window() {
        if let Ok(hash) = w.location().hash() {
            let hash = hash.trim_start_matches('#');
            if !hash.is_empty() {
                crate::push_deeplink(hash.as_bytes().to_vec());
            }
        }
    }

    let event_loop = EventLoop::new().map_err(|e| JsValue::from_str(&format!("{e:?}")))?;
    let mut app = App::new(Box::new(root), options);

    // Listen for hash changes
    if let Some(w) = web_sys::window() {
        let location = w.location();
        let cb = Closure::wrap(Box::new(move || {
            if let Ok(hash) = location.hash() {
                let hash = hash.trim_start_matches('#');
                if !hash.is_empty() {
                    crate::push_deeplink(hash.as_bytes().to_vec());
                }
            }
        }) as Box<dyn FnMut()>);
        w.set_onhashchange(Some(cb.as_ref().unchecked_ref()));
        app.deeplink_listener = Some(WebDeeplinkListener { _hash_change: cb });
    }

    event_loop.spawn_app(app);
    Ok(())
}

struct WebDropListeners {
    _drag_over: Closure<dyn FnMut(DragEvent)>,
    _drop: Closure<dyn FnMut(DragEvent)>,
    /// Suppresses the browser context menu on the canvas so right-click reaches
    /// app code as `PointerButton::Secondary`.
    _context_menu: Closure<dyn FnMut(web_sys::MouseEvent)>,
    /// Suppresses browser middle-click autoscroll on the canvas.
    _middle_down: Closure<dyn FnMut(web_sys::MouseEvent)>,
}

struct WebDeeplinkListener {
    _hash_change: Closure<dyn FnMut()>,
}

struct App {
    root: Box<dyn FnMut(&mut Scheduler, &RenderContext) -> View>,
    options: WebOptions,

    window: Option<Arc<Window>>,
    backend: Rc<RefCell<Option<repose_render_wgpu::WgpuBackend>>>,

    rt: ReposeRuntime,
    render: RenderContext,

    inspector: Option<repose_devtools::Inspector>,

    // Shared touch-scroll / pinch / swipe gesture state
    touch_gestures: rc::TouchGestureState,

    // clipboard async results
    clipboard_actions: Rc<RefCell<Vec<ClipboardAction>>>,

    external_drop_actions: Rc<RefCell<Vec<ExternalDropAction>>>,

    // keep DOM listener closures alive
    drop_listeners: Option<WebDropListeners>,
    deeplink_listener: Option<WebDeeplinkListener>,

    last_redraw: web_time::Instant,

    compose_requested: Cell<bool>,
}

impl App {
    fn poll_visibility_lifecycle(&self) {
        let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        let hidden = doc.hidden();
        let want = if hidden {
            repose_app::lifecycle::AppLifecycle::Background
        } else {
            repose_app::lifecycle::AppLifecycle::Foreground
        };
        if repose_app::lifecycle::current_lifecycle() != Some(want) {
            repose_app::lifecycle::push_lifecycle(want);
        }
    }

    fn new(
        root: Box<dyn FnMut(&mut Scheduler, &RenderContext) -> View>,
        options: WebOptions,
    ) -> Self {
        Self {
            root,
            options,
            window: None,
            backend: Rc::new(RefCell::new(None)),
            rt: ReposeRuntime::new(),

            render: RenderContext::new(),

            inspector: None, //  Some(repose_devtools::Inspector::new()),// Incomplete / doesn't work, so better disable it

            touch_gestures: rc::TouchGestureState::default(),

            clipboard_actions: Rc::new(RefCell::new(Vec::new())),

            external_drop_actions: Rc::new(RefCell::new(Vec::new())),
            drop_listeners: None,
            deeplink_listener: None,

            last_redraw: web_time::Instant::now(),

            compose_requested: Cell::new(false),
        }
    }

    fn request_redraw(&self) {
        self.compose_requested.set(true);
        repose_core::request_frame();
        rc::request_redraw(&self.window);
    }

    fn request_present_only(&self) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// Canvas box in CSS pixels — the space DOM `offsetX`/`clientX` report.
    fn canvas_css_box(&self, window: &Window) -> Option<(f32, f32)> {
        let rect = window.canvas()?.get_bounding_client_rect();
        (rect.width() > 0.0 && rect.height() > 0.0)
            .then_some((rect.width() as f32, rect.height() as f32))
    }

    /// Device pixels per CSS pixel for this canvas, measured from the
    /// physical inner size over the canvas CSS box. `devicePixelRatio` and
    /// the device-pixel content box behind `inner_size()` come from
    /// different DOM queries and can disagree (headless DSF mismatches,
    /// browser zoom, Android Gecko); `inner_size()` decides where the
    /// framebuffer and therefore the scene lands, so the density is
    /// measured from it and `devicePixelRatio` is only a fallback for when
    /// no canvas box can be read.
    fn scale(&self, window: &Window) -> f32 {
        let reported = window.scale_factor() as f32;
        let size = window.inner_size();
        match self.canvas_css_box(window) {
            Some((css_width, _)) if size.width > 0 => size.width as f32 / css_width,
            _ => reported,
        }
    }

    /// Factor converting winit pointer coordinates into layout pixels.
    ///
    /// winit scales DOM offsets by `devicePixelRatio`, which is not the
    /// scale the viewport was laid out at, so the correction the density
    /// already encodes is applied to every incoming position. Exactly 1.0
    /// wherever the two sources agree.
    fn input_scale(&self, window: &Window) -> f32 {
        let reported = window.scale_factor() as f32;
        if reported > 0.0 && self.rt.scale > 0.0 && self.rt.sched.size.0 > 0 {
            self.rt.scale / reported
        } else {
            1.0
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
            Some(repose_core::CursorIcon::Custom(img)) => {
                match Self::custom_cursor_css(img) {
                    Some(url) => url,
                    None => "default".to_string(),
                }
            }
            other => other.as_ref().map(rc::cursor_css).unwrap_or("default").to_string(),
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
    /// unavailable — callers fall back to the default arrow.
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
        let (dw, dh) = ((w as f32 * scale).round().max(1.0) as u32, (h as f32 * scale).round().max(1.0) as u32);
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
            (img.hotspot[0] as f32 * scale).round().clamp(0.0, dw.saturating_sub(1) as f32) as u32,
            (img.hotspot[1] as f32 * scale).round().clamp(0.0, dh.saturating_sub(1) as f32) as u32,
        );
        let mut png = Vec::new();
        {
            use image::ImageEncoder as _;
            let enc = image::codecs::png::PngEncoder::new(&mut png);
            enc.write_image(&px, dw, dh, image::ExtendedColorType::Rgba8)
                .ok()?;
        }
        let b64 = Self::image_base64_encode(&png);
        Some(format!("url(data:image/png;base64,{b64}) {hx} {hy}, default"))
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

    fn is_textfield(&self, id: u64) -> bool {
        rc::is_textfield_in_frame(&self.rt.frame_cache, id)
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
        let current = window.inner_size();
        if current.width != desired.width || current.height != desired.height {
            let _ = window.request_inner_size(desired);
        }
    }

    fn sync_size_from_window(&mut self, window: &Window) {
        let s = window.inner_size();
        let sf = window.scale_factor() as f32;
        if (s.width, s.height) != self.rt.sched.size {
            let mut backend = self.backend.borrow_mut();
            rc::sync_viewport(&mut self.rt, &mut *backend, s, sf);
        }
    }

    fn copy_to_clipboard_async(&self, text: String) {
        spawn_local(async move {
            if let Ok(cb) = clipawl::Clipboard::new() {
                let _ = cb.write(&text).await;
            }
        });
    }

    fn request_paste_async(&self) {
        let actions = self.clipboard_actions.clone();
        let win = self.window.clone();

        spawn_local(async move {
            if let Ok(cb) = clipawl::Clipboard::new() {
                if let Ok(t) = cb.read().await {
                    actions.borrow_mut().push(ClipboardAction::PasteText(t));
                    if let Some(w) = win.as_ref() {
                        w.request_redraw();
                    }
                }
            }
        });
    }

    fn apply_clipboard_actions(&mut self, window: &Window) {
        if self.clipboard_actions.borrow().is_empty() {
            return;
        }
        let actions = std::mem::take(&mut *self.clipboard_actions.borrow_mut());

        for a in actions {
            match a {
                ClipboardAction::PasteText(txt) => {
                    self.rt.insert_text_into_focused(&txt);
                }
            }
        }
    }

    fn dispatch_action(&mut self, window: &Window, action: repose_core::shortcuts::Action) -> bool {
        if self.rt.dispatch_action(action.clone()) {
            rc::set_ime_for_textfield(
                window,
                self.rt
                    .sched
                    .focused
                    .map_or(false, |id| self.rt.is_textfield(id)),
            );
            return true;
        }

        // Web clipboard read is async, so Paste needs a platform fallback
        if matches!(action, repose_core::shortcuts::Action::Paste) {
            self.request_paste_async();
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
        repose_render_wgpu::apply_render_commands(backend, cmds);
    }
    fn dispatch_dropped_files(&mut self, window: &Window, names: Vec<String>, pos_px: (f32, f32)) {
        let Some(f) = &self.rt.frame_cache else {
            return;
        };

        let pos = Vec2 {
            x: pos_px.0,
            y: pos_px.1,
        };

        let files = names
            .into_iter()
            .map(|name| repose_core::dnd::DroppedFile { name, path: None })
            .collect::<Vec<_>>();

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

    fn apply_external_drop_actions(&mut self, window: &Window) {
        if self.external_drop_actions.borrow().is_empty() {
            return;
        }
        let actions = std::mem::take(&mut *self.external_drop_actions.borrow_mut());
        for a in actions {
            match a {
                ExternalDropAction::DroppedFiles { names, pos_px } => {
                    self.dispatch_dropped_files(window, names, pos_px);
                }
            }
        }
    }
}

impl ApplicationHandler<()> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let mut attrs = Window::default_attributes()
            .with_title("Repose (Web)")
            .with_inner_size(PhysicalSize::new(1280u32, 800u32))
            .with_prevent_default(self.options.prevent_default)
            .with_focusable(true);

        if let Some(id) = self.options.canvas_id.clone() {
            let Some(window_obj) = web_sys::window() else {
                log::error!("No window object for canvas lookup");
                return;
            };
            let Some(document) = window_obj.document() else {
                log::error!("No document for canvas lookup");
                return;
            };
            let Some(elem) = document.get_element_by_id(&id) else {
                log::error!("Canvas id '{id}' not found - falling back to auto-create");
                attrs = attrs.with_canvas(None).with_append(true);
                let window = match el.create_window(attrs) {
                    Ok(w) => Arc::new(w),
                    Err(e) => {
                        log::error!("create_window failed: {e:?}");
                        return;
                    }
                };
                self.inject_fullscreen_css_if_needed(&window);
                if let Some(canvas) = window.canvas() {
                    let _ = canvas.focus();
                }
                self.ensure_fullscreen_size(&window);
                self.sync_size_from_window(&window);
                self.window = Some(window.clone());
                let backend_cell = self.backend.clone();
                let window_for_async = window.clone();
                let msaa_samples = self.options.common.msaa_samples;
                let present_mode = self.options.common.present_mode;
                spawn_local(async move {
                    match repose_render_wgpu::WgpuBackend::new_async_with_options(
                        window_for_async.clone(),
                        msaa_samples,
                        present_mode,
                    )
                    .await
                    {
                        Ok(mut b) => {
                            let s = window_for_async.inner_size();
                            let sf = window_for_async.scale_factor() as f32;
                            b.configure_surface(s.width, s.height);
                            b.set_pixels_per_point(sf);
                            repose_render_wgpu::offscreen::set_shared_device(
                                b.device.clone(),
                                b.queue.clone(),
                            );
                            *backend_cell.borrow_mut() = Some(b);
                            window_for_async.request_redraw();
                            log::info!("WGPU backend initialized");
                        }
                        Err(e) => log::error!("WGPU init failed: {e:?}"),
                    }
                });
                repose_core::clipboard::set_clipboard_read_fn(Box::new(|| None));
                repose_core::clipboard::set_clipboard_fn(Box::new(|text| {
                    let text = text.to_string();
                    spawn_local(async move {
                        if let Ok(cb) = clipawl::Clipboard::new() {
                            let _ = cb.write(&text).await;
                        }
                    });
                }));
                self.request_redraw();
                return;
            };
            let Ok(canvas) = elem.dyn_into::<web_sys::HtmlCanvasElement>() else {
                log::error!("Element id '{id}' is not a canvas - falling back");
                attrs = attrs.with_canvas(None).with_append(true);
                let window = match el.create_window(attrs) {
                    Ok(w) => Arc::new(w),
                    Err(e) => {
                        log::error!("create_window failed: {e:?}");
                        return;
                    }
                };
                self.window = Some(window.clone());
                self.request_redraw();
                return;
            };
            attrs = attrs.with_canvas(Some(canvas)).with_append(false);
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
        self.inject_fullscreen_css_if_needed(&window);

        if let Some(canvas) = window.canvas() {
            let _ = canvas.focus();
        }

        self.ensure_fullscreen_size(&window);
        self.sync_size_from_window(&window);

        self.window = Some(window.clone());

        if let Some(canvas) = window.canvas() {
            use wasm_bindgen::JsCast;

            let actions = self.external_drop_actions.clone();
            let win = self.window.clone();

            let drag_over = Closure::wrap(Box::new(move |e: DragEvent| {
                e.prevent_default(); // required to allow drop
                if let Some(dt) = e.data_transfer() {
                    dt.set_drop_effect("copy");
                }
            }) as Box<dyn FnMut(_)>);

            let actions2 = self.external_drop_actions.clone();
            let win2 = self.window.clone();

            let drop = Closure::wrap(Box::new(move |e: DragEvent| {
                e.prevent_default();
                let Some(dt) = e.data_transfer() else {
                    return;
                };
                let Some(list) = dt.files() else {
                    return;
                };

                let mut names = Vec::new();
                for i in 0..list.length() {
                    if let Some(f) = list.get(i) {
                        names.push(f.name());
                    }
                }

                let mut pos_px = (0.0f32, 0.0f32);
                if let Some(target) = e
                    .target()
                    .and_then(|t| t.dyn_into::<web_sys::HtmlCanvasElement>().ok())
                {
                    let rect = target.get_bounding_client_rect();
                    let x_css = e.client_x() as f64 - rect.left();
                    let y_css = e.client_y() as f64 - rect.top();
                    let dpr = web_sys::window()
                        .map(|w| w.device_pixel_ratio())
                        .unwrap_or(1.0);
                    pos_px = ((x_css * dpr) as f32, (y_css * dpr) as f32);
                }

                actions2
                    .borrow_mut()
                    .push(ExternalDropAction::DroppedFiles { names, pos_px });

                if let Some(w) = win2.as_ref() {
                    w.request_redraw();
                }
            }) as Box<dyn FnMut(_)>);

            let _ = canvas
                .add_event_listener_with_callback("dragover", drag_over.as_ref().unchecked_ref());
            let _ = canvas.add_event_listener_with_callback("drop", drop.as_ref().unchecked_ref());

            // Right-click: suppress the OS/browser context menu so
            // `PointerButton::Secondary` reaches app code.
            let context_menu = Closure::wrap(Box::new(move |e: web_sys::MouseEvent| {
                e.prevent_default();
            }) as Box<dyn FnMut(_)>);

            // Middle-click: suppress browser autoscroll.
            let middle_down = Closure::wrap(Box::new(move |e: web_sys::MouseEvent| {
                if e.button() == 1 {
                    e.prevent_default();
                }
            }) as Box<dyn FnMut(_)>);

            let _ = canvas.add_event_listener_with_callback(
                "contextmenu",
                context_menu.as_ref().unchecked_ref(),
            );
            let _ = canvas.add_event_listener_with_callback(
                "mousedown",
                middle_down.as_ref().unchecked_ref(),
            );

            self.drop_listeners = Some(WebDropListeners {
                _drag_over: drag_over,
                _drop: drop,
                _context_menu: context_menu,
                _middle_down: middle_down,
            });
        }

        let backend_cell = self.backend.clone();
        let window_for_async = window.clone();
        let msaa_samples = self.options.common.msaa_samples;
        let present_mode = self.options.common.present_mode;
        spawn_local(async move {
            match repose_render_wgpu::WgpuBackend::new_async_with_options(
                window_for_async.clone(),
                msaa_samples,
                present_mode,
            )
            .await
            {
                Ok(mut b) => {
                    let s = window_for_async.inner_size();
                    let sf = window_for_async.scale_factor() as f32;
                    b.configure_surface(s.width, s.height);
                    b.set_pixels_per_point(sf);
                    repose_render_wgpu::offscreen::set_shared_device(
                        b.device.clone(),
                        b.queue.clone(),
                    );
                    *backend_cell.borrow_mut() = Some(b);
                    window_for_async.request_redraw();
                    log::info!("WGPU backend initialized");
                }
                Err(e) => {
                    log::error!("WGPU init failed: {e:?}");
                }
            }
        });

        // Clipboard read is async on web; register a no-op and handle Paste in platform fallback
        repose_core::clipboard::set_clipboard_read_fn(Box::new(|| None));

        repose_core::clipboard::set_clipboard_fn(Box::new(|text| {
            let text = text.to_string();
            spawn_local(async move {
                if let Ok(cb) = clipawl::Clipboard::new() {
                    let _ = cb.write(&text).await;
                }
            });
        }));

        self.request_redraw();
    }

    fn window_event(
        &mut self,
        el: &ActiveEventLoop,
        _id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        let Some(window) = self.window.clone() else {
            return;
        };

        // Apply any async clipboard results (paste)
        self.apply_clipboard_actions(&window);
        self.apply_external_drop_actions(&window);

        match event {
            WindowEvent::CloseRequested => el.exit(),

            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.ensure_fullscreen_size(&window);
                self.sync_size_from_window(&window);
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
                let scale = self.rt.scale;
                if crate::runner_common::on_mouse_wheel(&mut self.rt, delta, scale) {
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
                match (mapped, state) {
                    (PointerButton::Primary, ElementState::Pressed) => {
                        self.rt.sched.mouse_primary = true;
                    }
                    (PointerButton::Primary, ElementState::Released) => {
                        self.rt.sched.mouse_primary = false;
                    }
                    (PointerButton::Secondary, ElementState::Pressed) => {
                        self.rt.sched.mouse_secondary = true;
                    }
                    (PointerButton::Secondary, ElementState::Released) => {
                        self.rt.sched.mouse_secondary = false;
                    }
                    (PointerButton::Tertiary, ElementState::Pressed) => {
                        self.rt.sched.mouse_middle = true;
                    }
                    (PointerButton::Tertiary, ElementState::Released) => {
                        self.rt.sched.mouse_middle = false;
                    }
                }

                let pos = Vec2 {
                    x: self.rt.mouse_pos_px.0,
                    y: self.rt.mouse_pos_px.1,
                };

                match state {
                    ElementState::Pressed => {
                        let press_result = self.rt.handle_pointer_press(pos, mapped);
                        // Platform-specific IME setup for focused textfields
                        if let Some(fid) = press_result.focused {
                            if let Some(f) = &self.rt.frame_cache
                                && let Some(hit) = f.hit_regions.iter().find(|h| h.id == fid)
                            {
                                rc::set_ime_for_textfield_ex(
                                    &window,
                                    self.is_textfield(fid),
                                    hit.keyboard_type.ime_purpose_hint(),
                                    hit.auto_correct.unwrap_or(true),
                                    hit.capitalization,
                                );
                            }
                        } else {
                            rc::set_ime_for_textfield(&window, false);
                        }

                        if matches!(mapped, PointerButton::Tertiary)
                            && let Some(f) = &self.rt.frame_cache
                            && let Some(cid) = self.rt.capture_id
                            && let Some(hit) = f.hit_regions.iter().find(|h| h.id == cid)
                            && self.is_textfield(hit.id)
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
                if t.phase == winit::event::TouchPhase::Started {
                    let pos_px = (t.location.x as f32, t.location.y as f32);
                    self.touch_gestures.contact_down(t.id, pos_px);
                    let focused = self
                        .touch_gestures
                        .touch_started(&mut self.rt, t.id, pos_px);
                    crate::runner_common::sync_touch_points(&mut self.rt, &self.touch_gestures);
                    if let Some(fid) = focused {
                        if self.is_textfield(fid) {
                            let (purpose, ac, cap) = self.rt.focused_keyboard_hints();
                            rc::set_ime_for_textfield_ex(&window, true, purpose, ac, cap);
                        } else {
                            rc::set_ime_for_textfield(&window, false);
                        }
                    } else {
                        rc::set_ime_for_textfield(&window, false);
                    }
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
            }

            WindowEvent::Ime(ime) => {
                crate::runner_common::on_ime(&mut self.rt, &ime);
            }

            WindowEvent::RedrawRequested => {
                crate::run_pre_redraw(&self.render);

                let compose_needed = self.compose_requested.replace(false);
                // Present-only: no compose needed, just present cached scene with updated textures
                if !self.options.continuous_redraw && !compose_needed {
                    self.drain_render_commands();
                    if let (Some(backend), Some(frame)) = (
                        self.backend.borrow_mut().as_mut(),
                        self.rt.frame_cache.as_ref(),
                    ) {
                        let scale = self.scale(&window);
                        let mut scene = frame.scene.clone();
                        if let Some(inspector) = &mut self.inspector {
                            inspector.frame(&mut scene);
                        }
                        repose_core::dnd::overlay_drag_indicator(
                            &mut scene,
                            self.rt.mouse_pos_px,
                            false,
                        );
                        backend.frame(
                            &scene,
                            GlyphRasterConfig {
                                px: Px(18.0 * scale),
                            },
                        );
                    } else if self.backend.borrow().is_none() {
                        window.request_redraw();
                    }
                    self.last_redraw = web_time::Instant::now();
                    return;
                }

                self.rt.tick_overlays();

                repose_core::animation_driver::tick();

                self.ensure_fullscreen_size(&window);
                self.sync_size_from_window(&window);

                self.drain_render_commands();

                if self.backend.borrow().is_none() {
                    window.request_redraw();
                    return;
                }

                let scale = self.scale(&window);

                let output = self.rt.frame(&mut self.root, &self.render);

                // Drain upload commands queued during compose before presenting
                self.drain_render_commands();

                if !output.wants_keyboard && self.rt.sched.focused.is_some() && self.rt.ime_preedit
                {
                    rc::set_ime_for_textfield(&window, false);
                    self.rt.ime_preedit = false;
                }

                self.apply_frame_cursor(&window, &output.platform.cursor);

                let frame = output.into_frame();

                if let Some(backend) = self.backend.borrow_mut().as_mut() {
                    let mut scene = frame.scene.clone();
                    if let Some(inspector) = &mut self.inspector {
                        inspector.frame(&mut scene);
                    }
                    repose_core::dnd::overlay_drag_indicator(
                        &mut scene,
                        self.rt.mouse_pos_px,
                        false,
                    );
                    backend.frame(
                        &scene,
                        GlyphRasterConfig {
                            px: Px(18.0 * scale),
                        },
                    );
                }

                self.rt.after_compose(&frame, scale);
                self.rt.cache_frame(frame);
                self.last_redraw = web_time::Instant::now();

                if self.options.continuous_redraw {
                    window.request_redraw();
                }
            }

            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        crate::process_deeplinks();
        crate::process_lifecycle();
        self.poll_visibility_lifecycle();
        if !self.rt.take_rumble_requests().is_empty() {
            log::warn!("gamepad: rumble not supported on web");
        }
        if repose_text::take_fallback_dirty() {
            self.request_redraw();
        }
        if !self.options.continuous_redraw {
            let frame_requested = take_frame_request();
            let present_requested = take_present_request();
            if frame_requested {
                self.request_redraw();
            } else if present_requested && self.rt.frame_cache.is_some() {
                self.request_present_only();
            } else if let Some(deadline) = self.rt.next_wakeup_deadline() {
                let now = web_time::Instant::now();
                if self.rt.is_wakeup_due(now) {
                    self.request_redraw();
                } else {
                    el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(deadline));
                    return;
                }
            } else if repose_core::animation_driver::is_active() {
                self.request_redraw();
            }
        }
    }
}
