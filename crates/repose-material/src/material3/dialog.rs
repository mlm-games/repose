#![allow(non_snake_case)]

use std::rc::Rc;

use std::cell::{Cell, RefCell};

use repose_core::*;
use repose_ui::overlay::{OverlayGuard, ambient_overlay};
use repose_ui::{
    Box, Column, Row, Spacer, Text, TextStyle, ViewExt, ZStack, box_with_constraints_with_key,
};
use web_time::Duration;

use super::AlertDialogDefaults;
use super::DatePickerDefaults;
use super::l10n::{self, MaterialString};
use super::util::apply_tonal_elevation;
use super::{ButtonConfig, TextButton};
use super::{DatePicker, DatePickerConfig, DatePickerState};
use super::{TimePicker, TimePickerConfig, TimePickerDisplayMode, TimePickerState};

/// State controlling dialog visibility.
pub struct DialogState {
    visible: Signal<bool>,
    id: u64,
    scrim_color: RefCell<Option<Color>>,
    opener_focus: Rc<RefCell<Option<FocusRequester>>>,
    focus_disposer: RefCell<Option<Dispose>>,
    secure_policy: std::cell::Cell<SecureFlagPolicy>,
    /// Policy from before this dialog was shown, restored when it hides.
    previous_secure: std::cell::Cell<SecureFlagPolicy>,
    was_visible: std::cell::Cell<bool>,
}

impl Default for DialogState {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for DialogState {
    fn drop(&mut self) {
        if let Some(disposer) = self.focus_disposer.borrow_mut().take() {
            disposer.run();
        }
        // A shown dialog latched the window's secure flag; dropping it must
        // not leave the whole app marked secure.
        if self.was_visible.replace(false) {
            repose_core::set_secure_flag_policy(
                self.previous_secure.replace(SecureFlagPolicy::Inherit),
            );
        }
    }
}

impl DialogState {
    pub fn new() -> Self {
        Self {
            visible: signal(false),
            id: unique_component_id(),
            scrim_color: RefCell::new(None),
            opener_focus: Rc::new(RefCell::new(None)),
            focus_disposer: RefCell::new(None),
            secure_policy: std::cell::Cell::new(SecureFlagPolicy::Inherit),
            previous_secure: std::cell::Cell::new(SecureFlagPolicy::Inherit),
            was_visible: std::cell::Cell::new(false),
        }
    }

    /// Secure-flag policy of the visible dialog, for the platform window
    /// (Compose `DialogProperties.securePolicy`).
    pub fn secure_policy(&self) -> SecureFlagPolicy {
        self.secure_policy.get()
    }

    pub fn key(&self, suffix: &str) -> String {
        format!("dlg_{}_{}", self.id, suffix)
    }

    pub fn is_visible(&self) -> bool {
        self.visible.get()
    }

    pub fn show(&self) {
        self.visible.set_neq(true);
    }

    pub fn dismiss(&self) {
        self.visible.set_neq(false);
    }

    pub fn set_opener_focus(&self, requester: FocusRequester) {
        *self.opener_focus.borrow_mut() = Some(requester);
    }

    pub fn show_from(&self, opener: FocusRequester) {
        self.set_opener_focus(opener);
        self.show();
    }

    pub(crate) fn restore_opener_focus(&self) -> bool {
        let Some(requester) = self.opener_focus.borrow_mut().take() else {
            return false;
        };
        FocusManager::new(Vec::new(), None).clear_focus(false);
        requester.request_focus();
        true
    }

