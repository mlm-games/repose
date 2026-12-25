use repose_core::input::ImeEvent;

#[derive(Debug)]
pub(crate) enum CompositionEdit {
    Ime(ImeEvent),
    DeleteSurrounding { before: usize, after: usize },
}

/// Baseline of confirmed text for the DOM text agent's IME composition.
///
/// `ImeEvent::Update` replaces the runtime's whole composition, while
/// `ImeEvent::Commit` replaces it with the final committed text. Both need
/// their text relative to the confirmed text (minus the active preedit),
/// never a delta against the previous preedit.
#[derive(Default)]
pub(crate) struct Composition {
    baseline: String,
    preedit_sent: bool,
}

impl Composition {
    pub fn reset(&mut self) {
        self.baseline.clear();
        self.preedit_sent = false;
    }

    pub fn set_baseline(&mut self, text: &str) {
        self.baseline.clear();
        self.baseline.push_str(text);
    }

    pub fn baseline(&self) -> &str {
        &self.baseline
    }

    pub fn preedit_sent(&self) -> bool {
        self.preedit_sent
    }

    /// Diff a composing `input` event. `cursor` maps the preedit's byte offset
    /// and text to the runtime's byte range using the DOM selection.
    pub fn update(
        &mut self,
        value: &str,
        out: &mut Vec<CompositionEdit>,
        cursor: impl FnOnce(usize, &str) -> Option<(usize, usize)>,
    ) {
        let split = split_composition(value, &self.baseline);
        if split.removed_before > 0 {
            out.push(CompositionEdit::DeleteSurrounding {
                before: split.removed_before,
                after: 0,
            });
        }
        out.push(CompositionEdit::Ime(ImeEvent::Update {
            text: split.preedit.clone(),
            cursor: cursor(split.prefix, &split.preedit),
        }));
        self.preedit_sent = true;
        self.baseline = split.baseline;
    }

    /// Commit from a non-composing `input` event (Safari order), or from
    /// `compositionend` (Chrome order).
    pub fn commit(&mut self, value: &str, out: &mut Vec<CompositionEdit>) {
        let was_sent = self.preedit_sent;
        let commit = commit_from(value, &self.baseline);
        self.preedit_sent = false;
        self.baseline.clear();
        self.baseline.push_str(value);
        if !commit.is_empty() || was_sent {
            out.push(CompositionEdit::Ime(ImeEvent::Commit(commit)));
        }
    }
}

pub(crate) fn common_prefix_bytes(a: &str, b: &str) -> usize {
    let mut len = 0usize;
    let mut ac = a.chars();
    let mut bc = b.chars();
    loop {
        match (ac.next(), bc.next()) {
            (Some(x), Some(y)) if x == y => len += x.len_utf8(),
            _ => return len,
        }
    }
}

/// Common trailing bytes, capped so it cannot overlap a common prefix of
/// `prefix` bytes: what is left between them is what each side replaced.
pub(crate) fn common_suffix_bytes(a: &str, b: &str, prefix: usize) -> usize {
    let room = a.len().min(b.len()) - prefix;
    let mut len = 0usize;
    for (x, y) in a.chars().rev().zip(b.chars().rev()) {
        if x != y || len + x.len_utf8() > room {
            break;
        }
        len += x.len_utf8();
    }
    len
}

/// One IME composition update: the full preedit to show, where it starts in
/// the editor value, how much confirmed text was removed outside it, and the
/// baseline for the next update (confirmed prefix and tail, no preedit).
pub(crate) struct CompositionSplit {
    pub prefix: usize,
    pub preedit: String,
    pub removed_before: usize,
    pub baseline: String,
}

/// Diff an IME update against the confirmed baseline.
///
/// `baseline` is the editor value with the previous preedit excluded but the
/// field's untouched tail kept, so the tail stays a suffix instead of being
/// swallowed into the preedit. The runtime replaces its whole composition on
/// `ImeEvent::Update`, so `preedit` must always be the full preedit relative
/// to `baseline`, never a delta against the previous preedit.
pub(crate) fn split_composition(value: &str, baseline: &str) -> CompositionSplit {
    let prefix = common_prefix_bytes(value, baseline);
    let suffix = common_suffix_bytes(value, baseline, prefix);
    let end = value.len().saturating_sub(suffix).max(prefix);
    let removed = baseline.len().saturating_sub(prefix + suffix);
    let mut next_baseline = String::with_capacity(prefix + suffix);
    next_baseline.push_str(&value[..prefix]);
    next_baseline.push_str(&value[value.len() - suffix..]);
    CompositionSplit {
        prefix,
        preedit: value[prefix..end].to_string(),
        removed_before: removed,
        baseline: next_baseline,
    }
}

/// The text an IME composition committed: what `value` has between the common
/// prefix and the field's untouched tail.
pub(crate) fn commit_from(value: &str, mirror: &str) -> String {
    let prefix = common_prefix_bytes(value, mirror);
    let suffix = common_suffix_bytes(value, mirror, prefix);
    let end = value.len().saturating_sub(suffix).max(prefix);
    value[prefix..end].to_string()
}

