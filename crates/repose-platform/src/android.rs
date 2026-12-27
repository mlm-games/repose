//! Android runner (winit native-activity).

mod editor;

use crate::common as rc;

use crate::render::RenderContext;
use crate::*;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use repose_app::ReposeRuntime;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::keyboard::PhysicalKey;
use winit::platform::android::EventLoopBuilderExtAndroid;
use winit::platform::android::activity::AndroidApp;
use winit::platform::android::activity::input::MotionEvent;
use winit::window::{Window, WindowAttributes};

pub use repose_app::AndroidOptions;

#[derive(Default)]
struct MotionTiming {
    time: Option<web_time::Instant>,
    history: Vec<(u64, web_time::Instant, repose_core::Vec2)>,
}

thread_local! {
    static MOTION: std::cell::RefCell<MotionTiming> = std::cell::RefCell::default();
}

fn motion_time(nanos: i64) -> web_time::Instant {
    static ORIGIN: std::sync::OnceLock<web_time::Instant> = std::sync::OnceLock::new();
    let uptime = web_time::Duration::from_nanos(nanos.max(0) as u64);
    *ORIGIN.get_or_init(|| web_time::Instant::now() - uptime) + uptime
}

pub fn observe_motion_event(event: Option<&MotionEvent<'_>>) {
    MOTION.with_borrow_mut(|motion| {
        motion.time = event.map(|event| motion_time(event.event_time()));
        motion.history.clear();
        let Some(event) = event else { return };
        for pointer in event.pointers() {
            let id = pointer.pointer_id() as u64;
            motion.history.extend(pointer.history().map(|p| {
                (
                    id,
                    motion_time(p.event_time()),
                    repose_core::Vec2 { x: p.x(), y: p.y() },
                )
            }));
        }
    });
}

type ExternalSurfaceRoot = Box<dyn FnMut(&mut Scheduler, &RenderContext) -> View>;
std::thread_local! {
    static EXTERNAL_SURFACE_ROOT: std::cell::RefCell<Option<ExternalSurfaceRoot>> =
        const { std::cell::RefCell::new(None) };
}

/// Register the root view composed for an attached native external surface.
///
/// The external surface shares the host's `wgpu::Device`/`Queue` but has its
/// own `ReposeRuntime`, so its layout, focus, and input state never disturb
/// the primary window. Without a registered root the surface stays blank.
pub fn set_external_surface_root(
    root: impl FnMut(&mut Scheduler, &RenderContext) -> View + 'static,
) {
    EXTERNAL_SURFACE_ROOT.with(|slot| *slot.borrow_mut() = Some(Box::new(root)));
}

/// Runtime override for [`AndroidOptions::continuous_redraw`].
///
/// Useful for a settings toggle. Takes precedence over the static option.
#[cfg(target_os = "android")]
static CONTINUOUS_REDRAW: AtomicBool = AtomicBool::new(false);

/// Toggle continuous redraw at runtime (e.g. from a settings switch).
#[cfg(target_os = "android")]
pub fn set_continuous_redraw(enabled: bool) {
    CONTINUOUS_REDRAW.store(enabled, Ordering::Relaxed);
    if enabled {
        repose_core::request_frame();
        crate::wake_event_loop();
    }
}

/// Runtime cap on the presentation rate, overriding
/// [`AndroidOptions::common.max_fps`]. `None` leaves the presentation uncapped.
///
/// A guest core that locks its simulation to its own preferred frame rate needs
/// this: without the cap the host presents as fast as the device allows and the
/// core's frame-locked logic runs that much faster than intended.
#[cfg(target_os = "android")]
static MAX_FPS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
#[cfg(target_os = "android")]
static MAX_FPS_SET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(target_os = "android")]
fn pack_fps(fps: Option<f32>) -> u32 {
    fps.filter(|fps| fps.is_finite() && *fps > 0.0)
        .map(|fps| fps.to_bits().max(1))
        .unwrap_or(0)
}

#[cfg(target_os = "android")]
fn unpack_fps(bits: u32) -> Option<f32> {
    (bits != 0).then(|| f32::from_bits(bits))
}

/// Cap the presentation rate at runtime. `None` presents uncapped.
#[cfg(target_os = "android")]
pub fn set_max_fps(max_fps: Option<f32>) {
    MAX_FPS.store(pack_fps(max_fps), Ordering::Relaxed);
    MAX_FPS_SET.store(true, Ordering::Relaxed);
    repose_core::request_frame();
    crate::wake_event_loop();
}

fn effective_max_fps(configured: Option<f32>) -> Option<f32> {
    #[cfg(target_os = "android")]
    {
        // An explicit override wins even when it lifts the cap.
        if MAX_FPS_SET.load(Ordering::Relaxed) {
            unpack_fps(MAX_FPS.load(Ordering::Relaxed))
        } else {
            configured
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        configured
    }
}

/// Splash manual latch: once an app calls [`keep_splash_on_screen`], the
/// first presented frame no longer auto-dismisses the splash; the app
/// dismisses it explicitly with [`dismiss_splash`].
static SPLASH_MANUAL_KEEP: AtomicBool = AtomicBool::new(false);

/// Hold the splash screen past the first frame until [`dismiss_splash`] is
/// called (e.g. while a saved session is being restored). By default the
/// splash exits on the first presented frame, covering wgpu initialization.
/// No-op where the hosting Activity did not install the compat splash (the
/// platform theme splash still auto-dismisses on first draw).
pub fn keep_splash_on_screen() {
    SPLASH_MANUAL_KEEP.store(true, Ordering::Relaxed);
    splash_set_keep_on_screen(true);
}

/// Let the splash screen exit now.
pub fn dismiss_splash() {
    SPLASH_MANUAL_KEEP.store(false, Ordering::Relaxed);
    splash_set_keep_on_screen(false);
}

fn splash_set_keep_on_screen(keep: bool) {
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};
    let result = jni_min_helper::jni_with_env(|env| {
        env.call_static_method(
            jni_str!("rust/rlobkit/RlobKitMainActivity"),
            jni_str!("setSplashKeepOnScreen"),
            jni_sig!("(Z)V"),
            &[JValue::Bool(keep)],
        )?;
        env.exception_catch()?;
        Ok(())
    });
    if let Err(e) = result {
        log::debug!("repose_platform::android: splash keep={keep} skipped: {e}");
    }
}

/// Push the UI's secure-flag policy onto the Android window, only when it
/// changes.
fn secure_flag_apply(applied: &mut Option<(bool, bool)>) {
    let base = rlobkit_app_events::system_bars::screen_security();
    let overlay = repose_core::secure_flag_policy() == repose_core::SecureFlagPolicy::SecureOn;
    if *applied == Some((base, overlay)) {
        return;
    }
    let secure = base || overlay;
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};
    let result = jni_min_helper::jni_with_env(|env| {
        env.call_static_method(
            jni_str!("rust/rlobkit/RlobKitMainActivity"),
            jni_str!("setSecureFlag"),
            jni_sig!("(Z)V"),
            &[JValue::Bool(secure)],
        )?;
        env.exception_catch()?;
        Ok(())
    });
    if let Err(e) = result {
        log::debug!("repose_platform::android: secure flag={secure} skipped: {e}");
    } else {
        *applied = Some((base, overlay));
    }
}

