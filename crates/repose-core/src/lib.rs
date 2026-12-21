//! # State, Signals, and Effects
//!
//! Repose uses a small reactive core instead of an explicit widget tree with
//! mutable fields. There are three main pieces:
//!
//! - `Signal<T>` - observable, reactive value.
//! - `remember*` - lifecycle‑aware storage bound to composition.
//! - `effect` / `scoped_effect` - side‑effects with cleanup.
//!
//! ## Signals
//!
//! `Signal<T>` is a cloneable handle to a piece of state:
//!
//! ```rust
//! use repose_core::*;
//!
//! let count = signal(0);
//! count.set(1);
//! count.update(|v| *v += 1);
//! assert_eq!(count.get(), 2);
//! ```
//!
//! Reads participate in a dependency graph: when you call `get()` inside an
//! observer or `produce_state`, future writes will automatically recompute that
//! observer.
//!
//! ## Remembered state
//!
//! UI state is typically held in `remember_*` slots rather than globals:
//!
//! ```ignore
//! use repose_core::*;
//!
//! fn CounterView() -> View {
//!     let count = remember_mutable(|| 0); // auto-requests a frame on set/update
//!
//!     let on_click = {
//!         let count = count.clone();
//!         move || count.update(|c| *c += 1)
//!     };
//!
//!     repose_ui::Button(
//!         format!("Count = {}", *count.get()),
//!         on_click,
//!     )
//! }
//! ```
//!
//! - `remember` and `remember_mutable` are order‑based: the Nth call in a
//!   composition slot always refers to the Nth stored value.
//! - `remember_with_key` and `remember_state_with_key` are key‑based and more
//!   stable across conditional branches.
//!
//! ## Derived state
//!
//! `produce_state` computes a `Signal<T>` from other signals and recomputes it
//! automatically when dependencies change:
//!
//! ```rust
//! use repose_core::*;
//!
//! let first = signal("Jane".to_string());
//! let last  = signal("Doe".to_string());
//!
//! let full = produce_state("full_name", {
//!     let first = first.clone();
//!     let last  = last.clone();
//!     move || format!("{} {}", first.get(), last.get())
//! });
//!
//! assert_eq!(full.get(), "Jane Doe");
//! ```
//!
//! ## Effects and cleanup
//!
//! Use `scoped_effect_once` / `disposable_effect` for mount-once side-effects
//! with cleanups:
//!
//! ```ignore
//! use repose_core::*;
//!
//! fn Example() -> View {
//!     scoped_effect_once(|| {
//!         log::info!("Mounted Example");
//!         on_unmount(|| log::info!("Unmounted Example"))
//!     });
//!
//!     // ...
//!     repose_ui::Box(Modifier::new())
//! }
//! ```
//!
//! - `effect` / `scoped_effect` run on every call and register cleanup on the
//!   current `Scope`. Called directly in a composable body they re-run every
//!   frame - use `effect_once` / `scoped_effect_once` for mount-once setup.
//! - `disposable_effect(key, ..)` re-runs on key change and cleans up on
//!   unmount (callsite-keyed, branch-stable).
//! - `launched_effect!(key, ..)` is the cancellable launched variant;
//!   `launched_effect_uncancelled!` is explicit fire-and-forget.
//!
//! For long‑running tasks (network, timers), prefer building small helpers on
//! top of `disposable_effect` so everything cleans up correctly when the UI that
//! owns it disappears.

pub mod animation;
pub mod animation_driver;
pub mod back;
pub mod clipboard;
pub mod color;
pub mod cursor;
pub mod debounce;
pub mod dnd;
pub mod effects;
pub mod effects_ext;
pub mod error;
pub mod focus;
pub mod frame_clock;
pub mod geometry;
pub mod gesture;
pub mod haptics;
pub mod hct;
pub mod image_intrinsic;
pub mod indication;
pub mod input;
pub mod locals;
pub mod modifier;
pub mod modifier_node;
pub mod nested_scroll;
pub mod pointer;
pub mod prelude;
pub mod present_mode;
pub mod reactive;
pub mod render_api;
pub mod render_context;
pub mod rumble;
pub mod runtime;
pub mod scope;
pub mod scope_cache;
pub mod scroll;
pub mod semantics;
pub mod shape;
pub mod shared;
pub mod shortcuts;
pub mod signal;
pub mod state;
pub mod tests;
pub mod text;
pub mod units;