#[cfg(test)]
mod ime_touch_tests {
    use super::*;
    use repose_core::runtime::SemNode;
    use repose_core::semantics::Role;
    use repose_core::{HitRegion, Rect};

    #[test]
    fn composition_updates_keep_the_tail_out_of_the_preedit() {
        let split = split_composition("abcXY def", "abc def");
        assert_eq!(split.prefix, 3);
        assert_eq!(split.preedit, "XY");
        assert_eq!(split.removed_before, 0);
        assert_eq!(split.baseline, "abc def");
        // A second composing update must still produce the full preedit,
        // because ImeEvent::Update replaces the entire previous preedit.
        let split = split_composition("abcXYZ def", &split.baseline);
        assert_eq!(split.preedit, "XYZ");
        assert_eq!(split.removed_before, 0);
        assert_eq!(split.baseline, "abc def");
        let split = split_composition("abXY", "abcdef");
        assert_eq!(split.preedit, "XY");
        assert_eq!(split.removed_before, 4, "the replaced selection is deleted");
        let split = split_composition("abcXYef", "abcPQRdef");
        assert_eq!(split.preedit, "XY");
        assert_eq!(split.removed_before, 4, "a removal outside the preedit");
    }

    #[test]
    fn a_commit_keeps_the_tail_out() {
        assert_eq!(commit_from("abcXYdef", "abcPQRdef"), "XY");
        assert_eq!(commit_from("abXY", "abcdef"), "XY");
    }

    #[test]
    fn composing_updates_and_commit_keep_the_confirmed_text() {
        let mut c = Composition::default();
        c.set_baseline("hello ");
        let mut out = Vec::new();
        c.update("hello w", &mut out, |_, _| None);
        assert!(matches!(
            out.as_slice(),
            [CompositionEdit::Ime(ImeEvent::Update { text, cursor: None })] if text == "w"
        ));
        assert_eq!(c.baseline(), "hello ");
        out.clear();
        c.update("hello wo", &mut out, |_, _| None);
        assert!(matches!(
            out.as_slice(),
            [CompositionEdit::Ime(ImeEvent::Update { text, cursor: None })] if text == "wo"
        ));
        out.clear();
        c.commit("hello world", &mut out);
        assert!(matches!(
            out.as_slice(),
            [CompositionEdit::Ime(ImeEvent::Commit(text))] if text == "world"
        ));
        assert_eq!(c.baseline(), "hello world");
        assert!(!c.preedit_sent());
    }

    #[test]
    fn composition_preserves_a_tail_after_the_caret() {
        let mut c = Composition::default();
        c.set_baseline("abc def");
        let mut out = Vec::new();
        c.update("abcX def", &mut out, |_, _| None);
        assert!(matches!(
            out.as_slice(),
            [CompositionEdit::Ime(ImeEvent::Update { text, cursor: None })] if text == "X"
        ));
        assert_eq!(c.baseline(), "abc def");
        out.clear();
        c.update("abcXY def", &mut out, |_, _| None);
        assert!(matches!(
            out.as_slice(),
            [CompositionEdit::Ime(ImeEvent::Update { text, cursor: None })] if text == "XY"
        ));
        out.clear();
        c.commit("abcXY def", &mut out);
        assert!(matches!(
            out.as_slice(),
            [CompositionEdit::Ime(ImeEvent::Commit(text))] if text == "XY"
        ));
    }

    #[test]
    fn composition_end_after_committing_input_is_silent() {
        let mut c = Composition::default();
        c.set_baseline("");
        let mut out = Vec::new();
        c.update("a", &mut out, |_, _| None);
        out.clear();
        c.commit("ab", &mut out);
        assert!(matches!(
            out.as_slice(),
            [CompositionEdit::Ime(ImeEvent::Commit(text))] if text == "ab"
        ));
        out.clear();
        c.commit("ab", &mut out);
        assert!(out.is_empty(), "compositionend must not commit twice");
    }

    #[test]
    fn force_only_on_text_input() {
        let field = HitRegion {
            id: 1,
            rect: Rect {
                x: 0.0,
                y: 0.0,
                w: 100.0,
                h: 40.0,
            },
            tf_enabled: true,
            tf_state_key: Some(1),
            ..Default::default()
        };
        let button = HitRegion {
            id: 2,
            rect: Rect {
                x: 0.0,
                y: 60.0,
                w: 100.0,
                h: 40.0,
            },
            ..Default::default()
        };
        let frame = Frame {
            scene: Default::default(),
            hit_regions: vec![field, button],
            semantics_nodes: vec![SemNode {
                id: 1,
                role: Role::TextField,
                ..Default::default()
            }],
            focus_chain: vec![1, 2],
        };

        assert!(touch_hits_text_input(&frame, Vec2 { x: 50.0, y: 20.0 }));
        assert!(!touch_hits_text_input(&frame, Vec2 { x: 50.0, y: 80.0 }));
        assert!(!touch_hits_text_input(&frame, Vec2 { x: 50.0, y: 200.0 }));
    }
}

#[allow(unused_imports)]
pub use repose_app::MultiTouchDelta;
pub use repose_app::TouchGestureState;