    pub(crate) fn set_scrim_color(&self, color: Option<Color>) {
        *self.scrim_color.borrow_mut() = color;
    }
}

/// Configuration for dialog dismiss behavior.
/// Mirrors Compose's `DialogProperties`.
#[derive(Clone)]
pub struct DialogProperties {
    /// Called when the user attempts to dismiss the dialog
    /// (scrim click, Escape/Back press). When set, this overrides `state.dismiss()`.
    /// To make a dialog that never closes, pass `Some(Rc::new(|| {}))`.
    pub on_dismiss_request: Option<Rc<dyn Fn()>>,
    /// Whether clicking the scrim (outside the dialog surface) triggers dismissal.
    /// Default: `true`.
    pub dismiss_on_click_outside: bool,
    /// Whether pressing Escape (or Back gesture) triggers dismissal.
    /// Default: `true`.
    pub dismiss_on_back_press: bool,
    /// Compose `usePlatformDefaultWidth`. Default: true.
    pub use_platform_default_width: bool,
    /// Compose `usePlatformInsets` (+ IME). Default: true.
    pub use_platform_insets: bool,
    /// Compose `decorFitsSystemWindows`: when false, the dialog content is
    /// laid out edge to edge regardless of `use_platform_insets`.
    pub decor_fits_system_windows: bool,
    /// Whether the dialog's window forbids screenshots.
    pub secure_policy: SecureFlagPolicy,
    /// Override the maximum dialog width. Default: `None` (use `DialogDefaults::MAX_WIDTH`).
    pub max_width: Option<Dp>,
}

impl Default for DialogProperties {
    fn default() -> Self {
        Self {
            on_dismiss_request: None,
            dismiss_on_click_outside: true,
            dismiss_on_back_press: true,
            use_platform_default_width: true,
            use_platform_insets: true,
            decor_fits_system_windows: true,
            secure_policy: SecureFlagPolicy::Inherit,
            max_width: None,
        }
    }
}

fn preferred_dialog_width_dp(container_w: Dp, container_h: Dp) -> Dp {
    let smallest = container_w.min(container_h);
    if smallest.0 >= 600.0 {
        super::DialogDefaults::PREFERRED_WIDTH_EXPANDED
    } else if smallest.0 >= 480.0 {
        super::DialogDefaults::PREFERRED_WIDTH_MEDIUM
    } else {
        super::DialogDefaults::PREFERRED_WIDTH_COMPACT
    }
}

fn platform_dialog_state(properties: &DialogProperties) -> (Dp, Dp, PaddingValues) {
    let insets = window_insets();
    let mut pad = PaddingValues::default();
    if properties.use_platform_insets && properties.decor_fits_system_windows {
        pad.left = Px(insets.left).to_dp();
        pad.right = Px(insets.right).to_dp();
        pad.top = Px(insets.top).to_dp();
        pad.bottom = Px(insets.bottom).to_dp() + Px(insets.ime_bottom).to_dp();
    }
    let win_w = {
        let w = get_window_container_width();
        if w.is_finite() && w > 10.0 {
            Dp(w)
        } else {
            Dp(1280.0)
        }
    };
    let win_h = {
        let h = get_window_container_height();
        if h.is_finite() && h > 10.0 {
            Dp(h)
        } else {
            Dp(800.0)
        }
    };
    let avail_w = (win_w - pad.left - pad.right).max(Dp::ZERO);
    let avail_h = (win_h - pad.top - pad.bottom).max(Dp::ZERO);
    let max_w = properties
        .max_width
        .unwrap_or(super::DialogDefaults::MAX_WIDTH);
    let platform_max_w = if properties.use_platform_default_width {
        preferred_dialog_width_dp(win_w, win_h)
            .min(avail_w)
            .min(max_w)
    } else {
        avail_w.min(max_w)
    };
    (platform_max_w, avail_h, pad)
}

/// After merging caller modifiers, clamp size so the dialog can never escape the viewport.
fn clamp_dialog_modifier(mut m: Modifier, platform_max_w: Dp, platform_max_h: Dp) -> Modifier {
    let max_w = m
        .max_width
        .unwrap_or(platform_max_w)
        .min(platform_max_w)
        .max(Dp::ZERO);
    let max_h = m
        .max_height
        .unwrap_or(platform_max_h)
        .min(platform_max_h)
        .max(Dp::ZERO);
    m.max_width = Some(max_w);
    m.max_height = Some(max_h);

    // Compose Constraints: min cannot exceed max.
    if let Some(min_w) = m.min_width {
        m.min_width = Some(min_w.min(max_w).max(Dp::ZERO));
    } else {
        m.min_width = Some(super::DialogDefaults::MIN_WIDTH.min(max_w).max(Dp::ZERO));
    }
    if let Some(min_h) = m.min_height {
        m.min_height = Some(min_h.min(max_h).max(Dp::ZERO));
    }
    m
}

fn attach_focus_requester(
    view: &mut View,
    requester: &FocusRequester,
    accepted: Option<&Rc<Cell<bool>>>,
) -> bool {
    let modifier = &view.modifier;
    let enabled = !modifier.disabled
        && modifier
            .text_input
            .as_ref()
            .map(|input| input.enabled)
            .unwrap_or(true);
    let focusable = modifier
        .focusable
        .unwrap_or(modifier.click || modifier.on_action.is_some() || modifier.text_input.is_some());
    let candidate = enabled
        && focusable
        && (modifier.text_input.is_some()
            || modifier.on_action.is_some()
            || modifier.click
            || modifier.focusable == Some(true));
    if candidate {
        let previous_callback = view.modifier.on_focus_changed.take();
        let accepted = accepted.cloned();
        view.modifier.on_focus_changed = Some(Rc::new(move |focused| {
            if focused && let Some(accepted) = &accepted {
                accepted.set(false);
            }
            if let Some(callback) = &previous_callback {
                callback(focused);
            }
        }));
        view.modifier.focus_requester = Some(requester.clone());
        return true;
    }
    view.children
        .iter_mut()
        .any(|child| attach_focus_requester(child, requester, accepted))
}

fn dialog_preview_key(
    state: Rc<DialogState>,
    props: Rc<RefCell<DialogProperties>>,
    event: KeyEvent,
) -> bool {
    let action = repose_core::shortcuts::resolve_action(repose_core::shortcuts::KeyChord::new(
        event.key.clone(),
        event.modifiers,
    ));
    let is_back =
        event.key == Key::Escape || matches!(action, Some(repose_core::shortcuts::Action::Back));
    if is_back {
        if event.event_type == KeyEventType::Down && !event.is_repeat {
            let (dismiss, callback) = {
                let p = props.borrow();
                (p.dismiss_on_back_press, p.on_dismiss_request.clone())
            };
            if dismiss {
                if let Some(callback) = callback {
                    callback();
                } else {
                    state.dismiss();
                }
            }
        }
        return true;
    }
    if event.event_type != KeyEventType::Down || event.is_repeat {
        return false;
    }
    match action {
        Some(
            repose_core::shortcuts::Action::Copy
            | repose_core::shortcuts::Action::Cut
            | repose_core::shortcuts::Action::Paste
            | repose_core::shortcuts::Action::SelectAll
            | repose_core::shortcuts::Action::Undo
            | repose_core::shortcuts::Action::Redo
            | repose_core::shortcuts::Action::FocusNext
            | repose_core::shortcuts::Action::FocusPrevious
            | repose_core::shortcuts::Action::FocusLeft
            | repose_core::shortcuts::Action::FocusRight
            | repose_core::shortcuts::Action::FocusUp
            | repose_core::shortcuts::Action::FocusDown,
        ) => false,
        Some(_) => false,
        None => false,
    }
}

struct PreparedDialog {
    measure: View,
    focus_probe: View,
    platform: (Dp, Dp, PaddingValues),
}

fn same_platform_state(left: (Dp, Dp, PaddingValues), right: (Dp, Dp, PaddingValues)) -> bool {
    left.0 == right.0
        && left.1 == right.1
        && left.2.left == right.2.left
        && left.2.right == right.2.right
        && left.2.top == right.2.top
        && left.2.bottom == right.2.bottom
}

fn prepare_dialog(
    props: Rc<RefCell<DialogProperties>>,
    platform_state: Rc<RefCell<(Dp, Dp, PaddingValues)>>,
    focus_requester: Rc<FocusRequester>,
    focus_pending: Rc<Cell<bool>>,
    focus_requested: Rc<Cell<bool>>,
) -> PreparedDialog {
    let platform = *platform_state.borrow();
    let props_snapshot = props.borrow().clone();
    let insets = window_insets();
    let measure_key = {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        props_snapshot.use_platform_default_width.hash(&mut hash);
        props_snapshot.use_platform_insets.hash(&mut hash);
        props_snapshot.decor_fits_system_windows.hash(&mut hash);
        props_snapshot.secure_policy.hash(&mut hash);
        insets.left.to_bits().hash(&mut hash);
        insets.right.to_bits().hash(&mut hash);
        insets.top.to_bits().hash(&mut hash);
        insets.bottom.to_bits().hash(&mut hash);
        insets.ime_bottom.to_bits().hash(&mut hash);
        hash.finish()
    };
    let measure_props = props.clone();
    let measure_state = platform_state.clone();
    let measure = box_with_constraints_with_key(
        measure_key,
        Modifier::new().fill_max_size().hit_passthrough(),
        move |scope| {
            let (use_platform_default_width, use_platform_insets, max_w) = {
                let properties = measure_props.borrow();
                (
                    properties.use_platform_default_width,
                    properties.use_platform_insets && properties.decor_fits_system_windows,
                    properties
                        .max_width
                        .unwrap_or(super::DialogDefaults::MAX_WIDTH),
                )
            };
            let mut pad = PaddingValues::default();
            if use_platform_insets {
                let insets = window_insets();
                pad.left = Px(insets.left).to_dp();
                pad.right = Px(insets.right).to_dp();
                pad.top = Px(insets.top).to_dp();
                pad.bottom = Px(insets.bottom).to_dp() + Px(insets.ime_bottom).to_dp();
            }
            let win_w = if scope.max_width.is_finite() && scope.max_width.0 > 10.0 {
                scope.max_width
            } else {
                Dp(1280.0)
            };
            let win_h = if scope.max_height.is_finite() && scope.max_height.0 > 10.0 {
                scope.max_height
            } else {
                Dp(800.0)
            };
            let avail_w = (win_w - pad.left - pad.right).max(Dp::ZERO);
            let avail_h = (win_h - pad.top - pad.bottom).max(Dp::ZERO);
            let platform_max_w = if use_platform_default_width {
                preferred_dialog_width_dp(win_w, win_h)
                    .min(avail_w)
                    .min(max_w)
            } else {
                avail_w.min(max_w)
            };
            *measure_state.borrow_mut() = (platform_max_w, avail_h, pad);
            Box(Modifier::new().size(Dp(0.0), Dp(0.0)))
        },
    );

    let focus_probe = {
        let focus_requester = focus_requester.clone();
        let focus_pending = focus_pending.clone();
        let focus_requested = focus_requested.clone();
        Box(Modifier::new()
            .size(Dp(0.0), Dp(0.0))
            .hit_passthrough()
            .on_globally_positioned(move |_| {
                if focus_pending.get()
                    && !focus_requested.get()
                    && focus_requester.target.borrow().is_some()
                {
                    focus_requester.request_focus();
                    focus_requested.set(true);
                }
            }))
    };
    PreparedDialog {
        measure,
        focus_probe,
        platform,
    }
}

fn build_dialog(
    state: Rc<DialogState>,
    content: View,
    modifier: Modifier,
    props: Rc<RefCell<DialogProperties>>,
    platform: (Dp, Dp, PaddingValues),
    scroll_state: Rc<repose_core::scroll::ScrollState>,
    focus_requester: &FocusRequester,
    focus_pending: Rc<Cell<bool>>,
    th: Theme,
    paint_surface: bool,
) -> View {
    let (platform_max_w, platform_max_h, _) = platform;
    let child_width = if modifier.fill_max_w.is_some() || modifier.width.is_some() {
        Modifier::new().fill_max_width()
    } else {
        Modifier::new()
    };
    let mut content = content;
    if !attach_focus_requester(&mut content, focus_requester, Some(&focus_pending)) {
        let pending = focus_pending.clone();
        content = Box(child_width
            .clone()
            .focusable(true)
            .focus_requester(focus_requester.clone())
            .on_focus_changed(move |focused| {
                if focused {
                    pending.set(false);
                }
            }))
        .child(content);
    }

    let axis_binding = match scroll_state.to_binding() {
        repose_core::scroll::ScrollBinding::Vertical(binding) => binding,
        _ => unreachable!(),
    };
    let scrollable_body = Box(child_width
        .max_height(platform_max_h)
        .vertical_scroll(axis_binding))
    .child(content);
    let mut dialog_modifier = Modifier::new()
        .min_width(super::DialogDefaults::MIN_WIDTH)
        .max_width(super::DialogDefaults::MAX_WIDTH)
        .then(modifier)
        .justify_content(JustifyContent::CENTER)
        .focus_group()
        .clickable()
        .focusable(true)
        .semantics(Semantics {
            role: Role::Dialog,
            pane_title: Some(l10n::get(MaterialString::Dialog)),
            ..Default::default()
        })
        .on_preview_key_event({
            let state = state.clone();
            let props = props.clone();
            move |event| dialog_preview_key(state.clone(), props.clone(), event)
        });
    if paint_surface {
        dialog_modifier = dialog_modifier
            .background(th.surface_container_high)
            .clip_rounded(th.shapes.extra_large);
    }
    let dialog_modifier = clamp_dialog_modifier(dialog_modifier, platform_max_w, platform_max_h);
    Box(dialog_modifier).child(scrollable_body)
}

/// A modal dialog rendered in the overlay layer with scrim and spring animation.
///
/// Unlike the inline `AlertDialog`, this version renders outside the layout tree
/// so it is never clipped by parent containers, scroll areas, or stacks.
///
/// Caller should create a `DialogState` and manage visibility via `show()`/`dismiss()`.
///
/// Focus behavior: dialog content is wrapped in a focus group, so Tab/Shift+Tab
/// cycles within the dialog instead of moving to background elements.
///
/// Escape handling: when the dialog content is focused and `dismiss_on_back_press`
/// is true, pressing Escape calls `on_dismiss_request` (or `state.dismiss()` if
/// no `on_dismiss_request` is set). Set `dismiss_on_back_press = false` or pass
/// `on_dismiss_request = Some(Rc::new(|| {}))` to prevent Escape from closing.
pub fn Dialog(
    state: Rc<DialogState>,
    modifier: Modifier,
    properties: DialogProperties,
    content: View,
) -> View {
    dialog_impl(state, modifier, properties, content, false)
}

/// Compose `BasicAlertDialog`: a dialog hosting arbitrary content with no
/// Material surface of its own.
pub fn BasicAlertDialog(
    state: Rc<DialogState>,
    modifier: Modifier,
    properties: DialogProperties,
    content: View,
) -> View {
    dialog_impl(state, modifier, properties, content, false)
}

fn dialog_impl(
    state: Rc<DialogState>,
    modifier: Modifier,
    properties: DialogProperties,
    content: View,
    paint_surface: bool,
) -> View {
    let overlay = ambient_overlay();
    let overlay_guard =
        remember_with_key(state.key("oguard"), || RefCell::new(None::<OverlayGuard>));

    let current_content = remember_state_with_key(state.key("c"), || Box(Modifier::new()));
    *current_content.borrow_mut() = content;

    // Store properties so the overlay closure reads fresh values each frame
    let props = remember_state_with_key(state.key("p"), || properties.clone());
    state.secure_policy.set(properties.secure_policy);
    // The window backend reads this global; hiding restores what was there
    // before, so a secure dialog does not latch the flag on the whole app.
    if state.is_visible() {
        if !state.was_visible.get() {
            state.previous_secure.set(repose_core::secure_flag_policy());
            state.was_visible.set(true);
        }
        repose_core::set_secure_flag_policy(properties.secure_policy);
    } else if state.was_visible.replace(false) {
        let previous = state.previous_secure.replace(SecureFlagPolicy::Inherit);
        repose_core::set_secure_flag_policy(previous);
    }
    *props.borrow_mut() = properties;

    let current_modifier = remember_state_with_key(state.key("m"), Modifier::new);
    *current_modifier.borrow_mut() = modifier;
    let current_theme = remember_state_with_key(state.key("theme"), theme);
    *current_theme.borrow_mut() = theme();

    let scroll_state: Rc<repose_core::scroll::ScrollState> =
        remember_with_key(state.key("scroll"), repose_core::scroll::ScrollState::new);
    let focus_requester = remember_with_key(state.key("focus"), FocusRequester::new);
    let focus_pending: Rc<Cell<bool>> =
        remember_with_key(state.key("focus_pending"), || Cell::new(true));
    let focus_requested: Rc<Cell<bool>> =
        remember_with_key(state.key("focus_requested"), || Cell::new(false));
    let was_visible: Rc<Cell<bool>> =
        remember_with_key(state.key("was_visible"), || Cell::new(false));
    let visible_now = state.is_visible();
    if visible_now && !was_visible.get() {
        focus_pending.set(true);
        focus_requested.set(false);
        *focus_requester.target.borrow_mut() = None;
    } else if !visible_now && was_visible.get() {
        let owned_focus = !focus_pending.get();
        focus_pending.set(true);
        focus_requested.set(false);
        *focus_requester.target.borrow_mut() = None;
        if owned_focus && !state.restore_opener_focus() {
            FocusManager::new(Vec::new(), None).clear_focus(false);
        }
    }
    was_visible.set(visible_now);
    if visible_now || state.focus_disposer.borrow().is_some() {
        let focus_requester = focus_requester.clone();
        let focus_pending = focus_pending.clone();
        let opener_focus = state.opener_focus.clone();
        let focus_cleanup = move || {
            on_unmount(move || {
                *focus_requester.target.borrow_mut() = None;
                if !focus_pending.get() {
                    FocusManager::new(Vec::new(), None).clear_focus(false);
                    if let Some(requester) = opener_focus.borrow_mut().take() {
                        requester.request_focus();
                    }
                }
                request_frame();
            })
        };
        let disposer = if current_scope().is_some() {
            effect_once_with_key(state.key("focus_lifecycle"), focus_cleanup)
        } else {
            focus_cleanup()
        };
        *state.focus_disposer.borrow_mut() = Some(disposer);
    }

    let platform_state: Rc<RefCell<(Dp, Dp, PaddingValues)>> =
        remember_with_key(state.key("plat"), || {
            RefCell::new(platform_dialog_state(&props.borrow()))
        });
    let prepared = remember_with_key(state.key("prepared"), || {
        RefCell::new(None::<PreparedDialog>)
    });
    let desired_platform = platform_dialog_state(&props.borrow());
    let platform_changed = !same_platform_state(*platform_state.borrow(), desired_platform);
    if platform_changed {
        *platform_state.borrow_mut() = desired_platform;
    }

    let spec = AnimationSpec::tween(
        Duration::from_millis(if visible_now { 200 } else { 100 }),
        Easing::EaseOut,
    );
    let anim_key = state.key("anim");
    let anim = remember_state_with_key(anim_key.clone(), || AnimatedValue::new(0.0, spec));
    let last_target = remember_state_with_key(state.key("atarget"), || f32::NAN);
    let anim_target = if visible_now { 1.0 } else { 0.0 };

    {
        repose_core::animation_driver::touch(&anim_key);
        let mut a = anim.borrow_mut();
        let mut lt = last_target.borrow_mut();
        if lt.is_nan() || (*lt - anim_target).abs() > 1e-6 {
            let active_spec = if anim_target == 0.0 {
                AnimationSpec::tween(
                    Duration::from_millis((100.0 * *a.get()).round().max(1.0) as u64),
                    Easing::EaseOut,
                )
            } else {
                spec
            };
            a.set_spec(active_spec);
            a.set_target(anim_target);
            *lt = anim_target;
            drop(lt);
            drop(a);
            let reg_anim = anim.clone();
            repose_core::animation_driver::register(
                anim_key.clone(),
                Rc::new(RefCell::new(move || reg_anim.borrow_mut().update())),
            );
            request_frame();
        } else {
            let needs_reregister =
                !repose_core::animation_driver::is_registered(&anim_key) && a.is_animating();
            drop(lt);
            drop(a);
            if needs_reregister {
                let reg_anim = anim.clone();
                repose_core::animation_driver::register(
                    anim_key.clone(),
                    Rc::new(RefCell::new(move || reg_anim.borrow_mut().update())),
                );
                request_frame();
            }
        }
    }

    let progress = *anim.borrow().get();
    // HACK (compared to jetpack compose): First-frame kick
    if visible_now && progress < 0.01 {
        request_frame();
    }
    let visible = visible_now || progress > 0.01;
    let animation_active = anim.borrow().is_animating();
    let platform_snapshot = *platform_state.borrow();
    let prepared_snapshot = prepared.borrow().as_ref().map(|view| view.platform);
    let needs_prepare = visible
        && (prepared_snapshot.is_none()
            || prepared_snapshot
                .is_some_and(|snapshot| !same_platform_state(snapshot, platform_snapshot)));
    if needs_prepare {
        let prepared_view = prepare_dialog(
            props.clone(),
            platform_state.clone(),
            focus_requester.clone(),
            focus_pending.clone(),
            focus_requested.clone(),
        );
        *prepared.borrow_mut() = Some(prepared_view);
    }
    if !visible && !animation_active {
        prepared.borrow_mut().take();
    }

    if visible {
        if overlay_guard.borrow().is_none()
            && let Some(overlay) = overlay.clone()
        {
            let builder: Rc<dyn Fn() -> View> = Rc::new({
                let state = state.clone();
                let anim = anim.clone();
                let props = props.clone();
                let prepared = prepared.clone();
                let current_content = current_content.clone();
                let current_modifier = current_modifier.clone();
                let current_theme = current_theme.clone();
                let scroll_state = scroll_state.clone();
                let focus_requester = focus_requester.clone();
                let focus_pending = focus_pending.clone();
                let focus_requested = focus_requested.clone();
                move || {
                    let progress_outer = *anim.borrow().get();
                    let alpha_outer = 0.2 + 0.8 * progress_outer.min(1.0);
                    let (measure, focus_probe, platform) = {
                        let prepared_ref = prepared.borrow();
                        let Some(prepared) = prepared_ref.as_ref() else {
                            return Box(Modifier::new());
                        };
                        (
                            prepared.measure.clone(),
                            prepared.focus_probe.clone(),
                            prepared.platform,
                        )
                    };
                    let content = current_content.borrow().clone();
                    let mut dialog = build_dialog(
                        state.clone(),
                        content,
                        current_modifier.borrow().clone(),
                        props.clone(),
                        platform,
                        scroll_state.clone(),
                        focus_requester.as_ref(),
                        focus_pending.clone(),
                        *current_theme.borrow(),
                        paint_surface,
                    );
                    let mut animated_modifier = dialog.modifier.clone();
                    animated_modifier.alpha = Some(alpha_outer);
                    animated_modifier = animated_modifier
                        .scale(0.95 + 0.05 * progress_outer)
                        .translate(0.0, Dp(10.0).to_px().0 * (1.0 - progress_outer))
                        .transform_origin(0.5, 0.5);
                    dialog.modifier = animated_modifier;

                    if focus_pending.get() && !focus_requested.get() {
                        if focus_requester.target.borrow().is_some() {
                            focus_requester.request_focus();
                            focus_requested.set(true);
                        } else {
                            request_frame();
                        }
                    }

                    let scrim_color = (*state.scrim_color.borrow())
                        .unwrap_or_else(AlertDialogDefaults::scrim_color);
                    let scrim = Box(Modifier::new()
                        .fill_max_size()
                        .background(scrim_color)
                        .alpha(alpha_outer)
                        .focusable(false)
                        .input_blocker()
                        .on_scroll(|_| Vec2::default())
                        .on_click({
                            let state = state.clone();
                            let props = props.clone();
                            move || {
                                let (dismiss, callback) = {
                                    let properties = props.borrow();
                                    (
                                        properties.dismiss_on_click_outside,
                                        properties.on_dismiss_request.clone(),
                                    )
                                };
                                if dismiss {
                                    if let Some(callback) = callback {
                                        callback();
                                    } else {
                                        state.dismiss();
                                    }
                                }
                            }
                        }));
                    let dialog_container = Box(Modifier::new()
                        .fill_max_size()
                        .padding_values(platform.2)
                        .justify_content(JustifyContent::SAFE_CENTER)
                        .align_items(AlignItems::SAFE_CENTER)
                        .hit_passthrough())
                    .child((dialog, focus_probe));
                    ZStack(Modifier::new().fill_max_size().absolute()).child((
                        scrim,
                        measure,
                        dialog_container,
                    ))
                }
            });

            let back_state = state.clone();
            let back_props = props.clone();
            let back_handler: Rc<dyn Fn() -> bool> = Rc::new(move || {
                let (dismiss, callback) = {
                    let props = back_props.borrow();
                    (
                        props.dismiss_on_back_press,
                        props.on_dismiss_request.clone(),
                    )
                };
                if dismiss {
                    if let Some(callback) = callback {
                        callback();
                    } else {
                        back_state.dismiss();
                    }
                }
                dismiss
            });
            *overlay_guard.borrow_mut() =
                Some(overlay.show_guard_with_back(builder, 1000.0, false, back_handler));
        }
    } else {
        *overlay_guard.borrow_mut() = None;
    }

    Box(Modifier::new())
}

/// Configuration for alert dialog (dimensions in [`Dp`]).
#[derive(Clone)]
pub struct AlertDialogConfig {
    pub modifier: Modifier,
    pub scrim_color: Color,
    pub min_width: Dp,
    pub max_width: Dp,
    pub horizontal_padding: Dp,
    pub shape_radius: Option<Dp>,
    pub container_color: Color,
    pub tonal_elevation: Dp,
    pub icon: Option<View>,
    pub properties: DialogProperties,
}

impl Default for AlertDialogConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            scrim_color: AlertDialogDefaults::scrim_color(),
            min_width: AlertDialogDefaults::MIN_WIDTH,
            max_width: AlertDialogDefaults::MAX_WIDTH,
            horizontal_padding: AlertDialogDefaults::HORIZONTAL_PADDING,
            shape_radius: None,
            container_color: theme().surface_container_high,
            tonal_elevation: Dp::ZERO,
            icon: None,
            properties: DialogProperties::default(),
        }
    }
}