pub mod timer;

#[cfg(feature = "accesskit")]
pub mod a11y;
pub mod view;
pub mod visual;

pub use color::*;
pub use cursor::*;
pub use effects::*;
pub use effects_ext::*;
pub use focus::*;
pub use frame_clock::{
    peek_frame_request, request_frame, request_frame_globally, request_present,
    request_present_globally, signal_fired, signal_fired_globally, take_frame_request,
    take_present_request, take_signal_fired,
};
pub use geometry::*;
pub use gesture::*;
pub use hct::*;
pub use image_intrinsic::{
    clear_image_intrinsic_size, image_intrinsic_size, set_image_intrinsic_size,
};
pub use locals::*;
pub use modifier::*;
pub use modifier_node::{ModifierNode, ModifierNodeElement, ModifierNodeHandle};
pub use pointer::{
    DragEnd, DragGestures, DragStart, DragUpdate, PointerInputHandler, TapEvent, TapGestures,
};
pub use prelude::*;
pub use present_mode::*;
pub use reactive::*;
pub use render_api::*;
pub use render_context::{ExternalTexturePayload, ImageHandleGuard, RenderCommand, RenderContext};
pub use runtime::*;
pub use runtime::{FocusDirection, FocusManager, FocusRequester, take_focus_request};
pub use semantics::*;
pub use shape::*;
pub use shared::{MovableContent, SharedElementState};
pub use signal::*;
pub use state::*;
pub use text::*;
pub use units::*;
pub use view::*;
pub use visual::*;

pub use repose_macros::View;