use repose_core::input::Modifiers;
use repose_core::runtime::Frame;
use repose_core::{RenderBackend, Vec2};

fn pack_fps(fps: Option<f32>) -> u32 {
    fps.filter(|fps| fps.is_finite() && *fps > 0.0)
        .map(|fps| fps.to_bits().max(1))
        .unwrap_or(0)
}

fn unpack_fps(bits: u32) -> Option<f32> {
    (bits != 0).then(|| f32::from_bits(bits))
}

pub(crate) struct FramePacer {
    last_render: Option<web_time::Instant>,
    /// Zero means no cap. A rate can be changed at runtime, which a host whose
    /// guest core picks its own frame rate needs.
    max_fps: std::sync::atomic::AtomicU32,
}

impl FramePacer {
    pub(crate) fn new(max_fps: Option<f32>) -> Self {
        Self {
            last_render: None,
            max_fps: std::sync::atomic::AtomicU32::new(pack_fps(max_fps)),
        }
    }

    pub(crate) fn max_fps(&self) -> Option<f32> {
        unpack_fps(self.max_fps.load(std::sync::atomic::Ordering::Relaxed))
    }

    pub(crate) fn set_max_fps(&self, max_fps: Option<f32>) {
        self.max_fps
            .store(pack_fps(max_fps), std::sync::atomic::Ordering::Relaxed);
    }

    pub(crate) fn due(&self, now: web_time::Instant) -> bool {
        self.deadline(now).is_none()
    }

    pub(crate) fn deadline(&self, now: web_time::Instant) -> Option<web_time::Instant> {
        let interval = {
            let fps = self.max_fps().filter(|fps| fps.is_finite() && *fps > 0.0)?;
            web_time::Duration::from_secs_f64((1.0 / f64::from(fps)).clamp(0.0, 1.0))
        };
        let deadline = self.last_render.map(|last| last + interval)?;
        (deadline > now).then_some(deadline)
    }

    pub(crate) fn rendered(&mut self, now: web_time::Instant) {
        self.last_render = Some(now);
    }

    #[cfg(all(not(target_os = "android"), not(target_arch = "wasm32")))]
    pub(crate) fn idle_due(&self, now: web_time::Instant, idle: web_time::Duration) -> bool {
        self.last_render
            .is_none_or(|last| now.saturating_duration_since(last) >= idle)
    }
}

#[cfg(not(target_arch = "wasm32"))]
enum ClipboardWrite {
    System(String),
    Primary(String),
}

#[cfg(not(target_arch = "wasm32"))]
struct ClipboardWriteState {
    next: u64,
    completed: u64,
}

#[cfg(not(target_arch = "wasm32"))]
struct ClipboardSync {
    state: std::sync::Mutex<ClipboardWriteState>,
    idle: std::sync::Condvar,
}

#[cfg(not(target_arch = "wasm32"))]
struct ClipboardWriter {
    sender: std::sync::mpsc::Sender<(u64, ClipboardWrite)>,
    sync: std::sync::Arc<ClipboardSync>,
}

#[cfg(not(target_arch = "wasm32"))]
impl ClipboardWriter {
    fn enqueue(&self, write: ClipboardWrite) {
        let failed = {
            let mut state = self
                .sync
                .state
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            state.next = state.next.wrapping_add(1);
            let sequence = state.next;
            if self.sender.send((sequence, write)).is_err() {
                state.completed = state.completed.max(sequence);
                true
            } else {
                false
            }
        };
        if failed {
            self.sync.idle.notify_all();
            log::warn!("clipboard writer is unavailable");
        }
    }