/// An improved AlertDialog using the overlay-based `Dialog`.
///
/// Shows a centered modal surface with title, text, confirm button, and optional
/// dismiss button. Managed via a shared `DialogState`.
pub fn AlertDialog(
    state: Rc<DialogState>,
    title: View,
    text: View,
    confirm_button: View,
    dismiss_button: Option<View>,
    config: AlertDialogConfig,
) -> View {
    state.set_scrim_color(Some(config.scrim_color));

    let mut content_m = Modifier::new()
        .fill_max_width()
        .background(config.container_color)
        .clip_rounded(
            config
                .shape_radius
                .unwrap_or_else(|| theme().shapes.extra_large),
        );
    content_m = apply_tonal_elevation(content_m, config.tonal_elevation, config.container_color);
    let content = Box(content_m).child(super::alert_dialog_body(
        title,
        text,
        confirm_button,
        dismiss_button,
        config.horizontal_padding,
        config.icon.clone(),
    ));

    dialog_impl(
        state,
        Modifier::new()
            .min_width(config.min_width)
            .max_width(config.max_width)
            .then(config.modifier),
        config.properties,
        content,
        false,
    )
}

/// Configuration for [`DatePickerDialog`].
#[derive(Clone)]
pub struct DatePickerDialogConfig {
    pub modifier: Modifier,
    pub shape_radius: Option<Dp>,
    pub colors: super::DatePickerColors,
    pub confirm_label: String,
    pub dismiss_label: String,
    pub properties: DialogProperties,
}