/// Gesture phases arrive on the Java main thread; the render loop owns all of
/// the state they affect, so they are queued here and woken through the event
/// loop proxy.
static BACK_EVENTS: Mutex<VecDeque<rlobkit_app_events::back::BackEvent>> =
    Mutex::new(VecDeque::new());

fn install_back_bridge() {
    rlobkit_app_events::back::set_on_back_event(|event| {
        BACK_EVENTS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(event);
        crate::wake_event_loop();
    });
    rlobkit_app_events::back::set_on_back(|| {
        if rlobkit_app_events::back::handled() {
            rlobkit_app_events::back::BackOutcome::Consumed
        } else {
            rlobkit_app_events::back::BackOutcome::PropagateToSystem
        }
    });
}

fn back_edge(edge: rlobkit_app_events::back::SwipeEdge) -> repose_core::back::SwipeEdge {
    match edge {
        rlobkit_app_events::back::SwipeEdge::Left => repose_core::back::SwipeEdge::Left,
        rlobkit_app_events::back::SwipeEdge::Right => repose_core::back::SwipeEdge::Right,
    }
}

fn take_back_event() -> Option<rlobkit_app_events::back::BackEvent> {
    BACK_EVENTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .pop_front()
}

struct AndroidActivationHandler {
    active: Arc<AtomicBool>,
    needs_full: Arc<AtomicBool>,
}

impl accesskit::ActivationHandler for AndroidActivationHandler {
    fn request_initial_tree(&mut self) -> Option<accesskit::TreeUpdate> {
        self.active.store(true, Ordering::Release);
        self.needs_full.store(true, Ordering::Release);
        crate::wake_event_loop();
        Some(repose_core::a11y::A11yTree::initial_tree())
    }
}

struct AndroidActionHandler {
    pending_actions: Arc<Mutex<Vec<accesskit::ActionRequest>>>,
}

impl accesskit::ActionHandler for AndroidActionHandler {
    fn do_action(&mut self, request: accesskit::ActionRequest) {
        self.pending_actions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(request);
        crate::wake_event_loop();
    }
}

fn create_android_a11y_adapter(
    el: &winit::event_loop::ActiveEventLoop,
    actions: Arc<Mutex<Vec<accesskit::ActionRequest>>>,
    active: Arc<AtomicBool>,
    needs_full: Arc<AtomicBool>,
) -> Option<accesskit_android::InjectingAdapter> {
    use accesskit_android::jni::objects::JClass;
    use accesskit_android::jni::{JValue, JavaVM, jni_sig, jni_str};
    use winit::platform::android::ActiveEventLoopExtAndroid;
    let app = el.android_app();
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr() as *mut _) };
    vm.attach_current_thread(
        |env| -> Result<
            Option<accesskit_android::InjectingAdapter>,
            accesskit_android::jni::errors::Error,
        > {
            let fail = |env: &mut accesskit_android::jni::Env<'_>, stage: &str| {
                env.exception_clear();
                log::warn!("repose_platform::android: host view lookup failed at {stage}");
            };
            macro_rules! try_step {
                ($env:expr, $stage:expr, $call:expr) => {
                    match $call {
                        Ok(v) => v,
                        Err(_) => {
                            fail($env, $stage);
                            return Ok(None);
                        }
                    }
                };
            }
            let activity = unsafe {
                accesskit_android::jni::objects::JObject::from_raw(
                    env,
                    app.activity_as_ptr() as *mut _,
                )
            };
            let loader = try_step!(
                env,
                "getClassLoader",
                env.call_method(
                    &activity,
                    jni_str!("getClassLoader"),
                    jni_sig!("()Ljava/lang/ClassLoader;"),
                    &[],
                )
            );
            let loader = try_step!(env, "loader object", loader.l());
            let class_name = try_step!(
                env,
                "new_string",
                env.new_string("rust.rlobkit.RlobKitMainActivity")
            );
            let cls_obj = try_step!(
                env,
                "loadClass",
                env.call_method(
                    &loader,
                    jni_str!("loadClass"),
                    jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
                    &[JValue::Object(&class_name)],
                )
            );
            let cls_obj = try_step!(env, "class object", cls_obj.l());
            let cls = try_step!(env, "cast class", env.as_cast::<JClass>(&cls_obj));
            let view_val = try_step!(
                env,
                "invoke accessibilityHostView",
                env.call_static_method(
                    &*cls,
                    jni_str!("accessibilityHostView"),
                    jni_sig!("()Landroid/view/View;"),
                    &[],
                )
            );
            let view = try_step!(env, "view object", view_val.l());
            if view.is_null() {
                log::debug!("repose_platform::android: surface view unavailable yet");
                return Ok(None);
            }
            Ok(Some(accesskit_android::InjectingAdapter::new(
                env,
                &view,
                AndroidActivationHandler { active, needs_full },
                AndroidActionHandler {
                    pending_actions: actions,
                },
            )))
        },
    )
    .ok()?
}

/// Run an Android app with default [`AndroidOptions`].
///
/// Deprecated: use [`run_android_app_with_options`] with
/// `AndroidOptions::default()` instead. This may be removed in a future release.
#[deprecated(
    note = "use run_android_app_with_options(app, root, AndroidOptions) instead; this may be removed in a future release"
)]
pub fn run_android_app(
    app: AndroidApp,
    root: impl FnMut(&mut Scheduler, &RenderContext) -> View + 'static,
) -> anyhow::Result<()> {
    run_android_app_with_options(app, root, AndroidOptions::default())
}

