use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::VecDeque;
use std::rc::{Rc, Weak};

use repose_core::{FocusRequester, Modifier, View, ViewKind, animation, request_frame};
use web_time::{Duration, Instant};

// Registry of live snackbar controllers, held weakly so a dropped
// controller stops ticking without explicit teardown. Dead entries are
// pruned on every read (`tick_all` / `next_deadline`).
thread_local! {
    static SNACKBAR_REGISTRY: RefCell<Vec<Weak<SnackbarControllerInner>>> =
        const { RefCell::new(Vec::new()) };
    static AMBIENT_OVERLAY: RefCell<Option<OverlayHandle>> = const { RefCell::new(None) };
}

/// Run `f` with `handle` installed as the ambient overlay for this frame.
///
/// The platform runtime wraps composition in this, so floating surfaces
/// (dropdowns, tooltips, dialogs, snackbars) resolve their layer without
/// the caller threading an `OverlayHandle` through every view. An
/// explicitly passed handle still works as an escape hatch.
pub fn with_ambient_overlay<R>(handle: OverlayHandle, f: impl FnOnce() -> R) -> R {
    struct Guard(Option<OverlayHandle>);
    impl Drop for Guard {
        fn drop(&mut self) {
            let previous = self.0.take();
            AMBIENT_OVERLAY.with(|slot| *slot.borrow_mut() = previous);
        }
    }
    let previous = AMBIENT_OVERLAY.with(|slot| slot.borrow_mut().replace(handle));
    let _guard = Guard(previous);
    f()
}

/// The ambient [`OverlayHandle`] installed by the runtime, if any.
pub fn ambient_overlay() -> Option<OverlayHandle> {
    AMBIENT_OVERLAY.with(|slot| slot.borrow().clone())
}

/// Duration of the snackbar exit animation before the overlay entry is removed.
const SNACKBAR_EXIT_ANIM_MS: u64 = 200;

#[derive(Clone)]
pub struct OverlayHandle {
    inner: Rc<RefCell<OverlayState>>,
}

pub type BackHandler = Rc<dyn Fn() -> bool>;

struct OverlayState {
    next_id: u64,
    suspended: bool,
    entries: Vec<OverlayEntry>,
    back_handlers: HashMap<u64, BackHandler>,
    active_modal: Option<u64>,
    saved_focus: HashMap<Option<u64>, u64>,
    modal_focus: HashMap<u64, ModalFocus>,
    restoring: Option<FocusReturn>,
    secure_layers: HashMap<u64, repose_core::locals::SecureLayer>,
}

struct ModalFocus {
    initial: FocusRequester,
    on_close: FocusReturn,
    pending: bool,
}

pub enum FocusReturn {
    Previous,
    Request(FocusRequester),
    Clear,
}

#[derive(Clone)]
pub struct OverlayEntry {
    pub id: u64,
    pub builder: Rc<dyn Fn() -> View>,
    pub z_index: f32,
    pub pass_through: bool,
}

impl Default for OverlayHandle {
    fn default() -> Self {
        Self::new()
    }
}

impl OverlayHandle {
    pub const MODAL_Z_INDEX: f32 = 1000.0;