impl Default for DatePickerDialogConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            shape_radius: None,
            colors: super::DatePickerColors::default(),
            confirm_label: super::DatePickerDefaults::CONFIRM_LABEL.to_string(),
            dismiss_label: super::DatePickerDefaults::DISMISS_LABEL.to_string(),
            properties: DialogProperties {
                use_platform_default_width: false,
                ..DialogProperties::default()
            },
        }
    }
}

/// M3 Date Picker Dialog - wraps [`DatePicker`] inside a modal [`Dialog`]
/// with confirm/cancel buttons. Equivalent to Compose's `DatePickerDialog`.
///
/// The `on_confirm` callback fires when the OK button is pressed.
/// The `on_dismiss` callback fires on Cancel, Escape, or scrim tap.
pub fn DatePickerDialog(
    state: Rc<DialogState>,
    picker_state: Rc<DatePickerState>,
    on_confirm: Rc<dyn Fn(i32, u32, u32)>,
    on_dismiss: Rc<dyn Fn()>,
    config: DatePickerDialogConfig,
) -> View {
    state.set_scrim_color(None);
    let dismiss_state = state.clone();
    let dismiss_callback = on_dismiss.clone();
    let dismiss = Rc::new(move || {
        dismiss_state.dismiss();
        dismiss_callback();
    }) as Rc<dyn Fn()>;
    let confirm_state = state.clone();
    let confirm_callback = on_confirm.clone();
    let confirm = Rc::new(move |year, month, day| {
        confirm_state.dismiss();
        confirm_callback(year, month, day);
    }) as Rc<dyn Fn(i32, u32, u32)>;
    let mut picker_colors = config.colors.clone();
    picker_colors.container_color = Color::TRANSPARENT;
    let content = Box(Modifier::new()
        .fill_max_width()
        .background(config.colors.container_color)
        .clip_rounded(
            config
                .shape_radius
                .unwrap_or_else(|| theme().shapes.extra_large),
        ))
    .child(Column(Modifier::new()).child((DatePicker(
        picker_state.clone(),
        confirm,
        dismiss.clone(),
        DatePickerConfig {
            colors: picker_colors,
            confirm_label: config.confirm_label,
            dismiss_label: config.dismiss_label,
            ..DatePickerConfig::default()
        },
    ),)));

    let mut properties = config.properties.clone();
    if properties.on_dismiss_request.is_none() {
        properties.on_dismiss_request = Some(dismiss.clone());
    }
    dialog_impl(
        state,
        Modifier::new()
            .width(DatePickerDefaults::CONTAINER_WIDTH)
            .max_height(DatePickerDefaults::CONTAINER_HEIGHT)
            .then(config.modifier),
        properties,
        content,
        false,
    )
}

