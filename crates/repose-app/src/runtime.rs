use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use repose_core::dnd;
use repose_core::input::{
    GamepadButton, GamepadEvent, GamepadId, ImeEvent, Key, KeyEvent, KeyEventType, Modifiers,
    PointerButton, PointerEvent, PointerEventKind, PointerId, PointerKind, SensorKind,
    SensorSample,
};
use repose_core::locals::{Density, set_density_default, with_density};
use repose_core::runtime::{Frame, Scheduler};
use repose_core::scroll::{ScrollAxis, set_touch_gesture_active};
use repose_core::shortcuts::DragAction;
use repose_core::{
    CursorIcon, HitRegion, Interaction, Modifier, RenderContext, Scene, Vec2, View, request_frame,
};
use repose_ui::textfield::TextFieldState;
use repose_ui::{Interactions, layout_and_paint};

mod tap;
use tap::TapState;

fn ensure_tf_state(
    map: &mut HashMap<u64, Rc<RefCell<TextFieldState>>>,
    key: u64,
    seed: &str,
) -> Rc<RefCell<TextFieldState>> {
    map.entry(key)
        .or_insert_with(|| {
            Rc::new(RefCell::new(if seed.is_empty() {
                TextFieldState::new()
            } else {
                TextFieldState::with_text(seed.to_string())
            }))
        })
        .clone()
}

fn ensure_all_tf_states_from_frame(
    map: &mut HashMap<u64, Rc<RefCell<TextFieldState>>>,
    frame: &Frame,
) {
    for hit in &frame.hit_regions {
        if let Some(key) = hit.tf_state_key {
            if let Some(state) = repose_ui::bound_textfield_state(hit) {
                map.insert(key, state);
                continue;
            }
            let st = ensure_tf_state(map, key, hit.tf_value.as_str());
            let mut state = st.borrow_mut();
            state.secure = tf_is_sensitive(hit);
            state.apply_controlled_value_and_selection(
                hit.tf_value.as_str(),
                hit.tf_selection.clone(),
            );
        }
    }
}

fn is_tf_hit(f: &Frame, id: u64) -> bool {
    f.hit_regions
        .iter()
        .any(|h| h.id == id && h.tf_state_key.is_some())
        || is_textfield_in_frame(f, id)
}

/// Platform-directed side effects requested by the UI.
#[derive(Clone, Default)]
pub struct PlatformOutput {
    /// Cursor to display (None = default/system cursor).
    pub cursor: Option<CursorIcon>,
    /// Pointer confinement the app declared this frame. The host
    /// applies it to the window and releases on `None`; the field is
    /// always a declaration for the frame, not an edge, so a host can
    /// dedupe it however it likes.
    pub cursor_grab: repose_core::CursorGrabMode,
    /// Whether IME input is allowed for the currently focused widget.
    pub ime_allowed: bool,
    /// IME cursor area in logical (DPI-scaled) coordinates: (x, y, width, height).
    pub ime_cursor_area: Option<(f64, f64, f64, f64)>,
    /// Text to write to the clipboard (transient - set once per frame, cleared after read).
    pub clipboard_text: Option<String>,

    /// IME / soft-keyboard hints for the focused text field. The host should
    /// apply these to the OS keyboard and to `set_ime_purpose` / web attrs.
    pub ime_purpose: repose_core::ImePurposeHint,
    pub ime_auto_correct: bool,
    pub ime_spellcheck: bool,
    pub ime_capitalization: repose_core::KeyboardCapitalization,
    pub keyboard_type: repose_core::KeyboardType,

    /// Whether the app theme is dark, so the host can sync OS window chrome
    /// (titlebar, caption buttons). `None` = don't touch the OS chrome.
    pub window_theme_dark: Option<bool>,
}

/// Output of a single frame: the rendered scene plus metadata for the host.
pub struct FrameOutput {
    /// The scene graph for rendering.
    pub scene: Scene,
    /// Hit regions for pointer dispatch between frames.
    pub hit_regions: Vec<HitRegion>,
    /// Semantics nodes for a11y.
    pub semantics_nodes: Vec<repose_core::runtime::SemNode>,
    /// Focus chain for tab navigation.
    pub focus_chain: Vec<u64>,
    /// Platform-side effects (cursor, IME, clipboard).
    pub platform: PlatformOutput,
    /// Whether the UI wants pointer events (if false, host can pass events through).
    pub wants_pointer: bool,
    /// Whether the UI wants keyboard events (if false, host can pass events through).
    pub wants_keyboard: bool,
}

impl FrameOutput {
    /// Consume the frame into a `repose_core::Frame` for hit-testing/caching
    /// by the host. Drops the platform-output and pointer metadata.
    pub fn into_frame(self) -> Frame {
        Frame {
            scene: self.scene,
            hit_regions: self.hit_regions,
            semantics_nodes: self.semantics_nodes,
            focus_chain: self.focus_chain,
        }
    }

    pub fn into_shared_frame(self) -> Rc<Frame> {
        Rc::new(self.into_frame())
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FrameStats {
    pub compose_ms: f32,
    pub scene_nodes: usize,
    pub hit_regions: usize,
    pub semantics_nodes: usize,
}

/// Result of a pointer-move event processed by the runtime.
pub struct PointerMoveResult {
    /// Updated cursor suggestion for the host.
    pub cursor: Option<CursorIcon>,
    /// The id of the element under the pointer, if any.
    pub hover_id: Option<u64>,
}

/// Result of a pointer-button event processed by the runtime.
#[derive(Debug)]
pub struct PointerButtonResult {
    /// Id of the element that received focus (if any).
    pub focused: Option<u64>,
    /// Id of the captured element.
    pub capture_id: Option<u64>,
    /// Whether the event was consumed by the UI.
    pub consumed: bool,
    /// Whether an accessibility announcement was triggered.
    pub needs_a11y_announce: bool,
    /// Set on release when a click fired, so hosts can announce activation
    /// without re-reading runtime state that has already been cleared.
    pub clicked_id: Option<u64>,
}

// ViewConfiguration defaults
const LONG_PRESS_MS: u128 = 500;
const DOUBLE_CLICK_MS: u128 = 300;
const DOUBLE_TAP_MIN_MS: u128 = 40;
const LONG_PRESS_SLOP_DP: f32 = 18.0;
/// Pointer travel that cancels a pending tap, in dp. Compose's
/// `detectTapGestures` treats a press that moves past the platform touch slop
/// as a drag, so the tap never fires. This is the same value Compose's
/// `ViewConfiguration.touchSlop` resolves to on Android.
pub(crate) const MOUSE_TAP_SLOP_DP: f32 = 2.25;

/// Did the pointer travel from `(x0, y0)` past `slop` dp? Compared squared to
/// keep the per-move path allocation-free.
fn moved_past_slop(x0: f32, y0: f32, pos: Vec2, slop_dp: f32, scale: f32) -> bool {
    let slop = slop_dp * scale;
    let dx = pos.x - x0;
    let dy = pos.y - y0;
    dx * dx + dy * dy > slop * slop
}

struct TouchPressState {
    capture_id: u64,
}

struct DndPointerCapture {
    touch: Option<u64>,
    source_id: u64,
}

/// Embeddable Repose runtime.
///
/// Manages composition scheduling, input routing, text-field state, and
/// pointer/key dispatch.  The host owns the event loop and GPU device. This
/// is purely the UI logic layer.
pub struct ReposeRuntime {
    pub sched: Scheduler,
    pub scale: f32,
    /// Ambient host layer for floating surfaces. Installed around
    /// composition each frame; entries render at the root.
    pub overlay: repose_ui::overlay::OverlayHandle,
    pub dnd_context: repose_core::dnd::DndContext,
    lifecycle_events: std::sync::Arc<crate::lifecycle::LifecycleDispatcher>,
    deeplink_events: std::sync::Arc<crate::lifecycle::DeeplinkDispatcher>,

    pub modifiers: Modifiers,
    pub mouse_pos_px: (f32, f32),
    /// Whether the pointer is currently inside the window.
    pub pointer_inside: bool,
    pub hover_id: Option<u64>,
    pub hover_ancestors: std::collections::HashSet<u64>,
    /// Needed so `Leave` still fires
    /// even when the hovered hit region is removed from the tree between frames.
    /// Rebuilt on every `cache_frame`.
    hover_leave: HashMap<u64, repose_ui::HitRegionSnapshot>,
    pub capture_id: Option<u64>,
    /// Hit path captured at pointer-down: every region under the pointer,
    /// ordered bottom-up (deepest child first, ancestors last).
    pub hit_path: Option<Vec<u64>>,
    /// Per-finger press table: every concurrent touch owns its own
    /// hit path (unlike the single mouse `hit_path`/`capture_id`,
    /// which is the single-primary tap emulation's). Game viewports
    /// stage per-finger contacts off the dispatched events, so the
    /// second finger's joystick/button press stages alongside the
    /// first instead of stealing its path. UI press arbitration
    /// (tap/click/scroll) stays single-primary in `touch_gesture`;
    /// this only routes the per-finger event stream.
    pub touch_paths: HashMap<u64, Vec<u64>>,
    mouse_targets: Option<Vec<repose_ui::HitRegionSnapshot>>,
    captured_buttons: HashSet<PointerButton>,
    touch_targets: HashMap<u64, Vec<repose_ui::HitRegionSnapshot>>,
    touch_positions: HashMap<u64, Vec2>,
    touch_presses: HashMap<u64, TouchPressState>,
    touch_move_consumers: HashSet<u64>,
    dnd_capture: Option<DndPointerCapture>,
    touch_primary: Option<u64>,
    touch_scroll_owner: Option<u64>,
    /// Which scroll consumer currently owns the wheel gesture.
    pub scroll_capture_id: Option<u64>,
    last_scroll_at: Option<web_time::Instant>,
    pub pressed_ids: HashSet<u64>,
    pub ime_preedit: bool,
    pub key_pressed_active: Option<u64>,
    key_pressed: HashMap<Key, u64>,
    down_keys: HashSet<Key>,
    pub last_focus: Option<u64>,
    /// Bounds of the focused hit in the last frame, used to fire
    /// `on_focused_bounds_changed` only on real changes.
    last_focused_bounds: Option<repose_core::Rect>,
    /// Polled physical-key state, keyed by debug name (`KeyCode::KeyW`,
    /// `Digit1`, ...). Platform runners report every `KeyboardInput`
    /// press/release here so games can poll held keys GML-style
    /// (`keyboard_check`) instead of reconstructing them from
    /// focus-routed key events, which miss keys when focus moves or
    /// a key-up is swallowed (alt-tab, overlay, layout).
    /// Cleared on window focus loss.
    pub held_keys: HashSet<String>,
    /// Polled mouse-button state. `handle_pointer_press/release`
    /// maintain this for Primary/Secondary/Tertiary so games can read
    /// held buttons (`mouse_check_button`) without tracking
    /// press/release edges themselves.
    pub held_mouse: HashSet<PointerButton>,

    taps: TapState,
    /// Keyboard long-press (Compose combinedClickable: holding Space/Enter
    /// past LONG_PRESS_MS fires on_long_click). `bool` = already fired.
    key_long_press: HashMap<Key, (u64, web_time::Instant, bool)>,
    pub frame_cache: Option<Rc<Frame>>,

    cursor: Option<CursorIcon>,
    frame_cursor_override: Option<CursorIcon>,

    pub shortcuts: repose_core::shortcuts::ShortcutState,

    pub textfield_states: HashMap<u64, Rc<RefCell<TextFieldState>>>,
    /// Connected gamepads by backend id: display name plus live button/axis
    /// state. Fed by [`ReposeRuntime::handle_gamepad`].
    pub gamepads: HashMap<u32, GamepadPad>,
    /// Queued dual-motor rumble requests.
    pub pending_rumble: Vec<(u32, f32, f32, u32)>,
    /// Latest motion-sensor reading per pad and sensor, fed by
    /// [`ReposeRuntime::handle_sensor_sample`].
    pub sensors: HashMap<(u32, SensorKind), [f32; 3]>,
    last_frame_stats: FrameStats,
}

/// Live state of one connected gamepad, mirrored from [`GamepadEvent`]s.
pub use repose_core::input::GamepadPad;

impl ReposeRuntime {
    pub fn new() -> Self {
        Self::with_overlay(repose_ui::overlay::OverlayHandle::new())
    }

    /// Create a runtime sharing `overlay` as the ambient host layer.
    /// Entries posted through this handle render at the root; per-frame
    /// `show_guard` state can still target other handles as an escape hatch.
    pub fn with_overlay(overlay: repose_ui::overlay::OverlayHandle) -> Self {
        Self {
            overlay,
            dnd_context: repose_core::dnd::DndContext::default(),
            lifecycle_events: std::sync::Arc::new(crate::lifecycle::LifecycleDispatcher::default()),
            deeplink_events: std::sync::Arc::new(crate::lifecycle::DeeplinkDispatcher::default()),
            sched: Scheduler::new(),
            scale: 1.0,
            modifiers: Modifiers::default(),
            mouse_pos_px: (0.0, 0.0),
            pointer_inside: false,
            hover_id: None,
            hover_ancestors: std::collections::HashSet::new(),
            hover_leave: HashMap::new(),
            capture_id: None,
            hit_path: None,
            touch_paths: HashMap::new(),
            mouse_targets: None,
            captured_buttons: HashSet::new(),
            touch_targets: HashMap::new(),
            touch_positions: HashMap::new(),
            touch_presses: HashMap::new(),
            touch_move_consumers: HashSet::new(),
            dnd_capture: None,
            touch_primary: None,
            touch_scroll_owner: None,
            scroll_capture_id: None,
            last_scroll_at: None,
            pressed_ids: HashSet::new(),
            ime_preedit: false,
            key_pressed_active: None,
            key_pressed: HashMap::new(),
            down_keys: HashSet::new(),
            last_focus: None,
            last_focused_bounds: None,
            held_keys: HashSet::new(),
            held_mouse: HashSet::new(),
            taps: TapState::default(),
            key_long_press: HashMap::new(),
            frame_cache: None,
            cursor: None,
            frame_cursor_override: None,
            shortcuts: repose_core::shortcuts::ShortcutState::new().without_global_fallback(),
            textfield_states: HashMap::new(),
            gamepads: HashMap::new(),
            pending_rumble: Vec::new(),
            sensors: HashMap::new(),
            last_frame_stats: FrameStats::default(),
        }
    }

    pub fn event_dispatchers(&self) -> crate::lifecycle::RuntimeDispatchers {
        crate::lifecycle::RuntimeDispatchers {
            lifecycle: self.lifecycle_events.clone(),
            deeplink: self.deeplink_events.clone(),
        }
    }

    pub fn set_lifecycle_callback(
        &mut self,
        callback: Box<dyn Fn(crate::lifecycle::AppLifecycle) + Send>,
    ) {
        self.lifecycle_events.set_callback(callback);
    }

    pub fn add_lifecycle_listener(
        &mut self,
        callback: Box<dyn Fn(crate::lifecycle::AppLifecycle) + Send>,
    ) -> u64 {
        self.lifecycle_events.add_listener(callback)
    }

    pub fn remove_lifecycle_listener(&mut self, id: u64) -> bool {
        self.lifecycle_events.remove_listener(id)
    }

    pub fn current_lifecycle(&self) -> Option<crate::lifecycle::AppLifecycle> {
        self.lifecycle_events.current()
    }

    pub fn push_lifecycle(&mut self, state: crate::lifecycle::AppLifecycle) {
        self.lifecycle_events.push(state);
    }

    pub fn process_lifecycle(&mut self) {
        self.lifecycle_events.process();
    }

    pub fn set_deeplink_callback(&mut self, callback: Box<dyn Fn(Vec<u8>) + Send>) {
        self.deeplink_events.set_callback(callback);
    }

    pub fn add_deeplink_listener(&mut self, callback: Box<dyn Fn(Vec<u8>) + Send>) -> u64 {
        self.deeplink_events.add_listener(callback)
    }

    pub fn remove_deeplink_listener(&mut self, id: u64) -> bool {
        self.deeplink_events.remove_listener(id)
    }

    pub fn push_deeplink(&mut self, data: Vec<u8>) {
        self.deeplink_events.push(data);
    }

    pub fn process_deeplinks(&mut self) {
        self.deeplink_events.process();
    }

    /// Set the logical viewport size (in device pixels).
    pub fn set_viewport(&mut self, width_px: u32, height_px: u32) {
        self.sched.size = (width_px, height_px);
    }

    /// Set viewport size and DPI scale factor.
    pub fn set_viewport_and_scale(&mut self, width_px: u32, height_px: u32, scale: f32) {
        self.scale = scale;
        self.sched.size = (width_px, height_px);
        self.sched.scale = scale;
    }

    /// Advance animations. Call before `compose` each frame.
    pub fn tick_animations(&self) {
        repose_core::animation_driver::tick();
    }

    pub fn poll_gesture_timers(&mut self) {
        if repose_text::take_fallback_dirty() {
            repose_core::request_frame();
        }
        self.poll_taps();
        self.poll_key_long_press();
        repose_ui::scrollbar_repeat::poll_track_repeat();
    }

    /// Resolve queued bring-into-view requests against the last painted frame
    /// and mutate scroll state before the next frame is composed.
    fn process_bring_into_view_requests(&mut self) {
        let queued = repose_core::runtime::drain_bring_into_view_requests();
        if queued.is_empty() {
            return;
        }
        let Some(frame) = self.frame_cache.clone() else {
            // Nothing painted yet: keep the requests for the next frame.
            for id in queued {
                repose_core::runtime::queue_bring_into_view(id);
            }
            return;
        };
        for id in queued {
            bring_target_into_view(&frame.hit_regions, id);
        }
    }

    /// Compose and layout a frame, returning the output for rendering.
    ///
    /// Call `tick_animations` before this and `cache_frame` after (once you
    /// have applied any host-specific overlays like the devtools inspector).
    pub fn compose<F>(&mut self, root_fn: &mut F, render_ctx: &RenderContext) -> Frame
    where
        F: FnMut(&mut Scheduler, &RenderContext) -> View,
    {
        let _dnd_guard = self.dnd_context.enter();
        let _event_scope = crate::lifecycle::enter_dispatchers(self.event_dispatchers());
        self.process_bring_into_view_requests();
        self.poll_gesture_timers();

        let pads: Vec<GamepadPad> = self.gamepads.values().cloned().collect();
        self.sched.gamepads = pads;

        let size = self.sched.size;
        let rc = render_ctx.clone();
        let overlay = self.overlay.clone();
        let mut compose_once = |this: &mut Self| {
            let mut inner = |s: &mut Scheduler| {
                let content = (root_fn)(s, &rc);
                overlay.host(Modifier::new().fill_max_size(), content)
            };
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                repose_ui::overlay::with_ambient_overlay(overlay.clone(), || {
                    compose_frame_inner_with_ancestors(
                        &mut this.sched,
                        &mut inner,
                        this.scale,
                        size,
                        this.hover_id,
                        &this.hover_ancestors,
                        &this.pressed_ids,
                        &this.textfield_states,
                    )
                })
            })) {
                Ok(frame) => frame,
                Err(_) => {
                    log::error!("compose panicked; presenting last good frame");
                    this.frame_cache
                        .as_deref()
                        .cloned()
                        .unwrap_or_else(|| Frame {
                            scene: Default::default(),
                            hit_regions: Vec::new(),
                            semantics_nodes: Vec::new(),
                            focus_chain: Vec::new(),
                        })
                }
            }
        };

        let shortcut_state = self.shortcuts.clone();
        let frame =
            repose_core::shortcuts::with_runtime_state(&shortcut_state, || compose_once(self));