    pub fn same_handle(&self, other: &OverlayHandle) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }

    pub fn new() -> Self {
        Self {
            inner: Rc::new(RefCell::new(OverlayState {
                next_id: 1,
                suspended: false,
                entries: Vec::new(),
                back_handlers: HashMap::new(),
                active_modal: None,
                saved_focus: HashMap::new(),
                modal_focus: HashMap::new(),
                restoring: None,
                secure_layers: HashMap::new(),
            })),
        }
    }

    pub fn show(&self, view: View) -> u64 {
        self.show_with(view, 0.0, false)
    }

    pub fn show_with(&self, view: View, z_index: f32, pass_through: bool) -> u64 {
        let builder = Rc::new(move || view.clone());
        self.show_entry(builder, z_index, pass_through)
    }

    pub fn show_with_back(
        &self,
        view: View,
        z_index: f32,
        pass_through: bool,
        back_handler: BackHandler,
    ) -> u64 {
        let builder = Rc::new(move || view.clone());
        self.show_entry_with_back(builder, z_index, pass_through, Some(back_handler))
    }

    pub fn show_entry(
        &self,
        builder: Rc<dyn Fn() -> View>,
        z_index: f32,
        pass_through: bool,
    ) -> u64 {
        self.show_entry_with_back(builder, z_index, pass_through, None)
    }

    pub fn show_entry_with_back(
        &self,
        builder: Rc<dyn Fn() -> View>,
        z_index: f32,
        pass_through: bool,
        back_handler: Option<BackHandler>,
    ) -> u64 {
        let mut inner = self.inner.borrow_mut();
        let id = inner.next_id;
        inner.next_id += 1;
        inner.entries.push(OverlayEntry {
            id,
            builder,
            z_index,
            pass_through,
        });
        if let Some(back_handler) = back_handler {
            inner.back_handlers.insert(id, back_handler);
        }
        request_frame();
        id
    }

    /// Show `builder` and return a guard owning the entry. Dropping the
    /// guard dismisses the entry; see [`OverlayGuard`].
    pub fn show_guard(
        &self,
        builder: Rc<dyn Fn() -> View>,
        z_index: f32,
        pass_through: bool,
    ) -> OverlayGuard {
        OverlayGuard::show(self, builder, z_index, pass_through)
    }

    pub fn show_guard_with_back(
        &self,
        builder: Rc<dyn Fn() -> View>,
        z_index: f32,
        pass_through: bool,
        back_handler: BackHandler,
    ) -> OverlayGuard {
        OverlayGuard::show_with_back(self, builder, z_index, pass_through, back_handler)
    }

    pub fn show_modal(&self, build: Rc<dyn Fn() -> View>, back: Rc<dyn Fn()>) -> OverlayGuard {
        self.show_guard_with_back(
            Rc::new(move || {
                let mut view = build();
                view.modifier.modal_overlay = true;
                view
            }),
            Self::MODAL_Z_INDEX,
            false,
            Rc::new(move || {
                back();
                true
            }),
        )
    }

    pub fn handle_back(&self) -> bool {
        let handlers = {
            let inner = self.inner.borrow();
            if inner.suspended {
                return false;
            }
            let mut handlers = inner
                .entries
                .iter()
                .enumerate()
                .filter_map(|(order, entry)| {
                    inner
                        .back_handlers
                        .get(&entry.id)
                        .map(|handler| (order, entry.z_index, (*handler).clone()))
                })
                .collect::<Vec<_>>();
            handlers.sort_by(|left, right| {
                right
                    .1
                    .partial_cmp(&left.1)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| right.0.cmp(&left.0))
            });
            handlers
                .into_iter()
                .map(|(_, _, handler)| handler)
                .collect::<Vec<_>>()
        };
        // Like OnBackPressedDispatcher: the topmost handler that consumes
        // wins, and a declining handler lets the one below it run.
        handlers.into_iter().any(|handler| handler())
    }

    /// Whether any overlay registered a back handler.
    ///
    /// Used by platform runners to decide whether back should reach the system
    /// at all; the handler itself is only run on an actual press.
    pub fn has_back_handler(&self) -> bool {
        let inner = self.inner.borrow();
        !inner.suspended && !inner.back_handlers.is_empty()
    }

    pub fn set_suspended(&self, suspended: bool) {
        let mut inner = self.inner.borrow_mut();
        if inner.suspended != suspended {
            inner.suspended = suspended;
            request_frame();
        }
    }

    pub fn active_modal(&self) -> Option<u64> {
        self.inner.borrow().active_modal
    }

    pub fn reconcile_focus(
        &self,
        previous_modal: Option<u64>,
        previous_focus: Option<u64>,
        focused: &mut Option<u64>,
        chain: &[u64],
        remaps: &[(u64, u64)],
    ) {
        let mut inner = self.inner.borrow_mut();
        let current = inner.active_modal;
        if previous_modal != current
            && let Some(id) = previous_focus
            && previous_modal
                .is_none_or(|layer| inner.entries.iter().any(|entry| entry.id == layer))
        {
            inner.saved_focus.insert(previous_modal, id);
        }
        if !remaps.is_empty() {
            for id in inner.saved_focus.values_mut() {
                if let Some(&(_, new)) = remaps.iter().find(|(old, _)| *old == *id) {
                    *id = new;
                }
            }
        }
        let before = *focused;
        if previous_modal != current {
            let saved = inner.saved_focus.remove(&current);
            if focused.is_none() {
                *focused = match inner.restoring.take() {
                    Some(FocusReturn::Clear) => None,
                    Some(FocusReturn::Request(fr)) => fr
                        .target
                        .borrow()
                        .filter(|id| chain.contains(id))
                        .or_else(|| saved.filter(|id| chain.contains(id))),
                    _ => saved.filter(|id| chain.contains(id)),
                };
            } else {
                inner.restoring = None;
            }
        }
        if let Some(id) = current
            && let Some(focus) = inner.modal_focus.get_mut(&id)
            && focus.pending
        {
            let initial = *focus.initial.target.borrow();
            *focused = focused.or_else(|| initial.filter(|id| chain.contains(id)));
            focus.pending = focused.is_none();
        }
        if before != *focused {
            request_frame();
        }
    }

    /// Number of live entries. Reads state directly rather than going through
    /// [`Self::host`], which rebuilds every entry and so cannot be used to
    /// observe what is registered.
    pub fn entry_count(&self) -> usize {
        self.inner.borrow().entries.len()
    }

    pub fn dismiss(&self, id: u64) -> bool {
        let removed = {
            let mut inner = self.inner.borrow_mut();
            let Some(index) = inner.entries.iter().position(|entry| entry.id == id) else {
                return false;
            };
            inner.saved_focus.remove(&Some(id));
            inner.secure_layers.remove(&id);
            let focus = inner.modal_focus.remove(&id);
            if inner.active_modal == Some(id) {
                inner.restoring = focus.map(|f| f.on_close);
            }
            (inner.entries.remove(index), inner.back_handlers.remove(&id))
        };
        drop(removed);
        request_frame();
        true
    }

    pub fn clear(&self) {
        let (entries, handlers) = {
            let mut inner = self.inner.borrow_mut();
            inner.saved_focus.retain(|id, _| id.is_none());
            inner.modal_focus.clear();
            inner.secure_layers.clear();
            inner.restoring = None;
            (
                std::mem::take(&mut inner.entries),
                std::mem::take(&mut inner.back_handlers),
            )
        };
        if !entries.is_empty() {
            request_frame();
        }
        drop(handlers);
    }

    /// Hoist `content` plus this handle's entries under one root.
    ///
    /// The runtime calls this implicitly around the app root each frame
    /// (see [`with_ambient_overlay`]); explicit `host()` calls remain for
    /// tests and advanced layering.
    pub fn host(&self, modifier: Modifier, content: View) -> View {
        let mut root = View::new(0, ViewKind::OverlayHost).modifier(modifier);
        root.children.push(content);
        if self.inner.borrow().suspended {
            self.inner.borrow_mut().active_modal = None;
            return root;
        }
        let mut overlays = self.inner.borrow().entries.clone();
        // Sort ascending by z_index so higher z_index overlays are painted last (on top)
        overlays.sort_by(|a, b| {
            a.z_index
                .partial_cmp(&b.z_index)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let mut active_modal = None;
        for entry in overlays {
            if !self
                .inner
                .borrow()
                .entries
                .iter()
                .any(|live| live.id == entry.id)
            {
                continue;
            }
            let key = format!("overlay:{}", entry.id);
            let view = repose_core::runtime::keyed(key, || (entry.builder)());
            if !self
                .inner
                .borrow()
                .entries
                .iter()
                .any(|live| live.id == entry.id)
            {
                continue;
            }
            if view.modifier.modal_overlay {
                active_modal = Some(entry.id);
                if view.modifier.disabled
                    && let Some(focus) = self.inner.borrow_mut().modal_focus.get_mut(&entry.id)
                {
                    focus.pending = true;
                }
            }
            let mut modifier = view
                .modifier
                .clone()
                .z_index(entry.z_index)
                .render_z_index(entry.z_index + 1000.0);
            modifier.key.get_or_insert(u64::MAX - entry.id);
            if entry.pass_through {
                modifier = modifier.hit_passthrough();
            }
            root.children.push(view.modifier(modifier));
        }
        self.inner.borrow_mut().active_modal = active_modal;
        root
    }
}

/// RAII owner of a shown overlay entry.
///
/// Dropping the guard dismisses the entry, so callers can't leak entries by
/// forgetting `dismiss` or mismatching a `0`-sentinel id. The typical shape
/// is a `remember`-ed `RefCell<Option<OverlayGuard>>`: set it to `Some` when
/// the overlay should show, back to `None` to hide.
///
/// The guard holds only the handle + id (no entry content), so it never
/// participates in reference cycles with the overlay state.
#[must_use = "dropping the guard dismisses the overlay entry"]
pub struct OverlayGuard {
    handle: OverlayHandle,
    id: Option<u64>,
}

impl OverlayGuard {
    /// Show `builder` on `handle` and own the resulting entry.
    pub fn show(
        handle: &OverlayHandle,
        builder: Rc<dyn Fn() -> View>,
        z_index: f32,
        pass_through: bool,
    ) -> Self {
        let id = handle.show_entry(builder, z_index, pass_through);
        Self {
            handle: handle.clone(),
            id: Some(id),
        }
    }

    pub fn show_with_back(
        handle: &OverlayHandle,
        builder: Rc<dyn Fn() -> View>,
        z_index: f32,
        pass_through: bool,
        back_handler: BackHandler,
    ) -> Self {
        let id = handle.show_entry_with_back(builder, z_index, pass_through, Some(back_handler));
        Self {
            handle: handle.clone(),
            id: Some(id),
        }
    }

    /// Entry id, or `None` after [`dismiss`](Self::dismiss).
    pub fn id(&self) -> Option<u64> {
        self.id
    }

    pub fn set_focus_targets(&self, initial: FocusRequester, on_close: FocusReturn) {
        let Some(id) = self.id else { return };
        let mut inner = self.handle.inner.borrow_mut();
        if let Some(focus) = inner.modal_focus.get_mut(&id) {
            focus.initial = initial;
            focus.on_close = on_close;
        } else {
            inner.modal_focus.insert(
                id,
                ModalFocus {
                    initial,
                    on_close,
                    pending: true,
                },
            );
        }
    }

    pub fn set_secure_policy(&self, policy: repose_core::SecureFlagPolicy) {
        if let Some(id) = self.id {
            let mut inner = self.handle.inner.borrow_mut();
            if policy == repose_core::SecureFlagPolicy::Inherit {
                inner.secure_layers.remove(&id);
            } else if inner.entries.iter().any(|entry| entry.id == id) {
                inner.secure_layers.entry(id).or_default().set(policy);
            }
        }
    }

    pub fn back_gesture(&self) -> repose_core::back::BackGesture {
        let inner = self.handle.inner.borrow();
        let top = inner
            .entries
            .iter()
            .filter(|entry| inner.back_handlers.contains_key(&entry.id))
            .max_by(|a, b| {
                a.z_index
                    .partial_cmp(&b.z_index)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        if top.is_some_and(|entry| Some(entry.id) == self.id) {
            repose_core::back::gesture()
        } else {
            Default::default()
        }
    }

    /// Dismiss now instead of at drop. Consuming the guard makes a
    /// double-dismiss impossible.
    pub fn dismiss(mut self) {
        self.dismiss_now();
    }

    fn dismiss_now(&mut self) {
        if let Some(id) = self.id.take() {
            self.handle.dismiss(id);
        }
    }
}

impl Drop for OverlayGuard {
    fn drop(&mut self) {
        self.dismiss_now();
    }
}

#[derive(Clone)]
pub struct SnackbarController {
    inner: Rc<SnackbarControllerInner>,
}

#[derive(Clone)]
pub struct WeakSnackbarController(Weak<SnackbarControllerInner>);

impl WeakSnackbarController {
    fn start_dismiss(&self, id: Option<u64>) -> bool {
        let Some(inner) = self.0.upgrade() else {
            return false;
        };
        let mut state = inner.state.borrow_mut();
        let Some(active) = state.active.as_mut() else {
            return false;
        };
        if active.guard.id != id || active.is_dismissing() {
            return false;
        }
        active.start_dismiss(animation::now());
        true
    }

    pub fn current_action(&self) -> Option<SnackbarAction> {
        let inner = self.0.upgrade()?;
        inner.state.borrow().active.as_ref()?.action.clone()
    }

    pub fn dismiss_callback(&self) -> Option<Rc<dyn Fn()>> {
        let inner = self.0.upgrade()?;
        let id = inner.state.borrow().active.as_ref()?.guard.id;
        let owner = self.clone();
        Some(Rc::new(move || {
            owner.start_dismiss(id);
        }))
    }
}

struct SnackbarControllerInner {
    state: RefCell<SnackbarState>,
    overlay: OverlayHandle,
}

#[derive(Clone)]
pub struct SnackbarAction {
    pub label: String,
    pub on_click: Rc<dyn Fn()>,
}

#[derive(Clone)]
pub struct SnackbarRequest {
    pub message: String,
    pub action: Option<SnackbarAction>,
    /// Auto-dismiss delay in ms; `0` keeps the snackbar up indefinitely.
    pub duration_ms: u32,
    pub on_finished: Option<Rc<dyn Fn()>>,
    /// Called on every frame with whether the snackbar is in its
    /// exit-animation phase, so the view can animate out.
    pub builder: Rc<dyn Fn(bool) -> View>,
}

struct SnackbarState {
    queue: VecDeque<SnackbarRequest>,
    queue_limit: usize,
    active: Option<ActiveSnackbar>,
}

/// Lifecycle phase of the visible snackbar. Both phases carry the `Instant`
/// at which the snackbar leaves the phase (dismiss start, then removal).
enum SnackbarPhase {
    Showing { deadline: Option<Instant> },
    Dismissing { deadline: Instant },
}

struct ActiveSnackbar {
    guard: OverlayGuard,
    message: String,
    action: Option<SnackbarAction>,
    phase: SnackbarPhase,
    on_finished: Option<Rc<dyn Fn()>>,
}

impl ActiveSnackbar {
    fn deadline(&self) -> Option<Instant> {
        match self.phase {
            SnackbarPhase::Showing { deadline } => deadline,
            SnackbarPhase::Dismissing { deadline } => Some(deadline),
        }
    }

    fn is_dismissing(&self) -> bool {
        matches!(self.phase, SnackbarPhase::Dismissing { .. })
    }

    /// Idempotent transition into the exit animation.
    fn start_dismiss(&mut self, now: Instant) {
        if !self.is_dismissing() {
            self.phase = SnackbarPhase::Dismissing {
                deadline: now
                    + Duration::from_millis(SNACKBAR_EXIT_ANIM_MS)
                        .mul_f32(animation::motion_duration_scale()),
            };
            request_frame();
        }
    }
}

/// Extend a snackbar's duration to the user's accessibility "time to take
/// action" setting when that is longer (Compose consults the platform's
/// `AccessibilityManager`).
fn effective_snackbar_duration(duration_ms: u32) -> u32 {
    if duration_ms == 0 {
        return 0;
    }
    let recommended = repose_core::locals::accessibility_timeout().unwrap_or(0);
    duration_ms.max(recommended.min(u32::MAX as u64) as u32)
}

impl SnackbarController {
    pub fn new(overlay: OverlayHandle) -> Self {
        Self::with_handle(overlay)
    }

    /// Resolve the ambient handle installed by the runtime
    /// ([`with_ambient_overlay`]), falling back to a fresh handle when
    /// composition runs outside a runtime frame (tests, previews).
    pub fn ambient() -> Self {
        let overlay = ambient_overlay().unwrap_or_default();
        Self::with_handle(overlay)
    }

    fn with_handle(overlay: OverlayHandle) -> Self {
        let controller = Self {
            inner: Rc::new(SnackbarControllerInner {
                state: RefCell::new(SnackbarState {
                    queue: VecDeque::new(),
                    queue_limit: usize::MAX,
                    active: None,
                }),
                overlay,
            }),
        };

        SNACKBAR_REGISTRY.with(|reg| reg.borrow_mut().push(Rc::downgrade(&controller.inner)));
        controller
    }

    pub fn downgrade(&self) -> WeakSnackbarController {
        WeakSnackbarController(Rc::downgrade(&self.inner))
    }

    pub fn set_queue_limit(&self, limit: usize) {
        let mut state = self.inner.state.borrow_mut();
        state.queue_limit = limit;
        let excess = state.queue.len().saturating_sub(limit);
        state.queue.drain(..excess);
    }

    /// The handle this controller posts entries to.
    pub fn handle(&self) -> OverlayHandle {
        self.inner.overlay.clone()
    }

    fn live_controllers() -> Vec<Rc<SnackbarControllerInner>> {
        SNACKBAR_REGISTRY.with(|reg| {
            let mut reg = reg.borrow_mut();
            reg.retain(|w| w.upgrade().is_some());
            reg.iter().filter_map(Weak::upgrade).collect()
        })
    }

    /// Tick all live controllers once. Call once per redraw.
    pub fn tick_all() {
        for inner in Self::live_controllers() {
            Self { inner }.tick();
        }
    }

    /// Earliest `Instant` when any snackbar needs to wake (dismiss start or
    /// finish). `None` if no snackbar is active.
    pub fn next_deadline() -> Option<Instant> {
        Self::live_controllers()
            .iter()
            .filter_map(|inner| {
                inner
                    .state
                    .borrow()
                    .active
                    .as_ref()
                    .and_then(ActiveSnackbar::deadline)
            })
            .min()
    }

    pub fn show(&self, request: SnackbarRequest) {
        let request = SnackbarRequest {
            duration_ms: effective_snackbar_duration(request.duration_ms),
            ..request
        };
        let mut state = self.inner.state.borrow_mut();
        if state.active.is_none() && state.queue.is_empty() {
            drop(state);
            self.activate_next(request);
        } else if state.queue_limit > 0 {
            if state.queue.len() == state.queue_limit {
                state.queue.pop_front();
            }
            state.queue.push_back(request);
            // The queued item is shown on the next tick; wake an idle loop so
            // that tick happens.
            repose_core::request_frame();
        }
    }

    pub fn tick(&self) {
        let now = animation::now();
        let mut finished: Option<ActiveSnackbar> = None;
        {
            let mut state = self.inner.state.borrow_mut();
            if let Some(active) = state.active.as_mut() {
                match active.phase {
                    SnackbarPhase::Showing {
                        deadline: Some(deadline),
                    } if now >= deadline => {
                        active.start_dismiss(now);
                    }
                    SnackbarPhase::Dismissing { deadline } if now >= deadline => {
                        finished = state.active.take();
                    }
                    _ => {}
                }
            }
        }
        if let Some(done) = finished
            && let Some(cb) = done.on_finished
        {
            cb();
        }
        self.activate_next_if_needed();
    }

    pub fn dismiss(&self) {
        let now = animation::now();
        if let Some(active) = self.inner.state.borrow_mut().active.as_mut() {
            active.start_dismiss(now);
        }
    }

    pub fn current(&self) -> Option<(String, Option<SnackbarAction>)> {
        let inner = self.inner.state.borrow();
        inner
            .active
            .as_ref()
            .map(|active| (active.message.clone(), active.action.clone()))
    }

    fn activate_next_if_needed(&self) {
        if self.inner.state.borrow().active.is_some() {
            return;
        }
        let req = self.inner.state.borrow_mut().queue.pop_front();
        if let Some(req) = req {
            self.activate_next(req);
        }
    }

    fn activate_next(&self, req: SnackbarRequest) {
        if self.inner.state.borrow().active.is_some() {
            return;
        }
        let weak = Rc::downgrade(&self.inner);
        let original_builder = req.builder.clone();
        let wrapped_builder: Rc<dyn Fn() -> View> = Rc::new(move || {
            let dismissing = weak
                .upgrade()
                .and_then(|inner| {
                    inner
                        .state
                        .borrow()
                        .active
                        .as_ref()
                        .map(ActiveSnackbar::is_dismissing)
                })
                .unwrap_or(false);
            (original_builder)(dismissing)
        });
        let guard = OverlayGuard::show(&self.inner.overlay, wrapped_builder, 900.0, true);
        let action = req.action.map(|a| SnackbarAction {
            on_click: {
                let original = a.on_click;
                let controller = self.downgrade();
                let id = guard.id;
                Rc::new(move || {
                    if controller.start_dismiss(id) {
                        (original)();
                    }
                })
            },
            label: a.label,
        });
        let deadline = if req.duration_ms == 0 {
            None
        } else {
            Some(animation::now() + Duration::from_millis(u64::from(req.duration_ms)))
        };
        let on_finished = req.on_finished.clone();
        self.inner.state.borrow_mut().active = Some(ActiveSnackbar {
            guard,
            message: req.message,
            action,
            on_finished,
            phase: SnackbarPhase::Showing { deadline },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn test_request() -> SnackbarRequest {
        SnackbarRequest {
            message: "hi".into(),
            action: None,
            duration_ms: 60_000,
            on_finished: None,
            builder: Rc::new(|_| View::new(0, ViewKind::OverlayHost)),
        }
    }

    #[test]
    fn dropped_controller_is_pruned_from_registry() {
        {
            let overlay = OverlayHandle::new();
            let controller = SnackbarController::new(overlay);
            controller.show(test_request());
            SnackbarController::tick_all();
            assert!(SnackbarController::next_deadline().is_some());
        }
        SnackbarController::tick_all();
        assert!(SnackbarController::next_deadline().is_none());
    }

    #[test]
    fn dismiss_schedules_exit_deadline() {
        let overlay = OverlayHandle::new();
        let controller = SnackbarController::new(overlay);
        controller.show(test_request());
        let before = Instant::now();
        controller.dismiss();
        let deadline = SnackbarController::next_deadline().expect("deadline while dismissing");
        assert!(deadline >= before);
        assert!(deadline.saturating_duration_since(before) <= Duration::from_millis(500));
        controller.dismiss();
        let again = SnackbarController::next_deadline().expect("deadline while dismissing");
        assert_eq!(deadline, again);
        drop(controller);
        SnackbarController::tick_all();
    }

    #[test]
    fn back_uses_topmost_handler_and_falls_back_after_dismiss() {
        let overlay = OverlayHandle::new();
        let lower = Rc::new(Cell::new(0u32));
        let upper = Rc::new(Cell::new(0u32));
        let lower_handler = lower.clone();
        let upper_handler = upper.clone();
        let builder: Rc<dyn Fn() -> View> = Rc::new(|| View::new(0, ViewKind::OverlayHost));
        let lower_id = overlay.show_entry_with_back(
            builder.clone(),
            1.0,
            false,
            Some(Rc::new(move || {
                lower_handler.set(lower_handler.get() + 1);
                true
            })),
        );
        overlay.show_entry_with_back(
            builder,
            2.0,
            false,
            Some(Rc::new(move || {
                upper_handler.set(upper_handler.get() + 1);
                true
            })),
        );
        assert!(overlay.handle_back());
        assert_eq!(upper.get(), 1);
        assert_eq!(lower.get(), 0);
        overlay.dismiss(lower_id);
        assert!(overlay.handle_back());
        assert_eq!(upper.get(), 2);
    }

    #[test]
    fn a_declining_back_handler_falls_through() {
        let overlay = OverlayHandle::new();
        let lower = Rc::new(Cell::new(0u32));
        let upper = Rc::new(Cell::new(0u32));
        let lower_handler = lower.clone();
        let upper_handler = upper.clone();
        let builder: Rc<dyn Fn() -> View> = Rc::new(|| View::new(0, ViewKind::OverlayHost));
        overlay.show_entry_with_back(
            builder.clone(),
            1.0,
            false,
            Some(Rc::new(move || {
                lower_handler.set(lower_handler.get() + 1);
                true
            })),
        );
        overlay.show_entry_with_back(
            builder,
            2.0,
            false,
            Some(Rc::new(move || {
                upper_handler.set(upper_handler.get() + 1);
                false
            })),
        );
        assert!(overlay.handle_back());
        assert_eq!(upper.get(), 1, "the top handler ran");
        assert_eq!(lower.get(), 1, "and the one below handled it");
    }

    #[test]
    fn guard_drop_dismisses_entry() {
        let overlay = OverlayHandle::new();
        let builder: Rc<dyn Fn() -> View> = Rc::new(|| View::new(0, ViewKind::OverlayHost));
        {
            let guard = overlay.show_guard(builder.clone(), 5.0, false);
            assert!(guard.id().is_some());
            assert_eq!(overlay.inner.borrow().entries.len(), 1);
            guard.dismiss();
            assert!(overlay.inner.borrow().entries.is_empty());
        }
        let guard = overlay.show_guard(builder, 5.0, false);
        assert_eq!(overlay.inner.borrow().entries.len(), 1);
        drop(guard);
        assert!(overlay.inner.borrow().entries.is_empty());
    }
}