    fn wait(&self) {
        let mut state = self
            .sync
            .state
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        while state.completed < state.next {
            state = self
                .sync
                .idle
                .wait(state)
                .unwrap_or_else(|error| error.into_inner());
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl ClipboardSync {
    fn complete(&self, sequence: u64) {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        state.completed = state.completed.max(sequence);
        self.idle.notify_all();
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn clipboard_writes() -> &'static ClipboardWriter {
    static WRITES: std::sync::OnceLock<ClipboardWriter> = std::sync::OnceLock::new();
    WRITES.get_or_init(|| {
        let (sender, receiver) = std::sync::mpsc::channel();
        let sync = std::sync::Arc::new(ClipboardSync {
            state: std::sync::Mutex::new(ClipboardWriteState {
                next: 0,
                completed: 0,
            }),
            idle: std::sync::Condvar::new(),
        });
        let writer_sync = sync.clone();
        let _ = std::thread::Builder::new()
            .name("repose-clipboard-writes".into())
            .spawn(move || {
                let system_clipboard = match clipawl::Clipboard::new() {
                    Ok(clipboard) => Some(clipboard),
                    Err(error) => {
                        log::warn!("clipboard initialization failed: {error}");
                        None
                    }
                };
                let primary_clipboard = {
                    let mut opts = clipawl::ClipboardOptions::default();
                    opts.linux.selection = clipawl::LinuxSelection::Primary;
                    match clipawl::Clipboard::new_with_options(opts) {
                        Ok(clipboard) => Some(clipboard),
                        Err(error) => {
                            log::warn!("primary clipboard initialization failed: {error}");
                            None
                        }
                    }
                };
                for (sequence, write) in receiver {
                    match write {
                        ClipboardWrite::System(text) => {
                            if let Some(clipboard) = system_clipboard.as_ref()
                                && let Err(error) = pollster::block_on(clipboard.write(&text))
                            {
                                log::warn!("clipboard write failed: {error}");
                            }
                        }
                        ClipboardWrite::Primary(text) => {
                            if let Some(clipboard) = primary_clipboard.as_ref()
                                && let Err(error) = pollster::block_on(clipboard.write(&text))
                            {
                                log::warn!("primary selection write failed: {error}");
                            }
                        }
                    }
                    writer_sync.complete(sequence);
                }
            });
        ClipboardWriter { sender, sync }
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn flush_clipboard_writes() {
    clipboard_writes().wait();
}

pub(crate) fn request_redraw(window: &Option<std::sync::Arc<winit::window::Window>>) {
    if let Some(w) = window {
        w.request_redraw();
    }
}

/// Setup global clipboard read/write functions for desktop/android.
/// Returns the platform clipboard handle for primary-selection use.
#[cfg(not(target_arch = "wasm32"))]
pub fn setup_clipboard() -> Option<clipawl::Clipboard> {
    let cb = clipawl::Clipboard::new().ok();
    repose_core::clipboard::set_clipboard_read_fn(Box::new(|| {
        flush_clipboard_writes();
        clipawl::blocking::read().ok()
    }));
    repose_core::clipboard::set_clipboard_fn(Box::new(|text| {
        clipboard_writes().enqueue(ClipboardWrite::System(text.to_string()));
    }));
    repose_core::clipboard::set_primary_fn(Box::new(|text| {
        clipboard_writes().enqueue(ClipboardWrite::Primary(text.to_string()));
    }));
    repose_core::clipboard::set_clipboard_rich_read_fn(Box::new(|on_done| {
        flush_clipboard_writes();
        let mut rich = repose_core::clipboard::RichClipboard::default();
        if let Ok(text) = clipawl::blocking::read()
            && !text.is_empty()
        {
            rich.text = Some(text);
        }
        if let Ok(png) = clipawl::blocking::read_as("image/png")
            && !png.is_empty()
        {
            rich.png = Some(std::sync::Arc::from(png));
        }
        if let Ok(html) = clipawl::blocking::read_as("text/html")
            && !html.is_empty()
        {
            rich.html = String::from_utf8(html).ok();
        }
        on_done(if rich.is_empty() { None } else { Some(rich) });
    }));
    cb
}

/// Whether the OS/browser currently prefers a dark color scheme.
/// On web this tracks `prefers-color-scheme`; elsewhere `false` (apps
/// supply their own theme choice).
pub fn system_dark_mode() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        crate::web::system_dark_mode()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        false
    }
}

/// Whether the user prefers reduced motion (`prefers-reduced-motion` on web).
pub fn system_reduced_motion() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        crate::web::system_reduced_motion()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        false
    }
}

/// Register a handler called with `(dark, reduced_motion)` whenever the
/// system theme changes on web. No-op on other platforms.
pub fn set_system_theme_handler(handler: Box<dyn Fn(bool, bool) + 'static>) {
    #[cfg(target_arch = "wasm32")]
    crate::web::set_system_theme_handler(handler);
    #[cfg(not(target_arch = "wasm32"))]
    let _ = handler;
}

/// Keep the screen on while `on` is set (web wake lock). No-op elsewhere.
pub fn set_keep_screen_on(on: bool) {
    #[cfg(target_arch = "wasm32")]
    crate::web::set_keep_screen_on(on);
    #[cfg(not(target_arch = "wasm32"))]
    let _ = on;
}

/// Schedule `task` to run when the browser is idle (web). Dropped on
/// other platforms: prefetching there is left to the app's own scheduling.
#[cfg(target_arch = "wasm32")]
pub fn schedule_prefetch(task: impl FnOnce() + 'static) {
    crate::web::schedule_prefetch(task);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn schedule_prefetch(_task: impl FnOnce() + 'static) {}

/// Configure wgpu surface and scale for a window size change (shared).
///
/// `scale` is the host's pixels-per-point for the requested `size`. The
/// surface may end up smaller than requested — device texture limits force a
/// uniform downscale — and the runtime viewport has to adopt the size the
/// framebuffer actually got, or the scene is projected against one shape while
/// input is resolved against another. The density is rescaled by the same
/// factor so the logical (density-independent) viewport is unchanged.
///
/// Returns that factor. Input coordinates arrive in the host's device pixels,
/// which are `size` and not the clamped viewport, so every runner must scale
/// incoming positions by it. exactly 1.0 unless the clamp actually engaged.
pub fn sync_viewport(
    rt: &mut repose_app::ReposeRuntime,
    backend: &mut Option<repose_render_wgpu::WgpuBackend>,
    size: winit::dpi::PhysicalSize<u32>,
    scale: f32,
) -> f32 {
    let (width, height) = match backend.as_mut() {
        Some(b) => b.configure_surface(size.width, size.height),
        None => (size.width, size.height),
    };
    let fitted = if width == 0 || size.width == 0 {
        1.0
    } else {
        width as f32 / size.width as f32
    };

    rt.set_viewport_and_scale(width, height, scale * fitted);
    if let Some(b) = backend.as_mut() {
        b.set_pixels_per_point(scale * fitted);
    }
    fitted
}

/// Shared helper used by native platform runners to sync IME state for focused textfields.
#[cfg(not(target_arch = "wasm32"))]
#[allow(dead_code)]
pub fn sync_ime_for_focused(
    window: &winit::window::Window,
    rt: &repose_app::ReposeRuntime,
    frame: &repose_core::runtime::Frame,
) {
    if !rt.sched.window_focused {
        set_ime_for_textfield(window, false);
        return;
    }
    let Some(fid) = rt.sched.focused else {
        set_ime_for_textfield(window, false);
        return;
    };
    if !is_editable_textfield_hit(frame, fid) {
        set_ime_for_textfield(window, false);
        return;
    }
    let Some(hit) = frame.hit_regions.iter().find(|h| h.id == fid) else {
        set_ime_for_textfield(window, false);
        return;
    };
    set_ime_for_textfield_ex(
        window,
        true,
        hit.keyboard_type.ime_purpose_hint(),
        hit.auto_correct.unwrap_or(true),
        hit.capitalization,
    );
    #[cfg(all(not(target_os = "android"), not(target_arch = "wasm32")))]
    {
        let sf = window.scale_factor();
        window.set_ime_cursor_area(
            winit::dpi::LogicalPosition::new(hit.rect.x as f64 / sf, hit.rect.y as f64 / sf),
            winit::dpi::LogicalSize::new(hit.rect.w as f64 / sf, hit.rect.h as f64 / sf),
        );
    }
}

/// Whether a compose is needed based on dirty/frame/present flags.
// Used by `about_to_wait` in desktop/android/web.
#[allow(dead_code)]
pub fn needs_compose(
    dirty: bool,
    frame_requested: bool,
    present_requested: bool,
    has_frame: bool,
    continuous: bool,
    animation_active: bool,
    wakeup_due: bool,
) -> bool {
    continuous
        || dirty
        || frame_requested
        || (present_requested && has_frame)
        || animation_active
        || wakeup_due
}

#[allow(dead_code)]
pub(crate) fn is_textfield_in_frame(frame_cache: &Option<std::rc::Rc<Frame>>, id: u64) -> bool {
    repose_app::is_textfield_in_frame_cache(frame_cache, id)
}

/// Extracts file-drop payload and dispatch to the hit region's `on_drop`.
#[allow(dead_code)]
pub fn dispatch_file_drop(
    frame: &Frame,
    pos: Vec2,
    paths: Vec<std::path::PathBuf>,
    modifiers: Modifiers,
) -> bool {
    let mut files = Vec::new();
    for p in paths {
        let name = p
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("file")
            .to_string();
        files.push(repose_core::dnd::DroppedFile {
            name,
            path: Some(p),
            bytes: None,
            mime_type: None,
        });
    }
    let payload: repose_core::dnd::DragPayload =
        std::rc::Rc::new(repose_core::dnd::DroppedFiles { files });
    let Some(target_id) = repose_core::dnd::dnd_target_id_at(frame, pos) else {
        return false;
    };
    let Some(hit) = frame.hit_regions.iter().find(|h| h.id == target_id) else {
        return false;
    };
    let Some(cb) = &hit.on_drop else {
        return false;
    };
    cb(repose_core::dnd::DropEvent {
        source_id: 0,
        target_id,
        position: pos,
        modifiers,
        payload,
    });
    true
}

pub(crate) fn update_modifiers(modifiers: &mut Modifiers, state: &winit::keyboard::ModifiersState) {
    modifiers.shift = state.shift_key();
    modifiers.ctrl = state.control_key();
    modifiers.alt = state.alt_key();
    modifiers.meta = state.super_key();
    modifiers.command = if cfg!(target_os = "macos") {
        modifiers.meta
    } else {
        modifiers.ctrl
    };
}

pub(crate) fn is_editable_hit(hit: &repose_core::HitRegion) -> bool {
    hit.tf_enabled && !hit.tf_read_only && hit.tf_state_key.is_some()
}

pub(crate) fn editable_textfield_hit<'a>(
    hits: &'a [repose_core::HitRegion],
    semantics: &[repose_core::runtime::SemNode],
    id: u64,
) -> Option<&'a repose_core::HitRegion> {
    let hit = hits.iter().find(|hit| hit.id == id)?;
    (is_editable_hit(hit)
        && semantics
            .iter()
            .any(|node| node.id == id && node.role == repose_core::semantics::Role::TextField))
    .then_some(hit)
}

pub(crate) fn is_editable_textfield_hit(frame: &Frame, id: u64) -> bool {
    editable_textfield_hit(&frame.hit_regions, &frame.semantics_nodes, id).is_some()
}

pub(crate) fn has_ime_handler_hit(hits: &[repose_core::HitRegion], id: u64) -> bool {
    hits.iter()
        .any(|hit| hit.id == id && !hit.disabled && hit.on_ime.is_some())
}

pub(crate) fn has_ime_handler(frame: &Frame, id: u64) -> bool {
    has_ime_handler_hit(&frame.hit_regions, id)
}

/// Whether a touch at `pos` landed on an editable text field (or a custom IME
/// handler). After the user dismisses the soft keyboard, focus can stay on a
/// field; the touch-down IME sync must only force the keyboard back open when
/// the finger actually hits a field, so tapping elsewhere leaves it closed.
pub(crate) fn touch_hits_text_input(frame: &Frame, pos: Vec2) -> bool {
    repose_ui::hit_test_frame_regions(frame, pos)
        .into_iter()
        .any(|id| is_editable_textfield_hit(frame, id) || has_ime_handler(frame, id))
}

#[allow(dead_code)]
pub(crate) fn hit_index_by_id(frame: &Frame, id: u64) -> Option<usize> {
    repose_app::hit_index_by_id(frame, id)
}

pub(crate) fn is_back_key(event: &winit::event::KeyEvent) -> bool {
    event.logical_key == winit::keyboard::Key::Named(winit::keyboard::NamedKey::BrowserBack)
        || is_back_key_physical(event.physical_key)
}

pub(crate) fn is_back_key_physical(key: winit::keyboard::PhysicalKey) -> bool {
    if matches!(
        key,
        winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::BrowserBack)
    ) {
        return true;
    }
    #[cfg(target_os = "android")]
    if matches!(
        key,
        winit::keyboard::PhysicalKey::Unidentified(winit::keyboard::NativeKeyCode::Android(4))
    ) {
        return true;
    }
    false
}

pub(crate) fn is_escape_key(event: &winit::event::KeyEvent) -> bool {
    event.logical_key == winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape)
        || matches!(
            event.physical_key,
            winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::Escape)
        )
}