/// Run an Android app with explicit [`AndroidOptions`].
///
/// Back is dispatched to the topmost overlay with a back handler, then to
/// [`repose_navigation::back`]. While neither can handle it the Activity keeps
/// its back callback unregistered, so Android plays its own back-to-home
/// animation. On Android 14 the gesture's progress is exposed through
/// [`repose_core::back`] for the duration of the drag.
///
/// Predictive back needs `android:enableOnBackInvokedCallback="true"` in the
/// merged manifest.
pub fn run_android_app_with_options(
    app: AndroidApp,
    root: impl FnMut(&mut Scheduler, &RenderContext) -> View + 'static,
    options: AndroidOptions,
) -> anyhow::Result<()> {
    // Android logcat init is owned by the app: call
    // `rlobkit_app_events::android_log::init` from `android_main` before
    // this runner starts. The runner stays logger-agnostic so apps keep
    // one shared tracing backend with no `log`-global races.
    crate::haptics::install();
    repose_core::animation::set_clock(Box::new(repose_core::animation::SystemClock));
    repose_core::back::set_gesture(false, 0.0);
    rlobkit_app_events::back::set_handled(false);
    // Forward system insets into the locals defaults (the Repose analog of
    // Compose providing LocalWindowInsets from the platform window).
    // Scaffold consumes these; apps must not register their own callback
    // (the subscriber is single).
    rlobkit_app_events::insets::set_on_insets(|i| {
        repose_core::locals::set_window_insets_default(repose_core::locals::WindowInsets {
            top: i.top.max(i.display_cutout.top as f32),
            bottom: i.bottom,
            left: i.left.max(i.display_cutout.left as f32),
            right: i.right.max(i.display_cutout.right as f32),
            ime_bottom: i.ime_bottom.max(0.0),
            corner_radius: i.corner_radius.max(0.0),
        });
        crate::wake_event_loop();
    });
    let event_loop = winit::event_loop::EventLoopBuilder::new()
        .with_android_app(app.clone())
        .build()?;
    crate::set_event_loop_proxy(event_loop.create_proxy());
    install_back_bridge();

    struct AppState {
        root: Box<dyn FnMut(&mut Scheduler, &RenderContext) -> View>,
        render: RenderContext,
        options: AndroidOptions,

        window: Option<Arc<Window>>,
        backend: Option<repose_render_wgpu::WgpuBackend>,
        rt: ReposeRuntime,
        external_rt: ReposeRuntime,
        external_root: Option<ExternalSurfaceRoot>,
        external_surface_commands: std::sync::mpsc::Receiver<crate::ExternalSurfaceEvent>,
        external_window: Option<ndk::native_window::NativeWindow>,
        external_gestures: rc::TouchGestureState,
        external_pacer: rc::FramePacer,
        external_failures: u8,
        external_surface_size: (u32, u32),
        /// Ratio from host device pixels to layout pixels, from
        /// `sync_viewport`. 1.0 unless device texture limits clamped the
        /// framebuffer below the window, but it must be applied to every
        /// incoming position or hit testing drifts off the drawn output.
        input_fit: f32,

        // Shared touch-scroll / pinch / swipe gesture state
        touch_gestures: rc::TouchGestureState,

        ime_visible: bool,
        editor: editor::Editor,
        /// Focused id the keyboard was last shown for.
        ime_shown_for: Option<u64>,

        /// Buttons arrive as native keycodes, axes have no source yet.
        #[cfg(feature = "gamepad")]
        gamepad: crate::gamepad::AndroidBackend,

        surface_active: bool,
        first_frame_presented: bool,
        in_foreground: bool,
        occluded: bool,
        os_focused: bool,
        ime_output_allowed: bool,
        surface_retry_pending: bool,
        surface_retry_at: Option<web_time::Instant>,
        render_retry_pending: bool,
        render_retry_at: Option<web_time::Instant>,

        frame_pacer: rc::FramePacer,
        redraw_deferred: bool,
        secure_flags: Option<(bool, bool)>,
        /// A committed gesture whose back dispatch waits for the transition to
        /// finish leaving.
        pending_back: bool,

        a11y_adapter: Option<accesskit_android::InjectingAdapter>,
        a11y_actions: Arc<Mutex<Vec<accesskit::ActionRequest>>>,
        a11y_tree: repose_core::a11y::A11yTree,
        a11y_active: Arc<AtomicBool>,
        a11y_needs_full: Arc<AtomicBool>,
        a11y_create_attempts: u32,
    }

    impl AppState {
        fn new(
            root: Box<dyn FnMut(&mut Scheduler, &RenderContext) -> View>,
            options: AndroidOptions,
            app: AndroidApp,
        ) -> Self {
            Self {
                root,
                render: RenderContext::new(),
                options,
                window: None,
                backend: None,
                rt: ReposeRuntime::new(),
                external_rt: ReposeRuntime::new(),
                external_root: EXTERNAL_SURFACE_ROOT.with(|slot| slot.borrow_mut().take()),
                external_surface_commands: {
                    let (tx, rx) = std::sync::mpsc::channel();
                    *crate::EXTERNAL_SURFACE_COMMANDS
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = Some(tx);
                    rx
                },
                external_window: None,
                external_gestures: rc::TouchGestureState::default(),
                external_pacer: rc::FramePacer::new(Some(60.0)),
                external_failures: 0,
                external_surface_size: (0, 0),
                input_fit: 1.0,

                touch_gestures: rc::TouchGestureState::default(),

                ime_visible: false,
                editor: editor::Editor::new(app),
                ime_shown_for: None,
                #[cfg(feature = "gamepad")]
                gamepad: crate::gamepad::create_android_backend().expect("android gamepad backend"),
                surface_active: false,
                first_frame_presented: false,
                in_foreground: false,
                occluded: false,
                os_focused: true,
                ime_output_allowed: false,
                surface_retry_pending: false,
                surface_retry_at: None,
                render_retry_pending: false,
                render_retry_at: None,

                frame_pacer: rc::FramePacer::new(effective_max_fps(options.common.max_fps)),
                redraw_deferred: false,
                secure_flags: None,
                pending_back: false,

                a11y_adapter: None,
                a11y_actions: Arc::new(Mutex::new(Vec::new())),
                a11y_tree: repose_core::a11y::A11yTree::default(),
                a11y_active: Arc::new(AtomicBool::new(false)),
                a11y_needs_full: Arc::new(AtomicBool::new(false)),
                a11y_create_attempts: 0,
            }
        }

        /// Mirrors the runtime cap onto the pacer, which was built from the
        /// static option and outlives any later override.
        fn apply_max_fps(&self) {
            let cap = effective_max_fps(self.options.common.max_fps);
            if self.frame_pacer.max_fps() != cap {
                self.frame_pacer.set_max_fps(cap);
            }
        }

        fn request_redraw(&self) {
            repose_core::request_frame();
        }

        fn drain_external_surface_events(&mut self) {
            while let Ok(event) = self.external_surface_commands.try_recv() {
                match event {
                    crate::ExternalSurfaceEvent::Created { native_window } => {
                        self.close_external_surface();
                        self.external_rt.sched.window_focused = true;
                        self.external_window = Some(native_window);
                    }
                    crate::ExternalSurfaceEvent::Changed { width, height } => {
                        self.external_surface_size = (width, height);
                        self.external_failures = 0;
                        self.external_rt.frame_cache = None;
                        if let Some(backend) = self.backend.as_mut() {
                            backend.resize_external_surface(width, height);
                        }
                    }
                    crate::ExternalSurfaceEvent::Destroyed => self.close_external_surface(),
                    crate::ExternalSurfaceEvent::Touch {
                        action,
                        id,
                        x,
                        y,
                        time_ms,
                    } => {
                        self.dispatch_external_touch(action, id as u64, x, y, time_ms);
                    }
                }
                request_frame();
            }
        }

        fn close_external_surface(&mut self) {
            if let Some(backend) = self.backend.as_mut() {
                backend.detach_external_surface();
            }
            if self.external_window.take().is_some() {
                self.external_rt.handle_focus_lost();
                self.external_gestures = rc::TouchGestureState::default();
            }
            self.external_rt.frame_cache = None;
            self.external_surface_size = (0, 0);
            self.external_failures = 0;
        }

        fn dispatch_external_touch(&mut self, action: i32, id: u64, x: f32, y: f32, time_ms: i64) {
            if self.external_rt.frame_cache.is_none() {
                return;
            }
            let (width, height) = self.external_surface_size;
            let rt = &mut self.external_rt;
            let gestures = &mut self.external_gestures;
            let pos = (
                x * rt.sched.size.0 as f32 / width as f32,
                y * rt.sched.size.1 as f32 / height as f32,
            );
            let time = motion_time(time_ms.saturating_mul(1_000_000));
            match action {
                0 => {
                    gestures.touch_started_at(rt, id, pos, time);
                }
                1 | 3 => {
                    gestures.touch_ended_at(rt, id, pos, action == 3, time);
                }
                2 => {
                    gestures.touch_moved_at(rt, id, pos, rt.scale, time, &[]);
                }
                _ => return,
            }
            crate::runner_common::sync_touch_points(rt, gestures);
        }

        fn update_external_surface(&mut self, do_compose: bool, scale: f32) {
            let (width, height) = self.external_surface_size;
            if width == 0 || height == 0 {
                return;
            }
            let (Some(window), Some(backend), Some(root)) = (
                &self.external_window,
                self.backend.as_mut(),
                self.external_root.as_mut(),
            ) else {
                return;
            };
            if backend.external_surface_size() == (0, 0)
                && let Err(error) = backend.attach_external_surface(window.clone(), width, height)
            {
                log::error!("attach external surface: {error:#}");
                self.retry_external_surface();
                return;
            }
            let (bw, bh) = backend.external_surface_size();
            if do_compose
                || self.external_rt.frame_cache.is_none()
                || self.external_rt.sched.size != (bw, bh)
            {
                self.external_rt.set_viewport_and_scale(bw, bh, scale);
                let output = self.external_rt.frame(root, &self.render);
                let frame = output.into_shared_frame();
                self.external_rt.after_compose_shared(frame.clone(), scale);
                self.external_rt.cache_frame(frame);
                self.process_render_commands();
            }
            if let Some(frame) = &self.external_rt.frame_cache
                && let Some(backend) = self.backend.as_mut()
            {
                if backend.render_external_surface(&frame.scene) {
                    self.external_failures = 0;
                } else {
                    self.retry_external_surface();
                }
            }
        }

        fn retry_external_surface(&mut self) {
            self.external_failures = self.external_failures.saturating_add(1);
            if self.external_failures <= 6 {
                request_frame();
            } else if self.external_failures == 7 {
                log::warn!("external surface awaiting a new frame or size");
            }
        }

        fn run_external_frame(&mut self, el: &winit::event_loop::ActiveEventLoop) {
            use winit::event_loop::ControlFlow;
            let now = web_time::Instant::now();
            if self.external_rt.is_wakeup_due(now) {
                request_frame();
            }
            if repose_core::frame_clock::peek_frame_request()
                || repose_core::frame_clock::peek_present_request()
            {
                if let Some(deadline) = self.external_pacer.deadline(now) {
                    el.set_control_flow(ControlFlow::WaitUntil(deadline));
                    return;
                }
                let compose = take_frame_request();
                let _ = take_present_request();
                if compose {
                    self.external_rt.tick_overlays();
                    self.external_rt.poll_gesture_timers();
                    self.external_rt.tick_animations();
                }
                self.process_render_commands();
                self.update_external_surface(compose, self.scale());
                self.external_pacer.rendered(web_time::Instant::now());
            }
            let now = web_time::Instant::now();
            let requested = repose_core::frame_clock::peek_frame_request()
                || repose_core::frame_clock::peek_present_request();
            let deadline = if requested {
                Some(self.external_pacer.deadline(now).unwrap_or(now))
            } else {
                self.external_rt
                    .next_wakeup_deadline()
                    .filter(|time| *time > now)
            };
            el.set_control_flow(deadline.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
        }

        /// Whether frames should be forced continuously (static option or a
        /// runtime override from `set_continuous_redraw`).
        fn continuous_redraw(&self) -> bool {
            self.options.continuous_redraw || CONTINUOUS_REDRAW.load(Ordering::Relaxed)
        }

        fn notify_lifecycle(&mut self, state: AppLifecycle) {
            self.rt.push_lifecycle(state);
        }

        fn set_foreground(&mut self, foreground: bool) {
            if self.in_foreground == foreground {
                return;
            }
            self.in_foreground = foreground;
            self.notify_lifecycle(if foreground {
                AppLifecycle::Foreground
            } else {
                AppLifecycle::Background
            });
        }

        fn scale(&self) -> f32 {
            self.window
                .as_ref()
                .map(|w| w.scale_factor() as f32)
                .unwrap_or(1.0)
        }

        fn clear_input_state(&mut self) {
            self.touch_gestures = rc::TouchGestureState::default();
            self.rt.handle_focus_lost();
            self.rt.hover_id = None;
            self.rt.hover_ancestors.clear();
            self.rt.last_focus = None;
            self.rt.sched.window_focused = false;
            self.rt.sched.pointer_pos_px = None;
            self.rt.sched.held_keys.clear();
            self.rt.sched.touch_points.clear();
            self.rt.release_all_mouse_buttons();
            self.rt.held_keys.clear();
            self.rt.pressed_ids.clear();
            self.rt.key_pressed_active = None;
            self.rt.ime_preedit = false;
            self.rt.modifiers = Default::default();
            #[cfg(feature = "gamepad")]
            {
                use repose_core::input::{GamepadEvent, GamepadId};
                let mut releases = Vec::new();
                for (id, pad) in &self.rt.gamepads {
                    let id = GamepadId(*id);
                    for button in &pad.pressed {
                        releases.push(GamepadEvent::Button {
                            id,
                            button: *button,
                            pressed: false,
                        });
                    }
                    for axis in pad.axes.keys() {
                        releases.push(GamepadEvent::Axis {
                            id,
                            axis: *axis,
                            value: 0.0,
                        });
                    }
                }
                for event in releases {
                    self.rt.handle_gamepad(&event);
                }
            }
            self.ime_visible = false;
            self.ime_shown_for = None;
            self.editor.hide_toolbar();
            self.editor.sync(&self.rt, None, false);
            if let Some(win) = &self.window {
                rc::set_ime_for_textfield(win, false);
            }
        }

        fn try_recreate_surface(&mut self) -> bool {
            let Some(window) = self.window.clone() else {
                return false;
            };
            let size = window.inner_size();
            if size.width == 0 || size.height == 0 {
                return false;
            }
            let result = match self.backend.as_mut() {
                Some(backend) => backend.recreate_surface(&window),
                None => return false,
            };
            match result {
                Ok(()) => {
                    let scale = window.scale_factor() as f32;
                    self.sync_window_size(size, scale);
                    true
                }
                Err(e) => {
                    log::warn!("surface recreate failed: {e:?}");
                    false
                }
            }
        }

        fn defer_render_retry(&mut self) {
            let now = web_time::Instant::now();
            let retry_at = now + web_time::Duration::from_millis(100);
            self.render_retry_pending = true;
            self.render_retry_at = self
                .frame_pacer
                .deadline(now)
                .into_iter()
                .chain(Some(retry_at))
                .max();
        }

        fn handle_frame_result(&mut self, presented: bool) {
            if presented {
                self.render_retry_pending = false;
                self.render_retry_at = None;
                if !self.first_frame_presented {
                    self.first_frame_presented = true;
                    if !SPLASH_MANUAL_KEEP.load(Ordering::Relaxed) {
                        splash_set_keep_on_screen(false);
                    }
                }
            } else if self
                .backend
                .as_ref()
                .is_some_and(|backend| backend.surface.is_some())
            {
                self.defer_render_retry();
            } else {
                self.defer_surface_retry();
            }
        }

        fn defer_surface_retry(&mut self) {
            let now = web_time::Instant::now();
            let retry_at = now + web_time::Duration::from_millis(100);
            self.surface_retry_pending = true;
            self.render_retry_pending = false;
            self.render_retry_at = None;
            self.surface_retry_at = self
                .frame_pacer
                .deadline(now)
                .into_iter()
                .chain(Some(retry_at))
                .max();
            self.surface_active = false;
        }

        fn activate_surface(&mut self) {
            self.surface_retry_pending = false;
            self.surface_retry_at = None;
            self.render_retry_pending = false;
            self.render_retry_at = None;
            self.surface_active = true;
            self.request_redraw();
        }

        fn dp_px(&self, dp: f32) -> f32 {
            dp * self.scale()
        }

        /// Sync the soft keyboard with the currently focused textfield.
        /// When `force` is set, re-show the keyboard even if it is already
        /// marked visible.
        fn update_ime_state(&mut self, force: bool, ime_allowed: bool) {
            let Some(win) = self.window.clone() else {
                return;
            };

            let focused_tf = if ime_allowed { self.ime_target() } else { None };
            let ime_active = focused_tf.is_some();
            let managed = self.editor.sync(&self.rt, focused_tf, force);
            if !force && focused_tf == self.ime_shown_for && ime_active == self.ime_visible {
                return;
            }

            if !managed {
                win.set_ime_allowed(ime_active);
            }
            self.ime_visible = ime_active;
            self.ime_shown_for = focused_tf;
            if !ime_active {
                self.rt.finish_compositions();
            }
        }

        // IME inset is normally supplied by the app itself, which forwards
        // rlobkit-app-events' real system-bar + IME insets into
        // repose_core::locals. This estimate is only a fallback for apps that
        // have not wired an insets source yet.
        fn update_ime_inset(&self) {
            if rlobkit_app_events::insets::last_window_insets().is_some() {
                return;
            }
            // Prefer live insets (filled by the app, check mlm-games/retorrent for eg). If the keyboard is
            // closed, keep the authoritative 0 (or clear a stale estimate).
            let current = repose_core::locals::window_insets();
            if current.ime_bottom > 0.0 || !self.ime_visible {
                if !self.ime_visible && current.ime_bottom != 0.0 {
                    repose_core::locals::set_ime_inset(0.0);
                }
                return;
            }

            // Fallback only when the IME is visible but the app hasn't
            // supplied real insets yet.
            let h = self.options.ime_height_px.unwrap_or_else(|| {
                // Estimate ~40% of window's shorter dimension as default IME height
                let size = self
                    .window
                    .as_ref()
                    .map(|w| w.inner_size())
                    .unwrap_or_default();
                (size.width.min(size.height) as f32 * 0.4).max(200.0)
            });
            repose_core::locals::set_ime_inset(h);
        }

        fn sync_window_size(&mut self, size: PhysicalSize<u32>, scale: f32) {
            self.input_fit = rc::sync_viewport(&mut self.rt, &mut self.backend, size, scale);
            // Recompute IME inset estimate when window size changes
            self.update_ime_inset();
        }

        fn process_render_commands(&mut self) {
            let Some(backend) = &mut self.backend else {
                return;
            };
            repose_render_wgpu::apply_render_commands(backend, self.render.drain()).log_failures();
        }

        /// Force the IME open on a touch only when the finger is on a text
        /// input. Dismissing the keyboard leaves focus on the field; forcing
        /// on every touch would pop it back up on the first tap elsewhere.
        fn ime_force_for_touch(&self, pos_px: (f32, f32)) -> bool {
            self.rt.frame_cache.as_ref().is_some_and(|frame| {
                rc::touch_hits_text_input(
                    frame,
                    repose_core::Vec2 {
                        x: pos_px.0,
                        y: pos_px.1,
                    },
                )
            })
        }

        /// The focused node that should receive IME input, if any.
        fn ime_target(&self) -> Option<u64> {
            if !self.in_foreground || !self.rt.sched.window_focused {
                return None;
            }
            self.rt.sched.focused.filter(|id| {
                self.rt.frame_cache.as_ref().is_some_and(|frame| {
                    rc::is_editable_textfield_hit(frame, *id) || rc::has_ime_handler(frame, *id)
                })
            })
        }

        fn current_ime_allowed(&self) -> bool {
            self.ime_output_allowed && self.ime_target().is_some()
        }

        fn dispatch_action(&mut self, action: repose_core::shortcuts::Action) -> bool {
            if self.rt.dispatch_action(action) {
                let ime_allowed = self.current_ime_allowed();
                self.update_ime_state(false, ime_allowed);
                return true;
            }

            false
        }

        fn drain_back_events(&mut self) {
            if self.pending_back {
                if repose_core::back::commit_settled() {
                    self.pending_back = false;
                    self.finish_back_dispatch(true);
                } else if repose_core::back::committing() {
                    // Nothing else may be asking for frames: a screen that does
                    // not read `progress()` would otherwise never wake up to
                    // dispatch the back it committed.
                    repose_core::request_frame();
                } else {
                    self.pending_back = false;
                    self.finish_back_dispatch(true);
                }
            }
            while let Some(event) = take_back_event() {
                match event {
                    rlobkit_app_events::back::BackEvent::Started { edge, touch_y } => {
                        self.flush_pending_back();
                        repose_core::back::set_edge(back_edge(edge));
                        repose_core::back::set_touch_y(touch_y);
                        repose_core::back::set_gesture(true, 0.0);
                    }
                    rlobkit_app_events::back::BackEvent::Progress {
                        progress,
                        edge,
                        touch_y,
                    } => {
                        self.flush_pending_back();
                        repose_core::back::set_edge(back_edge(edge));
                        repose_core::back::set_touch_y(touch_y);
                        repose_core::back::set_gesture(true, progress);
                    }
                    rlobkit_app_events::back::BackEvent::Cancelled => {
                        if !self.pending_back {
                            repose_core::back::cancel();
                        }
                    }
                    rlobkit_app_events::back::BackEvent::Invoked => {
                        // Let the gesture finish leaving before the screen
                        // pops: Android commits near a third of the drag, and
                        // dispatching at once would cut the page out mid-fade.
                        let gesture = repose_core::back::active();
                        self.flush_pending_back();
                        if gesture {
                            repose_core::back::commit();
                            self.pending_back = true;
                        } else {
                            self.finish_back_dispatch(false);
                        }
                    }
                }
            }
        }

        fn flush_pending_back(&mut self) {
            if self.pending_back {
                self.pending_back = false;
                self.finish_back_dispatch(true);
            }
        }

        fn finish_back_dispatch(&mut self, gesture_played: bool) {
            repose_core::back::take_committed();
            // Only a gesture that actually played the transition may skip the
            // pop animation: a plain back press still has to show one.
            if gesture_played {
                repose_core::back::mark_committed();
            }
            repose_core::back::set_gesture(false, 0.0);
            let handled = self.dispatch_back_request();
            if handled {
                self.request_redraw();
            } else {
                rlobkit_app_events::back::finish();
            }
        }

        fn dispatch_back_request(&mut self) -> bool {
            self.rt.overlay.handle_back() || repose_navigation::back::handle()
        }

        /// Tell the Activity whether back has somewhere to go. `false`
        /// unregisters its callback so Android plays the back-to-home animation
        /// itself instead of showing a dead gesture at the root.
        fn sync_back_handled(&self) {
            let handled =
                self.rt.overlay.has_back_handler() || repose_navigation::back::can_handle();
            rlobkit_app_events::back::set_handled(handled);
        }

        fn overlay_drag_indicator(&self, scene: &mut Scene) {
            let _dnd_guard = self.rt.dnd_context.enter();
            Self::overlay_drag_indicator_static(scene, self.rt.mouse_pos_px);
        }

        fn overlay_drag_indicator_static(scene: &mut Scene, pos: (f32, f32)) {
            repose_core::dnd::overlay_drag_indicator(scene, pos, false);
        }

        /// Build a backend for `window` on the event loop's display handle and
        /// publish it (plus the shared offscreen device).
        fn try_create_backend(
            &mut self,
            el: &winit::event_loop::ActiveEventLoop,
            window: Arc<Window>,
            scale_factor: f32,
        ) -> anyhow::Result<()> {
            let mut b = repose_render_wgpu::WgpuBackend::new_with_options(
                window.clone(),
                Some(el.owned_display_handle()),
                self.options.common.msaa_samples,
                self.options.common.present_mode,
            )?;
            b.set_pixels_per_point(scale_factor);
            repose_render_wgpu::offscreen::set_shared_device(b.device.clone(), b.queue.clone());
            self.backend = Some(b);
            self.window = Some(window);
            Ok(())
        }
    }

    impl ApplicationHandler<()> for AppState {
        fn suspended(&mut self, _el: &winit::event_loop::ActiveEventLoop) {
            let _event_scope =
                repose_app::lifecycle::enter_dispatchers(self.rt.event_dispatchers());
            self.surface_active = false;
            self.set_foreground(false);
            self.os_focused = false;
            self.surface_retry_pending = false;
            self.surface_retry_at = None;
            rc::flush_clipboard_writes();
            self.render_retry_pending = false;
            self.render_retry_at = None;
            if let Some(backend) = self.backend.as_mut() {
                backend.take_surface();
            }
            if self.pending_back {
                self.pending_back = false;
                self.finish_back_dispatch(true);
            }
            repose_core::back::set_gesture(false, 0.0);
            self.clear_input_state();
        }

        fn resumed(&mut self, el: &winit::event_loop::ActiveEventLoop) {
            self.secure_flags = None;
            let _event_scope =
                repose_app::lifecycle::enter_dispatchers(self.rt.event_dispatchers());
            self.set_foreground(true);
            if self.os_focused {
                self.rt.sched.window_focused = !self.occluded;
            }
            let ime_allowed = self.current_ime_allowed();
            self.update_ime_state(true, ime_allowed);
            if self.window.is_some() {
                if self.try_recreate_surface() {
                    self.activate_surface();
                } else {
                    self.defer_surface_retry();
                }
                return;
            }

            match el.create_window(WindowAttributes::default().with_title("Repose Android")) {
                Ok(win) => {
                    let w = Arc::new(win);
                    let sz = w.inner_size();
                    let sf = w.scale_factor() as f32;
                    self.sync_window_size(sz, sf);
                    if self.a11y_adapter.is_none() {
                        self.a11y_adapter = create_android_a11y_adapter(
                            el,
                            self.a11y_actions.clone(),
                            self.a11y_active.clone(),
                            self.a11y_needs_full.clone(),
                        );
                        if self.a11y_adapter.is_some() {
                            self.a11y_needs_full.store(true, Ordering::Release);
                            log::info!(
                                "repose_platform::android: accessibility adapter attached to host view"
                            );
                        } else {
                            log::warn!(
                                "repose_platform::android: accessibility adapter unavailable"
                            );
                        }
                    }

                    match self.try_create_backend(el, w.clone(), sf) {
                        Ok(()) => {
                            let _ = rc::setup_clipboard();
                        }
                        Err(e) => {
                            log::error!("WGPU backend init failed: {e:?}");
                            el.exit();
                        }
                    }
                }
                Err(e) => {
                    log::error!("Window create failed: {e:?}");
                    el.exit();
                }
            }

            if self.backend.is_some() {
                self.activate_surface();
            }
        }

        fn window_event(
            &mut self,
            el: &winit::event_loop::ActiveEventLoop,
            _id: winit::window::WindowId,
            event: WindowEvent,
        ) {
            let _event_scope =
                repose_app::lifecycle::enter_dispatchers(self.rt.event_dispatchers());
            let _dnd_guard = self.rt.dnd_context.enter();
            self.editor.drain(&mut self.rt);
            match event {
                WindowEvent::CloseRequested => el.exit(),

                WindowEvent::Resized(size) => {
                    self.sync_window_size(size, self.scale());

                    if size.width == 0 || size.height == 0 {
                        if self.backend.is_some() {
                            if let Some(backend) = self.backend.as_mut() {
                                backend.take_surface();
                            }
                            self.defer_surface_retry();
                        }
                    } else if !self.surface_retry_pending {
                        self.request_redraw();
                    }
                }

                WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                    let size = self
                        .window
                        .as_ref()
                        .map(|w| w.inner_size())
                        .unwrap_or_default();
                    self.sync_window_size(size, scale_factor as f32);

                    if size.width == 0 || size.height == 0 {
                        if self.backend.is_some() {
                            if let Some(backend) = self.backend.as_mut() {
                                backend.take_surface();
                            }
                            self.defer_surface_retry();
                        }
                    } else if !self.surface_retry_pending {
                        self.request_redraw();
                    }
                }

                WindowEvent::Focused(focused) => {
                    self.os_focused = focused;
                    let focused = focused && !self.occluded;
                    self.rt.sched.window_focused = focused;
                    if !focused {
                        self.clear_input_state();
                    } else {
                        let ime_allowed = self.current_ime_allowed();
                        self.update_ime_state(true, ime_allowed);
                    }

                    self.request_redraw();
                }

                WindowEvent::Occluded(occluded) => {
                    self.occluded = occluded;
                    if occluded {
                        self.rt.sched.window_focused = false;
                        self.clear_input_state();
                    } else {
                        self.rt.sched.window_focused = self.os_focused;
                        if self.os_focused {
                            let ime_allowed = self.current_ime_allowed();
                            self.update_ime_state(true, ime_allowed);
                        }
                    }

                    self.request_redraw();
                }

                WindowEvent::ModifiersChanged(new_mods) => {
                    crate::runner_common::on_modifiers_changed(&mut self.rt, &new_mods.state());
                }

                // Touch handling (Android primary). Scroll / pinch / swipe
                // recognition lives in common.rs, shared with web + desktop.
                WindowEvent::Touch(mut t) => {
                    let k = self.input_fit as f64;
                    t.location.x *= k;
                    t.location.y *= k;
                    let (time, history) = MOTION.with_borrow(|motion| {
                        let history: Vec<_> = motion
                            .history
                            .iter()
                            .filter(|(id, _, _)| *id == t.id)
                            .map(|&(_, time, point)| {
                                (
                                    time,
                                    repose_core::Vec2 {
                                        x: point.x * self.input_fit,
                                        y: point.y * self.input_fit,
                                    },
                                )
                            })
                            .collect();
                        (
                            motion.time.unwrap_or_else(repose_core::animation::now),
                            history,
                        )
                    });
                    if t.phase == winit::event::TouchPhase::Started {
                        let pos_px = (t.location.x as f32, t.location.y as f32);
                        self.touch_gestures
                            .touch_started_at(&mut self.rt, t.id, pos_px, time);
                        crate::runner_common::sync_touch_points(&mut self.rt, &self.touch_gestures);
                        let ime_allowed = self.current_ime_allowed();
                        self.update_ime_state(self.ime_force_for_touch(pos_px), ime_allowed);

                        self.request_redraw();
                    } else {
                        let scale = self.scale();
                        let r = crate::runner_common::handle_touch_raw_at(
                            &mut self.rt,
                            &mut self.touch_gestures,
                            &t,
                            scale,
                            time,
                            &history,
                        );
                        if t.phase == winit::event::TouchPhase::Ended && r.press.is_some() {
                            let ime_allowed = self.current_ime_allowed();
                            let pos = (t.location.x as f32, t.location.y as f32);
                            self.update_ime_state(self.ime_force_for_touch(pos), ime_allowed);
                        }
                        let mut dirty = r.dirty;
                        if let Some((delta_scale, center)) = r.pinch {
                            if self.dispatch_action(repose_core::shortcuts::Action::Gesture(
                                repose_core::shortcuts::Gesture::PinchWithCenter {
                                    delta_scale,
                                    center,
                                },
                            )) {
                                dirty = true;
                            }
                        }
                        if let Some((delta, center)) = r.pan {
                            if self.dispatch_action(repose_core::shortcuts::Action::Gesture(
                                repose_core::shortcuts::Gesture::Pan { delta, center },
                            )) {
                                dirty = true;
                            }
                        }
                        if let Some((delta_rotation, center)) = r.rotation {
                            if self.dispatch_action(repose_core::shortcuts::Action::Gesture(
                                repose_core::shortcuts::Gesture::Rotate {
                                    delta_rotation,
                                    center,
                                },
                            )) {
                                dirty = true;
                            }
                        }
                        if let Some(right) = r.swipe_right {
                            let g = if right {
                                repose_core::shortcuts::Gesture::SwipeRight
                            } else {
                                repose_core::shortcuts::Gesture::SwipeLeft
                            };
                            if self.dispatch_action(repose_core::shortcuts::Action::Gesture(g)) {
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
                    // Controller buttons arrive as native Android keycodes
                    // (winit maps AKEYCODE_BUTTON_* to Unidentified).
                    #[cfg(feature = "gamepad")]
                    if let PhysicalKey::Unidentified(winit::keyboard::NativeKeyCode::Android(
                        code,
                    )) = key_event.physical_key
                    {
                        let pressed = key_event.state == ElementState::Pressed;
                        let events = self.gamepad.key_button(code, pressed);
                        if !events.is_empty() {
                            for ev in events {
                                self.rt.handle_gamepad(&ev);
                            }

                            self.request_redraw();
                            return;
                        }
                    }
                    let mut no_inspector: Option<repose_devtools::Inspector> = None;
                    if crate::runner_common::on_keyboard_input(
                        &mut self.rt,
                        &key_event,
                        &mut no_inspector,
                    ) {
                        self.request_redraw();
                        return;
                    }
                    if key_event.state == ElementState::Pressed
                        && !key_event.repeat
                        && (rc::is_back_key(&key_event) || rc::is_escape_key(&key_event))
                    {
                        if self.dispatch_back_request() {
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

                    self.request_redraw();
                }

                WindowEvent::RedrawRequested => {
                    self.rt.process_lifecycle();
                    if !self.surface_active || self.backend.is_none() {
                        return; // surface gone; never touch the GPU
                    }
                    let zero_size = self.window.as_ref().is_some_and(|window| {
                        let size = window.inner_size();
                        size.width == 0 || size.height == 0
                    });
                    if zero_size {
                        if let Some(backend) = self.backend.as_mut() {
                            backend.take_surface();
                        }
                        self.defer_surface_retry();
                        return;
                    }

                    crate::run_pre_redraw(&self.render);

                    let now = web_time::Instant::now();
                    let compose_requested = repose_core::frame_clock::peek_frame_request();
                    let should_compose = compose_requested || self.continuous_redraw();
                    let has_frame = self.rt.frame_cache.is_some();
                    if (should_compose
                        || has_frame
                        || repose_core::frame_clock::peek_present_request())
                        && !self.frame_pacer.due(now)
                    {
                        self.redraw_deferred = true;
                        if let Some(deadline) = self.frame_pacer.deadline(now) {
                            el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(
                                deadline,
                            ));
                        }
                        return;
                    }
                    self.redraw_deferred = false;
                    let compose_requested = take_frame_request();
                    let do_compose = compose_requested || self.continuous_redraw();

                    if !do_compose {
                        secure_flag_apply(&mut self.secure_flags);
                        self.process_render_commands();
                        let scale = self.scale();
                        let dragging = repose_core::dnd::is_dragging();
                        let (presented, has_frame) = match (&mut self.backend, &self.rt.frame_cache)
                        {
                            (Some(backend), Some(frame)) => {
                                let mut overlay = dragging.then(|| frame.scene.clone());
                                if let Some(overlay) = &mut overlay {
                                    Self::overlay_drag_indicator_static(
                                        overlay,
                                        self.rt.mouse_pos_px,
                                    );
                                }
                                let _ = take_present_request();
                                (
                                    backend.frame(
                                        overlay.as_ref().unwrap_or(&frame.scene),
                                        GlyphRasterConfig {
                                            px: Px(18.0 * scale),
                                        },
                                    ),
                                    true,
                                )
                            }
                            _ => (false, has_frame),
                        };
                        if presented {
                            self.frame_pacer.rendered(web_time::Instant::now());
                        }
                        self.update_external_surface(false, scale);
                        if has_frame {
                            self.handle_frame_result(presented);
                        }
                        self.sync_back_handled();
                        return;
                    }

                    self.rt.tick_overlays();
                    repose_core::animation_driver::tick();
                    self.process_render_commands();

                    let scale = self.scale();
                    self.rt.scale = scale;

                    let output = self.rt.frame(&mut self.root, &self.render);
                    secure_flag_apply(&mut self.secure_flags);
                    self.process_render_commands();

                    self.ime_output_allowed = output.platform.ime_allowed;
                    let ime_allowed = output.platform.ime_allowed
                        && self.rt.sched.window_focused
                        && self.rt.sched.focused.is_some_and(|id| {
                            rc::editable_textfield_hit(
                                &output.hit_regions,
                                &output.semantics_nodes,
                                id,
                            )
                            .is_some()
                        });
                    let frame = output.into_shared_frame();
                    if self.a11y_active.load(Ordering::Acquire) {
                        if self.a11y_needs_full.swap(false, Ordering::AcqRel) {
                            self.a11y_tree = repose_core::a11y::A11yTree::default();
                        }
                        if let Some(adapter) = &mut self.a11y_adapter {
                            if let Some(update) = self.a11y_tree.update(
                                &frame.semantics_nodes,
                                scale.into(),
                                self.rt.sched.focused,
                            ) {
                                adapter.update_if_active(|| update);
                            }
                        }
                    }
                    self.rt.after_compose_shared(frame.clone(), scale);
                    self.sync_back_handled();

                    let mut overlay = repose_core::dnd::is_dragging().then(|| frame.scene.clone());
                    if let Some(overlay) = &mut overlay {
                        self.overlay_drag_indicator(overlay);
                    }

                    let _ = take_present_request();
                    if let Some(backend) = self.backend.as_mut() {
                        let generation = repose_ui::last_layout_stats().scene_generation;
                        let generation = if overlay.is_some() || ime_allowed {
                            generation.wrapping_add(backend.frame_index())
                        } else {
                            generation
                        };
                        backend.set_scene_generation(generation);
                    }
                    let presented = self.backend.as_mut().is_some_and(|backend| {
                        backend.frame(
                            overlay.as_ref().unwrap_or(&frame.scene),
                            GlyphRasterConfig {
                                px: Px(18.0 * scale),
                            },
                        )
                    });

                    self.update_external_surface(true, scale);
                    self.rt.cache_frame(frame);
                    self.editor.after_frame(&mut self.rt);
                    self.update_ime_state(false, ime_allowed);
                    if presented {
                        self.frame_pacer.rendered(web_time::Instant::now());
                    }
                    self.handle_frame_result(presented);
                }
                _ => {}
            }
        }

        fn about_to_wait(&mut self, el: &winit::event_loop::ActiveEventLoop) {
            let _event_scope =
                repose_app::lifecycle::enter_dispatchers(self.rt.event_dispatchers());
            let _dnd_guard = self.rt.dnd_context.enter();
            // A runtime cap must apply on the next loop pass, not only after a
            // render retry.
            self.apply_max_fps();
            self.rt.process_deeplinks();
            self.rt.process_lifecycle();
            self.editor.drain(&mut self.rt);
            self.drain_external_surface_events();
            self.drain_back_events();
            if crate::process_a11y_actions(&mut self.rt, &self.a11y_actions) {
                self.request_redraw();
            }
            if self.a11y_adapter.is_none() && self.a11y_create_attempts < 600 {
                self.a11y_create_attempts += 1;
                if self.a11y_create_attempts % 30 == 1 {
                    self.a11y_adapter = create_android_a11y_adapter(
                        el,
                        self.a11y_actions.clone(),
                        self.a11y_active.clone(),
                        self.a11y_needs_full.clone(),
                    );
                    if self.a11y_adapter.is_some() {
                        self.a11y_needs_full.store(true, Ordering::Release);
                        log::info!(
                            "repose_platform::android: accessibility adapter attached to host view"
                        );
                    }
                }
            }
            self.sync_back_handled();
            let redraw_deferred = self.redraw_deferred;

            #[cfg(feature = "gamepad")]
            {
                use crate::gamepad::GamepadBackend as _;
                for (id, low, high, duration_ms) in self.rt.take_rumble_requests() {
                    use repose_core::input::GamepadId;
                    let gid = GamepadId(id);
                    if duration_ms == 0 {
                        self.gamepad.stop_rumble(gid);
                    } else if !self.gamepad.set_rumble(gid, low, high, duration_ms) {
                        log::warn!("gamepad: rumble not supported on Android (pad {id})");
                    }
                }
            }
            #[cfg(not(feature = "gamepad"))]
            {
                self.rt.take_rumble_requests();
            }

            if self.external_window.is_some()
                && (!self.surface_active || !self.os_focused || self.occluded)
            {
                self.run_external_frame(el);
                return;
            }

            if self.surface_retry_pending {
                let now = web_time::Instant::now();
                if let Some(retry_at) = self.surface_retry_at
                    && now < retry_at
                {
                    el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(retry_at));
                    return;
                }
                if self.backend.is_none() {
                    self.surface_retry_pending = false;
                    self.surface_retry_at = None;
                    return;
                }
                if self.try_recreate_surface() {
                    self.activate_surface();
                } else {
                    self.defer_surface_retry();
                    if let Some(retry_at) = self.surface_retry_at {
                        el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(retry_at));
                    }
                    return;
                }
            }

            if let Some(reason) = self.backend.as_ref().and_then(|b| b.take_device_lost()) {
                log::error!("GPU device lost, rebuilding backend: {reason}");
                self.backend = None;
                self.rt.frame_cache = None;
                if let Some(window) = self.window.clone() {
                    let scale = window.scale_factor() as f32;
                    match self.try_create_backend(el, window, scale) {
                        Ok(()) => self.activate_surface(),
                        Err(e) => log::error!("GPU backend rebuild failed: {e:?}"),
                    }
                }
            }

            if self.render_retry_pending {
                let now = web_time::Instant::now();
                if let Some(retry_at) = self.render_retry_at
                    && now < retry_at
                {
                    el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(retry_at));
                    return;
                }
                self.render_retry_pending = false;
                self.render_retry_at = None;
                if self.frame_pacer.due(now) {
                    rc::request_redraw(&self.window);
                } else if let Some(deadline) = self.frame_pacer.deadline(now) {
                    el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(deadline));
                }
                return;
            }

            if !self.surface_active {
                el.set_control_flow(winit::event_loop::ControlFlow::Wait);
                return;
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
            let wakeup_due = self.in_foreground && self.rt.is_wakeup_due(now);
            if wakeup_due {
                request_frame();
                rc::request_redraw(&self.window);
                return;
            }
            let compose_requested = repose_core::frame_clock::peek_frame_request();
            let should_compose = compose_requested
                || (self.in_foreground
                    && (self.continuous_redraw() || repose_core::animation_driver::is_active()));
            let wakeup_deadline = self
                .rt
                .next_wakeup_deadline()
                .filter(|deadline| *deadline > now);
            if should_compose {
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

        fn user_event(&mut self, _: &winit::event_loop::ActiveEventLoop, _: ()) {
            self.drain_back_events();
            self.sync_back_handled();
            if crate::process_a11y_actions(&mut self.rt, &self.a11y_actions) {
                self.request_redraw();
            }
            request_frame();
        }
    }

    let mut app_state = AppState::new(Box::new(root), options, app);
    event_loop.run_app(&mut app_state)?;
    Ok(())
}