/// Memoized composition scope with input + signal tracking.
///
/// Wraps a composable block, caching its output as long as:
/// 1. The explicit inputs are unchanged (by `Hash` comparison).
/// 2. No signal read during body execution has been written since last run.
///
/// When the cache is hit, the body is NOT executed -> the previously-composed
/// View is returned instead, with proper ID and composer cursor advancement
/// to keep sibling scopes consistent.
///
/// # Usage
///
/// ```ignore
/// use repose_core::*;
///
/// fn MyView(s: &mut Scheduler, title: &str, count: i32) -> View {
///     scope!("my_view", s, [title, count], {
///         Column(Modifier::new()).child((
///             Text(title),
///             Text(format!("Count: {count}")),
///         ))
///     })
/// }
/// ```
///
/// Keys are global bare strings: two call sites sharing one key share one
/// cache entry. Use `scope_auto!` for static call sites or `scope_keyed!`
/// with a stable item id inside lists.
///
/// # Signal auto-tracking
///
/// Any `Signal::get()` call inside the body automatically registers the scope
/// as a dependency. When that signal is written, the scope is marked dirty and
/// recomposed on the next frame. You don't need to put signal values in the
/// input list -> the reactive system handles dependencies implicitly.
///
/// ```ignore
/// let size = signal(100.0);
/// scope!("animated", s, [], {
///     let cur = size.get();  // auto-tracked; cache invalidated on write
///     Box(Modifier::new().size(cur, cur))
/// })
/// ```
///
/// # `f32`/`f64` in explicit inputs
///
/// Float types don't implement `Hash`. For float inputs, use `.to_bits()`:
///
/// ```ignore
/// scope!("s", s, [my_float.to_bits()], { ... })
/// ```
///
/// Or -> better -> read floats from a `Signal<f32>` inside the body (auto-tracked).
///
/// # Compatibility with `remember`
///
/// `remember` slots consumed inside the body are tracked and properly advanced
/// on cache hit, so sibling `remember` calls remain consistent.
#[macro_export]
macro_rules! scope {
    // With explicit inputs
    ($key:expr, $s:expr, [$($input:expr),+ $(,)?], $body:block) => {{
        let _key = $key.to_string();
        let _key: &str = &_key;
        $crate::scope_cache::validate_scope_key(_key);

        let _input_hash = {
            use std::hash::{Hash, Hasher};
            let mut _hasher = std::collections::hash_map::DefaultHasher::new();
            $(
                Hash::hash(&$input, &mut _hasher);
            )*
            _hasher.finish()
        };

        if !$crate::scope_cache::should_run(_key, _input_hash) {
            $crate::scope_cache::get_cached(_key, $s)
        } else {
            let _dirty_before = $crate::scope_cache::dirty_generation(_key);
            $crate::scope_cache::clear_scope_deps(_key);

            let _prev_cursor = $crate::runtime::COMPOSER.with(|c| c.borrow().cursor);

            let _sched_guard = $s.scope_guard_raw(_key);
            let mut _result = $crate::scope_cache::with_scope_key(_key, || $body);
            drop(_sched_guard);

            _result.modifier.repaint_boundary = true;
            _result.scope_key = Some(_key.to_string());

            let _slot_delta = $crate::runtime::COMPOSER.with(|c| c.borrow().cursor) - _prev_cursor;

            $crate::scope_cache::set_cache_preserving_dirty(
                _key,
                _input_hash,
                _result.clone(),
                _slot_delta,
                _dirty_before,
            );

            _result
        }
    }};

    // Without explicit inputs -> skip Hash import
    ($key:expr, $s:expr, [], $body:block) => {{
        let _key = $key.to_string();
        let _key: &str = &_key;
        $crate::scope_cache::validate_scope_key(_key);
        let _input_hash: u64 = 0;

        if !$crate::scope_cache::should_run(_key, _input_hash) {
            $crate::scope_cache::get_cached(_key, $s)
        } else {
            let _dirty_before = $crate::scope_cache::dirty_generation(_key);
            $crate::scope_cache::clear_scope_deps(_key);

            let _prev_cursor = $crate::runtime::COMPOSER.with(|c| c.borrow().cursor);

            let _sched_guard = $s.scope_guard_raw(_key);
            let mut _result = $crate::scope_cache::with_scope_key(_key, || $body);
            drop(_sched_guard);

            _result.modifier.repaint_boundary = true;
            _result.scope_key = Some(_key.to_string());

            let _slot_delta = $crate::runtime::COMPOSER.with(|c| c.borrow().cursor) - _prev_cursor;

            $crate::scope_cache::set_cache_preserving_dirty(
                _key,
                _input_hash,
                _result.clone(),
                _slot_delta,
                _dirty_before,
            );

            _result
        }
    }};
}

/// `scope!` with an auto-namespaced key (`module:file:line:col`). Use for
/// static call sites so two components cannot share one cache entry.
/// For dynamic lists, pass a stable item id as part of `$key` instead.
#[macro_export]
macro_rules! scope_auto {
    ($s:expr, [$($input:expr),* $(,)?], $body:block) => {{
        $crate::scope!(
            $crate::runtime::scope_occurrence(concat!(
                module_path!(), ":", file!(), ":", line!(), ":", column!()
            )),
            $s,
            [$($input),*],
            $body
        )
    }};
}

/// `scope!` keyed by a stable item id plus the call site. Use inside loops /
/// lazy lists so each item owns its cache entry.
#[macro_export]
macro_rules! scope_keyed {
    ($s:expr, $id:expr, [$($input:expr),* $(,)?], $body:block) => {{
        $crate::scope!(
            format!(
                "{}:{}:{}:{}:{}",
                module_path!(),
                file!(),
                line!(),
                column!(),
                $id
            ),
            $s,
            [$($input),*],
            $body
        )
    }};
}