pub(crate) fn winit_key_to_repose(
    physical_key: winit::keyboard::PhysicalKey,
    pressed: bool,
    repeat: bool,
    mapped_key: &repose_core::input::Key,
    mods: &repose_core::input::Modifiers,
) -> repose_core::input::KeyEvent {
    let utf16 = match mapped_key {
        repose_core::input::Key::Character(c) => *c as u32,
        repose_core::input::Key::ShiftLeft | repose_core::input::Key::ShiftRight => 0,
        _ => 0,
    };
    repose_core::input::KeyEvent {
        key: mapped_key.clone(),
        modifiers: *mods,
        is_repeat: repeat,
        event_type: if pressed {
            repose_core::input::KeyEventType::Down
        } else {
            repose_core::input::KeyEventType::Up
        },
        utf16_code_point: utf16,
        physical: Some(crate::runner_common::map_physical_key(physical_key)),
    }
}

#[cfg(all(not(target_os = "android"), not(target_arch = "wasm32")))]
pub(crate) fn map_cursor(c: &repose_core::CursorIcon) -> winit::window::Cursor {
    use winit::window::{Cursor, CursorIcon as W};
    match c {
        repose_core::CursorIcon::Hidden => Cursor::Icon(W::Default),
        repose_core::CursorIcon::Default => Cursor::Icon(W::Default),
        repose_core::CursorIcon::Pointer => Cursor::Icon(W::Pointer),
        repose_core::CursorIcon::Text => Cursor::Icon(W::Text),
        repose_core::CursorIcon::EwResize => Cursor::Icon(W::EwResize),
        repose_core::CursorIcon::NsResize => Cursor::Icon(W::NsResize),
        repose_core::CursorIcon::NwseResize => Cursor::Icon(W::NwseResize),
        repose_core::CursorIcon::NeswResize => Cursor::Icon(W::NeswResize),
        repose_core::CursorIcon::Grab => Cursor::Icon(W::Grab),
        repose_core::CursorIcon::Grabbing => Cursor::Icon(W::Grabbing),
        repose_core::CursorIcon::Custom(_) => Cursor::Icon(W::Default),
    }
}