/// Time picker dialog with the vibrant container and shape
/// (Compose `VibrantTimePickerDialog`).
pub fn VibrantTimePickerDialog(
    state: Rc<DialogState>,
    picker_state: Rc<TimePickerState>,
    on_confirm: Rc<dyn Fn(u32, u32)>,
    on_dismiss: Rc<dyn Fn()>,
) -> View {
    TimePickerDialog(
        state,
        picker_state,
        on_confirm,
        on_dismiss,
        TimePickerDialogConfig::vibrant(),
    )
}

/// Configuration for [`TimePickerDialog`].
#[derive(Clone)]
pub struct TimePickerDialogConfig {
    pub modifier: Modifier,
    pub shape_radius: Option<Dp>,
    pub container_color: Color,
    pub colors: super::TimePickerColors,
    pub confirm_label: String,
    pub dismiss_label: String,
    pub properties: DialogProperties,
    pub title: Option<View>,
    pub show_mode_toggle: bool,
    /// Whether the dialog draws its title row. Compose's vibrant layout has
    /// none.
    pub show_title: bool,
    /// Inset around the picker, overriding the standard padding
    /// (Compose's vibrant layout uses 12dp).
    pub content_padding: Option<PaddingValues>,
    /// Whether the dialog draws the action row itself instead of the picker
    /// (Compose's vibrant layout).
    pub actions_in_dialog: bool,
}