        // Reconcile hover against the *new* hit list before presenting. If the
        // hover target changed, recompose once so paint uses the correct
        // Interactions.hover (eliminates 1-frame sticky/wrong hover).
        let hover_before = self.hover_id;
        self.reconcile_hover_from_mouse_pos(&frame);
        if self.hover_id != hover_before {
            // Refresh the retained leave map from the first frame so Leave on
            // further changes still works (cache_frame does this fully).
            self.hover_leave.clear();
            for h in &frame.hit_regions {
                if h.on_pointer_leave.is_some() {
                    self.hover_leave
                        .insert(h.id, repose_ui::HitRegionSnapshot::new(h));
                }
            }
            // Hover should be stable: same geometry + same pointer. Do not loop.
            return repose_core::shortcuts::with_runtime_state(&shortcut_state, || {
                compose_once(self)
            });
        }
        frame
    }

    /// Compose a frame and return structured output for the host.
    pub fn frame(
        &mut self,
        mut root_fn: impl FnMut(&mut Scheduler, &RenderContext) -> View,
        render_ctx: &RenderContext,
    ) -> FrameOutput {
        let frame_start = web_time::Instant::now();
        let (f, clipboard_text) = repose_core::clipboard::with_captured_clipboard(|| {
            self.compose(&mut root_fn, render_ctx)
        });
        self.last_frame_stats = FrameStats {
            compose_ms: (web_time::Instant::now() - frame_start).as_secs_f32() * 1000.0,
            scene_nodes: f.scene.nodes.len(),
            hit_regions: f.hit_regions.len(),
            semantics_nodes: f.semantics_nodes.len(),
        };

        let wants_pointer = self.hover_id.is_some()
            || self.capture_id.is_some()
            || !self.touch_presses.is_empty()
            || self.dnd_capture.is_some();

        let focused_hit = self
            .sched
            .focused
            .and_then(|fid| f.hit_regions.iter().find(|h| h.id == fid));
        let ime_allowed = focused_hit.is_some_and(|hit| {
            hit.on_ime.is_some()
                || (hit.tf_enabled
                    && !hit.tf_read_only
                    && f.semantics_nodes.iter().any(|node| {
                        node.id == hit.id && node.role == repose_core::semantics::Role::TextField
                    }))
        });

        let ime_cursor_area = if ime_allowed {
            focused_hit.map(|hit| {
                let sf = self.scale as f64;
                let origin = repose_ui::hit_region_transformed_origin(hit);
                let local = repose_ui::hit_region_local_rect(hit);
                (
                    origin.x as f64 / sf,
                    origin.y as f64 / sf,
                    local.w as f64 / sf,
                    local.h as f64 / sf,
                )
            })
        } else {
            None
        };

        let focused_is_textfield = ime_allowed
            || self.sched.focused.is_some_and(|fid| {
                f.hit_regions
                    .iter()
                    .any(|h| h.id == fid && h.tf_state_key.is_some())
            });
        let wants_keyboard = focused_is_textfield || self.ime_preedit;

        let (ime_purpose, ime_auto_correct, ime_spellcheck, ime_capitalization, keyboard_type) =
            match (ime_allowed, focused_hit) {
                (true, Some(hit)) => (
                    hit.keyboard_type.ime_purpose_hint(),
                    hit.auto_correct.unwrap_or(true),
                    hit.spellcheck.unwrap_or(true),
                    hit.capitalization,
                    hit.keyboard_type,
                ),
                _ => (
                    repose_core::ImePurposeHint::Normal,
                    true,
                    true,
                    repose_core::KeyboardCapitalization::Unspecified,
                    repose_core::KeyboardType::Unspecified,
                ),
            };

        let declared = self.sched.cursor_override.take();
        self.frame_cursor_override = declared.clone();
        let cursor_grab = std::mem::take(&mut self.sched.cursor_grab);
        let platform = PlatformOutput {
            cursor: declared.or_else(|| self.take_cursor_suggestion()),
            cursor_grab,
            ime_allowed,
            ime_cursor_area,
            clipboard_text,
            ime_purpose,
            ime_auto_correct,
            ime_spellcheck,
            ime_capitalization,
            keyboard_type,
            window_theme_dark: Some(repose_core::locals::theme().is_dark()),
        };
        FrameOutput {
            scene: f.scene,
            hit_regions: f.hit_regions,
            semantics_nodes: f.semantics_nodes,
            focus_chain: f.focus_chain,
            platform,
            wants_pointer,
            wants_keyboard,
        }
    }

    /// Store the composed frame for event hit testing.
    pub fn cache_frame(&mut self, frame: impl Into<Rc<Frame>>) {
        let frame = frame.into();
        let _dnd_guard = self.dnd_context.enter();
        let stale_keys: Vec<Key> = self
            .key_pressed
            .iter()
            .filter(|(_, id)| {
                self.sched.focused != Some(**id)
                    || !frame
                        .hit_regions
                        .iter()
                        .any(|hit| hit.id == **id && !hit.disabled)
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in &stale_keys {
            self.cancel_key_press(key);
        }
        self.taps.retain_live(&frame);
        self.hover_leave.clear();
        for hit in &frame.hit_regions {
            if hit.on_pointer_leave.is_some() {
                self.hover_leave
                    .insert(hit.id, repose_ui::HitRegionSnapshot::new(hit));
            }
        }
        self.frame_cache = Some(frame);
        self.reconcile_cached_targets();
    }

    /// Post-compose host-agnostic bookkeeping.
    /// this lazy-initializes text-field state for focus-requester paths, reconciles
    /// hover against the new hit list, and publishes the frame to the DnD
    /// registry. Replaces platform-local copies of this logic.
    pub fn after_compose(&mut self, frame: &Frame, scale: f32) {
        self.after_compose_shared(Rc::new(frame.clone()), scale);
    }

    pub fn after_compose_shared(&mut self, frame: Rc<Frame>, scale: f32) {
        let _dnd_guard = self.dnd_context.enter();
        ensure_all_tf_states_from_frame(&mut self.textfield_states, &frame);
        self.prune_textfield_states(&frame);
        if let Some(id) = self.sched.focused
            && let Some(state) = self.textfield_states.get(&tf_key_of(&frame, id))
        {
            self.ime_preedit = state.borrow().composition.is_some();
        }
        self.reconcile_hover_from_mouse_pos(&frame);
        self.dispatch_focused_bounds_callbacks(&frame);
        repose_core::dnd::set_shared_dnd_frame(Some(frame));
        repose_core::dnd::set_dnd_scale(scale);
    }

    fn prune_textfield_states(&mut self, frame: &Frame) {
        if self.textfield_states.is_empty() {
            return;
        }
        let live: std::collections::HashSet<u64> = frame
            .hit_regions
            .iter()
            .filter_map(|h| h.tf_state_key)
            .collect();
        self.textfield_states.retain(|k, _| live.contains(k));
    }

    fn end_textfield_drag(&mut self, id: u64) {
        let key = self
            .frame_cache
            .as_ref()
            .and_then(|frame| is_tf_hit(frame, id).then(|| tf_key_of(frame, id)));
        if let Some(key) = key {
            self.end_textfield_drag_key(key);
        }
    }

    fn end_textfield_drag_key(&mut self, key: u64) {
        if let Some(state) = self.textfield_states.get(&key) {
            state.borrow_mut().end_drag();
        }
    }

    /// Lazy-init the focused textfield's persistent state (FocusRequester
    /// paths don't create it until first click). Resets the caret blink.
    pub fn ensure_focused_textfield_state(&mut self) {
        let Some(f) = self.frame_cache.clone() else {
            return;
        };
        self.ensure_focused_state_in_frame(&f);
    }

    /// Shared helper: create a persistent `TextFieldState` for the focused
    /// widget (if it is a textfield with a state key) and reset its caret
    /// blink. No-op when the focused widget already has state.
    fn ensure_focused_state_in_frame(&mut self, frame: &Frame) {
        let Some(fid) = self.sched.focused else {
            return;
        };
        if let Some(hit) = frame.hit_regions.iter().find(|h| h.id == fid)
            && let Some(key) = hit.tf_state_key
        {
            ensure_tf_state(&mut self.textfield_states, key, hit.tf_value.as_str());
        }
    }

    /// Fire `on_focused_bounds_changed` on every hit region that installed the
    /// callback, passing the focused element's rect in physical pixels. Fires
    /// only when focus or the focused bounds actually changed.
    fn dispatch_focused_bounds_callbacks(&mut self, frame: &Frame) {
        let focused = self.sched.focused;
        let bounds = focused.and_then(|id| {
            frame
                .hit_regions
                .iter()
                .find(|h| h.id == id)
                .map(|h| h.rect)
        });
        if bounds == self.last_focused_bounds {
            return;
        }
        for hit in &frame.hit_regions {
            if let Some(cb) = &hit.on_focused_bounds_changed
                && let Some(rect) = bounds
            {
                cb(rect);
            }
        }
        self.last_focused_bounds = bounds;
    }

    pub fn last_frame_stats(&self) -> FrameStats {
        self.last_frame_stats
    }

    /// Owned variant of [`ReposeRuntime::cache_from_output`]: moves the output's
    /// scene/hit/semantics into the cache instead of cloning them. The caller
    /// loses the output, so hosts that still need it (to present `out.scene`)
    /// should keep using `frame()` + `into_shared_frame()` + `cache_frame`.
    pub fn cache_from_output_owned(&mut self, out: FrameOutput) {
        let frame = Rc::new(out.into_frame());
        self.cache_frame(frame.clone());
        self.after_compose_shared(frame, self.scale);
    }

    /// Cache a composed [`FrameOutput`] for hit-testing: rebuilds the retained
    /// hover-leave map, reconciles hover, lazy-initializes focused textfield
    /// state, and publishes the DnD frame/scale to the input registry.
    pub fn cache_from_output(&mut self, out: &FrameOutput) {
        let frame = Rc::new(Frame {
            scene: out.scene.clone(),
            hit_regions: out.hit_regions.clone(),
            semantics_nodes: out.semantics_nodes.clone(),
            focus_chain: out.focus_chain.clone(),
        });
        self.cache_frame(frame.clone());
        self.after_compose_shared(frame, self.scale);
    }

    /// One-shot host tick: advance animations, compose a frame, and publish
    /// the result (hover reconciliation, focused textfield lazy-init, DnD
    /// frame/scale) in a single call.
    pub fn compose_frame_output<F>(
        &mut self,
        root: &mut F,
        render_ctx: &RenderContext,
    ) -> FrameOutput
    where
        F: FnMut(&mut Scheduler, &RenderContext) -> View,
    {
        self.tick_animations();
        let out = self.frame(root, render_ctx);
        self.cache_from_output(&out);
        out
    }

    fn dispatch_pointer_to_targets(
        &self,
        kind: PointerEventKind,
        pos: Vec2,
        targets: &[repose_ui::HitRegionSnapshot],
        touch: Option<u64>,
    ) -> bool {
        let (id, pkind) = match touch {
            Some(tid) => (PointerId(tid), PointerKind::Touch),
            None => (PointerId(0), PointerKind::Mouse),
        };
        let base = PointerEvent::new(id, pkind, kind, pos, 1.0, self.modifiers);
        let mut move_consumed = false;
        for (index, target) in targets.iter().enumerate() {
            let hit = target.hit();
            let callback = match kind {
                PointerEventKind::Down(_) => &hit.on_pointer_down,
                PointerEventKind::Up(_) => &hit.on_pointer_up,
                PointerEventKind::Move => &hit.on_pointer_move,
                PointerEventKind::Cancel => &hit.on_pointer_cancel,
                PointerEventKind::Enter | PointerEventKind::Leave => continue,
            };
            let Some(callback) = callback else {
                continue;
            };
            let mut event = base.clone();
            event.is_bubbling = index != 0;
            let (origin, local) = target.pointer_coordinates(pos);
            event.origin = origin;
            event.position = local;
            callback(event);
            if base.is_consumed() {
                if matches!(kind, PointerEventKind::Move) {
                    move_consumed = true;
                }
                if matches!(kind, PointerEventKind::Up(PointerButton::Primary)) {
                    self.dispatch_pointer_to_targets(
                        PointerEventKind::Cancel,
                        pos,
                        &targets[index + 1..],
                        touch,
                    );
                }
                if !matches!(kind, PointerEventKind::Cancel) {
                    break;
                }
            }
        }
        if move_consumed
            && let Some(source) = targets
                .first()
                .and_then(|target| target.hit().interaction_source.as_ref())
            && source.collect_is_pressed()
            && let Some(press_id) = source.collect_last_press_id()
        {
            source.to_mutable().emit(Interaction::Cancel(press_id));
        }
        move_consumed
    }

    fn dispatch_pointer_to_path(
        &self,
        kind: PointerEventKind,
        pos: Vec2,
        path: &[u64],
        touch: Option<u64>,
    ) -> bool {
        let Some(frame) = &self.frame_cache else {
            return false;
        };
        let targets: Vec<_> = path
            .iter()
            .filter_map(|id| frame.hit_regions.iter().find(|hit| hit.id == *id))
            .map(repose_ui::HitRegionSnapshot::new)
            .collect();
        self.dispatch_pointer_to_targets(kind, pos, &targets, touch)
    }

    /// Splits captured targets into live/stale against the current frame.
    /// Live targets keep the snapshot captured at press time so the whole
    /// gesture dispatches to the original closures (pointer-capture
    /// semantics); stale targets (gone or disabled) keep their snapshot so
    /// the cancel reaches the handlers that received the press.
    fn refreshed_capture_targets(
        &self,
        targets: &[repose_ui::HitRegionSnapshot],
    ) -> (
        Vec<repose_ui::HitRegionSnapshot>,
        Vec<repose_ui::HitRegionSnapshot>,
    ) {
        let Some(frame) = &self.frame_cache else {
            return (targets.to_vec(), Vec::new());
        };
        let mut live = Vec::with_capacity(targets.len());
        let mut stale = Vec::new();
        for target in targets {
            if frame
                .hit_regions
                .iter()
                .any(|hit| hit.id == target.id() && !hit.disabled)
            {
                live.push(target.clone());
            } else if live.is_empty() {
                return (Vec::new(), targets.to_vec());
            } else {
                stale.push(target.clone());
            }
        }
        (live, stale)
    }

    fn cancel_dnd_capture(&mut self, touch: Option<u64>, source_id: u64) -> bool {
        if !self
            .dnd_capture
            .as_ref()
            .is_some_and(|capture| capture.touch == touch && capture.source_id == source_id)
        {
            return false;
        }
        self.dnd_capture = None;
        dnd::handle_drag_action(&DragAction::Cancel)
    }

    fn cancel_active_dnd(&mut self) -> bool {
        if self.dnd_capture.take().is_none() {
            return false;
        }
        dnd::handle_drag_action(&DragAction::Cancel)
    }

    pub fn mouse_position(&self) -> Vec2 {
        let (x, y) = self.sched.pointer_pos_px.unwrap_or(self.mouse_pos_px);
        Vec2 { x, y }
    }

    fn reconcile_cached_targets(&mut self) {
        let mouse_pos = self.mouse_position();
        if let Some(targets) = self.mouse_targets.take() {
            let capture_id = targets.first().map(|target| target.id());
            let capture_key = targets.first().and_then(|target| target.hit().tf_state_key);
            let (live, stale) = self.refreshed_capture_targets(&targets);
            if !stale.is_empty() {
                self.dispatch_pointer_to_targets(PointerEventKind::Cancel, mouse_pos, &stale, None);
            }
            let capture_stale =
                capture_id.is_some_and(|id| stale.iter().any(|target| target.id() == id));
            if capture_stale {
                if let Some(id) = capture_id {
                    self.end_textfield_drag(id);
                }
                self.capture_id = None;
                self.hit_path = None;
                self.captured_buttons.clear();
                self.taps.cancel(None);
                self.rebuild_pressed_ids();
                repose_ui::scrollbar_repeat::cancel_track_repeat_for_touch(None);
                if let Some(key) = capture_key {
                    self.end_textfield_drag_key(key);
                }
                self.cancel_dnd_capture(None, capture_id.unwrap_or_default());
            } else {
                self.mouse_targets = (!live.is_empty()).then_some(live);
                self.hit_path = self
                    .mouse_targets
                    .as_ref()
                    .map(|targets| targets.iter().map(|target| target.id()).collect());
            }
            if !stale.is_empty() {
                request_frame();
            }
        }

        let mut touch_ids: Vec<u64> = self.touch_targets.keys().copied().collect();
        touch_ids.sort_unstable();
        let mut changed = false;
        for tid in touch_ids {
            let Some(targets) = self.touch_targets.remove(&tid) else {
                continue;
            };
            let pos = self.touch_positions.get(&tid).copied().unwrap_or(mouse_pos);
            let old_capture = self.touch_presses.get(&tid).map(|state| state.capture_id);
            let old_capture_key = targets.first().and_then(|target| target.hit().tf_state_key);
            let (live, stale) = self.refreshed_capture_targets(&targets);
            if !stale.is_empty() {
                self.dispatch_pointer_to_targets(PointerEventKind::Cancel, pos, &stale, Some(tid));
                changed = true;
            }
            let capture_stale =
                old_capture.is_some_and(|id| stale.iter().any(|target| target.id() == id));
            if self.touch_primary == Some(tid)
                && let Some(owner) = self.touch_scroll_owner
                && (capture_stale || !live.iter().any(|target| target.id() == owner))
            {
                self.touch_scroll_owner = None;
                if let Some(stop) = targets
                    .iter()
                    .find(|target| target.id() == owner)
                    .and_then(|target| target.hit().on_scroll_stopped.as_ref())
                {
                    stop(Vec2::ZERO);
                }
            }
            if capture_stale || live.is_empty() {
                self.touch_paths.remove(&tid);
                self.touch_presses.remove(&tid);
                self.touch_move_consumers.remove(&tid);
                self.taps.cancel(Some(tid));
                repose_ui::scrollbar_repeat::cancel_track_repeat_for_touch(Some(tid));
                if let Some(source_id) = old_capture {
                    self.end_textfield_drag(source_id);
                    self.cancel_dnd_capture(Some(tid), source_id);
                }
                if let Some(key) = old_capture_key {
                    self.end_textfield_drag_key(key);
                }
            } else {
                self.touch_paths
                    .insert(tid, live.iter().map(|target| target.id()).collect());
                self.touch_targets.insert(tid, live);
            }
        }
        if changed {
            self.rebuild_pressed_ids();
            request_frame();
        }
    }

    /// Process a pointer-move event. Returns cursor suggestion.
    pub fn handle_pointer_move(&mut self, pos: Vec2) -> PointerMoveResult {
        self.handle_touch_move(None, pos)
    }

    /// Touch move with a stable finger id (same pairing as
    /// [`Self::handle_touch_press`]).
    ///
    /// Touch never hovers: Compose feeds `collectIsHovered` from pointer
    /// *hover* events only, so finger motion must not raise hover state
    /// layers or the ripple's hover circle. `pointer_inside` and
    /// `hover_id` stay mouse-owned (driven by `CursorMoved`/`CursorEnter`).
    pub fn handle_touch_move(&mut self, touch: Option<u64>, pos: Vec2) -> PointerMoveResult {
        let _event_scope = crate::lifecycle::enter_dispatchers(self.event_dispatchers());
        let _dnd_guard = self.dnd_context.enter();
        self.mouse_pos_px = (pos.x, pos.y);
        if let Some(position) = touch.and_then(|tid| self.touch_positions.get_mut(&tid)) {
            *position = pos;
        }
        let from_mouse = touch.is_none();
        if from_mouse {
            self.pointer_inside = true;
            self.sched.pointer_pos_px = Some((pos.x, pos.y));
        }

        let owns_dnd_move = self
            .dnd_capture
            .as_ref()
            .is_some_and(|capture| capture.touch == touch);
        let dnd_move_consumed = owns_dnd_move
            && dnd::handle_drag_action(&DragAction::Move {
                position: pos,
                modifiers: self.modifiers,
            });
        if dnd_move_consumed {
            self.taps.cancel(touch);
            self.cancel_keyboard_press();
            request_frame();
        }

        let Some(f) = &self.frame_cache else {
            return PointerMoveResult {
                cursor: self.move_cursor_suggestion(),
                hover_id: None,
            };
        };

        self.taps.moved(touch, pos, self.scale, f);

        let text_capture = match touch {
            Some(tid) => self.touch_presses.get(&tid).map(|state| state.capture_id),
            None => self.capture_id,
        };
        let owns_text_drag = match touch {
            None => self.captured_buttons.contains(&PointerButton::Primary),
            Some(tid) => self.touch_primary == Some(tid),
        };
        if owns_text_drag
            && let Some(cid) = text_capture
            && is_tf_hit(f, cid)
            && let Some(hit) = f.hit_regions.iter().find(|h| h.id == cid)
        {
            let key = tf_key_of(f, cid);
            if let Some(st_rc) = self.textfield_states.get(&key) {
                let mut st = st_rc.borrow_mut();
                let local = repose_ui::hit_region_to_local(hit, pos);
                let local_rect = repose_ui::hit_region_local_rect(hit);
                let content_origin = hit
                    .tf_content_origin
                    .map(|(x, y)| repose_ui::hit_region_to_local(hit, Vec2 { x, y }))
                    .unwrap_or(Vec2 {
                        x: local_rect.x,
                        y: local_rect.y,
                    });
                let content_x = (local.x - content_origin.x + st.scroll_offset).max(0.0);
                let content_y = (local.y - content_origin.y + st.scroll_offset_y).max(0.0);
                let metrics = repose_ui::textfield::textfield_metrics(hit);
                let wrap_w = st.inner_width.max(1.0);
                let idx = if hit.tf_multiline {
                    index_for_xy_bytes_vt(&st, &metrics, wrap_w, content_x, content_y)
                } else {
                    index_for_x_bytes_vt(&st, &metrics, content_x)
                };
                let previous = st.selection.clone();
                st.drag_to(idx);
                drop(st);
                report_controlled_selection(hit, st_rc, previous);
            }
        }

        let top = repose_ui::hit_test_enabled_frame(f, pos);

        if from_mouse {
            self.cursor = top
                .and_then(|h| h.cursor.clone())
                .or(Some(CursorIcon::Default));
            if dnd_move_consumed && dnd::is_dragging() {
                self.cursor = Some(CursorIcon::Grabbing);
            }

            let new_hover = top.map(|h| h.id);

            let old_chain = hover_chain_for(Some(f), self.hover_id);
            let new_chain = hover_chain_for(Some(f), new_hover);
            if new_chain != old_chain {
                dispatch_hover_change_bubbled(
                    Some(f),
                    &self.hover_leave,
                    &mut self.hover_id,
                    &mut self.hover_ancestors,
                    new_hover,
                    pos,
                    self.modifiers,
                );
                request_frame();
            }
        }

        if let Some(tid) = touch {
            let move_consumed = if let Some(targets) = self.touch_targets.get(&tid) {
                self.dispatch_pointer_to_targets(PointerEventKind::Move, pos, targets, Some(tid))
            } else if let Some(path) = self.touch_paths.get(&tid).cloned() {
                self.dispatch_pointer_to_path(PointerEventKind::Move, pos, &path, Some(tid))
            } else {
                false
            };
            if move_consumed {
                self.touch_move_consumers.insert(tid);
                self.taps.cancel(touch);
            }
            return PointerMoveResult {
                cursor: self.move_cursor_suggestion(),
                hover_id: self.hover_id,
            };
        }

        let move_consumed = if let Some(targets) = &self.mouse_targets {
            self.dispatch_pointer_to_targets(PointerEventKind::Move, pos, targets, None)
        } else if let Some(path) = self.hit_path.clone() {
            self.dispatch_pointer_to_path(PointerEventKind::Move, pos, &path, None)
        } else {
            false
        };
        if move_consumed {
            self.taps.cancel(None);
        }
        if self.hit_path.is_none()
            && let Some(h) = top
            && let Some(cb) = &h.on_pointer_move
        {
            let (id, kind) = match touch {
                Some(tid) => (PointerId(tid), PointerKind::Touch),
                None => (PointerId(0), PointerKind::Mouse),
            };
            let mut pe =
                PointerEvent::new(id, kind, PointerEventKind::Move, pos, 1.0, self.modifiers);
            let (origin, local) = repose_ui::hit_region_pointer_coordinates(h, pos);
            pe.origin = origin;
            pe.position = local;
            cb(pe);
        }

        PointerMoveResult {
            cursor: self.move_cursor_suggestion(),
            hover_id: self.hover_id,
        }
    }

    /// Process a pointer button press. Returns focus/capture info.
    pub fn handle_pointer_press(
        &mut self,
        pos: Vec2,
        button: PointerButton,
    ) -> PointerButtonResult {
        self.handle_touch_press(None, pos, button)
    }

    fn set_mouse_button(&mut self, button: PointerButton, down: bool) {
        match button {
            PointerButton::Primary => self.sched.mouse_primary = down,
            PointerButton::Secondary => self.sched.mouse_secondary = down,
            PointerButton::Tertiary => self.sched.mouse_middle = down,
        }
        if down {
            self.held_mouse.insert(button);
        } else {
            self.held_mouse.remove(&button);
        }
    }

    pub fn release_all_mouse_buttons(&mut self) {
        for button in [
            PointerButton::Primary,
            PointerButton::Secondary,
            PointerButton::Tertiary,
        ] {
            self.set_mouse_button(button, false);
        }
    }

    /// Touch press with a stable finger id: same hit-path dispatch as
    /// the mouse press, but the event carries `PointerKind::Touch` +
    /// the finger id, so game viewports stage per-finger contacts
    /// instead of one shared mouse point (GML `device_mouse_*` parity).
    pub fn handle_touch_press(
        &mut self,
        touch: Option<u64>,
        pos: Vec2,
        button: PointerButton,
    ) -> PointerButtonResult {
        let _event_scope = crate::lifecycle::enter_dispatchers(self.event_dispatchers());
        let _dnd_guard = self.dnd_context.enter();
        self.mouse_pos_px = (pos.x, pos.y);
        let continuing_capture = touch.is_none() && self.mouse_targets.is_some();
        if touch.is_none() {
            self.sched.pointer_pos_px = Some((pos.x, pos.y));
            self.set_mouse_button(button, true);
            if continuing_capture && self.captured_buttons.contains(&button) {
                return PointerButtonResult {
                    focused: self.sched.focused,
                    capture_id: self.capture_id,
                    consumed: true,
                    needs_a11y_announce: false,
                    clicked_id: None,
                };
            }
        }
        let _ = repose_core::request_input_mode(repose_core::InputMode::Touch);

        if !continuing_capture {
            repose_ui::scrollbar_repeat::cancel_track_repeat_for_touch(touch);
        }
        if let Some(tid) = touch
            && self.touch_presses.contains_key(&tid)
        {
            self.handle_touch_cancel(Some(tid));
        }
        if let Some(tid) = touch {
            self.touch_positions.insert(tid, pos);
            self.touch_primary.get_or_insert(tid);
        }

        let Some(frame) = self.frame_cache.clone() else {
            return PointerButtonResult {
                focused: None,
                capture_id: None,
                consumed: false,
                needs_a11y_announce: false,
                clicked_id: None,
            };
        };
        let f = &frame;

        let mut result = PointerButtonResult {
            focused: self.sched.focused,
            capture_id: None,
            consumed: false,
            needs_a11y_announce: false,
            clicked_id: None,
        };
        let primary_pointer = match touch {
            Some(tid) => self.touch_primary == Some(tid),
            None => !continuing_capture || button == PointerButton::Primary,
        };

        if primary_pointer {
            self.cancel_keyboard_press();
        }

        let path = if continuing_capture {
            self.hit_path.clone().unwrap_or_default()
        } else if touch.is_some() {
            repose_ui::hit_test_touch_path(f, pos)
        } else {
            repose_ui::hit_test_frame_path(f, pos)
        };
        if let Some(&capture_id) = path.first()
            && let Some(hit) = f.hit_regions.iter().find(|hit| hit.id == capture_id)
        {
            let primary_pointer = primary_pointer
                && (!continuing_capture || repose_ui::hit_region_contains(hit, pos));
            if primary_pointer
                && button == PointerButton::Primary
                && hit.on_drag_start.is_some()
                && self.dnd_capture.is_none()
            {
                dnd::handle_drag_action(&DragAction::Press {
                    position: pos,
                    capture_id: hit.id,
                    kind: match touch {
                        Some(_) => PointerKind::Touch,
                        None => PointerKind::Mouse,
                    },
                    modifiers: self.modifiers,
                });
                self.dnd_capture = Some(DndPointerCapture {
                    touch,
                    source_id: hit.id,
                });
            }

            if touch.is_none() {
                self.capture_id = Some(hit.id);
                self.captured_buttons.insert(button);
            }
            result.capture_id = Some(hit.id);
            result.consumed = true;
            if !continuing_capture {
                let targets = path
                    .iter()
                    .filter_map(|id| f.hit_regions.iter().find(|hit| hit.id == *id))
                    .map(repose_ui::HitRegionSnapshot::new)
                    .collect();
                if let Some(tid) = touch {
                    self.touch_paths.insert(tid, path);
                    self.touch_targets.insert(tid, targets);
                    self.touch_move_consumers.remove(&tid);
                    self.touch_presses
                        .insert(tid, TouchPressState { capture_id: hit.id });
                } else {
                    self.hit_path = Some(path);
                    self.mouse_targets = Some(targets);
                }
            }

            if primary_pointer
                && button == PointerButton::Primary
                && !repose_ui::hit_test_disabled_clickable_above(f, pos, hit.id)
            {
                self.taps.begin(touch, hit, pos, self.scale, f);
            }

            if primary_pointer
                && hit.tf_enabled
                && (hit.tf_state_key.is_some() || is_textfield_in_frame(f, hit.id))
            {
                let key = tf_key_of(f, hit.id);
                let seed = hit.tf_value.as_str();
                let st_rc = ensure_tf_state(&mut self.textfield_states, key, seed);
                {
                    let mut st = st_rc.borrow_mut();
                    if st.inner_width <= 0.0 {
                        let local_rect = repose_ui::hit_region_local_rect(hit);
                        st.set_inner_width(local_rect.w.max(1.0));
                        st.set_inner_height(local_rect.h.max(1.0));
                    }

                    let local = repose_ui::hit_region_to_local(hit, pos);
                    let local_rect = repose_ui::hit_region_local_rect(hit);
                    let content_origin = hit
                        .tf_content_origin
                        .map(|(x, y)| repose_ui::hit_region_to_local(hit, Vec2 { x, y }))
                        .unwrap_or(Vec2 {
                            x: local_rect.x,
                            y: local_rect.y,
                        });
                    let content_x = (local.x - content_origin.x + st.scroll_offset).max(0.0);
                    let content_y = (local.y - content_origin.y + st.scroll_offset_y).max(0.0);
                    let metrics = repose_ui::textfield::textfield_metrics(hit);
                    let wrap_w = st.inner_width.max(1.0);

                    let idx = if hit.tf_multiline {
                        index_for_xy_bytes_vt(&st, &metrics, wrap_w, content_x, content_y)
                    } else {
                        index_for_x_bytes_vt(&st, &metrics, content_x)
                    };
                    // Compose's `pointerSlop` is density-scaled; scale the shared dp value into
                    // the physical-pixel space the pointer position and tap distance use.
                    let tap_slop_px = repose_ui::textfield::tap_slop_px(self.scale);
                    let previous = st.selection.clone();
                    st.handle_pointer_down(idx, (pos.x, pos.y), self.modifiers.shift, tap_slop_px);
                    drop(st);
                    report_controlled_selection(hit, &st_rc, previous);
                }
            }

            self.rebuild_pressed_ids();

            if primary_pointer && hit.focusable {
                if hit.tf_state_key.is_some() || is_textfield_in_frame(f, hit.id) {
                    // Text fields take focus on pointer-down so the caret is
                    // placed and the IME opens immediately (Compose parity).
                    if self.sched.focused != Some(hit.id) {
                        self.finish_compositions();
                    }
                    self.sched.focused = Some(hit.id);
                    result.focused = Some(hit.id);
                    let key = tf_key_of(f, hit.id);
                    let st =
                        ensure_tf_state(&mut self.textfield_states, key, hit.tf_value.as_str());
                    st.borrow_mut().reset_caret_blink();
                } else {
                    // Buttons and other clickables receive focus on click, not
                    // on pointer-down. Deferring keeps focus on a previously
                    // focused TextField when the press turns into a scroll.
                    result.focused = self.sched.focused;
                }
            }

            let targets = match touch {
                Some(tid) => self.touch_targets.get(&tid),
                None => self.mouse_targets.as_ref(),
            };
            if let Some(targets) = targets {
                self.dispatch_pointer_to_targets(
                    PointerEventKind::Down(button),
                    pos,
                    targets,
                    touch,
                );
            }

            request_frame();
        } else if primary_pointer {
            if touch.is_none() {
                self.hit_path = None;
                self.mouse_targets = None;
                self.capture_id = None;
                self.rebuild_pressed_ids();
            } else if let Some(tid) = touch {
                self.touch_paths.remove(&tid);
                self.touch_targets.remove(&tid);
            }
            self.finish_compositions();
            self.sched.focused = None;
            result.focused = None;
            request_frame();
        }

        result
    }

    /// Process a pointer button release.
    pub fn handle_pointer_release(
        &mut self,
        pos: Vec2,
        button: PointerButton,
    ) -> PointerButtonResult {
        self.handle_touch_release(None, pos, button)
    }

    /// Touch release with a stable finger id (same pairing as
    /// [`Self::handle_touch_press`]).
    pub fn handle_touch_release(
        &mut self,
        touch: Option<u64>,
        pos: Vec2,
        button: PointerButton,
    ) -> PointerButtonResult {
        let _event_scope = crate::lifecycle::enter_dispatchers(self.event_dispatchers());
        let _dnd_guard = self.dnd_context.enter();
        self.mouse_pos_px = (pos.x, pos.y);
        if let Some(tid) = touch {
            self.touch_positions.insert(tid, pos);
        } else {
            self.sched.pointer_pos_px = Some((pos.x, pos.y));
            self.set_mouse_button(button, false);
        }
        let mut result = PointerButtonResult {
            focused: self.sched.focused,
            capture_id: self.capture_id,
            consumed: false,
            needs_a11y_announce: false,
            clicked_id: None,
        };
        if let Some(tid) = touch {
            repose_ui::scrollbar_repeat::cancel_track_repeat_for_touch(touch);
            return self.finish_touch_release(tid, pos, button, result);
        }
        if !self.captured_buttons.remove(&button) {
            return result;
        }
        if button == PointerButton::Primary || self.captured_buttons.is_empty() {
            repose_ui::scrollbar_repeat::cancel_track_repeat_for_touch(None);
        }

        let owns_dnd_release = button == PointerButton::Primary
            && self.dnd_capture.as_ref().is_some_and(|capture| {
                capture.touch.is_none() && Some(capture.source_id) == self.capture_id
            });
        let drag_consumed = if owns_dnd_release {
            self.dnd_capture = None;
            dnd::handle_drag_action(&DragAction::Release {
                position: pos,
                modifiers: self.modifiers,
            })
        } else {
            false
        };
        if let Some(targets) = &self.mouse_targets {
            self.dispatch_pointer_to_targets(PointerEventKind::Up(button), pos, targets, None);
            result.consumed = true;
        } else if let Some(path) = &self.hit_path {
            self.dispatch_pointer_to_path(PointerEventKind::Up(button), pos, path, None);
            result.consumed = true;
        }
        if (button == PointerButton::Primary || self.captured_buttons.is_empty())
            && let Some(cid) = self.capture_id
        {
            self.end_textfield_drag(cid);
        }
        if drag_consumed {
            self.taps.cancel(None);
            result.consumed = true;
        } else if button == PointerButton::Primary {
            self.finish_tap(None, pos, &mut result);
        }
        if self.captured_buttons.is_empty() {
            self.capture_id = None;
            self.hit_path = None;
            self.mouse_targets = None;
            self.rebuild_pressed_ids();
        }
        request_frame();
        result
    }

    pub(crate) fn primary_touch_id(&self) -> Option<u64> {
        self.touch_primary
    }

    pub(crate) fn next_touch_id(&self, released: u64) -> Option<u64> {
        self.touch_positions
            .keys()
            .copied()
            .filter(|id| *id != released)
            .min()
    }

    fn remove_contact(&mut self, tid: u64) {
        self.touch_positions.remove(&tid);
        if self.touch_primary == Some(tid) {
            self.touch_primary = self.next_touch_id(tid);
        }
        if self.touch_primary.is_none() {
            set_touch_gesture_active(false);
        }
    }

    fn finish_touch_capture(
        &mut self,
        tid: u64,
        pos: Vec2,
        event: PointerEventKind,
    ) -> (Option<u64>, bool) {
        let capture = self
            .touch_presses
            .remove(&tid)
            .map(|state| state.capture_id);
        self.touch_move_consumers.remove(&tid);
        let path = self.touch_paths.remove(&tid);
        if let Some(targets) = self.touch_targets.remove(&tid) {
            self.dispatch_pointer_to_targets(event, pos, &targets, Some(tid));
        } else if let Some(path) = path {
            self.dispatch_pointer_to_path(event, pos, &path, Some(tid));
        } else {
            return (capture, false);
        }
        (capture, true)
    }

    fn finish_touch_release(
        &mut self,
        tid: u64,
        pos: Vec2,
        button: PointerButton,
        mut result: PointerButtonResult,
    ) -> PointerButtonResult {
        if self.touch_primary == Some(tid)
            && button == PointerButton::Primary
            && let Some(frame) = self.frame_cache.as_ref()
        {
            self.taps.moved(Some(tid), pos, self.scale, frame);
            self.poll_taps();
        }
        let (capture_id, dispatched) =
            self.finish_touch_capture(tid, pos, PointerEventKind::Up(button));
        result.capture_id = capture_id;
        result.consumed |= dispatched;
        let primary = self.touch_primary == Some(tid);
        if primary && let Some(cid) = capture_id {
            self.end_textfield_drag(cid);
        }
        let owns_dnd_release = self.dnd_capture.as_ref().is_some_and(|capture| {
            capture.touch == Some(tid) && Some(capture.source_id) == capture_id
        });
        let drag_consumed = if owns_dnd_release {
            self.dnd_capture = None;
            dnd::handle_drag_action(&DragAction::Release {
                position: pos,
                modifiers: self.modifiers,
            })
        } else {
            false
        };
        if primary && !drag_consumed && button == PointerButton::Primary {
            self.finish_tap(Some(tid), pos, &mut result);
        } else {
            self.taps.cancel(Some(tid));
        }
        self.rebuild_pressed_ids();
        self.remove_contact(tid);
        request_frame();
        result
    }

    fn sync_key_pressed_mirror(&mut self) {
        self.key_pressed_active = self.key_pressed.values().next().copied();
    }

    fn cancel_key_press(&mut self, key: &Key) {
        let Some(id) = self.key_pressed.remove(key) else {
            return;
        };
        self.key_long_press.remove(key);
        self.rebuild_pressed_ids();
        self.sync_key_pressed_mirror();
        let hit = self
            .frame_cache
            .as_ref()
            .and_then(|frame| frame.hit_regions.iter().find(|hit| hit.id == id))
            .cloned();
        if let Some(hit) = hit
            && let Some(source) = &hit.interaction_source
        {
            let press_id = source.collect_last_press_id().unwrap_or(0);
            source.to_mutable().emit(Interaction::Cancel(press_id));
        }
    }

    fn cancel_keyboard_press(&mut self) {
        let keys: Vec<Key> = self.key_pressed.keys().cloned().collect();
        for key in &keys {
            self.cancel_key_press(key);
        }
    }

    fn rebuild_pressed_ids(&mut self) {
        self.pressed_ids.clear();
        self.pressed_ids.extend(self.capture_id);
        self.pressed_ids
            .extend(self.touch_presses.values().map(|state| state.capture_id));
        self.pressed_ids.extend(self.key_pressed.values().copied());
    }

    pub fn suppress_touch_click(&mut self, tid: u64) {
        self.taps.cancel(Some(tid));
    }

    /// Cancel the press captured by `tid`, for when scroll takes over the
    /// gesture. Without this the pressed child's ripple stays at full
    /// radius for the whole drag.
    pub fn cancel_touch_press(&mut self, tid: u64) {
        self.cancel_press_before_scroll(tid, None);
    }

    pub(crate) fn cancel_press_before_scroll(&mut self, tid: u64, owner: Option<u64>) {
        let Some(capture_id) = self.touch_presses.get(&tid).map(|s| s.capture_id) else {
            return;
        };
        if let Some(targets) = self.touch_targets.get_mut(&tid)
            && let Some(index) = targets.iter().position(|target| {
                let hit = target.hit();
                owner.map_or_else(
                    || hit.on_scroll.is_some() || hit.on_scroll_with_source.is_some(),
                    |id| id == hit.id,
                )
            })
            && index > 0
        {
            let cancelled = targets.drain(..index).collect::<Vec<_>>();
            self.touch_paths
                .insert(tid, targets.iter().map(|target| target.id()).collect());
            self.touch_presses.remove(&tid);
            self.rebuild_pressed_ids();
            self.end_textfield_drag(capture_id);
            self.cancel_dnd_capture(Some(tid), capture_id);
            let pos = self.touch_positions.get(&tid).copied().unwrap_or_default();
            self.dispatch_pointer_to_targets(PointerEventKind::Cancel, pos, &cancelled, Some(tid));
        }
        let Some(frame) = &self.frame_cache else {
            return;
        };
        let Some(source) = frame
            .hit_regions
            .iter()
            .find(|h| h.id == capture_id)
            .and_then(|h| h.interaction_source.as_ref())
        else {
            return;
        };
        if source.collect_is_pressed()
            && let Some(press_id) = source.collect_last_press_id()
        {
            source.to_mutable().emit(Interaction::Cancel(press_id));
        }
    }

    /// Does the touch captured by `tid` drive the gesture through pointer
    /// moves, so an ancestor scroll container must not also scroll?
    ///
    /// True while a drag session is live (long-press drag and drop) or when
    /// the captured target consumed a pointer move. Compose's rule: a child
    /// that consumes the position change wins over the parent `scrollable`;
    /// merely having an `on_pointer_move` handler is not enough.
    pub fn touch_owns_drag(&self, tid: u64) -> bool {
        let _dnd_guard = self.dnd_context.enter();
        if self
            .dnd_capture
            .as_ref()
            .is_some_and(|capture| capture.touch == Some(tid))
            && dnd::is_dragging()
        {
            return true;
        }
        // Ownership comes from actual consumption only (Compose parity):
        // a child drag recognizer wins once IT consumes movement past its
        // slop in its own orientation. Merely having an on_pointer_move
        // handler (e.g. a horizontal swipe row) must not block an ancestor
        // vertical scroll for the whole gesture.
        self.touch_move_consumers.contains(&tid)
    }

    /// Cancel mouse pointer state (focus lost). Touch fingers never feed
    /// the polled mouse position, so only a mouse cancel clears it.
    /// A touch cancel drops just that finger's path (the viewport
    /// must drop the contact); a mouse cancel (`None`) keeps the old
    /// full-reset behavior for the single mouse path.
    pub fn handle_touch_cancel(&mut self, touch: Option<u64>) {
        if let Some(tid) = touch {
            let pos = self
                .touch_positions
                .get(&tid)
                .copied()
                .unwrap_or_else(|| self.mouse_position());
            self.handle_touch_cancel_at(tid, pos);
        } else {
            self.handle_pointer_cancel();
        }
    }

    pub fn handle_touch_cancel_at(&mut self, tid: u64, pos: Vec2) {
        let _event_scope = crate::lifecycle::enter_dispatchers(self.event_dispatchers());
        let _dnd_guard = self.dnd_context.enter();
        repose_ui::scrollbar_repeat::cancel_track_repeat_for_touch(Some(tid));
        if self.touch_primary == Some(tid) {
            self.stop_touch_scroll(Vec2::ZERO);
        }
        let (capture_id, _) = self.finish_touch_capture(tid, pos, PointerEventKind::Cancel);
        self.remove_contact(tid);
        if let Some(cid) = capture_id {
            self.end_textfield_drag(cid);
        }
        self.taps.cancel(Some(tid));
        self.rebuild_pressed_ids();
        if let Some(source_id) = capture_id {
            self.cancel_dnd_capture(Some(tid), source_id);
        }
        request_frame();
    }

    pub fn handle_pointer_cancel(&mut self) {
        let _event_scope = crate::lifecycle::enter_dispatchers(self.event_dispatchers());
        let _dnd_guard = self.dnd_context.enter();
        repose_ui::scrollbar_repeat::cancel_all_track_repeats();
        let pos = self.mouse_position();
        self.sched.pointer_pos_px = None;
        self.sched.touch_points.clear();
        self.release_all_mouse_buttons();
        self.scroll_capture_id = None;
        self.last_scroll_at = None;
        if let Some(cid) = self.capture_id {
            self.end_textfield_drag(cid);
        }
        self.stop_touch_scroll(Vec2::ZERO);
        let touch_targets = std::mem::take(&mut self.touch_targets);
        let touch_paths = std::mem::take(&mut self.touch_paths);
        let mut touch_ids: Vec<u64> = touch_targets
            .keys()
            .chain(touch_paths.keys())
            .copied()
            .collect();
        touch_ids.sort_unstable();
        touch_ids.dedup();
        for tid in touch_ids {
            let pos = self.touch_positions.remove(&tid).unwrap_or(Vec2 {
                x: self.mouse_pos_px.0,
                y: self.mouse_pos_px.1,
            });
            if let Some(targets) = touch_targets.get(&tid) {
                self.dispatch_pointer_to_targets(PointerEventKind::Cancel, pos, targets, Some(tid));
            } else if let Some(path) = touch_paths.get(&tid) {
                self.dispatch_pointer_to_path(PointerEventKind::Cancel, pos, path, Some(tid));
            }
        }
        let touch_presses = std::mem::take(&mut self.touch_presses);
        for (tid, state) in &touch_presses {
            let source_id = state.capture_id;
            self.cancel_dnd_capture(Some(*tid), source_id);
            self.end_textfield_drag(source_id);
        }
        self.cancel_keyboard_press();
        if self.dnd_capture.is_some() {
            self.cancel_active_dnd();
        }
        dispatch_hover_change_bubbled(
            self.frame_cache.as_deref(),
            &self.hover_leave,
            &mut self.hover_id,
            &mut self.hover_ancestors,
            None,
            pos,
            self.modifiers,
        );
        if let Some(targets) = &self.mouse_targets {
            self.dispatch_pointer_to_targets(PointerEventKind::Cancel, pos, targets, None);
        } else if let Some(path) = &self.hit_path {
            self.dispatch_pointer_to_path(PointerEventKind::Cancel, pos, path, None);
        }
        self.reset_pointer_state();
        request_frame();
    }

    /// Clear hover state, emitting HoverLeave for the currently hovered region.
    pub fn clear_hover(&mut self) {
        if self.hover_id.is_none() && self.hover_ancestors.is_empty() {
            return;
        }
        let pos = self.mouse_position();
        dispatch_hover_change_bubbled(
            self.frame_cache.as_deref(),
            &self.hover_leave,
            &mut self.hover_id,
            &mut self.hover_ancestors,
            None,
            pos,
            self.modifiers,
        );
    }

    /// Reconcile hover state when the composed frame changes.
    pub fn reconcile_hover_from_mouse_pos(&mut self, new_frame: &Frame) {
        let pos = self.mouse_position();

        // If the previous hover target vanished from the new frame, deliver
        // Leave via the retained map (which survives tree removal), then clear.
        if let Some(prev_id) = self.hover_id
            && !new_frame.hit_regions.iter().any(|h| h.id == prev_id)
        {
            dispatch_hover_change_bubbled(
                Some(new_frame),
                &self.hover_leave,
                &mut self.hover_id,
                &mut self.hover_ancestors,
                None,
                pos,
                self.modifiers,
            );
        }

        if !self.pointer_inside {
            if self.hover_id.is_some() || !self.hover_ancestors.is_empty() {
                dispatch_hover_change_bubbled(
                    Some(new_frame),
                    &self.hover_leave,
                    &mut self.hover_id,
                    &mut self.hover_ancestors,
                    None,
                    pos,
                    self.modifiers,
                );
                request_frame();
            }
            return;
        }

        let new_hover = repose_ui::hit_test_enabled_frame(new_frame, pos).map(|hit| hit.id);

        self.cursor = if dnd::is_dragging() {
            Some(CursorIcon::Grabbing)
        } else {
            new_hover
                .and_then(|id| new_frame.hit_regions.iter().find(|h| h.id == id))
                .and_then(|h| h.cursor.clone())
                .or(Some(CursorIcon::Default))
        };

        let new_chain = hover_chain_for(Some(new_frame), new_hover);
        let old_chain = hover_chain_for(Some(new_frame), self.hover_id);
        if new_chain == old_chain {
            return;
        }

        dispatch_hover_change_bubbled(
            Some(new_frame),
            &self.hover_leave,
            &mut self.hover_id,
            &mut self.hover_ancestors,
            new_hover,
            pos,
            self.modifiers,
        );
        request_frame();
    }

    fn reset_pointer_state(&mut self) {
        set_touch_gesture_active(false);
        self.capture_id = None;
        self.hit_path = None;
        self.mouse_targets = None;
        self.captured_buttons.clear();
        self.touch_paths.clear();
        self.touch_targets.clear();
        self.touch_positions.clear();
        self.touch_presses.clear();
        self.touch_move_consumers.clear();
        self.dnd_capture = None;
        self.touch_primary = None;
        self.pressed_ids.clear();
        self.taps = TapState::default();
        self.key_pressed.clear();
        self.key_long_press.clear();
        self.key_pressed_active = None;
    }

    /// Holding Space/Enter past LONG_PRESS_MS fires long-click. The following KeyUp must not fire onClick.
    fn poll_key_long_press(&mut self) {
        let Some(f) = self.frame_cache.clone() else {
            return;
        };
        let expired: Vec<Key> = self
            .key_long_press
            .iter()
            .filter(|(_, (_, t0, fired))| !*fired && t0.elapsed().as_millis() >= LONG_PRESS_MS)
            .map(|(key, _)| key.clone())
            .collect();
        for key in expired {
            let Some((kid, _, fired)) = self.key_long_press.get(&key).copied() else {
                continue;
            };
            if fired {
                continue;
            }
            if let Some(hit) = f.hit_regions.iter().find(|h| h.id == kid && !h.disabled)
                && let Some(cb) = &hit.on_long_click
            {
                cb();
            }
            if let Some(entry) = self.key_long_press.get_mut(&key) {
                entry.2 = true;
            }
            request_frame();
        }
    }

    /// Process a scroll event. Returns true if consumed.
    pub fn handle_scroll(&mut self, delta: Vec2) -> bool {
        let Some(f) = &self.frame_cache else {
            return false;
        };

        let now = web_time::Instant::now();
        if let Some(last) = self.last_scroll_at
            && now.duration_since(last).as_millis() > 250
        {
            self.scroll_capture_id = None;
        }
        self.last_scroll_at = Some(now);

        let pos = self.mouse_position();
        let (consumed, cap) = dispatch_scroll(
            f,
            pos,
            delta,
            self.scroll_capture_id,
            repose_core::input::ScrollSource::Wheel,
        );
        self.scroll_capture_id = cap;
        if consumed {
            request_frame();
        }
        consumed
    }

    fn resolve_shortcut_action(
        &self,
        chord: &repose_core::shortcuts::KeyChord,
    ) -> Option<repose_core::shortcuts::Action> {
        self.shortcuts.resolve_action(chord)
    }

    fn handle_shortcut_action(&self, action: repose_core::shortcuts::Action) -> bool {
        self.shortcuts.handle(action)
    }

    /// Process a keyboard key event. Returns true if consumed.
    pub fn handle_key(&mut self, event: &KeyEvent) -> bool {
        self.handle_key_event(event, None)
    }

    fn handle_key_event(&mut self, event: &KeyEvent, composed_text: Option<&str>) -> bool {
        match event.event_type {
            KeyEventType::Down => {
                self.down_keys.insert(event.key.clone());
            }
            KeyEventType::Up => {
                if !self.down_keys.remove(&event.key) {
                    return false;
                }
            }
            KeyEventType::Unknown => {}
        }
        let _event_scope = crate::lifecycle::enter_dispatchers(self.event_dispatchers());
        let shortcut_state = self.shortcuts.clone();
        repose_core::shortcuts::with_runtime_state(&shortcut_state, || {
            self.handle_key_inner(event, composed_text)
        })
    }

    fn handle_key_inner(&mut self, event: &KeyEvent, composed_text: Option<&str>) -> bool {
        let _dnd_guard = self.dnd_context.enter();
        if event.event_type == KeyEventType::Down {
            let _ = repose_core::request_input_mode(repose_core::InputMode::Keyboard);
        }

        let Some(frame) = self.frame_cache.clone() else {
            if event.event_type == KeyEventType::Down
                && !event.is_repeat
                && let Some(action) = self.resolve_shortcut_action(
                    &repose_core::shortcuts::KeyChord::new(event.key.clone(), event.modifiers),
                )
            {
                return self.dispatch_action(action);
            }
            return false;
        };
        let f = &frame;

        if event.event_type == KeyEventType::Down && !event.is_repeat && event.key == Key::Escape {
            self.cancel_keyboard_press();
            if self.cancel_active_dnd() {
                request_frame();
                return true;
            }
        }

        if event.event_type == KeyEventType::Down && !event.is_repeat {
            let is_back = event.key == Key::Escape
                || self
                    .resolve_shortcut_action(&repose_core::shortcuts::KeyChord::new(
                        event.key.clone(),
                        event.modifiers,
                    ))
                    .is_some_and(|action| matches!(action, repose_core::shortcuts::Action::Back));
            if is_back && self.overlay.handle_back() {
                request_frame();
                return true;
            }
        }

        if self.dispatch_key_event(f, event) {
            request_frame();
            return true;
        }

        // Action dispatch (shortcuts like Ctrl+C, Tab, etc.)
        if event.event_type == KeyEventType::Down
            && !event.is_repeat
            && let Some(action) = self.resolve_shortcut_action(
                &repose_core::shortcuts::KeyChord::new(event.key.clone(), event.modifiers),
            )
        {
            // `dispatch_action` covers focus navigation internally.
            if self.dispatch_action(action.clone()) {
                return true;
            }
        }

        // Keyboard activation (Space/Enter on focused non-textfield)
        if let Some(fid) = self.sched.focused {
            let is_tf = f
                .semantics_nodes
                .iter()
                .any(|n| n.id == fid && n.role == repose_core::semantics::Role::TextField);
            if !is_tf {
                if event.event_type == KeyEventType::Down && !event.is_repeat {
                    if event.key == Key::Space
                        || event.key == Key::Enter
                        || event.key == Key::NumpadEnter
                    {
                        let Some(hit) = f.hit_regions.iter().find(|h| h.id == fid) else {
                            return false;
                        };
                        if hit.disabled {
                            return false;
                        }
                        if hit.on_click.is_none()
                            && hit.on_long_click.is_none()
                            && hit.on_double_click.is_none()
                        {
                            return false; // don't steal keys from non-clickable focusables
                        }
                        self.cancel_key_press(&event.key);
                        self.pressed_ids.insert(fid);
                        self.key_pressed.insert(event.key.clone(), fid);
                        self.sync_key_pressed_mirror();
                        if hit.on_long_click.is_some() {
                            self.key_long_press
                                .insert(event.key.clone(), (fid, web_time::Instant::now(), false));
                        } else {
                            self.key_long_press.remove(&event.key);
                        }

                        if let Some(hit) = f.hit_regions.iter().find(|h| h.id == fid)
                            && let Some(src) = &hit.interaction_source
                        {
                            let local = Vec2 {
                                x: hit.rect.w * 0.5,
                                y: hit.rect.h * 0.5,
                            };
                            src.to_mutable().emit(Interaction::new_press(local));
                        }

                        request_frame();
                        return true;
                    }
                } else if event.event_type == KeyEventType::Up
                    && let Some(active_id) = self.key_pressed.remove(&event.key)
                {
                    self.rebuild_pressed_ids();
                    self.sync_key_pressed_mirror();

                    let long_fired = self
                        .key_long_press
                        .remove(&event.key)
                        .map(|(_, _, fired)| fired)
                        .unwrap_or(false);

                    if let Some(hit) = f
                        .hit_regions
                        .iter()
                        .find(|h| h.id == active_id && !h.disabled)
                    {
                        if let Some(src) = &hit.interaction_source {
                            let pid = src.collect_last_press_id().unwrap_or(0);
                            src.to_mutable().emit(Interaction::Release(pid));
                        }
                        if !long_fired && let Some(cb) = &hit.on_click {
                            cb();
                        }
                    }
                    request_frame();
                    return true;
                }
            }
        }

        // Enter submission for focused TextField
        if event.event_type == KeyEventType::Down
            && !event.is_repeat
            && matches!(event.key, Key::Enter | Key::NumpadEnter)
            && let Some(fid) = self.sched.focused
            && let Some(hit) = f.hit_regions.iter().find(|h| h.id == fid)
        {
            let is_multiline = hit.tf_multiline;
            let should_submit = if is_multiline {
                self.modifiers.ctrl || self.modifiers.meta
            } else {
                true
            };
            if should_submit {
                if self.perform_ime_action(hit.ime_action) {
                    return true;
                }
            } else {
                // Multiline plain Enter: insert newline
                let key = tf_key_of(f, fid);
                if !is_tf_editable(f, fid) {
                    return true;
                }
                if let Some(state_rc) = self.textfield_states.get(&key) {
                    let mut edited = state_rc.borrow().clone();
                    repose_ui::textfield::insert_text_with_input_transformation(
                        hit,
                        &mut edited,
                        "\n",
                        false,
                    );
                    tf_ensure_caret_visible_for_hit(hit, &mut edited);
                    let new_text = edited.text.clone();
                    *state_rc.borrow_mut() = edited;
                    self.notify_text_change(f, fid, new_text);
                    request_frame();
                    return true;
                }
            }
        }

        // TextField navigation / edit keys
        if event.event_type == KeyEventType::Down
            && let Some(fid) = self.sched.focused
            && self.handle_text_navigation_key(f, fid, &event.key)
        {
            return true;
        }

        if event.event_type == KeyEventType::Down {
            // Plain text input (non-IME)
            if self.accepts_text_input()
                && let Some(fid) = self.sched.focused
            {
                let mut character = [0; 4];
                let text = composed_text
                    .filter(|text| text.chars().any(|c| !c.is_control()))
                    .or_else(|| match event.key {
                        Key::Character(c) if !c.is_control() => {
                            Some(&*c.encode_utf8(&mut character))
                        }
                        _ => None,
                    });
                if let Some(text) = text {
                    if is_textfield_in_frame(f, fid) && !is_tf_editable(f, fid) {
                        return true;
                    }
                    return self.insert_text_into_focused(text);
                }
            }
        }

        false
    }

    fn display_text_for_state(
        state: &TextFieldState,
    ) -> (String, usize, Option<Box<dyn repose_core::OffsetMapping>>) {
        let caret = state.caret_index();
        let Some(transformation) = state.visual_transformation.clone() else {
            return (state.text.clone(), caret, None);
        };
        let annotated = repose_core::AnnotatedString::new(state.text.clone(), vec![]);
        let transformed = transformation.filter(&annotated);
        let display_caret = transformed.offset_mapping.original_to_transformed(caret);
        (
            transformed.text.text,
            display_caret,
            Some(transformed.offset_mapping),
        )
    }

    fn handle_text_navigation_key(&mut self, frame: &Frame, id: u64, key: &Key) -> bool {
        let Some(hit) = frame.hit_regions.iter().find(|hit| hit.id == id) else {
            return false;
        };
        let state_key = tf_key_of(frame, id);
        let Some(state) = self.textfield_states.get(&state_key) else {
            return false;
        };
        let editable = is_tf_editable(frame, id);
        let metrics = repose_ui::textfield::textfield_metrics(hit);
        let shift = self.modifiers.shift;
        let word = self.modifiers.command;
        let mut edited = state.borrow().clone();
        let (display, display_caret, mapping) = Self::display_text_for_state(&edited);
        let mut changed = false;
        let consumed = match key {
            Key::Backspace => {
                changed = editable
                    && repose_ui::textfield::delete_backward_with_input_transformation(
                        hit,
                        &mut edited,
                    );
                true
            }
            Key::Delete => {
                changed = editable
                    && repose_ui::textfield::delete_forward_with_input_transformation(
                        hit,
                        &mut edited,
                    );
                true
            }
            Key::ArrowLeft => {
                edited.move_cursor(-1, shift, word);
                edited.preferred_x_px = None;
                true
            }
            Key::ArrowRight => {
                edited.move_cursor(1, shift, word);
                edited.preferred_x_px = None;
                true
            }
            Key::ArrowUp if hit.tf_multiline => {
                let (next_display, preferred) =
                    repose_ui::textfield::move_caret_vertical_with_metrics(
                        &display,
                        edited.inner_width.max(1.0),
                        display_caret,
                        -1,
                        edited.preferred_x_px,
                        &metrics,
                    );
                let next = mapping.as_ref().map_or(next_display, |mapping| {
                    mapping.transformed_to_original(next_display)
                });
                set_caret(&mut edited, next, shift);
                edited.preferred_x_px = Some(preferred);
                true
            }
            Key::ArrowDown if hit.tf_multiline => {
                let (next_display, preferred) =
                    repose_ui::textfield::move_caret_vertical_with_metrics(
                        &display,
                        edited.inner_width.max(1.0),
                        display_caret,
                        1,
                        edited.preferred_x_px,
                        &metrics,
                    );
                let next = mapping.as_ref().map_or(next_display, |mapping| {
                    mapping.transformed_to_original(next_display)
                });
                set_caret(&mut edited, next, shift);
                edited.preferred_x_px = Some(preferred);
                true
            }
            Key::PageUp if hit.tf_multiline => {
                let page = (edited.inner_height / metrics.line_height_px.max(1.0)) as i32;
                let (next_display, preferred) =
                    repose_ui::textfield::move_caret_vertical_with_metrics(
                        &display,
                        edited.inner_width.max(1.0),
                        display_caret,
                        -page.max(1),
                        edited.preferred_x_px,
                        &metrics,
                    );
                let next = mapping.as_ref().map_or(next_display, |mapping| {
                    mapping.transformed_to_original(next_display)
                });
                set_caret(&mut edited, next, shift);
                edited.preferred_x_px = Some(preferred);
                true
            }
            Key::PageDown if hit.tf_multiline => {
                let page = (edited.inner_height / metrics.line_height_px.max(1.0)) as i32;
                let (next_display, preferred) =
                    repose_ui::textfield::move_caret_vertical_with_metrics(
                        &display,
                        edited.inner_width.max(1.0),
                        display_caret,
                        page.max(1),
                        edited.preferred_x_px,
                        &metrics,
                    );
                let next = mapping.as_ref().map_or(next_display, |mapping| {
                    mapping.transformed_to_original(next_display)
                });
                set_caret(&mut edited, next, shift);
                edited.preferred_x_px = Some(preferred);
                true
            }
            Key::Home => {
                let next_display = if word {
                    0
                } else if hit.tf_multiline {
                    repose_ui::textfield::line_home_end_with_metrics(
                        &display,
                        edited.inner_width.max(1.0),
                        display_caret,
                        false,
                        &metrics,
                    )
                } else {
                    0
                };
                let next = mapping.as_ref().map_or(next_display, |mapping| {
                    mapping.transformed_to_original(next_display)
                });
                set_caret(&mut edited, next, shift);
                edited.preferred_x_px = None;
                true
            }
            Key::End => {
                let next_display = if word {
                    display.len()
                } else if hit.tf_multiline {
                    repose_ui::textfield::line_home_end_with_metrics(
                        &display,
                        edited.inner_width.max(1.0),
                        display_caret,
                        true,
                        &metrics,
                    )
                } else {
                    display.len()
                };
                let next = mapping.as_ref().map_or(next_display, |mapping| {
                    mapping.transformed_to_original(next_display)
                });
                set_caret(&mut edited, next, shift);
                edited.preferred_x_px = None;
                true
            }
            _ => false,
        };
        if !consumed {
            return false;
        }
        tf_ensure_caret_visible_for_hit(hit, &mut edited);
        let selection_changed =
            hit.tf_selection.is_some() && edited.selection != state.borrow().selection;
        let text = (changed || selection_changed).then(|| edited.text.clone());
        *state.borrow_mut() = edited;
        if let Some(text) = text {
            self.notify_text_change(frame, id, text);
        }
        request_frame();
        true
    }

    /// Dispatch a key event through the compose hierarchy, mirroring
    /// Compose `FocusOwner.dispatchKeyEvent`: resolve the focused key-input
    /// node (falling back to the root when unfocused), then run the preview
    /// tunnel root -> focused and the bubble focused -> root.
    fn dispatch_key_event(&self, f: &Frame, event: &KeyEvent) -> bool {
        let chain = key_ancestor_chain(f, self.sched.focused);
        let hit_by_id: HashMap<u64, &HitRegion> = f.hit_regions.iter().map(|h| (h.id, h)).collect();

        for &id in &chain {
            let Some(hit) = hit_by_id.get(&id) else {
                continue;
            };
            if hit.disabled {
                continue;
            }
            if let Some(cb) = &hit.on_preview_key_event
                && cb(event.clone())
            {
                return true;
            }
        }

        for &id in chain.iter().rev() {
            let Some(hit) = hit_by_id.get(&id) else {
                continue;
            };
            if hit.disabled {
                continue;
            }
            if let Some(cb) = &hit.on_key_event
                && cb(event.clone())
            {
                return true;
            }
        }

        false
    }

    /// Dispatch a shortcut action: widget handler first, then built-in
    /// textfield editing, then the global shortcut map, then focus navigation.
    /// Returns true if the action was consumed.
    pub fn dispatch_action(&mut self, action: repose_core::shortcuts::Action) -> bool {
        // 1) Widget-level handler
        if let Some(f) = &self.frame_cache
            && let Some(fid) = self.sched.focused
            && let Some(hit) = f.hit_regions.iter().find(|h| h.id == fid)
            && let Some(cb) = &hit.on_action
            && cb(action.clone())
        {
            request_frame();
            return true;
        }

        // 1b) Multi-touch gestures missed the focused widget: route to the
        // node under the gesture centroid, walking up until consumed.
        if let Some(center) = gesture_centroid(&action)
            && let Some(f) = &self.frame_cache
            && repose_core::runtime::route_action_to_point(&f.hit_regions, &action, center)
        {
            request_frame();
            return true;
        }

        // 2) Built-in textfield editing (undo/redo/copy/cut/paste/select-all)
        if self.apply_text_editing_action(&action) {
            return true;
        }

        // 3) Global shortcut handler
        if self.handle_shortcut_action(action.clone()) {
            request_frame();
            return true;
        }

        // 4) Focus navigation (Tab / arrows)
        if let Some(f) = self.frame_cache.clone()
            && let Some(new_id) = repose_core::focus::handle_action(&action, &mut self.sched, &f)
        {
            // End any in-flight keyboard press (e.g. Space held on the old focus).
            self.cancel_keyboard_press();
            // Lazy-init + reset the caret blink for the newly focused text field.
            if let Some(hit) = f.hit_regions.iter().find(|h| h.id == new_id)
                && let Some(key) = hit.tf_state_key
            {
                let st = ensure_tf_state(&mut self.textfield_states, key, hit.tf_value.as_str());
                st.borrow_mut().reset_caret_blink();
            }
            request_frame();
            return true;
        }

        false
    }

    /// Apply built-in textfield editing actions (Undo/Redo/SelectAll/Copy/
    /// Cut/Paste) to the focused text field. Returns true if consumed.
    fn apply_text_editing_action(&mut self, action: &repose_core::shortcuts::Action) -> bool {
        use repose_core::shortcuts::Action;
        let Some(fid) = self.sched.focused else {
            return false;
        };
        let Some(f) = self.frame_cache.clone() else {
            return false;
        };
        if !is_tf_hit(&f, fid) {
            return false;
        }
        let key = tf_key_of(&f, fid);
        let Some(state_rc) = self.textfield_states.get(&key).cloned() else {
            return false;
        };
        let hit = f.hit_regions.iter().find(|hit| hit.id == fid);

        match action {
            Action::Undo => {
                if !is_tf_editable(&f, fid) {
                    return true;
                }
                let Some(hit) = hit else {
                    return false;
                };
                let mut edited = state_rc.borrow().clone();
                if !repose_ui::textfield::undo_with_input_transformation(hit, &mut edited) {
                    return false;
                }
                tf_ensure_caret_visible_for_hit(hit, &mut edited);
                let new_text = edited.text.clone();
                *state_rc.borrow_mut() = edited;
                self.notify_text_change(&f, fid, new_text);
                request_frame();
                true
            }
            Action::Redo => {
                if !is_tf_editable(&f, fid) {
                    return true;
                }
                let Some(hit) = hit else {
                    return false;
                };
                let mut edited = state_rc.borrow().clone();
                if !repose_ui::textfield::redo_with_input_transformation(hit, &mut edited) {
                    return false;
                }
                tf_ensure_caret_visible_for_hit(hit, &mut edited);
                let new_text = edited.text.clone();
                *state_rc.borrow_mut() = edited;
                self.notify_text_change(&f, fid, new_text);
                request_frame();
                true
            }
            Action::SelectAll => {
                let mut st = state_rc.borrow_mut();
                let len = st.text.len();
                let previous = st.selection.clone();
                st.selection = 0..len;
                if let Some(hit) = hit {
                    tf_ensure_caret_visible_for_hit(hit, &mut st);
                    drop(st);
                    report_controlled_selection(hit, &state_rc, previous);
                }
                request_frame();
                true
            }
            Action::Copy => {
                if hit.is_some_and(tf_is_sensitive) {
                    return true;
                }
                let st = state_rc.borrow();
                let (a, b) = (
                    st.selection.start.min(st.selection.end),
                    st.selection.start.max(st.selection.end),
                );
                if a == b {
                    return false;
                }
                let slice = st.text.get(a..b).unwrap_or("").to_string();
                drop(st);
                if !slice.is_empty() {
                    repose_core::clipboard::copy_to_clipboard(&slice);
                }
                true
            }
            Action::Cut => {
                if hit.is_some_and(tf_is_sensitive) {
                    return true;
                }
                if !is_tf_editable(&f, fid) {
                    return true;
                }
                let Some(hit) = hit else {
                    return false;
                };
                let mut edited = state_rc.borrow().clone();
                let Some(slice) =
                    repose_ui::textfield::cut_with_input_transformation(hit, &mut edited)
                else {
                    return false;
                };
                tf_ensure_caret_visible_for_hit(hit, &mut edited);
                let new_text = edited.text.clone();
                *state_rc.borrow_mut() = edited;
                repose_core::clipboard::copy_to_clipboard(&slice);
                self.notify_text_change(&f, fid, new_text);
                request_frame();
                true
            }
            Action::Paste => {
                if let Some(txt) = repose_core::clipboard::paste_text() {
                    self.paste_into_focused(&txt);
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    fn cancel_ime_compositions(&mut self) {
        let mut changed = None;
        for (key, state) in &self.textfield_states {
            let mut edited = state.borrow().clone();
            if edited.composition.is_none() {
                continue;
            }
            edited.cancel_composition();
            *state.borrow_mut() = edited;
            changed = Some((*key, self.textfield_states[key].borrow().text.clone()));
        }
        self.ime_preedit = false;
        if let (Some((key, text)), Some(frame)) = (changed, &self.frame_cache)
            && let Some(id) = frame
                .hit_regions
                .iter()
                .find(|hit| hit.tf_state_key.unwrap_or(hit.id) == key)
                .map(|hit| hit.id)
        {
            self.notify_text_change(frame, id, text);
        }
        request_frame();
    }

    /// Process an IME event.
    pub fn handle_ime(&mut self, event: &ImeEvent) {
        if matches!(event, ImeEvent::Cancel) {
            self.cancel_ime_compositions();
        }
        let Some(fid) = self.sched.focused else {
            return;
        };
        let Some(frame) = self.frame_cache.clone() else {
            return;
        };
        if !(is_tf_editable(&frame, fid) && is_textfield_in_frame(&frame, fid)) {
            if let Some(hit) = frame.hit_regions.iter().find(|hit| hit.id == fid)
                && !hit.disabled
                && let Some(cb) = &hit.on_ime
                && cb(event.clone())
            {
                request_frame();
            }
            return;
        }
        if matches!(event, ImeEvent::Cancel) {
            return;
        }
        let key = tf_key_of(&frame, fid);
        let Some(state) = self.textfield_states.get(&key).cloned() else {
            return;
        };
        let hit = frame.hit_regions.iter().find(|hit| hit.id == fid);
        let mut edited = state.borrow().clone();
        let changed = match event {
            ImeEvent::Start => {
                self.ime_preedit = false;
                None
            }
            ImeEvent::Update { text, cursor } => {
                if let Some(hit) = hit {
                    repose_ui::textfield::update_composition_with_input_transformation(
                        hit,
                        &mut edited,
                        text.clone(),
                        *cursor,
                    );
                    tf_ensure_caret_visible_for_hit(hit, &mut edited);
                } else {
                    edited.set_composition(text.clone(), *cursor);
                }
                self.ime_preedit = edited.composition.is_some();
                Some(edited.text.clone())
            }
            ImeEvent::Commit(text) => {
                if let Some(hit) = hit {
                    repose_ui::textfield::commit_composition_with_input_transformation(
                        hit,
                        &mut edited,
                        text.clone(),
                    );
                    tf_ensure_caret_visible_for_hit(hit, &mut edited);
                } else {
                    edited.commit_composition(text.clone());
                }
                self.ime_preedit = false;
                Some(edited.text.clone())
            }
            ImeEvent::Cancel => unreachable!(),
        };
        *state.borrow_mut() = edited;
        if let Some(text) = changed {
            self.notify_text_change(&frame, fid, text);
        }
        request_frame();
    }

    /// Finish the active composition in every field without deleting text.
    /// Used for focus changes and IME disconnects where the confirmed text
    /// must be kept; distinct from cancelling, which discards the preedit.
    pub fn finish_compositions(&mut self) {
        for state_rc in self.textfield_states.values() {
            let mut st = state_rc.borrow_mut();
            if st.composition.is_some() {
                st.finish_composition();
            }
        }
        self.ime_preedit = false;
    }

    /// Handle focus lost (window unfocused, etc.). Physical-key and
    /// mouse-button levels clear too: winit does not deliver key-ups
    /// for keys still down across an alt-tab, so without this the
    /// polled `held_keys` set sticks until the next press of that key.
    pub fn handle_focus_lost(&mut self) {
        self.pointer_inside = false;
        self.sched.window_focused = false;
        self.handle_pointer_cancel();
        self.held_keys.clear();
        self.sched.held_keys.clear();
        self.release_all_mouse_buttons();
        self.sched.touch_points.clear();
        self.key_pressed.clear();
        self.key_long_press.clear();
        self.down_keys.clear();
        self.key_pressed_active = None;
        self.pressed_ids.clear();
        self.scroll_capture_id = None;
        self.last_scroll_at = None;
        self.finish_compositions();
    }

    /// Report one physical key transition (`true` = down). Platform
    /// runners call this from the raw `KeyboardInput` event alongside
    /// the focus-routed `handle_key_with_text`, so `held` reflects
    /// hardware even when no widget has focus.
    pub fn set_physical_key(&mut self, name: &str, down: bool) {
        if down {
            self.held_keys.insert(name.to_string());
        } else {
            self.held_keys.remove(name);
        }
    }

    /// Snapshot of currently held physical keys (debug names).
    pub fn held_physical_keys(&self) -> Vec<String> {
        let mut out: Vec<String> = self.held_keys.iter().cloned().collect();
        out.sort();
        out
    }

    /// True while the named physical key is down (`KeyCode::KeyW`, ...).
    pub fn physical_key_held(&self, name: &str) -> bool {
        self.held_keys.contains(name)
    }

    /// True while the mouse button is down.
    pub fn mouse_button_held(&self, button: PointerButton) -> bool {
        self.held_mouse.contains(&button)
    }

    /// Get or create a text field state by its key.
    pub fn ensure_textfield_state(&mut self, key: u64) -> Rc<RefCell<TextFieldState>> {
        self.textfield_states
            .entry(key)
            .or_insert_with(|| Rc::new(RefCell::new(TextFieldState::new())))
            .clone()
    }

    pub fn ensure_textfield_state_seeded(
        &mut self,
        key: u64,
        seed: &str,
    ) -> Rc<RefCell<TextFieldState>> {
        ensure_tf_state(&mut self.textfield_states, key, seed)
    }

    /// Look up the persistent state key for a visual hit-region id.
    pub fn tf_key_of(&self, visual_id: u64) -> u64 {
        self.frame_cache
            .as_ref()
            .map(|f| tf_key_of(f, visual_id))
            .unwrap_or(visual_id)
    }

    /// True if the given id belongs to a TextField.
    pub fn is_textfield(&self, id: u64) -> bool {
        self.frame_cache
            .as_ref()
            .map(|f| is_textfield_in_frame(f, id))
            .unwrap_or(false)
    }

    /// True if the given id is an enabled, editable text field.
    pub fn is_editable_textfield(&self, id: u64) -> bool {
        self.frame_cache
            .as_ref()
            .map(|f| is_tf_editable(f, id))
            .unwrap_or(false)
    }

    /// True if the given textfield id is multiline.
    pub fn is_multiline(&self, id: u64) -> bool {
        self.frame_cache
            .as_ref()
            .map(|f| is_multiline_id(f, id))
            .unwrap_or(false)
    }

    /// Keyboard hints of the currently focused text field, or defaults if none.
    /// Returns `(purpose, auto_correct, capitalization)` for the platform runner.
    pub fn focused_keyboard_hints(
        &self,
    ) -> (
        repose_core::ImePurposeHint,
        bool,
        repose_core::KeyboardCapitalization,
    ) {
        let defaults = || {
            (
                repose_core::ImePurposeHint::Normal,
                true,
                repose_core::KeyboardCapitalization::Unspecified,
            )
        };
        let Some(fid) = self.sched.focused else {
            return defaults();
        };
        let Some(f) = &self.frame_cache else {
            return defaults();
        };
        match f.hit_regions.iter().find(|h| h.id == fid) {
            Some(hit) => (
                hit.keyboard_type.ime_purpose_hint(),
                hit.auto_correct.unwrap_or(true),
                hit.capitalization,
            ),
            None => defaults(),
        }
    }

    pub fn apply_ime_edit(
        &mut self,
        text: String,
        selection: std::ops::Range<usize>,
        composition: Option<std::ops::Range<usize>>,
    ) {
        let (Some(frame), Some(id)) = (&self.frame_cache, self.sched.focused) else {
            return;
        };
        let Some(hit) = frame.hit_regions.iter().find(|hit| hit.id == id) else {
            return;
        };
        if !is_tf_editable(frame, id) || hit.disabled {
            return;
        }
        let Some(state) = self.textfield_states.get(&hit.tf_state_key.unwrap_or(id)) else {
            return;
        };
        let mut state = state.borrow_mut();
        let previous = state.selection.clone();
        let changed =
            repose_ui::textfield::apply_ime_edit(hit, &mut state, text, selection, composition);
        self.ime_preedit = state.composition.is_some();
        tf_ensure_caret_visible_for_hit(hit, &mut state);
        let value = (changed || hit.tf_selection.is_some() && previous != state.selection)
            .then(|| state.text.clone());
        drop(state);
        if let Some(value) = value {
            self.notify_text_change(frame, id, value);
        }
        request_frame();
    }

    pub fn perform_ime_action(&mut self, action: repose_core::ImeAction) -> bool {
        use repose_core::{ImeAction, shortcuts::Action};
        let (Some(frame), Some(id)) = (&self.frame_cache, self.sched.focused) else {
            return false;
        };
        let Some(hit) = frame.hit_regions.iter().find(|hit| hit.id == id) else {
            return false;
        };
        if !is_tf_editable(frame, id) || hit.disabled {
            return false;
        }
        let Some(state) = self.textfield_states.get(&hit.tf_state_key.unwrap_or(id)) else {
            return false;
        };
        let action = match action {
            ImeAction::Unspecified | ImeAction::Default if !hit.tf_multiline => ImeAction::Done,
            action => action,
        };
        let advance = Cell::new(None);
        repose_ui::textfield::dispatch_textfield_keyboard_action(hit, action, &|| match action {
            ImeAction::Next => advance.set(Some(Action::FocusNext)),
            ImeAction::Previous => advance.set(Some(Action::FocusPrevious)),
            _ => {
                if let Some(on_submit) = &hit.on_text_submit {
                    let text = state.borrow().text.clone();
                    on_submit(text);
                } else if action == ImeAction::Done {
                    repose_core::hide_software_keyboard();
                }
            }
        });
        if let Some(step) = advance.take() {
            self.dispatch_action(step);
        }
        request_frame();
        true
    }

    pub fn focused_ime_action(&self) -> repose_core::text::ImeAction {
        self.frame_cache
            .as_ref()
            .and_then(|frame| {
                self.sched
                    .focused
                    .and_then(|id| frame.hit_regions.iter().find(|hit| hit.id == id))
            })
            .map(|hit| hit.ime_action)
            .unwrap_or_default()
    }

    /// Delete text the soft keyboard removed around the caret, reported as byte
    /// counts before and after the caret. Counts rather than key chords, because
    /// deleting a selection is one operation however long the selection is.
    pub fn delete_surrounding_into_focused(&mut self, before: usize, after: usize) -> bool {
        if self.ime_preedit {
            return false;
        }
        let Some(fid) = self.sched.focused else {
            return false;
        };
        let Some(f) = self.frame_cache.clone() else {
            return false;
        };
        if !(is_textfield_in_frame(&f, fid) && is_tf_editable(&f, fid)) {
            return false;
        }
        let key = tf_key_of(&f, fid);
        let Some(state_rc) = self.textfield_states.get(&key).cloned() else {
            return false;
        };
        let Some(hit) = f.hit_regions.iter().find(|hit| hit.id == fid) else {
            return false;
        };
        let mut edited = state_rc.borrow().clone();
        let changed = repose_ui::textfield::delete_surrounding_with_input_transformation(
            hit,
            &mut edited,
            before,
            after,
        );
        if changed {
            tf_ensure_caret_visible_for_hit(hit, &mut edited);
        }
        let text = changed.then(|| edited.text.clone());
        *state_rc.borrow_mut() = edited;
        if let Some(text) = text {
            self.notify_text_change(&f, fid, text);
        }
        if changed {
            request_frame();
        }
        changed
    }

    /// Insert arbitrary text into the focused text field (composed keyboard
    /// text, clipboard paste, hardware-keyboard fallback, ...).
    /// Returns true if text was inserted.
    ///
    /// Control chars are filtered. Newlines are dropped for single-line fields. Skipped during IME preedit.
    pub fn insert_text_into_focused(&mut self, text: &str) -> bool {
        if text.is_empty() || !self.accepts_text_input() {
            return false;
        }
        let Some(fid) = self.sched.focused else {
            return false;
        };
        let Some(f) = self.frame_cache.clone() else {
            return false;
        };
        if !is_textfield_in_frame(&f, fid) {
            return false;
        }
        if !is_tf_editable(&f, fid) {
            return false;
        }
        let key = tf_key_of(&f, fid);
        let Some(state_rc) = self.textfield_states.get(&key).cloned() else {
            return false;
        };
        let multiline = is_multiline_id(&f, fid);
        let filtered: String = text
            .chars()
            .filter(|c| {
                // Keep newlines for multiline fields; otherwise drop control
                // chars and CR (\n is a control char, so it needs an explicit
                // exception or it never survives for multiline fields).
                (*c == '\n' && multiline) || (!c.is_control() && *c != '\r')
            })
            .collect();
        if filtered.is_empty() {
            return false;
        }
        let new_text = if let Some(hit) = f.hit_regions.iter().find(|hit| hit.id == fid) {
            let mut edited = state_rc.borrow().clone();
            repose_ui::textfield::insert_text_with_input_transformation(
                hit,
                &mut edited,
                &filtered,
                false,
            );
            tf_ensure_caret_visible_for_hit(hit, &mut edited);
            let text = edited.text.clone();
            *state_rc.borrow_mut() = edited;
            text
        } else {
            return false;
        };
        self.notify_text_change(&f, fid, new_text);
        request_frame();
        true
    }

    fn accepts_text_input(&self) -> bool {
        !self.ime_preedit && !self.modifiers.ctrl && !self.modifiers.alt && !self.modifiers.meta
    }

    /// Insert plain text into the focused textfield (winit `key_event.text`,
    /// Android soft-keyboard text, web paste). Alias for
    /// [`Self::insert_text_into_focused`].
    pub fn insert_text(&mut self, text: &str) -> bool {
        self.insert_text_into_focused(text)
    }

    /// Insert text into a focused text field (used for paste). Uses an atomic
    /// (non-mergeable) edit so Ctrl+V doesn't merge with adjacent typing.
    pub fn paste_into_focused(&mut self, text: &str) {
        let Some(fid) = self.sched.focused else {
            return;
        };
        let Some(f) = &self.frame_cache.clone() else {
            return;
        };
        if !is_tf_editable(f, fid) {
            return;
        }
        let key = tf_key_of(f, fid);
        let Some(state_rc) = self.textfield_states.get(&key) else {
            return;
        };
        let Some(hit) = f.hit_regions.iter().find(|hit| hit.id == fid) else {
            return;
        };
        let filtered: String = text
            .chars()
            .filter(|c| (*c == '\n' && hit.tf_multiline) || (!c.is_control() && *c != '\r'))
            .collect();
        if filtered.is_empty() {
            return;
        }
        let new_text = {
            let mut edited = state_rc.borrow().clone();
            repose_ui::textfield::insert_text_with_input_transformation(
                hit,
                &mut edited,
                &filtered,
                true,
            );
            tf_ensure_caret_visible_for_hit(hit, &mut edited);
            let text = edited.text.clone();
            *state_rc.borrow_mut() = edited;
            text
        };
        self.notify_text_change(f, fid, new_text);
        request_frame();
    }

    /// Process a gamepad event: mirror connection/button/axis state into
    /// [`ReposeRuntime::gamepads`]. Sticks, shoulders and face extras stay raw
    /// gameplay input for the game to read from [`ReposeRuntime::gamepads`].
    ///
    /// Returns `true` when the event drove UI navigation.
    pub fn handle_gamepad(&mut self, event: &GamepadEvent) -> bool {
        match event {
            GamepadEvent::Connected {
                id,
                name,
                vendor_id,
                product_id,
            } => {
                self.gamepads.insert(
                    id.0,
                    GamepadPad {
                        id: id.0,
                        name: name.clone(),
                        vendor_id: *vendor_id,
                        product_id: *product_id,
                        ..GamepadPad::default()
                    },
                );
                request_frame();
                false
            }
            GamepadEvent::Disconnected { id } => {
                self.gamepads.remove(&id.0);
                self.sensors.retain(|(pad, _), _| *pad != id.0);
                request_frame();
                false
            }
            GamepadEvent::Button {
                id,
                button,
                pressed,
            } => {
                let changed = if let Some(pad) = self.gamepads.get_mut(&id.0) {
                    if *pressed {
                        pad.pressed.insert(*button)
                    } else {
                        pad.pressed.remove(button)
                    }
                } else {
                    false
                };
                if changed {
                    repose_core::request_frame();
                }
                if *pressed {
                    let _ = repose_core::request_input_mode(repose_core::InputMode::Keyboard);
                }
                let key = match button {
                    GamepadButton::South => Key::Space,
                    GamepadButton::East => Key::Escape,
                    GamepadButton::Start => Key::Enter,
                    GamepadButton::DPadUp => Key::ArrowUp,
                    GamepadButton::DPadDown => Key::ArrowDown,
                    GamepadButton::DPadLeft => Key::ArrowLeft,
                    GamepadButton::DPadRight => Key::ArrowRight,
                    _ => return false,
                };
                let synthetic = KeyEvent {
                    key,
                    modifiers: self.modifiers,
                    is_repeat: false,
                    event_type: if *pressed {
                        KeyEventType::Down
                    } else {
                        KeyEventType::Up
                    },
                    utf16_code_point: 0,
                    physical: None,
                };
                self.handle_key(&synthetic)
            }
            GamepadEvent::Axis { id, axis, value } => {
                if let Some(pad) = self.gamepads.get_mut(&id.0)
                    && pad.axes.insert(*axis, *value) != Some(*value)
                {
                    repose_core::request_frame();
                }
                false
            }
        }
    }

    /// Queue a dual-motor rumble for `id` (SDL-style: low = strong motor,
    /// high = weak motor, 0.0..=1.0, `duration_ms`). The platform runner
    /// drains the queue each frame into `GamepadBackend::set_rumble`.
    /// A `duration_ms` of 0 stops. No-op when the pad is unknown.
    pub fn request_rumble(
        &mut self,
        id: repose_core::input::GamepadId,
        low_freq: f32,
        high_freq: f32,
        duration_ms: u32,
    ) {
        self.pending_rumble.push((
            id.0,
            low_freq.clamp(0.0, 1.0),
            high_freq.clamp(0.0, 1.0),
            duration_ms,
        ));
    }

    /// Queue a rumble stop for `id`.
    pub fn stop_rumble(&mut self, id: repose_core::input::GamepadId) {
        self.pending_rumble.push((id.0, 0.0, 0.0, 0));
    }

    /// Drain queued rumble requests (platform runners call this after `poll`).
    /// [`repose_core::rumble`] entries broadcast to every connected pad.
    pub fn take_rumble_requests(&mut self) -> Vec<(u32, f32, f32, u32)> {
        let mut requests = std::mem::take(&mut self.pending_rumble);
        let global = repose_core::rumble::take();
        if !global.is_empty() {
            let pads: Vec<u32> = self.gamepads.keys().copied().collect();
            for (low, high, duration_ms) in global {
                for &id in &pads {
                    requests.push((id, low, high, duration_ms));
                }
            }
        }
        requests
    }

    /// Record a motion-sensor reading for `id` (platform runners call this
    /// once per polled sample). A frame is requested only once the reading
    /// moves past its deadband, compared against the reading that last asked
    /// for one: resting noise then cannot pin the app at display rate, while
    /// slow drift keeps accumulating until it counts as motion.
    pub fn handle_sensor_sample(&mut self, id: GamepadId, sample: SensorSample) {
        let key = (id.0, sample.kind);
        let deadband = match sample.kind {
            SensorKind::Gyroscope => SENSOR_GYRO_DEADBAND,
            SensorKind::Accelerometer => SENSOR_ACCEL_DEADBAND,
        };
        let moved = self.sensors.get(&key).is_none_or(|stored| {
            sample
                .data
                .iter()
                .zip(stored)
                .any(|(now, was)| (now - was).abs() > deadband)
        });
        if moved {
            self.sensors.insert(key, sample.data);
            request_frame();
        }
    }

    /// Reading for `id`'s `kind`, or `None` while the pad has never reported
    /// it. Gyroscope values are degrees per second, accelerometer values g,
    /// both in the device frame. A reading holds until the sensor moves past
    /// its deadband, so a resting pad reports a stable value instead of noise.
    pub fn gamepad_sensor(&self, id: GamepadId, kind: SensorKind) -> Option<[f32; 3]> {
        self.sensors.get(&(id.0, kind)).copied()
    }

    /// Which sensors `id` has reported, in gyroscope-then-accelerometer order.
    pub fn gamepad_sensor_kinds(&self, id: GamepadId) -> Vec<SensorKind> {
        [SensorKind::Gyroscope, SensorKind::Accelerometer]
            .into_iter()
            .filter(|kind| self.sensors.contains_key(&(id.0, *kind)))
            .collect()
    }

    /// Vendor and product ids of a connected pad, `None` while it is not
    /// connected. Both `0` where the platform reports no ids.
    pub fn gamepad_vendor_product(&self, id: GamepadId) -> Option<(u16, u16)> {
        self.gamepads
            .get(&id.0)
            .map(|pad| (pad.vendor_id, pad.product_id))
    }

    /// Resolve a sensor driver's device name to a connected pad. Sensor nodes
    /// are separate from the pad node, so they are matched by name: exact
    /// first, then case- and punctuation-insensitively, since drivers append
    /// interface suffixes ("Wireless Controller (Vendor: 054c)"). Ambiguous
    /// names resolve to nothing rather than picking a pad at random.
    pub fn gamepad_id_by_sensor_device(&self, device: &str) -> Option<GamepadId> {
        let exact: Vec<u32> = self
            .gamepads
            .iter()
            .filter(|(_, pad)| pad.name == device)
            .map(|(id, _)| *id)
            .collect();
        if exact.len() == 1 {
            return Some(GamepadId(exact[0]));
        }
        if !exact.is_empty() {
            return None;
        }
        let needle = repose_core::input::normalize_device_name(device);
        let matches: Vec<u32> = self
            .gamepads
            .iter()
            .filter(|(_, pad)| repose_core::input::normalize_device_name(&pad.name) == needle)
            .map(|(id, _)| *id)
            .collect();
        if matches.len() == 1 {
            Some(GamepadId(matches[0]))
        } else {
            None
        }
    }

    /// Process a key event with an optional host-composed `text` payload
    /// (winit `key_event.text`, Android soft-keyboard text, ...).
    ///
    /// The key event is dispatched first; printable text is inserted only
    /// when no handler consumed it.
    pub fn handle_key_with_text(&mut self, event: &KeyEvent, composed_text: Option<&str>) -> bool {
        self.handle_key_event(event, composed_text)
    }

    pub(crate) fn touch_scroll_axis(&self, tid: u64, delta: Vec2, slop: f32) -> Option<ScrollAxis> {
        let mut has_axis = false;
        for target in self.touch_targets.get(&tid).into_iter().flatten() {
            let hit = target.hit();
            if hit.disabled || (hit.on_scroll.is_none() && hit.on_scroll_with_source.is_none()) {
                continue;
            }
            let Some(axis) = hit.scroll_axis else {
                continue;
            };
            has_axis = true;
            let travel = axis.project(delta);
            if travel.x.hypot(travel.y) >= slop {
                return Some(axis);
            }
        }
        (!has_axis && delta.x.hypot(delta.y) >= slop).then_some(ScrollAxis::Both)
    }

    pub(crate) fn handle_touch_scroll(&mut self, tid: u64, delta: Vec2) -> Option<u64> {
        let targets = self.touch_targets.get(&tid)?;
        let mut remaining = delta;
        let mut owner = None;
        for target in targets {
            let hit = target.hit();
            if !hit.disabled
                && hit
                    .scroll_axis
                    .is_none_or(|axis| axis.project(remaining) != Vec2::ZERO)
                && let Some(leftover) =
                    run_scroll_handler(hit, remaining, repose_core::input::ScrollSource::Touch)
            {
                if (remaining.x - leftover.x).abs() > 0.001
                    || (remaining.y - leftover.y).abs() > 0.001
                {
                    owner.get_or_insert(hit.id);
                }
                remaining = leftover;
                if remaining.x.abs() <= 0.001 && remaining.y.abs() <= 0.001 {
                    break;
                }
            }
        }
        if let Some(id) = owner {
            if self.touch_scroll_owner.is_none() {
                self.touch_scroll_owner = Some(id);
                self.cancel_press_before_scroll(tid, Some(id));
            }
            request_frame();
        }
        owner
    }

    pub(crate) fn touch_scroll_owner(&self) -> Option<u64> {
        self.touch_scroll_owner
    }

    pub(crate) fn stop_touch_scroll(&mut self, velocity: Vec2) {
        if let Some(owner) = self.touch_scroll_owner.take()
            && let Some(tid) = self.touch_primary
            && let Some(release) = self.touch_scroll_release(tid, owner)
        {
            release(velocity);
        }
    }

    pub(crate) fn touch_scroll_release(&self, tid: u64, id: u64) -> Option<&Rc<dyn Fn(Vec2)>> {
        self.touch_targets
            .get(&tid)
            .and_then(|targets| targets.iter().find(|target| target.id() == id))
            .and_then(|target| target.hit().on_scroll_stopped.as_ref())
    }

    pub fn handle_scroll_at(
        &mut self,
        pos: Vec2,
        delta: Vec2,
        scroll_capture: Option<u64>,
    ) -> (bool, Option<u64>) {
        let Some(f) = &self.frame_cache else {
            return (false, scroll_capture);
        };
        let (consumed, cap) = dispatch_scroll(
            f,
            pos,
            delta,
            scroll_capture,
            repose_core::input::ScrollSource::Touch,
        );
        if consumed {
            request_frame();
        }
        (consumed, cap)
    }

    /// Next caret blink edge (`Instant`) for the focused text field, if any.
    /// Internal - platform should use `next_wakeup_deadline()` instead.
    fn next_caret_blink_deadline(&self) -> Option<web_time::Instant> {
        let fid = self.sched.focused?;
        let frame = self.frame_cache.as_ref()?;
        let hit = frame.hit_regions.iter().find(|h| h.id == fid)?;
        let key = hit.tf_state_key?;
        self.textfield_states
            .get(&key)?
            .borrow()
            .next_blink_deadline()
    }

    fn next_gesture_deadline(&self) -> Option<web_time::Instant> {
        [
            self.taps.deadline(),
            self.key_long_press
                .values()
                .filter(|(_, _, fired)| !*fired)
                .map(|(_, at, _)| *at + web_time::Duration::from_millis(LONG_PRESS_MS as u64))
                .min(),
            repose_ui::scrollbar_repeat::track_repeat_deadline(),
            repose_ui::scrollbar_fade::scrollbar_fade_deadline(),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Centralized wakeup helper for platform runners (caret, snackbar, timers, etc.).
    /// Debounced entries live on the shared timer queue, so `timer` covers them.
    pub fn next_wakeup_deadline(&self) -> Option<web_time::Instant> {
        [
            self.next_caret_blink_deadline(),
            self.next_gesture_deadline(),
            repose_ui::overlay::SnackbarController::next_deadline(),
            repose_core::timer::next_deadline(),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Whether a scheduled wakeup is due at `now` (deadline <= now).
    pub fn is_wakeup_due(&self, now: web_time::Instant) -> bool {
        self.next_wakeup_deadline().is_some_and(|d| d <= now)
    }

    /// Whether a caret blink edge is due at `now` (deadline <= now).
    /// Deprecated: use `is_wakeup_due`.
    pub fn is_caret_blink_due(&self, now: web_time::Instant) -> bool {
        self.is_wakeup_due(now)
    }

    /// Desktop-style deadline with idle keep-alive fallback.
    /// `idle_cap` is the maximum time the host should sleep without a
    /// scheduled wakeup (e.g. 1s on desktop to handle tray Deeplinks).
    pub fn next_frame_deadline(
        &self,
        now: web_time::Instant,
        idle_cap: web_time::Duration,
    ) -> web_time::Instant {
        self.next_wakeup_deadline().unwrap_or(now + idle_cap)
    }

    /// Tick host-facing overlays (snackbar timeouts) and timers (including
    /// debounced entries, which live on the shared timer queue).
    /// Call once per redraw.
    pub fn tick_overlays(&self) {
        repose_ui::overlay::SnackbarController::tick_all();
        repose_core::timer::poll();
    }

    /// Get the cursor suggestion (set during pointer-move handling).
    pub fn cursor_suggestion(&self) -> Option<CursorIcon> {
        self.cursor.clone()
    }

    /// Take the cursor suggestion (clears it).
    pub fn take_cursor_suggestion(&mut self) -> Option<CursorIcon> {
        self.cursor.take()
    }

    /// Ask the runner for borderless fullscreen on or off, as dock and
    /// handheld mode switches need. Read back with
    /// [`take_fullscreen_request`](Self::take_fullscreen_request).
    ///
    /// Kept here as well as on the scheduler because the two are the same
    /// request: the field lives on [`Scheduler`] so a game holding only a
    /// scheduler can ask for the same thing, and these are the shell's own way
    /// in to it.
    pub fn request_fullscreen(&mut self, fullscreen: bool) {
        self.sched.request_fullscreen(fullscreen);
    }

    /// Whether the window is currently fullscreen, as far as requests go.
    pub fn fullscreen(&self) -> Option<bool> {
        self.sched.fullscreen_request
    }

    /// Take the pending fullscreen request (clears it).
    pub fn take_fullscreen_request(&mut self) -> Option<bool> {
        self.sched.fullscreen_request.take()
    }

    fn move_cursor_suggestion(&self) -> Option<CursorIcon> {
        self.frame_cursor_override
            .clone()
            .or_else(|| self.cursor.clone())
    }
}

impl Default for ReposeRuntime {
    fn default() -> Self {
        Self::new()
    }
}

/// Inner compose frame logic (no dependency on repose-platform).
pub fn compose_frame_inner<F>(
    sched: &mut Scheduler,
    root_fn: &mut F,
    scale: f32,
    size_px_u32: (u32, u32),
    hover_id: Option<u64>,
    pressed_ids: &HashSet<u64>,
    tf_states: &HashMap<u64, Rc<RefCell<TextFieldState>>>,
) -> Frame
where
    F: FnMut(&mut Scheduler) -> View,
{
    compose_frame_inner_with_ancestors(
        sched,
        root_fn,
        scale,
        size_px_u32,
        hover_id,
        &std::collections::HashSet::new(),
        pressed_ids,
        tf_states,
    )
}

pub fn compose_frame_inner_with_ancestors<F>(
    sched: &mut Scheduler,
    root_fn: &mut F,
    scale: f32,
    size_px_u32: (u32, u32),
    hover_id: Option<u64>,
    hover_ancestors: &std::collections::HashSet<u64>,
    pressed_ids: &HashSet<u64>,
    tf_states: &HashMap<u64, Rc<RefCell<TextFieldState>>>,
) -> Frame
where
    F: FnMut(&mut Scheduler) -> View,
{
    repose_core::runtime::bump_composition_count();
    let overlay = repose_ui::overlay::ambient_overlay();
    let previous_modal = overlay.as_ref().and_then(|overlay| overlay.active_modal());
    let previous_focus = sched.focused;
    for requested_id in repose_core::runtime::drain_focus_requests() {
        if requested_id == repose_core::runtime::CLEAR_FOCUS_MARKER {
            sched.focused = None;
            continue;
        }
        sched.focused = Some(requested_id);
    }

    set_density_default(Density { scale });
    let density = repose_core::locals::effective_density_scale();
    let width = size_px_u32.0 as f32 / density;
    let height = size_px_u32.1 as f32 / density;
    if width >= 10.0 && height >= 10.0 {
        repose_core::locals::set_window_container_size(width, height);
    }

    let current_focused = sched.focused;

    let frame = sched.repose(
        move |s: &mut Scheduler| with_density(Density { scale }, || (root_fn)(s)),
        {
            let hover_ancestors = hover_ancestors.clone();
            let pressed_ids = pressed_ids.clone();
            move |view, _size| {
                let interactions = Interactions {
                    hover: hover_id,
                    hover_ancestors: hover_ancestors.clone(),
                    pressed: pressed_ids.clone(),
                };
                with_density(Density { scale }, || {
                    layout_and_paint(view, size_px_u32, tf_states, &interactions, current_focused)
                })
            }
        },
    );

    repose_core::runtime::reconcile_focus_capture(&frame.focus_chain);
    for requested_id in repose_core::runtime::drain_focus_requests() {
        if requested_id == repose_core::runtime::CLEAR_FOCUS_MARKER {
            sched.focused = None;
        } else if frame.focus_chain.contains(&requested_id) {
            sched.focused = Some(requested_id);
        }
    }

    let remaps = repose_core::runtime::take_focus_target_remaps();
    if let Some(fid) = sched.focused
        && !frame.focus_chain.contains(&fid)
    {
        // A keyed subtree (e.g. a Dialog's measure/probe regenerated when the
        // IME inset changes) can reassign layout view ids. If a FocusRequester
        // that was pointing at the now-stale focused id has moved to a new id
        // that is in this frame's chain, follow it instead of dropping focus.
        // Dropping focus here hides the soft keyboard mid-edit on Android.
        let remapped = remaps
            .iter()
            .copied()
            .find(|(old, new)| *old == fid && frame.focus_chain.contains(new))
            .map(|(_, new)| new);
        sched.focused = remapped;
    }
    if let Some(overlay) = overlay {
        overlay.reconcile_focus(
            previous_modal,
            previous_focus,
            &mut sched.focused,
            &frame.focus_chain,
            &remaps,
        );
    }

    frame
}

/// Compose `FocusOwner.dispatchKeyEvent` chain: focused node up through its
/// hit-region ancestors, root first. Empty when nothing is focused.
fn key_ancestor_chain(f: &Frame, focused: Option<u64>) -> Vec<u64> {
    let parent_of: HashMap<u64, Option<u64>> =
        f.hit_regions.iter().map(|h| (h.id, h.parent)).collect();
    let Some(mut cur) = focused.filter(|id| parent_of.contains_key(id)) else {
        return Vec::new();
    };
    let mut chain = vec![cur];
    while let Some(parent) = parent_of.get(&cur).copied().flatten() {
        if chain.contains(&parent) {
            break;
        }
        chain.push(parent);
        cur = parent;
    }
    chain.reverse();
    chain
}

fn hover_chain_for(frame: Option<&Frame>, hover: Option<u64>) -> std::collections::HashSet<u64> {
    let Some(f) = frame else {
        return std::collections::HashSet::new();
    };
    let Some(mut cur) = hover else {
        return std::collections::HashSet::new();
    };
    let map: std::collections::HashMap<u64, Option<u64>> =
        f.hit_regions.iter().map(|h| (h.id, h.parent)).collect();
    let mut set = std::collections::HashSet::new();
    loop {
        set.insert(cur);
        if let Some(Some(parent)) = map.get(&cur).copied() {
            cur = parent;
        } else {
            break;
        }
    }
    set
}

fn dispatch_hover_change_bubbled(
    frame: Option<&Frame>,
    leave_map: &HashMap<u64, repose_ui::HitRegionSnapshot>,
    hover_id: &mut Option<u64>,
    hover_ancestors: &mut std::collections::HashSet<u64>,
    new_hover: Option<u64>,
    pos: Vec2,
    modifiers: Modifiers,
) {
    let old_hover = *hover_id;
    let mut old_chain = hover_ancestors.clone();
    if let Some(id) = old_hover {
        old_chain.insert(id);
    }
    let new_chain = hover_chain_for(frame, new_hover);
    if old_chain == new_chain {
        return;
    }
    for leave_id in old_chain.difference(&new_chain) {
        let current = frame.and_then(|f| f.hit_regions.iter().find(|h| h.id == *leave_id));
        if let Some(hit) = current
            && let Some(cb) = &hit.on_pointer_leave
        {
            let mut pe = PointerEvent::new(
                PointerId(0),
                PointerKind::Mouse,
                PointerEventKind::Leave,
                pos,
                1.0,
                modifiers,
            );
            let (origin, local) = repose_ui::hit_region_pointer_coordinates(hit, pos);
            pe.origin = origin;
            pe.position = local;
            cb(pe);
            continue;
        }
        if let Some(snapshot) = leave_map.get(leave_id)
            && let Some(callback) = &snapshot.hit().on_pointer_leave
        {
            let mut pe = PointerEvent::new(
                PointerId(0),
                PointerKind::Mouse,
                PointerEventKind::Leave,
                pos,
                1.0,
                modifiers,
            );
            let (origin, local) = snapshot.pointer_coordinates(pos);
            pe.origin = origin;
            pe.position = local;
            callback(pe);
        }
    }
    for enter_id in new_chain.difference(&old_chain) {
        if let Some(f) = frame
            && let Some(h) = f.hit_regions.iter().find(|h| h.id == *enter_id)
            && let Some(cb) = &h.on_pointer_enter
        {
            let mut pe = PointerEvent::new(
                PointerId(0),
                PointerKind::Mouse,
                PointerEventKind::Enter,
                pos,
                1.0,
                modifiers,
            );
            let (origin, local) = repose_ui::hit_region_pointer_coordinates(h, pos);
            pe.origin = origin;
            pe.position = local;
            cb(pe);
        }
    }
    *hover_id = new_hover;
    hover_ancestors.clear();
    for id in &new_chain {
        if Some(*id) != new_hover {
            hover_ancestors.insert(*id);
        }
    }
}

pub fn is_textfield_in_frame(f: &Frame, id: u64) -> bool {
    f.semantics_nodes
        .iter()
        .any(|n| n.id == id && n.role == repose_core::semantics::Role::TextField)
}

pub fn is_textfield_in_frame_cache(frame_cache: &Option<Rc<Frame>>, id: u64) -> bool {
    if let Some(f) = frame_cache {
        is_textfield_in_frame(f, id)
    } else {
        false
    }
}

pub fn hit_index_by_id(frame: &Frame, id: u64) -> Option<usize> {
    frame.hit_regions.iter().position(|h| h.id == id)
}

fn is_multiline_id(f: &Frame, id: u64) -> bool {
    f.hit_regions
        .iter()
        .find(|h| h.id == id)
        .map(|h| h.tf_multiline)
        .unwrap_or(false)
}

/// `enabled=false` rejects edits. `readOnly` also rejects
/// edits but keeps selection/focus/copy working.
fn tf_can_edit(hit: &HitRegion) -> bool {
    hit.tf_enabled && !hit.tf_read_only
}

/// Movement a sensor must show before the app is asked to redraw, in the
/// units [`ReposeRuntime::gamepad_sensor`] reports. Each sits above its
/// drivers' resting noise and per-count quantization (gyro 0.5 °/s against
/// hid-steam's 0.0625 °/s per count, accel 0.02 g against hid-sony's 0.0088
/// g), so a connected but untouched pad lets the app idle.
const SENSOR_GYRO_DEADBAND: f32 = 0.5;
const SENSOR_ACCEL_DEADBAND: f32 = 0.02;

fn tf_is_sensitive(hit: &HitRegion) -> bool {
    hit.tf_sensitive || hit.keyboard_type.is_password()
}

fn is_tf_editable(f: &Frame, id: u64) -> bool {
    f.hit_regions
        .iter()
        .find(|h| h.id == id)
        .is_some_and(tf_can_edit)
}

fn tf_key_of(frame: &Frame, visual_id: u64) -> u64 {
    if let Some(i) = frame.hit_regions.iter().position(|h| h.id == visual_id) {
        let hr = &frame.hit_regions[i];
        return hr.tf_state_key.unwrap_or(hr.id);
    }
    visual_id
}

fn set_caret(state: &mut TextFieldState, position: usize, extend: bool) {
    if extend {
        state.selection.end = position;
    } else {
        state.selection = position..position;
    }
}

impl ReposeRuntime {
    fn notify_text_change(&self, f: &Frame, id: u64, text: String) {
        let Some(h) = f.hit_regions.iter().find(|h| h.id == id) else {
            return;
        };
        let Some(cb) = &h.on_text_change else {
            return;
        };
        let selection = h
            .tf_state_key
            .and_then(|key| self.textfield_states.get(&key))
            .map(|state| state.borrow().selection.clone())
            .unwrap_or(0..0);
        cb(text, selection);
    }
}

fn report_controlled_selection(
    hit: &HitRegion,
    state: &RefCell<TextFieldState>,
    previous: std::ops::Range<usize>,
) {
    if hit.tf_selection.is_some()
        && let Some(callback) = &hit.on_text_change
    {
        let state = state.borrow();
        if previous != state.selection {
            let value = (state.text.clone(), state.selection.clone());
            drop(state);
            callback(value.0, value.1);
        }
    }
}

fn tf_ensure_caret_visible_for_hit(hit: &HitRegion, state: &mut TextFieldState) {
    let metrics = repose_ui::textfield::textfield_metrics(hit);
    tf_ensure_caret_visible_with_metrics(state, hit.tf_multiline, &metrics);
}

fn tf_ensure_caret_visible_with_metrics(
    state: &mut TextFieldState,
    is_multiline: bool,
    metrics: &repose_ui::textfield::TextFieldMetrics,
) {
    repose_ui::textfield::ensure_caret_visible_with_metrics(state, is_multiline, metrics);
}

fn index_for_x_bytes_vt(
    state: &TextFieldState,
    metrics: &repose_ui::textfield::TextFieldMetrics,
    x_px: f32,
) -> usize {
    if let Some(transformation) = &state.visual_transformation {
        let annotated = repose_core::AnnotatedString::new(state.text.clone(), vec![]);
        let transformed = transformation.filter(&annotated);
        let display = repose_ui::textfield::index_for_x_bytes_with_config(
            transformed.text.as_str(),
            metrics.font_px,
            x_px,
            metrics.measure_config(),
        );
        transformed.offset_mapping.transformed_to_original(display)
    } else {
        repose_ui::textfield::index_for_x_bytes_with_config(
            &state.text,
            metrics.font_px,
            x_px,
            metrics.measure_config(),
        )
    }
}

fn index_for_xy_bytes_vt(
    state: &TextFieldState,
    metrics: &repose_ui::textfield::TextFieldMetrics,
    wrap_width: f32,
    x_px: f32,
    y_px: f32,
) -> usize {
    if let Some(transformation) = &state.visual_transformation {
        let annotated = repose_core::AnnotatedString::new(state.text.clone(), vec![]);
        let transformed = transformation.filter(&annotated);
        let display = repose_ui::textfield::index_for_xy_bytes_with_metrics(
            transformed.text.as_str(),
            wrap_width,
            x_px,
            y_px,
            metrics,
        );
        transformed.offset_mapping.transformed_to_original(display)
    } else {
        repose_ui::textfield::index_for_xy_bytes_with_metrics(
            &state.text,
            wrap_width,
            x_px,
            y_px,
            metrics,
        )
    }
}

/// Dispatch scroll to scroll consumers. Returns (consumed, optional capture id).
fn dispatch_scroll(
    frame: &Frame,
    pos: Vec2,
    delta: Vec2,
    scroll_capture: Option<u64>,
    source: repose_core::input::ScrollSource,
) -> (bool, Option<u64>) {
    let mut remaining = delta;
    let mut first_consumer: Option<u64> = None;
    if let Some(cid) = scroll_capture
        && let Some(hit) = frame
            .hit_regions
            .iter()
            .find(|h| h.id == cid && !h.disabled)
        && let Some(leftover) = run_scroll_handler(hit, delta, source)
    {
        if (delta.x - leftover.x).abs() > 0.001 || (delta.y - leftover.y).abs() > 0.001 {
            first_consumer = Some(cid);
        }
        remaining = leftover;
        if remaining.x.abs() <= 0.001 && remaining.y.abs() <= 0.001 {
            return (true, Some(cid));
        }
    }

    let mut consumed_any = first_consumer.is_some();
    for id in repose_ui::hit_test_frame_regions(frame, pos) {
        if Some(id) == scroll_capture {
            continue;
        }
        let Some(hit) = frame
            .hit_regions
            .iter()
            .find(|hit| hit.id == id && !hit.disabled)
        else {
            continue;
        };
        if remaining.x.abs() <= 0.001 && remaining.y.abs() <= 0.001 {
            break;
        }
        if let Some(leftover) = run_scroll_handler(hit, remaining, source) {
            let before = remaining;
            if (before.x - leftover.x).abs() > 0.001 || (before.y - leftover.y).abs() > 0.001 {
                consumed_any = true;
                if first_consumer.is_none() {
                    first_consumer = Some(hit.id);
                }
            }
            remaining = leftover;
        }
    }
    if consumed_any {
        (true, first_consumer)
    } else {
        (false, None)
    }
}

/// Walk a target's hit-region ancestors and dispatch the scroll delta each
/// scroll container needs to reveal it. The target rect is translated by the
/// delta each ancestor actually consumes so higher containers see the updated
/// position.
fn bring_target_into_view(hits: &[HitRegion], target_id: u64) {
    let Some(target) = hits
        .iter()
        .find(|h| h.id == target_id && !h.disabled && h.visible != Some(false))
    else {
        return;
    };
    let mut rect = target.rect;
    let mut current = target.parent;
    let mut seen = HashSet::new();
    while let Some(id) = current {
        if !seen.insert(id) {
            break;
        }
        let Some(hit) = hits.iter().find(|h| h.id == id) else {
            break;
        };
        if hit.on_scroll.is_some() || hit.on_scroll_with_source.is_some() {
            let delta = repose_core::scroll::scroll_delta_to_reveal(
                rect,
                hit.rect,
                repose_core::scroll::ScrollAxis::Both,
            );
            if delta.x.abs() > 0.5 || delta.y.abs() > 0.5 {
                if let Some(leftover) =
                    run_scroll_handler(hit, delta, repose_core::input::ScrollSource::Wheel)
                {
                    let consumed_x = delta.x - leftover.x;
                    let consumed_y = delta.y - leftover.y;
                    rect.x -= consumed_x;
                    rect.y -= consumed_y;
                }
            }
        }
        current = hit.parent;
    }
}

/// Invoke whichever scroll handler a hit region installed, returning the
/// unconsumed remainder. `on_scroll_with_source` wins when both are present.
fn run_scroll_handler(
    hit: &HitRegion,
    delta: Vec2,
    source: repose_core::input::ScrollSource,
) -> Option<Vec2> {
    if let Some(cb) = &hit.on_scroll_with_source {
        return Some(cb(delta, source));
    }
    hit.on_scroll.as_ref().map(|cb| cb(delta))
}

#[cfg(test)]
mod scroll_source_tests {
    use super::*;
    use repose_core::input::ScrollSource;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A frame with one source-aware region that records every source it sees
    /// and swallows the whole delta.
    fn recording_frame(id: u64) -> (Frame, Rc<RefCell<Vec<ScrollSource>>>) {
        let seen: Rc<RefCell<Vec<ScrollSource>>> = Rc::new(RefCell::new(Vec::new()));
        let recorder = seen.clone();
        let frame = Frame {
            scene: Default::default(),
            hit_regions: vec![HitRegion {
                id,
                rect: repose_core::Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 200.0,
                    h: 200.0,
                },
                on_scroll_with_source: Some(Rc::new(move |_d: Vec2, s: ScrollSource| {
                    recorder.borrow_mut().push(s);
                    // Consume everything, so dispatch reports the region as hit.
                    Vec2 { x: 0.0, y: 0.0 }
                })),
                ..Default::default()
            }],
            semantics_nodes: vec![],
            focus_chain: vec![id],
        };
        (frame, seen)
    }

    #[test]
    fn dispatch_passes_the_source_through_to_the_handler() {
        let (frame, seen) = recording_frame(1);
        let pos = Vec2 { x: 50.0, y: 50.0 };
        let delta = Vec2 { x: 0.0, y: 4.0 };

        let (consumed, _) = dispatch_scroll(&frame, pos, delta, None, ScrollSource::Wheel);
        assert!(consumed, "handler consumed the delta");
        let (consumed, _) = dispatch_scroll(&frame, pos, delta, None, ScrollSource::Touch);
        assert!(consumed);

        assert_eq!(
            *seen.borrow(),
            vec![ScrollSource::Wheel, ScrollSource::Touch]
        );
    }

    #[test]
    fn legacy_on_scroll_still_runs_and_reports_its_leftover() {
        let hit = HitRegion {
            id: 3,
            on_scroll: Some(Rc::new(|d: Vec2| Vec2 { x: 0.0, y: d.y })),
            ..Default::default()
        };
        let leftover = run_scroll_handler(&hit, Vec2 { x: 7.0, y: 5.0 }, ScrollSource::Touch);
        assert_eq!(leftover, Some(Vec2 { x: 0.0, y: 5.0 }));
    }

    #[test]
    fn source_aware_handler_takes_precedence_over_legacy() {
        let legacy = Rc::new(RefCell::new(0u32));
        let aware = Rc::new(RefCell::new(0u32));
        let (legacy_cb, aware_cb) = (legacy.clone(), aware.clone());
        let hit = HitRegion {
            id: 4,
            on_scroll: Some(Rc::new(move |d: Vec2| {
                *legacy_cb.borrow_mut() += 1;
                d
            })),
            on_scroll_with_source: Some(Rc::new(move |d: Vec2, _s: ScrollSource| {
                *aware_cb.borrow_mut() += 1;
                d
            })),
            ..Default::default()
        };
        run_scroll_handler(&hit, Vec2 { x: 1.0, y: 1.0 }, ScrollSource::Wheel);
        assert_eq!(*aware.borrow(), 1, "source-aware handler runs");
        assert_eq!(*legacy.borrow(), 0, "legacy handler is not also run");
    }

    #[test]
    fn region_without_any_scroll_handler_is_skipped() {
        let hit = HitRegion {
            id: 5,
            ..Default::default()
        };
        assert_eq!(
            run_scroll_handler(&hit, Vec2 { x: 1.0, y: 1.0 }, ScrollSource::Wheel),
            None
        );
    }
}

#[cfg(test)]
mod ime_tests {
    use super::*;
    use repose_core::input::ImeEvent;

    const TF_ID: u64 = 100;

    fn editable_frame(id: u64) -> Frame {
        let rect = repose_core::Rect {
            x: 0.0,
            y: 0.0,
            w: 200.0,
            h: 30.0,
        };
        Frame {
            scene: Default::default(),
            hit_regions: vec![HitRegion {
                id,
                rect,
                focusable: true,
                tf_state_key: Some(id),
                tf_multiline: false,
                tf_enabled: true,
                tf_read_only: false,
                ..Default::default()
            }],
            semantics_nodes: vec![repose_core::runtime::SemNode {
                id,
                role: repose_core::semantics::Role::TextField,
                label: Some("Field".into()),
                rect,
                focused: true,
                ..Default::default()
            }],
            focus_chain: vec![id],
        }
    }

    fn focused_rt() -> ReposeRuntime {
        let mut rt = ReposeRuntime::new();
        rt.sched.focused = Some(TF_ID);
        rt.cache_frame(editable_frame(TF_ID));
        let _ = rt.ensure_textfield_state(TF_ID);
        rt
    }

    #[test]
    fn preedit_cursor_uses_byte_offsets_for_non_ascii() {
        let mut rt = focused_rt();
        rt.handle_ime(&ImeEvent::Update {
            text: "あb".to_string(),
            cursor: Some((3, 3)),
        });
        let st = rt.textfield_states[&TF_ID].borrow();
        assert_eq!(st.text, "あb");
        assert_eq!(st.selection, 3..3);
    }

    #[test]
    fn cancel_discards_preedit() {
        let mut rt = focused_rt();
        rt.handle_ime(&ImeEvent::Update {
            text: "あ".to_string(),
            cursor: None,
        });
        assert!(rt.ime_preedit);
        rt.handle_ime(&ImeEvent::Cancel);
        let st = rt.textfield_states[&TF_ID].borrow();
        assert_eq!(st.text, "");
        assert!(st.composition.is_none());
        assert!(!rt.ime_preedit);
    }

    #[test]
    fn defocus_finish_keeps_text() {
        let mut rt = focused_rt();
        rt.handle_ime(&ImeEvent::Update {
            text: "x".to_string(),
            cursor: None,
        });
        rt.sched.focused = None;
        rt.handle_focus_lost();
        assert_eq!(rt.textfield_states[&TF_ID].borrow().text, "x");
        assert!(!rt.ime_preedit);
    }

    #[test]
    fn focused_game_node_receives_events() {
        let mut rt = ReposeRuntime::new();
        rt.sched.focused = Some(TF_ID);
        let mut frame = editable_frame(TF_ID);
        frame.hit_regions[0].tf_state_key = None;
        frame.hit_regions[0].tf_enabled = false;
        frame.semantics_nodes.clear();
        let seen: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let sink = seen.clone();
        frame.hit_regions[0].on_ime = Some(Rc::new(move |event| {
            if let ImeEvent::Commit(text) = event {
                sink.borrow_mut().push(text);
            }
            true
        }));
        rt.cache_frame(frame);
        rt.handle_ime(&ImeEvent::Commit("あ".to_string()));
        rt.handle_ime(&ImeEvent::Cancel);
        assert_eq!(&*seen.borrow(), &["あ".to_string()]);
        assert!(rt.textfield_states.is_empty());
    }

    #[test]
    fn unconsumed_events_leave_textfields_untouched() {
        let mut rt = ReposeRuntime::new();
        rt.sched.focused = Some(TF_ID);
        let mut frame = editable_frame(TF_ID);
        frame.hit_regions[0].tf_state_key = None;
        frame.hit_regions[0].tf_enabled = false;
        frame.semantics_nodes.clear();
        frame.hit_regions[0].on_ime = Some(Rc::new(|_| false));
        rt.cache_frame(frame);
        rt.handle_ime(&ImeEvent::Commit("x".to_string()));
        assert!(rt.textfield_states.is_empty());
    }
}

#[cfg(test)]
mod gamepad_tests {
    use super::*;
    use repose_core::input::{GamepadAxis, GamepadButton, GamepadEvent, GamepadId};

    #[test]
    fn gamepad_state_mirrors_connection_and_inputs() {
        let mut rt = ReposeRuntime::new();
        rt.handle_gamepad(&GamepadEvent::Connected {
            id: GamepadId(0),
            name: "Pad".to_string(),
            vendor_id: 0,
            product_id: 0,
        });
        assert_eq!(rt.gamepads.len(), 1);

        rt.handle_gamepad(&GamepadEvent::Button {
            id: GamepadId(0),
            button: GamepadButton::West,
            pressed: true,
        });
        assert!(rt.gamepads[&0].button(GamepadButton::West));

        rt.handle_gamepad(&GamepadEvent::Axis {
            id: GamepadId(0),
            axis: GamepadAxis::LeftStickX,
            value: 0.5,
        });
        assert_eq!(rt.gamepads[&0].axis(GamepadAxis::LeftStickX), 0.5);

        rt.handle_gamepad(&GamepadEvent::Button {
            id: GamepadId(0),
            button: GamepadButton::West,
            pressed: false,
        });
        assert!(!rt.gamepads[&0].button(GamepadButton::West));

        rt.handle_gamepad(&GamepadEvent::Disconnected { id: GamepadId(0) });
        assert!(rt.gamepads.is_empty());
    }

    #[test]
    fn rumble_requests_queue_and_drain() {
        let mut rt = ReposeRuntime::new();
        assert!(rt.take_rumble_requests().is_empty());
        rt.request_rumble(GamepadId(1), 2.0, -1.0, 150);
        rt.stop_rumble(GamepadId(1));
        let reqs = rt.take_rumble_requests();
        assert_eq!(reqs.len(), 2);
        assert_eq!(reqs[0], (1, 1.0, 0.0, 150));
        assert_eq!(reqs[1], (1, 0.0, 0.0, 0));
        assert!(rt.take_rumble_requests().is_empty());
    }

    #[test]
    fn global_rumble_broadcasts_to_connected_pads() {
        let mut rt = ReposeRuntime::new();
        rt.handle_gamepad(&GamepadEvent::Connected {
            id: GamepadId(1),
            name: "Pad".to_string(),
            vendor_id: 0,
            product_id: 0,
        });
        repose_core::rumble::push(0.9, 0.5, 200);
        repose_core::rumble::push(0.0, 0.0, 0);
        let reqs = rt.take_rumble_requests();
        assert_eq!(reqs, vec![(1, 0.9, 0.5, 200), (1, 0.0, 0.0, 0)]);
        assert!(rt.take_rumble_requests().is_empty());
    }

    #[test]
    fn global_rumble_without_pads_is_dropped() {
        let mut rt = ReposeRuntime::new();
        repose_core::rumble::push(0.5, 0.5, 100);
        assert!(rt.take_rumble_requests().is_empty());
        assert!(repose_core::rumble::take().is_empty());
    }

    #[test]
    fn sensor_samples_are_latest_wins_per_pad_and_kind() {
        let mut rt = ReposeRuntime::new();
        rt.handle_sensor_sample(GamepadId(0), SensorSample::gyroscope(1.0, 2.0, 3.0));
        rt.handle_sensor_sample(GamepadId(0), SensorSample::gyroscope(4.0, 5.0, 6.0));
        rt.handle_sensor_sample(GamepadId(0), SensorSample::accelerometer(0.0, 0.0, 1.0));
        rt.handle_sensor_sample(GamepadId(2), SensorSample::gyroscope(-1.0, 0.0, 0.0));

        assert_eq!(
            rt.gamepad_sensor(GamepadId(0), SensorKind::Gyroscope),
            Some([4.0, 5.0, 6.0])
        );
        assert_eq!(
            rt.gamepad_sensor(GamepadId(0), SensorKind::Accelerometer),
            Some([0.0, 0.0, 1.0])
        );
        assert_eq!(
            rt.gamepad_sensor(GamepadId(2), SensorKind::Gyroscope),
            Some([-1.0, 0.0, 0.0])
        );
        assert_eq!(rt.gamepad_sensor(GamepadId(1), SensorKind::Gyroscope), None);
        assert_eq!(
            rt.gamepad_sensor_kinds(GamepadId(0)),
            vec![SensorKind::Gyroscope, SensorKind::Accelerometer]
        );
        assert_eq!(
            rt.gamepad_sensor_kinds(GamepadId(2)),
            vec![SensorKind::Gyroscope]
        );
    }

    #[test]
    fn resting_sensor_noise_holds_still_until_motion_accumulates() {
        let mut rt = ReposeRuntime::new();
        rt.handle_sensor_sample(GamepadId(0), SensorSample::gyroscope(0.0, 0.0, 0.0));
        rt.handle_sensor_sample(GamepadId(0), SensorSample::gyroscope(0.1, -0.1, 0.05));
        rt.handle_sensor_sample(GamepadId(0), SensorSample::accelerometer(1.0, 0.004, 0.0));
        rt.handle_sensor_sample(GamepadId(0), SensorSample::accelerometer(1.0, -0.004, 0.0));

        assert_eq!(
            rt.gamepad_sensor(GamepadId(0), SensorKind::Gyroscope),
            Some([0.0, 0.0, 0.0])
        );
        assert_eq!(
            rt.gamepad_sensor(GamepadId(0), SensorKind::Accelerometer),
            Some([1.0, 0.004, 0.0])
        );

        rt.handle_sensor_sample(GamepadId(0), SensorSample::gyroscope(40.0, 0.0, 0.0));
        rt.handle_sensor_sample(GamepadId(0), SensorSample::accelerometer(1.03, 0.0, 0.0));

        assert_eq!(
            rt.gamepad_sensor(GamepadId(0), SensorKind::Gyroscope),
            Some([40.0, 0.0, 0.0])
        );
        assert_eq!(
            rt.gamepad_sensor(GamepadId(0), SensorKind::Accelerometer),
            Some([1.03, 0.0, 0.0])
        );
    }

    #[test]
    fn sensor_state_drops_with_the_pad() {
        let mut rt = ReposeRuntime::new();
        rt.handle_gamepad(&GamepadEvent::Connected {
            id: GamepadId(0),
            name: "Pad".to_string(),
            vendor_id: 0,
            product_id: 0,
        });
        rt.handle_sensor_sample(GamepadId(0), SensorSample::gyroscope(1.0, 1.0, 1.0));
        assert!(
            rt.gamepad_sensor(GamepadId(0), SensorKind::Gyroscope)
                .is_some()
        );

        rt.handle_gamepad(&GamepadEvent::Disconnected { id: GamepadId(0) });
        assert_eq!(rt.gamepad_sensor(GamepadId(0), SensorKind::Gyroscope), None);
    }

    #[test]
    fn sensor_devices_resolve_to_connected_pads_by_name() {
        let mut rt = ReposeRuntime::new();
        rt.handle_gamepad(&GamepadEvent::Connected {
            id: GamepadId(3),
            name: "Wireless Controller (Vendor: 054c)".to_string(),
            vendor_id: 0,
            product_id: 0,
        });

        assert_eq!(
            rt.gamepad_id_by_sensor_device("Wireless Controller (Vendor: 054c)"),
            Some(GamepadId(3))
        );
        assert_eq!(
            rt.gamepad_id_by_sensor_device("wireless controller vendor 054c"),
            Some(GamepadId(3))
        );
        assert_eq!(rt.gamepad_id_by_sensor_device("Some Other Pad"), None);
    }

    #[test]
    fn ambiguous_sensor_device_names_resolve_to_nothing() {
        let mut rt = ReposeRuntime::new();
        for (id, name) in [(0, "Wireless Controller"), (1, "wireless controller!")] {
            rt.handle_gamepad(&GamepadEvent::Connected {
                id: GamepadId(id),
                name: name.to_string(),
                vendor_id: 0,
                product_id: 0,
            });
        }
        assert_eq!(rt.gamepad_id_by_sensor_device("WIRELESS CONTROLLER"), None);
        assert_eq!(
            rt.gamepad_id_by_sensor_device("Wireless Controller"),
            Some(GamepadId(0))
        );
    }

    #[test]
    fn two_pads_sharing_one_name_never_win_by_hash_order() {
        let mut rt = ReposeRuntime::new();
        for id in 0..2 {
            rt.handle_gamepad(&GamepadEvent::Connected {
                id: GamepadId(id),
                name: "Nintendo Switch Pro Controller".to_string(),
                vendor_id: 0,
                product_id: 0,
            });
        }
        assert_eq!(
            rt.gamepad_id_by_sensor_device("Nintendo Switch Pro Controller"),
            None,
            "an identical name cannot pick a pad by map order"
        );
    }
}

#[cfg(test)]
mod focus_click_tests {
    use super::*;
    use repose_core::Rect;

    fn frame_with_field_and_button() -> Frame {
        let field = HitRegion {
            id: 1,
            rect: Rect {
                x: 0.0,
                y: 0.0,
                w: 100.0,
                h: 40.0,
            },
            focusable: true,
            tf_enabled: false,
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
            focusable: true,
            on_click: Some(Rc::new(|| {})),
            ..Default::default()
        };
        Frame {
            scene: Default::default(),
            hit_regions: vec![field, button],
            semantics_nodes: vec![],
            focus_chain: vec![1, 2],
        }
    }

    #[test]
    fn a_long_pressed_second_tap_cancels_the_first() {
        use std::cell::Cell;

        let clicks = Rc::new(Cell::new(0));
        let longs = Rc::new(Cell::new(0));
        let (c, l) = (clicks.clone(), longs.clone());
        let button = HitRegion {
            id: 2,
            rect: Rect {
                x: 0.0,
                y: 0.0,
                w: 100.0,
                h: 40.0,
            },
            focusable: true,
            on_click: Some(Rc::new(move || c.set(c.get() + 1))),
            on_double_click: Some(Rc::new(|| {})),
            on_long_click: Some(Rc::new(move || l.set(l.get() + 1))),
            ..Default::default()
        };
        let frame = Frame {
            scene: Default::default(),
            hit_regions: vec![button],
            semantics_nodes: vec![],
            focus_chain: vec![2],
        };
        let mut rt = ReposeRuntime::new();
        rt.frame_cache = Some(Rc::new(frame));
        let pos = Vec2 { x: 10.0, y: 10.0 };
        rt.handle_touch_press(Some(1), pos, PointerButton::Primary);
        rt.handle_touch_release(Some(1), pos, PointerButton::Primary);
        std::thread::sleep(std::time::Duration::from_millis(
            DOUBLE_TAP_MIN_MS as u64 + 5,
        ));
        rt.handle_touch_press(Some(1), pos, PointerButton::Primary);
        std::thread::sleep(std::time::Duration::from_millis(LONG_PRESS_MS as u64 + 20));
        rt.poll_taps();
        assert_eq!(longs.get(), 1, "the second press becomes a long press");
        std::thread::sleep(std::time::Duration::from_millis(
            DOUBLE_CLICK_MS as u64 + 20,
        ));
        rt.poll_taps();
        assert_eq!(clicks.get(), 0, "the first tap was cancelled");
    }

    #[test]
    fn a_released_long_press_cancels_the_first_tap() {
        use std::cell::Cell;

        let clicks = Rc::new(Cell::new(0));
        let longs = Rc::new(Cell::new(0));
        let (c, l) = (clicks.clone(), longs.clone());
        let button = HitRegion {
            id: 2,
            rect: Rect {
                x: 0.0,
                y: 0.0,
                w: 100.0,
                h: 40.0,
            },
            focusable: true,
            on_click: Some(Rc::new(move || c.set(c.get() + 1))),
            on_double_click: Some(Rc::new(|| {})),
            on_long_click: Some(Rc::new(move || l.set(l.get() + 1))),
            ..Default::default()
        };
        let frame = Frame {
            scene: Default::default(),
            hit_regions: vec![button],
            semantics_nodes: vec![],
            focus_chain: vec![2],
        };
        let mut rt = ReposeRuntime::new();
        rt.frame_cache = Some(Rc::new(frame));
        let pos = Vec2 { x: 10.0, y: 10.0 };
        rt.handle_touch_press(Some(1), pos, PointerButton::Primary);
        rt.handle_touch_release(Some(1), pos, PointerButton::Primary);
        std::thread::sleep(std::time::Duration::from_millis(
            DOUBLE_TAP_MIN_MS as u64 + 5,
        ));
        rt.handle_touch_press(Some(1), pos, PointerButton::Primary);
        std::thread::sleep(std::time::Duration::from_millis(LONG_PRESS_MS as u64 + 20));
        rt.handle_touch_release(Some(1), pos, PointerButton::Primary);
        assert_eq!(longs.get(), 1, "the release is a long press");
        std::thread::sleep(std::time::Duration::from_millis(
            DOUBLE_CLICK_MS as u64 + 20,
        ));
        rt.poll_taps();
        assert_eq!(clicks.get(), 0, "the first tap was cancelled");
    }

    #[test]
    fn focused_textfield_survives_drag_started_on_clickable() {
        let mut rt = ReposeRuntime::new();
        rt.frame_cache = Some(Rc::new(frame_with_field_and_button()));
        rt.sched.focused = Some(1);

        rt.handle_touch_press(Some(10), Vec2 { x: 50.0, y: 80.0 }, PointerButton::Primary);
        assert_eq!(
            rt.sched.focused,
            Some(1),
            "pointer-down on a clickable must not steal focus from the field"
        );

        rt.handle_touch_release(Some(10), Vec2 { x: 50.0, y: 400.0 }, PointerButton::Primary);
        assert_eq!(
            rt.sched.focused,
            Some(1),
            "a press that became a drag must leave the field focused"
        );
        rt.handle_touch_release(Some(10), Vec2 { x: 50.0, y: 80.0 }, PointerButton::Primary);
        assert_eq!(rt.sched.focused, Some(1));
    }

    #[test]
    fn pointer_tap_does_not_move_focus_to_the_clickable() {
        let mut rt = ReposeRuntime::new();
        rt.frame_cache = Some(Rc::new(frame_with_field_and_button()));
        rt.sched.focused = Some(1);

        rt.handle_touch_press(Some(11), Vec2 { x: 50.0, y: 80.0 }, PointerButton::Primary);
        rt.handle_touch_release(Some(11), Vec2 { x: 50.0, y: 80.0 }, PointerButton::Primary);
        assert_eq!(
            rt.sched.focused,
            Some(1),
            "pointer input is touch mode, where Compose's clickables cannot take focus"
        );
    }
}

fn gesture_centroid(action: &repose_core::shortcuts::Action) -> Option<repose_core::Vec2> {
    match action {
        repose_core::shortcuts::Action::Gesture(g) => match g {
            repose_core::shortcuts::Gesture::PinchWithCenter { center, .. }
            | repose_core::shortcuts::Gesture::Rotate { center, .. }
            | repose_core::shortcuts::Gesture::Pan { center, .. } => Some(*center),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod dialog_focus_repro_tests {
    use super::*;
    use repose_core::{Dp, FocusRequester, Modifier, View, ViewKind};

    /// Reproduce the dialog auto-focus lifecycle: a field with a focus requester,
    /// and a zero-size probe whose on_globally_positioned requests focus once
    /// (mirrors repose-material Dialog's focus_probe).
    #[test]
    fn focus_survives_ime_padding_change() {
        let mut rt = ReposeRuntime::new();
        let fr = FocusRequester::new();
        let requested = Rc::new(Cell::new(false));
        let fr_probe = fr.clone();
        let padding = Rc::new(Cell::new(0.0f32));

        let tf_states: HashMap<u64, Rc<RefCell<TextFieldState>>> = HashMap::new();
        let pressed = HashSet::new();

        let mut root = |_s: &mut Scheduler| {
            let p = padding.get();
            let rp = requested.clone();
            let fp = fr_probe.clone();
            let probe = View::new(0, ViewKind::Box).modifier(
                Modifier::new()
                    .size(Dp(0.0), Dp(0.0))
                    .on_globally_positioned(move |_| {
                        if !rp.get() && fp.target.borrow().is_some() {
                            fp.request_focus();
                            rp.set(true);
                        }
                    }),
            );
            let field = View::new(0, ViewKind::Box).modifier(
                Modifier::new()
                    .fill_max_width()
                    .height(Dp(40.0))
                    .focusable(true)
                    .focus_requester(fr.clone()),
            );
            let container = View::new(0, ViewKind::Column)
                .modifier(Modifier::new().padding(Dp(p)))
                .with_children(vec![field, probe]);
            container
        };

        let frame1 = compose_frame_inner(
            &mut rt.sched,
            &mut root,
            1.0,
            (400, 800),
            None,
            &pressed,
            &tf_states,
        );
        let focused1 = rt.sched.focused;
        assert!(
            focused1.is_some(),
            "frame1: focus requested by probe should be applied"
        );
        assert!(
            frame1.focus_chain.contains(&focused1.unwrap()),
            "frame1: focused id in chain"
        );

        // IME inset grows: padding on the container changes, like Dialog's platform padding.
        padding.set(300.0);
        let frame2 = compose_frame_inner(
            &mut rt.sched,
            &mut root,
            1.0,
            (400, 800),
            None,
            &pressed,
            &tf_states,
        );
        let focused2 = rt.sched.focused;
        assert!(
            focused2.is_some(),
            "frame2: focus should survive padding change (got None)"
        );
        assert!(
            frame2.focus_chain.contains(&focused2.unwrap()),
            "frame2: focused id in chain"
        );
    }

    /// Change the STRUCTURE before the field (not just padding), mirroring
    /// Dialog's keyed `measure` subtree regenerating on IME inset change.
    #[test]
    fn focus_survives_structure_change_before_field() {
        use repose_ui::subcompose::box_with_constraints_with_key;
        let mut rt = ReposeRuntime::new();
        let fr = FocusRequester::new();
        let requested = Rc::new(Cell::new(false));
        let key = Rc::new(Cell::new(0u32));
        let tf_states: HashMap<u64, Rc<RefCell<TextFieldState>>> = HashMap::new();
        let pressed = HashSet::new();

        let mut root = |_s: &mut Scheduler| {
            let k = key.get();
            let rp = requested.clone();
            let fp = fr.clone();
            let probe = View::new(0, ViewKind::Box).modifier(
                Modifier::new()
                    .size(Dp(0.0), Dp(0.0))
                    .on_globally_positioned(move |_| {
                        if !rp.get() && fp.target.borrow().is_some() {
                            fp.request_focus();
                            rp.set(true);
                        }
                    }),
            );
            let field = View::new(0, ViewKind::Box).modifier(
                Modifier::new()
                    .fill_max_width()
                    .height(Dp(40.0))
                    .focusable(true)
                    .focus_requester(fr.clone()),
            );
            let measure = box_with_constraints_with_key(
                k,
                Modifier::new().size(Dp(10.0), Dp(10.0)),
                |_scope| {
                    View::new(0, ViewKind::Box).modifier(Modifier::new().size(Dp(10.0), Dp(10.0)))
                },
            );
            View::new(0, ViewKind::Column).with_children(vec![measure, field, probe])
        };

        let frame1 = compose_frame_inner(
            &mut rt.sched,
            &mut root,
            1.0,
            (400, 800),
            None,
            &pressed,
            &tf_states,
        );
        let focused1 = rt.sched.focused.expect("frame1 focus");
        assert!(frame1.focus_chain.contains(&focused1));

        key.set(1);
        let frame2 = compose_frame_inner(
            &mut rt.sched,
            &mut root,
            1.0,
            (400, 800),
            None,
            &pressed,
            &tf_states,
        );
        let focused2 = rt.sched.focused;
        assert!(
            focused2.is_some(),
            "frame2: focus should survive keyed structure change, got None"
        );
        assert!(frame2.focus_chain.contains(&focused2.unwrap()));
    }
}