/// Whether the cursor suggestion hides the OS pointer (`Hidden`
/// carries no winit icon; the host must toggle visibility itself).
#[cfg(all(not(target_os = "android"), not(target_arch = "wasm32")))]
pub(crate) fn cursor_is_hidden(c: &repose_core::CursorIcon) -> bool {
    matches!(c, repose_core::CursorIcon::Hidden)
}

/// CSS cursor keyword for a [`CursorIcon`](repose_core::CursorIcon),
/// applied to the web canvas `style.cursor`. `Hidden` maps to `none`.
/// `Custom` has no keyword (data URLs handled separately); falls back
/// to `default` here so the match stays total.
#[cfg(target_arch = "wasm32")]
pub(crate) fn cursor_css(c: &repose_core::CursorIcon) -> &'static str {
    match c {
        repose_core::CursorIcon::Hidden => "none",
        repose_core::CursorIcon::Default => "default",
        repose_core::CursorIcon::Pointer => "pointer",
        repose_core::CursorIcon::Text => "text",
        repose_core::CursorIcon::EwResize => "ew-resize",
        repose_core::CursorIcon::NsResize => "ns-resize",
        repose_core::CursorIcon::NwseResize => "nwse-resize",
        repose_core::CursorIcon::NeswResize => "nesw-resize",
        repose_core::CursorIcon::Grab => "grab",
        repose_core::CursorIcon::Grabbing => "grabbing",
        repose_core::CursorIcon::Custom(_) => "default",
    }
}