impl Default for TimePickerDialogConfig {
    fn default() -> Self {
        Self {
            modifier: Modifier::new(),
            shape_radius: None,
            container_color: theme().surface_container_high,
            colors: super::TimePickerColors::default(),
            confirm_label: super::TimePickerDefaults::CONFIRM_LABEL.to_string(),
            dismiss_label: super::TimePickerDefaults::DISMISS_LABEL.to_string(),
            properties: DialogProperties {
                use_platform_default_width: false,
                ..DialogProperties::default()
            },
            title: None,
            show_mode_toggle: true,
            show_title: true,
            content_padding: None,
            actions_in_dialog: false,
        }
    }
}

impl TimePickerDialogConfig {
    /// Vibrant variant (Compose `TimePickerDialogDefaults.vibrantShape` /
    /// `vibrantContainerColor`).
    pub fn vibrant() -> Self {
        Self {
            shape_radius: Some(theme().shapes.extra_large),
            container_color: theme().surface_container,
            colors: super::TimePickerColors::vibrant_colors(),
            show_title: false,
            actions_in_dialog: true,
            // The action row owns the bottom edge.
            content_padding: Some(PaddingValues {
                left: Dp(12.0),
                right: Dp(12.0),
                top: Dp(12.0),
                bottom: Dp::ZERO,
            }),
            ..Default::default()
        }
    }
}

/// M3 Time Picker Dialog - wraps [`TimePicker`] inside a modal [`Dialog`]
/// with confirm/cancel buttons. Equivalent to Compose's `TimePickerDialog`.
///
/// The `on_confirm` callback fires when OK is pressed.
/// The `on_dismiss` fires on Cancel or scrim tap.
pub fn TimePickerDialog(
    state: Rc<DialogState>,
    picker_state: Rc<TimePickerState>,
    on_confirm: Rc<dyn Fn(u32, u32)>,
    on_dismiss: Rc<dyn Fn()>,
    config: TimePickerDialogConfig,
) -> View {
    state.set_scrim_color(None);
    let dismiss_state = state.clone();
    let dismiss_callback = on_dismiss.clone();
    let dismiss = Rc::new(move || {
        dismiss_state.dismiss();
        dismiss_callback();
    }) as Rc<dyn Fn()>;
    let confirm_state = state.clone();
    let confirm_callback = on_confirm.clone();
    let confirm = Rc::new(move |hour, minute| {
        confirm_state.dismiss();
        confirm_callback(hour, minute);
    }) as Rc<dyn Fn(u32, u32)>;
    let confirm_for_row = confirm.clone();
    let win_w = get_window_container_width();
    let win_h = get_window_container_height();
    let layout_type = if win_w > win_h && win_w >= 556.0 {
        super::TimePickerLayoutType::Horizontal
    } else {
        super::TimePickerLayoutType::Vertical
    };
    let title_view = config.title.clone().unwrap_or_else(|| {
        let title_text = match picker_state.display_mode.get() {
            TimePickerDisplayMode::Dial => l10n::get(MaterialString::TimePickerDialogTitle),
            TimePickerDisplayMode::Input => l10n::get(MaterialString::TimeInputDialogTitle),
        };
        Text(title_text)
            .size(theme().typography.label_medium)
            .color(theme().on_surface_variant)
    });
    let content = Box(Modifier::new()
        .background(config.container_color)
        .clip_rounded(
            config
                .shape_radius
                .unwrap_or_else(|| theme().shapes.extra_large),
        ))
    .child(
        Column(
            if config.actions_in_dialog && layout_type == super::TimePickerLayoutType::Horizontal {
                // Compose's vibrant measure policy fills a bounded height and
                // centers the content block.
                Modifier::new()
                    .fill_max_height()
                    .justify_content(JustifyContent::CENTER)
            } else {
                Modifier::new()
            },
        )
        .child((
            if config.show_title {
                Box(Modifier::new().padding_values(PaddingValues {
                    left: Dp(24.0),
                    right: Dp::ZERO,
                    top: Dp(24.0),
                    bottom: Dp(20.0),
                }))
                .child(title_view)
            } else {
                Box(Modifier::new())
            },
            Box(
                Modifier::new().padding_values(config.content_padding.unwrap_or(PaddingValues {
                    left: Dp(24.0),
                    right: Dp(24.0),
                    top: Dp::ZERO,
                    bottom: match layout_type {
                        super::TimePickerLayoutType::Horizontal => Dp(8.0),
                        super::TimePickerLayoutType::Vertical => Dp(24.0),
                    },
                })),
            )
            .child(TimePicker(
                picker_state.clone(),
                confirm,
                dismiss.clone(),
                TimePickerConfig {
                    colors: config.colors.clone(),
                    layout_type,
                    confirm_label: config.confirm_label.clone(),
                    dismiss_label: config.dismiss_label.clone(),
                    show_mode_toggle: config.show_mode_toggle && !config.actions_in_dialog,
                    show_actions: !config.actions_in_dialog,
                    ..TimePickerConfig::default()
                },
            )),
            if config.actions_in_dialog {
                let colors = config.colors.clone();
                let confirm_label = config.confirm_label.clone();
                let dismiss_label = config.dismiss_label.clone();
                let dismiss_row = dismiss.clone();
                let confirm_row = confirm_for_row.clone();
                let picker_row = picker_state.clone();
                Box(Modifier::new().padding_values(PaddingValues {
                    left: Dp(12.0),
                    right: Dp(12.0),
                    // 12dp from the content, 24 in Compose's landscape policy.
                    top: if layout_type == super::TimePickerLayoutType::Horizontal {
                        Dp(24.0)
                    } else {
                        Dp(12.0)
                    },
                    bottom: Dp(12.0),
                }))
                .child(
                    Row(Modifier::new()
                        .fill_max_width()
                        .align_items(AlignItems::CENTER))
                    .child((
                        super::TimePickerModeToggle(picker_row.clone(), colors),
                        Spacer().modifier(Modifier::new().weight(1.0)),
                        TextButton(
                            Modifier::new(),
                            move || dismiss_row(),
                            ButtonConfig::default(),
                            move || Text(dismiss_label.clone()).single_line(),
                        ),
                        TextButton(
                            Modifier::new(),
                            move || {
                                let (hour, minute) = picker_row.selected_time();
                                confirm_row(hour, minute);
                            },
                            ButtonConfig::default(),
                            move || Text(confirm_label.clone()).single_line(),
                        ),
                    )),
                )
            } else {
                Box(Modifier::new())
            },
        )),
    );

    let mut properties = config.properties.clone();
    if properties.on_dismiss_request.is_none() {
        properties.on_dismiss_request = Some(dismiss.clone());
    }
    dialog_impl(state, config.modifier, properties, content, false)
}

#[cfg(test)]
mod tests {

    #[test]
    fn dropping_a_shown_dialog_restores_the_secure_policy() {
        let original = repose_core::secure_flag_policy();
        let state = DialogState::new();
        state.show();
        state.was_visible.set(true);
        state.previous_secure.set(original);
        repose_core::set_secure_flag_policy(SecureFlagPolicy::SecureOn);
        drop(state);
        assert_eq!(
            repose_core::secure_flag_policy(),
            original,
            "the secure flag is restored"
        );
    }

    #[test]
    fn vibrant_time_picker_dialog_uses_the_vibrant_defaults() {
        let th = theme();
        let config = TimePickerDialogConfig::vibrant();
        assert_eq!(config.container_color, th.surface_container);
        assert_eq!(config.shape_radius, Some(th.shapes.extra_large));
        assert!(!config.show_title, "the vibrant layout has no title row");
        assert!(
            config.actions_in_dialog,
            "the vibrant layout draws the actions itself"
        );
        let inset = config.content_padding.expect("vibrant inset");
        assert_eq!(
            (inset.left, inset.right, inset.top, inset.bottom),
            (Dp(12.0), Dp(12.0), Dp(12.0), Dp::ZERO),
            "the vibrant layout insets the picker by 12dp"
        );
        assert_eq!(config.colors.clock_dial_color, th.surface_container_lowest);
        assert_eq!(
            config.colors.period_selector_selected_container_color,
            th.primary_container
        );
        assert_eq!(
            config.colors.period_selector_selected_content_color,
            th.on_primary_container
        );
        assert_eq!(
            config.colors.selector_color,
            crate::material3::TimePickerDefaults::selector_color(),
            "unchanged roles keep the default colours"
        );
    }
    use super::*;
    use repose_core::runtime::ComposeGuard;
    use repose_core::scope::Scope;
    use repose_core::shortcuts::{
        Action, ShortcutMap, ShortcutState, install_shortcut_map_with_key, with_runtime_state,
    };
    use repose_ui::Text;
    use repose_ui::layout::LayoutEngine;
    use repose_ui::overlay::{OverlayHandle, with_ambient_overlay};
    use std::collections::HashMap;

    fn key_event(key: Key, modifiers: Modifiers) -> KeyEvent {
        KeyEvent {
            key,
            modifiers,
            is_repeat: false,
            event_type: KeyEventType::Down,
            utf16_code_point: 0,
            physical: None,
        }
    }

    #[test]
    fn visible_dialog_overlay_contains_content() {
        let overlay = OverlayHandle::new();
        let state = Rc::new(DialogState::new());
        state.show();
        let content = Text("Settings");
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        scope.run(|| {
            let view = with_ambient_overlay(overlay.clone(), || {
                Dialog(
                    state.clone(),
                    Modifier::new(),
                    DialogProperties::default(),
                    content.clone(),
                )
            });
            let root = overlay.host(Modifier::new().fill_max_size(), view);
            let (scene, _, _) = LayoutEngine::new().layout_frame(
                &root,
                (800, 600),
                &HashMap::new(),
                &repose_ui::Interactions::default(),
                None,
            );
            assert!(scene.nodes.iter().any(|node| matches!(
                node,
                SceneNode::Text { text, .. } if text.as_ref() == "Settings"
            )));
        });
        drop(guard);
        scope.dispose();
    }

    #[test]
    fn alert_dialog_button_receives_click_at_its_center() {
        use crate::material3::{Button, ButtonConfig};
        use repose_ui::hit_test_frame_regions;
        let overlay = OverlayHandle::new();
        let state = Rc::new(DialogState::new());
        state.show();
        let clicked = Rc::new(Cell::new(false));
        let clicked_flag = clicked.clone();
        let button = Button(
            Modifier::new(),
            move || clicked_flag.set(true),
            ButtonConfig::default(),
            || Text("OK"),
        );
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        scope.run(|| {
            let view = with_ambient_overlay(overlay.clone(), || {
                AlertDialog(
                    state.clone(),
                    Text("Title"),
                    Text("Body"),
                    button.clone(),
                    None,
                    AlertDialogConfig::default(),
                )
            });
            let root = overlay.host(Modifier::new().fill_max_size(), view);
            let (scene, hits, sems) = LayoutEngine::new().layout_frame(
                &root,
                (800, 600),
                &HashMap::new(),
                &repose_ui::Interactions::default(),
                None,
            );
            let frame = repose_core::runtime::Frame {
                scene,
                hit_regions: hits,
                semantics_nodes: sems,
                focus_chain: Vec::new(),
            };
            let mut y = 4.0f32;
            while y < 600.0 {
                let mut x = 4.0f32;
                while x < 800.0 {
                    let pos = repose_core::Vec2 { x, y };
                    if let Some(&top_id) = hit_test_frame_regions(&frame, pos).first()
                        && let Some(hit) = frame.hit_regions.iter().find(|h| h.id == top_id)
                        && let Some(click) = &hit.on_click
                    {
                        click();
                    }
                    x += 6.0;
                }
                y += 6.0;
            }
        });
        drop(guard);
        scope.dispose();
        assert!(
            clicked.get(),
            "dialog button on_click fired during grid scan"
        );
    }

    #[test]
    fn alert_dialog_height_stable_across_frames_at_density() {
        use repose_core::locals::{Density, with_density};
        use repose_ui::scroll::{ScrollArea, ScrollState};
        let overlay = OverlayHandle::new();
        let state = Rc::new(DialogState::new());
        state.show();
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        let mut eng = LayoutEngine::new();
        scope.run(|| {
            with_density(Density { scale: 2.75 }, || {
                let rows: Vec<_> = (0..10).map(|_| Text("row")).collect();
                let body = Column(Modifier::new()).with_children(rows);
                let list = ScrollArea(
                    Modifier::new().fill_max_width().max_height(Dp(360.0)),
                    Rc::new(ScrollState::new()),
                    body,
                );
                let view = with_ambient_overlay(overlay.clone(), || {
                    AlertDialog(
                        state.clone(),
                        Text("Members"),
                        list,
                        Text("Save"),
                        Some(Text("Cancel")),
                        AlertDialogConfig::default(),
                    )
                });
                let root = overlay.host(Modifier::new().fill_max_size(), view);
                let mut dialog_heights = Vec::new();
                for _frame in 0..3 {
                    let (scene, _hits, _) = eng.layout_frame(
                        &root,
                        (1080, 2400),
                        &HashMap::new(),
                        &repose_ui::Interactions::default(),
                        None,
                    );
                    let dialog_h = scene
                        .nodes
                        .iter()
                        .filter_map(|n| match n {
                            SceneNode::PushClip { rect, .. } => Some(rect.h),
                            _ => None,
                        })
                        .fold(0.0f32, f32::max);
                    dialog_heights.push(dialog_h);
                }
                assert!(
                    dialog_heights[0] > 700.0,
                    "dialog should size to tall content, got {dialog_heights:?}"
                );
                assert!(
                    (dialog_heights[2] - dialog_heights[0]).abs() < 1.0,
                    "dialog height must not shrink across frames, got {dialog_heights:?}"
                );
            });
        });
        drop(guard);
        scope.dispose();
    }