// IME helpers.
#[cfg(all(not(target_os = "android"), not(target_arch = "wasm32")))]
pub fn map_ime_purpose(hint: repose_core::ImePurposeHint) -> winit::window::ImePurpose {
    match hint {
        repose_core::ImePurposeHint::Password => winit::window::ImePurpose::Password,
        _ => winit::window::ImePurpose::Normal,
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn set_ime_for_textfield(window: &winit::window::Window, is_textfield: bool) {
    set_ime_for_textfield_ex(
        window,
        is_textfield,
        repose_core::ImePurposeHint::Normal,
        true,
        repose_core::KeyboardCapitalization::Unspecified,
    );
}

#[cfg(not(target_arch = "wasm32"))]
pub fn set_ime_for_textfield_ex(
    window: &winit::window::Window,
    is_textfield: bool,
    _purpose: repose_core::ImePurposeHint,
    _auto_correct: bool,
    _capitalization: repose_core::KeyboardCapitalization,
) {
    if is_textfield {
        window.set_ime_allowed(true);
        #[cfg(all(not(target_os = "android"), not(target_arch = "wasm32")))]
        window.set_ime_purpose(map_ime_purpose(_purpose));
    } else {
        window.set_ime_allowed(false);
    }
}

/// Map a physical key to a Repose key. Letters are always lowercase (chord
/// matching keys off the modifier flags); digits and punctuation produce the
/// US-layout (most used) character the key would type, honoring `mods.shift`, so Shift+8
/// arrives as '*' and Shift+Equal as '+'.
pub(crate) fn map_key(
    key: winit::keyboard::PhysicalKey,
    mods: &repose_core::input::Modifiers,
) -> repose_core::input::Key {
    use repose_core::input::Key;
    use winit::keyboard::{KeyCode, PhysicalKey};

    let shifted = |a: char, b: char| Key::Character(if mods.shift { b } else { a });

    match key {
        PhysicalKey::Code(KeyCode::Enter) => Key::Enter,
        PhysicalKey::Code(KeyCode::Tab) => Key::Tab,
        PhysicalKey::Code(KeyCode::Backspace) => Key::Backspace,
        PhysicalKey::Code(KeyCode::Delete) => Key::Delete,
        PhysicalKey::Code(KeyCode::Insert) => Key::Insert,
        PhysicalKey::Code(KeyCode::Escape) | PhysicalKey::Code(KeyCode::BrowserBack) => Key::Escape,
        PhysicalKey::Code(KeyCode::ArrowLeft) => Key::ArrowLeft,
        PhysicalKey::Code(KeyCode::ArrowRight) => Key::ArrowRight,
        PhysicalKey::Code(KeyCode::ArrowUp) => Key::ArrowUp,
        PhysicalKey::Code(KeyCode::ArrowDown) => Key::ArrowDown,
        PhysicalKey::Code(KeyCode::Home) => Key::Home,
        PhysicalKey::Code(KeyCode::End) => Key::End,
        PhysicalKey::Code(KeyCode::PageUp) => Key::PageUp,
        PhysicalKey::Code(KeyCode::PageDown) => Key::PageDown,
        PhysicalKey::Code(KeyCode::Space) => Key::Space,
        PhysicalKey::Code(KeyCode::ShiftLeft) => Key::ShiftLeft,
        PhysicalKey::Code(KeyCode::ShiftRight) => Key::ShiftRight,
        PhysicalKey::Code(KeyCode::KeyA) => Key::Character('a'),
        PhysicalKey::Code(KeyCode::KeyB) => Key::Character('b'),
        PhysicalKey::Code(KeyCode::KeyC) => Key::Character('c'),
        PhysicalKey::Code(KeyCode::KeyD) => Key::Character('d'),
        PhysicalKey::Code(KeyCode::KeyE) => Key::Character('e'),
        PhysicalKey::Code(KeyCode::KeyF) => Key::Character('f'),
        PhysicalKey::Code(KeyCode::KeyG) => Key::Character('g'),
        PhysicalKey::Code(KeyCode::KeyH) => Key::Character('h'),
        PhysicalKey::Code(KeyCode::KeyI) => Key::Character('i'),
        PhysicalKey::Code(KeyCode::KeyJ) => Key::Character('j'),
        PhysicalKey::Code(KeyCode::KeyK) => Key::Character('k'),
        PhysicalKey::Code(KeyCode::KeyL) => Key::Character('l'),
        PhysicalKey::Code(KeyCode::KeyM) => Key::Character('m'),
        PhysicalKey::Code(KeyCode::KeyN) => Key::Character('n'),
        PhysicalKey::Code(KeyCode::KeyO) => Key::Character('o'),
        PhysicalKey::Code(KeyCode::KeyP) => Key::Character('p'),
        PhysicalKey::Code(KeyCode::KeyQ) => Key::Character('q'),
        PhysicalKey::Code(KeyCode::KeyR) => Key::Character('r'),
        PhysicalKey::Code(KeyCode::KeyS) => Key::Character('s'),
        PhysicalKey::Code(KeyCode::KeyT) => Key::Character('t'),
        PhysicalKey::Code(KeyCode::KeyU) => Key::Character('u'),
        PhysicalKey::Code(KeyCode::KeyV) => Key::Character('v'),
        PhysicalKey::Code(KeyCode::KeyW) => Key::Character('w'),
        PhysicalKey::Code(KeyCode::KeyX) => Key::Character('x'),
        PhysicalKey::Code(KeyCode::KeyY) => Key::Character('y'),
        PhysicalKey::Code(KeyCode::KeyZ) => Key::Character('z'),
        PhysicalKey::Code(KeyCode::Digit0) => shifted('0', ')'),
        PhysicalKey::Code(KeyCode::Digit1) => shifted('1', '!'),
        PhysicalKey::Code(KeyCode::Digit2) => shifted('2', '@'),
        PhysicalKey::Code(KeyCode::Digit3) => shifted('3', '#'),
        PhysicalKey::Code(KeyCode::Digit4) => shifted('4', '$'),
        PhysicalKey::Code(KeyCode::Digit5) => shifted('5', '%'),
        PhysicalKey::Code(KeyCode::Digit6) => shifted('6', '^'),
        PhysicalKey::Code(KeyCode::Digit7) => shifted('7', '&'),
        PhysicalKey::Code(KeyCode::Digit8) => shifted('8', '*'),
        PhysicalKey::Code(KeyCode::Digit9) => shifted('9', '('),
        PhysicalKey::Code(KeyCode::Minus) => shifted('-', '_'),
        PhysicalKey::Code(KeyCode::Equal) => shifted('=', '+'),
        PhysicalKey::Code(KeyCode::BracketLeft) => shifted('[', '{'),
        PhysicalKey::Code(KeyCode::BracketRight) => shifted(']', '}'),
        PhysicalKey::Code(KeyCode::Backslash) => shifted('\\', '|'),
        PhysicalKey::Code(KeyCode::Semicolon) => shifted(';', ':'),
        PhysicalKey::Code(KeyCode::Quote) => shifted('\'', '"'),
        PhysicalKey::Code(KeyCode::Comma) => shifted(',', '<'),
        PhysicalKey::Code(KeyCode::Period) => shifted('.', '>'),
        PhysicalKey::Code(KeyCode::Slash) => shifted('/', '?'),
        PhysicalKey::Code(KeyCode::Backquote) => shifted('`', '~'),
        PhysicalKey::Code(KeyCode::NumpadAdd) => Key::Character('+'),
        PhysicalKey::Code(KeyCode::NumpadSubtract) => Key::Character('-'),
        PhysicalKey::Code(KeyCode::NumpadMultiply) => Key::Character('*'),
        PhysicalKey::Code(KeyCode::NumpadDivide) => Key::Character('/'),
        PhysicalKey::Code(KeyCode::NumpadEnter) => Key::NumpadEnter,
        PhysicalKey::Code(KeyCode::NumpadDecimal) => Key::Character('.'),
        PhysicalKey::Code(KeyCode::Numpad0) => Key::Character('0'),
        PhysicalKey::Code(KeyCode::Numpad1) => Key::Character('1'),
        PhysicalKey::Code(KeyCode::Numpad2) => Key::Character('2'),
        PhysicalKey::Code(KeyCode::Numpad3) => Key::Character('3'),
        PhysicalKey::Code(KeyCode::Numpad4) => Key::Character('4'),
        PhysicalKey::Code(KeyCode::Numpad5) => Key::Character('5'),
        PhysicalKey::Code(KeyCode::Numpad6) => Key::Character('6'),
        PhysicalKey::Code(KeyCode::Numpad7) => Key::Character('7'),
        PhysicalKey::Code(KeyCode::Numpad8) => Key::Character('8'),
        PhysicalKey::Code(KeyCode::Numpad9) => Key::Character('9'),
        PhysicalKey::Code(KeyCode::F1) => Key::F(1),
        PhysicalKey::Code(KeyCode::F2) => Key::F(2),
        PhysicalKey::Code(KeyCode::F3) => Key::F(3),
        PhysicalKey::Code(KeyCode::F4) => Key::F(4),
        PhysicalKey::Code(KeyCode::F5) => Key::F(5),
        PhysicalKey::Code(KeyCode::F6) => Key::F(6),
        PhysicalKey::Code(KeyCode::F7) => Key::F(7),
        PhysicalKey::Code(KeyCode::F8) => Key::F(8),
        PhysicalKey::Code(KeyCode::F9) => Key::F(9),
        PhysicalKey::Code(KeyCode::F10) => Key::F(10),
        PhysicalKey::Code(KeyCode::F11) => Key::F(11),
        PhysicalKey::Code(KeyCode::F12) => Key::F(12),
        _ => Key::Unknown,
    }
}