    #[test]
    fn unmounting_unopened_dialog_does_not_clear_focus() {
        let scope = Scope::new();
        let overlay = OverlayHandle::new();
        let state = Rc::new(DialogState::new());
        let _ = repose_core::runtime::drain_focus_requests();
        scope.run(|| {
            with_ambient_overlay(overlay, || {
                Dialog(
                    state.clone(),
                    Modifier::new(),
                    DialogProperties::default(),
                    Text("Settings"),
                )
            });
        });

        assert!(state.focus_disposer.borrow().is_none());
        scope.dispose();
        drop(state);
        assert!(repose_core::runtime::drain_focus_requests().is_empty());
    }

    #[test]
    fn full_width_dialog_gives_its_content_the_panel_width() {
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        scope.run(|| {
            let marker = Color::from_rgb(255, 0, 127);
            let state = Rc::new(DialogState::new());
            let panel = build_dialog(
                state,
                Box(Modifier::new()
                    .fill_max_width()
                    .height(Dp(16.0))
                    .background(marker)),
                Modifier::new().fill_max_width().max_width(Dp(560.0)),
                Rc::new(RefCell::new(DialogProperties::default())),
                (Dp(560.0), Dp(600.0), PaddingValues::default()),
                Rc::new(repose_core::scroll::ScrollState::new()),
                &FocusRequester::new(),
                Rc::new(Cell::new(false)),
                theme(),
                true,
            );
            let root = ZStack(Modifier::new().fill_max_size()).child(panel);
            let (scene, _, _) = LayoutEngine::new().layout_frame(
                &root,
                (800, 600),
                &HashMap::new(),
                &repose_ui::Interactions::default(),
                None,
            );
            let width = scene.nodes.iter().find_map(|node| match node {
                SceneNode::Rect {
                    rect,
                    brush: Brush::Solid(color),
                    ..
                } if *color == marker => Some(rect.w),
                _ => None,
            });
            assert_eq!(width, Some(560.0));
        });
        drop(guard);
        scope.dispose();
    }

    #[test]
    fn preview_key_lets_global_shortcuts_through() {
        let state = Rc::new(DialogState::new());
        let props = Rc::new(RefCell::new(DialogProperties::default()));
        let shortcuts = ShortcutState::new();
        let command = Modifiers {
            command: true,
            ctrl: !cfg!(target_os = "macos"),
            ..Modifiers::default()
        };

        with_runtime_state(&shortcuts, || {
            assert!(!dialog_preview_key(
                state.clone(),
                props.clone(),
                key_event(Key::Character('s'), command),
            ));
            assert!(!dialog_preview_key(
                state.clone(),
                props.clone(),
                key_event(Key::Character('f'), command),
            ));
            assert!(!dialog_preview_key(
                state.clone(),
                props.clone(),
                key_event(Key::Character('c'), command),
            ));

            let mut custom = ShortcutMap::new();
            custom.insert(
                Key::Character('x'),
                Modifiers::default(),
                Action::Custom("dialog-test".into()),
            );
            let disposer = install_shortcut_map_with_key("dialog-test", custom);
            assert!(!dialog_preview_key(
                state.clone(),
                props.clone(),
                key_event(Key::Character('x'), Modifiers::default()),
            ));
            disposer.run();
        });

        assert!(dialog_preview_key(
            state,
            props,
            key_event(Key::Escape, Modifiers::default()),
        ));
    }

    #[test]
    fn alert_body_buttons_stay_inside_and_hug_short_text() {
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        let marker = Color::from_rgb(255, 0, 127);
        let layout = |text_height: f32| {
            let body = crate::material3::alert_dialog_body(
                Text("Title"),
                Box(Modifier::new()
                    .fill_max_width()
                    .height(Dp(text_height))
                    .background(Color::from_rgb(0, 0, 255))),
                Box(Modifier::new().height(Dp(40.0)).background(marker)),
                None,
                Dp(24.0),
                None,
            );
            let root = ZStack(Modifier::new().fill_max_size())
                .child(Box(Modifier::new().max_height(Dp(600.0))).child(body));
            let (scene, _, _) = LayoutEngine::new().layout_frame(
                &root,
                (800, 600),
                &HashMap::new(),
                &repose_ui::Interactions::default(),
                None,
            );
            scene
                .nodes
                .iter()
                .find_map(|node| match node {
                    SceneNode::Rect {
                        rect,
                        brush: Brush::Solid(color),
                        ..
                    } if *color == marker => Some((rect.y, rect.h)),
                    _ => None,
                })
                .expect("confirm button marker")
        };
        let long = layout(2000.0);
        assert!(long.0 + long.1 <= 600.0, "long content: {long:?}");
        let short = layout(40.0);
        assert!(short.0 < 220.0, "short content: {short:?}");
        drop(guard);
        scope.dispose();
    }

    #[test]
    fn alert_body_buttons_wrap_confirm_first() {
        let scope = Scope::new();
        let guard = ComposeGuard::begin();
        let confirm_color = Color::from_rgb(255, 0, 127);
        let dismiss_color = Color::from_rgb(0, 200, 0);
        let body = crate::material3::alert_dialog_body(
            Text("Title"),
            Box(Modifier::new()
                .fill_max_width()
                .height(Dp(40.0))
                .background(Color::from_rgb(0, 0, 255))),
            Box(Modifier::new()
                .width(Dp(200.0))
                .height(Dp(40.0))
                .background(confirm_color)),
            Some(
                Box(Modifier::new()
                    .width(Dp(200.0))
                    .height(Dp(40.0))
                    .background(dismiss_color))
                .child(Box(Modifier::new())),
            ),
            Dp(24.0),
            None,
        );
        let root = ZStack(Modifier::new().fill_max_size())
            .child(Box(Modifier::new().width(Dp(320.0)).max_height(Dp(600.0))).child(body));
        let (scene, _, _) = LayoutEngine::new().layout_frame(
            &root,
            (800, 600),
            &HashMap::new(),
            &repose_ui::Interactions::default(),
            None,
        );
        let find = |color: Color| {
            scene
                .nodes
                .iter()
                .find_map(|node| match node {
                    SceneNode::Rect {
                        rect,
                        brush: Brush::Solid(c),
                        ..
                    } if *c == color => Some(*rect),
                    _ => None,
                })
                .expect("button marker")
        };
        let confirm = find(confirm_color);
        let dismiss = find(dismiss_color);
        assert!(
            confirm.y < dismiss.y,
            "confirm stacks above dismiss: confirm={confirm:?} dismiss={dismiss:?}"
        );
        assert!(
            dismiss.y >= confirm.y + confirm.h + 3.5,
            "stacked with the MICS-compensated cross spacing: confirm={confirm:?} dismiss={dismiss:?}"
        );
        drop(guard);
        scope.dispose();
    }
}
